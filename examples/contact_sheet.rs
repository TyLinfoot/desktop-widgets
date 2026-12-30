//! Draws every widget with sample data into one PNG per group, for the README and for
//! checking changes by eye:
//!
//! ```text
//! cargo run --example contact_sheet -- <folder> [light]
//! ```

use desktop_widgets::canvas::{Gfx, t};
use desktop_widgets::geom::Rect;
use desktop_widgets::options::{Data, Prefs};
use desktop_widgets::platform::sys::Sys;
use desktop_widgets::theme::{Color, Theme};
use desktop_widgets::widgets::{Cx, GROUPS, Mem, Size};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Result};

const WIDTH: f32 = 1440.0;
const SCALE: f32 = 1.0;

fn save_png(path: &str, width: u32, height: u32, pixels: &[u32]) -> Result<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.expect("frame");
        frame.Initialize(None)?;
        frame.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        frame.WritePixels(height, width * 4, &bytes)?;
        frame.Commit()?;
        encoder.Commit()
    }
}

fn main() -> Result<()> {
    let folder = std::env::args().nth(1).expect("usage: contact_sheet <folder> [light]");
    let dark = std::env::args().nth(2).as_deref() != Some("light");
    std::fs::create_dir_all(&folder).expect("output folder");
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let gfx = Gfx::new()?;
    let sys = Sys::demo();
    let mut prefs = Prefs::new(&Data::new());
    prefs.theme = Theme::new(dark, Color::hex(0x60a5fa), 0.92);

    for group in GROUPS {
        // Flow every size of every widget into rows.
        let gap = Size::GAP;
        let (mut x, mut y, mut row) = (gap, gap, 0.0f32);
        let mut cards = Vec::new();
        for kind in group.kinds {
            for size in kind.sizes {
                let (w, h) = size.dims();
                if x + w + gap > WIDTH {
                    (x, y, row) = (gap, y + row + 34.0, 0.0);
                }
                cards.push((kind, Rect::new(x, y, w, h)));
                x += w + gap;
                row = row.max(h);
            }
        }
        let (w, h) = ((WIDTH * SCALE) as i32, ((y + row + 34.0) * SCALE) as i32);
        gfx.paint(w, h, SCALE, &prefs.theme, |c| {
            c.fill(c.bounds(), 0.0, Color::hex(if dark { 0x3b4a63 } else { 0xb9c9dc }));
            for (kind, r) in cards {
                let (mut data, mut mem) = (kind.sample_data(), Mem::default());
                let mut cx = Cx::new(kind, &mut data, &mut mem, &sys, &prefs, true);
                c.inner(r, r.w, r.h, prefs.theme, |c| {
                    c.fill(c.bounds(), 16.0, c.th.background);
                    (kind.draw)(c, &mut cx);
                });
                c.text(kind.id, Rect::new(r.x, r.bottom() + 1.0, r.w, 14.0), t(10.0).center());
            }
        })?;
        let name = group.name.to_lowercase().replace([' ', '&'], "");
        save_png(&format!("{folder}/{name}.png"), w as u32, h as u32, &gfx.pixels(w, h))?;
    }
    Ok(())
}
