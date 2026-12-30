//! The two ordinary windows: the widget gallery (with app settings) and one widget's options.
//! This module draws them and turns input into [`Action`]s; `app` owns the windows.

use serde_json::{Value, json};
use windows::Win32::Foundation::HWND;

use crate::canvas::{Canvas, Hit, t};
use crate::geom::Rect;
use crate::icon;
use crate::options::{COMMON, Data, Opt, OptKind, PREFS, Prefs};
use crate::platform::{shell, sys::Sys};
use crate::store::Instance;
use crate::theme::{self, Color, Theme};
use crate::widgets::{self, Cx, GROUPS, Kind, Mem, Size};

const SEARCH: u32 = 1;
const CLEAR: u32 = 2;
const AUTOSTART: u32 = 3;
const DONE: u32 = 4;
const REMOVE: u32 = 5;
const QUIT: u32 = 6;
const LOCK: u32 = 7;
const SCROLLBAR: u32 = 8;
const UNDO: u32 = 9;
const SIZE: u32 = 50;
const NAV: u32 = 100;
const OPTION: u32 = 1_000;
const CARD: u32 = 100_000;
/// Rows of the "On my desktop" page: three buttons for each widget.
const PLACED: u32 = 200_000;

/// Room for the parts of one option.
const SPAN: u32 = 64;
/// Within a list option: its rows come first, then ideas, then the box for a new one.
const IDEAS: u32 = 30;
const NEW: u32 = 60;

const SIDEBAR: f32 = 190.0;
const TOAST_MS: u64 = 5000;
/// Pointer travel before pressing a card turns into dragging it out.
const CARRY_START: f32 = 6.0;

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Gallery,
    /// Options of the widget with this id.
    Options(u64),
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    All,
    Group(usize),
    Placed,
    Settings,
}

/// What some input asks the app to do.
pub enum Action {
    None,
    Add(&'static Kind),
    /// A card was dragged out of the window: put the widget under the pointer.
    Carry(&'static Kind),
    /// Point out a widget on the desktop.
    Find(u64),
    Options(u64),
    Remove(u64),
    /// Take back adding or removing this widget.
    Undo(u64),
    Resize(Size),
    ToggleLock,
    Set(&'static str, Value),
    Edit {
        id: u32,
        rect: Rect,
        text: String,
        hint: &'static str,
    },
    Pick {
        key: &'static str,
        folder: bool,
    },
    ToggleAutostart,
    Quit,
    Close,
}

/// What a window shows.
pub struct World<'a> {
    pub prefs: &'a Prefs,
    /// The settings being changed: the app's or one widget's.
    pub data: &'a Data,
    /// The widget whose options these are.
    pub widget: Option<&'a Instance>,
    /// Every widget on the desktop.
    pub placed: Vec<(u64, &'static Kind)>,
}

impl World<'_> {
    fn kind(&self) -> Option<&'static Kind> {
        widgets::find(&self.widget?.kind)
    }

    /// The options shown, in order.
    fn opts(&self) -> Vec<&'static Opt> {
        match self.kind() {
            Some(kind) => kind.opts.iter().chain(COMMON).collect(),
            None => PREFS.iter().collect(),
        }
    }
}

struct Toast {
    text: String,
    until: u64,
    undo: Option<u64>,
}

pub struct Panel {
    pub hwnd: HWND,
    pub view: View,
    pub hits: Vec<Hit>,
    /// Height the options need, for sizing their window.
    pub content: f32,
    hover: Option<u32>,
    pressed: Option<(Hit, f32, f32)>,
    /// A card being dragged, and where the pointer is.
    carry: Option<(&'static Kind, f32, f32)>,
    /// Current and wanted scroll offset, and the most there is.
    scroll: f32,
    scroll_to: f32,
    max_scroll: f32,
    search: String,
    page: Page,
    demo: Sys,
    toast: Option<Toast>,
}

fn matches(kind: &Kind, search: &str) -> bool {
    let text = format!("{} {}", kind.name, kind.about).to_lowercase();
    search.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

impl Panel {
    pub fn new(hwnd: HWND, view: View) -> Self {
        Self {
            hwnd,
            view,
            hits: Vec::new(),
            content: 0.0,
            hover: None,
            pressed: None,
            carry: None,
            scroll: 0.0,
            scroll_to: 0.0,
            max_scroll: 0.0,
            search: String::new(),
            page: Page::All,
            demo: Sys::demo(),
            toast: None,
        }
    }

    // --- Moving around ---

    fn go(&mut self, page: Page) {
        self.page = page;
        self.search.clear();
        (self.scroll, self.scroll_to) = (0.0, 0.0);
    }

    pub fn show_settings(&mut self) {
        self.go(Page::Settings);
    }

    pub fn show_placed(&mut self) {
        self.go(Page::Placed);
    }

    pub fn show_widgets(&mut self) {
        if matches!(self.page, Page::Settings | Page::Placed) {
            self.go(Page::All);
        }
    }

    pub fn toast(&mut self, text: String, undo: Option<u64>, now: u64) {
        self.toast = Some(Toast { text, until: now + TOAST_MS, undo });
    }

    pub fn wheel(&mut self, notches: f32) {
        self.scroll_to = (self.scroll_to + notches * 110.0).clamp(0.0, self.max_scroll);
    }

    /// Advances animations. Returns how long until the next step, if there is one.
    pub fn step(&mut self, now: u64) -> Option<u32> {
        let left = self.scroll_to - self.scroll;
        self.scroll = if left.abs() < 1.0 { self.scroll_to } else { self.scroll + left * 0.35 };
        if self.toast.as_ref().is_some_and(|t| t.until <= now) {
            self.toast = None;
        }
        if self.scroll != self.scroll_to {
            return Some(15);
        }
        self.toast.as_ref().map(|t| (t.until - now) as u32 + 10)
    }

    // --- Input ---

    pub fn press(&mut self, x: f32, y: f32, world: &World) -> Action {
        let Some(hit) = self.hit(x, y) else { return Action::None };
        self.pressed = Some((hit, x, y));
        if hit.drag { self.slide(hit, x, y, world) } else { Action::None }
    }

    /// Follows the pointer. Also says whether to redraw.
    pub fn moved(&mut self, x: f32, y: f32, inside: bool, world: &World) -> (bool, Action) {
        if let Some((hit, from_x, from_y)) = self.pressed {
            if hit.drag {
                return (true, self.slide(hit, x, y, world));
            }
            let far = (x - from_x).abs().max((y - from_y).abs()) >= CARRY_START;
            if let Some(kind) = card(hit.id)
                && (far || self.carry.is_some())
            {
                if !inside {
                    self.let_go();
                    return (true, Action::Carry(kind));
                }
                self.carry = Some((kind, x, y));
                return (true, Action::None);
            }
        }
        let hover = self.hit(x, y).map(|h| h.id);
        (std::mem::replace(&mut self.hover, hover) != hover, Action::None)
    }

    pub fn leave(&mut self) {
        self.hover = None;
    }

    pub fn is_hot(&self) -> bool {
        self.hover.is_some()
    }

    fn let_go(&mut self) {
        self.pressed = None;
        self.carry = None;
    }

    pub fn release(&mut self, x: f32, y: f32, world: &World) -> Action {
        let pressed = self.pressed;
        let carried = self.carry.is_some();
        self.let_go();
        match (pressed, self.hit(x, y)) {
            (Some((down, ..)), Some(up)) if down.id == up.id && !up.drag && !carried => self.click(up, world),
            _ => Action::None,
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|h| h.rect.contains(x, y)).copied()
    }

    /// Dragging the scrollbar or a slider.
    fn slide(&mut self, hit: Hit, x: f32, y: f32, world: &World) -> Action {
        let r = hit.rect;
        if hit.id == SCROLLBAR {
            let thumb = thumb(r.h, self.max_scroll);
            let part = (y - r.y - thumb / 2.0) / (r.h - thumb).max(1.0);
            self.scroll_to = part.clamp(0.0, 1.0) * self.max_scroll;
            self.scroll = self.scroll_to;
            return Action::None;
        }
        let opt = world.opts()[((hit.id - OPTION) / SPAN) as usize];
        let OptKind::Percent { min, max, .. } = opt.kind else { return Action::None };
        let part = ((x - r.x - 7.0) / (r.w - 14.0)).clamp(0.0, 1.0);
        // Steps of five are fine enough, and easy to hit again.
        let value = ((min as f32 + (max - min) as f32 * part) / 5.0).round() as i32 * 5;
        match value == opt.percent(world.data) {
            true => Action::None,
            false => Action::Set(opt.key, json!(value.clamp(min, max))),
        }
    }

    fn click(&mut self, hit: Hit, world: &World) -> Action {
        match hit.id {
            SEARCH => return self.edit_search(hit.rect),
            CLEAR => self.go(self.page),
            AUTOSTART => return Action::ToggleAutostart,
            QUIT => return Action::Quit,
            DONE => return Action::Close,
            LOCK => return Action::ToggleLock,
            REMOVE => {
                if let View::Options(id) = self.view {
                    return Action::Remove(id);
                }
            }
            UNDO => {
                if let Some(id) = self.toast.take().and_then(|t| t.undo) {
                    return Action::Undo(id);
                }
            }
            SIZE..NAV => {
                let sizes = world.kind().map_or(&[][..], |k| k.sizes);
                return sizes.get((hit.id - SIZE) as usize).map_or(Action::None, |s| Action::Resize(*s));
            }
            NAV..OPTION => {
                if let Some((page, ..)) = pages(0).nth((hit.id - NAV) as usize) {
                    self.go(page);
                }
            }
            OPTION..CARD => {
                let id = hit.id - OPTION;
                return click_option(world.opts()[(id / SPAN) as usize], id % SPAN, hit, world.data);
            }
            CARD..PLACED => return card(hit.id).map_or(Action::None, Action::Add),
            id => {
                let id = id - PLACED;
                if let Some((widget, _)) = world.placed.get((id / 3) as usize) {
                    return match id % 3 {
                        0 => Action::Find(*widget),
                        1 => Action::Options(*widget),
                        _ => Action::Remove(*widget),
                    };
                }
            }
        }
        Action::None
    }

    fn edit_search(&self, rect: Rect) -> Action {
        Action::Edit { id: SEARCH, rect, text: self.search.clone(), hint: "Search widgets" }
    }

    /// A key pressed outside any text box: Escape leaves, letters start a search.
    pub fn key(&mut self, ch: char) -> Action {
        match ch {
            '\u{1b}' if !self.search.is_empty() => {
                self.go(self.page);
                Action::None
            }
            '\u{1b}' => Action::Close,
            _ if ch.is_control() => Action::None,
            _ => self.hits.iter().find(|h| h.id == SEARCH).map_or(Action::None, |h| self.edit_search(h.rect)),
        }
    }

    pub fn typed(&mut self, id: u32, text: &str, done: bool, world: &World) -> Action {
        let text = text.trim();
        if id == SEARCH {
            if self.search != text {
                self.search = text.to_owned();
                (self.scroll, self.scroll_to) = (0.0, 0.0);
            }
        } else if done && id >= OPTION {
            let opt = world.opts()[((id - OPTION) / SPAN) as usize];
            if !matches!(opt.kind, OptKind::List { .. }) {
                return Action::Set(opt.key, json!(text));
            }
            if !text.is_empty() {
                return add_to(opt, text, world.data);
            }
        }
        Action::None
    }

    // --- Drawing ---

    pub fn draw(&mut self, c: &mut Canvas, world: &World) {
        let paper = Color::hex(if c.th.dark { 0x1c1f26 } else { 0xf3f4f6 });
        c.fill(c.bounds(), 0.0, paper);
        match world.widget.zip(world.kind()) {
            Some((widget, kind)) => self.draw_options(c, kind, widget),
            None => self.draw_gallery(c, world),
        }
    }

    /// Draws `rows` in a scrolling column; it returns where it ended.
    fn scrolled(&mut self, c: &mut Canvas, r: Rect, rows: impl FnOnce(&mut Self, &mut Canvas, f32) -> f32) {
        let mut end = 0.0;
        c.clip(r, |c| end = rows(self, c, r.y - self.scroll) + self.scroll);
        self.content = end - r.y;
        self.limit_scroll(c, r, self.content);
    }

    fn limit_scroll(&mut self, c: &mut Canvas, r: Rect, content: f32) {
        self.max_scroll = (content - r.h).max(0.0);
        self.scroll_to = self.scroll_to.min(self.max_scroll);
        self.scroll = self.scroll.min(self.max_scroll);
        if self.max_scroll > 0.0 {
            let track = Rect::new(c.w - 16.0, r.y, 16.0, r.h);
            let h = thumb(r.h, self.max_scroll);
            let y = r.y + (r.h - h) * self.scroll / self.max_scroll;
            let hot = self.hover == Some(SCROLLBAR);
            let w = if hot { 7.0 } else { 4.0 };
            c.fill(Rect::new(c.w - 5.0 - w, y, w, h), w / 2.0, c.th.dim.alpha(if hot { 0.8 } else { 0.5 }));
            c.hit_drag(track, SCROLLBAR);
        }
    }

    fn draw_options(&mut self, c: &mut Canvas, kind: &'static Kind, widget: &Instance) {
        let mut r = c.bounds().pad(24.0, 18.0);
        c.text(kind.name, r.cut_top(28.0), t(20.0).semibold());
        c.text(kind.about, r.cut_top(20.0), t(12.5).dim().fit());
        r.cut_top(14.0);
        let mut foot = r.cut_bottom(36.0);
        r.cut_bottom(12.0);
        let around = c.h - r.h;
        self.scrolled(c, r, |panel, c, mut y| {
            for (i, opt) in kind.opts.iter().chain(COMMON).enumerate() {
                y += draw_option(c, Rect::new(r.x, y, r.w, 0.0), opt, &widget.data, i, panel.hover) + 16.0;
            }
            y += draw_sizes(c, Rect::new(r.x, y, r.w, 0.0), kind, widget, panel.hover) + 14.0;
            switch(c, Rect::new(r.x, y, r.w, 30.0), "Lock in place", widget.locked, LOCK);
            y + 32.0
        });
        self.content += around;
        let done = foot.cut_right(110.0);
        c.primary(done, "Done", DONE);
        let remove = foot.cut_left(130.0);
        c.fill(remove, 8.0, c.th.bad.alpha(if self.hover == Some(REMOVE) { 0.28 } else { 0.16 }));
        c.text("Remove widget", remove, t(13.0).semibold().center().color(c.th.bad));
        c.hit(remove, REMOVE);
    }

    fn draw_gallery(&mut self, c: &mut Canvas, world: &World) {
        let mut r = c.bounds();
        // On a narrow window the names go and the icons stay.
        let narrow = c.w < 640.0;
        let mut side = r.cut_left(if narrow { 60.0 } else { SIDEBAR });
        c.fill(side, 0.0, c.th.track.alpha(0.05));
        side = side.pad(12.0, 14.0);
        let mut bottom = side.cut_bottom(70.0);
        for (i, (page, label, glyph)) in pages(world.placed.len()).enumerate() {
            let row = match page {
                Page::Placed | Page::Settings => &mut bottom,
                _ => &mut side,
            };
            let at = row.cut_top(34.0);
            row.cut_top(2.0);
            self.nav(c, at, &label, glyph, page, NAV + i as u32);
        }
        let body = r.pad(24.0, 18.0);
        match self.page {
            _ if !self.search.is_empty() => self.draw_cards(c, body, world),
            Page::Settings => self.draw_settings(c, body, world.data),
            Page::Placed => self.draw_placed(c, body, world),
            _ => self.draw_cards(c, body, world),
        }
        if let Some(toast) = &self.toast {
            let undo = if toast.undo.is_some() { 64.0 } else { 0.0 };
            let w = c.measure(&toast.text, t(13.0).semibold()) + 36.0 + undo;
            let mut at = Rect::new(r.cx() - w / 2.0, c.h - 60.0, w, 40.0);
            let paper = Color::hex(if c.th.dark { 0xf3f4f6 } else { 0x1b1e24 });
            c.fill(at, 20.0, paper);
            if toast.undo.is_some() {
                let mut button = at.cut_right(undo + 8.0);
                button.cut_right(8.0);
                c.fill(button.pad(0.0, 6.0), 14.0, paper.ink().alpha(0.14));
                c.text("Undo", button, t(13.0).semibold().center().color(paper.ink()));
                c.hit(button, UNDO);
            }
            c.text(&toast.text, at, t(13.0).semibold().center().color(paper.ink()));
        }
        if let Some((kind, x, y)) = self.carry {
            let (w, h) = kind.sizes[0].dims();
            let at = Rect::new(x - w * 0.35, y - h * 0.35, w * 0.7, h * 0.7);
            self.preview(c, at, kind, world.prefs);
        }
    }

    fn nav(&self, c: &mut Canvas, mut r: Rect, label: &str, glyph: char, page: Page, id: u32) {
        let selected = self.page == page && self.search.is_empty();
        if selected || self.hover == Some(id) {
            c.fill(r, 8.0, c.th.track);
        }
        c.hit(r, id);
        r.cut_left(5.0);
        let ink = if selected { c.th.accent } else { c.th.dim };
        c.icon(glyph, r.cut_left(26.0), 15.0, ink);
        r.cut_left(6.0);
        if r.w > 40.0 {
            c.text(label, r, if selected { t(13.0).semibold() } else { t(13.0) });
        }
    }

    fn draw_settings(&mut self, c: &mut Canvas, mut r: Rect, data: &Data) {
        c.text("Settings", r.cut_top(34.0), t(22.0).semibold());
        r.cut_top(14.0);
        let w = r.w.min(560.0);
        self.scrolled(c, r, |panel, c, mut y| {
            for (i, opt) in PREFS.iter().enumerate() {
                y += draw_option(c, Rect::new(r.x, y, w, 0.0), opt, data, i, panel.hover) + 18.0;
            }
            switch(c, Rect::new(r.x, y, w, 30.0), "Start with Windows", shell::autostart(), AUTOSTART);
            y += 46.0;
            let running = "Your widgets keep running when you close this window. To open it again, right-click any \
                           widget, start the app again, or click its icon near the Windows clock.";
            c.text(running, Rect::new(r.x, y, w, 36.0), t(12.5).dim().wrap().top());
            y += 44.0;
            let quit = Rect::new(r.x, y, 180.0, 32.0);
            c.fill(quit, 8.0, c.th.bad.alpha(if panel.hover == Some(QUIT) { 0.28 } else { 0.16 }));
            c.text("Quit Desktop Widgets", quit, t(13.0).semibold().center().color(c.th.bad));
            c.hit(quit, QUIT);
            y += 50.0;
            let about = concat!(
                "Desktop Widgets ",
                env!("CARGO_PKG_VERSION"),
                ". Free and open source under the MIT licence. Weather data by Open-Meteo.com."
            );
            c.text(about, Rect::new(r.x, y, w, 36.0), t(12.0).dim().wrap().top());
            y + 40.0
        });
    }

    fn draw_placed(&mut self, c: &mut Canvas, mut r: Rect, world: &World) {
        c.text("On my desktop", r.cut_top(34.0), t(22.0).semibold());
        let tip =
            "While this window is open, every widget has a red cross to remove it and handles to resize it.";
        c.text(tip, r.cut_top(22.0), t(12.5).dim().fit());
        r.cut_top(14.0);
        if world.placed.is_empty() {
            let text = "Nothing yet. Pick something from the list on the left.";
            c.text(text, Rect { h: 80.0, ..r }, t(14.0).dim().center());
        }
        self.scrolled(c, r, |panel, c, mut y| {
            for (i, (_, kind)) in world.placed.iter().enumerate() {
                let id = PLACED + i as u32 * 3;
                let mut row = Rect::new(r.x, y, r.w.min(640.0), 52.0);
                let hot = panel.hover.is_some_and(|h| (id..id + 3).contains(&h));
                c.fill(row, 10.0, c.th.track.alpha(if hot { 0.12 } else { 0.06 }));
                c.hit(row, id);
                row = row.pad(12.0, 8.0);
                let group = GROUPS.iter().find(|g| g.kinds.iter().any(|k| k.id == kind.id));
                c.icon(group.map_or(icon::GRID, |g| g.icon), row.cut_left(28.0), 16.0, c.th.accent);
                row.cut_left(8.0);
                for (part, glyph, label) in
                    [(2, icon::CLOSE, "Remove"), (1, icon::SETTINGS, "Options"), (0, icon::HOME, "Find")]
                {
                    let mut b = row.cut_right(86.0).center(86.0, 30.0);
                    row.cut_right(6.0);
                    let red = part == 2;
                    let over = panel.hover == Some(id + part);
                    let paper = if red { c.th.bad.alpha(0.14) } else { c.th.track };
                    c.fill(b, 8.0, if over { paper.alpha(paper.a * 1.9) } else { paper });
                    c.hit(b, id + part);
                    let ink = if red { c.th.bad } else { c.th.text };
                    c.icon(glyph, b.cut_left(28.0), 11.0, ink);
                    c.text(label, b, t(12.0).color(ink));
                }
                c.text(kind.name, row.cut_top(19.0), t(13.5).semibold().fit());
                c.text(kind.about, row, t(11.5).dim());
                y += 60.0;
            }
            y
        });
    }

    fn draw_cards(&mut self, c: &mut Canvas, mut r: Rect, world: &World) {
        let kinds = self.listed();
        let mut top = r.cut_top(34.0);
        let mut field = top.cut_right((top.w * 0.45).min(230.0));
        let title = match self.page {
            _ if !self.search.is_empty() => "Search results",
            Page::Group(i) => GROUPS[i].name,
            _ => "All widgets",
        };
        c.text(&format!("{title}  ({})", kinds.len()), top, t(22.0).semibold().fit());
        c.fill(field, 8.0, c.th.track.alpha(if self.hover == Some(SEARCH) { 0.2 } else { 0.11 }));
        c.icon(icon::SEARCH, field.cut_left(32.0), 13.0, c.th.dim);
        if !self.search.is_empty() {
            let clear = field.cut_right(30.0);
            c.icon(icon::CLOSE, clear, 11.0, c.th.dim);
            c.hit(clear, CLEAR);
        }
        let (hint, style) = match self.search.as_str() {
            "" => ("Type to search", t(13.0).dim()),
            s => (s, t(13.0)),
        };
        c.text(hint, field, style);
        c.hit(field, SEARCH);
        let tip = "Click a widget to add it, or drag it onto your desktop.";
        c.text(tip, r.cut_top(22.0), t(12.5).dim().fit());
        r.cut_top(12.0);

        const GAP: f32 = 14.0;
        const HEIGHT: f32 = 214.0;
        let cols = ((r.w + GAP) / (216.0 + GAP)).floor().max(1.0) as usize;
        let rows = kinds.len().div_ceil(cols);
        self.limit_scroll(c, r, rows as f32 * (HEIGHT + GAP) - GAP);
        if kinds.is_empty() {
            c.text("Nothing matches that search.", Rect { h: 80.0, ..r }, t(14.0).dim().center());
        }
        c.clip(r, |c| {
            for (i, &kind) in kinds.iter().enumerate() {
                let y = r.y - self.scroll + (i / cols) as f32 * (HEIGHT + GAP);
                if y + HEIGHT >= r.y && y <= r.bottom() {
                    let count = world.placed.iter().filter(|(_, k)| k.id == kind.id).count();
                    self.card(
                        c,
                        Rect { y, h: HEIGHT, ..r }.col(i % cols, cols, GAP),
                        kind,
                        count,
                        world.prefs,
                    );
                }
            }
        });
    }

    fn card(&self, c: &mut Canvas, r: Rect, kind: &'static Kind, count: usize, prefs: &Prefs) {
        let id = CARD + widgets::all().position(|k| k.id == kind.id).unwrap_or(0) as u32;
        let hot = self.hover == Some(id);
        c.fill(r, 12.0, c.th.track.alpha(if hot { 0.13 } else { 0.06 }));
        if hot {
            c.stroke(r, 12.0, c.th.accent.alpha(0.7), 1.5);
        }
        c.hit(r, id);
        let mut r = r.inset(10.0);
        self.preview(c, r.cut_top(124.0), kind, prefs);
        r.cut_top(8.0);
        let mut line = r.cut_top(24.0);
        let mut add = line.cut_right(56.0);
        line.cut_right(4.0);
        if count > 0 {
            let badge = line.cut_right(if count > 1 { 28.0 } else { 16.0 });
            if count > 1 {
                c.text(&format!("×{count}"), badge, t(11.0).semibold().accent().right());
            } else {
                c.icon(icon::CHECK, badge, 11.0, c.th.accent);
            }
            line.cut_right(3.0);
        }
        let ink = if hot { c.th.accent.ink() } else { c.th.text };
        c.fill(add, 7.0, if hot { c.th.accent } else { c.th.track });
        c.icon(icon::ADD, add.cut_left(22.0), 9.0, ink);
        c.text("Add", add, t(12.0).semibold().color(ink));
        c.text(kind.name, line, t(14.0).semibold().fit());
        r.cut_top(3.0);
        c.text(kind.about, r, t(11.5).dim().wrap().top().fit());
    }

    /// Draws a widget with sample content.
    fn preview(&self, c: &mut Canvas, at: Rect, kind: &'static Kind, prefs: &Prefs) {
        let (w, h) = kind.sizes[0].dims();
        let paper = Color::hex(if c.th.dark { 0x101217 } else { 0xffffff });
        let theme = Theme { background: paper, ..prefs.theme };
        c.inner_cached(kind.id, at, w, h, theme, |c| {
            let (mut data, mut mem) = (kind.sample_data(), Mem::default());
            let mut cx = Cx::new(kind, &mut data, &mut mem, &self.demo, prefs, true);
            c.fill(c.bounds(), 16.0, paper);
            (kind.draw)(c, &mut cx);
        });
    }

    fn listed(&self) -> Vec<&'static Kind> {
        match self.page {
            _ if !self.search.is_empty() => widgets::all().filter(|k| matches(k, &self.search)).collect(),
            Page::Group(i) => GROUPS[i].kinds.iter().collect(),
            _ => widgets::all().collect(),
        }
    }
}

/// The sidebar, top to bottom.
fn pages(placed: usize) -> impl Iterator<Item = (Page, String, char)> {
    let groups = GROUPS.iter().enumerate().map(|(i, g)| (Page::Group(i), g.name.to_owned(), g.icon));
    std::iter::once((Page::All, "All widgets".to_owned(), icon::GRID)).chain(groups).chain([
        (Page::Placed, format!("On my desktop ({placed})"), icon::HOME),
        (Page::Settings, "Settings".to_owned(), icon::SETTINGS),
    ])
}

fn card(id: u32) -> Option<&'static Kind> {
    (CARD..PLACED).contains(&id).then(|| widgets::all().nth((id - CARD) as usize))?
}

/// Length of the scrollbar's handle.
fn thumb(track: f32, max_scroll: f32) -> f32 {
    (track * track / (track + max_scroll)).max(36.0).min(track)
}

fn switch(c: &mut Canvas, mut r: Rect, label: &str, on: bool, id: u32) {
    c.hit(r, id);
    let knob = r.cut_right(42.0).center(42.0, 22.0);
    c.text(label, r, t(14.0));
    c.fill(knob, 11.0, if on { c.th.accent } else { c.th.track });
    let x = if on { knob.right() - 11.0 } else { knob.x + 11.0 };
    c.circle(x, knob.cy(), 8.0, if on { c.th.accent.ink() } else { c.th.dim });
}

/// Lays out buttons left to right, wrapping when full.
struct Flow {
    area: Rect,
    x: f32,
    y: f32,
}

impl Flow {
    fn new(area: Rect) -> Self {
        Self { area, x: area.x, y: area.y }
    }

    fn chip(&mut self, c: &mut Canvas, label: &str, on: bool, hot: bool, id: u32) {
        let w = c.measure(label, t(13.0)) + 24.0;
        if self.x + w > self.area.right() && self.x > self.area.x {
            (self.x, self.y) = (self.area.x, self.y + 36.0);
        }
        let r = Rect::new(self.x, self.y, w.min(self.area.w), 30.0);
        c.fill(r, 8.0, if on { c.th.accent } else { c.th.track.alpha(if hot { 0.22 } else { 0.11 }) });
        let style = t(13.0).center();
        c.text(label, r, if on { style.color(c.th.accent.ink()) } else { style });
        c.hit(r, id);
        self.x += w + 6.0;
    }

    fn bottom(&self) -> f32 {
        self.y + 30.0
    }
}

fn draw_sizes(c: &mut Canvas, r: Rect, kind: &Kind, widget: &Instance, hover: Option<u32>) -> f32 {
    let mut line = Rect { h: 20.0, ..r };
    let now = format!("{:.0} × {:.0} at {:.0}%", widget.dims.0, widget.dims.1, widget.zoom * 100.0);
    c.text(&now, line.cut_right(150.0), t(12.0).dim().right());
    c.text("Size", line, t(14.0));
    let mut flow = Flow::new(Rect { y: r.y + 26.0, ..r });
    for (i, size) in kind.sizes.iter().enumerate() {
        let on = widget.dims == size.dims() && widget.zoom == 1.0;
        let id = SIZE + i as u32;
        flow.chip(c, size.name(), on, hover == Some(id), id);
    }
    let tip = "Or drag the handles on the widget: corners scale it, sides change its shape.";
    c.text(tip, Rect::new(r.x, flow.bottom() + 5.0, r.w, 18.0), t(12.0).dim().fit());
    flow.bottom() + 23.0 - r.y
}

/// Draws one option at the top of `r` and returns its height.
fn draw_option(c: &mut Canvas, r: Rect, opt: &Opt, data: &Data, index: usize, hover: Option<u32>) -> f32 {
    let base = OPTION + index as u32 * SPAN;
    let mut label = Rect { h: 20.0, ..r };
    let field = Rect::new(r.x, r.y + 26.0, r.w, 34.0);
    let hot = |id| hover == Some(id);
    match opt.kind {
        OptKind::Toggle(_) => {
            switch(c, Rect { h: 30.0, ..r }, opt.label, opt.on(data), base);
            return 30.0;
        }
        OptKind::Percent { min, max, .. } => {
            let value = opt.percent(data);
            c.text(&format!("{value}%"), label.cut_right(60.0), t(13.0).semibold().right());
            c.text(opt.label, label, t(14.0));
            let slider = Rect { h: 24.0, ..field };
            c.slider(slider, (value - min) as f32 / (max - min) as f32, base);
            return 50.0;
        }
        _ => c.text(opt.label, label, t(14.0)),
    }
    let value = opt.text(data);
    match opt.kind {
        OptKind::Choice(items) if opt.key.ends_with("accent") => {
            let mut row = field;
            for (i, item) in items.iter().enumerate() {
                let id = base + i as u32;
                let dot = row.cut_left(34.0);
                let color = theme::accent(item).unwrap_or(c.th.dim);
                if *item == value || hot(id) {
                    c.circle(dot.cx(), dot.cy(), 14.0, c.th.track);
                }
                c.circle(dot.cx(), dot.cy(), 10.0, color);
                match i {
                    _ if *item == value => c.icon(icon::CHECK, dot, 11.0, color.ink()),
                    // The first choice follows another setting rather than being a colour.
                    0 => c.text("A", dot, t(11.0).bold().center().color(color.ink())),
                    _ => {}
                }
                c.hit(dot, id);
            }
        }
        OptKind::Choice(items) => {
            let mut flow = Flow::new(field);
            for (i, item) in items.iter().enumerate() {
                let id = base + i as u32;
                flow.chip(c, item, *item == value, hot(id), id);
            }
            return flow.bottom() - r.y;
        }
        OptKind::List { hint, ideas } => {
            let items = opt.list(data);
            let mut row = field;
            for (i, item) in items.iter().take(IDEAS as usize).enumerate() {
                let id = base + i as u32;
                let mut line = row;
                c.fill(line, 8.0, c.th.track.alpha(0.07));
                let cross = line.cut_right(34.0);
                c.icon(icon::CLOSE, cross, 11.0, if hot(id) { c.th.bad } else { c.th.dim });
                c.hit(cross, id);
                let known = ideas.iter().find(|(_, value)| value == item);
                c.text(known.map_or(item, |(name, _)| name), line.pad(10.0, 0.0), t(13.0));
                row.y += 38.0;
            }
            input(c, row, hint, true, hot(base + NEW), base + NEW);
            row.y += 40.0;
            let mut flow = Flow::new(row);
            let mut any = false;
            for (i, (name, value)) in ideas.iter().enumerate() {
                if !items.iter().any(|item| item == value) {
                    let id = base + IDEAS + i as u32;
                    flow.chip(c, &format!("+ {name}"), false, hot(id), id);
                    any = true;
                }
            }
            return if any { flow.bottom() } else { row.y - 6.0 } - r.y;
        }
        _ => {
            let hint = match opt.kind {
                OptKind::File => "Choose a file…",
                OptKind::Folder => "Choose a folder…",
                _ => "Click to type",
            };
            input(c, field, if value.is_empty() { hint } else { value }, value.is_empty(), hot(base), base);
        }
    }
    60.0
}

/// Something that looks like a text box.
fn input(c: &mut Canvas, r: Rect, text: &str, empty: bool, hot: bool, id: u32) {
    c.fill(r, 8.0, c.th.track.alpha(if hot { 0.17 } else { 0.11 }));
    c.stroke(r, 8.0, c.th.track, 1.0);
    c.text(text, r.pad(10.0, 0.0), if empty { t(13.0).dim() } else { t(13.0) });
    c.hit(r, id);
}

fn click_option(opt: &'static Opt, part: u32, hit: Hit, data: &Data) -> Action {
    let edit = |text: &str, hint| Action::Edit { id: hit.id, rect: hit.rect, text: text.into(), hint };
    match opt.kind {
        OptKind::Text(_) => edit(opt.text(data), ""),
        OptKind::Choice(items) => Action::Set(opt.key, json!(items[part as usize])),
        OptKind::Toggle(_) => Action::Set(opt.key, json!(!opt.on(data))),
        OptKind::Percent { .. } => Action::None,
        OptKind::File => Action::Pick { key: opt.key, folder: false },
        OptKind::Folder => Action::Pick { key: opt.key, folder: true },
        OptKind::List { hint, ideas } => match part {
            NEW => edit("", hint),
            IDEAS.. => add_to(opt, ideas[(part - IDEAS) as usize].1, data),
            i => {
                let mut items = opt.list(data);
                items.remove(i as usize);
                Action::Set(opt.key, json!(items))
            }
        },
    }
}

/// Adds to a list option, unless it is there already.
fn add_to(opt: &'static Opt, item: &str, data: &Data) -> Action {
    let mut items = opt.list(data);
    if !items.iter().any(|i| i == item) {
        items.push(item.to_owned());
    }
    Action::Set(opt.key, json!(items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Gfx;

    /// Presses everything on a page and collects the kinds of actions that come back.
    fn click_all(panel: &mut Panel, world: &World) -> Vec<Action> {
        let gfx = Gfx::new().unwrap();
        panel.hits = gfx.paint(1120, 760, 1.0, &world.prefs.theme, |c| panel.draw(c, world)).unwrap().hits;
        let hits = panel.hits.clone();
        let mut actions = Vec::new();
        for hit in hits.iter().filter(|h| !h.drag && !(NAV..OPTION).contains(&h.id) && h.id != CLEAR) {
            let (x, y) = (hit.rect.cx(), hit.rect.cy());
            actions.push(panel.press(x, y, world));
            actions.push(panel.release(x, y, world));
        }
        actions
    }

    #[test]
    fn every_page_draws_and_answers() {
        let data = Data::new();
        let prefs = Prefs::new(&data);
        let placed = widgets::all().take(3).enumerate().map(|(i, k)| (i as u64, k)).collect();
        let world = World { prefs: &prefs, data: &data, widget: None, placed };
        let mut panel = Panel::new(HWND::default(), View::Gallery);
        let added = |a: &Action| matches!(a, Action::Add(_));
        assert!(click_all(&mut panel, &world).iter().any(added));
        panel.show_placed();
        let actions = click_all(&mut panel, &world);
        assert_eq!(actions.iter().filter(|a| matches!(a, Action::Remove(_))).count(), 3);
        panel.show_settings();
        let actions = click_all(&mut panel, &world);
        assert!(actions.iter().any(|a| matches!(a, Action::Set("theme", _))));
    }

    #[test]
    fn every_widget_has_working_options() {
        let prefs = Prefs::new(&Data::new());
        for kind in widgets::all() {
            let widget = Instance::new(kind, kind.sizes[0]);
            let world = World { prefs: &prefs, data: &widget.data, widget: Some(&widget), placed: vec![] };
            let actions = click_all(&mut Panel::new(HWND::default(), View::Options(1)), &world);
            assert!(actions.iter().any(|a| matches!(a, Action::Remove(1))), "{}", kind.id);
            assert!(actions.iter().any(|a| matches!(a, Action::Resize(_))), "{}", kind.id);
        }
    }

    #[test]
    fn a_card_can_be_dragged_out() {
        let data = Data::new();
        let prefs = Prefs::new(&data);
        let world = World { prefs: &prefs, data: &data, widget: None, placed: vec![] };
        let mut panel = Panel::new(HWND::default(), View::Gallery);
        panel.hits = vec![Hit { rect: Rect::new(0.0, 0.0, 99.0, 99.0), id: CARD, drag: false }];
        panel.press(50.0, 50.0, &world);
        assert!(matches!(panel.moved(60.0, 50.0, true, &world).1, Action::None));
        assert!(
            matches!(panel.moved(-9.0, 50.0, false, &world).1, Action::Carry(k) if k.id == widgets::all().next().unwrap().id)
        );
        assert!(matches!(panel.release(50.0, 50.0, &world), Action::None));
    }
}
