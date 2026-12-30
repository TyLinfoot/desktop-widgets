//! Saves widgets and settings to `%APPDATA%\DesktopWidgets\config.json`.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::arrange;
use crate::options::Data;
use crate::widgets::{Kind, Size};

/// One widget on the desktop.
#[derive(Clone, Debug)]
pub struct Instance {
    pub kind: String,
    /// Screen position in pixels.
    pub x: i32,
    pub y: i32,
    /// Width and height the widget is laid out at, in 96-DPI units.
    pub dims: (f32, f32),
    /// Extra magnification from dragging a corner.
    pub zoom: f32,
    pub locked: bool,
    /// The widget's options and content.
    pub data: Data,
}

impl Instance {
    pub fn new(kind: &Kind, size: Size) -> Self {
        Self {
            kind: kind.id.into(),
            x: 0,
            y: 0,
            dims: size.dims(),
            zoom: 1.0,
            locked: false,
            data: Data::new(),
        }
    }
}

#[derive(Default)]
pub struct Config {
    pub prefs: Data,
    pub widgets: Vec<Instance>,
}

/// `%APPDATA%\DesktopWidgets`, or wherever `DESKTOP_WIDGETS_HOME` says. Copies of the app with
/// different homes can run side by side, which keeps development away from real desktops.
pub fn home() -> Option<PathBuf> {
    match std::env::var_os("DESKTOP_WIDGETS_HOME") {
        Some(home) => Some(home.into()),
        None => Some(PathBuf::from(std::env::var_os("APPDATA")?).join("DesktopWidgets")),
    }
}

fn path() -> Option<PathBuf> {
    Some(home()?.join("config.json"))
}

impl Config {
    /// Reads the saved config; `None` on first run. A damaged file is kept aside, never overwritten.
    pub fn load() -> Option<Self> {
        let path = path()?;
        let text = fs::read_to_string(&path).ok()?;
        let config = Self::parse(&text);
        if config.is_none() {
            let _ = fs::rename(&path, path.with_extension("damaged.json"));
        }
        config
    }

    fn parse(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let widgets = v["widgets"].as_array()?.iter().filter_map(|w| {
            // Version 0.1 only knew named sizes.
            let named = || Some(Size::parse(w["size"].as_str()?)?.dims());
            let number = |key: &str| w[key].as_f64().map(|v| v as f32).filter(|v| v.is_finite());
            let dims = number("w").zip(number("h")).or_else(named)?;
            Some(Instance {
                kind: w["kind"].as_str()?.to_owned(),
                x: w["x"].as_i64()? as i32,
                y: w["y"].as_i64()? as i32,
                dims,
                zoom: number("zoom").unwrap_or(1.0).clamp(arrange::MIN_ZOOM, arrange::MAX_ZOOM),
                locked: w["locked"] == true,
                data: w["data"].as_object().cloned().unwrap_or_default(),
            })
        });
        Some(Self { widgets: widgets.collect(), prefs: v["prefs"].as_object().cloned().unwrap_or_default() })
    }

    fn to_json(&self) -> Value {
        let widget = |w: &Instance| {
            json!({
                "kind": w.kind, "x": w.x, "y": w.y, "w": w.dims.0, "h": w.dims.1, "zoom": w.zoom,
                "locked": w.locked, "data": w.data,
            })
        };
        json!({
            "version": 1,
            "prefs": self.prefs,
            "widgets": self.widgets.iter().map(widget).collect::<Vec<_>>(),
        })
    }

    /// Writes a new file and swaps it in, so a crash cannot leave half a config behind.
    pub fn save(&self) -> std::io::Result<()> {
        let path = path().ok_or(std::io::ErrorKind::NotFound)?;
        fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec_pretty(&self.to_json())?)?;
        fs::rename(temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mut data = Data::new();
        data.insert("text".into(), json!("héllo"));
        let config = Config {
            prefs: Data::new(),
            widgets: vec![Instance {
                kind: "note".into(),
                x: -5,
                y: 9,
                dims: (400.0, 160.0),
                zoom: 1.5,
                locked: false,
                data,
            }],
        };
        let back = Config::parse(&config.to_json().to_string()).unwrap();
        assert_eq!((back.widgets[0].dims, back.widgets[0].zoom), ((400.0, 160.0), 1.5));
        assert_eq!(back.widgets[0].x, -5);
        assert_eq!(back.widgets[0].data["text"], "héllo");
        assert!(Config::parse("{ not json").is_none());
    }

    #[test]
    fn reads_named_sizes_from_version_0_1() {
        let old = r#"{"widgets": [{"kind": "todo", "size": "Large", "x": 1, "y": 2, "data": {}}]}"#;
        assert_eq!(Config::parse(old).unwrap().widgets[0].dims, (336.0, 336.0));
    }
}
