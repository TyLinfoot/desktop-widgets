//! Weather from Open-Meteo, which needs no account. All widgets share one request.

use serde_json::Value;

use super::parts::{self, Gauge, body, chart, fit_rows, gauge, header, percent, stat};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, on_circle, t};
use crate::geom::Rect;
use crate::icon;
use crate::jobs::Fetched;
use crate::platform::http::encode;
use crate::theme::Color;
use crate::time::{Date, DateTime};

const LOCATION: u32 = 1;
const QUARTER_HOUR: u64 = 900;
const SAMPLE: &str = include_str!("samples/weather.json");
const PLACE_SAMPLE: &str = r#"{"results":[{"latitude":51.5,"longitude":-0.12,"name":"London"}]}"#;
const AIR_SAMPLE: &str = r#"{"current":{"european_aqi":34,"pm10":14.2,"pm2_5":8.1,"nitrogen_dioxide":17.5,"ozone":61,
    "alder_pollen":0,"birch_pollen":3,"grass_pollen":42,"mugwort_pollen":1,"ragweed_pollen":0}}"#;

pub const KINDS: &[Kind] = &[
    Kind::new(
        "weather",
        "Weather now",
        "Temperature, sky and today’s range.",
        &[Wide, Small, Strip, Mini],
        now,
    )
    .every(Minute)
    .on(locate),
    Kind::new("weather-full", "Weather dashboard", "Now, the next hours and the days ahead.", &[Large], full)
        .every(Minute)
        .on(locate),
    Kind::new("weather-hours", "Hourly forecast", "The next few hours.", &[Wide, Strip], hours)
        .every(Minute)
        .on(locate),
    Kind::new(
        "weather-days",
        "Daily forecast",
        "The week ahead with highs and lows.",
        &[Large, Wide, Tall],
        days,
    )
    .every(Minute)
    .on(locate),
    Kind::new(
        "weather-chart",
        "Temperature chart",
        "Temperature over the next 24 hours.",
        &[Wide, Small],
        temperature,
    )
    .every(Minute)
    .on(locate),
    Kind::new("rain", "Chance of rain", "Rain chance hour by hour.", &[Wide, Small], rain)
        .every(Minute)
        .on(locate),
    Kind::new("feels-like", "Feels like", "What it feels like outside.", &[Small, Mini], feels)
        .every(Minute)
        .on(locate),
    Kind::new("wind", "Wind", "Speed, gusts and direction on a compass.", &[Small, Wide], wind)
        .every(Minute)
        .on(locate),
    Kind::new("sun", "Sunrise & sunset", "The sun’s path across today.", &[Wide, Small], sun)
        .every(Minute)
        .on(locate),
    Kind::new("uv", "UV index", "How strong the sun is and when it peaks.", &[Small, Strip], uv)
        .every(Minute)
        .on(locate),
    Kind::new("humidity", "Humidity", "Moisture in the air.", &[Small, Mini], humidity)
        .every(Minute)
        .on(locate),
    Kind::new("pressure", "Air pressure", "A barometer for your desktop.", &[Small, Mini], pressure)
        .every(Minute)
        .on(locate),
    Kind::new("clouds", "Cloud cover", "How much of the sky is covered.", &[Small, Mini], clouds)
        .every(Minute)
        .on(locate),
    Kind::new("visibility", "Visibility", "How far you can see.", &[Small, Mini], visibility)
        .every(Minute)
        .on(locate),
    Kind::new(
        "air-quality",
        "Air quality",
        "The European air quality index and what is in it.",
        &[Small, Wide],
        air,
    )
    .every(Minute)
    .on(locate),
    Kind::new("pollen", "Pollen", "Grass, tree and weed pollen (Europe).", &[Wide, Small], pollen)
        .every(Minute)
        .on(locate),
];

fn locate(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: LOCATION, .. } => {
            cx.edit(LOCATION, Rect::new(10.0, 10.0, 140.0, 34.0), cx.prefs.location.clone());
        }
        Event::Text { id: LOCATION, text, .. } => cx.set_pref("location", text.trim()),
        _ => {}
    }
}

struct Place {
    latitude: f64,
    longitude: f64,
    name: String,
}

/// Looks up the location from settings, or explains why there is none.
fn place(c: &mut Canvas, cx: &mut Cx) -> Option<Place> {
    let wanted = if cx.preview { "London".to_owned() } else { cx.prefs.location.clone() };
    if wanted.is_empty() {
        parts::hint(c, icon::CLOUD, "Weather", "Click to set your town", Some(LOCATION));
        return None;
    }
    // "Perth, Australia" searches for Perth and then prefers the one in Australia.
    let (town, region) = wanted.split_once(',').unwrap_or((&wanted, ""));
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=10&name={}", encode(town.trim()));
    let found = match cx.json(&url, 30 * 86_400, PLACE_SAMPLE) {
        Fetched::Ready(v) => v,
        state => {
            parts::waiting(c, icon::CLOUD, &wanted, &state);
            return None;
        }
    };
    let region = region.trim().to_lowercase();
    let results = found["results"].as_array().map_or(&[][..], Vec::as_slice);
    let fits = |r: &&Value| {
        ["country", "country_code", "admin1", "admin2"]
            .iter()
            .any(|k| r[*k].as_str().is_some_and(|s| s.to_lowercase() == region))
    };
    let Some(best) = results.iter().find(fits).or(results.first()) else {
        let text = format!("Could not find “{wanted}”. Click to change it.");
        parts::hint(c, icon::CLOUD, "Weather", &text, Some(LOCATION));
        return None;
    };
    Some(Place {
        latitude: best["latitude"].as_f64()?,
        longitude: best["longitude"].as_f64()?,
        name: best["name"].as_str().unwrap_or(town).to_owned(),
    })
}

/// A forecast, always held in metric units and converted for display.
struct Forecast {
    data: std::sync::Arc<Value>,
    place: String,
    /// Index of the current hour in the hourly lists.
    hour: usize,
    metric: bool,
}

impl Forecast {
    fn load(c: &mut Canvas, cx: &mut Cx) -> Option<Self> {
        let place = place(c, cx)?;
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}\
             &current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,\
             weather_code,cloud_cover,pressure_msl,wind_speed_10m,wind_direction_10m,wind_gusts_10m\
             &hourly=temperature_2m,precipitation_probability,weather_code,visibility,uv_index,is_day\
             &daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max,\
             precipitation_probability_max,precipitation_sum&timezone=auto&forecast_days=7",
            place.latitude, place.longitude
        );
        let data = match cx.json(&url, QUARTER_HOUR, SAMPLE) {
            Fetched::Ready(v) => v,
            state => {
                parts::waiting(c, icon::CLOUD, &place.name, &state);
                return None;
            }
        };
        let now = data["current"]["time"].as_str().and_then(|s| s.get(..13)).unwrap_or("");
        let times = data["hourly"]["time"].as_array().map_or(&[][..], Vec::as_slice);
        // The town is named at the top of most cards; clicking there changes it.
        if c.h > 100.0 {
            c.hit(Rect::new(0.0, 0.0, (c.w - 40.0).min(200.0), 34.0), LOCATION);
        }
        let hour = times.iter().position(|t| t.as_str().is_some_and(|t| t.starts_with(now))).unwrap_or(0);
        Some(Self { place: place.name, hour, metric: cx.prefs.metric, data })
    }

    fn now(&self, key: &str) -> f32 {
        self.data["current"][key].as_f64().unwrap_or(0.0) as f32
    }

    /// An hourly value `ahead` hours from now.
    fn hourly(&self, key: &str, ahead: usize) -> f32 {
        self.data["hourly"][key][self.hour + ahead].as_f64().unwrap_or(0.0) as f32
    }

    fn hour_label(&self, ahead: usize, h24: bool) -> String {
        let time = self.data["hourly"]["time"][self.hour + ahead].as_str().and_then(DateTime::parse);
        match time {
            _ if ahead == 0 => "Now".into(),
            Some(t) if h24 => format!("{:02}", t.hour),
            Some(t) => format!("{} {}", (t.hour + 11) % 12 + 1, t.am_pm()),
            None => String::new(),
        }
    }

    fn daily(&self, key: &str, day: usize) -> &Value {
        &self.data["daily"][key][day]
    }

    fn daily_num(&self, key: &str, day: usize) -> f32 {
        self.daily(key, day).as_f64().unwrap_or(0.0) as f32
    }

    fn degrees(&self, celsius: f32) -> String {
        let v = if self.metric { celsius } else { celsius * 1.8 + 32.0 };
        // Avoids "-0°".
        format!("{}°", v.round() as i32)
    }

    fn speed(&self, kmh: f32) -> String {
        if self.metric { format!("{kmh:.0} km/h") } else { format!("{:.0} mph", kmh * 0.6214) }
    }

    fn range(&self, day: usize) -> String {
        let (high, low) =
            (self.daily_num("temperature_2m_max", day), self.daily_num("temperature_2m_min", day));
        format!("↑ {}  ↓ {}", self.degrees(high), self.degrees(low))
    }

    fn sky(&self) -> (&'static str, &'static str) {
        sky(self.now("weather_code"), self.now("is_day") == 1.0)
    }
}

/// Name and picture of a WMO weather code.
fn sky(code: f32, day: bool) -> (&'static str, &'static str) {
    match code as u32 {
        0 => ("Clear", if day { "☀️" } else { "🌙" }),
        1 => ("Mostly clear", if day { "🌤️" } else { "🌙" }),
        2 => ("Partly cloudy", if day { "⛅" } else { "☁️" }),
        3 => ("Overcast", "☁️"),
        45 | 48 => ("Fog", "🌫️"),
        51..=57 => ("Drizzle", "🌦️"),
        61..=67 => ("Rain", "🌧️"),
        71..=77 => ("Snow", "🌨️"),
        80..=82 => ("Showers", "🌦️"),
        85 | 86 => ("Snow showers", "🌨️"),
        95..=99 => ("Thunderstorm", "⛈️"),
        _ => ("Unknown", "🌡️"),
    }
}

fn now(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let (name, emoji) = f.sky();
    let temp = f.degrees(f.now("temperature_2m"));
    let mut r = body(c);
    if c.h < 100.0 {
        c.text(emoji, r.cut_left(46.0), t(32.0).center());
        r.cut_left(8.0);
        if c.w > 200.0 {
            let side = r.cut_right(130.0);
            c.text(&f.place, side.row(0, 2, 0.0), t(13.0).semibold().right().fit());
            c.text(name, side.row(1, 2, 0.0), t(12.0).dim().right());
        }
        return c.text(&temp, r, t(32.0).semibold().fit());
    }
    let mut top = r.cut_top(r.h * 0.55);
    c.text(emoji, top.cut_right(if c.w > 200.0 { 90.0 } else { 50.0 }), t(60.0).right().fit());
    if c.w > 200.0 {
        c.text(&f.place, top.cut_top(20.0), t(14.0).semibold().accent());
    }
    c.text(&temp, top, t(56.0).semibold().fit());
    let label = if c.w > 200.0 { name } else { &f.place };
    c.text(label, r.cut_top(24.0), t(15.0).semibold().fit());
    let feels = format!("   Feels {}", f.degrees(f.now("apparent_temperature")));
    c.text(&(f.range(0) + if c.w > 200.0 { &feels } else { "" }), r.cut_top(20.0), t(12.0).dim());
}

fn hour_cells(c: &mut Canvas, cx: &Cx, f: &Forecast, r: Rect, n: usize) {
    for i in 0..n {
        let mut cell = r.col(i, n, 2.0);
        let label = cell.cut_top(18.0);
        c.text(&f.hour_label(i, cx.prefs.h24), label, t(11.0).dim().center());
        let temp = cell.cut_bottom(20.0);
        c.text(&f.degrees(f.hourly("temperature_2m", i)), temp, t(14.0).semibold().center());
        let (_, emoji) = sky(f.hourly("weather_code", i), f.hourly("is_day", i) == 1.0);
        c.text(emoji, cell, t(24.0).center().fit());
    }
}

fn hours(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let r = header(c, icon::CLOUD, &f.place);
    hour_cells(c, cx, &f, r.center(r.w, r.h.min(84.0)), 7);
}

/// Rows of days with a bar showing where each falls in the week's range.
fn day_rows(c: &mut Canvas, cx: &Cx, f: &Forecast, r: Rect, n: usize) {
    let all = |key| (0..7).map(move |i| f.daily_num(key, i));
    let low = all("temperature_2m_min").fold(f32::MAX, f32::min);
    let high = all("temperature_2m_max").fold(f32::MIN, f32::max);
    for i in 0..n {
        let mut row = r.row(i, n, 0.0);
        let date = f.daily("time", i).as_str().and_then(Date::parse).unwrap_or(cx.now.date);
        let name = if i == 0 { "Today" } else { &date.weekday_name()[..3] };
        c.text(name, row.cut_left(46.0), t(13.0).semibold());
        c.text(sky(f.daily_num("weather_code", i), true).1, row.cut_left(28.0), t(17.0).center().fit());
        let (min, max) = (f.daily_num("temperature_2m_min", i), f.daily_num("temperature_2m_max", i));
        if c.w > 200.0 {
            let chance = f.daily_num("precipitation_probability_max", i);
            let text = if chance >= 10.0 { format!("{chance:.0}%") } else { String::new() };
            c.text(&text, row.cut_left(40.0), t(11.0).center().color(Color::hex(0x4aa8ff)));
            c.text(&f.degrees(max), row.cut_right(34.0), t(13.0).semibold().right());
            c.text(&f.degrees(min), row.cut_left(34.0), t(13.0).dim().right());
            let bar = row.pad(8.0, 0.0).center(row.w - 16.0, 5.0);
            c.fill(bar, 2.5, c.th.track);
            let at = |v: f32| bar.x + bar.w * (v - low) / (high - low).max(1.0);
            c.fill(Rect { x: at(min), w: (at(max) - at(min)).max(5.0), ..bar }, 2.5, c.th.accent);
        } else {
            c.text(&format!("{}/{}", f.degrees(max), f.degrees(min)), row, t(12.0).right().fit());
        }
    }
}

fn days(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let r = header(c, icon::CLOUD, &f.place);
    day_rows(c, cx, &f, r, fit_rows(r, 26.0, 7));
}

fn full(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let (name, emoji) = f.sky();
    let mut r = body(c);
    let mut top = r.cut_top(72.0);
    c.text(emoji, top.cut_right(70.0), t(52.0).right());
    c.text(&f.degrees(f.now("temperature_2m")), top.cut_left(100.0), t(56.0).semibold().fit());
    c.text(&f.place, top.row(0, 3, 0.0), t(15.0).semibold().accent().fit());
    c.text(name, top.row(1, 3, 0.0), t(13.0).fit());
    c.text(&f.range(0), top.row(2, 3, 0.0), t(12.0).dim().fit());
    r.cut_top(8.0);
    hour_cells(c, cx, &f, r.cut_top(82.0), 7);
    r.cut_top(8.0);
    day_rows(c, cx, &f, r, 5);
}

fn temperature(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let values: Vec<f32> = (0..24).map(|i| f.hourly("temperature_2m", i)).collect();
    let low = values.iter().copied().fold(f32::MAX, f32::min);
    let high = values.iter().copied().fold(f32::MIN, f32::max);
    let mut r = header(c, icon::CLOUD, "Next 24 hours");
    let mut line = r.cut_top(22.0);
    c.text(&format!("Low {}", f.degrees(low)), line.cut_right(line.w / 2.0), t(12.0).dim().right());
    c.text(&format!("High {}", f.degrees(high)), line, t(12.0).semibold());
    let foot = r.cut_bottom(16.0);
    for i in 0..4 {
        let cell = foot.col(i, 4, 0.0);
        c.text(&f.hour_label(i * 6, cx.prefs.h24), cell, t(10.0).dim());
    }
    let (base, color) = (low - 1.0, c.th.accent);
    chart(c, r, values.iter().map(|v| v - base), high - base + 0.5, color);
}

fn rain(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let n = if c.w > 200.0 { 12 } else { 6 };
    let chance = |i| f.hourly("precipitation_probability", i);
    let next = (0..24).find(|i| chance(*i) >= 50.0);
    let title = match next {
        Some(0) => "Rain likely now".into(),
        Some(i) => format!("Rain likely in {i}h"),
        None => "Rain unlikely".to_owned(),
    };
    let mut r = header(c, icon::CLOUD, &title);
    let foot = r.cut_bottom(16.0);
    let blue = Color::hex(0x4aa8ff);
    for i in 0..n {
        let cell = r.col(i, n, 4.0);
        let v = chance(i) / 100.0;
        c.fill(cell, 4.0, c.th.track.alpha(0.05));
        let h = cell.h * v;
        c.fill(Rect { y: cell.bottom() - h, h, ..cell }, 4.0, blue);
        if i % 3 == 0 {
            let label = Rect { w: cell.w * 3.0, ..foot.col(i, n, 4.0) };
            c.text(&f.hour_label(i, cx.prefs.h24), label, t(10.0).dim());
        }
    }
}

fn feels(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let (feels, real) = (f.now("apparent_temperature"), f.now("temperature_2m"));
    let note = match feels - real {
        d if d <= -2.0 => "Colder than it looks",
        d if d >= 2.0 => "Warmer than it looks",
        _ => "Close to the real temperature",
    };
    stat(c, icon::CLOUD, "Feels like", &f.degrees(feels), note);
}

fn wind(c: &mut Canvas, cx: &mut Cx) {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let Some(f) = Forecast::load(c, cx) else { return };
    let from = f.now("wind_direction_10m") / 360.0;
    let speed = f.speed(f.now("wind_speed_10m"));
    let mut r = body(c);
    let dial = if c.w > 200.0 { r.cut_left(r.h) } else { r }.square();
    let (center, radius) = ((dial.cx(), dial.cy()), dial.w / 2.0);
    for i in 0..36 {
        let turn = i as f32 / 36.0;
        if i % 9 != 0 {
            let (a, b) = (on_circle(center, radius * 0.88, turn), on_circle(center, radius * 0.95, turn));
            c.line(a, b, c.th.dim.alpha(0.5), 1.0);
        }
    }
    for (name, turn) in [("N", 0.0), ("E", 0.25), ("S", 0.5), ("W", 0.75)] {
        let (x, y) = on_circle(center, radius * 0.9, turn);
        c.text(name, Rect::new(x - 10.0, y - 8.0, 20.0, 16.0), t(11.0).semibold().center().dim());
    }
    // The arrow flies with the wind, so it points away from where the wind comes from.
    let tip = on_circle(center, radius * 0.74, from + 0.5);
    c.line(on_circle(center, radius * 0.74, from), on_circle(center, radius * 0.42, from), c.th.accent, 2.5);
    c.line(on_circle(center, radius * 0.42, from + 0.5), tip, c.th.accent, 2.5);
    let wing = |side: f32| on_circle(center, radius * 0.58, from + 0.5 + side);
    c.polygon(&[tip, wing(0.035), wing(-0.035)], c.th.accent);
    let middle = dial.inset(radius * 0.62);
    let number = speed.split(' ').next().unwrap_or("");
    c.text(number, middle, t(24.0).semibold().center().fit());
    if c.w > 200.0 {
        r.cut_left(16.0);
        let mut text = r.center(r.w, 74.0);
        c.text(&speed, text.cut_top(30.0), t(22.0).semibold().fit());
        let name = POINTS[(from * 8.0).round() as usize % 8];
        c.text(&format!("From the {name}"), text.cut_top(22.0), t(13.0).dim());
        c.text(&format!("Gusts {}", f.speed(f.now("wind_gusts_10m"))), text, t(13.0).dim());
    }
}

fn sun(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let time = |key| f.daily(key, 0).as_str().and_then(DateTime::parse);
    let (Some(rise), Some(set)) = (time("sunrise"), time("sunset")) else {
        return stat(c, icon::CLOUD, "Sun", "—", "No sunrise or sunset today");
    };
    // The place's own clock, which may differ from this PC's.
    let now = f.data["current"]["time"].as_str().and_then(DateTime::parse).unwrap_or(cx.now);
    let part = (now.day_ms() - rise.day_ms()) as f32 / (set.day_ms() - rise.day_ms()).max(1) as f32;
    let mut r = header(c, '\u{E706}', "Sun");
    let mut foot = r.cut_bottom(18.0);
    c.text(&set.clock(cx.prefs.h24), foot.cut_right(foot.w / 2.0), t(12.0).semibold().right());
    c.text(&rise.clock(cx.prefs.h24), foot, t(12.0).semibold());
    r.cut_bottom(6.0);
    let r = r.pad(8.0, 8.0);
    let at = |x: f32| (r.x + r.w * x, r.bottom() - r.h * (x * std::f32::consts::PI).sin());
    let curve = |to: f32| (0..=40).map(|i| at(to * i as f32 / 40.0)).collect::<Vec<_>>();
    c.polyline(&curve(1.0), c.th.track.alpha(0.2), 2.5);
    c.line((r.x - 8.0, r.bottom()), (r.right() + 8.0, r.bottom()), c.th.track, 1.0);
    if (0.0..=1.0).contains(&part) {
        let gold = Color::hex(0xf5b83d);
        c.polyline(&curve(part), gold, 2.5);
        let (x, y) = at(part);
        c.circle(x, y, 11.0, gold.alpha(0.3));
        c.circle(x, y, 6.0, gold);
    }
}

fn uv(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let v = f.hourly("uv_index", 0);
    let (name, color) = match v.round() as u32 {
        0..=2 => ("Low", 0x4ade80),
        3..=5 => ("Moderate", 0xfacc15),
        6..=7 => ("High", 0xfb923c),
        8..=10 => ("Very high", 0xf87171),
        _ => ("Extreme", 0xc084fc),
    };
    let note = format!("{name} · peak {:.0}", f.daily_num("uv_index_max", 0));
    let g = Gauge {
        glyph: '\u{E706}',
        title: "UV index",
        fraction: v / 11.0,
        value: &format!("{v:.0}"),
        note: &note,
        color: Color::hex(color),
    };
    gauge(c, g);
}

fn humidity(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let v = f.now("relative_humidity_2m") / 100.0;
    let note = match v {
        v if v < 0.3 => "Dry",
        v if v <= 0.6 => "Comfortable",
        _ => "Humid",
    };
    let color = Color::hex(0x4aa8ff);
    gauge(c, Gauge { glyph: icon::CLOUD, title: "Humidity", fraction: v, value: &percent(v), note, color });
}

fn pressure(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let hpa = f.now("pressure_msl");
    let value = if f.metric { format!("{hpa:.0}") } else { format!("{:.2}", hpa * 0.02953) };
    let note = match hpa {
        p if p < 1005.0 => "Low: unsettled",
        p if p > 1020.0 => "High: settled",
        _ => "Normal",
    };
    let title = if f.metric { "Pressure (hPa)" } else { "Pressure (inHg)" };
    let color = c.th.accent;
    gauge(c, Gauge { glyph: icon::CLOUD, title, fraction: (hpa - 970.0) / 80.0, value: &value, note, color });
}

fn clouds(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let v = f.now("cloud_cover") / 100.0;
    let color = c.th.dim;
    let g = Gauge {
        glyph: icon::CLOUD,
        title: "Clouds",
        fraction: v,
        value: &percent(v),
        note: f.sky().0,
        color,
    };
    gauge(c, g);
}

fn visibility(c: &mut Canvas, cx: &mut Cx) {
    let Some(f) = Forecast::load(c, cx) else { return };
    let metres = f.hourly("visibility", 0);
    let value =
        if f.metric { format!("{:.0} km", metres / 1000.0) } else { format!("{:.0} mi", metres / 1609.0) };
    let note = match metres {
        m if m < 1000.0 => "Fog",
        m if m < 4000.0 => "Poor",
        m if m < 10_000.0 => "Moderate",
        _ => "Clear",
    };
    stat(c, '\u{E890}', "Visibility", &value, note);
}

fn air_data(c: &mut Canvas, cx: &mut Cx) -> Option<std::sync::Arc<Value>> {
    let place = place(c, cx)?;
    let url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.3}&longitude={:.3}\
         &current=european_aqi,pm10,pm2_5,nitrogen_dioxide,ozone,alder_pollen,birch_pollen,grass_pollen,\
         mugwort_pollen,ragweed_pollen",
        place.latitude, place.longitude
    );
    match cx.json(&url, 4 * QUARTER_HOUR, AIR_SAMPLE) {
        Fetched::Ready(v) => Some(v),
        state => {
            parts::waiting(c, icon::CLOUD, &place.name, &state);
            None
        }
    }
}

fn air(c: &mut Canvas, cx: &mut Cx) {
    let Some(data) = air_data(c, cx) else { return };
    let get = |key: &str| data["current"][key].as_f64().unwrap_or(0.0) as f32;
    let aqi = get("european_aqi");
    let (name, color) = match aqi as u32 {
        0..=20 => ("Good", 0x4ade80),
        21..=40 => ("Fair", 0xa3e635),
        41..=60 => ("Moderate", 0xfacc15),
        61..=80 => ("Poor", 0xfb923c),
        81..=100 => ("Very poor", 0xf87171),
        _ => ("Extremely poor", 0xc084fc),
    };
    let color = Color::hex(color);
    let value = format!("{aqi:.0}");
    if c.w < 200.0 {
        let g = Gauge {
            glyph: icon::CLOUD,
            title: "Air quality",
            fraction: aqi / 100.0,
            value: &value,
            note: name,
            color,
        };
        return gauge(c, g);
    }
    let mut r = header(c, icon::CLOUD, "Air quality");
    let mut side = r.cut_left(118.0);
    c.text(name, side.cut_bottom(24.0), t(15.0).semibold().color(color).fit());
    c.text(&value, side, t(56.0).semibold().fit());
    // Limits are where each pollutant turns "poor" on the European index.
    let rows = [
        ("PM2.5", "pm2_5", 25.0),
        ("PM10", "pm10", 50.0),
        ("NO₂", "nitrogen_dioxide", 120.0),
        ("O₃", "ozone", 130.0),
    ];
    for (i, (label, key, limit)) in rows.into_iter().enumerate() {
        let mut row = r.row(i, 4, 0.0);
        c.text(label, row.cut_left(46.0), t(12.0).dim());
        c.text(&format!("{:.0}", get(key)), row.cut_right(32.0), t(12.0).semibold().right());
        c.bar(row.center(row.w, 6.0), get(key) / limit, color);
    }
}

fn pollen(c: &mut Canvas, cx: &mut Cx) {
    let Some(data) = air_data(c, cx) else { return };
    let get = |key: &str| data["current"][key].as_f64().map(|v| v as f32);
    if get("grass_pollen").is_none() {
        return parts::hint(c, icon::CLOUD, "Pollen", "Pollen data only covers Europe.", None);
    }
    let trees = get("birch_pollen").unwrap_or(0.0).max(get("alder_pollen").unwrap_or(0.0));
    let weeds = get("ragweed_pollen").unwrap_or(0.0).max(get("mugwort_pollen").unwrap_or(0.0));
    let r = header(c, icon::CLOUD, "Pollen (grains/m³)");
    for (i, (name, v)) in [("Grass", get("grass_pollen").unwrap_or(0.0)), ("Trees", trees), ("Weeds", weeds)]
        .into_iter()
        .enumerate()
    {
        let (level, color) = match v {
            v if v < 10.0 => ("Low", c.th.good),
            v if v < 50.0 => ("Medium", c.th.warn),
            _ => ("High", c.th.bad),
        };
        parts::meter(c, r.row(i, 3, 0.0), name, level, v / 100.0, color);
    }
}
