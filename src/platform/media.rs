//! What is playing, from the same source as the Windows media flyout.

use serde_json::{Value, json};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::time::epoch_ms;

/// `{"title", "artist", "playing", "position", "duration", "at"}`, or null when nothing is.
/// Times are in milliseconds, and `at` is when `position` was true. Run it as a job.
pub fn now_playing() -> Option<Value> {
    let manager = Manager::RequestAsync().ok()?.join().ok()?;
    let Ok(session) = manager.GetCurrentSession() else { return Some(Value::Null) };
    let read = || -> windows::core::Result<Value> {
        let info = session.TryGetMediaPropertiesAsync()?.join()?;
        let times = session.GetTimelineProperties()?;
        let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
        let ms = |t: windows::Foundation::TimeSpan| t.Duration / 10_000;
        // Players report their position rarely, so add the time since they last did.
        let reported = times.LastUpdatedTime()?.UniversalTime / 10_000 - MS_1601_TO_1970;
        let now = epoch_ms();
        let since = if playing && reported > 0 { (now - reported).max(0) } else { 0 };
        let duration = ms(times.EndTime()?);
        let position = ms(times.Position()?) + since;
        Ok(json!({
            "title": info.Title()?.to_string(),
            "artist": info.Artist()?.to_string(),
            "playing": playing,
            "position": if duration > 0 { position.min(duration) } else { position },
            "duration": duration,
            "at": now,
        }))
    };
    read().ok()
}

const MS_1601_TO_1970: i64 = 11_644_473_600_000;

#[derive(Clone, Copy)]
pub enum Key {
    PlayPause,
    Next,
    Previous,
}

/// Presses a media key, which works with every player.
pub fn press(key: Key) {
    let vk = match key {
        Key::PlayPause => VK_MEDIA_PLAY_PAUSE,
        Key::Next => VK_MEDIA_NEXT_TRACK,
        Key::Previous => VK_MEDIA_PREV_TRACK,
    };
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } },
    };
    let inputs = [input(KEYEVENTF_EXTENDEDKEY), input(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)];
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}
