//! Sound and pictures.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::parts::{body, header, hint, ready};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::jobs::Fetched;
use crate::options::{choice, file, folder, toggle};
use crate::platform::audio::{self, Device, Meter};
use crate::platform::{lyrics as lrclib, media, shell};
use crate::time::hms;

const PREVIOUS: u32 = 1;
const PLAY: u32 = 2;
const NEXT: u32 = 3;
const LEVEL: u32 = 4;
const MUTE: u32 = 5;
const OPEN: u32 = 6;
const LYRICS: u32 = 7;
const CHOOSE: u32 = 8;

const TRACK_SAMPLE: &str = r#"{"title": "Twinkle, Twinkle, Little Star", "artist": "Traditional", "playing": true,
    "position": 12500, "duration": 91000}"#;
/// Jane Taylor, 1806.
const LYRICS_SAMPLE: &str = r#"{"synced": [[0, "Twinkle, twinkle, little star,"], [6000, "How I wonder what you are!"],
    [12000, "Up above the world so high,"], [18000, "Like a diamond in the sky."],
    [24000, "When the blazing sun is gone,"], [30000, "When he nothing shines upon,"],
    [36000, "Then you show your little light,"], [42000, "Twinkle, twinkle, all the night."]]}"#;

pub const KINDS: &[Kind] = &[
    Kind::new(
        "now-playing",
        "Now playing",
        "The current track with controls and lyrics.",
        &[Wide, Large, Strip, Small, Tall],
        now_playing,
    )
    .opts(&[toggle("lyrics", "Show lyrics (looked up on lrclib.net)", false)])
    .on(media_event),
    Kind::new("lyrics", "Lyrics", "The words to whatever is playing, in time.", &[Large, Wide, Tall], lyrics)
        .on(media_event),
    Kind::new("media-keys", "Media buttons", "Previous, play and next.", &[Strip, Small, Mini], media_keys)
        .on(media_event),
    Kind::new(
        "volume",
        "Volume",
        "Drag to set the volume; click the speaker to mute.",
        &[Strip, Wide],
        volume,
    )
    .every(Second)
    .on(volume_event),
    Kind::new(
        "microphone",
        "Microphone",
        "See and change whether you are muted.",
        &[Small, Mini],
        microphone,
    )
    .every(Second)
    .on(microphone_event),
    Kind::new(
        "visualiser",
        "Sound visualiser",
        "Bars that move with whatever is playing.",
        &[Wide, Strip, Small],
        visualiser,
    ),
    Kind::new("photo", "Photo frame", "One picture from your PC.", &[Large, Wide, Small, Tall], photo)
        .opts(&[file("file", "Picture")])
        .on(photo_event),
    Kind::new(
        "slideshow",
        "Slideshow",
        "Pictures from a folder, one after another.",
        &[Large, Wide, Tall],
        slideshow,
    )
    .every(Minute)
    .opts(&[
        folder("folder", "Folder (your Pictures if empty)"),
        choice("pace", "Change every", &["10 minutes", "1 minute", "1 hour"]),
    ])
    .on(slideshow_event),
];

/// What is playing, with the position brought up to this moment.
struct Track {
    title: String,
    artist: String,
    playing: bool,
    position: i64,
    duration: i64,
}

impl Track {
    /// `None` when nothing is playing.
    fn read(cx: &Cx, data: &Value) -> Option<Self> {
        let text = |key: &str| data[key].as_str().unwrap_or("").trim().to_owned();
        let ms = |key: &str| data[key].as_i64().unwrap_or(0);
        let playing = data["playing"] == true;
        let since = if playing && !cx.preview { cx.epoch_ms() - ms("at") } else { 0 };
        let title = text("title");
        (!title.is_empty()).then(|| Self {
            title,
            artist: text("artist"),
            playing,
            position: ms("position") + since,
            duration: ms("duration"),
        })
    }
}

fn now_playing(c: &mut Canvas, cx: &mut Cx) {
    let data = ready!(c, icon::MUSIC, "Now playing", cx.job("media", 2, TRACK_SAMPLE, media::now_playing));
    let track = Track::read(cx, &data);
    let playing = track.as_ref().is_some_and(|t| t.playing);
    let words = cx.opt_on("lyrics");
    let mut r = body(c);
    let (small, short) = (c.w < 200.0, c.h < 100.0);
    let mut buttons = if short { r.cut_right(116.0) } else { r.cut_bottom(36.0) };
    if !short && !small {
        c.chip(&mut buttons, "Lyrics", words, LYRICS);
        buttons = buttons.cut_left(150.0);
    }
    controls(c, buttons, playing);
    let Some(track) = track else {
        return c.text("Nothing playing", r, t(16.0).semibold().dim().fit());
    };
    if !short {
        r.cut_bottom(8.0);
        if track.duration > 0 && !small {
            let mut line = r.cut_bottom(16.0);
            c.text(&hms(track.position / 1000), line.cut_left(44.0), t(11.0).dim());
            c.text(&hms(track.duration / 1000), line.cut_right(44.0), t(11.0).dim().right());
            c.bar(line.center(line.w, 5.0), track.position as f32 / track.duration as f32, c.th.accent);
            if track.playing {
                cx.wake_next_second();
            }
        }
    }
    if words && !short {
        // The name moves up to make room.
        c.text(&track.title, r.cut_top(20.0), t(14.0).semibold());
        if r.h > 70.0 {
            c.text(&track.artist, r.cut_top(17.0), t(12.0).dim());
        }
        r.cut_top(4.0);
        return draw_lyrics(c, cx, r, &track);
    }
    let text = r.center(r.w, if c.h > 200.0 { 60.0 } else { 44.0 });
    let size = if c.h > 200.0 { 20.0 } else { 16.0 };
    c.text(&track.title, text.row(0, 2, 0.0), t(size).semibold());
    c.text(&track.artist, text.row(1, 2, 0.0), t(size - 3.0).dim());
}

fn lyrics(c: &mut Canvas, cx: &mut Cx) {
    let data = ready!(c, icon::MUSIC, "Lyrics", cx.job("media", 2, TRACK_SAMPLE, media::now_playing));
    let Some(track) = Track::read(cx, &data) else {
        return hint(c, icon::MUSIC, "Lyrics", "Play something and the words appear here.", None);
    };
    let r = header(c, icon::MUSIC, &format!("{} · {}", track.title, track.artist));
    draw_lyrics(c, cx, r, &track);
}

/// Lines scrolled away from the current one with the wheel.
#[derive(Default)]
struct Scrolled(i32);

fn draw_lyrics(c: &mut Canvas, cx: &mut Cx, r: Rect, track: &Track) {
    const ROW: f32 = 27.0;
    let (title, artist, seconds) = (track.title.clone(), track.artist.clone(), track.duration / 1000);
    let key = format!("lyrics/{title}/{artist}");
    let fetched = cx.job(&key, 24 * 3600, LYRICS_SAMPLE, move || lrclib::fetch(&title, &artist, seconds));
    let note = |c: &mut Canvas, text| c.text(text, r, t(13.0).dim().center().wrap());
    let data = match fetched {
        Fetched::Ready(v) => v,
        Fetched::Loading => return note(c, "Finding the lyrics…"),
        Fetched::Failed => return note(c, "Could not reach the lyrics service"),
    };
    if data["instrumental"] == true {
        return note(c, "Instrumental");
    }
    let timed = data["synced"].as_array();
    let Some(lines) = timed.or(data["plain"].as_array()).filter(|l| !l.is_empty()) else {
        return note(c, "No lyrics found for this one");
    };
    let start = |i: usize| lines[i][0].as_i64().unwrap_or(0);
    let current = match timed {
        Some(_) => {
            let next = lines.partition_point(|l| l[0].as_i64().unwrap_or(0) <= track.position);
            if next < lines.len() && track.playing {
                cx.wake_in((start(next) - track.position).clamp(20, 60_000) as u32);
            }
            next as i32 - 1
        }
        // Without times, moving steadily through the song is the best guess.
        None => (lines.len() as i64 * track.position / track.duration.max(1)) as i32,
    };
    let rows = ((r.h / ROW) as i32).max(1);
    let scrolled = &mut cx.mem.of::<Scrolled>().0;
    let top = (current - (rows - 1) / 2 + *scrolled).clamp(0, (lines.len() as i32 - rows).max(0));
    // Forget wheel turns past either end.
    *scrolled = (*scrolled).clamp(-(lines.len() as i32), lines.len() as i32);
    for k in 0..rows.min(lines.len() as i32 - top) {
        let i = top + k;
        let line = &lines[i as usize];
        let words = if timed.is_some() { &line[1] } else { line }.as_str().unwrap_or("");
        let words = if words.is_empty() && timed.is_some() { "♪" } else { words };
        let row = r.row(k as usize, rows as usize, 0.0);
        let style = match i == current && timed.is_some() {
            true => t(17.0).semibold().accent(),
            false => t(14.0).dim(),
        };
        c.text(words, row, style.fit());
    }
}

fn controls(c: &mut Canvas, r: Rect, playing: bool) {
    let middle = if playing { icon::PAUSE } else { icon::PLAY };
    for (i, (glyph, id)) in
        [(icon::PREVIOUS, PREVIOUS), (middle, PLAY), (icon::NEXT, NEXT)].into_iter().enumerate()
    {
        let cell = r.col(i, 3, 6.0);
        c.icon_button(cell.center(cell.w, cell.h.min(44.0)), glyph, id);
    }
}

fn media_keys(c: &mut Canvas, _: &mut Cx) {
    let r = body(c);
    controls(c, r.center(r.w, r.h.min(46.0)), false);
}

fn media_event(cx: &mut Cx, event: Event) {
    let id = match event {
        Event::Click { id, .. } => id,
        Event::Scroll(n) => {
            cx.mem.of::<Scrolled>().0 += n;
            return;
        }
        _ => return,
    };
    if id == LYRICS {
        cx.mem.of::<Scrolled>().0 = 0;
        let on = cx.opt_on("lyrics");
        return cx.set("lyrics", !on);
    }
    cx.act(|| {
        media::press(match id {
            PREVIOUS => media::Key::Previous,
            NEXT => media::Key::Next,
            _ => media::Key::PlayPause,
        });
        // Players take a moment to react.
        crate::jobs::refresh("media", std::time::Duration::from_millis(350));
    });
}

fn volume(c: &mut Canvas, cx: &mut Cx) {
    let state = if cx.preview { Some((0.64, false)) } else { audio::volume(Device::Speakers) };
    let Some((level, muted)) = state else {
        return hint(c, icon::VOLUME, "Volume", "No speakers found.", None);
    };
    let mut r = header(c, icon::VOLUME, "Volume");
    r = r.center(r.w, 40.0);
    let button = r.cut_left(40.0);
    c.icon_button(button, if muted { icon::MUTE } else { icon::VOLUME }, MUTE);
    r.cut_left(12.0);
    c.text(&format!("{:.0}", level * 100.0), r.cut_right(38.0), t(17.0).semibold().right());
    c.slider(r, if muted { 0.0 } else { level }, LEVEL);
}

fn volume_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: LEVEL, at, .. } => cx.act(|| {
            audio::set_volume(Device::Speakers, at.0);
            if audio::volume(Device::Speakers).is_some_and(|v| v.1) {
                audio::toggle_mute(Device::Speakers);
            }
        }),
        Event::Click { id: MUTE, .. } => cx.act(|| audio::toggle_mute(Device::Speakers)),
        Event::Scroll(n) => cx.act(|| {
            if let Some((v, _)) = audio::volume(Device::Speakers) {
                audio::set_volume(Device::Speakers, v - n as f32 * 0.02);
            }
        }),
        _ => {}
    }
}

fn microphone(c: &mut Canvas, cx: &mut Cx) {
    let state = if cx.preview { Some((0.8, false)) } else { audio::volume(Device::Microphone) };
    let Some((_, muted)) = state else {
        return hint(c, icon::MIC, "Microphone", "No microphone found.", None);
    };
    let (color, text) = if muted { (c.th.bad, "Muted") } else { (c.th.good, "Live") };
    let mut r = body(c);
    let label = if c.h < 100.0 { r.cut_right(r.w - 60.0) } else { r.cut_bottom(24.0) };
    let disc = r.square().inset(if c.h < 100.0 { 0.0 } else { 6.0 });
    c.circle(disc.cx(), disc.cy(), disc.w / 2.0, color.alpha(0.2));
    c.icon(icon::MIC, disc, disc.w * 0.42, color);
    if muted {
        let d = disc.inset(disc.w * 0.3);
        c.line((d.x, d.y), (d.right(), d.bottom()), color, 3.0);
    }
    c.text(text, label, t(16.0).semibold().center());
    c.hit(c.bounds(), MUTE);
}

fn microphone_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        cx.act(|| audio::toggle_mute(Device::Microphone));
    }
}

const BARS: usize = 32;

#[derive(Default)]
struct Sound {
    meter: Option<Meter>,
    /// Frames until looking for the speakers again, in case they changed.
    recheck: u32,
    bars: [f32; BARS],
}

fn visualiser(c: &mut Canvas, cx: &mut Cx) {
    let preview = cx.preview;
    let s = cx.mem.of::<Sound>();
    if preview {
        s.bars = std::array::from_fn(|i| 0.25 + 0.6 * ((i * i) as f32 * 0.37).sin().abs());
    } else {
        if s.recheck == 0 {
            s.meter = Meter::new();
            s.recheck = 40;
        }
        s.recheck -= 1;
        let peak = s.meter.as_ref().map_or(0.0, Meter::peak);
        s.bars.rotate_left(1);
        s.bars[BARS - 1] = peak.sqrt();
    }
    let bars = s.bars;
    // Silence needs only an occasional look.
    let quiet = bars.iter().all(|b| *b < 0.01);
    cx.wake_in(if quiet { 500 } else { 66 });
    let r = body(c);
    // Half as many on narrow cards, so that they stay thick enough to see.
    let n = if c.w > 200.0 { BARS } else { BARS / 2 };
    for (i, v) in bars[BARS - n..].iter().enumerate() {
        let cell = r.col(i, n, 3.0);
        let bar = cell.center(cell.w, (r.h * v).max(3.0));
        c.fill(bar, 2.0, c.th.accent.alpha(0.35 + 0.65 * i as f32 / n as f32));
    }
}

fn photo(c: &mut Canvas, cx: &mut Cx) {
    let path = cx.opt("file").to_owned();
    if path.is_empty() {
        return hint(c, icon::PICTURE, "Photo frame", "Click to choose a picture.", Some(CHOOSE));
    }
    let all = c.bounds();
    if c.image(&path, all, 16.0) {
        c.hit(all, OPEN);
    } else {
        hint(
            c,
            icon::PICTURE,
            "Photo frame",
            "That picture could not be opened. Click to choose another.",
            Some(CHOOSE),
        );
    }
}

fn photo_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: CHOOSE, .. } => cx.pick("file", false),
        Event::Click { .. } => cx.act(|| shell::open(cx.opt("file"))),
        _ => {}
    }
}

#[derive(Default)]
struct Slides {
    folder: PathBuf,
    files: Vec<PathBuf>,
    skip: usize,
}

fn slideshow(c: &mut Canvas, cx: &mut Cx) {
    if cx.preview {
        return hint(c, icon::PICTURE, "Slideshow", "Your pictures appear here.", None);
    }
    let chosen = match cx.opt("folder") {
        "" => shell::known_folder("Pictures").unwrap_or_default(),
        folder => Path::new(folder).to_owned(),
    };
    let minutes = match cx.opt("pace") {
        "1 minute" => 1,
        "1 hour" => 60,
        _ => 10,
    };
    let turn = (cx.epoch_ms() / 60_000 / minutes) as usize;
    let slides = cx.mem.of::<Slides>();
    if slides.folder != chosen || slides.files.is_empty() {
        slides.files = shell::pictures_in(&chosen);
        slides.folder = chosen;
    }
    if slides.files.is_empty() {
        return hint(
            c,
            icon::PICTURE,
            "Slideshow",
            "No pictures there. Click to choose a folder.",
            Some(CHOOSE),
        );
    }
    let path = slides.files[(turn + slides.skip) % slides.files.len()].clone();
    let all = c.bounds();
    if !c.image(&path.to_string_lossy(), all, 16.0) {
        hint(c, icon::PICTURE, "Slideshow", "This picture could not be opened.", None);
    }
    c.hit(all, NEXT);
}

fn slideshow_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: CHOOSE, .. } => cx.pick("folder", true),
        Event::Click { .. } if cx.mem.of::<Slides>().files.len() == 1 => cx.flash("Only one picture there"),
        Event::Click { .. } => cx.mem.of::<Slides>().skip += 1,
        _ => {}
    }
}
