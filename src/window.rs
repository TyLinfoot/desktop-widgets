//! The raw Windows side of the app: classes, window procedures, menus and small geometry helpers.
//! Window procedures only translate messages into [`Input`]s, so all decisions stay in `app`.

use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};

use crate::app::{Command, Input, dispatch};
use crate::arrange::Grip;
use crate::canvas::Hit;
use crate::tray::{WM_TRAY, app_icon};
use crate::widgets::Key;

pub const CONTROL_CLASS: PCWSTR = w!("DesktopWidgetsControl");
pub const WIDGET_CLASS: PCWSTR = w!("DesktopWidgetsWidget");
pub const PANEL_CLASS: PCWSTR = w!("DesktopWidgetsPanel");

/// A background job finished; `lparam` is a boxed `String` key.
const WM_JOB: u32 = WM_APP + 2;
/// Another copy was started, so show the gallery instead.
pub const WM_SHOW: u32 = WM_APP + 3;

pub const TIMER_TICK: usize = 1;
pub const TIMER_SAVE: usize = 2;
pub const TIMER_DESKTOP: usize = 3;
pub const TIMER_SCROLL: usize = 4;
pub const TIMER_DESKTOP_LATER: usize = 5;

/// The hidden window that owns timers and the tray icon. Worker threads post to it.
static CONTROL: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static EXPLORER_MESSAGE: Cell<u32> = const { Cell::new(0) };
    /// Set while the app itself changes the order of its windows.
    static RESTACKING: Cell<bool> = const { Cell::new(false) };
}

pub fn control() -> HWND {
    HWND(CONTROL.load(Ordering::Relaxed) as _)
}

/// Registers the window classes and creates the control window.
pub fn init(title: &str) -> Result<HWND> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        for (name, procedure) in [
            (CONTROL_CLASS, control_proc as unsafe extern "system" fn(_, _, _, _) -> _),
            (WIDGET_CLASS, widget_proc),
            (PANEL_CLASS, panel_proc),
        ] {
            let class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(procedure),
                hInstance: module.into(),
                hIcon: app_icon(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: name,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
        }
        EXPLORER_MESSAGE.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let control = create(CONTROL_CLASS, WS_EX_TOOLWINDOW, WS_POPUP, (0, 0, 0, 0), title)?;
        CONTROL.store(control.0 as isize, Ordering::Relaxed);
        Ok(control)
    }
}

pub fn create(
    class: PCWSTR,
    ex: WINDOW_EX_STYLE,
    style: WINDOW_STYLE,
    (x, y, w, h): (i32, i32, i32, i32),
    title: &str,
) -> Result<HWND> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        CreateWindowExW(
            ex,
            class,
            &HSTRING::from(title),
            style,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(module.into()),
            None,
        )
    }
}

/// Tells the main thread about a finished job. Called from worker threads.
pub fn job_done(key: String) {
    let key = Box::into_raw(Box::new(key));
    unsafe {
        if PostMessageW(Some(control()), WM_JOB, WPARAM(0), LPARAM(key as isize)).is_err() {
            drop(Box::from_raw(key));
        }
    }
}

pub extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    // Let the window order change first. After "Show desktop" is undone, Windows only puts the
    // desktop back behind everything once its animation ends, so look again after that.
    timer(TIMER_DESKTOP, 120);
    timer(TIMER_DESKTOP_LATER, 1000);
}

/// Starts or restarts one of the timers.
pub fn timer(id: usize, ms: u32) {
    unsafe { SetTimer(Some(control()), id, ms, None) };
}

pub fn stop_timer(id: usize) {
    let _ = unsafe { KillTimer(Some(control()), id) };
}

// --- Menus ---

pub enum Item {
    Line,
    Command(&'static str, bool, Command),
    Submenu(&'static str, Vec<Item>),
}

/// Shows a menu at the pointer and waits for a choice.
pub fn show_menu(items: &[Item]) -> Option<Command> {
    unsafe fn build(items: &[Item], commands: &mut Vec<Command>) -> Result<HMENU> {
        unsafe {
            let menu = CreatePopupMenu()?;
            for item in items {
                match item {
                    Item::Line => AppendMenuW(menu, MF_SEPARATOR, 0, None)?,
                    Item::Command(label, checked, command) => {
                        commands.push(command.clone());
                        let flags = if *checked { MF_CHECKED } else { MF_STRING };
                        AppendMenuW(menu, flags, commands.len(), &HSTRING::from(*label))?;
                    }
                    Item::Submenu(label, items) => {
                        let sub = build(items, commands)?;
                        AppendMenuW(menu, MF_POPUP, sub.0 as usize, &HSTRING::from(*label))?;
                    }
                }
            }
            Ok(menu)
        }
    }
    let mut commands = Vec::new();
    unsafe {
        let menu = build(items, &mut commands).ok()?;
        let p = cursor();
        // Without focus the menu would not close when clicking elsewhere.
        let _ = SetForegroundWindow(control());
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, p.x, p.y, None, control(), None);
        let _ = DestroyMenu(menu);
        commands.into_iter().nth((chosen.0 as usize).checked_sub(1)?)
    }
}

// --- Helpers ---

/// Hands memory that is no longer being used back to the rest of the PC.
pub fn release_memory() {
    let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

pub fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn rect_of(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
    r
}

/// Width and height of the part inside the frame.
pub fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    (r.right, r.bottom)
}

/// Pixels per 96-DPI unit on the window's monitor.
pub fn dpi_scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) }.max(48) as f32 / 96.0
}

pub fn cursor() -> POINT {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

pub fn shift_held() -> bool {
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}

pub fn invalidate(hwnd: HWND) {
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

pub fn restack(hwnd: HWND, after: HWND) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    RESTACKING.set(true);
    let _ = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags) };
    RESTACKING.set(false);
}

/// Puts widgets directly above the desktop, so that they are below every other window. "Show desktop"
/// lifts the desktop above other windows, and this then brings the widgets up with it.
pub fn settle(widgets: &[HWND]) {
    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(hwnd) };
        true.into()
    }
    let mut order: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut order as isize)) };
    let desktop = order.iter().position(|h| is_desktop(*h)).unwrap_or(order.len());
    let (above, strays) = strays(&order, desktop, widgets);
    let topmost = |h: HWND| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
    for hwnd in strays {
        match above {
            Some(above) if !topmost(above) => restack(hwnd, above),
            // Only always-on-top windows are above the desktop, so go to the front of the ordinary ones.
            _ => {
                restack(hwnd, HWND_TOPMOST);
                restack(hwnd, HWND_NOTOPMOST);
            }
        }
    }
}

/// Given all windows from front to back, finds the last one in front of the desktop that is not a
/// widget, and the widgets that are not between the two.
fn strays<T: Copy + PartialEq>(order: &[T], desktop: usize, widgets: &[T]) -> (Option<T>, Vec<T>) {
    let above = order[..desktop].iter().rposition(|h| !widgets.contains(h));
    let settled = &order[above.map_or(0, |i| i + 1)..desktop];
    (above.map(|i| order[i]), widgets.iter().filter(|w| !settled.contains(w)).copied().collect())
}

fn is_desktop(hwnd: HWND) -> bool {
    let mut name = [0u16; 16];
    let len = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
    let name = String::from_utf16_lossy(&name[..len]);
    matches!(name.as_str(), "Progman" | "WorkerW") && unsafe { IsWindowVisible(hwnd) }.as_bool()
}

pub fn move_to(hwnd: HWND, x: i32, y: i32) {
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    let _ = unsafe { SetWindowPos(hwnd, None, x, y, 0, 0, flags) };
}

/// Puts a finished frame on a layered window, optionally moving it in the same step.
pub fn show_frame(hwnd: HWND, dc: HDC, (w, h): (i32, i32), at: Option<POINT>) {
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    let (size, origin) = (SIZE { cx: w, cy: h }, POINT::default());
    let at = at.as_ref().map(|p| p as *const _);
    let _ = unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            at,
            Some(&size),
            Some(dc),
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    };
}

/// The usable part of the monitor nearest to `r`.
pub fn work_area(r: &RECT) -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut info) };
    info.rcWork
}

pub fn overlaps(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether every sampled point of the window is behind something else.
pub fn covered(hwnd: HWND) -> bool {
    let r = rect_of(hwnd);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    [(4, 4), (1, 4), (7, 4), (4, 1), (4, 7)].into_iter().all(|(x, y)| {
        let p = POINT { x: r.left + w * x / 8, y: r.top + h * y / 8 };
        unsafe { WindowFromPoint(p) != hwnd }
    })
}

/// Finds the topmost clickable area at a pixel position.
pub fn hit_at(hits: &[Hit], x: i32, y: i32, scale: f32) -> Option<Hit> {
    hits.iter().rev().find(|h| h.rect.contains(x as f32 / scale, y as f32 / scale)).copied()
}

pub fn set_pointer(grip: Option<Grip>, hot: bool) {
    let shape = match grip {
        Some(Grip { x, y: 0 }) if x != 0 => IDC_SIZEWE,
        Some(Grip { x: 0, .. }) => IDC_SIZENS,
        Some(g) if g.x == g.y => IDC_SIZENWSE,
        Some(_) => IDC_SIZENESW,
        None if hot => IDC_HAND,
        None => IDC_ARROW,
    };
    unsafe { SetCursor(LoadCursorW(None, shape).ok()) };
}

fn point(lp: LPARAM) -> (i32, i32) {
    (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32)
}

/// Asks for `WM_MOUSELEAVE` when the pointer goes.
fn track_leave(hwnd: HWND) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut track) };
}

fn wheel(wp: WPARAM) -> f32 {
    -((wp.0 >> 16) as i16 as f32) / 120.0
}

// --- Window procedures ---

extern "system" fn control_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if matches!(wp.0, TIMER_SAVE | TIMER_DESKTOP | TIMER_DESKTOP_LATER) {
                stop_timer(wp.0);
            }
            dispatch(match wp.0 {
                TIMER_TICK => Input::Tick,
                TIMER_SAVE => Input::Save,
                TIMER_SCROLL => Input::Scrolling,
                _ => Input::CheckDesktop,
            });
        }
        WM_JOB => dispatch(Input::JobDone(*unsafe { Box::from_raw(lp.0 as *mut String) })),
        WM_SHOW => dispatch(Input::Do(Command::Gallery)),
        WM_TRAY => match lp.0 as u32 {
            WM_LBUTTONUP => dispatch(Input::Do(Command::Gallery)),
            WM_RBUTTONUP => dispatch(Input::TrayMenu),
            _ => {}
        },
        WM_DISPLAYCHANGE => dispatch(Input::DisplayChanged),
        WM_SETTINGCHANGE if lp.0 != 0 => {
            let what = unsafe { PCWSTR(lp.0 as _).to_string() }.unwrap_or_default();
            if matches!(what.as_str(), "ImmersiveColorSet" | "intl") {
                dispatch(Input::SettingsChanged);
            }
        }
        WM_WTSSESSION_CHANGE => match wp.0 as u32 {
            WTS_SESSION_LOCK => dispatch(Input::SessionLocked(true)),
            WTS_SESSION_UNLOCK => dispatch(Input::SessionLocked(false)),
            _ => {}
        },
        WM_ENDSESSION if wp.0 != 0 => dispatch(Input::Save),
        // Sent by the installer.
        WM_CLOSE => dispatch(Input::Do(Command::Quit)),
        _ if msg != 0 && msg == EXPLORER_MESSAGE.get() => dispatch(Input::ExplorerRestarted),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn widget_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = point(lp);
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // Windows brings a window forward when it gets the keyboard, but widgets stay on the desktop.
        WM_WINDOWPOSCHANGING if !RESTACKING.get() => {
            unsafe { (*(lp.0 as *mut WINDOWPOS)).flags |= SWP_NOZORDER };
        }
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            dispatch(Input::Press(hwnd, x, y));
        }
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            dispatch(Input::Move(hwnd, x, y));
        }
        WM_MOUSELEAVE => dispatch(Input::Leave(hwnd)),
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            dispatch(Input::Release(hwnd, x, y));
        }
        WM_RBUTTONUP => dispatch(Input::Context(hwnd)),
        WM_MOUSEWHEEL => dispatch(Input::Wheel(hwnd, wheel(wp))),
        WM_DPICHANGED => dispatch(Input::Rescaled(hwnd)),
        WM_KEYDOWN => {
            let key = match VIRTUAL_KEY(wp.0 as u16) {
                VK_LEFT => Key::Left,
                VK_RIGHT => Key::Right,
                VK_UP => Key::Up,
                VK_DOWN => Key::Down,
                _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
            };
            dispatch(Input::Key(hwnd, key));
        }
        WM_CHAR => {
            let key = match char::from_u32(wp.0 as u32) {
                Some('\r') => Key::Enter,
                Some('\u{8}') => Key::Backspace,
                Some(ch) if !ch.is_control() => Key::Char(ch),
                _ => return LRESULT(0),
            };
            dispatch(Input::Key(hwnd, key));
        }
        // The app sets the pointer as it moves, and the default here would reset it.
        WM_SETCURSOR => return LRESULT(1),
        // Widgets are removed with their cross or menu, not with Alt+F4.
        WM_CLOSE => {}
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = point(lp);
    match msg {
        WM_PAINT => {
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            dispatch(Input::Paint(hwnd));
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            dispatch(Input::Press(hwnd, x, y));
        }
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            dispatch(Input::Move(hwnd, x, y));
        }
        WM_MOUSELEAVE => dispatch(Input::Leave(hwnd)),
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            dispatch(Input::Release(hwnd, x, y));
        }
        WM_MOUSEWHEEL => dispatch(Input::Wheel(hwnd, wheel(wp))),
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wp.0 as u32) {
                dispatch(Input::Key(hwnd, Key::Char(ch)));
            }
        }
        WM_SETCURSOR if lp.0 as u32 & 0xffff == HTCLIENT => return LRESULT(1),
        WM_GETMINMAXINFO => {
            let k = dpi_scale(hwnd);
            let info = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
            info.ptMinTrackSize = POINT { x: (440.0 * k) as i32, y: (420.0 * k) as i32 };
        }
        WM_DPICHANGED => {
            let r = unsafe { *(lp.0 as *const RECT) };
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
        }
        WM_CLOSE => dispatch(Input::Closed(hwnd)),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Rect;

    #[test]
    fn widgets_belong_right_above_the_desktop() {
        // Windows from front to back: an app, widgets 1 and 2, the desktop (0).
        assert_eq!(strays(&[9, 1, 2, 0], 3, &[1, 2]), (Some(9), vec![]));
        // One in front of an app has to go back.
        assert_eq!(strays(&[1, 9, 2, 0], 3, &[1, 2]), (Some(9), vec![1]));
        // "Show desktop" has put the desktop in front of an app and the widgets.
        assert_eq!(strays(&[8, 0, 9, 1, 2], 1, &[1, 2]), (Some(8), vec![1, 2]));
        assert_eq!(strays(&[0, 1], 0, &[1]), (None, vec![1]));
    }

    #[test]
    fn later_hits_win() {
        let hit = |id, w| Hit { rect: Rect::new(0.0, 0.0, w, 50.0), id, drag: false };
        let hits = [hit(1, 100.0), hit(2, 40.0)];
        assert_eq!(hit_at(&hits, 20, 20, 1.0).unwrap().id, 2);
        assert_eq!(hit_at(&hits, 140, 20, 2.0).unwrap().id, 1);
        assert!(hit_at(&hits, 300, 20, 1.0).is_none());
    }
}
