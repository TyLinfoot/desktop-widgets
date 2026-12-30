//! Timers. Each saves the moment it started rather than counting ticks, so nothing drifts
//! and a running timer survives a restart.

use serde_json::json;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;

use super::parts::{body, header};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::options::text;
use crate::theme::Color;
use crate::time::{Date, hms, parse_date, parse_hm, span};

const START: u32 = 1;
const RESET: u32 = 2;
const LAP: u32 = 3;
const MORE: u32 = 4;
const LESS: u32 = 5;
const LEFT: u32 = 6;
const RIGHT: u32 = 7;
const TIME: u32 = 8;

pub const KINDS: &[Kind] = &[
    Kind::new("stopwatch", "Stopwatch", "Start, stop and mark laps.", &[Small, Wide, Strip], stopwatch)
        .sample(r#"{"banked": 83450}"#)
        .on(stopwatch_event),
    Kind::new("timer", "Timer", "Counts down, then lets you know.", &[Small, Wide, Strip], timer)
        .sample(r#"{"minutes": 10}"#)
        .background()
        .on(timer_event),
    Kind::new("pomodoro", "Pomodoro", "Focus in rounds with breaks between.", &[Small, Wide], pomodoro)
        .opts(&[text("focus", "Focus minutes", "25"), text("break", "Break minutes", "5")])
        .sample(r#"{"round": 2}"#)
        .background()
        .on(pomodoro_event),
    Kind::new(
        "intervals",
        "Workout intervals",
        "Alternates work and rest for your sets.",
        &[Small, Wide],
        intervals,
    )
    .opts(&[
        text("work", "Work seconds", "40"),
        text("rest", "Rest seconds", "20"),
        text("rounds", "Rounds", "8"),
    ])
    .background()
    .on(intervals_event),
    Kind::new("alarm", "Alarm", "Rings at a set time every day.", &[Small, Mini], alarm)
        .every(Second)
        .opts(&[text("at", "Time (such as 07:30)", "07:30"), text("label", "Label", "Alarm")])
        .sample(r#"{"on": true}"#)
        .background()
        .on(alarm_event),
    Kind::new(
        "eye-break",
        "Eye break",
        "Every 20 minutes, look 20 feet away for 20 seconds.",
        &[Small, Mini],
        eyes,
    )
    .every(Second)
    .background()
    .on(eyes_event),
    Kind::new(
        "countdown",
        "Event countdown",
        "Days until something you look forward to.",
        &[Small, Wide, Mini],
        countdown,
    )
    .every(Minute)
    .opts(&[text("name", "Event", "New year"), text("date", "Date (such as 25 December 2027)", "")])
    .on(day_event),
    Kind::new(
        "countup",
        "Days since",
        "Counts up from a date: a streak, a move, a birth.",
        &[Small, Wide, Mini],
        countup,
    )
    .every(Minute)
    .opts(&[text("name", "Since", "The new decade"), text("date", "Date (such as 1 May 2020)", "2020-01-01")])
    .on(day_event),
    Kind::new(
        "chess-clock",
        "Chess clock",
        "Two players; press your side to pass the turn.",
        &[Wide, Large],
        chess,
    )
    .opts(&[text("minutes", "Minutes each", "10")])
    .on(chess_event),
    Kind::new(
        "breathing",
        "Breathing guide",
        "Breathe in, hold and out in a steady box.",
        &[Small, Large],
        breathing,
    )
    .on(breathing_event),
];

fn chime() {
    let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
}

fn alert(cx: &mut Cx, title: &str, body: &str) {
    cx.notify(title, body);
    cx.act(chime);
}

/// Milliseconds counted so far: `banked` from earlier runs plus the current one.
fn elapsed(cx: &Cx) -> i64 {
    let running = cx.get("started").as_i64().map_or(0, |s| cx.epoch_ms() - s);
    cx.int("banked") + running.max(0)
}

fn running(cx: &Cx) -> bool {
    cx.get("started").is_i64()
}

fn start_stop(cx: &mut Cx) {
    if running(cx) {
        cx.set("banked", elapsed(cx));
        cx.set("started", json!(null));
    } else {
        cx.set("started", cx.epoch_ms());
    }
}

/// What the reset button does.
fn reset_button(cx: &mut Cx) {
    if !running(cx) && elapsed(cx) == 0 {
        cx.flash("Nothing to reset");
    }
    reset(cx);
}

fn reset(cx: &mut Cx) {
    cx.set("banked", 0);
    cx.set("started", json!(null));
}

/// Big digits with start and reset buttons, laid out for any size. Returns the button row.
fn face(c: &mut Canvas, mut r: Rect, digits: &str, note: &str, on: bool) {
    let buttons = if c.h < 100.0 {
        let b = r.cut_right(96.0);
        b.center(b.w, 40.0)
    } else {
        r.cut_bottom(36.0)
    };
    if c.h >= 100.0 && !note.is_empty() {
        c.text(note, r.cut_bottom(18.0), t(12.0).dim().center().fit());
    }
    c.text(digits, r, t((r.h * 0.6).max(44.0)).semibold().center().fit());
    c.icon_button(buttons.col(0, 2, 8.0), if on { icon::PAUSE } else { icon::PLAY }, START);
    c.icon_button(buttons.col(1, 2, 8.0), icon::REFRESH, RESET);
}

fn stopwatch(c: &mut Canvas, cx: &mut Cx) {
    let ms = elapsed(cx);
    if running(cx) {
        cx.wake_in(100);
    }
    let digits = format!("{}.{}", hms(ms / 1000), ms / 100 % 10);
    let mut r = header(c, icon::TIMER, "Stopwatch");
    if c.w > 200.0 && c.h > 100.0 {
        let mut laps = r.cut_right(110.0);
        c.button(laps.cut_bottom(28.0), "Lap", LAP);
        let times: Vec<i64> =
            cx.get("laps").as_array().into_iter().flatten().filter_map(|v| v.as_i64()).collect();
        for (i, lap) in times.iter().enumerate().rev().take(3) {
            let before = if i == 0 { 0 } else { times[i - 1] };
            let split = (lap - before).max(0);
            let text = format!("{}   {}.{}", i + 1, hms(split / 1000), split / 100 % 10);
            c.text(&text, laps.cut_top(20.0), t(12.0).dim().right());
        }
    }
    face(c, r, &digits, "", running(cx));
}

fn stopwatch_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: START, .. } => start_stop(cx),
        Event::Click { id: RESET, .. } => {
            reset_button(cx);
            cx.set("laps", json!([]));
        }
        Event::Click { id: LAP, .. } => {
            let mut laps = cx.get("laps").as_array().cloned().unwrap_or_default();
            laps.push(json!(elapsed(cx)));
            cx.set("laps", laps);
        }
        _ => {}
    }
}

/// Time left of `total` seconds, or 0 having stopped and announced the end.
fn count_down(cx: &mut Cx, total: i64, title: &str, body: &str) -> i64 {
    // Rounded up, so it reads 0:01 until the very end.
    let left = (total * 1000 - elapsed(cx) + 999).div_euclid(1000);
    if running(cx) {
        if left <= 0 {
            reset(cx);
            alert(cx, title, body);
            return 0;
        }
        cx.wake_in(200);
    }
    left.max(0)
}

fn timer_minutes(cx: &Cx) -> i64 {
    cx.get("minutes").as_i64().unwrap_or(5).clamp(1, 24 * 60)
}

fn timer(c: &mut Canvas, cx: &mut Cx) {
    let total = timer_minutes(cx) * 60;
    let left = count_down(cx, total, "Timer finished", &format!("{} is up.", hms(total)));
    let shown = if running(cx) || elapsed(cx) > 0 { left } else { total };
    let mut r = header(c, icon::TIMER, "Timer");
    if c.h >= 100.0 {
        let row = r.cut_top(24.0);
        c.button(row.col(0, 2, 8.0), "−1 min", LESS);
        c.button(row.col(1, 2, 8.0), "+1 min", MORE);
    }
    let digits = Rect { w: r.w - if c.h < 100.0 { 96.0 } else { 0.0 }, h: r.h - 36.0, ..r };
    face(c, r, &hms(shown), "", running(cx));
    if !running(cx) {
        c.hit(if c.h < 100.0 { Rect { h: r.h, ..digits } } else { digits }, TIME);
    }
}

fn timer_event(cx: &mut Cx, event: Event) {
    let by = match event {
        Event::Click { id: START, .. } => return start_stop(cx),
        Event::Click { id: RESET, .. } => return reset_button(cx),
        Event::Click { id: TIME, rect, .. } => {
            return cx.ask(TIME, rect.center(rect.w, 34.0), "Minutes, or 1:30");
        }
        Event::Text { id: TIME, text, .. } if !text.trim().is_empty() => {
            // "90" is minutes and "1:30" is hours and minutes.
            let minutes = text.trim().parse().ok().or_else(|| parse_hm(text.trim()));
            return match minutes.filter(|m| (1..=24 * 60).contains(m)) {
                Some(m) => {
                    reset(cx);
                    cx.set("minutes", m);
                }
                None => cx.flash("Try 20, or 1:30"),
            };
        }
        Event::Click { id: MORE, .. } => 1,
        Event::Click { id: LESS, .. } => -1,
        Event::Scroll(n) => -n as i64,
        _ => return,
    };
    cx.set("minutes", (timer_minutes(cx) + by).clamp(1, 24 * 60));
}

fn pomodoro(c: &mut Canvas, cx: &mut Cx) {
    let resting = cx.get("resting") == true;
    let minutes = cx.opt_num(if resting { "break" } else { "focus" }, 1.0, 180.0);
    let total = (minutes * 60.0) as i64;
    let was_running = running(cx);
    let words = if resting { ("Break over", "Ready to focus?") } else { ("Time for a break", "Nice work.") };
    let left = count_down(cx, total, words.0, words.1);
    let mut shown = left;
    if was_running && left == 0 {
        if !resting {
            cx.set("round", cx.int("round") + 1);
        }
        cx.set("resting", !resting);
        shown = (cx.opt_num(if resting { "focus" } else { "break" }, 1.0, 180.0) * 60.0) as i64;
    }
    let done = cx.int("round");
    let title = if cx.get("resting") == true { "Break" } else { "Focus" };
    let r = header(c, icon::TIMER, title);
    face(
        c,
        r,
        &hms(shown),
        &format!("{done} {} done", if done == 1 { "round" } else { "rounds" }),
        running(cx),
    );
}

fn pomodoro_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: START, .. } => start_stop(cx),
        Event::Click { id: RESET, .. } if elapsed(cx) == 0 => {
            cx.set("round", 0);
            cx.set("resting", false);
            cx.flash("Rounds cleared");
        }
        Event::Click { id: RESET, .. } => reset_button(cx),
        _ => {}
    }
}

fn intervals(c: &mut Canvas, cx: &mut Cx) {
    let work = cx.opt_num("work", 5.0, 3600.0) as i64;
    let rest = cx.opt_num("rest", 0.0, 3600.0) as i64;
    let rounds = cx.opt_num("rounds", 1.0, 99.0) as i64;
    let left = count_down(cx, (work + rest) * rounds, "Workout complete", "All rounds done.");
    let gone = if left == 0 { 0 } else { (work + rest) * rounds - left };
    let (round, within) = (gone / (work + rest), gone % (work + rest));
    let working = within < work;
    let phase = round * 2 + !working as i64;
    if running(cx) && cx.int("phase") != phase {
        cx.act(chime);
    }
    cx.set("phase", phase);
    let r = header(c, icon::TIMER, if working { "Work" } else { "Rest" });
    let shown = if working { work - within } else { work + rest - within };
    face(c, r, &hms(shown), &format!("Round {} of {rounds}", round + 1), running(cx));
}

fn intervals_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: START, .. } => start_stop(cx),
        Event::Click { id: RESET, .. } => reset_button(cx),
        _ => {}
    }
}

fn alarm(c: &mut Canvas, cx: &mut Cx) {
    let at = cx.opt("at").to_owned();
    let label = cx.opt("label").to_owned();
    let on = cx.get("on") == true;
    let Some(due) = parse_hm(&at) else {
        return super::parts::hint(c, icon::CLOCK, "Alarm", "Click to set the time.", Some(TIME));
    };
    let now = (cx.now.hour * 60 + cx.now.minute) as i64;
    let today = cx.now.date.days();
    // Remembering the day stops it ringing again within the same minute.
    if on && now == due && cx.int("rang") != today {
        cx.set("rang", today);
        alert(cx, &label, &format!("It’s {}.", cx.now.clock(cx.prefs.h24)));
    }
    let left = (due - now).rem_euclid(24 * 60) * 60;
    let mut r = header(c, icon::CLOCK, &label);
    let mut foot = r.cut_bottom(24.0);
    let digits = r;
    c.text(&at, r, t((r.h * 0.6).max(42.0)).semibold().fit());
    let track = foot.cut_right(38.0).center(38.0, 20.0);
    c.fill(track, 10.0, if on { c.th.accent } else { c.th.track });
    c.circle(if on { track.right() - 10.0 } else { track.x + 10.0 }, track.cy(), 7.0, c.th.text);
    c.text(&if on { format!("in {}", span(left)) } else { "Off".into() }, foot, t(12.0).dim());
    c.hit(c.bounds(), START);
    c.hit(digits, TIME);
}

fn alarm_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: TIME, rect, .. } => {
            cx.edit(TIME, rect.center(rect.w, 34.0), cx.opt("at").to_owned());
        }
        Event::Click { .. } => {
            let on = cx.get("on") == true;
            cx.set("on", !on);
        }
        Event::Text { id: TIME, text, .. } => match parse_hm(text.trim()) {
            Some(m) => {
                cx.set("at", format!("{:02}:{:02}", m / 60, m % 60));
                cx.set("on", true);
                // A new time may ring again today.
                cx.set("rang", 0);
            }
            None => cx.flash("Try a time like 07:30"),
        },
        _ => {}
    }
}

fn eyes(c: &mut Canvas, cx: &mut Cx) {
    const WORK: i64 = 20 * 60;
    const LOOK: i64 = 20;
    if !cx.get("started").is_i64() && !cx.preview {
        cx.set("started", cx.epoch_ms());
    }
    let gone = (elapsed(cx) / 1000) % (WORK + LOOK);
    let looking = gone >= WORK;
    if looking && !cx.preview && cx.get("looking") != true {
        alert(cx, "Rest your eyes", "Look at something 20 feet (6 m) away for 20 seconds.");
    }
    cx.set("looking", looking);
    let (left, note) =
        if looking { (WORK + LOOK - gone, "Look far away") } else { (WORK - gone, "Next break") };
    let fraction = if looking { left as f32 / LOOK as f32 } else { gone as f32 / WORK as f32 };
    let color = if looking { c.th.good } else { c.th.accent };
    super::parts::gauge(
        c,
        super::parts::Gauge {
            glyph: '\u{E890}',
            title: "Eye break",
            fraction,
            value: &hms(left),
            note,
            color,
        },
    );
    c.hit(c.bounds(), RESET);
}

fn eyes_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        cx.set("started", cx.epoch_ms());
        cx.set("looking", false);
        cx.flash("20 minutes from now");
    }
}

fn days_card(c: &mut Canvas, days: i64, unit: &str, name: &str) {
    let mut r = body(c);
    if c.h < 100.0 {
        c.text(name, r.cut_top(16.0), t(11.0).semibold().dim());
        c.text(&format!("{days} {unit}"), r, t(24.0).semibold().fit());
        return;
    }
    c.text(name, r.cut_top(20.0), t(14.0).semibold().accent().fit());
    c.text(unit, r.cut_bottom(20.0), t(13.0).dim());
    c.text(&days.to_string(), r, t((r.h * 0.75).max(68.0)).bold().fit());
}

const BAD_DATE: &str = "Click to set the date.";

/// Clicking a day card changes its date.
fn day_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { rect, .. } => {
            let area = rect.center(rect.w - 20.0, 34.0);
            cx.ask(TIME, area, "25 December 2027");
        }
        Event::Text { id: TIME, text, .. } if !text.trim().is_empty() => {
            match parse_date(text, cx.now.date) {
                Some((date, _)) => cx.set("date", date.iso()),
                None => cx.flash("Try 25 December 2027"),
            }
        }
        _ => {}
    }
}

fn countdown(c: &mut Canvas, cx: &mut Cx) {
    let name = cx.opt("name").to_owned();
    let next_year = Date::new(cx.now.date.year + 1, 1, 1);
    let date = match cx.opt("date") {
        "" => Some(next_year),
        text => parse_date(text, cx.now.date).map(|d| d.0),
    };
    c.hit(c.bounds(), TIME);
    let Some(date) = date else {
        return super::parts::hint(c, icon::CALENDAR, &name, BAD_DATE, Some(TIME));
    };
    match date.days() - cx.now.date.days() {
        0 => super::parts::stat(c, icon::STAR, &name, "Today!", ""),
        d if d < 0 => days_card(c, -d, if d == -1 { "day ago" } else { "days ago" }, &name),
        d => days_card(c, d, if d == 1 { "day to go" } else { "days to go" }, &name),
    }
}

fn countup(c: &mut Canvas, cx: &mut Cx) {
    let name = cx.opt("name").to_owned();
    c.hit(c.bounds(), TIME);
    let Some((date, _)) = parse_date(cx.opt("date"), cx.now.date) else {
        return super::parts::hint(c, icon::CALENDAR, &name, BAD_DATE, Some(TIME));
    };
    let days = (cx.now.date.days() - date.days()).max(0);
    days_card(c, days, if days == 1 { "day" } else { "days" }, &name);
}

fn chess(c: &mut Canvas, cx: &mut Cx) {
    let total = cx.opt_num("minutes", 1.0, 180.0) as i64 * 60_000;
    let turn = cx.str("turn").to_owned();
    let mut r = body(c);
    let mut foot = r.cut_bottom(28.0);
    r.cut_bottom(8.0);
    for (i, (side, id)) in [("left", LEFT), ("right", RIGHT)].into_iter().enumerate() {
        let used = cx.int(side) + if turn == side { cx.epoch_ms() - cx.int("since") } else { 0 };
        let left = total - used;
        let cell = r.col(i, 2, 8.0);
        let active = turn == side;
        let (paper, ink) = match active {
            _ if left <= 0 => (c.th.bad, Color::WHITE),
            true => (c.th.accent, c.th.accent.ink()),
            false => (c.th.track, c.th.text),
        };
        c.fill(cell, 10.0, paper);
        c.text(&hms((left + 999) / 1000), cell.inset(8.0), t(36.0).semibold().center().fit().color(ink));
        c.hit(cell, id);
        if active && left > 0 {
            cx.wake_in(200);
        }
    }
    c.button(
        foot.cut_left(foot.w),
        if turn.is_empty() { "Click your side to start the other clock" } else { "Reset" },
        RESET,
    );
}

fn chess_event(cx: &mut Cx, event: Event) {
    let Event::Click { id, .. } = event else { return };
    let turn = cx.str("turn").to_owned();
    let (pressed, other) = match id {
        LEFT => ("left", "right"),
        RIGHT => ("right", "left"),
        _ => {
            for key in ["left", "right"] {
                cx.set(key, 0);
            }
            cx.set("turn", "");
            return cx.flash("Ready to start");
        }
    };
    if turn == other {
        return cx.flash("The other side is running");
    }
    let now = cx.epoch_ms();
    if turn == pressed {
        cx.set(pressed, cx.int(pressed) + now - cx.int("since"));
    }
    cx.set("since", now);
    cx.set("turn", other);
}

/// When the exercise began, if it is going.
#[derive(Default)]
struct Breathing(Option<i64>);

fn breathing(c: &mut Canvas, cx: &mut Cx) {
    const STEP: i64 = 4000;
    let now = cx.epoch_ms();
    let started = cx.mem.of::<Breathing>().0;
    let gone = started.map_or(STEP, |s| now - s);
    let part = (gone % STEP) as f32 / STEP as f32;
    let ease = |x: f32| x * x * (3.0 - 2.0 * x);
    let (label, fill) = match gone / STEP % 4 {
        0 => ("Breathe in", ease(part)),
        1 => ("Hold", 1.0),
        2 => ("Breathe out", 1.0 - ease(part)),
        _ => ("Hold", 0.0),
    };
    let r = body(c).square();
    let radius = r.w / 2.0 * (0.45 + 0.55 * fill);
    c.circle(r.cx(), r.cy(), radius, c.th.accent.alpha(0.25));
    c.circle(r.cx(), r.cy(), radius * 0.8, c.th.accent.alpha(0.35));
    c.text(if started.is_some() { label } else { "Tap to begin" }, r, t(15.0).semibold().center());
    c.hit(c.bounds(), START);
    if started.is_some() {
        cx.wake_in(50);
    }
}

fn breathing_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        let now = cx.epoch_ms();
        let state = cx.mem.of::<Breathing>();
        state.0 = if state.0.is_some() { None } else { Some(now) };
    }
}
