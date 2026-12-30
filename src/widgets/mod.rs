//! The widget library.
//!
//! A widget is a [`Kind`]: a name, the sizes it supports and a function that draws it from
//! scratch each time. Most need nothing else. Interactive ones call [`Canvas::hit`] while
//! drawing and handle the [`Event`] that follows. See `CONTRIBUTING.md` for a walkthrough.

use std::any::Any;
use std::cell::Cell;
use std::time::Duration;

use serde_json::Value;

use crate::canvas::Canvas;
use crate::geom::Rect;
use crate::icon;
use crate::jobs::{self, Fetched};
use crate::options::{Data, Opt, Prefs};
use crate::platform::{http, shell, sys::Sys};
use crate::time::{self, DateTime};

mod ai;
mod calendar;
mod clocks;
mod games;
mod media;
pub(crate) mod parts;
mod productivity;
mod scenes;
mod system;
mod timers;
pub(crate) mod tools;
mod weather;
mod web;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Mini,
    Small,
    Strip,
    Wide,
    Tall,
    Large,
}

impl Size {
    pub const ALL: [Self; 6] = [Self::Mini, Self::Small, Self::Strip, Self::Wide, Self::Tall, Self::Large];

    /// Gap between neighbouring widgets. Sizes are chosen so they tile with it.
    pub const GAP: f32 = 16.0;

    /// Width and height in 96-DPI units.
    pub const fn dims(self) -> (f32, f32) {
        match self {
            Self::Mini => (160.0, 72.0),
            Self::Small => (160.0, 160.0),
            Self::Strip => (336.0, 72.0),
            Self::Wide => (336.0, 160.0),
            Self::Tall => (160.0, 336.0),
            Self::Large => (336.0, 336.0),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Mini => "Mini",
            Self::Small => "Small",
            Self::Strip => "Strip",
            Self::Wide => "Wide",
            Self::Tall => "Tall",
            Self::Large => "Large",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|z| z.name() == s)
    }
}

/// How often a widget redraws on its own. It also redraws after input and when data arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Every {
    Never,
    /// On the minute.
    Minute,
    /// On the second.
    Second,
    Ms(u32),
}

pub enum Event<'a> {
    /// A press on the area with this id. `at` is the position within it, 0 to 1 on each axis.
    Click { id: u32, rect: Rect, at: (f32, f32) },
    /// Text typed after [`Cx::edit`]. `enter` is false if it ended by clicking elsewhere.
    Text { id: u32, text: &'a str, enter: bool },
    /// A key, for widgets made with [`Kind::keys`].
    Key(Key),
    /// Wheel movement in notches; positive is down.
    Scroll(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Enter,
    Backspace,
    Char(char),
}

/// The id of a [`header`](parts::header)'s gear. The app opens the options itself.
pub const OPTIONS: u32 = u32::MAX - 100;

pub type Draw = fn(&mut Canvas, &mut Cx);
pub type Handle = fn(&mut Cx, Event);

pub struct Kind {
    /// Saved in configs, so never change or reuse one.
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// The first is the default.
    pub sizes: &'static [Size],
    pub every: Every,
    pub opts: &'static [Opt],
    /// Example content for the gallery, as a JSON object.
    pub sample: &'static str,
    /// Keeps running while covered by other windows, for timers and alarms.
    pub background: bool,
    /// Takes the keyboard when clicked.
    pub keys: bool,
    pub draw: Draw,
    pub event: Option<Handle>,
}

impl Kind {
    const fn new(
        id: &'static str,
        name: &'static str,
        about: &'static str,
        sizes: &'static [Size],
        draw: Draw,
    ) -> Self {
        Self {
            id,
            name,
            about,
            sizes,
            every: Every::Never,
            opts: &[],
            sample: "{}",
            background: false,
            keys: false,
            draw,
            event: None,
        }
    }
    const fn every(self, every: Every) -> Self {
        Self { every, ..self }
    }
    const fn opts(self, opts: &'static [Opt]) -> Self {
        Self { opts, ..self }
    }
    const fn sample(self, sample: &'static str) -> Self {
        Self { sample, ..self }
    }
    const fn background(self) -> Self {
        Self { background: true, ..self }
    }
    const fn keys(self) -> Self {
        Self { keys: true, ..self }
    }
    const fn on(self, event: Handle) -> Self {
        Self { event: Some(event), ..self }
    }

    /// The nearest size this widget can be drawn at: any that holds one of its own sizes.
    pub fn fit(&self, w: f32, h: f32) -> (f32, f32) {
        const MOST: f32 = 1000.0;
        let grow = |s: &Size| (w.clamp(s.dims().0, MOST), h.clamp(s.dims().1, MOST));
        let off = |(a, b): (f32, f32)| (a - w).abs() + (b - h).abs();
        let sizes = self.sizes.iter().map(grow);
        sizes.min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or((w, h))
    }

    pub fn sample_data(&self) -> Data {
        serde_json::from_str(self.sample).unwrap_or_default()
    }
}

pub struct Group {
    pub name: &'static str,
    pub icon: char,
    pub kinds: &'static [Kind],
}

pub const GROUPS: &[Group] = &[
    Group { name: "Clocks", icon: icon::CLOCK, kinds: clocks::KINDS },
    Group { name: "Timers", icon: icon::TIMER, kinds: timers::KINDS },
    Group { name: "Calendar", icon: icon::CALENDAR, kinds: calendar::KINDS },
    Group { name: "Productivity", icon: icon::CHECK, kinds: productivity::KINDS },
    Group { name: "Weather", icon: icon::CLOUD, kinds: weather::KINDS },
    Group { name: "AI limits", icon: icon::BRAIN, kinds: ai::KINDS },
    Group { name: "System", icon: icon::CHIP, kinds: system::KINDS },
    Group { name: "Media", icon: icon::MUSIC, kinds: media::KINDS },
    Group { name: "News & web", icon: icon::GLOBE, kinds: web::KINDS },
    Group { name: "Tools", icon: icon::TOOLS, kinds: tools::KINDS },
    Group { name: "Games", icon: icon::GAME, kinds: games::KINDS },
    Group { name: "Scenes", icon: icon::STAR, kinds: scenes::KINDS },
];

pub fn all() -> impl Iterator<Item = &'static Kind> {
    GROUPS.iter().flat_map(|g| g.kinds)
}

pub fn find(id: &str) -> Option<&'static Kind> {
    all().find(|k| k.id == id)
}

/// Memory a widget keeps while running but does not save, such as a game board.
#[derive(Default)]
pub struct Mem(Option<Box<dyn Any>>);

impl Mem {
    pub fn of<T: Default + 'static>(&mut self) -> &mut T {
        if !self.0.as_ref().is_some_and(|m| m.is::<T>()) {
            self.0 = Some(Box::new(T::default()));
        }
        self.0.as_mut().and_then(|m| m.downcast_mut()).expect("just set")
    }
}

/// A request to type over part of the widget.
pub struct Edit {
    pub id: u32,
    pub rect: Rect,
    pub text: String,
    /// Shown while the box is empty.
    pub hint: &'static str,
    pub multiline: bool,
}

/// What a widget asked for while it ran.
#[derive(Default)]
pub struct Requests {
    pub wake: Option<u32>,
    pub jobs: Vec<String>,
    pub edit: Option<Edit>,
    pub notify: Option<(String, String)>,
    pub pref: Option<(&'static str, Value)>,
    /// A short message shown over the widget.
    pub flash: Option<String>,
    /// Opens the picture or folder picker for an option.
    pub pick: Option<(&'static str, bool)>,
    pub options: bool,
    /// How many times [`Cx::act`] was used, so tests can tell that a click did something.
    pub acts: Cell<u32>,
    pub changed: bool,
}

/// Everything a widget can see and do.
pub struct Cx<'a> {
    pub now: DateTime,
    pub prefs: &'a Prefs,
    pub sys: &'a Sys,
    pub mem: &'a mut Mem,
    /// True in the gallery, where nothing may touch the network or this PC's data.
    pub preview: bool,
    pub requests: Requests,
    kind: &'static Kind,
    data: &'a mut Data,
}

impl<'a> Cx<'a> {
    pub fn new(
        kind: &'static Kind,
        data: &'a mut Data,
        mem: &'a mut Mem,
        sys: &'a Sys,
        prefs: &'a Prefs,
        preview: bool,
    ) -> Self {
        // A fixed time keeps previews and screenshots steady.
        let now =
            if preview { DateTime::parse("2026-06-17T10:09:36").expect("valid") } else { DateTime::local() };
        Self { now, prefs, sys, mem, preview, requests: Requests::default(), kind, data }
    }

    fn option(&self, key: &str) -> &'static Opt {
        self.kind.opts.iter().find(|o| o.key == key).expect("option declared by the widget")
    }

    /// The value of a text, choice, file or folder option.
    pub fn opt(&self, key: &str) -> &str {
        self.option(key).text(self.data)
    }

    pub fn opt_on(&self, key: &str) -> bool {
        self.option(key).on(self.data)
    }

    pub fn opt_list(&self, key: &str) -> Vec<String> {
        self.option(key).list(self.data)
    }

    /// A numeric option, limited to a range.
    pub fn opt_num(&self, key: &str, min: f64, max: f64) -> f64 {
        let text = self.opt(key);
        let number: String =
            text.trim().chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
        number.parse::<f64>().unwrap_or(min).clamp(min, max)
    }

    /// Saved content.
    pub fn get(&self, key: &str) -> &Value {
        self.data.get(key).unwrap_or(&Value::Null)
    }

    pub fn str(&self, key: &str) -> &str {
        self.get(key).as_str().unwrap_or("")
    }

    pub fn num(&self, key: &str) -> f64 {
        self.get(key).as_f64().unwrap_or(0.0)
    }

    pub fn int(&self, key: &str) -> i64 {
        self.num(key) as i64
    }

    /// Changes saved content; it is written to disk shortly after.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        if self.data.get(key) != Some(&value) {
            self.data.insert(key.to_owned(), value);
            self.requests.changed = true;
        }
    }

    /// Changes an app-wide setting.
    pub fn set_pref(&mut self, key: &'static str, value: impl Into<Value>) {
        self.requests.pref = Some((key, value.into()));
    }

    /// Redraws after `ms` at the latest.
    pub fn wake_in(&mut self, ms: u32) {
        self.requests.wake = Some(self.requests.wake.map_or(ms, |w| w.min(ms)));
    }

    /// Lets the user type over `rect`; the result arrives as [`Event::Text`].
    pub fn edit(&mut self, id: u32, rect: Rect, text: impl Into<String>) {
        self.requests.edit = Some(Edit { id, rect, text: text.into(), hint: "", multiline: false });
    }

    pub fn edit_lines(&mut self, id: u32, rect: Rect, text: impl Into<String>) {
        self.requests.edit = Some(Edit { id, rect, text: text.into(), hint: "", multiline: true });
    }

    /// Redraws when the second changes.
    pub fn wake_next_second(&mut self) {
        self.wake_in(1000 - self.now.ms);
    }

    /// Milliseconds since 1970, UTC.
    pub fn epoch_ms(&self) -> i64 {
        if self.preview { self.now.epoch_ms() } else { time::epoch_ms() }
    }

    /// Runs something that affects the PC. Everything that does must go through here, so that
    /// previews and tests are free of side effects.
    pub fn act(&self, effect: impl FnOnce()) {
        self.requests.acts.set(self.requests.acts.get() + 1);
        if !self.preview {
            effect();
        }
    }

    pub fn open_url(&self, url: &str) {
        self.act(|| shell::open_url(url));
    }

    /// Puts text on the clipboard.
    pub fn copy(&mut self, text: &str) {
        self.act(|| shell::copy(text));
        self.flash("Copied");
    }

    /// An empty box to type in, with a hint.
    pub fn ask(&mut self, id: u32, rect: Rect, hint: &'static str) {
        self.requests.edit = Some(Edit { id, rect, text: String::new(), hint, multiline: false });
    }

    /// Shows a short message over the widget, for actions with nothing else to show for them.
    pub fn flash(&mut self, text: impl Into<String>) {
        self.requests.flash = Some(text.into());
    }

    /// Lets the user choose a file or folder for an option.
    pub fn pick(&mut self, key: &'static str, folder: bool) {
        self.requests.pick = Some((key, folder));
    }

    /// Opens this widget's options.
    pub fn options(&mut self) {
        self.requests.options = true;
    }

    /// Shows a Windows notification.
    pub fn notify(&mut self, title: &str, body: &str) {
        self.requests.notify = Some((title.into(), body.into()));
    }

    /// The cached result of `work`, refreshed in the background once older than `secs`.
    /// Previews get `sample` instead.
    pub fn job(
        &mut self,
        key: &str,
        secs: u64,
        sample: &str,
        work: impl FnOnce() -> Option<Value> + Send + 'static,
    ) -> Fetched {
        if self.preview {
            return serde_json::from_str(sample).map_or(Fetched::Failed, |v: Value| Fetched::Ready(v.into()));
        }
        if !self.requests.jobs.iter().any(|k| k == key) {
            self.requests.jobs.push(key.to_owned());
        }
        self.wake_in(secs as u32 * 1000 + 50);
        jobs::get(key, Duration::from_secs(secs), work)
    }

    /// A JSON document from the web, shared between all widgets that use the same address.
    pub fn json(&mut self, url: &str, secs: u64, sample: &str) -> Fetched {
        let address = url.to_owned();
        self.job(url, secs, sample, move || http::get_json(&address))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{Gfx, Hit};
    use std::collections::HashSet;

    #[test]
    fn library_is_well_formed() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for k in all() {
            assert!(ids.insert(k.id), "duplicate id {}", k.id);
            assert!(names.insert(k.name), "duplicate name {}", k.name);
            assert!(!k.sizes.is_empty() && !k.about.is_empty(), "{} is incomplete", k.id);
            assert!(serde_json::from_str::<Data>(k.sample).is_ok(), "{} has a bad sample", k.id);
        }
        assert!(ids.len() >= 100, "only {} widgets", ids.len());
    }

    /// What a click can change, so that one which changes nothing can be caught.
    struct Bench {
        gfx: Gfx,
        sys: Sys,
        prefs: Prefs,
    }

    impl Bench {
        fn new() -> Self {
            Self { gfx: Gfx::new().unwrap(), sys: Sys::demo(), prefs: Prefs::new(&Data::new()) }
        }

        fn draw(&self, kind: &'static Kind, data: &mut Data, mem: &mut Mem, dims: (f32, f32)) -> Vec<Hit> {
            let mut cx = Cx::new(kind, data, mem, &self.sys, &self.prefs, true);
            let (w, h) = (dims.0 as i32, dims.1 as i32);
            let frame = self.gfx.paint(w, h, 1.0, &self.prefs.theme, |c| {
                c.hovered = true;
                (kind.draw)(c, &mut cx)
            });
            frame.unwrap_or_else(|e| panic!("{} failed to draw: {e}", kind.id)).hits
        }

        fn pixels(&self, dims: (f32, f32)) -> Vec<u32> {
            self.gfx.pixels(dims.0 as i32, dims.1 as i32)
        }

        fn send(&self, kind: &'static Kind, data: &mut Data, mem: &mut Mem, event: Event) -> Requests {
            let mut cx = Cx::new(kind, data, mem, &self.sys, &self.prefs, true);
            (kind.event.unwrap())(&mut cx, event);
            cx.requests
        }
    }

    fn click(hit: &Hit) -> Event<'static> {
        Event::Click { id: hit.id, rect: hit.rect, at: (0.4, 0.6) }
    }

    /// Draws everything at every size and some odd ones, clicks everything clickable, then
    /// types, presses keys and scrolls.
    #[test]
    fn every_widget_survives_use() {
        const THREADS: usize = 4;
        std::thread::scope(|s| {
            for n in 0..THREADS {
                s.spawn(move || survive(all().skip(n).step_by(THREADS)));
            }
        });
    }

    fn survive(kinds: impl Iterator<Item = &'static Kind>) {
        let b = Bench::new();
        for kind in kinds {
            let named = kind.sizes.iter().map(|s| s.dims());
            let odd =
                [(0.0, 0.0), (250.0, 110.0), (420.0, 230.0), (230.0, 700.0), (900.0, 130.0), (999.0, 999.0)];
            for dims in named.chain(odd.map(|(w, h)| kind.fit(w, h))) {
                for mut data in [Data::new(), kind.sample_data()] {
                    let mut mem = Mem::default();
                    let mut hits = Vec::new();
                    for round in 0..3 {
                        if kind.event.is_some() {
                            for hit in &hits {
                                b.send(kind, &mut data, &mut mem, click(hit));
                            }
                            for id in 0..40 {
                                let text = ["", "12", "Buy milk 🥛"][round];
                                let enter = round == 1;
                                b.send(kind, &mut data, &mut mem, Event::Text { id, text, enter });
                            }
                            for key in [Key::Up, Key::Left, Key::Char('7'), Key::Backspace, Key::Enter] {
                                b.send(kind, &mut data, &mut mem, Event::Key(key));
                            }
                            b.send(kind, &mut data, &mut mem, Event::Scroll(1 - round as i32));
                        }
                        hits = b.draw(kind, &mut data, &mut mem, dims);
                        assert!(hits.is_empty() || kind.event.is_some(), "{} ignores clicks", kind.id);
                    }
                    let visible = b.pixels(dims).iter().any(|p| p >> 24 != 0);
                    assert!(visible, "{} draws nothing at {dims:?}", kind.id);
                }
            }
        }
    }

    /// Clicking anything clickable has to show for it: something changes on the card, a box or
    /// picker opens, a message appears, or something happens on the PC.
    #[test]
    fn no_click_goes_unanswered() {
        // Clicking these can rightly do nothing: wrong moves in games, and the choice already made.
        const QUIET: [&str; 12] = [
            "calculator",
            "2048",
            "color-picker",
            "fifteen",
            "minesweeper",
            "mood",
            "pairs",
            "pixel-pad",
            "simon",
            "snake",
            "stopwatch",
            "tic-tac-toe",
        ];
        let b = Bench::new();
        let mut dead = Vec::new();
        for kind in all().filter(|k| k.event.is_some() && !QUIET.contains(&k.id)) {
            for size in kind.sizes {
                for start in [Data::new(), kind.sample_data()] {
                    let hits = b.draw(kind, &mut start.clone(), &mut Mem::default(), size.dims());
                    let answered = |hit: &Hit| {
                        let (mut data, mut mem) = (start.clone(), Mem::default());
                        b.draw(kind, &mut data, &mut mem, size.dims());
                        let before = b.pixels(size.dims());
                        let r = b.send(kind, &mut data, &mut mem, click(hit));
                        let asked = r.edit.is_some() || r.flash.is_some() || r.pick.is_some() || r.options;
                        asked || r.acts.get() > 0 || r.pref.is_some() || {
                            b.draw(kind, &mut data, &mut mem, size.dims());
                            b.pixels(size.dims()) != before
                        }
                    };
                    // Dice may land the same way twice, but not again and again.
                    for hit in hits.iter().filter(|h| h.id != OPTIONS) {
                        if !(0..6).any(|_| answered(hit)) {
                            dead.push(format!("{} {} #{}", kind.id, size.name(), hit.id));
                        }
                    }
                }
            }
        }
        dead.dedup();
        assert!(dead.is_empty(), "clicks that do nothing: {dead:#?}");
    }
}
