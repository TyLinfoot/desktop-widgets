//! Colours. Widgets only ever use these names, so every theme works with every widget.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const WHITE: Self = Self::hex(0xffffff);
    pub const BLACK: Self = Self::hex(0x000000);

    pub const fn hex(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub fn to_hex(self) -> u32 {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        c(self.r) << 16 | c(self.g) << 8 | c(self.b)
    }

    /// Hue in degrees, saturation and lightness from 0 to 1.
    pub fn hsl(h: f32, s: f32, l: f32) -> Self {
        let channel = |n: f32| {
            let k = (n + h.rem_euclid(360.0) / 30.0) % 12.0;
            l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
        };
        Self { r: channel(0.0), g: channel(8.0), b: channel(4.0), a: 1.0 }
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Self { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: m(self.a, other.a) }
    }

    pub fn luminance(self) -> f32 {
        0.299 * self.r + 0.587 * self.g + 0.114 * self.b
    }

    /// Black or white, whichever reads better on top of this colour.
    pub fn ink(self) -> Self {
        if self.luminance() > 0.6 { Self::hex(0x14161a) } else { Self::WHITE }
    }
}

/// Accent choices offered in settings. "System" and "Default" are resolved elsewhere.
pub const ACCENTS: &[(&str, u32)] = &[
    ("Blue", 0x60a5fa),
    ("Teal", 0x2dd4bf),
    ("Green", 0x4ade80),
    ("Yellow", 0xfacc15),
    ("Orange", 0xfb923c),
    ("Red", 0xf87171),
    ("Pink", 0xf472b6),
    ("Purple", 0xa78bfa),
    ("Grey", 0x94a3b8),
];

pub fn accent(name: &str) -> Option<Color> {
    ACCENTS.iter().find(|(n, _)| *n == name).map(|(_, c)| Color::hex(*c))
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub background: Color,
    pub text: Color,
    /// Secondary text.
    pub dim: Color,
    /// Empty tracks, separators and quiet buttons.
    pub track: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

impl Theme {
    pub fn new(dark: bool, accent: Color, opacity: f32) -> Self {
        if dark {
            Self {
                dark,
                background: Color::hex(0x16181d).alpha(opacity),
                text: Color::hex(0xf3f4f6),
                dim: Color::hex(0xa3a9b5),
                track: Color::WHITE.alpha(0.11),
                accent,
                good: Color::hex(0x4ade80),
                warn: Color::hex(0xfbbf24),
                bad: Color::hex(0xf87171),
            }
        } else {
            Self {
                dark,
                background: Color::hex(0xfafafa).alpha(opacity),
                text: Color::hex(0x1b1e24),
                dim: Color::hex(0x5b6270),
                track: Color::BLACK.alpha(0.09),
                // The accents are tuned for dark cards; deepen them for contrast on light ones.
                accent: accent.mix(Color::BLACK, 0.3),
                good: Color::hex(0x15803d),
                warn: Color::hex(0xb45309),
                bad: Color::hex(0xdc2626),
            }
        }
    }

    /// Green, amber or red for a 0–1 load, where high is bad.
    pub fn load(&self, fraction: f32) -> Color {
        match fraction {
            f if f >= 0.9 => self.bad,
            f if f >= 0.75 => self.warn,
            _ => self.accent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_matches_known_colours() {
        assert_eq!(Color::hsl(0.0, 1.0, 0.5).to_hex(), 0xff0000);
        assert_eq!(Color::hsl(120.0, 1.0, 0.5).to_hex(), 0x00ff00);
        assert_eq!(Color::hsl(240.0, 1.0, 0.5).to_hex(), 0x0000ff);
    }
}
