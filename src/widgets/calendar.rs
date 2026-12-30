//! Dates, progress through them, and what falls on them.

use serde_json::{Value, json};

use super::parts::{self, Gauge, body, fit_rows, gauge, header, meter, percent, ready, stat};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::options::{Opt, choice, text};
use crate::theme::Color;
use crate::time::{Date, WEEKDAYS, parse_date, parse_hm};

const BACK: u32 = 1;
const FORWARD: u32 = 2;
const TODAY: u32 = 3;
const ADD: u32 = 4;
const ITEM: u32 = 100;

pub const KINDS: &[Kind] = &[
    Kind::new("month", "Month calendar", "A full month; scroll to look ahead.", &[Large, Wide, Small], month)
        .every(Minute)
        .on(month_event),
    Kind::new("date", "Today", "Today’s date on a tear-off page.", &[Small, Mini], date).every(Minute),
    Kind::new("week", "Week strip", "The seven days around today.", &[Strip, Wide], week).every(Minute),
    Kind::new("quarter", "Three months", "Last month, this month and next.", &[Wide, Large], quarter)
        .every(Minute),
    Kind::new("agenda", "Agenda", "Your own list of coming events.", &[Wide, Large, Tall], agenda)
        .every(Minute)
        .sample(
            r#"{"events": [["2026-06-17", "Dentist 14:30"], ["2026-06-19", "Emma’s birthday"],
                ["2026-07-04", "Flight to Lisbon"], ["2026-08-01", "Rent review"]]}"#,
        )
        .on(agenda_event),
    Kind::new(
        "birthdays",
        "Birthdays",
        "Whose birthday is next, and when.",
        &[Wide, Large, Small],
        birthdays,
    )
    .every(Minute)
    .sample(r#"{"events": [["1992-06-21", "Sam"], ["1988-09-02", "Priya"], ["2015-12-24", "Leo"]]}"#)
    .on(agenda_event),
    Kind::new(
        "holidays",
        "Public holidays",
        "The next days off in your country.",
        &[Wide, Small, Large],
        holidays,
    )
    .every(Minute)
    .opts(&[text("country", "Two-letter country code (GB, US, DE)", "GB")]),
    Kind::new("week-number", "Week number", "The ISO week and day of the year.", &[Mini, Small], week_number)
        .every(Minute),
    Kind::new(
        "year-progress",
        "Year progress",
        "How much of the year has gone.",
        &[Small, Strip, Wide],
        year,
    )
    .every(Minute),
    Kind::new(
        "month-progress",
        "Month progress",
        "How much of the month has gone.",
        &[Small, Strip],
        month_gone,
    )
    .every(Minute),
    Kind::new("week-progress", "Week progress", "How much of the week has gone.", &[Small, Strip], week_gone)
        .every(Minute),
    Kind::new("day-progress", "Day progress", "How much of the day has gone.", &[Small, Strip], day_gone)
        .every(Minute),
    Kind::new(
        "time-progress",
        "Time progress",
        "Day, week, month and year together.",
        &[Wide, Large],
        all_gone,
    )
    .every(Minute),
    Kind::new("year-dots", "Year in dots", "One dot for each day of the year.", &[Wide, Large], year_dots)
        .every(Minute),
    Kind::new("workday", "Workday", "Time left until you can go home.", &[Small, Strip], workday)
        .every(Minute)
        .opts(&[text("from", "Starts (HH:MM)", "09:00"), text("to", "Ends (HH:MM)", "17:00")]),
    Kind::new("weekend", "Weekend countdown", "Days and hours until Saturday.", &[Small, Mini], weekend)
        .every(Minute),
    Kind::new("moon", "Moon phase", "Tonight’s moon and the next full one.", &[Small, Wide], moon)
        .every(Minute),
    Kind::new("seasons", "Seasons", "The current season and the next change.", &[Small, Wide], seasons)
        .every(Minute)
        .opts(&[HEMISPHERE]),
];

const HEMISPHERE: Opt = choice("side", "Hemisphere", &["Northern", "Southern"]);

/// Months away from the current one.
#[derive(Default)]
struct Offset(i32);

/// Draws one month grid.
fn month_grid(c: &mut Canvas, cx: &Cx, mut r: Rect, first: Date, letters: bool) {
    let sunday = cx.prefs.sunday_first as usize;
    if letters {
        let row = r.cut_top(r.h / 7.0);
        for i in 0..7 {
            let name = WEEKDAYS[(i + 7 - sunday) % 7];
            c.text(&name[..1], row.col(i, 7, 0.0), t(row.h.min(16.0) * 0.72).semibold().center().dim());
        }
    }
    let lead = (first.weekday() + sunday) % 7;
    for day in 1..=first.month_len() {
        let date = Date { day, ..first };
        let cell = r.cell(lead + day as usize - 1, 7, 6, 0.0);
        let size = (cell.h * 0.52).min(cell.w * 0.5).min(16.0);
        let mut style = t(size).center();
        if date == cx.now.date {
            c.circle(cell.cx(), cell.cy(), cell.w.min(cell.h) * 0.48, c.th.accent);
            style = style.bold().color(c.th.accent.ink());
        } else if date.weekday() >= 5 {
            style = style.dim();
        }
        c.text(&day.to_string(), cell, style);
    }
}

fn month(c: &mut Canvas, cx: &mut Cx) {
    let first = cx.now.date.month_start(cx.mem.of::<Offset>().0);
    let mut r = body(c);
    if c.w > 200.0 && c.h < 200.0 {
        // Wide: today on the left, the month on the right.
        let mut side = r.cut_left(110.0);
        c.text(cx.now.date.weekday_name(), side.cut_top(20.0), t(14.0).semibold().accent());
        c.text(&format!("{} {}", first.month_name(), first.year), side.cut_bottom(18.0), t(12.0).dim().fit());
        c.text(&cx.now.date.day.to_string(), side, t(64.0).semibold().fit());
    } else {
        let mut top = r.cut_top(if c.w > 200.0 { 30.0 } else { 18.0 });
        if c.w > 200.0 {
            let next = top.cut_right(30.0);
            c.icon(icon::FORWARD, next, 12.0, c.th.dim);
            c.hit(next, FORWARD);
            let back = top.cut_right(30.0);
            c.icon(icon::BACK, back, 12.0, c.th.dim);
            c.hit(back, BACK);
        }
        let title = format!("{} {}", first.month_name(), first.year);
        c.text(&title, top, t(if c.w > 200.0 { 18.0 } else { 12.0 }).semibold().fit());
        c.hit(top, TODAY);
    }
    month_grid(c, cx, r, first, true);
}

fn month_event(cx: &mut Cx, event: Event) {
    let offset = &mut cx.mem.of::<Offset>().0;
    let before = *offset;
    match event {
        Event::Click { id: BACK, .. } => *offset -= 1,
        Event::Click { id: FORWARD, .. } => *offset += 1,
        Event::Click { id: TODAY, .. } => *offset = 0,
        Event::Scroll(n) => *offset = (*offset + n).clamp(-1200, 1200),
        _ => {}
    }
    if before == 0 && *offset == 0 {
        cx.flash("This is the current month");
    }
}

fn date(c: &mut Canvas, cx: &mut Cx) {
    let d = cx.now.date;
    let mut r = body(c);
    if c.h < 100.0 {
        c.text(&d.day.to_string(), r.cut_left(52.0), t(38.0).bold().fit());
        r.cut_left(8.0);
        c.text(d.weekday_name(), r.row(0, 2, 0.0), t(13.0).semibold().accent().fit());
        c.text(d.month_name(), r.row(1, 2, 0.0), t(13.0).dim().fit());
        return;
    }
    let top = Rect { h: 40.0, ..c.bounds() };
    c.fill(top, 16.0, c.th.accent);
    c.fill(Rect { y: 20.0, h: 20.0, ..top }, 0.0, c.th.accent);
    c.text(d.month_name(), top, t(15.0).semibold().center().color(c.th.accent.ink()));
    r.cut_top(28.0);
    c.text(d.weekday_name(), r.cut_bottom(20.0), t(14.0).dim().center());
    c.text(&d.day.to_string(), r, t(70.0).bold().center().fit());
}

fn week(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let today = cx.now.date;
    let start = today.plus(-(((today.weekday() + cx.prefs.sunday_first as usize) % 7) as i64));
    for i in 0..7 {
        let day = start.plus(i);
        let cell = r.col(i as usize, 7, 4.0);
        let now = day == today;
        if now {
            c.fill(cell.center(cell.w, cell.h.min(64.0)), 10.0, c.th.accent);
        }
        let ink = if now { c.th.accent.ink() } else { c.th.text };
        let mut inner = cell.center(cell.w, 48.0);
        c.text(&day.weekday_name()[..3], inner.cut_top(20.0), t(11.0).center().color(ink.alpha(0.7)));
        c.text(&day.day.to_string(), inner, t(20.0).semibold().center().color(ink));
    }
}

fn quarter(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let large = c.h > 200.0;
    for i in 0..3 {
        let mut cell = if large { r.row(i, 3, 10.0) } else { r.col(i, 3, 14.0) };
        let first = cx.now.date.month_start(i as i32 - 1);
        let title = if large { cell.cut_left(90.0) } else { cell.cut_top(18.0) };
        c.text(first.month_name(), title, t(12.0).semibold().accent().fit());
        month_grid(c, cx, cell, first, !large);
    }
}

// --- Dated lists, saved as `events: [["YYYY-MM-DD", name]]` ---

fn events(cx: &Cx) -> Vec<(Date, String)> {
    let read = |v: &Value| Some((Date::parse(v[0].as_str()?)?, v[1].as_str()?.to_owned()));
    cx.get("events").as_array().into_iter().flatten().filter_map(read).collect()
}

fn save_events(cx: &mut Cx, events: &[(Date, String)]) {
    let rows: Vec<_> = events.iter().map(|(d, n)| json!([d.iso(), n])).collect();
    cx.set("events", rows);
}

/// Rows of `(event index, left text, main text, highlighted)` and a line to add more.
fn dated_rows(c: &mut Canvas, mut r: Rect, rows: &[(usize, String, String, bool)], add: &str) {
    let foot = r.cut_bottom(24.0);
    if rows.is_empty() {
        c.text("Nothing here yet", r, t(12.0).dim().center());
    }
    for (i, when, what, hot) in rows.iter().take(fit_rows(r, 25.0, 12)) {
        let row = r.cut_top(25.0);
        c.hit(row, ITEM + *i as u32);
        let mut row = row;
        let style = t(12.0).semibold();
        c.text(
            when,
            row.cut_left(if c.w > 200.0 { 76.0 } else { 46.0 }),
            if *hot { style.accent() } else { style.dim() }.fit(),
        );
        c.text(what, row, t(13.0));
    }
    c.icon(icon::ADD, Rect { w: 16.0, ..foot }, 11.0, c.th.accent);
    c.text(add, Rect { x: foot.x + 22.0, w: foot.w - 22.0, ..foot }, t(12.0).dim());
    c.hit(foot, ADD);
}

fn relative(days: i64, date: Date) -> String {
    match days {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=6 => date.weekday_name()[..3].into(),
        _ => date.short(),
    }
}

fn agenda(c: &mut Canvas, cx: &mut Cx) {
    let today = cx.now.date;
    let mut list: Vec<_> = events(cx).into_iter().enumerate().filter(|(_, e)| e.0 >= today).collect();
    list.sort_by_key(|(_, e)| e.0);
    let rows: Vec<_> = list
        .into_iter()
        .map(|(i, (d, name))| (i, relative(d.days() - today.days(), d), name, d == today))
        .collect();
    let r = header(c, icon::CALENDAR, "Agenda");
    dated_rows(c, r, &rows, "Add an event");
}

fn birthdays(c: &mut Canvas, cx: &mut Cx) {
    let today = cx.now.date;
    let mut list: Vec<_> =
        events(cx).into_iter().enumerate().map(|(i, (d, n))| (d.next_anniversary(today), d, i, n)).collect();
    list.sort_by_key(|b| b.0);
    let rows: Vec<_> = list
        .into_iter()
        .map(|(next, born, i, name)| {
            let away = next.days() - today.days();
            (i, relative(away, next), format!("{name} turns {}", next.year - born.year), away == 0)
        })
        .collect();
    let r = header(c, icon::STAR, "Birthdays");
    dated_rows(c, r, &rows, "Add a birthday");
}

fn agenda_event(cx: &mut Cx, event: Event) {
    let mut list = events(cx);
    match event {
        Event::Click { id: ADD, rect, .. } => cx.ask(ADD, rect, "1 May Name of event"),
        Event::Click { id, rect, .. } => {
            if let Some((date, name)) = list.get((id - ITEM) as usize) {
                cx.edit(id, rect, format!("{} {name}", date.iso()));
            }
        }
        Event::Text { id, text, .. } => {
            let parsed = parse_date(text, cx.now.date)
                .map(|(date, rest)| (date, rest.trim().to_owned()))
                .filter(|(_, name)| !name.is_empty());
            let index = id.checked_sub(ITEM).map(|i| i as usize).filter(|i| *i < list.len());
            match (index, parsed) {
                (Some(i), Some(event)) => list[i] = event,
                (Some(i), None) if text.trim().is_empty() => {
                    list.remove(i);
                }
                (None, Some(event)) if id == ADD => list.push(event),
                _ if text.trim().is_empty() => return,
                _ => return cx.flash("Start with a date: 1 May Sam"),
            }
            save_events(cx, &list);
        }
        _ => {}
    }
}

const HOLIDAY_SAMPLE: &str = r#"[{"date":"2026-08-31","localName":"Summer bank holiday"},
    {"date":"2026-12-25","localName":"Christmas Day"},{"date":"2026-12-28","localName":"Boxing Day"},
    {"date":"2027-01-01","localName":"New Year’s Day"}]"#;

fn holidays(c: &mut Canvas, cx: &mut Cx) {
    let code: String = cx
        .opt("country")
        .chars()
        .filter(char::is_ascii_alphabetic)
        .take(2)
        .collect::<String>()
        .to_uppercase();
    let url = format!("https://date.nager.at/api/v3/NextPublicHolidays/{code}");
    let title = format!("Holidays · {code}");
    let data = ready!(c, icon::STAR, &title, cx.json(&url, 12 * 3600, HOLIDAY_SAMPLE));
    let mut list: Vec<(Date, &str)> = data
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| Some((Date::parse(h["date"].as_str()?)?, h["localName"].as_str()?)))
        .filter(|h| h.0 >= cx.now.date)
        .collect();
    // Regional holidays can list the same day twice.
    list.dedup_by_key(|h| h.0);
    let mut r = header(c, icon::STAR, &title);
    if c.w < 200.0 {
        let Some((date, name)) = list.first() else { return };
        c.text(name, r.cut_bottom(36.0), t(13.0).wrap().fit());
        c.text(&date.short(), r.cut_bottom(18.0), t(12.0).dim());
        return c.text(&format!("{}d", date.days() - cx.now.date.days()), r, t(40.0).semibold().fit());
    }
    for (date, name) in list.iter().take(fit_rows(r, 25.0, 10)) {
        let mut row = r.cut_top(25.0);
        let away = date.days() - cx.now.date.days();
        c.text(&format!("{away} days"), row.cut_right(62.0), t(12.0).dim().right());
        c.text(&date.short(), row.cut_left(58.0), t(12.0).semibold().accent());
        c.text(name, row, t(13.0));
    }
}

fn week_number(c: &mut Canvas, cx: &mut Cx) {
    let d = cx.now.date;
    let note = format!("Day {} of {}", d.day_of_year(), d.year_len());
    stat(c, icon::CALENDAR, "Week", &d.iso_week().to_string(), &note);
}

fn progress(c: &mut Canvas, title: &str, fraction: f32, note: &str) {
    let color = c.th.accent;
    gauge(c, Gauge { glyph: icon::CALENDAR, title, fraction, value: &percent(fraction), note, color });
}

/// How much of the day, week, month and year has passed.
fn passed(cx: &Cx) -> [f32; 4] {
    let (d, day) = (cx.now.date, cx.now.day_fraction());
    let weekday = (d.weekday() + cx.prefs.sunday_first as usize) % 7;
    [
        day,
        (weekday as f32 + day) / 7.0,
        (d.day as f32 - 1.0 + day) / d.month_len() as f32,
        (d.day_of_year() as f32 - 1.0 + day) / d.year_len() as f32,
    ]
}

fn days_left(n: i64) -> String {
    format!("{n} {} left", if n == 1 { "day" } else { "days" })
}

fn year(c: &mut Canvas, cx: &mut Cx) {
    let d = cx.now.date;
    progress(c, &d.year.to_string(), passed(cx)[3], &days_left(d.year_len() - d.day_of_year()));
}

fn month_gone(c: &mut Canvas, cx: &mut Cx) {
    let d = cx.now.date;
    progress(c, d.month_name(), passed(cx)[2], &days_left((d.month_len() - d.day) as i64));
}

fn week_gone(c: &mut Canvas, cx: &mut Cx) {
    progress(c, "This week", passed(cx)[1], cx.now.date.weekday_name());
}

fn day_gone(c: &mut Canvas, cx: &mut Cx) {
    let left = (crate::time::DAY_MS - cx.now.day_ms()) / 1000;
    progress(c, "Today", passed(cx)[0], &format!("{} left", crate::time::span(left)));
}

fn all_gone(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let d = cx.now.date;
    let year = d.year.to_string();
    let color = c.th.accent;
    for (i, (label, v)) in ["Today", "This week", d.month_name(), &year].iter().zip(passed(cx)).enumerate() {
        meter(c, r.row(i, 4, 2.0), label, &percent(v), v, color);
    }
}

fn year_dots(c: &mut Canvas, cx: &mut Cx) {
    let d = cx.now.date;
    let mut r = body(c);
    let mut foot = r.cut_bottom(18.0);
    let left = days_left(d.year_len() - d.day_of_year());
    c.text(&left, foot.cut_right(120.0), t(12.0).dim().right());
    c.text(&d.year.to_string(), foot, t(12.0).semibold());
    r.cut_bottom(4.0);
    let total = d.year_len() as usize;
    let cols = ((total as f32 * r.w / r.h).sqrt().ceil() as usize).max(1);
    let rows = total.div_ceil(cols);
    let today = d.day_of_year() as usize - 1;
    for i in 0..total {
        let cell = r.cell(i, cols, rows, 0.0);
        let color = match i {
            _ if i == today => c.th.accent,
            _ if i < today => c.th.text.alpha(0.65),
            _ => c.th.track.alpha(0.14),
        };
        let radius = cell.w.min(cell.h) * if i == today { 0.46 } else { 0.32 };
        c.circle(cell.cx(), cell.cy(), radius, color);
    }
}

fn workday(c: &mut Canvas, cx: &mut Cx) {
    let (Some(from), Some(to)) = (parse_hm(cx.opt("from")), parse_hm(cx.opt("to"))) else {
        return parts::hint(
            c,
            icon::CLOCK,
            "Workday",
            "Set your hours in this widget’s options, such as 09:00.",
            None,
        );
    };
    let now = (cx.now.hour * 60 + cx.now.minute) as i64;
    let long = (to - from).rem_euclid(24 * 60).max(1);
    let gone = (now - from).rem_euclid(24 * 60);
    let (fraction, value, note) = if gone < long && cx.now.date.weekday() < 5 {
        (gone as f32 / long as f32, crate::time::span((long - gone) * 60), "to go")
    } else {
        (1.0, "Free".into(), "Not at work")
    };
    let color = c.th.accent;
    gauge(c, Gauge { glyph: icon::CLOCK, title: "Workday", fraction, value: &value, note, color });
}

fn weekend(c: &mut Canvas, cx: &mut Cx) {
    let day = cx.now.date.weekday() as i64;
    if day >= 5 {
        return stat(c, icon::STAR, "Weekend", "It’s here!", "Enjoy it.");
    }
    let left = ((5 - day) * crate::time::DAY_MS - cx.now.day_ms()) / 1000;
    stat(c, icon::STAR, "Weekend in", &crate::time::span(left), "until Saturday");
}

const LUNATION: f64 = 29.530_588_853;

/// Days since the last new moon. Accurate to within several hours.
fn moon_age(epoch_ms: i64) -> f64 {
    // New moon of 6 January 2000, 18:14 UTC.
    const NEW_MOON: f64 = 947_182_440.0;
    ((epoch_ms as f64 / 1000.0 - NEW_MOON) / 86_400.0).rem_euclid(LUNATION)
}

fn moon(c: &mut Canvas, cx: &mut Cx) {
    const PHASES: [&str; 8] = [
        "New moon",
        "Waxing crescent",
        "First quarter",
        "Waxing gibbous",
        "Full moon",
        "Waning gibbous",
        "Last quarter",
        "Waning crescent",
    ];
    let age = moon_age(cx.epoch_ms());
    let phase = age / LUNATION;
    let name = PHASES[(phase * 8.0 + 0.5) as usize % 8];
    let full = ((LUNATION / 2.0 - age).rem_euclid(LUNATION)).round() as i64;
    let lit = (1.0 - (phase * std::f64::consts::TAU).cos()) / 2.0;

    let mut r = body(c);
    let mut foot = if c.w > 200.0 { r.cut_right(r.w - r.h - 16.0) } else { r.cut_bottom(34.0) };
    if c.w > 200.0 {
        foot = foot.center(foot.w, 74.0);
        c.text(&format!("{:.0}% lit", lit * 100.0), foot.cut_bottom(20.0), t(12.0).dim());
    } else {
        r.cut_bottom(4.0);
    }
    let style = if c.w > 200.0 { t(18.0) } else { t(13.0).center() };
    let note = if c.w > 200.0 { t(13.0).dim() } else { t(11.0).dim().center() };
    c.text(name, foot.row(0, 2, 0.0), style.semibold().fit());
    c.text(
        &if full == 0 { "Full today".into() } else { format!("Full in {full} days") },
        foot.row(1, 2, 0.0),
        note,
    );

    let disc = r.square();
    let (cx0, cy0, radius) = (disc.cx(), disc.cy(), disc.w / 2.0);
    c.circle(cx0, cy0, radius, Color::hex(0x3a3f4b));
    // The lit part lies between the bright edge and the day-night line, an ellipse.
    let waxing = phase < 0.5;
    let bulge = (phase * std::f64::consts::TAU).cos() as f32;
    let side = if waxing { 1.0 } else { -1.0 };
    let angle = |i: usize| std::f32::consts::PI * (i as f32 / 40.0 - 0.5);
    let edge = (0..=40).map(|i| (cx0 + side * radius * angle(i).cos(), cy0 + radius * angle(i).sin()));
    let line =
        (0..=40).rev().map(|i| (cx0 + side * bulge * radius * angle(i).cos(), cy0 + radius * angle(i).sin()));
    let shape: Vec<_> = edge.chain(line).collect();
    c.polygon(&shape, Color::hex(0xf1ecd8));
}

fn seasons(c: &mut Canvas, cx: &mut Cx) {
    // Average dates of the equinoxes and solstices, which move by a day at most.
    const STARTS: [(u32, u32); 4] = [(3, 20), (6, 21), (9, 22), (12, 21)];
    const NAMES: [(&str, &str); 4] = [("Spring", "🌷"), ("Summer", "☀️"), ("Autumn", "🍂"), ("Winter", "❄️")];
    let today = cx.now.date;
    let next = (0..4)
        .map(|i| (Date::new(today.year, STARTS[i].0, STARTS[i].1).next_anniversary(today.plus(1)), i))
        .min()
        .unwrap();
    let shift = if cx.opt("side") == "Southern" { 2 } else { 0 };
    let (name, emoji) = NAMES[(next.1 + 3 + shift) % 4];
    let away = next.0.days() - today.days();
    let mut r = body(c);
    let mut foot = r.cut_bottom(40.0);
    c.text(name, foot.cut_top(22.0), t(17.0).semibold().center());
    let following = NAMES[(next.1 + shift) % 4].0;
    c.text(&format!("{following} in {away} days"), foot, t(12.0).dim().center().fit());
    c.text(emoji, r, t(56.0).center().fit());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::DateTime;

    #[test]
    fn moon_matches_known_phases() {
        // Full moon 3 March 2026 11:38 UTC, new moon 12 August 2026 17:37 UTC (a solar eclipse).
        let full = moon_age(DateTime::parse("2026-03-03T11:38").unwrap().epoch_ms());
        assert!((full - LUNATION / 2.0).abs() < 0.7, "{full}");
        let new = moon_age(DateTime::parse("2026-08-12T17:37").unwrap().epoch_ms());
        assert!(new.min(LUNATION - new) < 0.7, "{new}");
    }
}
