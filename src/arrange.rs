//! Moving, resizing and removing widgets: the arithmetic, and the controls drawn on top.
//!
//! Resizing works like a transform box in an image editor. Dragging a corner magnifies the
//! widget, dragging a side gives its layout more or less room, and Shift frees a corner to
//! change both sides.

use windows::Win32::Foundation::RECT;

use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::theme::Color;
use crate::widgets::{self, Kind};

pub const MIN_ZOOM: f32 = 0.5;
pub const MAX_ZOOM: f32 = 4.0;

/// Width the cross and gear take from the right of a header.
pub const BUTTONS: f32 = 56.0;

/// Ids of the controls, far above any a widget uses.
pub const REMOVE: u32 = u32::MAX;
pub const OPTIONS: u32 = u32::MAX - 1;
pub const DONE: u32 = u32::MAX - 2;
pub const UNDO: u32 = u32::MAX - 3;

/// A side or corner being held: -1 is left or top, 1 is right or bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grip {
    pub x: i8,
    pub y: i8,
}

impl Grip {
    pub const ALL: [Self; 8] = [
        Self { x: -1, y: -1 },
        Self { x: 0, y: -1 },
        Self { x: 1, y: -1 },
        Self { x: 1, y: 0 },
        Self { x: 1, y: 1 },
        Self { x: 0, y: 1 },
        Self { x: -1, y: 1 },
        Self { x: -1, y: 0 },
    ];

    /// The grip under a point of a `w` × `h` window. `reach` is how thick the edges are.
    pub fn at(x: i32, y: i32, w: i32, h: i32, reach: i32) -> Option<Self> {
        // Corners are easier to catch than sides.
        let corner = reach * 2;
        let side = |v: i32, len: i32, reach: i32| (v >= len - reach) as i8 - (v < reach) as i8;
        let (cx, cy) = (side(x, w, corner), side(y, h, corner));
        let (sx, sy) = (side(x, w, reach), side(y, h, reach));
        match (cx, cy) {
            (0, _) | (_, 0) => (sx != 0 || sy != 0).then_some(Self { x: sx, y: sy }),
            _ if sx != 0 || sy != 0 => Some(Self { x: cx, y: cy }),
            _ => None,
        }
    }

    fn is_corner(self) -> bool {
        self.x != 0 && self.y != 0
    }
}

/// A widget's layout size and magnification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub dims: (f32, f32),
    pub zoom: f32,
}

impl Shape {
    /// Pixels, given how many make one unit at a zoom of 1.
    pub fn pixels(&self, unit: f32) -> (i32, i32) {
        let px = |v: f32| (v * self.zoom * unit).round() as i32;
        (px(self.dims.0), px(self.dims.1))
    }

    /// The shape after dragging `grip` by a distance in pixels. `free` lets a corner change the
    /// proportions.
    pub fn dragged(self, kind: &Kind, grip: Grip, by: (i32, i32), unit: f32, free: bool) -> Self {
        let scale = self.zoom * unit;
        let grown = (
            self.dims.0 + by.0 as f32 * grip.x as f32 / scale,
            self.dims.1 + by.1 as f32 * grip.y as f32 / scale,
        );
        if grip.is_corner() && !free {
            // Follow whichever direction has moved further, so the corner stays by the pointer.
            let ratios = (grown.0 / self.dims.0, grown.1 / self.dims.1);
            let ratio = if (ratios.0 - 1.0).abs() > (ratios.1 - 1.0).abs() { ratios.0 } else { ratios.1 };
            return Self { zoom: (self.zoom * ratio).clamp(MIN_ZOOM, MAX_ZOOM), ..self };
        }
        Self { dims: kind.fit(grown.0, grown.1), ..self }
    }
}

/// Where a window of the new size goes so that the side opposite `grip` stays put.
pub fn anchor(start: &RECT, grip: Grip, (w, h): (i32, i32)) -> (i32, i32) {
    let x = if grip.x < 0 { start.right - w } else { start.left };
    let y = if grip.y < 0 { start.bottom - h } else { start.top };
    (x, y)
}

fn nearest(v: i32, options: impl Iterator<Item = i32>, reach: i32) -> i32 {
    options.min_by_key(|o| (o - v).abs()).filter(|o| (o - v).abs() <= reach).unwrap_or(v)
}

/// Moves `r` so a nearby edge lines up with the monitor margin or another widget.
pub fn snap(r: RECT, others: &[RECT], area: &RECT, gap: i32, reach: i32) -> (i32, i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let xs = others.iter().flat_map(|o| [o.left, o.right - w, o.right + gap, o.left - gap - w]);
    let ys = others.iter().flat_map(|o| [o.top, o.bottom - h, o.bottom + gap, o.top - gap - h]);
    let xs = xs.chain([area.left + gap, area.right - gap - w]);
    let ys = ys.chain([area.top + gap, area.bottom - gap - h]);
    (nearest(r.left, xs, reach), nearest(r.top, ys, reach))
}

/// Adjusts a resize so the held edges line up with the edges of other widgets.
pub fn snap_drag(
    start: &RECT,
    grip: Grip,
    by: (i32, i32),
    others: &[RECT],
    gap: i32,
    reach: i32,
) -> (i32, i32) {
    let near = |o: &&RECT| {
        // Only neighbours matter, or everything would stick to something.
        let far = gap * 4;
        o.left < start.right + far && start.left < o.right + far
            || o.top < start.bottom + far && start.top < o.bottom + far
    };
    let others: Vec<_> = others.iter().filter(near).collect();
    let x = if grip.x < 0 { start.left } else { start.right } + by.0;
    let y = if grip.y < 0 { start.top } else { start.bottom } + by.1;
    let xs = others.iter().flat_map(|o| [o.left, o.right, o.left - gap, o.right + gap]);
    let ys = others.iter().flat_map(|o| [o.top, o.bottom, o.top - gap, o.bottom + gap]);
    (by.0 + nearest(x, xs, reach) - x, by.1 + nearest(y, ys, reach) - y)
}

/// Which controls to draw.
#[derive(Clone, Copy, Default)]
pub struct Controls {
    /// Highlighted, with handles.
    pub selected: bool,
    pub locked: bool,
    pub options: bool,
    /// Arranged on its own rather than from the gallery, so it needs a way to finish.
    pub done: bool,
    /// Shows the size.
    pub resizing: bool,
}

/// Draws the frame, handles and buttons over a widget.
pub fn draw_controls(c: &mut Canvas, zoom: f32, k: Controls) {
    // Controls stay the same size however much the widget is magnified.
    let u = 1.0 / zoom;
    let all = c.bounds();
    let blue = c.th.accent;
    // Fully clear pixels let the pointer through, and the rounded corners need to be held.
    c.fill(all, 0.0, Color::BLACK.alpha(0.01));
    c.stroke(all.inset(u), 15.0, if k.selected { blue } else { blue.alpha(0.45) }, 2.0 * u);

    let size = 24.0 * u;
    let mut x = all.right() - 10.0 * u - size;
    let mut button = |c: &mut Canvas, glyph, paper: Color, id| {
        let r = Rect::new(x, 10.0 * u, size, size);
        c.circle(r.cx(), r.cy() + u, size / 2.0 + u, Color::BLACK.alpha(0.35));
        c.circle(r.cx(), r.cy(), size / 2.0, paper);
        c.icon(glyph, r, 11.0 * u, paper.ink());
        c.hit(r.inset(-3.0 * u), id);
        x -= size + 6.0 * u;
    };
    button(c, icon::CLOSE, Color::hex(0xe5484d), REMOVE);
    if k.options {
        button(c, icon::SETTINGS, Color::hex(0x4b5563), OPTIONS);
    }
    if k.done {
        button(c, icon::CHECK, Color::hex(0x16a34a), DONE);
    }

    if k.selected && !k.locked {
        for g in Grip::ALL {
            let at = |side: i8, len: f32| (len / 2.0 + side as f32 * (len / 2.0 - 5.0 * u), 5.0 * u);
            let ((x, r), (y, _)) = (at(g.x, c.w), at(g.y, c.h));
            c.circle(x, y, r, blue);
            c.circle(x, y, r - 1.5 * u, Color::WHITE);
        }
    }
    if k.resizing {
        let text = format!("{:.0} × {:.0}  ·  {:.0}%", c.w, c.h, zoom * 100.0);
        let r = Rect::new(all.cx() - 66.0 * u, all.cy() - 13.0 * u, 132.0 * u, 26.0 * u);
        pill(c, r, &text, u);
    }
}

/// Offers the options of a widget without a header to put them in.
pub fn draw_gear(c: &mut Canvas, zoom: f32) {
    let size = 20.0 / zoom;
    let r = Rect::new(c.w - size - 5.0 / zoom, 5.0 / zoom, size, size);
    c.circle(r.cx(), r.cy(), size / 2.0, Color::hex(0x111318).alpha(0.8));
    c.icon(icon::SETTINGS, r, size * 0.52, Color::WHITE);
    c.hit(r, widgets::OPTIONS);
}

/// A short message on a dark pill.
fn pill(c: &mut Canvas, r: Rect, text: &str, u: f32) {
    c.fill(r.inset(-u), r.h, Color::WHITE.alpha(0.25));
    c.fill(r, r.h / 2.0, Color::hex(0x111318));
    c.text(text, r.pad(8.0 * u, 0.0), t(12.0 * u).semibold().center().fit().color(Color::WHITE));
}

/// Shows a message at the bottom of a widget for a moment.
pub fn draw_flash(c: &mut Canvas, zoom: f32, text: &str) {
    let u = 1.0 / zoom;
    let w = (c.measure(text, t(12.0 * u).semibold()) + 28.0 * u).min(c.w - 12.0 * u);
    let r = Rect::new((c.w - w) / 2.0, c.h - 34.0 * u, w, 26.0 * u);
    pill(c, r, text, u);
}

/// Stands in for a widget that was just removed.
pub fn draw_removed(c: &mut Canvas, name: &str) {
    let mut r = c.bounds().center((c.w - 20.0).min(200.0), 56.0);
    c.text(&format!("{name} removed"), r.cut_top(20.0), t(12.0).dim().center().fit());
    r.cut_top(4.0);
    c.primary(r, "Undo", UNDO);
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: Grip = Grip { x: 1, y: 0 };
    const CORNER: Grip = Grip { x: 1, y: 1 };

    fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }

    #[test]
    fn edges_and_corners_are_found() {
        let at = |x, y| Grip::at(x, y, 200, 100, 8);
        assert_eq!(at(100, 50), None);
        assert_eq!(at(198, 50), Some(RIGHT));
        assert_eq!(at(198, 98), Some(CORNER));
        assert_eq!(at(188, 98), Some(CORNER));
        assert_eq!(at(1, 1), Some(Grip { x: -1, y: -1 }));
        assert_eq!(at(100, 2), Some(Grip { x: 0, y: -1 }));
    }

    #[test]
    fn corners_magnify_and_sides_stretch() {
        let kind = widgets::find("todo").unwrap();
        let start = Shape { dims: (336.0, 160.0), zoom: 1.0 };
        let bigger = start.dragged(kind, CORNER, (336, 0), 1.0, false);
        assert_eq!(bigger, Shape { dims: (336.0, 160.0), zoom: 2.0 });
        let wider = start.dragged(kind, RIGHT, (100, 55), 1.0, false);
        assert_eq!(wider, Shape { dims: (436.0, 160.0), zoom: 1.0 });
        let free = start.dragged(kind, CORNER, (50, 40), 1.0, true);
        assert_eq!(free.dims, (386.0, 200.0));
        // Twice the pixels per unit, half the change.
        assert_eq!(start.dragged(kind, RIGHT, (100, 0), 2.0, false).dims.0, 386.0);
        // Nothing gets too small to use.
        assert_eq!(start.dragged(kind, CORNER, (-900, 0), 1.0, false).zoom, MIN_ZOOM);
        assert!(start.dragged(kind, RIGHT, (-900, 0), 1.0, false).dims.0 >= 160.0);
    }

    #[test]
    fn the_opposite_side_stays_put() {
        let start = rect(100, 100, 200, 100);
        assert_eq!(anchor(&start, Grip { x: -1, y: -1 }, (250, 120)), (50, 80));
        assert_eq!(anchor(&start, CORNER, (250, 120)), (100, 100));
    }

    #[test]
    fn snapping_pulls_to_nearby_edges_only() {
        let area = rect(0, 0, 1920, 1040);
        let r = |x, y| rect(x, y, 160, 160);
        assert_eq!(snap(r(22, 500), &[], &area, 16, 10), (16, 500));
        // Beside another widget, one gap away.
        assert_eq!(snap(r(680, 205), &[r(500, 200)], &area, 16, 10), (676, 200));
        assert_eq!(snap(r(900, 700), &[r(500, 200)], &area, 16, 10), (900, 700));
        // Resizing to the same bottom edge as a neighbour.
        assert_eq!(snap_drag(&r(676, 200), CORNER, (3, -5), &[r(500, 190)], 16, 10), (3, -10));
    }
}
