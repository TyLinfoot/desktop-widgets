//! The running app: which widgets are on the desktop, and what input and time do to them.
//!
//! Everything runs on one thread. Window procedures turn messages into [`Input`]s and
//! [`dispatch`] handles them one at a time, so nothing re-enters the app while it is working.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use serde_json::{Value, json};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::SetWinEventHook;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Result, w};

use crate::arrange::{self, Controls, Grip, Shape};
use crate::canvas::{Gfx, Hit};
use crate::editor;
use crate::jobs;
use crate::options::{Data, Prefs};
use crate::panel::{Action, Panel, View, World};
use crate::platform::{shell, sys::Sys};
use crate::store::{Config, Instance};
use crate::theme::{Color, Theme};
use crate::tray::Tray;
use crate::widgets::{self, Cx, Event, Every, Key, Kind, Mem, Size};
use crate::window::{self as win, *};

/// Pointer travel, in 96-DPI units, before a press becomes a drag. On something clickable it takes
/// more, or a hand that is not perfectly still would miss its click.
const DRAG_START: f32 = 4.0;
const DRAG_START_ON_BUTTON: f32 = 14.0;
/// Covered widgets check this often whether they can be seen again.
const COVERED_CHECK_MS: u64 = 1000;
/// How long a removed widget can be brought back.
const UNDO_MS: u64 = 6000;
const FLASH_MS: u64 = 1300;

#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    Widget(u64),
    Panel(View),
}

pub enum Input {
    Tick,
    Save,
    Scrolling,
    CheckDesktop,
    JobDone(String),
    Press(HWND, i32, i32),
    Move(HWND, i32, i32),
    Release(HWND, i32, i32),
    Leave(HWND),
    Context(HWND),
    Wheel(HWND, f32),
    Key(HWND, Key),
    Paint(HWND),
    Closed(HWND),
    Rescaled(HWND),
    DisplayChanged,
    SettingsChanged,
    ExplorerRestarted,
    SessionLocked(bool),
    TrayMenu,
    Do(Command),
    Typed { target: Target, id: u32, text: String, done: bool, enter: bool },
}

#[derive(Clone)]
pub enum Command {
    Gallery,
    Settings,
    /// Lists the widgets on the desktop, to change or remove them.
    Manage,
    ToggleHidden,
    LockAll(bool),
    Quit,
    Options(u64),
    Arrange(u64),
    Resize(u64, Size),
    Lock(u64),
    Duplicate(u64),
    Remove(u64),
    SetOption(Target, &'static str, Value),
}

/// Something that runs its own message loop, so it must wait until the app is idle.
enum Modal {
    Menu(Vec<Item>),
    Pick { target: Target, owner: HWND, key: &'static str, folder: bool },
}

struct Host {
    hwnd: HWND,
    id: u64,
    kind: &'static Kind,
    saved: Instance,
    mem: Mem,
    hits: Vec<Hit>,
    jobs: Vec<String>,
    /// When to redraw next, in milliseconds since boot.
    due: Option<u64>,
    hovered: bool,
    /// A short message on top, and when it goes.
    flash: Option<(String, u64)>,
    /// Set once removed: until then it can be undone.
    removed: Option<u64>,
}

impl Host {
    fn shape(&self) -> Shape {
        Shape { dims: self.saved.dims, zoom: self.saved.zoom }
    }
}

struct Press {
    hwnd: HWND,
    start: POINT,
    /// Pointer position within the window.
    grab: POINT,
    hit: Option<Hit>,
    moving: bool,
    /// The edge being dragged, with where and what shape the widget was.
    grip: Option<(Grip, RECT, Shape)>,
}

struct App {
    gfx: Gfx,
    sys: Sys,
    tray: Tray,
    pref_data: Data,
    prefs: Prefs,
    hosts: Vec<Host>,
    /// Widgets from a newer version, kept so that going back loses nothing.
    unknown: Vec<Instance>,
    panels: Vec<Panel>,
    press: Option<Press>,
    /// Parts of a wheel notch, which precision touchpads send.
    wheel: f32,
    modal: Option<Modal>,
    next_id: u64,
    /// The widget being arranged on its own, and since when.
    arranging: Option<(u64, u64)>,
    hidden: bool,
    session_locked: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static QUEUE: RefCell<VecDeque<Input>> = const { RefCell::new(VecDeque::new()) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Handles an input now, or right after the current one if the app is busy.
pub fn dispatch(input: Input) {
    QUEUE.with_borrow_mut(|q| q.push_back(input));
    if BUSY.replace(true) {
        return;
    }
    while let Some(input) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        let modal = APP.with_borrow_mut(|app| {
            let app = app.as_mut()?;
            app.handle(input);
            app.modal.take()
        });
        if let Some(modal) = modal {
            BUSY.set(false);
            run_modal(modal);
            BUSY.set(true);
        }
    }
    BUSY.set(false);
}

fn run_modal(modal: Modal) {
    match modal {
        Modal::Menu(items) => {
            if let Some(command) = show_menu(&items) {
                dispatch(Input::Do(command));
            }
        }
        Modal::Pick { target, owner, key, folder } => {
            if let Some(path) = shell::pick(owner, folder) {
                dispatch(Input::Do(Command::SetOption(target, key, json!(path))));
            }
        }
    }
}

/// Shows an error box; used when the app cannot start.
pub fn fatal(message: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(message), w!("Desktop Widgets"), MB_ICONERROR) };
}

/// Runs the app until the user quits. `background` starts without opening the gallery.
pub fn run(background: bool) -> Result<()> {
    // One copy for each data folder; see `store::home`.
    let title = match std::env::var("DESKTOP_WIDGETS_HOME") {
        Ok(home) => format!("Desktop Widgets {}", home.replace('\\', "/")),
        Err(_) => "Desktop Widgets".to_owned(),
    };
    unsafe {
        let name = title.replacen("Desktop Widgets", "DesktopWidgets.SingleInstance", 1);
        let _mutex = CreateMutexW(None, false, &HSTRING::from(name))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(other) = FindWindowW(CONTROL_CLASS, &HSTRING::from(&title)) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(other), WM_SHOW, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let control = win::init(&title)?;
        jobs::on_done(job_done);

        let loaded = Config::load();
        let first_run = loaded.is_none();
        let config = loaded.unwrap_or_default();
        let mut app = App {
            gfx: Gfx::new()?,
            sys: Sys::default(),
            tray: Tray::new(control),
            prefs: Prefs::new(&config.prefs),
            pref_data: config.prefs,
            hosts: Vec::new(),
            unknown: Vec::new(),
            panels: Vec::new(),
            press: None,
            wheel: 0.0,
            modal: None,
            next_id: 1,
            arranging: None,
            hidden: false,
            session_locked: false,
        };
        BUSY.set(true);
        for saved in config.widgets {
            app.open_widget(saved);
        }
        if first_run {
            for (id, size) in [("clock", Size::Wide), ("month", Size::Large), ("todo", Size::Wide)] {
                app.add(widgets::find(id).expect("starter widget"), size);
            }
        }
        app.schedule();
        APP.set(Some(app));
        BUSY.set(false);
        if first_run || !background {
            dispatch(Input::Do(Command::Gallery));
        }

        let _ = WTSRegisterSessionNotification(control, NOTIFY_FOR_THIS_SESSION);
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let event = EVENT_SYSTEM_FOREGROUND;
        SetWinEventHook(event, event, None, Some(on_foreground), 0, 0, flags);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        BUSY.set(true);
        if let Some(app) = APP.take() {
            app.save();
        }
        Ok(())
    }
}

/// What a window shows. `None` if its widget has gone.
fn world<'a>(view: View, prefs: &'a Prefs, data: &'a Data, hosts: &'a [Host]) -> Option<World<'a>> {
    let here = || hosts.iter().filter(|h| h.removed.is_none());
    match view {
        View::Gallery => {
            Some(World { prefs, data, widget: None, placed: here().map(|h| (h.id, h.kind)).collect() })
        }
        View::Options(id) => {
            let widget = &here().find(|h| h.id == id)?.saved;
            Some(World { prefs, data: &widget.data, widget: Some(widget), placed: Vec::new() })
        }
    }
}

impl App {
    fn handle(&mut self, input: Input) {
        match input {
            Input::Tick => self.tick(),
            Input::Save => self.save(),
            Input::Scrolling => self.animate(),
            Input::CheckDesktop => self.check_desktop(),
            Input::JobDone(key) => {
                let now = now_ms();
                for host in self.hosts.iter_mut().filter(|h| h.jobs.contains(&key)) {
                    host.due = Some(now);
                }
                self.tick();
            }
            Input::Press(hwnd, x, y) => self.press(hwnd, x, y),
            Input::Move(hwnd, x, y) => self.moved(hwnd, x, y),
            Input::Release(hwnd, x, y) => self.release(hwnd, x, y),
            Input::Leave(hwnd) => {
                if let Some(i) = self.host(hwnd) {
                    self.hover(i, false);
                } else if let Some(i) = self.panel(hwnd) {
                    self.panels[i].leave();
                    invalidate(hwnd);
                }
            }
            Input::Context(hwnd) => {
                if let Some(i) = self.host(hwnd).filter(|i| self.hosts[*i].removed.is_none()) {
                    self.modal = Some(Modal::Menu(self.widget_menu(i)));
                }
            }
            Input::Wheel(hwnd, notches) => self.scroll(hwnd, notches),
            Input::Key(hwnd, key) => self.key(hwnd, key),
            Input::Paint(hwnd) => self.paint_panel(hwnd),
            Input::Closed(hwnd) => self.close_panel(hwnd),
            Input::Rescaled(hwnd) => {
                if let Some(i) = self.host(hwnd) {
                    self.draw(i);
                }
            }
            Input::DisplayChanged => (0..self.hosts.len()).for_each(|i| self.place(i)),
            Input::SettingsChanged => self.apply_prefs(),
            Input::ExplorerRestarted => {
                self.tray.show();
                win::timer(TIMER_DESKTOP, 1000);
            }
            Input::SessionLocked(locked) => {
                self.session_locked = locked;
                if !locked {
                    self.wake_all();
                }
            }
            Input::TrayMenu => self.modal = Some(Modal::Menu(self.tray_menu())),
            Input::Do(command) => self.run(command),
            Input::Typed { target, id, text, done, enter } => self.typed(target, id, &text, done, enter),
        }
    }

    fn host(&self, hwnd: HWND) -> Option<usize> {
        self.hosts.iter().position(|h| h.hwnd == hwnd)
    }

    fn host_by_id(&self, id: u64) -> Option<usize> {
        self.hosts.iter().position(|h| h.id == id)
    }

    fn panel(&self, hwnd: HWND) -> Option<usize> {
        self.panels.iter().position(|p| p.hwnd == hwnd)
    }

    /// Pixels per canvas unit for a widget that is not magnified.
    fn unit(&self, hwnd: HWND) -> f32 {
        dpi_scale(hwnd) * self.prefs.scale
    }

    fn scale(&self, i: usize) -> f32 {
        self.unit(self.hosts[i].hwnd) * self.hosts[i].saved.zoom
    }

    // --- Widgets on the desktop ---

    /// Opens a window for a widget and returns its index.
    fn open_widget(&mut self, saved: Instance) -> Option<usize> {
        let Some(kind) = widgets::find(&saved.kind) else {
            self.unknown.push(saved);
            return None;
        };
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = win::create(WIDGET_CLASS, ex, WS_POPUP, (saved.x, saved.y, 1, 1), kind.name).ok()?;
        let id = self.next_id;
        self.next_id += 1;
        self.hosts.push(Host {
            hwnd,
            id,
            kind,
            saved,
            mem: Mem::default(),
            hits: Vec::new(),
            jobs: Vec::new(),
            due: None,
            hovered: false,
            flash: None,
            removed: None,
        });
        let i = self.hosts.len() - 1;
        self.draw(i);
        self.place(i);
        self.settle();
        if !self.hidden {
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        }
        Some(i)
    }

    /// Adds a new widget in the first free spot, filling columns from the top right.
    fn add(&mut self, kind: &'static Kind, size: Size) -> Option<u64> {
        let mut saved = Instance::new(kind, size);
        (saved.x, saved.y) = self.free_spot(&saved);
        self.save_soon();
        self.open_widget(saved).map(|i| self.hosts[i].id)
    }

    /// Pixels per canvas unit on the main monitor.
    fn main_unit(&self) -> f32 {
        unsafe { GetDpiForSystem() as f32 / 96.0 * self.prefs.scale }
    }

    fn free_spot(&self, new: &Instance) -> (i32, i32) {
        let area = work_area(&RECT { right: 1, bottom: 1, ..Default::default() });
        let unit = self.main_unit();
        let px = |v: f32| (v * unit).round() as i32;
        let (w, h) = Shape { dims: new.dims, zoom: new.zoom }.pixels(unit);
        let gap = px(Size::GAP);
        let taken: Vec<_> = self.hosts.iter().map(|h| rect_of(h.hwnd)).collect();
        let step = px(Size::Mini.dims().1 + Size::GAP);
        let mut x = area.right - gap - w;
        while x >= area.left {
            let mut y = area.top + gap;
            while y + h <= area.bottom - gap {
                let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
                if !taken.iter().any(|t| overlaps(t, &r)) {
                    return (x, y);
                }
                y += step;
            }
            x -= step;
        }
        // The screen is full, so cascade.
        let n = self.hosts.len() as i32 % 10;
        (area.left + gap + n * 24, area.top + gap + n * 24)
    }

    /// Puts a widget where it was saved, or as near as the current monitors allow.
    fn place(&mut self, i: usize) {
        let host = &self.hosts[i];
        let size = rect_of(host.hwnd);
        let (w, h) = (size.right - size.left, size.bottom - size.top);
        let (x, y) = (host.saved.x, host.saved.y);
        let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let area = work_area(&r);
        let x = x.min(area.right - w / 2).max(area.left - w / 2);
        let y = y.min(area.bottom - h / 2).max(area.top);
        move_to(host.hwnd, x, y);
    }

    /// Whether a widget shows its cross and handles: always while one of the app's windows is open.
    fn is_arranged(&self, i: usize) -> bool {
        !self.panels.is_empty() || self.arranging.is_some_and(|(id, _)| id == self.hosts[i].id)
    }

    /// Keeps every widget on the desktop: above its icons and below all other windows.
    fn settle(&self) {
        win::settle(&self.hosts.iter().map(|h| h.hwnd).collect::<Vec<_>>());
    }

    /// Added to a message about a widget that other windows are hiding.
    fn whereabouts(&self, i: usize) -> &'static str {
        if covered(self.hosts[i].hwnd) { " behind your windows. Win + D shows it" } else { "" }
    }

    /// Shows or hides the arranging controls after a change of mode.
    fn refresh_controls(&mut self) {
        (0..self.hosts.len()).for_each(|i| self.draw(i));
    }

    /// Another window came to the front, or the desktop did.
    fn check_desktop(&mut self) {
        // Going to another window finishes arranging. Closing the menu that started it does not.
        if self.arranging.is_some_and(|(_, since)| now_ms() > since + 700) {
            self.arranging = None;
            self.refresh_controls();
        }
        self.settle();
        self.wake_all();
    }

    /// The controls to draw over a widget, if any.
    fn controls(&self, i: usize) -> Option<Controls> {
        let host = &self.hosts[i];
        let resizing = self.press.as_ref().is_some_and(|p| p.hwnd == host.hwnd && p.grip.is_some());
        let alone = self.arranging.is_some_and(|(id, _)| id == host.id);
        let chosen = self.panels.iter().any(|p| p.view == View::Options(host.id));
        (resizing || self.is_arranged(i)).then_some(Controls {
            selected: resizing || alone || chosen || host.hovered,
            locked: host.saved.locked,
            options: !chosen,
            done: alone && self.panels.is_empty(),
            resizing,
        })
    }

    fn draw(&mut self, i: usize) {
        let (scale, controls) = (self.scale(i), self.controls(i));
        let unit = scale / self.hosts[i].saved.zoom;
        let host = &mut self.hosts[i];
        let (pw, ph) = host.shape().pixels(unit);
        let theme = self.prefs.theme_for(&host.saved.data);
        let zoom = host.saved.zoom * self.prefs.scale;
        let mut cx = Cx::new(host.kind, &mut host.saved.data, &mut host.mem, &self.sys, &self.prefs, false);
        let now = cx.now;
        let frame = self.gfx.paint(pw, ph, scale, &theme, |c| {
            // Fully clear pixels let clicks through to the desktop, so even "no background" keeps a trace.
            let paper = theme.background.alpha(theme.background.a.max(0.01));
            c.fill(c.bounds(), 16.0, paper);
            if theme.background.a > 0.0 {
                c.stroke(c.bounds(), 16.0, theme.track.alpha(0.08), 1.0);
            }
            if host.removed.is_some() {
                return arrange::draw_removed(c, host.kind.name);
            }
            c.hovered = host.hovered;
            c.corner = if controls.is_some() { arrange::BUTTONS / zoom } else { 0.0 };
            c.gear = host.hovered && controls.is_none() && !host.kind.opts.is_empty();
            (host.kind.draw)(c, &mut cx);
            if c.gear && !c.lift_hits(widgets::OPTIONS) {
                arrange::draw_gear(c, zoom);
            }
            if let Some((text, _)) = &host.flash {
                arrange::draw_flash(c, zoom, text);
            }
            if let Some(controls) = controls {
                arrange::draw_controls(c, zoom, controls);
            }
        });
        let requests = cx.requests;
        if let Ok(frame) = frame {
            // While resizing, the position changes together with the size or it would flicker.
            let resizing = controls.is_some_and(|c| c.resizing);
            let at = resizing.then_some(POINT { x: host.saved.x, y: host.saved.y });
            show_frame(host.hwnd, frame.dc, (pw, ph), at);
            host.hits = frame.hits;
        }
        let period = match host.kind.every {
            Every::Never => None,
            Every::Minute => Some(60_000 - (now.second * 1000 + now.ms)),
            Every::Second => Some(1000 - now.ms),
            Every::Ms(ms) => Some(ms),
        };
        let start = now_ms();
        let next = period.into_iter().chain(requests.wake).min().map(|ms| start + ms.max(15) as u64);
        host.due = match (host.removed, &host.flash) {
            (Some(end), _) => Some(end),
            (None, Some((_, end))) => Some(next.map_or(*end, |n| n.min(*end))),
            (None, None) => next,
        };
        host.jobs.clone_from(&requests.jobs);
        self.fulfil(i, requests);
        self.schedule();
    }

    /// Carries out what a widget asked for.
    fn fulfil(&mut self, i: usize, requests: widgets::Requests) {
        let target = Target::Widget(self.hosts[i].id);
        if requests.changed {
            self.save_soon();
        }
        if let Some(text) = requests.flash {
            self.hosts[i].flash = Some((text, now_ms() + FLASH_MS));
        }
        if let Some((title, body)) = requests.notify {
            self.tray.notify(&title, &body);
        }
        if let Some(edit) = requests.edit {
            let theme = self.prefs.theme_for(&self.hosts[i].saved.data);
            self.edit(self.hosts[i].hwnd, self.scale(i), target, edit, theme);
        }
        if let Some((key, folder)) = requests.pick {
            self.modal = Some(Modal::Pick { target, owner: self.hosts[i].hwnd, key, folder });
        }
        if requests.options {
            dispatch(Input::Do(Command::Options(self.hosts[i].id)));
        }
        if let Some((key, value)) = requests.pref {
            self.pref_data.insert(key.into(), value);
            self.apply_prefs();
        }
    }

    /// Opens a text box over part of a window.
    fn edit(&self, hwnd: HWND, scale: f32, target: Target, edit: widgets::Edit, theme: Theme) {
        let mut origin = POINT::default();
        let _ = unsafe { ClientToScreen(hwnd, &mut origin) };
        let px = |v: f32| (v * scale).round() as i32;
        let r = edit.rect;
        editor::open(editor::Request {
            rect: RECT {
                left: origin.x + px(r.x),
                top: origin.y + px(r.y),
                right: origin.x + px(r.right()),
                bottom: origin.y + px(r.bottom()),
            },
            text: edit.text,
            hint: edit.hint,
            multiline: edit.multiline,
            font_px: px(14.0),
            ink: theme.text,
            paper: Color::hex(if theme.dark { 0x262a33 } else { 0xffffff }),
            target,
            id: edit.id,
        });
    }

    fn event(&mut self, i: usize, event: Event) {
        let host = &mut self.hosts[i];
        let Some(handle) = host.kind.event.filter(|_| host.removed.is_none()) else { return };
        let mut cx = Cx::new(host.kind, &mut host.saved.data, &mut host.mem, &self.sys, &self.prefs, false);
        handle(&mut cx, event);
        let requests = cx.requests;
        self.fulfil(i, requests);
        self.draw(i);
    }

    // --- Time ---

    fn tick(&mut self) {
        let now = now_ms();
        for i in (0..self.hosts.len()).rev() {
            let host = &mut self.hosts[i];
            if host.due.is_none_or(|d| d > now) {
                continue;
            }
            if host.removed.is_some_and(|end| end <= now) {
                self.discard(i);
                continue;
            }
            host.flash.take_if(|(_, end)| *end <= now);
            // Nothing is drawn while nobody can see it.
            let unseen = self.hidden || self.session_locked || covered(host.hwnd);
            if unseen && !host.kind.background {
                host.due = Some(now + COVERED_CHECK_MS);
            } else {
                self.draw(i);
            }
        }
        self.schedule();
    }

    fn wake_all(&mut self) {
        let now = now_ms();
        for host in self.hosts.iter_mut().filter(|h| h.due.is_some() && h.removed.is_none()) {
            host.due = Some(now);
        }
        self.schedule();
    }

    /// Sets the one timer for whichever widget is due first.
    fn schedule(&self) {
        match self.hosts.iter().filter_map(|h| h.due).min() {
            Some(due) => win::timer(TIMER_TICK, due.saturating_sub(now_ms()).clamp(10, 3_600_000) as u32),
            None => stop_timer(TIMER_TICK),
        }
    }

    // --- Pointer and keys ---

    fn press(&mut self, hwnd: HWND, x: i32, y: i32) {
        editor::close(true);
        let Some(i) = self.host(hwnd) else {
            self.with_panel(hwnd, |p, world, x, y| p.press(x, y, world), x, y);
            return;
        };
        if self.hosts[i].kind.keys && self.hosts[i].removed.is_none() {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(Some(hwnd));
            }
        }
        let grip = self.grip(i, x, y).map(|g| (g, rect_of(hwnd), self.hosts[i].shape()));
        let hit = hit_at(&self.hosts[i].hits, x, y, self.scale(i)).filter(|_| grip.is_none());
        let grab = POINT { x, y };
        self.press = Some(Press { hwnd, start: cursor(), grab, hit, moving: false, grip });
        if let Some(hit) = hit.filter(|h| h.drag) {
            self.click(i, hit, x, y);
        } else if grip.is_some() {
            self.draw(i);
        }
    }

    /// The edge of a widget at a pixel position, if it can be resized there.
    fn grip(&self, i: usize, x: i32, y: i32) -> Option<Grip> {
        let host = &self.hosts[i];
        if host.saved.locked || host.removed.is_some() {
            return None;
        }
        // The cross and gear are close to the corner and must win.
        if hit_at(&host.hits, x, y, self.scale(i)).is_some_and(|h| h.id >= arrange::UNDO) {
            return None;
        }
        let r = rect_of(host.hwnd);
        let reach = if self.is_arranged(i) { 10.0 } else { 5.0 } * dpi_scale(host.hwnd);
        Grip::at(x, y, r.right - r.left, r.bottom - r.top, reach as i32)
    }

    fn hover(&mut self, i: usize, hovered: bool) {
        if self.hosts[i].hovered != hovered {
            self.hosts[i].hovered = hovered;
            self.draw(i);
        }
    }

    fn moved(&mut self, hwnd: HWND, x: i32, y: i32) {
        let Some(i) = self.host(hwnd) else {
            self.panel_moved(hwnd, x, y);
            return;
        };
        self.hover(i, true);
        let Some(press) = &mut self.press else {
            let hot = hit_at(&self.hosts[i].hits, x, y, self.scale(i)).is_some();
            set_pointer(self.grip(i, x, y), hot);
            return;
        };
        if let Some(hit) = press.hit.filter(|h| h.drag) {
            self.click(i, hit, x, y);
            return;
        }
        let p = cursor();
        let by = (p.x - press.start.x, p.y - press.start.y);
        if let Some((grip, from, shape)) = press.grip {
            self.resize(i, grip, &from, shape, by);
            return;
        }
        let enough = if press.hit.is_some() { DRAG_START_ON_BUTTON } else { DRAG_START };
        let far = by.0.abs().max(by.1.abs()) as f32 >= enough * dpi_scale(hwnd);
        if far && !self.hosts[i].saved.locked {
            press.moving = true;
        }
        if press.moving {
            let (left, top) = (p.x - press.grab.x, p.y - press.grab.y);
            self.drag_to(i, left, top);
        }
    }

    /// The edges of the other widgets, and the gap and reach to snap to them with.
    fn neighbours(&self, i: usize) -> (Vec<RECT>, i32, i32) {
        let hwnd = self.hosts[i].hwnd;
        let others = self.hosts.iter().filter(|h| h.hwnd != hwnd && h.removed.is_none());
        let unit = self.unit(hwnd);
        (others.map(|h| rect_of(h.hwnd)).collect(), (Size::GAP * unit).round() as i32, (10.0 * unit) as i32)
    }

    fn resize(&mut self, i: usize, grip: Grip, from: &RECT, shape: Shape, mut by: (i32, i32)) {
        if self.prefs.snap {
            let (others, gap, reach) = self.neighbours(i);
            by = arrange::snap_drag(from, grip, by, &others, gap, reach);
        }
        let unit = self.unit(self.hosts[i].hwnd);
        let host = &mut self.hosts[i];
        let shape = shape.dragged(host.kind, grip, by, unit, shift_held());
        if shape != host.shape() {
            (host.saved.x, host.saved.y) = arrange::anchor(from, grip, shape.pixels(unit));
            (host.saved.dims, host.saved.zoom) = (shape.dims, shape.zoom);
            self.draw(i);
        }
    }

    fn drag_to(&mut self, i: usize, left: i32, top: i32) {
        let hwnd = self.hosts[i].hwnd;
        let size = rect_of(hwnd);
        let r =
            RECT { left, top, right: left + size.right - size.left, bottom: top + size.bottom - size.top };
        let (mut x, mut y) = (left, top);
        if self.prefs.snap {
            let (others, gap, reach) = self.neighbours(i);
            (x, y) = arrange::snap(r, &others, &work_area(&r), gap, reach);
        }
        (self.hosts[i].saved.x, self.hosts[i].saved.y) = (x, y);
        move_to(hwnd, x, y);
    }

    fn release(&mut self, hwnd: HWND, x: i32, y: i32) {
        let Some(i) = self.host(hwnd) else {
            self.with_panel(hwnd, |p, world, x, y| p.release(x, y, world), x, y);
            return;
        };
        let Some(press) = self.press.take() else { return };
        if press.moving || press.grip.is_some() {
            // One that was dragged out of the gallery has been in front until now.
            self.settle();
            self.save_soon();
            self.draw(i);
            self.panels.iter().for_each(|p| invalidate(p.hwnd));
            return;
        }
        let hit = hit_at(&self.hosts[i].hits, x, y, self.scale(i));
        if let (Some(down), Some(up)) = (press.hit, hit)
            && down.id == up.id
            && !up.drag
            && press.hwnd == hwnd
        {
            self.click(i, up, x, y);
        }
    }

    fn click(&mut self, i: usize, hit: Hit, x: i32, y: i32) {
        let id = self.hosts[i].id;
        match hit.id {
            arrange::REMOVE => return self.run(Command::Remove(id)),
            arrange::OPTIONS | widgets::OPTIONS => return self.run(Command::Options(id)),
            arrange::UNDO => return self.restore(i),
            arrange::DONE => {
                self.arranging = None;
                return self.refresh_controls();
            }
            _ => {}
        }
        let k = self.scale(i);
        let part = |p: i32, start: f32, len: f32| ((p as f32 / k - start) / len.max(1.0)).clamp(0.0, 1.0);
        let at = (part(x, hit.rect.x, hit.rect.w), part(y, hit.rect.y, hit.rect.h));
        self.event(i, Event::Click { id: hit.id, rect: hit.rect, at });
    }

    fn scroll(&mut self, hwnd: HWND, notches: f32) {
        if let Some(i) = self.panel(hwnd) {
            editor::close(true);
            self.panels[i].wheel(notches);
            self.animate();
        } else if let Some(i) = self.host(hwnd) {
            if self.wheel * notches < 0.0 {
                self.wheel = 0.0;
            }
            self.wheel += notches;
            let whole = self.wheel.trunc();
            self.wheel -= whole;
            if whole != 0.0 {
                self.event(i, Event::Scroll(whole as i32));
            }
        }
    }

    fn key(&mut self, hwnd: HWND, key: Key) {
        if let Some(i) = self.host(hwnd) {
            self.event(i, Event::Key(key));
        } else if let (Some(i), Key::Char(ch)) = (self.panel(hwnd), key) {
            let action = self.panels[i].key(ch);
            let typing = matches!(action, Action::Edit { .. });
            self.act(i, action);
            if typing {
                editor::type_char(ch);
            }
            invalidate(hwnd);
        }
    }

    // --- Gallery and options windows ---

    fn open_panel(&mut self, view: View) {
        if let Some(p) = self.panels.iter().find(|p| p.view == view) {
            unsafe {
                if IsIconic(p.hwnd).as_bool() {
                    let _ = ShowWindow(p.hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(p.hwnd);
            }
            invalidate(p.hwnd);
            return;
        }
        let k = unsafe { GetDpiForSystem() } as f32 / 96.0;
        let host = match view {
            View::Options(id) => self.host_by_id(id),
            View::Gallery => None,
        };
        let p = cursor();
        let near = match host {
            Some(i) => rect_of(self.hosts[i].hwnd),
            None => RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 },
        };
        let area = work_area(&near);
        let (w, h, title) = match host {
            Some(_) => (460.0, 600.0, "Widget options"),
            None => (1090.0, 760.0, "Desktop Widgets"),
        };
        let w = ((w * k) as i32).min(area.right - area.left);
        let h = ((h * k) as i32).min(area.bottom - area.top);
        let middle = ((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2, w, h);
        let window = win::create(PANEL_CLASS, WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, middle, title);
        let Ok(hwnd) = window else { return };
        self.panels.push(Panel::new(hwnd, view));
        self.style_title_bar(hwnd);
        if host.is_some() {
            // Draw once to learn how tall the options are, then sit beside the widget.
            self.paint_panel(hwnd);
            let frame = h - client_size(hwnd).1;
            let wanted = self.panels.last().map_or(0.0, |p| p.content) * dpi_scale(hwnd);
            let h = (wanted.ceil() as i32 + frame).min(area.bottom - area.top);
            let gap = (12.0 * k) as i32;
            let x = match near.right + gap + w <= area.right {
                true => near.right + gap,
                false if near.left - gap - w >= area.left => near.left - gap - w,
                false => middle.0,
            };
            let y = near.top.min(area.bottom - h).max(area.top);
            let _ = unsafe { SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
        }
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        self.arranging = None;
        self.refresh_controls();
    }

    fn close_panel(&mut self, hwnd: HWND) {
        editor::close(true);
        self.panels.retain(|p| p.hwnd != hwnd);
        let _ = unsafe { DestroyWindow(hwnd) };
        self.refresh_controls();
        if self.panels.is_empty() {
            self.gfx.trim();
            win::release_memory();
        }
    }

    fn style_title_bar(&self, hwnd: HWND) {
        let dark = BOOL::from(self.prefs.theme.dark);
        let _ = unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4)
        };
    }

    fn paint_panel(&mut self, hwnd: HWND) {
        let Some(i) = self.panel(hwnd) else { return };
        let panel = &mut self.panels[i];
        let Some(world) = world(panel.view, &self.prefs, &self.pref_data, &self.hosts) else { return };
        let (w, h) = client_size(hwnd);
        if w == 0 || h == 0 {
            return;
        }
        let theme = &self.prefs.theme;
        if let Ok(frame) = self.gfx.paint(w, h, dpi_scale(hwnd), theme, |c| panel.draw(c, &world)) {
            unsafe {
                let dc = GetDC(Some(hwnd));
                let _ = BitBlt(dc, 0, 0, w, h, Some(frame.dc), 0, 0, SRCCOPY);
                ReleaseDC(Some(hwnd), dc);
            }
            panel.hits = frame.hits;
        }
    }

    /// Moves scrolling and messages in the app's windows along.
    fn animate(&mut self) {
        let now = now_ms();
        let mut next: Option<u32> = None;
        for p in &mut self.panels {
            let wait = p.step(now);
            next = next.into_iter().chain(wait).min();
            invalidate(p.hwnd);
        }
        match next {
            Some(ms) => win::timer(TIMER_SCROLL, ms),
            None => stop_timer(TIMER_SCROLL),
        }
    }

    /// Passes pointer input to one of the app's windows and does what it says.
    fn with_panel(
        &mut self,
        hwnd: HWND,
        input: impl FnOnce(&mut Panel, &World, f32, f32) -> Action,
        x: i32,
        y: i32,
    ) {
        let Some(i) = self.panel(hwnd) else { return };
        let panel = &mut self.panels[i];
        let Some(world) = world(panel.view, &self.prefs, &self.pref_data, &self.hosts) else { return };
        let k = dpi_scale(hwnd);
        let action = input(panel, &world, x as f32 / k, y as f32 / k);
        invalidate(hwnd);
        self.act(i, action);
    }

    fn panel_moved(&mut self, hwnd: HWND, x: i32, y: i32) {
        let Some(i) = self.panel(hwnd) else { return };
        let panel = &mut self.panels[i];
        let Some(world) = world(panel.view, &self.prefs, &self.pref_data, &self.hosts) else { return };
        let (w, h) = client_size(hwnd);
        let inside = (0..w).contains(&x) && (0..h).contains(&y);
        let k = dpi_scale(hwnd);
        let (redraw, action) = panel.moved(x as f32 / k, y as f32 / k, inside, &world);
        set_pointer(None, panel.is_hot());
        if redraw {
            invalidate(hwnd);
        }
        self.act(i, action);
    }

    fn act(&mut self, panel: usize, action: Action) {
        let (hwnd, view) = (self.panels[panel].hwnd, self.panels[panel].view);
        let target = Target::Panel(view);
        let on_widget = |app: &mut Self, command: fn(u64) -> Command| {
            if let View::Options(id) = view {
                app.run(command(id));
            }
        };
        match action {
            Action::None => {}
            Action::Add(kind) => {
                self.hide(false);
                if let Some(id) = self.add(kind, kind.sizes[0]) {
                    let place = self.host_by_id(id).map_or("", |i| self.whereabouts(i));
                    self.panels[panel].toast(format!("{} added{place}", kind.name), Some(id), now_ms());
                }
                self.animate();
            }
            Action::Carry(kind) => self.carry(kind),
            Action::Find(id) => {
                self.hide(false);
                if let Some(i) = self.host_by_id(id) {
                    self.hosts[i].flash = Some(("Here!".into(), now_ms() + 2 * FLASH_MS));
                    self.draw(i);
                    let place = self.whereabouts(i);
                    if !place.is_empty() {
                        let text = format!("{} is{place}", self.hosts[i].kind.name);
                        self.panels[panel].toast(text, None, now_ms());
                        self.animate();
                    }
                }
            }
            Action::Options(id) => self.run(Command::Options(id)),
            Action::Remove(id) => {
                let name = self.host_by_id(id).map_or("", |i| self.hosts[i].kind.name);
                if view == View::Gallery {
                    self.panels[panel].toast(format!("{name} removed"), Some(id), now_ms());
                }
                self.run(Command::Remove(id));
                self.animate();
            }
            Action::Undo(id) => {
                if let Some(i) = self.host_by_id(id) {
                    match self.hosts[i].removed {
                        Some(_) => self.restore(i),
                        None => self.discard(i),
                    }
                }
                self.save_soon();
            }
            Action::Resize(size) => {
                if let View::Options(id) = view {
                    self.run(Command::Resize(id, size));
                }
            }
            Action::ToggleLock => on_widget(self, Command::Lock),
            Action::Set(key, value) => self.set_option(target, key, value),
            Action::Edit { id, rect, text, hint } => {
                let edit = widgets::Edit { id, rect, text, hint, multiline: false };
                self.edit(hwnd, dpi_scale(hwnd), target, edit, self.prefs.theme);
            }
            Action::Pick { key, folder } => {
                self.modal = Some(Modal::Pick { target, owner: hwnd, key, folder });
            }
            Action::ToggleAutostart => shell::set_autostart(!shell::autostart()),
            Action::Quit => self.run(Command::Quit),
            Action::Close => dispatch(Input::Closed(hwnd)),
        }
    }

    /// Puts a new widget under the pointer and carries on as if it were being dragged. It is in front
    /// until it is dropped, or there would be nothing to see while dragging it.
    fn carry(&mut self, kind: &'static Kind) {
        self.hide(false);
        let p = cursor();
        let mut saved = Instance::new(kind, kind.sizes[0]);
        let (w, h) = Shape { dims: saved.dims, zoom: 1.0 }.pixels(self.main_unit());
        (saved.x, saved.y) = (p.x - w / 2, p.y - h / 2);
        let Some(i) = self.open_widget(saved) else { return };
        let hwnd = self.hosts[i].hwnd;
        restack(hwnd, HWND_TOP);
        let r = rect_of(hwnd);
        let grab = POINT { x: p.x - r.left, y: p.y - r.top };
        self.press = Some(Press { hwnd, start: p, grab, hit: None, moving: true, grip: None });
        unsafe {
            let _ = ReleaseCapture();
            SetCapture(hwnd);
        }
        self.save_soon();
    }

    fn typed(&mut self, target: Target, id: u32, text: &str, done: bool, enter: bool) {
        match target {
            Target::Widget(widget) => {
                if let Some(i) = self.host_by_id(widget).filter(|_| done) {
                    self.event(i, Event::Text { id, text, enter });
                }
            }
            Target::Panel(view) => {
                let Some(i) = self.panels.iter().position(|p| p.view == view) else { return };
                let Some(world) = world(view, &self.prefs, &self.pref_data, &self.hosts) else { return };
                let action = self.panels[i].typed(id, text, done, &world);
                invalidate(self.panels[i].hwnd);
                self.act(i, action);
            }
        }
    }

    fn set_option(&mut self, target: Target, key: &'static str, value: Value) {
        match target {
            Target::Panel(View::Options(id)) | Target::Widget(id) => {
                if let Some(i) = self.host_by_id(id) {
                    self.hosts[i].saved.data.insert(key.into(), value);
                    self.draw(i);
                }
            }
            Target::Panel(View::Gallery) => {
                self.pref_data.insert(key.into(), value);
                self.apply_prefs();
            }
        }
        self.save_soon();
        self.panels.iter().for_each(|p| invalidate(p.hwnd));
    }

    fn apply_prefs(&mut self) {
        self.prefs = Prefs::new(&self.pref_data);
        self.gfx.forget_previews();
        (0..self.hosts.len()).for_each(|i| self.draw(i));
        for p in &self.panels {
            self.style_title_bar(p.hwnd);
            invalidate(p.hwnd);
        }
        self.save_soon();
    }

    // --- Menus and commands ---

    fn widget_menu(&self, i: usize) -> Vec<Item> {
        let (id, saved, kind) = (self.hosts[i].id, &self.hosts[i].saved, self.hosts[i].kind);
        let size = |s: &Size| {
            let now = saved.dims == s.dims() && saved.zoom == 1.0;
            Item::Command(s.name(), now, Command::Resize(id, *s))
        };
        vec![
            Item::Command("Options…", false, Command::Options(id)),
            Item::Command("Resize or remove…", false, Command::Arrange(id)),
            Item::Submenu("Size", kind.sizes.iter().map(size).collect()),
            Item::Line,
            Item::Command("Lock in place", saved.locked, Command::Lock(id)),
            Item::Command("Duplicate", false, Command::Duplicate(id)),
            Item::Line,
            Item::Command("Remove", false, Command::Remove(id)),
            Item::Line,
            // Also here because the tray icon can be hidden, or the whole taskbar replaced.
            Item::Command("Add widgets…", false, Command::Gallery),
            Item::Command("Settings…", false, Command::Settings),
            Item::Command("Quit Desktop Widgets", false, Command::Quit),
        ]
    }

    fn tray_menu(&self) -> Vec<Item> {
        let locked = !self.hosts.is_empty() && self.hosts.iter().all(|h| h.saved.locked);
        vec![
            Item::Command("Add widgets…", false, Command::Gallery),
            Item::Command("Change or remove widgets…", false, Command::Manage),
            Item::Command("Settings…", false, Command::Settings),
            Item::Line,
            Item::Command("Hide widgets", self.hidden, Command::ToggleHidden),
            Item::Command("Lock all in place", locked, Command::LockAll(!locked)),
            Item::Line,
            Item::Command("Quit", false, Command::Quit),
        ]
    }

    fn hide(&mut self, hidden: bool) {
        if self.hidden != hidden {
            self.hidden = hidden;
            for h in &self.hosts {
                let _ = unsafe { ShowWindow(h.hwnd, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE }) };
            }
            self.wake_all();
        }
    }

    /// Removes a widget for good.
    fn discard(&mut self, i: usize) {
        let host = self.hosts.remove(i);
        let _ = unsafe { DestroyWindow(host.hwnd) };
        self.panels.iter().for_each(|p| invalidate(p.hwnd));
        self.save_soon();
    }

    /// Brings back a widget that was just removed.
    fn restore(&mut self, i: usize) {
        self.hosts[i].removed = None;
        self.draw(i);
        self.panels.iter().for_each(|p| invalidate(p.hwnd));
        self.save_soon();
    }

    fn run(&mut self, command: Command) {
        let find = |app: &Self, id| app.host_by_id(id);
        match command {
            Command::Gallery | Command::Settings | Command::Manage => {
                self.open_panel(View::Gallery);
                if let Some(p) = self.panels.iter_mut().find(|p| p.view == View::Gallery) {
                    match command {
                        Command::Settings => p.show_settings(),
                        Command::Manage => p.show_placed(),
                        _ => p.show_widgets(),
                    }
                    invalidate(p.hwnd);
                }
            }
            Command::ToggleHidden => self.hide(!self.hidden),
            Command::LockAll(locked) => {
                self.hosts.iter_mut().for_each(|h| h.saved.locked = locked);
                self.refresh_controls();
            }
            Command::Quit => unsafe { PostQuitMessage(0) },
            Command::Options(id) => self.open_panel(View::Options(id)),
            Command::Arrange(id) => {
                self.arranging = Some((id, now_ms()));
                self.refresh_controls();
            }
            Command::Resize(id, size) => {
                if let Some(i) = find(self, id) {
                    (self.hosts[i].saved.dims, self.hosts[i].saved.zoom) = (size.dims(), 1.0);
                    self.draw(i);
                    self.place(i);
                }
            }
            Command::Lock(id) => {
                if let Some(i) = find(self, id) {
                    self.hosts[i].saved.locked ^= true;
                    self.draw(i);
                }
            }
            Command::Duplicate(id) => {
                if let Some(i) = find(self, id) {
                    let mut copy = self.hosts[i].saved.clone();
                    (copy.x, copy.y) = self.free_spot(&copy);
                    self.open_widget(copy);
                }
            }
            Command::Remove(id) => {
                if let Some(i) = find(self, id) {
                    self.hosts[i].removed = Some(now_ms() + UNDO_MS);
                    self.draw(i);
                    if let Some(p) = self.panels.iter().find(|p| p.view == View::Options(id)) {
                        dispatch(Input::Closed(p.hwnd));
                    }
                }
            }
            Command::SetOption(target, key, value) => self.set_option(target, key, value),
        }
        self.panels.iter().for_each(|p| invalidate(p.hwnd));
        self.save_soon();
    }

    // --- Saving ---

    /// Saves in a moment, so a burst of changes is written once.
    fn save_soon(&self) {
        win::timer(TIMER_SAVE, 1500);
    }

    fn save(&self) {
        let here = self.hosts.iter().filter(|h| h.removed.is_none()).map(|h| &h.saved);
        let widgets = here.chain(&self.unknown).cloned().collect();
        if let Err(e) = (Config { prefs: self.pref_data.clone(), widgets }).save() {
            self.tray.notify("Could not save your widgets", &e.to_string());
        }
    }
}
