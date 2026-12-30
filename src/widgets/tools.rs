//! Small utilities.

use serde_json::json;

use super::parts::{Roll, body, header, header_with, random, stat};
use super::{Cx, Event, Every::*, Key, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::options::{Opt, choice, list, text};
use crate::platform::http::encode;
use crate::platform::shell;
use crate::theme::Color;

const INPUT: u32 = 1;
const GO: u32 = 2;
const SWAP: u32 = 3;
const LINES: u32 = 4;
const ITEM: u32 = 100;

pub const KINDS: &[Kind] = &[
    Kind::new(
        "calculator",
        "Calculator",
        "Click it, then use the buttons or your keyboard.",
        &[Large],
        calculator,
    )
    .sample(r#"{"text": "12.5*8"}"#)
    .keys()
    .on(calculator_event),
    Kind::new(
        "converter",
        "Unit converter",
        "Length, weight, temperature and more.",
        &[Wide, Small],
        converter,
    )
    .opts(&[UNIT])
    .sample(r#"{"value": "10"}"#)
    .on(converter_event),
    Kind::new("number-bases", "Number bases", "Decimal, hex, binary and octal together.", &[Wide], bases)
        .sample(r#"{"value": "2026"}"#)
        .on(input_event),
    Kind::new("tip", "Tip splitter", "Tip and share of the bill.", &[Wide], tip)
        .opts(&[text("rate", "Tip %", "12.5"), text("people", "People", "2")])
        .sample(r#"{"value": "64.80"}"#)
        .on(input_event),
    Kind::new("dice", "Dice", "Roll one to six dice.", &[Small, Strip, Wide], dice)
        .opts(&[choice("count", "How many", &["2", "1", "3", "4", "5", "6"])])
        .sample(r#"{"roll": [5, 3]}"#)
        .on(dice_event),
    Kind::new("coin", "Coin flip", "Heads or tails.", &[Small, Mini], coin)
        .sample(r#"{"side": "Heads"}"#)
        .on(coin_event),
    Kind::new(
        "random-number",
        "Random number",
        "Any whole number in a range.",
        &[Small, Mini],
        random_number,
    )
    .opts(&[text("low", "From", "1"), text("high", "To", "100")])
    .sample(r#"{"value": "73"}"#)
    .on(random_event),
    Kind::new("decider", "Decision maker", "Can’t choose? Let this pick.", &[Wide, Small], decider)
        .opts(&[text("choices", "Choices, separated by commas", "Pizza, Curry, Sushi, Leftovers")])
        .sample(r#"{"value": "Curry"}"#)
        .on(decider_event),
    Kind::new("eight-ball", "Magic 8 ball", "Ask it a question and click.", &[Small, Large], eight_ball)
        .sample(r#"{"value": "Without a doubt"}"#)
        .on(eight_ball_event),
    Kind::new(
        "color-picker",
        "Colour picker",
        "Copy the colour of anything on your screen.",
        &[Wide, Small],
        picker,
    )
    .sample(r##"{"saved": ["#60A5FA", "#F472B6", "#4ADE80", "#FACC15", "#A78BFA"]}"##)
    .on(picker_event),
    Kind::new("palette", "Palette maker", "Five colours that go together.", &[Wide, Strip], palette)
        .sample(r#"{"hue": 205, "step": 32}"#)
        .on(palette_event),
    Kind::new(
        "launcher",
        "App launcher",
        "Up to eight of your own shortcuts.",
        &[Wide, Large, Tall],
        launcher,
    )
    .opts(&[list(
        "items",
        "Shortcuts",
        "Name = app, folder or web address",
        &[
            ("Notepad", "Notepad = notepad.exe"),
            ("Calculator", "Calculator = calc.exe"),
            ("Paint", "Paint = mspaint.exe"),
            ("Task Manager", "Task Manager = taskmgr.exe"),
            ("Settings", "Settings = ms-settings:"),
        ],
    )])
    .sample(
        r#"{"items": ["Notepad = notepad.exe", "Calculator = calc.exe", "Paint = mspaint.exe",
                "Settings = ms-settings:"]}"#,
    )
    .on(launcher_event),
    Kind::new(
        "folders",
        "Quick folders",
        "Your main folders one click away.",
        &[Wide, Small, Strip],
        folders,
    )
    .on(folders_event),
    Kind::new(
        "settings-links",
        "Settings shortcuts",
        "Jump straight to common Windows settings.",
        &[Wide, Tall],
        settings,
    )
    .on(settings_event),
    Kind::new("search", "Web search", "Type, press Enter, and your browser opens.", &[Strip, Wide], search)
        .opts(&[choice(
            "engine",
            "Search with",
            &["DuckDuckGo", "Google", "Bing", "Wikipedia", "YouTube", "GitHub"],
        )])
        .on(search_event),
    Kind::new("emoji", "Emoji board", "Click an emoji to copy it.", &[Wide, Large], emoji).on(emoji_event),
    Kind::new(
        "symbols",
        "Symbol board",
        "Dashes, arrows and other hard-to-type characters.",
        &[Wide, Small],
        symbols,
    )
    .on(symbols_event),
    Kind::new(
        "shortcuts",
        "Shortcut of the day",
        "Learn a Windows shortcut; click for another.",
        &[Wide, Small],
        shortcuts,
    )
    .every(Minute)
    .on(shortcuts_event),
    Kind::new(
        "text-stats",
        "Text counter",
        "Words and characters in whatever you paste.",
        &[Wide, Large],
        text_stats,
    )
    .sample(r#"{"value": "The quick brown fox jumps over the lazy dog."}"#)
    .on(text_stats_event),
];

/// Up to eight significant decimals, without trailing zeros.
pub fn number(v: f64) -> String {
    if !v.is_finite() {
        return "Error".into();
    }
    if v != 0.0 && !(1e-6..1e15).contains(&v.abs()) {
        return format!("{v:.6e}");
    }
    let s = format!("{v:.8}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Lets a widget with one text box save it under `value`.
fn input_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: INPUT, rect, .. } => cx.edit(INPUT, rect, cx.str("value").to_owned()),
        Event::Text { id: INPUT, text, .. } => cx.set("value", text.trim()),
        _ => {}
    }
}

fn input_box(c: &mut Canvas, r: Rect, value: &str, hint: &str) {
    c.fill(r, 8.0, c.th.track);
    let (text, style) = if value.is_empty() { (hint, t(14.0).dim()) } else { (value, t(16.0).semibold()) };
    c.text(text, r.pad(10.0, 0.0), style);
    c.hit(r, INPUT);
}

// --- Calculator ---

/// Works out `+ - * / % ^ ( )`, with the usual precedence. `%` divides by 100.
fn evaluate(text: &str) -> Option<f64> {
    struct Parser<'a>(std::iter::Peekable<std::str::Chars<'a>>, u32);
    impl Parser<'_> {
        fn sum(&mut self) -> Option<f64> {
            let mut v = self.product()?;
            while let Some(op) = self.0.next_if(|c| "+-".contains(*c)) {
                let rhs = self.product()?;
                v = if op == '+' { v + rhs } else { v - rhs };
            }
            Some(v)
        }
        fn product(&mut self) -> Option<f64> {
            let mut v = self.unary()?;
            while let Some(op) = self.0.next_if(|c| "*/".contains(*c)) {
                let rhs = self.unary()?;
                v = if op == '*' { v * rhs } else { v / rhs };
            }
            Some(v)
        }
        fn unary(&mut self) -> Option<f64> {
            // Limits nesting so a silly input cannot overflow the stack.
            self.1 = self.1.checked_add(1).filter(|d| *d < 200)?;
            let v = if self.0.next_if_eq(&'-').is_some() { -self.unary()? } else { self.power()? };
            self.1 -= 1;
            Some(v)
        }
        fn power(&mut self) -> Option<f64> {
            let mut v = self.atom()?;
            while self.0.next_if_eq(&'%').is_some() {
                v /= 100.0;
            }
            if self.0.next_if_eq(&'^').is_some() { Some(v.powf(self.unary()?)) } else { Some(v) }
        }
        fn atom(&mut self) -> Option<f64> {
            if self.0.next_if_eq(&'(').is_some() {
                let v = self.sum()?;
                self.0.next_if_eq(&')')?;
                return Some(v);
            }
            let mut digits = String::new();
            while let Some(d) = self.0.next_if(|c| c.is_ascii_digit() || *c == '.') {
                digits.push(d);
            }
            digits.parse().ok()
        }
    }
    let text: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '×' => '*',
            '÷' => '/',
            '−' => '-',
            c => c,
        })
        .collect();
    let mut parser = Parser(text.chars().peekable(), 0);
    let v = parser.sum()?;
    (parser.0.peek().is_none() && v.is_finite()).then_some(v)
}

const KEYS: [&str; 20] =
    ["C", "(", ")", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "0", ".", "⌫", "="];

fn calculator(c: &mut Canvas, cx: &mut Cx) {
    let mut r = body(c);
    let mut screen = r.cut_top(74.0);
    let text = cx.str("text").to_owned();
    let shown = text.replace('*', "×").replace('/', "÷");
    let answer = evaluate(&text).map(number);
    c.hit(screen, INPUT);
    c.text(&shown, screen.cut_top(28.0), t(17.0).dim().right().fit());
    c.text(
        answer.as_deref().unwrap_or(if text.is_empty() { "0" } else { "…" }),
        screen,
        t(38.0).semibold().right().fit(),
    );
    r.cut_top(8.0);
    for (i, key) in KEYS.iter().enumerate() {
        let cell = r.cell(i, 4, 5, 6.0);
        let id = ITEM + i as u32;
        match *key {
            "=" => c.primary(cell, key, id),
            _ => {
                let quiet = key.chars().all(|k| k.is_ascii_digit() || k == '.');
                c.fill(cell, 8.0, c.th.track.alpha(if quiet { 0.07 } else { 0.15 }));
                c.text(key, cell, t(18.0).semibold().center());
                c.hit(cell, id);
            }
        }
    }
}

fn calculator_event(cx: &mut Cx, event: Event) {
    let mut text = cx.str("text").to_owned();
    match event {
        Event::Click { id: INPUT, rect, .. } => return cx.edit(INPUT, rect, text),
        Event::Text { id: INPUT, text, .. } => return cx.set("text", text.trim()),
        Event::Key(Key::Backspace) => drop(text.pop()),
        Event::Key(Key::Enter | Key::Char('=')) => {
            if let Some(v) = evaluate(&text) {
                text = number(v);
            }
        }
        Event::Key(Key::Char(ch)) if ch.is_ascii_digit() || ".,+-*/%^()".contains(ch) => {
            text.push(if ch == ',' { '.' } else { ch });
        }
        Event::Key(Key::Char('c' | 'C')) => text.clear(),
        Event::Click { id, .. } => match KEYS[(id - ITEM) as usize] {
            "C" => text.clear(),
            "⌫" => drop(text.pop()),
            "=" => {
                if let Some(v) = evaluate(&text) {
                    text = number(v);
                }
            }
            key => text.push_str(key),
        },
        _ => return,
    }
    cx.set("text", text);
}

// --- Conversions ---

const UNIT: Opt = choice(
    "unit",
    "Convert",
    &[
        "km → miles",
        "m → feet",
        "cm → inches",
        "kg → pounds",
        "g → ounces",
        "litres → pints",
        "litres → US gallons",
        "°C → °F",
        "km/h → mph",
        "m² → ft²",
        "hectares → acres",
        "kWh → MJ",
        "MB → MiB",
        "bar → psi",
    ],
);

/// Multiply and then add to convert forwards, matching the order of [`UNIT`].
const FACTORS: [(f64, f64); 14] = [
    (0.621371, 0.0),
    (3.28084, 0.0),
    (0.393701, 0.0),
    (2.204623, 0.0),
    (0.035274, 0.0),
    (1.759754, 0.0),
    (0.264172, 0.0),
    (1.8, 32.0),
    (0.621371, 0.0),
    (10.763910, 0.0),
    (2.471054, 0.0),
    (3.6, 0.0),
    (0.953674, 0.0),
    (14.503774, 0.0),
];

fn converter(c: &mut Canvas, cx: &mut Cx) {
    let crate::options::OptKind::Choice(names) = UNIT.kind else { return };
    let index = names.iter().position(|n| *n == cx.opt("unit")).unwrap_or(0);
    let back = cx.get("back") == true;
    let (left, right) = names[index].split_once(" → ").unwrap_or(("", ""));
    let (from, to) = if back { (right, left) } else { (left, right) };
    let (scale, offset) = FACTORS[index];
    let value = evaluate(cx.str("value")).unwrap_or(1.0);
    let result = if back { (value - offset) / scale } else { value * scale + offset };
    let result = number((result * 1e4).round() / 1e4);
    let mut r = header(c, icon::REFRESH, &format!("{from} to {to}"));
    let cells = if c.w > 200.0 {
        let swap = r.center(34.0, 34.0);
        c.icon_button(swap, '\u{E8AB}', SWAP);
        let mid = r.center(r.w, 62.0);
        [mid.col(0, 2, 56.0), mid.col(1, 2, 56.0)]
    } else {
        c.hit(r.cut_top(0.0), SWAP);
        [r.row(0, 2, 6.0), r.row(1, 2, 6.0)]
    };
    input_box(c, cells[0], &format!("{} {from}", number(value)), "");
    c.text(&format!("{result} {to}"), cells[1].pad(10.0, 0.0), t(18.0).semibold().fit());
    if c.w < 200.0 {
        c.hit(cells[1], SWAP);
    }
}

fn converter_event(cx: &mut Cx, event: Event) {
    if let Event::Click { id: SWAP, .. } = event {
        let back = cx.get("back") == true;
        return cx.set("back", !back);
    }
    input_event(cx, event);
}

fn bases(c: &mut Canvas, cx: &mut Cx) {
    let text = cx.str("value").to_lowercase();
    let parsed = match text.as_bytes() {
        [b'0', b'x', ..] => u64::from_str_radix(&text[2..], 16),
        [b'0', b'b', ..] => u64::from_str_radix(&text[2..], 2),
        [b'0', b'o', ..] => u64::from_str_radix(&text[2..], 8),
        _ => text.parse(),
    };
    let mut r = header(c, icon::TOOLS, "Number bases");
    let mut left = r.cut_left(110.0);
    input_box(c, left.cut_top(38.0), &text, "Number");
    c.text("0x, 0b and 0o work too", left, t(10.0).dim().wrap());
    r.cut_left(14.0);
    let Ok(v) = parsed else { return c.text("Type a whole number", r, t(13.0).dim()) };
    for (i, (name, s)) in [
        ("Dec", v.to_string()),
        ("Hex", format!("{v:X}")),
        ("Oct", format!("{v:o}")),
        ("Bin", format!("{v:b}")),
    ]
    .iter()
    .enumerate()
    {
        let mut row = r.row(i, 4, 0.0);
        c.text(name, row.cut_left(34.0), t(12.0).dim());
        c.text(s, row, t(14.0).mono().fit());
    }
}

fn tip(c: &mut Canvas, cx: &mut Cx) {
    let bill = evaluate(cx.str("value")).unwrap_or(0.0).max(0.0);
    let (rate, people) = (cx.opt_num("rate", 0.0, 100.0), cx.opt_num("people", 1.0, 100.0).round());
    let tip = bill * rate / 100.0;
    let mut r = header(c, '\u{E825}', &format!("{}% tip, {people} people", number(rate)));
    let left = r.cut_left(110.0);
    let value = cx.str("value").to_owned();
    input_box(c, left.center(left.w, 44.0), &value, "Bill");
    r.cut_left(16.0);
    let rows = [("Tip", tip), ("Total", bill + tip), ("Each", (bill + tip) / people)];
    for (i, (label, v)) in rows.into_iter().enumerate() {
        let mut row = r.row(i, 3, 0.0);
        c.text(label, row.cut_left(50.0), t(13.0).dim());
        c.text(
            &format!("{v:.2}"),
            row,
            if i == 2 { t(24.0).semibold().accent().right() } else { t(16.0).right() },
        );
    }
}

// --- Chance ---

fn dice(c: &mut Canvas, cx: &mut Cx) {
    /// Which of the nine positions have a pip on each face.
    const PIPS: [u16; 6] = [0b000010000, 0b100000001, 0b100010001, 0b101000101, 0b101010101, 0b101101101];
    let n: usize = cx.opt("count").parse().unwrap_or(2);
    let rolling = Roll::going(cx);
    let face = |i| if rolling { random(6) + 1 } else { cx.get("roll")[i].as_u64().unwrap_or(6) as usize };
    let rolls: Vec<usize> = (0..n).map(|i| face(i).clamp(1, 6)).collect();
    let mut r = body(c);
    if c.h > 100.0 {
        let total: usize = rolls.iter().sum();
        c.text(
            &if rolling { "…".into() } else { total.to_string() },
            r.cut_bottom(28.0),
            t(20.0).semibold().center(),
        );
    }
    let cols = if c.w < 200.0 { n.div_ceil(if n > 2 { 2 } else { 1 }) } else { n };
    let rows = n.div_ceil(cols);
    for (i, face) in rolls.iter().enumerate() {
        let die = r.cell(i, cols, rows, 8.0).square();
        c.fill(die, die.w * 0.2, Color::hex(0xf8fafc));
        for p in (0..9).filter(|p| PIPS[face - 1] >> p & 1 == 1) {
            let pip = die.inset(die.w * 0.14).cell(p, 3, 3, 0.0);
            c.circle(pip.cx(), pip.cy(), die.w * 0.085, Color::hex(0x1e293b));
        }
    }
    c.hit(c.bounds(), GO);
}

fn dice_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        Roll::start(cx);
        cx.set("roll", json!((0..6).map(|_| random(6) + 1).collect::<Vec<_>>()));
    }
}

fn coin(c: &mut Canvas, cx: &mut Cx) {
    let spinning = Roll::going(cx);
    let side = if spinning { String::new() } else { cx.str("side").to_owned() };
    let mut r = body(c);
    let label = if c.h < 100.0 { r.cut_right(r.w - 60.0) } else { r.cut_bottom(26.0) };
    let disc = r.square();
    if spinning {
        // Edge on every other moment.
        let turn = (cx.epoch_ms() as f32 / 45.0).sin().abs().max(0.12);
        c.fill(disc.center(disc.w * turn, disc.h), disc.w / 2.0, Color::hex(0xf5cc4d));
        return c.text("…", label, t(16.0).semibold().center());
    }
    c.circle(disc.cx(), disc.cy(), disc.w / 2.0, Color::hex(0xd9a520));
    c.circle(disc.cx(), disc.cy(), disc.w * 0.42, Color::hex(0xf5cc4d));
    let mark = side.get(..1).unwrap_or("?");
    c.text(mark, disc, t(disc.w * 0.5).bold().center().color(Color::hex(0x7a5a0a)));
    c.text(if side.is_empty() { "Flip" } else { &side }, label, t(16.0).semibold().center());
    c.hit(c.bounds(), GO);
}

fn coin_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        Roll::start(cx);
        cx.set("side", ["Heads", "Tails"][random(2)]);
    }
}

fn random_number(c: &mut Canvas, cx: &mut Cx) {
    let title = format!("{} to {}", cx.opt("low"), cx.opt("high"));
    let value = if Roll::going(cx) { draw_number(cx).to_string() } else { cx.str("value").to_owned() };
    stat(c, icon::REFRESH, &title, if value.is_empty() { "?" } else { &value }, "Click to draw");
    c.hit(c.bounds(), GO);
}

fn draw_number(cx: &Cx) -> i64 {
    let (a, b) = (cx.opt_num("low", -1e9, 1e9) as i64, cx.opt_num("high", -1e9, 1e9) as i64);
    a.min(b) + random((a.abs_diff(b) + 1) as usize) as i64
}

fn random_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        Roll::start(cx);
        cx.set("value", draw_number(cx).to_string());
    }
}

fn decider(c: &mut Canvas, cx: &mut Cx) {
    let value = match Roll::going(cx) {
        true => choices(cx).get(random(choices(cx).len())).cloned().unwrap_or_default(),
        false => cx.str("value").to_owned(),
    };
    let mut r = header(c, '\u{E897}', "Let me decide");
    c.primary(r.cut_bottom(32.0), "Pick one", GO);
    r.cut_bottom(4.0);
    c.text(if value.is_empty() { "…" } else { &value }, r, t(28.0).semibold().center().wrap().fit());
}

fn choices(cx: &Cx) -> Vec<String> {
    cx.opt("choices").split(',').map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()).collect()
}

fn decider_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        let choices = choices(cx);
        if choices.is_empty() {
            return cx.options();
        }
        Roll::start(cx);
        cx.set("value", choices[random(choices.len())].as_str());
    }
}

fn eight_ball(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c).square();
    c.circle(r.cx(), r.cy(), r.w / 2.0, Color::hex(0x0b0d12));
    c.circle(r.cx() - r.w * 0.17, r.cy() - r.w * 0.28, r.w * 0.06, Color::WHITE.alpha(0.25));
    c.circle(r.cx(), r.cy(), r.w * 0.31, Color::hex(0x23307a));
    let value = if Roll::going(cx) { "…".to_owned() } else { cx.str("value").to_owned() };
    let window = r.center(r.w * 0.5, r.w * 0.42);
    let text = if value.is_empty() { "8" } else { &value };
    let size = if value.is_empty() { r.w * 0.3 } else { r.w * 0.1 };
    c.text(text, window, t(size).semibold().center().wrap().fit().color(Color::WHITE));
    c.hit(c.bounds(), GO);
}

fn eight_ball_event(cx: &mut Cx, event: Event) {
    const ANSWERS: [&str; 16] = [
        "It is certain",
        "Without a doubt",
        "Yes, definitely",
        "Most likely",
        "Outlook good",
        "Signs point to yes",
        "Reply hazy, try again",
        "Ask again later",
        "Better not tell you now",
        "Cannot predict now",
        "Concentrate and ask again",
        "Don’t count on it",
        "My reply is no",
        "Outlook not so good",
        "Very doubtful",
        "Absolutely not",
    ];
    if let Event::Click { .. } = event {
        Roll::start(cx);
        cx.set("value", ANSWERS[random(ANSWERS.len())]);
    }
}

// --- Colour ---

fn parse_color(s: &str) -> Option<Color> {
    u32::from_str_radix(s.trim_start_matches('#'), 16).ok().map(Color::hex)
}

const SAVED: usize = 5;

fn saved_colors(cx: &Cx) -> Vec<String> {
    cx.get("saved").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}

/// When picking ends, or 0.
#[derive(Default)]
struct Picking(i64);

fn picker(c: &mut Canvas, cx: &mut Cx) {
    let now = cx.epoch_ms();
    let end = cx.mem.of::<Picking>().0;
    let live = if end > 0 { shell::color_at_cursor() } else { None };
    if let Some(color) = live.filter(|_| now >= end) {
        cx.mem.of::<Picking>().0 = 0;
        let text = format!("#{color:06X}");
        let mut saved = saved_colors(cx);
        saved.retain(|s| *s != text);
        saved.insert(0, text.clone());
        saved.truncate(SAVED);
        cx.set("saved", saved);
        cx.copy(&text);
    }
    let picking = end > now;
    if picking {
        cx.wake_in(60);
    }
    let saved = saved_colors(cx);
    let latest = saved.first().and_then(|s| parse_color(s)).map(Color::to_hex);
    let shown = live.filter(|_| picking).or(latest);

    let mut r = header(c, '\u{E790}', "Colour picker");
    let button = r.cut_bottom(28.0);
    if picking {
        let left = (end - now + 999) / 1000;
        c.primary(button, &format!("Point at a colour… {left}"), GO);
    } else {
        c.button(button, "Pick from the screen", GO);
    }
    r.cut_bottom(8.0);
    if c.w > 200.0 && !saved.is_empty() {
        let row = r.cut_bottom(24.0);
        r.cut_bottom(8.0);
        for (i, s) in saved.iter().enumerate().take(SAVED) {
            let cell = row.col(i, SAVED, 6.0);
            c.fill(cell, 7.0, parse_color(s).unwrap_or(c.th.track));
            c.hit(cell, ITEM + i as u32);
        }
    }
    let Some(shown) = shown else {
        return c.text(
            "The colour under your pointer is copied after 3 seconds",
            r,
            t(12.0).dim().wrap().fit(),
        );
    };
    let swatch = r.cut_left(r.h);
    c.fill(swatch, 9.0, Color::hex(shown));
    c.stroke(swatch, 9.0, c.th.track, 1.0);
    if !picking {
        c.hit(swatch, ITEM);
    }
    r.cut_left(10.0);
    let rgb = format!("{} {} {}", shown >> 16, shown >> 8 & 255, shown & 255);
    c.text(&format!("#{shown:06X}"), r.row(0, 2, 0.0), t(18.0).semibold().mono().fit());
    c.text(&rgb, r.row(1, 2, 0.0), t(12.0).dim().fit());
}

fn picker_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: GO, .. } => {
            let end = cx.epoch_ms() + 3000;
            let state = cx.mem.of::<Picking>();
            state.0 = if state.0 > 0 { 0 } else { end };
        }
        Event::Click { id: id @ ITEM.., .. } => {
            if let Some(color) = saved_colors(cx).get((id - ITEM) as usize) {
                cx.copy(color);
            }
        }
        _ => {}
    }
}

fn palette_colors(cx: &Cx) -> [Color; 5] {
    let hue = cx.num("hue") as f32;
    let step = cx.num("step") as f32;
    std::array::from_fn(|i| Color::hsl(hue + step * i as f32, 0.62, 0.38 + 0.09 * i as f32))
}

fn palette(c: &mut Canvas, cx: &mut Cx) {
    let mut r = body(c);
    let button = if c.h > 100.0 { r.cut_bottom(32.0) } else { r.cut_right(40.0) };
    if c.h > 100.0 {
        c.button(button, "New palette", GO);
        r.cut_bottom(8.0);
    } else {
        c.icon_button(button, icon::REFRESH, GO);
        r.cut_right(8.0);
    }
    for (i, color) in palette_colors(cx).into_iter().enumerate() {
        let cell = r.col(i, 5, 6.0);
        c.fill(cell, 8.0, color);
        let label = Rect { y: cell.bottom() - 20.0, h: 16.0, ..cell };
        c.text(&format!("{:06X}", color.to_hex()), label, t(10.0).mono().center().color(color.ink()));
        c.hit(cell, ITEM + i as u32);
    }
}

fn palette_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: GO, .. } => {
            cx.set("hue", random(360) as i64);
            cx.set("step", [12, 24, 32, 72, 120, 180][random(6)]);
        }
        Event::Click { id: id @ ITEM.., .. } => {
            cx.copy(&format!("#{:06X}", palette_colors(cx)[(id - ITEM) as usize % 5].to_hex()));
        }
        _ => {}
    }
}

// --- Launching ---

const TILES: usize = 8;

/// Splits `Name = target`. Without a name, the file name is used.
fn shortcut(line: &str) -> (String, String) {
    match line.split_once('=') {
        // An address may contain "=" itself, so only a short first part is a name.
        Some((name, target)) if !name.contains(['/', '\\', ':']) => {
            (name.trim().into(), target.trim().into())
        }
        _ => {
            let target = line.trim().trim_end_matches(['/', '\\']);
            let name = target.rsplit(['/', '\\']).next().unwrap_or(target);
            (name.trim_end_matches(".exe").trim_end_matches(".lnk").into(), line.trim().into())
        }
    }
}

fn tile(c: &mut Canvas, r: Rect, glyph: char, label: &str, id: u32) {
    c.fill(r, 10.0, c.th.track);
    c.hit(r, id);
    if r.h >= 50.0 && r.w < 130.0 {
        let mut r = r.center(r.w - 8.0, 44.0);
        c.icon(glyph, r.cut_top(26.0), 18.0, c.th.accent);
        return c.text(label, r, t(11.0).center());
    }
    let mut r = r.pad(10.0, 0.0);
    c.icon(glyph, r.cut_left(20.0), 14.0, c.th.accent);
    r.cut_left(6.0);
    c.text(label, r, t(13.0));
}

fn launcher(c: &mut Canvas, cx: &mut Cx) {
    let items = cx.opt_list("items");
    let r = header_with(c, icon::GRID, "Launcher", &[(icon::ADD, INPUT), (icon::EDIT, GO)]);
    if items.is_empty() {
        c.text(
            "Click + and type something like: Mail = https://mail.example.com",
            r,
            t(12.0).dim().wrap().center(),
        );
        return c.hit(r, INPUT);
    }
    let n = items.len().min(TILES);
    let cols = match c.w < 200.0 {
        true => 1,
        // Tall tiles look odd, so a tall card gets fewer to a row.
        false => n.clamp(2, if c.h > 200.0 { 2 } else { 4 }),
    };
    let rows = n.div_ceil(cols);
    for (i, line) in items.iter().take(TILES).enumerate() {
        let (name, target) = shortcut(line);
        let glyph = if target.starts_with("http") { icon::GLOBE } else { '\u{E8A7}' };
        tile(c, r.cell(i, cols, rows, 6.0), glyph, &name, ITEM + i as u32);
    }
}

fn launcher_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: GO, .. } => cx.options(),
        Event::Click { id: INPUT, .. } => {
            cx.ask(INPUT, Rect::new(10.0, 8.0, 140.0, 34.0), "Name = app or link");
        }
        Event::Click { id: id @ ITEM.., .. } => {
            if let Some(line) = cx.opt_list("items").get((id - ITEM) as usize) {
                cx.act(|| shell::open(&shortcut(line).1));
            }
        }
        Event::Text { id: INPUT, text, .. } if !text.trim().is_empty() => {
            let mut items = cx.opt_list("items");
            if items.len() >= TILES {
                return cx.flash("Eight is the most");
            }
            items.push(text.trim().to_owned());
            cx.set("items", items);
        }
        _ => {}
    }
}

const FOLDERS: [(&str, char); 6] = [
    ("Desktop", '\u{E7F4}'),
    ("Documents", '\u{E8A5}'),
    ("Downloads", '\u{E896}'),
    ("Pictures", '\u{E8B9}'),
    ("Music", '\u{E8D6}'),
    ("Videos", '\u{E714}'),
];

fn folders(c: &mut Canvas, _: &mut Cx) {
    let r = c.bounds().inset(10.0);
    let (cols, rows) = if c.h < 100.0 {
        (6, 1)
    } else if c.w > 200.0 {
        (3, 2)
    } else {
        (2, 3)
    };
    for (i, (name, glyph)) in FOLDERS.into_iter().enumerate() {
        let cell = r.cell(i, cols, rows, 6.0);
        if c.w > 200.0 && c.h > 100.0 {
            tile(c, cell, glyph, name, ITEM + i as u32);
        } else {
            c.fill(cell, 10.0, c.th.track);
            c.icon(glyph, cell, 18.0, c.th.accent);
            c.hit(cell, ITEM + i as u32);
        }
    }
}

fn folders_event(cx: &mut Cx, event: Event) {
    if let Event::Click { id, .. } = event {
        cx.act(|| {
            if let Some(path) = shell::known_folder(FOLDERS[(id - ITEM) as usize].0) {
                shell::open(&path.to_string_lossy());
            }
        });
    }
}

const SETTINGS: [(&str, char, &str); 8] = [
    ("Display", '\u{E7F4}', "display"),
    ("Sound", icon::VOLUME, "sound"),
    ("Bluetooth", '\u{E702}', "bluetooth"),
    ("Network", icon::NETWORK, "network"),
    ("Apps", icon::GRID, "appsfeatures"),
    ("Storage", icon::DISK, "storagesense"),
    ("Updates", icon::REFRESH, "windowsupdate"),
    ("Personalise", '\u{E771}', "personalization"),
];

fn settings(c: &mut Canvas, _: &mut Cx) {
    let r = c.bounds().inset(10.0);
    let (cols, rows) = if c.w > 200.0 { (4, 2) } else { (1, 8) };
    for (i, (name, glyph, _)) in SETTINGS.into_iter().enumerate() {
        tile(c, r.cell(i, cols, rows, 6.0), glyph, name, ITEM + i as u32);
    }
}

fn settings_event(cx: &mut Cx, event: Event) {
    if let Event::Click { id, .. } = event {
        cx.act(|| shell::open(&format!("ms-settings:{}", SETTINGS[(id - ITEM) as usize].2)));
    }
}

fn search(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let field = r.center(r.w, 44.0);
    c.fill(field, 22.0, c.th.track);
    let mut inner = field.pad(16.0, 0.0);
    c.icon(icon::SEARCH, inner.cut_left(20.0), 15.0, c.th.accent);
    inner.cut_left(8.0);
    c.text(&format!("Search {}", cx.opt("engine")), inner, t(15.0).dim());
    c.hit(inner, INPUT);
}

fn search_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: INPUT, rect, .. } => cx.edit(INPUT, rect.pad(0.0, 6.0), ""),
        Event::Text { id: INPUT, text, .. } if !text.trim().is_empty() => {
            let base = match cx.opt("engine") {
                "Google" => "https://www.google.com/search?q=",
                "Bing" => "https://www.bing.com/search?q=",
                "Wikipedia" => "https://en.wikipedia.org/w/index.php?search=",
                "YouTube" => "https://www.youtube.com/results?search_query=",
                "GitHub" => "https://github.com/search?q=",
                _ => "https://duckduckgo.com/?q=",
            };
            cx.open_url(&format!("{base}{}", encode(text.trim())));
        }
        _ => {}
    }
}

// --- Boards ---

const EMOJI: [&str; 45] = [
    "😀", "😂", "🙂", "😉", "😍", "😘", "😎", "🤔", "😴", "😭", "😡", "🥳", "😅", "🙄", "😬", "👍", "👎",
    "👏", "🙏", "💪", "👋", "🤝", "✌️", "👀", "❤️", "💔", "🔥", "✨", "🎉", "🎂", "✅", "❌", "⚠️", "❓",
    "💡", "🚀", "⭐", "☕", "🍕", "🍺", "🏠", "🐶", "🐱", "🌧️", "☀️",
];
const SYMBOLS: [&str; 32] = [
    "–", "—", "…", "•", "·", "“", "”", "‘", "’", "«", "»", "°", "×", "÷", "±", "≈", "≠", "≤", "≥", "∞", "√",
    "π", "→", "←", "↑", "↓", "✓", "✗", "€", "£", "©", "™",
];

/// As many of the symbols as fit in cells about `cell` wide, stretched to fill the card.
fn board(c: &mut Canvas, all: &[&str], cell: f32) {
    let r = c.bounds().inset(10.0);
    let cols = ((r.w / cell) as usize).max(1);
    let rows = ((r.h / cell) as usize).clamp(1, all.len().div_ceil(cols));
    for (i, symbol) in all.iter().take(cols * rows).enumerate() {
        let cell = r.cell(i, cols, rows, 3.0);
        c.fill(cell, 7.0, c.th.track.alpha(0.05));
        c.text(symbol, cell, t(cell.w.min(cell.h) * 0.58).center());
        c.hit(cell, ITEM + i as u32);
    }
}

fn copy_from(cx: &mut Cx, event: Event, all: &[&str]) {
    if let Event::Click { id, .. } = event {
        cx.copy(all[(id - ITEM) as usize]);
    }
}

fn emoji(c: &mut Canvas, _: &mut Cx) {
    board(c, &EMOJI, if c.h > 200.0 { 44.0 } else { 34.0 });
}

fn emoji_event(cx: &mut Cx, event: Event) {
    copy_from(cx, event, &EMOJI);
}

fn symbols(c: &mut Canvas, _: &mut Cx) {
    board(c, &SYMBOLS, if c.w > 200.0 { 34.0 } else { 27.0 });
}

fn symbols_event(cx: &mut Cx, event: Event) {
    copy_from(cx, event, &SYMBOLS);
}

fn shortcuts(c: &mut Canvas, cx: &mut Cx) {
    const SHORTCUTS: [(&str, &str); 20] = [
        ("Win + V", "Open clipboard history"),
        ("Win + .", "Open the emoji panel"),
        ("Win + Shift + S", "Capture part of the screen"),
        ("Win + D", "Show or hide the desktop"),
        ("Win + E", "Open File Explorer"),
        ("Win + L", "Lock your PC"),
        ("Win + Tab", "See all windows and desktops"),
        ("Win + Ctrl + D", "Add a virtual desktop"),
        ("Win + Ctrl + →", "Go to the next virtual desktop"),
        ("Win + ←", "Snap a window to the left"),
        ("Win + X", "Open the power-user menu"),
        ("Win + I", "Open Settings"),
        ("Win + P", "Choose how a second screen works"),
        ("Win + K", "Cast to another device"),
        ("Win + G", "Open the Game Bar"),
        ("Win + H", "Type with your voice"),
        ("Win + +", "Zoom in with Magnifier"),
        ("Ctrl + Shift + Esc", "Open Task Manager"),
        ("Ctrl + Shift + T", "Reopen a closed browser tab"),
        ("Alt + Print Screen", "Capture the active window"),
    ];
    let day = cx.now.date.days() + cx.int("skip");
    let (keys, what) = SHORTCUTS[day.rem_euclid(SHORTCUTS.len() as i64) as usize];
    let mut r = header(c, '\u{E765}', "Shortcut of the day");
    c.text(keys, r.cut_top(r.h * 0.55), t(28.0).semibold().accent().fit());
    c.text(what, r, t(15.0).wrap().top().fit());
    c.hit(c.bounds(), GO);
}

fn shortcuts_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        cx.set("skip", cx.int("skip") + 1);
    }
}

fn text_stats_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { rect, .. } => cx.edit_lines(LINES, rect, cx.str("value").to_owned()),
        Event::Text { id: LINES, text, .. } => cx.set("value", text),
        _ => {}
    }
}

fn text_stats(c: &mut Canvas, cx: &mut Cx) {
    let text = cx.str("value").to_owned();
    let mut r = header(c, '\u{E8D2}', "Text counter");
    let foot = r.cut_bottom(40.0);
    r.cut_bottom(6.0);
    c.fill(r, 8.0, c.th.track);
    let (shown, style) =
        if text.is_empty() { ("Click and paste some text", t(12.0).dim()) } else { (&text[..], t(12.0)) };
    c.text(shown, r.pad(9.0, 6.0), style.wrap().top());
    c.hit(r, LINES);
    let words = text.split_whitespace().count();
    // 230 words a minute is a typical silent reading speed.
    let stats = [
        ("Words", words.to_string()),
        ("Characters", text.chars().count().to_string()),
        ("Minutes to read", words.div_ceil(230).to_string()),
    ];
    for (i, (label, v)) in stats.iter().enumerate() {
        let mut cell = foot.col(i, 3, 6.0);
        c.text(label, cell.cut_bottom(15.0), t(10.0).dim().center());
        c.text(v, cell, t(17.0).semibold().center());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculator_follows_precedence() {
        assert_eq!(evaluate("2+3×4"), Some(14.0));
        assert_eq!(evaluate("(2+3)*4 − 1"), Some(19.0));
        assert_eq!(evaluate("-2^2"), Some(-4.0));
        assert_eq!(evaluate("2^3^2"), Some(512.0));
        assert_eq!(evaluate("200*15%"), Some(30.0));
        for bad in ["", "2+", "1/0", "(1", "1 2 a", "..", &"(".repeat(10_000)] {
            assert_eq!(evaluate(bad), None, "{bad:.20}");
        }
    }

    #[test]
    fn numbers_read_cleanly() {
        assert_eq!(number(0.1 + 0.2), "0.3");
        assert_eq!(number(100.0), "100");
        assert_eq!(number(-0.0), "0");
    }

    #[test]
    fn every_unit_has_a_factor() {
        let crate::options::OptKind::Choice(names) = UNIT.kind else { panic!() };
        assert_eq!(names.len(), FACTORS.len());
    }

    #[test]
    fn shortcuts_split_into_name_and_target() {
        assert_eq!(shortcut("Mail = https://m.test/?a=b"), ("Mail".into(), "https://m.test/?a=b".into()));
        assert_eq!(shortcut("https://m.test/?a=b").1, "https://m.test/?a=b");
        assert_eq!(shortcut(r"C:\Apps\tool.exe"), ("tool".into(), r"C:\Apps\tool.exe".into()));
    }
}
