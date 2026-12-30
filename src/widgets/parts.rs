//! Pieces shared by many widgets: headers, gauges, charts and editable lists.

use std::cell::Cell;

use serde_json::{Value, json};

use super::{Cx, Event, OPTIONS};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::jobs::Fetched;
use crate::theme::Color;

/// The card minus its margin.
pub fn body(c: &Canvas) -> Rect {
    if c.h < 100.0 { c.bounds().pad(14.0, 9.0) } else { c.bounds().inset(14.0) }
}

/// Draws a title line and returns the space below it. Cards too short for one get no title.
pub fn header(c: &mut Canvas, glyph: char, title: &str) -> Rect {
    header_with(c, glyph, title, &[])
}

/// A header with small buttons, first to last from the left.
pub fn header_with(c: &mut Canvas, glyph: char, title: &str, buttons: &[(char, u32)]) -> Rect {
    let mut r = body(c);
    if c.h < 100.0 {
        return r;
    }
    let mut line = r.cut_top(18.0);
    r.cut_top(6.0);
    c.icon(glyph, line.cut_left(18.0), 13.0, c.th.accent);
    line.cut_left(4.0);
    line.cut_right(c.corner);
    if c.gear {
        let gear = line.cut_right(18.0);
        c.icon(icon::SETTINGS, gear, 11.0, c.th.dim.alpha(0.7));
        c.hit(Rect::new(gear.x - 4.0, gear.y - 6.0, 28.0, 28.0), OPTIONS);
    }
    for (glyph, id) in buttons.iter().rev() {
        let button = line.cut_right(24.0);
        c.icon(*glyph, button, 11.0, c.th.dim);
        c.hit(Rect::new(button.x, button.y - 5.0, 24.0, 28.0), *id);
    }
    c.text(title, line, t(12.0).semibold().dim());
    r
}

/// Shows why there is no data yet.
pub fn waiting(c: &mut Canvas, glyph: char, title: &str, state: &Fetched) {
    let r = header(c, glyph, title);
    let text = match state {
        Fetched::Failed => "Not available right now",
        _ => "Loading…",
    };
    c.text(text, r, t(12.0).dim().center().wrap());
}

/// Unwraps fetched data, or shows a loading or error card and returns from the widget.
macro_rules! ready {
    ($c:expr, $glyph:expr, $title:expr, $fetched:expr) => {
        match $fetched {
            crate::jobs::Fetched::Ready(v) => v,
            state => return $crate::widgets::parts::waiting($c, $glyph, $title, &state),
        }
    };
}
pub(super) use ready;

/// Explains what to do when a widget is not set up. The whole card is clickable as `id`, or opens
/// the options if there is none.
pub fn hint(c: &mut Canvas, glyph: char, title: &str, text: &str, id: Option<u32>) {
    let r = header(c, glyph, title);
    c.text(text, r, t(13.0).dim().center().wrap().fit());
    match id {
        Some(id) => c.hit(c.bounds(), id),
        None if c.gear => c.hit(c.bounds(), OPTIONS),
        None => {}
    }
}

/// A headline value with a title and a note.
pub fn stat(c: &mut Canvas, glyph: char, title: &str, value: &str, note: &str) {
    let mut r = header(c, glyph, title);
    if c.h < 100.0 {
        c.text(title, r.cut_top(16.0), t(11.0).semibold().dim());
        let note_w = if c.w > 200.0 { r.w * 0.45 } else { 0.0 };
        c.text(note, r.cut_right(note_w), t(12.0).dim().right());
        c.text(value, r, t(26.0).semibold().fit());
        return;
    }
    let foot = r.cut_bottom(if note.is_empty() { 0.0 } else { 34.0 });
    c.text(value, r, t((r.h * 0.55).max(46.0)).semibold().fit());
    c.text(note, foot, t(12.0).dim().wrap().fit());
}

pub struct Gauge<'a> {
    pub glyph: char,
    pub title: &'a str,
    pub fraction: f32,
    pub value: &'a str,
    pub note: &'a str,
    pub color: Color,
}

/// A ring on square and wide cards, a bar on short ones.
pub fn gauge(c: &mut Canvas, g: Gauge) {
    let mut r = header(c, g.glyph, g.title);
    if c.h < 100.0 {
        let mut line = r.cut_top(28.0);
        let value = t(17.0).semibold().right();
        let width = c.measure(g.value, value) + 6.0;
        c.text(g.value, line.cut_right(width), value);
        if c.w > 200.0 {
            line.cut_right(6.0);
            c.text(g.note, line.cut_right(line.w * 0.5), t(12.0).dim().right());
        }
        c.text(g.title, line, t(12.0).semibold().dim().fit());
        c.bar(r.center(r.w, 8.0), g.fraction, g.color);
        return;
    }
    if c.w > 200.0 {
        let ring = r.cut_left(r.h).square();
        c.ring(ring, 11.0, g.fraction, g.color);
        c.text(&percent(g.fraction), ring.inset(18.0), t(18.0).semibold().center().fit());
        r.cut_left(18.0);
        let mut text = r.center(r.w, 70.0);
        c.text(g.value, text.cut_top(36.0), t(26.0).semibold().fit());
        c.text(g.note, text, t(12.0).dim().wrap().top().fit());
        return;
    }
    let foot = r.cut_bottom(16.0);
    r.cut_bottom(4.0);
    let ring = r.square();
    c.ring(ring, 9.0, g.fraction, g.color);
    c.text(g.value, ring.inset(16.0), t(20.0).semibold().center().fit());
    c.text(g.note, foot, t(11.0).dim().center().fit());
}

pub fn percent(fraction: f32) -> String {
    format!("{:.0}%", fraction * 100.0)
}

/// A filled line chart. Values run from 0 to `max`, newest on the right.
pub fn chart(c: &mut Canvas, r: Rect, values: impl ExactSizeIterator<Item = f32>, max: f32, color: Color) {
    let n = values.len();
    if n < 2 {
        return;
    }
    let step = r.w / (n - 1) as f32;
    let y = |v: f32| r.bottom() - 1.0 - (r.h - 2.0) * (v / max.max(f32::EPSILON)).clamp(0.0, 1.0);
    let mut points: Vec<_> = values.enumerate().map(|(i, v)| (r.x + i as f32 * step, y(v))).collect();
    let line = points.clone();
    points.extend([(r.right(), r.bottom()), (r.x, r.bottom())]);
    c.polygon(&points, color.alpha(0.18));
    c.polyline(&line, color, 1.75);
}

/// A chart card: title, current value and history.
pub fn chart_card(
    c: &mut Canvas,
    glyph: char,
    title: &str,
    value: &str,
    lines: &[(&crate::platform::sys::Series, Color)],
    max: f32,
) {
    let mut r = header(c, glyph, title);
    let line = r.cut_top(28.0);
    r.cut_top(6.0);
    c.text(value, line, t(20.0).semibold().fit());
    for (series, color) in lines {
        chart(c, r, series.history.iter().copied(), max, *color);
    }
}

/// A labelled progress line, used in stacks.
pub fn meter(c: &mut Canvas, r: Rect, label: &str, value: &str, fraction: f32, color: Color) {
    let mut r = r.center(r.w, 28.0);
    let mut line = r.cut_top(18.0);
    let w = c.measure(value, t(12.0)) + 4.0;
    c.text(value, line.cut_right(w), t(12.0).dim().right());
    c.text(label, line, t(12.0).semibold());
    c.bar(r.cut_bottom(7.0), fraction, color);
}

/// How many rows of at least `min` height fit, up to `n`.
pub fn fit_rows(r: Rect, min: f32, n: usize) -> usize {
    ((r.h / min) as usize).clamp(1, n.max(1))
}

/// A pseudo-random number below `n`. Good for dice, not for secrets.
pub fn random(n: usize) -> usize {
    thread_local!(static STATE: Cell<u64> = const { Cell::new(0) });
    let mut x = STATE.get();
    if x == 0 {
        x = crate::time::epoch_ms() as u64 | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    STATE.set(x);
    ((x >> 11) % n.max(1) as u64) as usize
}

/// A moment of suspense for dice, coins and the like. Without it, drawing the same result twice
/// looks as if the click was missed.
#[derive(Default)]
pub struct Roll(i64);

impl Roll {
    const MS: i64 = 450;

    pub fn start(cx: &mut Cx) {
        let now = cx.epoch_ms();
        cx.mem.of::<Self>().0 = now + Self::MS;
    }

    /// Whether it is still rolling; keeps the widget redrawing while it is.
    pub fn going(cx: &mut Cx) -> bool {
        let now = cx.epoch_ms();
        let going = now < cx.mem.of::<Self>().0;
        if going {
            cx.wake_in(60);
        }
        going
    }
}

// --- Editable lists, saved as `items: [{"text", "done"}]` ---

const ADD: u32 = 1;
const TOGGLE: u32 = 1_000;
const EDIT: u32 = 2_000;
const DELETE: u32 = 3_000;
const SWEEP: u32 = 2;
const ROW: f32 = 27.0;

/// Holds the scroll position of a list.
#[derive(Default)]
struct ListState {
    top: usize,
    /// Another line is about to be typed.
    adding: bool,
}

pub fn items(cx: &Cx) -> Vec<Value> {
    cx.get("items").as_array().cloned().unwrap_or_default()
}

pub fn is_done(item: &Value) -> bool {
    item["done"] == true
}

/// Draws the saved list with check boxes and a line for adding to it.
pub fn list(c: &mut Canvas, cx: &mut Cx, mut r: Rect, add: &str) {
    let items = items(cx);
    let mut foot = r.cut_bottom(ROW);
    let rows = ((r.h / ROW) as usize).max(1);
    let state = cx.mem.of::<ListState>();
    state.top = state.top.min(items.len().saturating_sub(rows));
    if items.is_empty() {
        c.text("Nothing here yet", r, t(12.0).dim().center());
    }
    for (i, item) in items.iter().enumerate().skip(state.top).take(rows) {
        let mut row = r.cut_top(ROW);
        let mark = row.cut_left(24.0);
        checkbox(c, mark, is_done(item));
        c.hit(mark, TOGGLE + i as u32);
        if c.hovered {
            let cross = row.cut_right(22.0);
            c.icon(icon::CLOSE, cross, 9.0, c.th.dim);
            c.hit(cross, DELETE + i as u32);
        }
        let text = item["text"].as_str().unwrap_or("");
        let style = if is_done(item) { t(13.0).dim().strike(true) } else { t(13.0) };
        c.text(text, row, style);
        c.hit(row, EDIT + i as u32);
    }
    if c.hovered && items.iter().any(is_done) {
        c.chip(&mut foot, "Clear done", false, SWEEP);
        foot.cut_right(6.0);
    } else if items.len() > rows {
        let range = format!("{}–{} of {}", state.top + 1, state.top + rows, items.len());
        c.text(&range, foot.cut_right(66.0), t(11.0).dim().right());
    }
    c.icon(icon::ADD, Rect { w: 18.0, ..foot }, 11.0, c.th.accent);
    c.text(add, Rect::new(foot.x + 24.0, foot.y, foot.w - 24.0, foot.h), t(13.0).dim());
    c.hit(foot, ADD);
    if std::mem::take(&mut cx.mem.of::<ListState>().adding) {
        cx.ask(ADD, foot, "Next item");
    }
}

pub fn checkbox(c: &mut Canvas, cell: Rect, on: bool) {
    let b = Rect::new(cell.x, cell.cy() - 8.0, 16.0, 16.0);
    if on {
        c.fill(b, 5.0, c.th.accent);
        c.icon(icon::CHECK, b, 10.0, c.th.accent.ink());
    } else {
        c.stroke(b, 5.0, c.th.dim, 1.5);
    }
}

/// Handles everything [`list`] draws.
pub fn list_event(cx: &mut Cx, event: Event) {
    let mut items = items(cx);
    match event {
        Event::Click { id: ADD, rect, .. } => return cx.ask(ADD, rect, "New item"),
        Event::Click { id: SWEEP, .. } => items.retain(|i| !is_done(i)),
        Event::Click { id: id @ DELETE.., .. } => {
            let i = (id - DELETE) as usize;
            if i < items.len() {
                items.remove(i);
            }
        }
        Event::Click { id: id @ EDIT.., rect, .. } => {
            if let Some(item) = items.get((id - EDIT) as usize) {
                cx.edit(id, rect, item["text"].as_str().unwrap_or(""));
            }
            return;
        }
        Event::Click { id: id @ TOGGLE.., .. } => {
            if let Some(item) = items.get_mut((id - TOGGLE) as usize) {
                item["done"] = json!(!is_done(item));
            }
        }
        Event::Text { id: ADD, text, enter } if !text.trim().is_empty() => {
            // Enter keeps the box open, so a whole list can be typed in one go.
            cx.mem.of::<ListState>().adding = enter;
            items.push(json!({"text": text.trim(), "done": false}));
            cx.mem.of::<ListState>().top = usize::MAX;
        }
        Event::Text { id: id @ EDIT.., text, .. } => {
            let i = (id - EDIT) as usize;
            if i < items.len() {
                // Clearing the text deletes the line.
                if text.trim().is_empty() {
                    items.remove(i);
                } else {
                    items[i]["text"] = json!(text.trim());
                }
            }
        }
        Event::Scroll(n) => {
            let state = cx.mem.of::<ListState>();
            state.top = state.top.saturating_add_signed(n as isize);
            return;
        }
        _ => return,
    }
    cx.set("items", items);
}
