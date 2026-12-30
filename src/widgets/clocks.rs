//! Clocks.

use std::f32::consts::TAU;

use super::parts::{body, header};
use super::{Cx, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, on_circle, t};
use crate::geom::Rect;
use crate::icon;
use crate::options::{Opt, choice, toggle};
use crate::theme::Color;
use crate::time::{DateTime, span};

const SECONDS: Opt = toggle("seconds", "Show seconds", false);
const CITY: Opt = choice("city", "City", CITY_NAMES);

/// City and Windows time zone. Keep in step with [`CITY_NAMES`].
const CITIES: &[(&str, &str)] = &[
    ("London", "GMT Standard Time"),
    ("New York", "Eastern Standard Time"),
    ("Los Angeles", "Pacific Standard Time"),
    ("Chicago", "Central Standard Time"),
    ("Denver", "Mountain Standard Time"),
    ("Toronto", "Eastern Standard Time"),
    ("Mexico City", "Central Standard Time (Mexico)"),
    ("São Paulo", "E. South America Standard Time"),
    ("Paris", "Romance Standard Time"),
    ("Berlin", "W. Europe Standard Time"),
    ("Athens", "GTB Standard Time"),
    ("Lagos", "W. Central Africa Standard Time"),
    ("Cairo", "Egypt Standard Time"),
    ("Johannesburg", "South Africa Standard Time"),
    ("Dubai", "Arabian Standard Time"),
    ("Karachi", "Pakistan Standard Time"),
    ("Delhi", "India Standard Time"),
    ("Bangkok", "SE Asia Standard Time"),
    ("Singapore", "Singapore Standard Time"),
    ("Beijing", "China Standard Time"),
    ("Seoul", "Korea Standard Time"),
    ("Tokyo", "Tokyo Standard Time"),
    ("Sydney", "AUS Eastern Standard Time"),
    ("Auckland", "New Zealand Standard Time"),
];

const CITY_NAMES: &[&str] = &{
    let mut names = [""; CITIES.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = CITIES[i].0;
        i += 1;
    }
    names
};

pub const KINDS: &[Kind] = &[
    Kind::new(
        "clock",
        "Digital clock",
        "The time and date, plain and large.",
        &[Wide, Small, Strip, Mini],
        digital,
    )
    .every(Minute)
    .opts(&[SECONDS]),
    Kind::new("clock-stacked", "Stacked clock", "Hours over minutes in big type.", &[Small, Tall], stacked)
        .every(Minute),
    Kind::new("clock-analog", "Analog clock", "A classic round face.", &[Small, Large], analog)
        .every(Minute)
        .opts(&[toggle("seconds", "Show second hand", true)]),
    Kind::new("clock-roman", "Roman clock", "An analog face with Roman numerals.", &[Large, Small], roman)
        .every(Minute),
    Kind::new(
        "clock-flip",
        "Flip clock",
        "Split-flap cards, like an old station board.",
        &[Wide, Strip],
        flip,
    )
    .every(Minute)
    .opts(&[SECONDS]),
    Kind::new(
        "clock-segment",
        "LED clock",
        "Seven-segment digits from an alarm clock.",
        &[Strip, Wide],
        segment,
    )
    .every(Minute)
    .opts(&[SECONDS]),
    Kind::new("clock-words", "Word clock", "The time written as you would say it.", &[Wide, Small], words)
        .every(Minute),
    Kind::new(
        "clock-rings",
        "Ring clock",
        "Hours, minutes and seconds as three rings.",
        &[Small, Large],
        rings,
    )
    .every(Second),
    Kind::new("clock-binary", "Binary clock", "Each digit as a column of lights.", &[Wide, Small], binary)
        .every(Second),
    Kind::new("clock-day", "24-hour dial", "One turn a day, with night shaded.", &[Small, Large], day_dial)
        .every(Minute),
    Kind::new("clock-world", "World clock", "Several cities at a glance.", &[Wide, Large, Small], world)
        .every(Minute)
        .opts(&[CITY_1, CITY_2, CITY_3, CITY_4]),
    Kind::new("clock-city", "City clock", "One city and how far ahead it is.", &[Small, Mini], city)
        .every(Minute)
        .opts(&[CITY]),
    Kind::new("clock-utc", "UTC clock", "Coordinated Universal Time.", &[Mini, Small, Strip], utc)
        .every(Second),
    Kind::new("clock-unix", "Unix time", "Seconds since 1970.", &[Mini, Strip], unix).every(Second),
    Kind::new("clock-beats", "Beat time", "Swatch Internet Time: 1000 beats a day.", &[Mini, Small], beats)
        .every(Ms(5000)),
    Kind::new("clock-hex", "Colour clock", "The time as a colour that drifts all day.", &[Small, Strip], hex)
        .every(Second),
];

const CITY_1: Opt = choice("city1", "First city", CITY_NAMES);
const CITY_2: Opt = choice("city2", "Second city", &rotate(1));
const CITY_3: Opt = choice("city3", "Third city", &rotate(21));
const CITY_4: Opt = choice("city4", "Fourth city", &rotate(22));

/// The city list starting elsewhere, to give each slot its own default.
const fn rotate(by: usize) -> [&'static str; CITIES.len()] {
    let mut names = [""; CITIES.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = CITIES[(i + by) % CITIES.len()].0;
        i += 1;
    }
    names
}

fn date_line(now: DateTime) -> String {
    format!("{}, {} {}", now.date.weekday_name(), now.date.day, now.date.month_name())
}

fn time_text(cx: &mut Cx) -> String {
    let hm = cx.now.hm(cx.prefs.h24);
    if !cx.opt_on("seconds") {
        return hm;
    }
    cx.wake_next_second();
    format!("{hm}:{:02}", cx.now.second)
}

fn digital(c: &mut Canvas, cx: &mut Cx) {
    let mut r = body(c);
    let time = time_text(cx);
    if c.h < 100.0 {
        if c.w > 200.0 {
            c.text(&date_line(cx.now), r.cut_right(r.w * 0.5), t(13.0).dim().right().wrap().fit());
        }
        c.text(&time, r, t(38.0).semibold().fit());
        return;
    }
    let date = r.cut_bottom(26.0);
    c.text(&time, r, t(84.0).semibold().center().fit());
    c.text(&date_line(cx.now), date, t(15.0).dim().center().fit());
}

fn stacked(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let time = cx.now.hm(cx.prefs.h24);
    let (h, m) = time.split_once(':').unwrap_or((&time, ""));
    let size = r.h * 0.52;
    c.text(&format!("{h:0>2}"), r.row(0, 2, 0.0), t(size).bold().center().fit());
    c.text(m, r.row(1, 2, 0.0), t(size).light().center().fit().accent());
}

fn hand(c: &mut Canvas, center: (f32, f32), len: f32, turn: f32, color: Color, width: f32) {
    c.line(on_circle(center, -len * 0.12, turn), on_circle(center, len, turn), color, width);
}

fn hands(c: &mut Canvas, now: DateTime, center: (f32, f32), radius: f32) {
    let minute = (now.minute as f32 + now.second as f32 / 60.0) / 60.0;
    let hour = ((now.hour % 12) as f32 + minute) / 12.0;
    let k = radius / 66.0;
    hand(c, center, radius * 0.52, hour, c.th.text, 5.0 * k);
    hand(c, center, radius * 0.8, minute, c.th.text, 3.0 * k);
}

fn analog(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c).square();
    let (center, radius) = ((r.cx(), r.cy()), r.w / 2.0);
    for i in 0..60 {
        let turn = i as f32 / 60.0;
        let (len, color, width) =
            if i % 5 == 0 { (0.12, c.th.text, 2.0) } else { (0.05, c.th.dim.alpha(0.5), 1.0) };
        c.line(on_circle(center, radius * (1.0 - len), turn), on_circle(center, radius, turn), color, width);
    }
    hands(c, cx.now, center, radius);
    if cx.opt_on("seconds") {
        cx.wake_next_second();
        hand(c, center, radius * 0.86, cx.now.second as f32 / 60.0, c.th.accent, 1.5);
    }
    c.circle(center.0, center.1, radius * 0.05, c.th.accent);
}

fn roman(c: &mut Canvas, cx: &mut Cx) {
    const NUMERALS: [&str; 12] = ["XII", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI"];
    let r = body(c).square();
    let (center, radius) = ((r.cx(), r.cy()), r.w / 2.0);
    c.arc(center, radius - 1.0, 0.0, 1.0, c.th.dim.alpha(0.6), 1.5);
    for (i, n) in NUMERALS.iter().enumerate() {
        let (x, y) = on_circle(center, radius * 0.82, i as f32 / 12.0);
        let size = radius * 0.17;
        c.text(n, Rect::new(x - 25.0, y - 15.0, 50.0, 30.0), t(size).semibold().center());
    }
    hands(c, cx.now, center, radius * 0.85);
    c.circle(center.0, center.1, radius * 0.045, c.th.accent);
}

fn flip(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let text = time_text(cx);
    let parts: Vec<String> = text.split(':').map(|p| format!("{p:0>2}")).collect();
    for (i, part) in parts.iter().enumerate() {
        let cell = r.col(i, parts.len(), 10.0);
        let (top, bottom) = (cell.row(0, 2, 2.0), cell.row(1, 2, 2.0));
        c.fill(top, 8.0, c.th.track.alpha(0.14));
        c.fill(bottom, 8.0, c.th.track.alpha(0.09));
        c.text(part, cell, t(cell.h * 0.86).bold().center().fit());
        c.fill(Rect::new(cell.x, cell.cy() - 1.0, cell.w, 2.0), 0.0, c.th.background.alpha(1.0));
    }
}

fn segment(c: &mut Canvas, cx: &mut Cx) {
    /// Lit segments of each digit: top, top right, bottom right, bottom, bottom left, top left, middle.
    const DIGITS: [u8; 10] = [
        0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111, 0b1111111,
        0b1101111,
    ];
    let r = body(c);
    let text = time_text(cx);
    let units: f32 = text.chars().map(|ch| if ch == ':' { 0.45 } else { 1.0 }).sum();
    let unit = (r.w / units).min(r.h * 0.68);
    let h = (unit * 1.45).min(r.h);
    let (mut x, y) = (r.cx() - unit * units / 2.0, r.cy() - h / 2.0);
    let (on, off, width) = (c.th.accent, c.th.track.alpha(0.05), unit * 0.12);
    for ch in text.chars() {
        let Some(digit) = ch.to_digit(10) else {
            c.circle(x + unit * 0.2, y + h * 0.32, width * 0.6, on);
            c.circle(x + unit * 0.2, y + h * 0.68, width * 0.6, on);
            x += unit * 0.45;
            continue;
        };
        let (left, right) = (x + unit * 0.16, x + unit * 0.8);
        let (top, mid, bottom) = (y + width, y + h / 2.0, y + h - width);
        let g = width * 0.75;
        let bars = [
            ((left + g, top), (right - g, top)),
            ((right, top + g), (right, mid - g)),
            ((right, mid + g), (right, bottom - g)),
            ((left + g, bottom), (right - g, bottom)),
            ((left, mid + g), (left, bottom - g)),
            ((left, top + g), (left, mid - g)),
            ((left + g, mid), (right - g, mid)),
        ];
        for (i, (a, b)) in bars.into_iter().enumerate() {
            let lit = DIGITS[digit as usize] >> i & 1 == 1;
            c.line(a, b, if lit { on } else { off }, width);
        }
        x += unit;
    }
}

fn spoken(hour: u32, minute: u32) -> String {
    const HOURS: [&str; 12] =
        ["twelve", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven"];
    const FIVES: [&str; 7] = ["", "five", "ten", "quarter", "twenty", "twenty-five", "half"];
    let step = ((minute + 2) / 5) as usize;
    let name = |h: u32| HOURS[(h % 12) as usize];
    match step {
        0 => format!("{} o’clock", name(hour)),
        1..=6 => format!("{} past {}", FIVES[step], name(hour)),
        12 => format!("{} o’clock", name(hour + 1)),
        _ => format!("{} to {}", FIVES[12 - step], name(hour + 1)),
    }
}

fn words(c: &mut Canvas, cx: &mut Cx) {
    let mut r = body(c);
    c.text("It’s about", r.cut_top(22.0), t(14.0).dim());
    c.text(&spoken(cx.now.hour, cx.now.minute), r, t(34.0).semibold().wrap().fit());
}

fn rings(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c).square();
    let width = r.w * 0.075;
    let (s, now) = (cx.now.second as f32, cx.now);
    let minute = (now.minute as f32 + s / 60.0) / 60.0;
    let hour = ((now.hour % 12) as f32 + minute) / 12.0;
    let accent = c.th.accent;
    for (i, (v, a)) in [(hour, 1.0), (minute, 0.7), (s / 60.0, 0.4)].into_iter().enumerate() {
        c.ring(r.inset(i as f32 * width * 1.5), width, v, accent.alpha(a));
    }
    c.text(&now.hm(cx.prefs.h24), r.inset(width * 5.2), t(r.w * 0.2).semibold().center().fit());
}

fn binary(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let digits = [cx.now.hour, cx.now.minute, cx.now.second].map(|v| [v / 10, v % 10]).concat();
    for (i, d) in digits.iter().enumerate() {
        let mut col = r.col(i, 6, 4.0);
        c.text(&d.to_string(), col.cut_bottom(18.0), t(12.0).dim().center());
        for bit in 0..4 {
            let cell = col.row(3 - bit, 4, 4.0);
            let color = if d >> bit & 1 == 1 { c.th.accent } else { c.th.track };
            c.circle(cell.cx(), cell.cy(), cell.w.min(cell.h) * 0.42, color);
        }
    }
}

fn day_dial(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c).square();
    let (center, radius) = ((r.cx(), r.cy()), r.w / 2.0);
    let width = radius * 0.16;
    // Midnight is at the bottom, so noon is overhead like the sun.
    c.arc(center, radius - width / 2.0, 0.25, 0.5, Color::hex(0x4f6bb5).alpha(0.55), width);
    c.arc(center, radius - width / 2.0, 0.75, 0.5, Color::hex(0xf5c451).alpha(0.75), width);
    let turn = cx.now.day_fraction() + 0.5;
    c.line(on_circle(center, radius * 0.62, turn), on_circle(center, radius, turn), c.th.text, 3.0);
    for (hour, turn) in [("0", 0.5), ("6", 0.75), ("12", 0.0), ("18", 0.25)] {
        let (x, y) = on_circle(center, radius * 0.66, turn);
        c.text(hour, Rect::new(x - 12.0, y - 8.0, 24.0, 16.0), t(10.0).dim().center());
    }
    c.text(&cx.now.hm(cx.prefs.h24), r.inset(radius * 0.55), t(radius * 0.4).semibold().center().fit());
}

/// The time in a city and its distance from here in minutes.
fn time_in(cx: &Cx, city: &str) -> Option<(DateTime, i64)> {
    let zone = CITIES.iter().find(|c| c.0 == city)?.1;
    let there = DateTime::in_zone(zone)?;
    let ahead = (there.epoch_ms() - DateTime::local().epoch_ms() + 30_000).div_euclid(60_000);
    // Previews have a fixed "now".
    Some((DateTime::from_epoch_ms(cx.now.epoch_ms() + ahead * 60_000), ahead))
}

fn difference(minutes: i64) -> String {
    match minutes {
        0 => "Same time".into(),
        m if m % 60 == 0 => format!("{:+}h", m / 60),
        m => format!("{}{}", if m < 0 { "-" } else { "+" }, span(m.abs() * 60)),
    }
}

fn world(c: &mut Canvas, cx: &mut Cx) {
    let r = header(c, icon::GLOBE, "World clock");
    let rows = if c.h > 200.0 { 4 } else { 3 };
    for (i, key) in ["city1", "city2", "city3", "city4"].iter().take(rows).enumerate() {
        let mut row = r.row(i, rows, 4.0);
        let city = cx.opt(key).to_owned();
        let Some((there, ahead)) = time_in(cx, &city) else { continue };
        let night = !(6..18).contains(&there.hour);
        if c.w > 200.0 {
            c.text(&there.clock(cx.prefs.h24), row.cut_right(92.0), t(20.0).semibold().right().fit());
            c.icon(if night { icon::MOON } else { '\u{E706}' }, row.cut_left(24.0), 14.0, c.th.dim);
            c.text(&difference(ahead), row.cut_right(70.0), t(12.0).dim().right());
        } else {
            c.text(&there.hm(cx.prefs.h24), row.cut_right(48.0), t(15.0).semibold().right());
        }
        c.text(&city, row, t(14.0).fit());
    }
}

fn city(c: &mut Canvas, cx: &mut Cx) {
    let city = cx.opt("city").to_owned();
    let Some((there, ahead)) = time_in(cx, &city) else { return };
    let mut r = body(c);
    if c.h < 100.0 {
        c.text(&city, r.cut_top(17.0), t(12.0).semibold().dim());
        c.text(&there.clock(cx.prefs.h24), r, t(26.0).semibold().fit());
        return;
    }
    c.text(&city, r.cut_top(20.0), t(14.0).semibold().accent().fit());
    c.text(&difference(ahead), r.cut_bottom(18.0), t(12.0).dim());
    c.text(there.date.weekday_name(), r.cut_bottom(18.0), t(12.0).dim());
    c.text(&there.clock(cx.prefs.h24), r, t(40.0).semibold().fit());
}

fn labelled(c: &mut Canvas, label: &str, value: &str) {
    let mut r = body(c);
    c.text(label, r.cut_top(17.0), t(12.0).semibold().dim());
    c.text(value, r, t(if c.h > 100.0 { 40.0 } else { 27.0 }).semibold().fit());
}

fn utc(c: &mut Canvas, _: &mut Cx) {
    let now = DateTime::utc();
    labelled(c, "UTC", &format!("{}:{:02}", now.hm(true), now.second));
}

fn unix(c: &mut Canvas, cx: &mut Cx) {
    labelled(c, "Unix time", &(cx.epoch_ms() / 1000).to_string());
}

fn beats(c: &mut Canvas, cx: &mut Cx) {
    // Beats count from midnight in UTC+1, without daylight saving.
    let ms = (cx.epoch_ms() + 3_600_000).rem_euclid(crate::time::DAY_MS);
    labelled(c, "Beats", &format!("@{:03}", ms / 86_400));
}

fn hex(c: &mut Canvas, cx: &mut Cx) {
    let day = cx.now.day_fraction();
    let light = 0.42 + 0.13 * (cx.now.minute as f32 / 60.0 * TAU).sin();
    let color = Color::hsl(day * 360.0, 0.6, light);
    c.fill(c.bounds(), 16.0, color);
    let mut r = body(c);
    let ink = color.ink();
    c.text(
        &format!("#{:06X}", color.to_hex()),
        r.cut_bottom(20.0),
        t(13.0).mono().center().color(ink.alpha(0.75)),
    );
    let time = format!("{}:{:02}", cx.now.hm(cx.prefs.h24), cx.now.second);
    c.text(&time, r, t(34.0).semibold().center().fit().color(ink));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_the_time() {
        assert_eq!(spoken(17, 15), "quarter past five");
        assert_eq!(spoken(11, 58), "twelve o’clock");
        assert_eq!(spoken(23, 45), "quarter to twelve");
        assert_eq!(spoken(9, 31), "half past nine");
        assert_eq!(spoken(9, 36), "twenty-five to ten");
    }

    #[test]
    fn every_city_has_a_zone() {
        for (city, zone) in CITIES {
            assert!(DateTime::in_zone(zone).is_some(), "{city}: {zone}");
        }
    }
}
