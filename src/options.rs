//! Settings, described as data so one panel can show them all.

use serde_json::{Map, Value};

use crate::platform::shell;
use crate::theme::{self, Color, Theme};

pub type Data = Map<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OptKind {
    /// Free text with a default.
    Text(&'static str),
    /// One of a list; the first is the default.
    Choice(&'static [&'static str]),
    /// A percentage on a slider.
    Percent {
        min: i32,
        max: i32,
        default: i32,
    },
    /// Any number of short texts, with a hint for new ones and some `(name, value)` ideas.
    List {
        hint: &'static str,
        ideas: &'static [(&'static str, &'static str)],
    },
    Toggle(bool),
    File,
    Folder,
}

#[derive(Clone, Copy, Debug)]
pub struct Opt {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: OptKind,
}

pub const fn text(key: &'static str, label: &'static str, default: &'static str) -> Opt {
    Opt { key, label, kind: OptKind::Text(default) }
}

pub const fn choice(key: &'static str, label: &'static str, items: &'static [&'static str]) -> Opt {
    Opt { key, label, kind: OptKind::Choice(items) }
}

pub const fn list(
    key: &'static str,
    label: &'static str,
    hint: &'static str,
    ideas: &'static [(&'static str, &'static str)],
) -> Opt {
    Opt { key, label, kind: OptKind::List { hint, ideas } }
}

const fn percent(key: &'static str, label: &'static str, min: i32, max: i32, default: i32) -> Opt {
    Opt { key, label, kind: OptKind::Percent { min, max, default } }
}

pub const fn toggle(key: &'static str, label: &'static str, default: bool) -> Opt {
    Opt { key, label, kind: OptKind::Toggle(default) }
}

pub const fn file(key: &'static str, label: &'static str) -> Opt {
    Opt { key, label, kind: OptKind::File }
}

pub const fn folder(key: &'static str, label: &'static str) -> Opt {
    Opt { key, label, kind: OptKind::Folder }
}

impl Opt {
    /// The stored value, or the default if it is missing or no longer valid.
    pub fn text<'a>(&self, data: &'a Data) -> &'a str {
        let stored = data.get(self.key).and_then(Value::as_str);
        match self.kind {
            OptKind::Text(default) => stored.unwrap_or(default),
            OptKind::Choice(items) => items.iter().find(|i| Some(**i) == stored).copied().unwrap_or(items[0]),
            _ => stored.unwrap_or(""),
        }
    }

    pub fn percent(&self, data: &Data) -> i32 {
        let OptKind::Percent { min, max, default } = self.kind else { return 0 };
        let stored = data.get(self.key);
        // Version 0.1 saved these as text such as "85%".
        let old = || stored?.as_str()?.trim_end_matches('%').parse().ok();
        let value = stored.and_then(Value::as_i64).map(|v| v as i32).or_else(old);
        value.unwrap_or(default).clamp(min, max)
    }

    pub fn list(&self, data: &Data) -> Vec<String> {
        let stored = data.get(self.key).and_then(Value::as_array);
        stored.into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
    }

    pub fn on(&self, data: &Data) -> bool {
        let default = matches!(self.kind, OptKind::Toggle(true));
        data.get(self.key).and_then(Value::as_bool).unwrap_or(default)
    }
}

/// Offered for every widget, on top of its own options.
pub const COMMON: &[Opt] = &[
    choice(
        "_accent",
        "Accent colour",
        &["Default", "Blue", "Teal", "Green", "Yellow", "Orange", "Red", "Pink", "Purple", "Grey"],
    ),
    choice("_card", "Background", &["Default", "Solid", "None"]),
];

/// App-wide settings.
pub const PREFS: &[Opt] = &[
    choice("theme", "Theme", &["Auto", "Dark", "Light"]),
    choice(
        "accent",
        "Accent colour",
        &["System", "Blue", "Teal", "Green", "Yellow", "Orange", "Red", "Pink", "Purple", "Grey"],
    ),
    percent("opacity", "Card opacity", 10, 100, 85),
    percent("scale", "Size of all widgets", 60, 200, 100),
    text("location", "Town for weather", ""),
    choice("hours", "Clock", &["Auto", "24-hour", "12-hour"]),
    choice("units", "Units", &["Auto", "Metric", "Imperial"]),
    choice("week", "Week starts on", &["Auto", "Monday", "Sunday"]),
    toggle("snap", "Snap widgets into line", true),
];

/// [`PREFS`] worked out into values that are quick to use.
#[derive(Clone, Debug)]
pub struct Prefs {
    pub theme: Theme,
    pub opacity: f32,
    pub scale: f32,
    pub location: String,
    pub h24: bool,
    pub metric: bool,
    pub sunday_first: bool,
    pub snap: bool,
}

impl Prefs {
    pub fn new(data: &Data) -> Self {
        let find = |key| PREFS.iter().find(|p| p.key == key).expect("known preference");
        let get = |key| find(key).text(data);
        let dark = match get("theme") {
            "Dark" => true,
            "Light" => false,
            _ => shell::dark_mode(),
        };
        let accent = theme::accent(get("accent")).unwrap_or_else(|| {
            // Windows accents can be nearly black; lift those so they show on a dark card.
            let c = shell::system_accent().map_or(Color::hex(0x60a5fa), Color::hex);
            if c.luminance() < 0.45 { c.mix(Color::WHITE, 0.35) } else { c }
        });
        let opacity = find("opacity").percent(data) as f32 / 100.0;
        Self {
            theme: Theme::new(dark, accent, opacity),
            opacity,
            scale: find("scale").percent(data) as f32 / 100.0,
            location: get("location").trim().to_owned(),
            h24: match get("hours") {
                "24-hour" => true,
                "12-hour" => false,
                _ => shell::locale_is_24h(),
            },
            metric: match get("units") {
                "Metric" => true,
                "Imperial" => false,
                _ => shell::locale_is_metric(),
            },
            sunday_first: match get("week") {
                "Monday" => false,
                "Sunday" => true,
                _ => shell::locale_sunday_first(),
            },
            snap: find("snap").on(data),
        }
    }

    /// The theme for one widget, with its own accent and background applied.
    pub fn theme_for(&self, data: &Data) -> Theme {
        let accent = theme::accent(COMMON[0].text(data));
        let opacity = match COMMON[1].text(data) {
            "Solid" => 1.0,
            "None" => 0.0,
            _ => self.opacity,
        };
        match accent {
            Some(a) => Theme::new(self.theme.dark, a, opacity),
            None => Theme { background: self.theme.background.alpha(opacity), ..self.theme },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn invalid_choices_fall_back_to_the_default() {
        let mut data = Data::new();
        data.insert("theme".into(), json!("Neon"));
        assert_eq!(PREFS[0].text(&data), "Auto");
        data.insert("theme".into(), json!("Light"));
        assert_eq!(PREFS[0].text(&data), "Light");
        assert!(!Prefs::new(&data).theme.dark);
    }

    #[test]
    fn percentages_accept_the_old_text_form() {
        let mut data = Data::new();
        assert_eq!(Prefs::new(&data).opacity, 0.85);
        data.insert("opacity".into(), json!("70%"));
        assert_eq!(Prefs::new(&data).opacity, 0.7);
        data.insert("opacity".into(), json!(500));
        assert_eq!(Prefs::new(&data).opacity, 1.0);
    }
}
