//! Rectangles with "cut a slice off" helpers, which is all the layout engine the widgets need.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }

    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// The part shared with `other`, which may be empty.
    pub fn overlap(&self, other: &Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    pub fn inset(&self, d: f32) -> Self {
        self.pad(d, d)
    }

    pub fn pad(&self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }

    /// Removes and returns a slice from the top.
    pub fn cut_top(&mut self, h: f32) -> Self {
        let h = h.min(self.h);
        let slice = Self::new(self.x, self.y, self.w, h);
        self.y += h;
        self.h -= h;
        slice
    }

    pub fn cut_bottom(&mut self, h: f32) -> Self {
        let h = h.min(self.h);
        self.h -= h;
        Self::new(self.x, self.y + self.h, self.w, h)
    }

    pub fn cut_left(&mut self, w: f32) -> Self {
        let w = w.min(self.w);
        let slice = Self::new(self.x, self.y, w, self.h);
        self.x += w;
        self.w -= w;
        slice
    }

    pub fn cut_right(&mut self, w: f32) -> Self {
        let w = w.min(self.w);
        self.w -= w;
        Self::new(self.x + self.w, self.y, w, self.h)
    }

    /// The `i`th of `n` equal columns.
    pub fn col(&self, i: usize, n: usize, gap: f32) -> Self {
        let w = (self.w - gap * (n as f32 - 1.0)) / n as f32;
        Self::new(self.x + i as f32 * (w + gap), self.y, w, self.h)
    }

    /// The `i`th of `n` equal rows.
    pub fn row(&self, i: usize, n: usize, gap: f32) -> Self {
        let h = (self.h - gap * (n as f32 - 1.0)) / n as f32;
        Self::new(self.x, self.y + i as f32 * (h + gap), self.w, h)
    }

    /// Cell `i` of a grid, counted left to right, then top to bottom.
    pub fn cell(&self, i: usize, cols: usize, rows: usize, gap: f32) -> Self {
        self.row(i / cols, rows, gap).col(i % cols, cols, gap)
    }

    /// A centred rectangle of the given size.
    pub fn center(&self, w: f32, h: f32) -> Self {
        Self::new(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }

    /// The largest centred square.
    pub fn square(&self) -> Self {
        let s = self.w.min(self.h);
        self.center(s, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_cover_the_original() {
        let mut r = Rect::new(0.0, 0.0, 100.0, 50.0);
        assert_eq!(r.cut_top(10.0), Rect::new(0.0, 0.0, 100.0, 10.0));
        assert_eq!(r.cut_right(30.0), Rect::new(70.0, 10.0, 30.0, 40.0));
        assert_eq!(r, Rect::new(0.0, 10.0, 70.0, 40.0));
    }

    #[test]
    fn grid_cells_respect_gaps() {
        let r = Rect::new(0.0, 0.0, 110.0, 110.0);
        assert_eq!(r.cell(3, 2, 2, 10.0), Rect::new(60.0, 60.0, 50.0, 50.0));
    }
}
