//! AI usage limits, as recorded locally by the Claude and ChatGPT desktop apps.
//!
//! Exactly two sources are read, and both are plain usage logs:
//!
//! * Claude: `plan-usage-history.json` in the desktop app's data folder.
//! * ChatGPT / Codex: the `rate_limits` records in `~/.codex/sessions`.
//!
//! Tokens, cookies, credential files and private web APIs are never touched. Keep it that way:
//! anything added here must work without knowing who the user is. Neither file is a documented
//! interface, so parsing is defensive and a format change shows as "no data".

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::time::DateTime;

/// How much of the end of a session log to search.
const TAIL: u64 = 1024 * 1024;
const MAX_SESSIONS: usize = 60;

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

/// `{"at": ms, "windows": [{"minutes", "used", "resets"}], "history": [[ms, five_hour, weekly]]}`
pub fn claude() -> Option<Value> {
    const FILE: &str = "plan-usage-history.json";
    let mut files = vec![env_dir("APPDATA")?.join("Claude").join(FILE)];
    if let Ok(profiles) = fs::read_dir(env_dir("LOCALAPPDATA")?.join("Claude-Data")) {
        files.extend(profiles.flatten().map(|p| p.path().join(FILE)));
    }
    let newest = files.into_iter().filter_map(|f| Some((modified(&f)?, f))).max()?.1;
    parse_claude(&fs::read_to_string(newest).ok()?)
}

fn parse_claude(text: &str) -> Option<Value> {
    let file: Value = serde_json::from_str(text).ok()?;
    let samples = file["samples"].as_array()?;
    let last = samples.iter().max_by_key(|s| s["t"].as_i64())?;
    // Someone in several organisations gets the one they used last.
    let mut history: Vec<_> = samples
        .iter()
        .filter(|s| s["org"] == last["org"])
        .filter_map(|s| Some((s["t"].as_i64()?, s["u"]["fh"].as_f64(), s["u"]["sd"].as_f64())))
        .collect();
    history.sort_by_key(|s| s.0);
    let window = |minutes: i64, used: &Value| {
        used.as_f64().map(|u| json!({"minutes": minutes, "used": u, "resets": null}))
    };
    let windows: Vec<_> =
        [window(300, &last["u"]["fh"]), window(10_080, &last["u"]["sd"])].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| json!({"at": last["t"], "windows": windows, "history": history}))
}

/// Each log's last change and what was found in it.
type Seen = HashMap<PathBuf, (SystemTime, Option<Value>)>;

/// Same shape as [`claude`], with reset times and no history.
pub fn codex() -> Option<Value> {
    // Logs are append-only, so an unchanged file never needs reading twice.
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);
    let root = env_dir("CODEX_HOME").or_else(|| Some(env_dir("USERPROFILE")?.join(".codex")))?;
    let mut files = Vec::new();
    collect_logs(&root.join("sessions"), 3, &mut files);
    files.sort_by(|a, b| b.cmp(a));
    files.truncate(MAX_SESSIONS);
    let mut seen = SEEN.lock().unwrap();
    seen.retain(|path, _| files.iter().any(|f| f.1 == *path));
    files.into_iter().find_map(|(time, path)| match seen.get(&path) {
        Some((t, result)) if *t == time => result.clone(),
        _ => {
            let result = read_tail(&path).and_then(|text| parse_codex(&text));
            seen.insert(path, (time, result.clone()));
            result
        }
    })
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

/// Sessions are filed under `year/month/day`.
fn collect_logs(dir: &Path, depth: usize, out: &mut Vec<(SystemTime, PathBuf)>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect_logs(&path, depth - 1, out);
            }
        } else if path.extension().is_some_and(|e| e == "jsonl")
            && let Some(time) = modified(&path)
        {
            out.push((time, path));
        }
    }
}

fn read_tail(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_codex(text: &str) -> Option<Value> {
    text.lines().rev().filter(|l| l.contains("\"rate_limits\":{")).find_map(|line| {
        let event: Value = serde_json::from_str(line).ok()?;
        // Only the app's own usage event counts, not chat text that happens to quote one.
        if event["payload"]["type"] != "token_count" {
            return None;
        }
        let limits = &event["payload"]["rate_limits"];
        let windows: Vec<_> = ["primary", "secondary"]
            .iter()
            .filter_map(|k| {
                let w = &limits[k];
                Some(json!({
                    "minutes": w["window_minutes"].as_i64()?,
                    "used": w["used_percent"].as_f64()?,
                    "resets": w["resets_at"].as_i64(),
                }))
            })
            .collect();
        let at = DateTime::parse(event["timestamp"].as_str()?)?.epoch_ms();
        (!windows.is_empty()).then(|| json!({"at": at, "windows": windows}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claude_history_for_the_latest_org() {
        let v = parse_claude(
            r#"{"version":2,"samples":[
                {"t":1,"org":"a","u":{"fh":90,"sd":80}},
                {"t":2,"org":"b","u":{"fh":10,"sd":20}},
                {"t":3,"org":"b","u":{"fh":12,"sd":21}}]}"#,
        )
        .unwrap();
        assert_eq!(v["windows"][0]["used"], 12.0);
        assert_eq!(v["windows"][1]["minutes"], 10_080);
        assert_eq!(v["history"].as_array().unwrap().len(), 2);
        assert!(parse_claude("{}").is_none());
    }

    #[test]
    fn reads_the_last_codex_event_that_has_limits() {
        let event = |kind: &str, primary: &str| {
            format!(
                r#"{{"timestamp":"2026-12-29T10:00:00.000Z","payload":{{"type":"{kind}","rate_limits":{{"primary":{primary},"secondary":null}}}}}}"#
            )
        };
        let good = r#"{"used_percent":42.0,"window_minutes":300,"resets_at":1798485333}"#;
        let quoted = r#"{"used_percent":99.0,"window_minutes":300,"resets_at":1}"#;
        let log = [event("token_count", good), event("message", quoted), event("token_count", "null")];
        let v = parse_codex(&log.join("\n")).unwrap();
        assert_eq!(v["windows"], json!([{"minutes":300,"used":42.0,"resets":1798485333}]));
    }
}
