//! Times how long each widget takes to draw, slowest first:
//!
//! ```text
//! cargo run --release --example bench
//! ```

use std::time::Instant;

use desktop_widgets::canvas::Gfx;
use desktop_widgets::options::{Data, Prefs};
use desktop_widgets::panel::{Panel, View, World};
use desktop_widgets::platform::sys::Sys;
use desktop_widgets::widgets::{self, Cx, Every, Mem};
use windows::Win32::Foundation::HWND;

/// Milliseconds to draw the gallery: the first time, again, and while scrolling.
fn gallery(gfx: &Gfx, prefs: &Prefs) -> [f64; 3] {
    let data = Data::new();
    let world = World { prefs, data: &data, widget: None, placed: Vec::new() };
    let mut panel = Panel::new(HWND::default(), View::Gallery);
    let mut time = |rounds: u32, scroll: f32| {
        let start = Instant::now();
        for _ in 0..rounds {
            panel.wheel(scroll);
            panel.step(0);
            let _ = gfx.paint(1090, 760, 1.0, &prefs.theme, |c| panel.draw(c, &world));
        }
        start.elapsed().as_secs_f64() * 1000.0 / rounds as f64
    };
    [time(1, 0.0), time(100, 0.0), time(200, 0.3)]
}

fn main() {
    const ROUNDS: u32 = 40;
    let (gfx, sys, prefs) = (Gfx::new().expect("Direct2D"), Sys::demo(), Prefs::new(&Data::new()));
    let mut rows = Vec::new();
    for kind in widgets::all() {
        let (w, h) = kind.sizes[0].dims();
        let (mut data, mut mem) = (kind.sample_data(), Mem::default());
        let mut start = Instant::now();
        for round in 0..=ROUNDS {
            // The first round only fills the caches.
            if round == 1 {
                start = Instant::now();
            }
            let mut cx = Cx::new(kind, &mut data, &mut mem, &sys, &prefs, true);
            let _ = gfx.paint(w as i32, h as i32, 1.0, &prefs.theme, |c| (kind.draw)(c, &mut cx));
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / ROUNDS as f64;
        let per_second = match kind.every {
            Every::Never => 0.0,
            Every::Minute => 1.0 / 60.0,
            Every::Second => 1.0,
            Every::Ms(n) => 1000.0 / n as f64,
        };
        rows.push((ms * per_second / 10.0, ms, kind.id));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{:<20}{:>10}{:>12}", "widget", "ms/draw", "% of a core");
    for (load, ms, id) in rows.iter().take(25) {
        println!("{id:<20}{ms:>10.2}{load:>12.2}");
    }
    let mean = rows.iter().map(|r| r.1).sum::<f64>() / rows.len() as f64;
    println!("mean {mean:.2} ms over {} widgets", rows.len());
    let [first, again, scrolling] = gallery(&gfx, &prefs);
    println!("gallery: first {first:.1} ms, again {again:.1} ms, scrolling {scrolling:.1} ms a frame");
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    let slow: Vec<_> = rows.iter().take(12).map(|r| format!("{} {:.1}", r.2, r.1)).collect();
    println!("slowest to draw: {}", slow.join(", "));
}
