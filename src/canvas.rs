//! Drawing. One software Direct2D target is shared by every window, so an extra widget costs
//! no GPU context and only its own pixels.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

use windows::Win32::Foundation::{GENERIC_READ, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{BOOL, HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::geom::Rect;
use crate::theme::{Color, Theme};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Font {
    Text,
    Mono,
    Icon,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
enum Ink {
    Text,
    Dim,
    Accent,
    Custom(Color),
}

/// How a piece of text looks. Build one with [`t`]: `t(14.0).bold().center()`.
#[derive(Clone, Copy)]
pub struct Style {
    size: f32,
    weight: i32,
    font: Font,
    ink: Ink,
    align: Align,
    top: bool,
    wrap: bool,
    fit: bool,
    strike: bool,
}

/// Regular, left-aligned, vertically centred text on one line.
pub const fn t(size: f32) -> Style {
    Style {
        size,
        weight: 400,
        font: Font::Text,
        ink: Ink::Text,
        align: Align::Left,
        top: false,
        wrap: false,
        fit: false,
        strike: false,
    }
}

impl Style {
    fn key(&self) -> FormatKey {
        (self.font, (self.size * 4.0) as u32, self.weight, self.align, self.top, self.wrap)
    }
    pub const fn light(self) -> Self {
        Self { weight: 300, ..self }
    }
    pub const fn semibold(self) -> Self {
        Self { weight: 600, ..self }
    }
    pub const fn bold(self) -> Self {
        Self { weight: 700, ..self }
    }
    pub const fn mono(self) -> Self {
        Self { font: Font::Mono, ..self }
    }
    pub const fn dim(self) -> Self {
        Self { ink: Ink::Dim, ..self }
    }
    pub const fn accent(self) -> Self {
        Self { ink: Ink::Accent, ..self }
    }
    pub const fn color(self, c: Color) -> Self {
        Self { ink: Ink::Custom(c), ..self }
    }
    pub const fn center(self) -> Self {
        Self { align: Align::Center, ..self }
    }
    pub const fn right(self) -> Self {
        Self { align: Align::Right, ..self }
    }
    /// Starts at the top of the box instead of centring vertically.
    pub const fn top(self) -> Self {
        Self { top: true, ..self }
    }
    pub const fn wrap(self) -> Self {
        Self { wrap: true, ..self }
    }
    /// Shrinks the text until it fits the box.
    pub const fn fit(self) -> Self {
        Self { fit: true, ..self }
    }
    pub const fn strike(self, on: bool) -> Self {
        Self { strike: on, ..self }
    }
}

/// A clickable area registered while drawing.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub id: u32,
    /// Reports movement while the button is held instead of moving the widget.
    pub drag: bool,
}

/// The off-screen bitmap everything is drawn into before being handed to a window.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    width: i32,
    height: i32,
    bits: *mut u32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let previous = SelectObject(dc, bitmap.into());
            Ok(Self { dc, bitmap, previous, width, height, bits: bits.cast() })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

type FormatKey = (Font, u32, i32, Align, bool, bool);
/// Text, format, box size in quarter units, and whether it shrinks to fit.
type LayoutKey = (String, FormatKey, u32, u32, bool);

pub struct Gfx {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    wic: OnceCell<IWICImagingFactory>,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    formats: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
    /// Most text is the same from one frame to the next.
    layouts: RefCell<HashMap<LayoutKey, IDWriteTextLayout>>,
    images: RefCell<HashMap<String, Option<ID2D1Bitmap>>>,
    previews: RefCell<HashMap<String, ID2D1Bitmap>>,
    surface: RefCell<Option<Surface>>,
    fonts: [HSTRING; 3],
}

/// A finished frame, valid until the next [`Gfx::paint`].
pub struct Frame {
    pub dc: HDC,
    pub hits: Vec<Hit>,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            // ClearType needs an opaque background, which a translucent card is not.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&d2d_color(Color::WHITE), None)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    ..Default::default()
                },
                None,
            )?;
            let mut collection = None;
            dwrite.GetSystemFontCollection(&mut collection, false)?;
            let pick = |new: &str, old: &str| {
                let (mut index, mut exists) = (0, BOOL(0));
                let new = HSTRING::from(new);
                let found = collection
                    .as_ref()
                    .is_some_and(|c| c.FindFamilyName(&new, &mut index, &mut exists).is_ok());
                if found && exists.as_bool() { new } else { HSTRING::from(old) }
            };
            // Windows 11 fonts first, with their Windows 10 equivalents as fallback.
            let fonts = [
                pick("Segoe UI Variable Display", "Segoe UI"),
                pick("Cascadia Mono", "Consolas"),
                pick("Segoe Fluent Icons", "Segoe MDL2 Assets"),
            ];
            Ok(Self {
                d2d,
                dwrite,
                wic: OnceCell::new(),
                target,
                brush,
                round,
                formats: RefCell::default(),
                layouts: RefCell::default(),
                images: RefCell::default(),
                previews: RefCell::default(),
                surface: RefCell::default(),
                fonts,
            })
        }
    }

    /// Clears a `width` × `height` pixel frame and runs `draw` on it.
    pub fn paint(
        &self,
        width: i32,
        height: i32,
        scale: f32,
        theme: &Theme,
        draw: impl FnOnce(&mut Canvas),
    ) -> Result<Frame> {
        let mut slot = self.surface.borrow_mut();
        if slot.as_ref().is_none_or(|s| s.width < width || s.height < height) {
            let (w, h) = slot.take().map_or((0, 0), |s| (s.width, s.height));
            *slot = Some(Surface::new(width.max(w), height.max(h))?);
        }
        let dc = slot.as_ref().unwrap().dc;
        unsafe {
            self.target.BindDC(dc, &RECT { left: 0, top: 0, right: width, bottom: height })?;
            self.target.BeginDraw();
            self.target.Clear(Some(&d2d_color(Color::BLACK.alpha(0.0))));
            let mut canvas = Canvas {
                gfx: self,
                rt: self.target.cast()?,
                hovered: false,
                corner: 0.0,
                gear: false,
                th: *theme,
                w: width as f32 / scale,
                h: height as f32 / scale,
                view: (0.0, 0.0, scale),
                hits: Vec::new(),
            };
            canvas.apply_view();
            draw(&mut canvas);
            self.target.EndDraw(None, None)?;
            let _ = GdiFlush();
            Ok(Frame { dc, hits: canvas.hits })
        }
    }

    /// Gives back memory only large windows need.
    pub fn trim(&self) {
        self.surface.borrow_mut().take();
        self.formats.borrow_mut().clear();
        self.layouts.borrow_mut().clear();
        self.images.borrow_mut().clear();
        self.forget_previews();
    }

    /// Makes [`Canvas::inner_cached`] draw afresh, after a change of theme for example.
    pub fn forget_previews(&self) {
        self.previews.borrow_mut().clear();
    }

    /// Copies out the last frame as 0xAARRGGBB rows. Used by tests and the screenshot example.
    pub fn pixels(&self, width: i32, height: i32) -> Vec<u32> {
        let slot = self.surface.borrow();
        let s = slot.as_ref().expect("paint first");
        assert!(width <= s.width && height <= s.height);
        let row = |y: i32| unsafe {
            std::slice::from_raw_parts(s.bits.add((y * s.width) as usize), width as usize)
        };
        (0..height).flat_map(|y| row(y).to_vec()).collect()
    }

    fn format(&self, s: &Style) -> Result<IDWriteTextFormat> {
        let key = s.key();
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let format = unsafe {
            let f = self.dwrite.CreateTextFormat(
                &self.fonts[s.font as usize],
                None,
                DWRITE_FONT_WEIGHT(s.weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                s.size,
                w!("en-us"),
            )?;
            f.SetTextAlignment(match s.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if s.top {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            })?;
            f.SetWordWrapping(if s.wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            let trim =
                DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            f.SetTrimming(&trim, &self.dwrite.CreateEllipsisTrimmingSign(&f)?)?;
            f
        };
        let mut formats = self.formats.borrow_mut();
        if formats.len() > 160 {
            formats.clear();
        }
        formats.insert(key, format.clone());
        Ok(format)
    }

    fn layout(&self, text: &[u16], style: &Style, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        unsafe { self.dwrite.CreateTextLayout(text, &self.format(style)?, w.max(0.0), h.max(0.0)) }
    }

    /// Loads a picture no larger than `max` pixels on its longest side. Failures are remembered.
    fn image(&self, path: &str, max: u32) -> Option<ID2D1Bitmap> {
        let key = format!("{max}|{path}");
        if let Some(hit) = self.images.borrow().get(&key) {
            return hit.clone();
        }
        let bitmap = self.decode(path, max).ok();
        let mut images = self.images.borrow_mut();
        if images.len() >= 12 {
            images.clear();
        }
        images.insert(key, bitmap.clone());
        bitmap
    }

    fn decode(&self, path: &str, max: u32) -> Result<ID2D1Bitmap> {
        unsafe {
            if self.wic.get().is_none() {
                let _ = self.wic.set(CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?);
            }
            let wic = self.wic.get().unwrap();
            let decoder = wic.CreateDecoderFromFilename(
                &HSTRING::from(path),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = decoder.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            let ratio = (max as f32 / w.max(h).max(1) as f32).min(1.0);
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(
                &frame,
                ((w as f32 * ratio) as u32).max(1),
                ((h as f32 * ratio) as u32).max(1),
                WICBitmapInterpolationModeFant,
            )?;
            let converter = wic.CreateFormatConverter()?;
            converter.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            self.target.CreateBitmapFromWicBitmap(&converter, None)
        }
    }
}

fn d2d_color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}

fn d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

/// What widgets draw on. Coordinates are in 96-DPI units whatever the screen scale.
/// Drawing errors are ignored: a missing shape is better than a missing widget.
pub struct Canvas<'a> {
    gfx: &'a Gfx,
    rt: ID2D1RenderTarget,
    /// Whether the pointer is over the widget, for controls that would otherwise be clutter.
    pub hovered: bool,
    /// Space at the top right that something else will cover.
    pub corner: f32,
    /// Whether headers should offer the widget's options.
    pub gear: bool,
    /// The current theme.
    pub th: Theme,
    pub w: f32,
    pub h: f32,
    /// Offset and scale from canvas units to pixels.
    view: (f32, f32, f32),
    hits: Vec<Hit>,
}

impl Canvas<'_> {
    pub fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, self.w, self.h)
    }

    fn apply_view(&self) {
        let (x, y, s) = self.view;
        let m = Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: x, M32: y };
        unsafe { self.rt.SetTransform(&m) };
    }

    /// Draws a `w` × `h` canvas scaled into `at`, without its clickable areas.
    pub fn inner(&mut self, at: Rect, w: f32, h: f32, theme: Theme, draw: impl FnOnce(&mut Canvas)) {
        let (x, y, s) = self.view;
        let k = (at.w / w).min(at.h / h);
        let view = (x + s * (at.cx() - w * k / 2.0), y + s * (at.cy() - h * k / 2.0), s * k);
        let mut inner = Canvas {
            gfx: self.gfx,
            rt: self.rt.clone(),
            hovered: false,
            corner: 0.0,
            gear: false,
            th: theme,
            w,
            h,
            view,
            hits: Vec::new(),
        };
        inner.apply_view();
        inner.clip(inner.bounds(), draw);
        self.apply_view();
    }

    /// Like [`inner`](Self::inner), but keeps the picture under `key` and reuses it.
    pub fn inner_cached(
        &mut self,
        key: &str,
        at: Rect,
        w: f32,
        h: f32,
        theme: Theme,
        draw: impl FnOnce(&mut Canvas),
    ) {
        const KEEP: usize = 48;
        let (x, y, s) = self.view;
        let k = s * (at.w / w).min(at.h / h);
        let size = D2D_SIZE_F { width: (w * k).ceil(), height: (h * k).ceil() };
        let key = format!("{key}|{k:.3}");
        let known = self.gfx.previews.borrow().get(&key).cloned();
        let render = || -> Result<ID2D1Bitmap> {
            unsafe {
                let options = D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE;
                let target = self.rt.CreateCompatibleRenderTarget(Some(&size), None, None, options)?;
                target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                target.BeginDraw();
                target.Clear(Some(&d2d_color(Color::BLACK.alpha(0.0))));
                let (rt, view) = (target.cast()?, (0.0, 0.0, k));
                let mut inner = Canvas {
                    gfx: self.gfx,
                    rt,
                    hovered: false,
                    corner: 0.0,
                    gear: false,
                    th: theme,
                    w,
                    h,
                    view,
                    hits: Vec::new(),
                };
                inner.apply_view();
                draw(&mut inner);
                target.EndDraw(None, None)?;
                target.GetBitmap()
            }
        };
        let bitmap = match known {
            Some(b) => b,
            None => {
                let Ok(b) = render() else { return };
                let mut previews = self.gfx.previews.borrow_mut();
                if previews.len() >= KEEP {
                    previews.clear();
                }
                previews.insert(key, b.clone());
                b
            }
        };
        // Whole pixels, or the text would blur.
        let left = (x + s * at.cx() - size.width / 2.0).round();
        let top = (y + s * at.cy() - size.height / 2.0).round();
        let place = Rect::new((left - x) / s, (top - y) / s, size.width / s, size.height / s);
        let mode = D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
        unsafe { self.rt.DrawBitmap(&bitmap, Some(&d2d_rect(place)), 1.0, mode, None) };
    }

    /// Limits drawing and clicks to `r`.
    pub fn clip(&mut self, r: Rect, draw: impl FnOnce(&mut Self)) {
        let outside = self.hits.len();
        unsafe { self.rt.PushAxisAlignedClip(&d2d_rect(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        draw(self);
        unsafe { self.rt.PopAxisAlignedClip() };
        for hit in &mut self.hits[outside..] {
            hit.rect = hit.rect.overlap(&r);
        }
    }

    fn ink(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.gfx.brush.SetColor(&d2d_color(c)) };
        &self.gfx.brush
    }

    pub fn fill(&mut self, r: Rect, radius: f32, c: Color) {
        let radius = radius.min(r.w / 2.0).min(r.h / 2.0);
        let shape = D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&shape, self.ink(c)) };
    }

    pub fn stroke(&mut self, r: Rect, radius: f32, c: Color, width: f32) {
        let shape =
            D2D1_ROUNDED_RECT { rect: d2d_rect(r.inset(width / 2.0)), radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&shape, self.ink(c), width, None) };
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: Vector2::new(x, y), radiusX: r, radiusY: r };
        unsafe { self.rt.FillEllipse(&e, self.ink(c)) };
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), c: Color, width: f32) {
        unsafe {
            self.rt.DrawLine(
                Vector2::new(a.0, a.1),
                Vector2::new(b.0, b.1),
                self.ink(c),
                width,
                &self.gfx.round,
            )
        };
    }

    fn path(&self, points: &[(f32, f32)], closed: bool) -> Result<ID2D1PathGeometry> {
        unsafe {
            let path = self.gfx.d2d.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(Vector2::new(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_FILLED);
            for p in &points[1..] {
                sink.AddLine(Vector2::new(p.0, p.1));
            }
            sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            sink.Close()?;
            Ok(path)
        }
    }

    pub fn polyline(&mut self, points: &[(f32, f32)], c: Color, width: f32) {
        if points.len() < 2 {
            return;
        }
        if let Ok(path) = self.path(points, false) {
            unsafe { self.rt.DrawGeometry(&path, self.ink(c), width, &self.gfx.round) };
        }
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], c: Color) {
        if points.len() < 3 {
            return;
        }
        if let Ok(path) = self.path(points, true) {
            unsafe { self.rt.FillGeometry(&path, self.ink(c), None) };
        }
    }

    /// An arc clockwise from `from` for `sweep`, both as fractions of a turn from 12 o'clock.
    pub fn arc(&mut self, center: (f32, f32), r: f32, from: f32, sweep: f32, c: Color, width: f32) {
        if sweep <= 0.0 {
            return;
        }
        let steps = ((sweep.min(1.0) * 72.0).ceil() as usize).max(2);
        let points: Vec<_> = (0..=steps)
            .map(|i| on_circle(center, r, from + sweep.min(1.0) * i as f32 / steps as f32))
            .collect();
        self.polyline(&points, c, width);
    }

    /// A progress ring filling `r`.
    pub fn ring(&mut self, r: Rect, width: f32, fraction: f32, c: Color) {
        let radius = r.w.min(r.h) / 2.0 - width / 2.0;
        let center = (r.cx(), r.cy());
        self.arc(center, radius, 0.0, 1.0, self.th.track, width);
        self.arc(center, radius, 0.0, fraction.clamp(0.0, 1.0), c, width);
    }

    /// A progress bar filling `r`.
    pub fn bar(&mut self, r: Rect, fraction: f32, c: Color) {
        self.fill(r, r.h / 2.0, self.th.track);
        let w = r.w * fraction.clamp(0.0, 1.0);
        if w > 0.5 {
            self.fill(Rect { w: w.max(r.h.min(r.w)), ..r }, r.h / 2.0, c);
        }
    }

    /// The laid-out text, shrunk to fit if asked, from the cache when it was drawn before.
    fn layout(&self, text: &str, r: Rect, mut style: Style) -> Result<IDWriteTextLayout> {
        const KEEP: usize = 300;
        let quarters = |v: f32| (v.max(0.0) * 4.0) as u32;
        let key = (text.to_owned(), style.key(), quarters(r.w), quarters(r.h), style.fit);
        if let Some(l) = self.gfx.layouts.borrow().get(&key) {
            return Ok(l.clone());
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        if style.fit {
            for _ in 0..16 {
                let mut m = DWRITE_TEXT_METRICS::default();
                let loose = Style { align: Align::Left, top: true, ..style };
                let width = if style.wrap { r.w } else { 10_000.0 };
                unsafe { self.gfx.layout(&wide, &loose, width, 10_000.0)?.GetMetrics(&mut m)? };
                if (m.width <= r.w && m.height <= r.h * 1.25) || style.size < 6.0 {
                    break;
                }
                // One unwrapped line shrinks in proportion, so go straight to the answer.
                let ratio = (r.w / m.width.max(1.0)).min(r.h * 1.25 / m.height.max(1.0));
                style.size *= if style.wrap { 0.92 } else { ratio.clamp(0.1, 0.98) };
            }
        }
        let layout = self.gfx.layout(&wide, &style, r.w, r.h)?;
        let mut layouts = self.gfx.layouts.borrow_mut();
        if layouts.len() >= KEEP {
            layouts.clear();
        }
        layouts.insert(key, layout.clone());
        Ok(layout)
    }

    pub fn text(&mut self, text: &str, r: Rect, style: Style) {
        let Ok(layout) = self.layout(text, r, style) else { return };
        let all = DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX };
        let _ = unsafe { layout.SetStrikethrough(style.strike, all) };
        let color = match style.ink {
            Ink::Text => self.th.text,
            Ink::Dim => self.th.dim,
            Ink::Accent => self.th.accent,
            Ink::Custom(c) => c,
        };
        unsafe {
            self.rt.DrawTextLayout(
                Vector2::new(r.x, r.y),
                &layout,
                self.ink(color),
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            )
        };
    }

    /// The width `text` needs on one line.
    pub fn measure(&self, text: &str, style: Style) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        let measured =
            self.gfx.layout(&wide, &style, 10_000.0, 100.0).and_then(|l| unsafe { l.GetMetrics(&mut m) });
        if measured.is_ok() { m.widthIncludingTrailingWhitespace } else { 0.0 }
    }

    /// A glyph from the Windows icon font, centred in `r`. See [`icon`](crate::icon).
    pub fn icon(&mut self, glyph: char, r: Rect, size: f32, c: Color) {
        let style = Style { font: Font::Icon, ..t(size).center().color(c) };
        self.text(glyph.encode_utf8(&mut [0; 4]), r, style);
    }

    /// A picture cropped to cover `r`. Returns false if it cannot be loaded.
    pub fn image(&mut self, path: &str, r: Rect, radius: f32) -> bool {
        let max = (r.w.max(r.h) * self.view.2 * 1.5) as u32;
        let Some(bitmap) = self.gfx.image(path, max.clamp(16, 2048)) else { return false };
        let draw = || -> Result<()> {
            unsafe {
                let size = bitmap.GetSize();
                let k = (r.w / size.width).max(r.h / size.height);
                let (w, h) = (size.width * k, size.height * k);
                let transform = Matrix3x2 {
                    M11: k,
                    M12: 0.0,
                    M21: 0.0,
                    M22: k,
                    M31: r.cx() - w / 2.0,
                    M32: r.cy() - h / 2.0,
                };
                let props = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform };
                let brush = self.rt.CreateBitmapBrush(&bitmap, None, Some(&props))?;
                let shape = D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius };
                self.rt.FillRoundedRectangle(&shape, &brush.cast::<ID2D1Brush>()?);
                Ok(())
            }
        };
        draw().is_ok()
    }

    /// Puts the areas with this id above all others. False if there are none.
    pub fn lift_hits(&mut self, id: u32) -> bool {
        self.hits.sort_by_key(|h| h.id == id);
        self.hits.last().is_some_and(|h| h.id == id)
    }

    /// Makes `r` clickable. Later areas win where they overlap.
    pub fn hit(&mut self, r: Rect, id: u32) {
        self.hits.push(Hit { rect: r, id, drag: false });
    }

    /// Makes `r` respond to dragging as well as clicks.
    pub fn hit_drag(&mut self, r: Rect, id: u32) {
        self.hits.push(Hit { rect: r, id, drag: true });
    }

    pub fn button(&mut self, r: Rect, label: &str, id: u32) {
        self.fill(r, 8.0, self.th.track);
        self.text(label, r.pad(4.0, 0.0), t(13.0).semibold().center().fit());
        self.hit(r, id);
    }

    /// A button in the accent colour, for the main action.
    pub fn primary(&mut self, r: Rect, label: &str, id: u32) {
        self.fill(r, 8.0, self.th.accent);
        self.text(label, r.pad(4.0, 0.0), t(13.0).semibold().center().fit().color(self.th.accent.ink()));
        self.hit(r, id);
    }

    /// A row of small text buttons is easier to scan than one long one, so these hug their label.
    pub fn chip(&mut self, right_of: &mut Rect, label: &str, on: bool, id: u32) {
        let w = self.measure(label, t(11.0).semibold()) + 18.0;
        let r = right_of.cut_right(w);
        let r = r.center(r.w, r.h.min(22.0));
        self.fill(r, 11.0, if on { self.th.accent } else { self.th.track });
        let ink = if on { self.th.accent.ink() } else { self.th.text };
        self.text(label, r, t(11.0).semibold().center().color(ink));
        self.hit(r, id);
    }

    pub fn icon_button(&mut self, r: Rect, glyph: char, id: u32) {
        let s = r.square();
        self.fill(s, s.w / 2.0, self.th.track);
        self.icon(glyph, s, s.w * 0.42, self.th.text);
        self.hit(r, id);
    }

    /// A draggable slider; the event position gives the new value.
    pub fn slider(&mut self, r: Rect, value: f32, id: u32) {
        let v = value.clamp(0.0, 1.0);
        let track = r.center(r.w, 6.0);
        self.bar(track, v, self.th.accent);
        self.circle(r.x + 7.0 + (r.w - 14.0) * v, r.cy(), 7.0, self.th.text);
        self.hit_drag(r, id);
    }
}

/// The point at `turn` (a fraction of a circle, clockwise from 12 o'clock).
pub fn on_circle(center: (f32, f32), r: f32, turn: f32) -> (f32, f32) {
    let a = turn * std::f32::consts::TAU;
    (center.0 + r * a.sin(), center.1 - r * a.cos())
}
