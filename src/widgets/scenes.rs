//! Decorative widgets. Animated ones run at a low frame rate and stop when covered.

use serde_json::json;

use super::parts::{body, random};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::theme::Color;

const TOUCH: u32 = 1;
const CLEAR: u32 = 2;
const COLOR: u32 = 10;
const CELL: u32 = 100;

pub const KINDS: &[Kind] = &[
    Kind::new("pet", "Desktop pet", "Feed it and play with it, or it sulks.", &[Small, Wide], pet)
        .every(Minute)
        .sample(r#"{"fed": 1781680000000}"#)
        .on(pet_event),
    Kind::new("plant", "Desk plant", "Water it daily and watch it grow.", &[Small, Tall], plant)
        .every(Minute)
        .sample(r#"{"growth": 6, "watered": 20621}"#)
        .on(plant_event),
    Kind::new(
        "life",
        "Game of Life",
        "Conway’s cells, living and dying. Click to reseed.",
        &[Wide, Large, Small],
        life,
    )
    .every(Ms(250))
    .on(life_event),
    Kind::new("starfield", "Starfield", "Drifting through space.", &[Wide, Large, Small], starfield)
        .every(Ms(66)),
    Kind::new(
        "digital-rain",
        "Digital rain",
        "Falling green characters.",
        &[Tall, Wide, Large],
        digital_rain,
    )
    .every(Ms(100)),
    Kind::new(
        "bubbles",
        "Bubbles",
        "Slow, soft bubbles in your accent colour.",
        &[Wide, Small, Large],
        bubbles,
    )
    .every(Ms(80)),
    Kind::new(
        "landscape",
        "Living landscape",
        "Hills whose sky follows the time of day.",
        &[Wide, Large],
        landscape,
    )
    .every(Minute),
    Kind::new("pixel-pad", "Pixel pad", "A little canvas to doodle on.", &[Large, Small], pixel_pad)
        .sample(PIXEL_SAMPLE)
        .on(pixel_event),
    Kind::new(
        "label",
        "Text label",
        "Any words, as big as they fit. Good for headings.",
        &[Strip, Wide, Mini],
        label,
    )
    .sample(r#"{"text": "My desktop"}"#)
    .on(label_event),
];

const HOUR_MS: i64 = 3_600_000;
const EATING_MS: i64 = 2400;

fn pet(c: &mut Canvas, cx: &mut Cx) {
    let now = cx.epoch_ms();
    if !cx.get("fed").is_i64() {
        cx.set("fed", now);
    }
    let hungry = (now - cx.int("fed")) / HOUR_MS;
    let (ate, petted) = (now - cx.int("ate"), now - cx.int("petted"));
    // Any attention wakes it for a minute.
    let asleep = !(7..23).contains(&cx.now.hour) && ate.min(petted) > 60_000;
    let eating = (0..EATING_MS).contains(&ate);
    let (face, mood) = match hungry {
        _ if eating => ("😋", "Yum!"),
        _ if petted < 60_000 && petted <= ate => ("😻", "Purring"),
        _ if asleep => ("😴", "Asleep"),
        h if h < 8 => ("😺", "Content"),
        h if h < 24 => ("🐱", "Peckish"),
        h if h < 72 => ("😿", "Hungry"),
        _ => ("😾", "Sulking"),
    };
    // Full after a meal, and empty three days later.
    let food = 1.0 - ((now - cx.int("fed")) as f32 / (72 * HOUR_MS) as f32).clamp(0.0, 1.0);
    let mut r = body(c);
    let mut foot = r.cut_bottom(30.0);
    c.hit(r, TOUCH);
    if eating {
        // Chews, while the fish gets smaller.
        cx.wake_in(80);
        let part = ate as f32 / EATING_MS as f32;
        r.y += (part * 6.0 * std::f32::consts::TAU).sin() * 3.0;
        let fish = Rect::new(r.cx() + r.h * 0.32, r.cy(), 34.0, 34.0);
        c.text("🐟", fish, t(26.0 * (1.0 - part * 0.8)).center());
    }
    c.text(face, r, t((r.h * 0.72).max(20.0)).center().fit());
    c.button(foot.cut_right(54.0), "Feed", CLEAR);
    foot.cut_right(8.0);
    c.text(mood, foot.cut_top(20.0), t(13.0).semibold().fit());
    c.bar(foot.center(foot.w, 5.0), food, if food < 0.35 { c.th.warn } else { c.th.good });
}

fn pet_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: TOUCH, .. } => cx.set("petted", cx.epoch_ms()),
        Event::Click { id: CLEAR, .. } => {
            cx.set("fed", cx.epoch_ms());
            cx.set("ate", cx.epoch_ms());
        }
        _ => {}
    }
}

fn plant(c: &mut Canvas, cx: &mut Cx) {
    let growth = cx.int("growth").clamp(0, 30) as f32;
    let dry = cx.now.date.days() - cx.int("watered");
    let mut r = body(c);
    let note = match dry {
        0 => format!("Day {growth}"),
        1..=2 => "Click to water".into(),
        _ => "Very thirsty!".into(),
    };
    c.text(&note, r.cut_bottom(18.0), t(12.0).dim().center());
    let leaf = if dry > 2 { Color::hex(0xb59a4c) } else { Color::hex(0x4caf6a) };
    let (x, base) = (r.cx(), r.bottom() - 26.0);
    let top = base - (r.h - 40.0) * (0.25 + 0.75 * (growth / 30.0));
    c.line((x, base), (x, top), Color::hex(0x3d8b55), 3.0);
    let leaves = 2 + (growth / 3.0) as usize;
    for i in 0..leaves {
        let y = base - (base - top) * (i as f32 + 1.0) / leaves as f32;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let size = 20.0 - 9.0 * i as f32 / leaves as f32;
        // A thirsty plant droops.
        let lift = if dry > 2 { -0.3 } else { 0.55 };
        let tip = (x + side * size, y - size * lift);
        let belly = |k: f32| (x + side * size * 0.5, y - size * lift * 0.5 + k * size * 0.28);
        c.polygon(&[(x, y), belly(-1.0), tip, belly(1.0)], leaf);
    }
    if growth >= 12.0 {
        c.circle(x, top - 4.0, 8.0, Color::hex(0xf472b6));
        c.circle(x, top - 4.0, 3.5, Color::hex(0xfde047));
    }
    let pot = [(x - 19.0, base), (x + 19.0, base), (x + 14.0, base + 26.0), (x - 14.0, base + 26.0)];
    c.polygon(&pot, Color::hex(0xc2714f));
    c.hit(c.bounds(), TOUCH);
}

fn plant_event(cx: &mut Cx, event: Event) {
    let today = cx.now.date.days();
    if let Event::Click { .. } = event {
        if cx.int("watered") == today {
            return cx.flash("Enough for today");
        }
        cx.set("growth", (cx.int("growth") + 1).min(30));
        cx.set("watered", today);
        cx.flash("Watered");
    }
}

// --- Game of Life ---

#[derive(Default)]
struct Life {
    cols: usize,
    cells: Vec<bool>,
    age: u32,
}

impl Life {
    fn seeded(cols: usize, rows: usize) -> Self {
        Self { cols, cells: (0..cols * rows).map(|_| random(4) == 0).collect(), age: 0 }
    }

    fn next(&self) -> Self {
        let (cols, rows) = (self.cols, self.cells.len() / self.cols);
        let alive = |i: usize| {
            let (x, y) = (i % cols, i / cols);
            // The edges join up, like a globe.
            let near = (0..9)
                .filter(|k| *k != 4)
                .filter(|k| self.cells[(y + rows + k / 3 - 1) % rows * cols + (x + cols + k % 3 - 1) % cols])
                .count();
            near == 3 || (near == 2 && self.cells[i])
        };
        Self { cols, cells: (0..self.cells.len()).map(alive).collect(), age: self.age + 1 }
    }
}

fn life(c: &mut Canvas, cx: &mut Cx) {
    const CELL_SIZE: f32 = 8.0;
    let r = c.bounds().inset(8.0);
    let (cols, rows) = ((r.w / CELL_SIZE) as usize, (r.h / CELL_SIZE) as usize);
    let g = cx.mem.of::<Life>();
    // Most worlds settle down eventually; start afresh before it gets dull.
    if g.cells.len() != cols * rows || g.age > 1200 || !g.cells.contains(&true) {
        *g = Life::seeded(cols, rows);
    } else {
        *g = g.next();
    }
    for i in (0..g.cells.len()).filter(|i| g.cells[*i]) {
        c.fill(r.cell(i, cols, rows, 1.5), 2.0, c.th.accent);
    }
    c.hit(c.bounds(), TOUCH);
}

fn life_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        *cx.mem.of::<Life>() = Life::default();
    }
}

// --- Ambient ---

/// Moving points with `x` and `y` from 0 to 1 and a depth or speed `z`.
#[derive(Default)]
struct Points(Vec<[f32; 3]>);

fn chance() -> f32 {
    random(10_000) as f32 / 10_000.0
}

impl Points {
    fn fill(&mut self, n: usize) -> &mut Vec<[f32; 3]> {
        while self.0.len() < n {
            self.0.push([chance(), chance(), 0.1 + 0.9 * chance()]);
        }
        &mut self.0
    }
}

fn starfield(c: &mut Canvas, cx: &mut Cx) {
    let all = c.bounds();
    c.fill(all, 16.0, Color::hex(0x05070f));
    c.clip(all.inset(4.0), |c| {
        for p in cx.mem.of::<Points>().fill(90) {
            p[2] -= 0.006;
            if p[2] <= 0.05 {
                *p = [chance(), chance(), 1.0];
            }
            // Dividing by depth makes near stars spread out and speed up.
            let (x, y) = ((p[0] - 0.5) / p[2], (p[1] - 0.5) / p[2]);
            let near = 1.0 - p[2];
            c.circle(
                all.cx() + x * all.w,
                all.cy() + y * all.h,
                0.5 + near * 1.6,
                Color::WHITE.alpha(0.25 + 0.75 * near),
            );
        }
    });
}

fn digital_rain(c: &mut Canvas, cx: &mut Cx) {
    const GLYPHS: [&str; 16] =
        ["ア", "カ", "サ", "タ", "ナ", "ハ", "マ", "ヤ", "ラ", "ワ", "0", "1", "3", "7", "Z", "+"];
    const SIZE: f32 = 14.0;
    const TAIL: i32 = 9;
    let all = c.bounds();
    c.fill(all, 16.0, Color::hex(0x030805));
    let cols = (all.w / SIZE) as usize;
    let rows = (all.h / SIZE) as i32;
    c.clip(all.inset(4.0), |c| {
        for (i, p) in cx.mem.of::<Points>().fill(cols).iter_mut().enumerate() {
            p[1] += 0.012 + 0.03 * p[2];
            if p[1] > 1.6 {
                *p = [chance(), -0.1, 0.1 + 0.9 * chance()];
            }
            let head = (p[1] * rows as f32) as i32;
            for k in 0..TAIL {
                let row = head - k;
                if !(0..=rows).contains(&row) {
                    continue;
                }
                let glyph = GLYPHS[(i * 7 + row as usize * 13) % GLYPHS.len()];
                let color = match k {
                    0 => Color::hex(0xd6ffe3),
                    _ => Color::hex(0x22c55e).alpha(1.0 - k as f32 / TAIL as f32),
                };
                let cell = Rect::new(i as f32 * SIZE + 4.0, row as f32 * SIZE, SIZE, SIZE);
                c.text(glyph, cell, t(11.0).center().color(color));
            }
        }
    });
}

fn bubbles(c: &mut Canvas, cx: &mut Cx) {
    let all = c.bounds();
    let accent = c.th.accent;
    c.clip(all.inset(1.0), |c| {
        for (i, p) in cx.mem.of::<Points>().fill(14).iter_mut().enumerate() {
            p[1] -= 0.0015 + 0.003 * p[2];
            if p[1] < -0.2 {
                *p = [chance(), 1.2, 0.1 + 0.9 * chance()];
            }
            let sway = (p[1] * 9.0 + i as f32).sin() * 0.02;
            let radius = 8.0 + 24.0 * p[2];
            c.circle((p[0] + sway) * all.w, p[1] * all.h, radius, accent.alpha(0.12 + 0.12 * p[2]));
        }
    });
}

fn landscape(c: &mut Canvas, cx: &mut Cx) {
    /// Hour, colour at the top of the sky, colour at the horizon.
    const SKY: [(f32, u32, u32); 8] = [
        (0.0, 0x0b1030, 0x1c2550),
        (5.0, 0x1c2550, 0x5a4a78),
        (7.0, 0x6f8fd0, 0xf7b58a),
        (10.0, 0x4a9be8, 0xbfe0fa),
        (16.0, 0x4a9be8, 0xd4e6f2),
        (19.5, 0x5a5fb0, 0xf79a6b),
        (21.5, 0x1a2050, 0x4a3f70),
        (24.0, 0x0b1030, 0x1c2550),
    ];
    let hour = cx.now.day_fraction() * 24.0;
    let i = SKY.iter().rposition(|s| s.0 <= hour).unwrap_or(0).min(SKY.len() - 2);
    let (a, b) = (SKY[i], SKY[i + 1]);
    let k = (hour - a.0) / (b.0 - a.0);
    let top = Color::hex(a.1).mix(Color::hex(b.1), k);
    let low = Color::hex(a.2).mix(Color::hex(b.2), k);
    let all = c.bounds();
    c.fill(all, 16.0, top);
    // Bands inset at the corners stand in for a gradient that respects the rounded card.
    const BANDS: usize = 24;
    for i in 1..BANDS {
        let f = i as f32 / BANDS as f32;
        let y = all.h * f * 0.8;
        let edge = if y < 16.0 { 16.0 - (256.0 - (16.0 - y).powi(2)).max(0.0).sqrt() } else { 0.0 };
        c.fill(Rect::new(edge, y, all.w - edge * 2.0, all.h / BANDS as f32 + 1.0), 0.0, top.mix(low, f));
    }
    let day = (6.0..20.0).contains(&hour);
    let along = if day { (hour - 6.0) / 14.0 } else { ((hour + 4.0) % 24.0) / 10.0 };
    let height = (along * std::f32::consts::PI).sin();
    let (x, y) = (all.w * (0.1 + 0.8 * along), all.h * (0.62 - 0.44 * height));
    let disc = if day { Color::hex(0xfff3c4) } else { Color::hex(0xe8ebf5) };
    c.circle(x, y, all.h * 0.13, disc.alpha(0.25));
    c.circle(x, y, all.h * 0.085, disc);
    let light = if day { 0.55 + 0.45 * height } else { 0.22 };
    for (layer, (base, rise, green)) in
        [(0.62, 0.09, 0x7fae8e), (0.74, 0.08, 0x4f8f68), (0.86, 0.06, 0x2f6b49)].into_iter().enumerate()
    {
        let wave = |x: f32| {
            let a = x * (5.0 + layer as f32 * 2.0) + layer as f32 * 2.1;
            all.h * (base + rise * a.sin() * 0.7 + rise * (a * 1.9).cos() * 0.3)
        };
        let color = Color::BLACK.mix(Color::hex(green), light);
        // Stops above the rounded corners; a rounded strip finishes the card.
        let floor = all.h - 16.0;
        let mut shape: Vec<_> =
            (0..=48).map(|i| i as f32 / 48.0).map(|x| (x * all.w, wave(x).min(floor))).collect();
        shape.extend([(all.w, floor), (0.0, floor)]);
        c.polygon(&shape, color);
        if layer == 2 {
            c.fill(Rect::new(0.0, floor - 17.0, all.w, 33.0), 16.0, color);
            c.polygon(&[(0.0, floor - 18.0), (all.w, floor - 18.0), (all.w, floor), (0.0, floor)], color);
        }
    }
}

// --- Drawing ---

const PIXELS: usize = 16;
const PIXEL_SAMPLE: &str = concat!(
    r#"{"pixels": ""#,
    "0000000000000000000000000000000000022000220000000022220222200000",
    "0221222222220000021222222222000002222222222200000022222222200000",
    "0002222222000000000022222000000000000222000000000000002000000000",
    "0000000000000000000050000005000000055505005550000000000000000000",
    r#""}"#
);
const PAINTS: [u32; 7] = [0xf8fafc, 0xf87171, 0xfb923c, 0xfacc15, 0x4ade80, 0x60a5fa, 0xa78bfa];

/// Where the last pixel was drawn, and when.
#[derive(Default)]
struct Stroke {
    pixel: (i32, i32),
    at: i64,
}

/// One character per pixel: `0` is empty, `1` onwards an entry of [`PAINTS`].
fn pixels(cx: &Cx) -> Vec<u8> {
    let mut p = cx.str("pixels").as_bytes().to_vec();
    p.resize(PIXELS * PIXELS, b'0');
    p
}

fn pixel_pad(c: &mut Canvas, cx: &mut Cx) {
    let mut r = body(c);
    let mut bar = r.cut_bottom(if c.h > 200.0 { 26.0 } else { 16.0 });
    r.cut_bottom(6.0);
    c.icon(icon::TRASH, bar.cut_right(24.0), 13.0, c.th.dim);
    c.hit(Rect { x: bar.right(), w: 24.0, ..bar }, CLEAR);
    let chosen = cx.get("paint").as_i64().unwrap_or(1);
    for (i, paint) in [None].into_iter().chain(PAINTS.map(Some)).enumerate() {
        let cell = bar.col(i, PAINTS.len() + 1, 2.0);
        let radius = cell.w.min(cell.h) * 0.36;
        match paint {
            Some(p) => c.circle(cell.cx(), cell.cy(), radius, Color::hex(p)),
            None => c.arc((cell.cx(), cell.cy()), radius * 0.85, 0.0, 1.0, c.th.dim, 1.5),
        }
        if i as i64 == chosen {
            c.arc((cell.cx(), cell.cy()), radius * 1.3, 0.0, 1.0, c.th.accent, 1.5);
        }
        c.hit(cell, COLOR + i as u32);
    }
    let r = r.square();
    c.fill(r, 4.0, c.th.track.alpha(0.06));
    for (i, p) in pixels(cx).iter().enumerate() {
        if let Some(paint) = p.checked_sub(b'1').and_then(|p| PAINTS.get(p as usize)) {
            c.fill(r.cell(i, PIXELS, PIXELS, 0.0), 0.0, Color::hex(*paint));
        }
    }
    c.hit_drag(r, CELL);
}

fn pixel_event(cx: &mut Cx, event: Event) {
    let Event::Click { id, at, .. } = event else { return };
    match id {
        CLEAR => cx.set("pixels", ""),
        CELL => {
            let index = |v: f32| ((v * PIXELS as f32) as usize).min(PIXELS - 1);
            let paint = cx.get("paint").as_i64().unwrap_or(1).clamp(0, PAINTS.len() as i64) as u8;
            let (x, y, now) = (index(at.0) as i32, index(at.1) as i32, cx.epoch_ms());
            // Fast strokes skip pixels, so join up with the last one.
            let stroke = cx.mem.of::<Stroke>();
            let from = if now - stroke.at < 120 { stroke.pixel } else { (x, y) };
            *stroke = Stroke { pixel: (x, y), at: now };
            let mut p = pixels(cx);
            let steps = (x - from.0).abs().max((y - from.1).abs()).max(1);
            for i in 0..=steps {
                let part = |a: i32, b: i32| a + ((b - a) as f32 * i as f32 / steps as f32).round() as i32;
                p[(part(from.1, y) * PIXELS as i32 + part(from.0, x)) as usize] = b'0' + paint;
            }
            cx.set("pixels", String::from_utf8_lossy(&p).into_owned());
        }
        _ => cx.set("paint", json!(id - COLOR)),
    }
}

fn label(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    match cx.str("text") {
        "" => c.text("Click to add text", r, t(18.0).dim().center().fit()),
        text => c.text(text, r, t(r.h * 0.75).semibold().center().fit()),
    }
    c.hit(c.bounds(), TOUCH);
}

fn label_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: TOUCH, rect, .. } => cx.edit(TOUCH, rect.inset(12.0), cx.str("text").to_owned()),
        Event::Text { id: TOUCH, text, .. } => cx.set("text", text.trim()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blinker_blinks() {
        let mut g = Life { cols: 5, cells: vec![false; 25], age: 0 };
        for i in [11, 12, 13] {
            g.cells[i] = true;
        }
        let next = g.next();
        assert!([7, 12, 17].iter().all(|i| next.cells[*i]));
        assert_eq!(next.next().cells, g.cells);
    }
}
