//! Lyrics from LRCLIB (lrclib.net), a free and open database that needs no account.
//! Only the title, artist and length of the track are sent, and only while lyrics are on show.

use serde_json::{Value, json};

use super::http::{encode, get_json};

/// Notes that players and video sites add to titles, which would spoil a search.
const NOISE: [&str; 12] = [
    "official", "video", "audio", "lyric", "visuali", "remaster", "hd", "4k", "live", "feat", "ft.",
    "explicit",
];

/// Removes bracketed notes such as "(Official Video)" but keeps ones that belong to the name.
fn clean(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(start) = rest.find(['(', '[']) {
        let Some(len) = rest[start..].find([')', ']']) else { break };
        let note = rest[start..start + len].to_lowercase();
        out.push_str(&rest[..start]);
        if !NOISE.iter().any(|n| note.contains(n)) {
            out.push_str(&rest[start..=start + len]);
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    let out = out.split(" | ").next().unwrap_or("");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Works out artist and title. Videos often put both in the title, under a channel name.
fn identify(title: &str, artist: &str) -> (String, String) {
    let title = clean(title);
    let artist = artist.trim_end_matches(" - Topic").trim_end_matches("VEVO").trim();
    match title.split_once(" - ").or_else(|| title.split_once(" – ")) {
        Some((a, t)) => (a.trim().to_owned(), t.trim().to_owned()),
        None => (artist.to_owned(), title),
    }
}

/// Reads `[mm:ss.xx] words` lines as `[[ms, words]]`.
fn parse_synced(text: &str) -> Vec<Value> {
    let line = |l: &str| {
        let (time, words) = l.trim().strip_prefix('[')?.split_once(']')?;
        let (m, s) = time.split_once(':')?;
        let ms = m.parse::<f64>().ok()? * 60_000.0 + s.parse::<f64>().ok()? * 1000.0;
        Some(json!([ms as i64, words.trim()]))
    };
    text.lines().filter_map(line).collect()
}

/// Timed lines if there are any, otherwise plain ones.
fn read(entry: &Value) -> Option<Value> {
    let text = |key: &str| entry[key].as_str().filter(|s| !s.trim().is_empty());
    let synced = text("syncedLyrics").map(parse_synced).filter(|l| !l.is_empty());
    match (synced, text("plainLyrics")) {
        (Some(lines), _) => Some(json!({"synced": lines})),
        (None, Some(plain)) => Some(json!({"plain": plain.lines().map(str::trim).collect::<Vec<_>>()})),
        _ if entry["instrumental"] == true => Some(json!({"instrumental": true})),
        _ => None,
    }
}

/// `{"synced": [[ms, line]]}`, `{"plain": [line]}`, `{"instrumental": true}`, or `{}` if unknown.
pub fn fetch(title: &str, artist: &str, seconds: i64) -> Option<Value> {
    let (artist, title) = identify(title, artist);
    let url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        encode(&title),
        encode(&artist)
    );
    Some(choose(&get_json(&url)?, seconds).unwrap_or(json!({})))
}

/// Prefers timed lyrics, then the version closest in length to what is playing.
fn choose(results: &Value, seconds: i64) -> Option<Value> {
    let distance = |e: &Value| match e["duration"].as_f64() {
        Some(d) if seconds > 0 => (d - seconds as f64).abs() as i64,
        _ => 0,
    };
    let mut entries: Vec<&Value> = results.as_array()?.iter().collect();
    // Timings from a version of a different length would drift, so those rank last.
    entries.sort_by_key(|e| (distance(e) > 8, !e["syncedLyrics"].is_string(), distance(e)));
    entries.into_iter().find_map(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_song_in_a_video_title() {
        let id = |t, a| identify(t, a);
        let pair = |a: &str, t: &str| (a.to_owned(), t.to_owned());
        assert_eq!(id("The Band - A Song (Official Video) [4K]", "TheBandVEVO"), pair("The Band", "A Song"));
        assert_eq!(id("A Song (Part Two)", "The Band - Topic"), pair("The Band", "A Song (Part Two)"));
        assert_eq!(id("A Song", "The Band"), pair("The Band", "A Song"));
        assert_eq!(id("Broken (bracket", "X"), pair("X", "Broken (bracket"));
    }

    /// Run with `cargo test -- --ignored`; needs the internet.
    #[test]
    #[ignore]
    fn finds_real_lyrics() {
        let found = fetch("Amazing Grace", "", 0).unwrap();
        assert!(found["synced"].is_array() || found["plain"].is_array(), "{found:.200}");
    }

    #[test]
    fn picks_timed_lyrics_of_the_right_length() {
        let results = json!([
            {"duration": 300.0, "syncedLyrics": "[00:01.00] wrong length"},
            {"duration": 200.0, "plainLyrics": "plain"},
            {"duration": 201.0, "syncedLyrics": "[00:12.50] first\n[01:02.00] second\nnot a line"},
        ]);
        let best = choose(&results, 200).unwrap();
        assert_eq!(best, json!({"synced": [[12_500, "first"], [62_000, "second"]]}));
        assert!(choose(&json!([]), 200).is_none());
    }
}
