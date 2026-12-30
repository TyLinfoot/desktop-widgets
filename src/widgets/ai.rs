//! AI usage limits, read from what the desktop apps record on this PC.
//! See `platform::ai` for exactly what is read, and what never is.

use serde_json::Value;

use super::parts::{Gauge, body, gauge, header, hint, percent};
use super::{Cx, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::jobs::Fetched;
use crate::platform::ai;
use crate::theme::Color;
use crate::time::{ago, span};

const SESSION: i64 = 300;
const WEEK: i64 = 10_080;

pub const KINDS: &[Kind] = &[
    Kind::new("ai-limits", "AI limits", "Claude and ChatGPT usage side by side.", &[Wide, Large, Tall], both)
        .every(Minute),
    Kind::new(
        "claude",
        "Claude limits",
        "5-hour and weekly usage from Claude desktop.",
        &[Wide, Small, Strip],
        claude,
    )
    .every(Minute),
    Kind::new(
        "claude-session",
        "Claude session",
        "How much of the 5-hour limit is used.",
        &[Small, Mini],
        claude_session,
    )
    .every(Minute),
    Kind::new(
        "claude-week",
        "Claude week",
        "How much of the weekly limit is used.",
        &[Small, Mini],
        claude_week,
    )
    .every(Minute),
    Kind::new(
        "claude-history",
        "Claude history",
        "Your recent usage as a chart.",
        &[Wide, Large],
        claude_history,
    )
    .every(Minute),
    Kind::new(
        "chatgpt",
        "ChatGPT limits",
        "Codex usage from the ChatGPT desktop app.",
        &[Wide, Small, Strip],
        chatgpt,
    )
    .every(Minute),
    Kind::new(
        "chatgpt-session",
        "ChatGPT session",
        "How much of the 5-hour limit is used.",
        &[Small, Mini],
        chatgpt_session,
    )
    .every(Minute),
    Kind::new(
        "chatgpt-week",
        "ChatGPT week",
        "How much of the weekly limit is used.",
        &[Small, Mini],
        chatgpt_week,
    )
    .every(Minute),
    Kind::new("ai-resets", "Limit resets", "When your ChatGPT limits refill.", &[Small, Wide], resets)
        .every(Minute),
];

#[derive(Clone, Copy, PartialEq)]
enum App {
    Claude,
    ChatGpt,
}

impl App {
    fn name(self) -> &'static str {
        if self == Self::Claude { "Claude" } else { "ChatGPT" }
    }

    fn color(self) -> Color {
        Color::hex(if self == Self::Claude { 0xd97757 } else { 0x19b38a })
    }

    fn missing(self) -> &'static str {
        match self {
            Self::Claude => "No usage found yet. Open the Claude desktop app and use it once.",
            Self::ChatGpt => "No usage found yet. Use Codex in the ChatGPT desktop app once.",
        }
    }
}

struct Window {
    minutes: i64,
    /// 0 to 1.
    used: f32,
    /// Seconds until it refills, when the app records that.
    resets_in: Option<i64>,
}

impl Window {
    fn name(&self) -> String {
        match self.minutes {
            WEEK => "Weekly".into(),
            m if m % 1440 == 0 => format!("{}-day", m / 1440),
            m => format!("{}-hour", m / 60),
        }
    }
}

struct Usage {
    windows: Vec<Window>,
    /// Seconds since the app wrote this.
    age: i64,
    history: Vec<(i64, f32, f32)>,
}

impl Usage {
    fn window(&self, minutes: i64) -> Option<&Window> {
        self.windows.iter().find(|w| w.minutes == minutes)
    }
}

fn load(cx: &mut Cx, app: App) -> Result<Usage, Fetched> {
    let fetched = match app {
        App::Claude => cx.job("ai/claude", 60, include_str!("samples/claude.json"), ai::claude),
        App::ChatGpt => cx.job("ai/chatgpt", 60, include_str!("samples/codex.json"), ai::codex),
    };
    match fetched {
        Fetched::Ready(v) => Ok(parse(&v, cx.epoch_ms())),
        state => Err(state),
    }
}

fn parse(v: &Value, now_ms: i64) -> Usage {
    let windows = v["windows"].as_array().into_iter().flatten().filter_map(|w| {
        let resets_in = w["resets"].as_i64().map(|r| r - now_ms / 1000);
        // Past its reset time, the recorded figure belongs to a window that has ended.
        let over = resets_in.is_some_and(|s| s <= 0);
        Some(Window {
            minutes: w["minutes"].as_i64()?,
            used: if over { 0.0 } else { (w["used"].as_f64()? / 100.0) as f32 },
            resets_in: resets_in.filter(|s| *s > 0),
        })
    });
    let point = |h: &Value| {
        Some((h[0].as_i64()?, h[1].as_f64().unwrap_or(0.0) as f32, h[2].as_f64().unwrap_or(0.0) as f32))
    };
    Usage {
        windows: windows.collect(),
        age: (now_ms - v["at"].as_i64().unwrap_or(now_ms)) / 1000,
        history: v["history"].as_array().into_iter().flatten().filter_map(point).collect(),
    }
}

/// Loads usage, or explains what is missing and returns `None`.
fn load_or_explain(c: &mut Canvas, cx: &mut Cx, app: App) -> Option<Usage> {
    match load(cx, app) {
        Ok(u) => Some(u),
        Err(Fetched::Loading) => {
            super::parts::waiting(c, icon::BRAIN, app.name(), &Fetched::Loading);
            None
        }
        Err(_) => {
            hint(c, icon::BRAIN, app.name(), app.missing(), None);
            None
        }
    }
}

fn note(usage: &Usage, w: &Window) -> String {
    match w.resets_in {
        Some(s) => format!("Resets in {}", span(s)),
        None => ago(usage.age),
    }
}

/// Normal colour until the limit gets close.
fn color(c: &Canvas, app: App, used: f32) -> Color {
    if used >= 0.75 { c.th.load(used) } else { app.color() }
}

fn rows(c: &mut Canvas, r: Rect, app: App, usage: &Usage) {
    for (i, w) in usage.windows.iter().take(2).enumerate() {
        let mut row = r.row(i, 2, 4.0);
        row = row.center(row.w, row.h.min(38.0));
        let mut line = row.cut_top(row.h - 9.0);
        c.text(&percent(w.used), line.cut_right(44.0), t(15.0).semibold().right());
        if c.w > 200.0 {
            c.text(&note(usage, w), line.cut_right(112.0), t(11.0).dim().right());
        }
        c.text(&w.name(), line, t(13.0));
        let color = color(c, app, w.used);
        c.bar(row.cut_bottom(7.0), w.used, color);
    }
}

fn section(c: &mut Canvas, mut r: Rect, app: App, usage: Result<Usage, Fetched>) {
    let mut title = r.cut_top(20.0);
    c.circle(title.x + 5.0, title.cy(), 5.0, app.color());
    title.cut_left(16.0);
    c.text(app.name(), title, t(13.0).semibold());
    match usage {
        Ok(u) => {
            let tight = r.w < 150.0;
            for (i, w) in u.windows.iter().take(2).enumerate() {
                let color = color(c, app, w.used);
                let label = if tight { w.name() } else { format!("{} · {}", w.name(), note(&u, w)) };
                super::parts::meter(c, r.row(i, 2, 2.0), &label, &percent(w.used), w.used, color);
            }
        }
        Err(Fetched::Loading) => c.text("Loading…", r, t(12.0).dim()),
        Err(_) => c.text(app.missing(), r, t(11.0).dim().wrap().top().fit()),
    }
}

fn both(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let side_by_side = c.w > 200.0 && c.h < 200.0;
    for (i, app) in [App::Claude, App::ChatGpt].into_iter().enumerate() {
        let part = if side_by_side { r.col(i, 2, 20.0) } else { r.row(i, 2, 16.0) };
        section(c, part, app, load(cx, app));
    }
}

fn overview(c: &mut Canvas, cx: &mut Cx, app: App) {
    let Some(usage) = load_or_explain(c, cx, app) else { return };
    let r = header(c, icon::BRAIN, app.name());
    rows(c, r, app, &usage);
}

fn single(c: &mut Canvas, cx: &mut Cx, app: App, minutes: i64) {
    let Some(usage) = load_or_explain(c, cx, app) else { return };
    let Some(w) = usage.window(minutes) else {
        return hint(c, icon::BRAIN, app.name(), "Your plan has no such limit right now.", None);
    };
    let title = format!("{} {}", app.name(), w.name().to_lowercase());
    let (value, note) = (percent(w.used), note(&usage, w));
    let color = color(c, app, w.used);
    gauge(
        c,
        Gauge { glyph: icon::BRAIN, title: &title, fraction: w.used, value: &value, note: &note, color },
    );
}

fn claude(c: &mut Canvas, cx: &mut Cx) {
    overview(c, cx, App::Claude);
}

fn claude_session(c: &mut Canvas, cx: &mut Cx) {
    single(c, cx, App::Claude, SESSION);
}

fn claude_week(c: &mut Canvas, cx: &mut Cx) {
    single(c, cx, App::Claude, WEEK);
}

fn chatgpt(c: &mut Canvas, cx: &mut Cx) {
    overview(c, cx, App::ChatGpt);
}

fn chatgpt_session(c: &mut Canvas, cx: &mut Cx) {
    single(c, cx, App::ChatGpt, SESSION);
}

fn chatgpt_week(c: &mut Canvas, cx: &mut Cx) {
    single(c, cx, App::ChatGpt, WEEK);
}

fn claude_history(c: &mut Canvas, cx: &mut Cx) {
    let Some(usage) = load_or_explain(c, cx, App::Claude) else { return };
    let mut r = header(c, icon::BRAIN, "Claude history");
    let mut key = r.cut_bottom(18.0);
    let (session, week) = (App::Claude.color(), c.th.dim);
    c.text(&ago(usage.age), key.cut_right(100.0), t(11.0).dim().right());
    for (label, ink) in [("5-hour", session), ("Weekly", week)] {
        let mut part = key.cut_left(62.0);
        c.circle(part.cut_left(12.0).x + 4.0, part.cy(), 4.0, ink);
        c.text(label, part, t(11.0).dim());
    }
    r.cut_bottom(6.0);
    let (Some(first), Some(last)) = (usage.history.first(), usage.history.last()) else { return };
    // Placed by time, because the app only records while it is open.
    let long = (last.0 - first.0).max(1) as f32;
    let at = |ms: i64, v: f32| {
        let x = r.x + r.w * (ms - first.0) as f32 / long;
        (x, r.bottom() - r.h * (v / 100.0).clamp(0.0, 1.0))
    };
    for level in [0.0, 50.0, 100.0] {
        c.line(at(first.0, level), at(last.0, level), c.th.track, 1.0);
    }
    let weekly: Vec<_> = usage.history.iter().map(|h| at(h.0, h.2)).collect();
    let sessions: Vec<_> = usage.history.iter().map(|h| at(h.0, h.1)).collect();
    c.polyline(&weekly, week, 1.75);
    c.polyline(&sessions, session, 2.0);
}

fn resets(c: &mut Canvas, cx: &mut Cx) {
    let Some(usage) = load_or_explain(c, cx, App::ChatGpt) else { return };
    let r = header(c, icon::REFRESH, "ChatGPT resets in");
    for (i, w) in usage.windows.iter().take(2).enumerate() {
        let mut cell = if c.w > 200.0 { r.col(i, 2, 12.0) } else { r.row(i, 2, 4.0) };
        c.text(&w.name(), cell.cut_top(18.0), t(12.0).dim());
        let text = w.resets_in.map_or("Ready".into(), span);
        c.text(&text, cell, t(24.0).semibold().fit());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_window_past_its_reset_counts_as_empty() {
        let v = json!({"at": 0, "windows": [
            {"minutes": 300, "used": 95.0, "resets": 100},
            {"minutes": 10080, "used": 40.0, "resets": 9_000},
        ]});
        let usage = parse(&v, 1_000_000);
        assert_eq!(usage.windows[0].used, 0.0);
        assert_eq!(usage.windows[0].resets_in, None);
        assert_eq!(usage.windows[1].used, 0.4);
        assert_eq!(usage.windows[1].resets_in, Some(8_000));
    }
}
