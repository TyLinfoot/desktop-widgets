//! Slow work (network, disk scans) runs here so the interface never waits.
//!
//! Results are cached by key and shared: ten weather widgets make one request. Worker threads
//! start on demand and exit when idle, so an all-offline desktop has none.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

const MAX_WORKERS: usize = 3;
const IDLE: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(60);
/// Results nobody has asked for in this long are dropped.
const FORGET: Duration = Duration::from_secs(3 * 3600);

type Work = Box<dyn FnOnce() -> Option<Value> + Send>;

/// The state of a cached result.
#[derive(Clone, Debug)]
pub enum Fetched {
    Ready(Arc<Value>),
    Loading,
    Failed,
}

#[derive(Default)]
struct Entry {
    value: Option<Arc<Value>>,
    /// When the last attempt finished, and whether it worked.
    finished: Option<(Instant, bool)>,
    running: bool,
    used: Option<Instant>,
}

#[derive(Default)]
struct Shared {
    cache: HashMap<String, Entry>,
    queue: VecDeque<(String, Work)>,
    workers: usize,
    idle: usize,
}

static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(Mutex::default);
static WAKE: Condvar = Condvar::new();
static ON_DONE: Mutex<Option<fn(String)>> = Mutex::new(None);

/// Sets the function told about each finished key. It is called from worker threads.
pub fn on_done(f: fn(String)) {
    *ON_DONE.lock().unwrap() = Some(f);
}

/// Returns the cached result for `key`, starting `work` if it is missing or older than `max_age`.
/// An old result is still returned while a new one loads or if refreshing fails.
pub fn get(key: &str, max_age: Duration, work: impl FnOnce() -> Option<Value> + Send + 'static) -> Fetched {
    let mut shared = SHARED.lock().unwrap();
    let now = Instant::now();
    if !shared.cache.contains_key(key) {
        shared.cache.retain(|_, e| e.running || e.used.is_none_or(|u| now - u < FORGET));
    }
    let entry = shared.cache.entry(key.to_owned()).or_default();
    entry.used = Some(now);
    let due = match entry.finished {
        None => true,
        Some((at, true)) => now - at >= max_age,
        Some((at, false)) => now - at >= RETRY.min(max_age),
    };
    let state = match (&entry.value, entry.finished) {
        (Some(v), _) => Fetched::Ready(v.clone()),
        (None, Some((_, false))) => Fetched::Failed,
        _ => Fetched::Loading,
    };
    if due && !entry.running {
        entry.running = true;
        shared.queue.push_back((key.to_owned(), Box::new(work)));
        if shared.idle == 0 && shared.workers < MAX_WORKERS {
            shared.workers += 1;
            std::thread::spawn(worker);
        } else {
            WAKE.notify_one();
        }
    }
    state
}

/// Marks a result as out of date and has the widgets showing it ask again, after `delay`.
/// The old result stays visible until the new one arrives.
pub fn refresh(key: &str, delay: Duration) {
    let key = key.to_owned();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        if let Some(entry) = SHARED.lock().unwrap().cache.get_mut(&key) {
            entry.finished = None;
        }
        let notify = *ON_DONE.lock().unwrap();
        if let Some(f) = notify {
            f(key);
        }
    });
}

fn worker() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut shared = SHARED.lock().unwrap();
    loop {
        if let Some((key, work)) = shared.queue.pop_front() {
            drop(shared);
            let result = work();
            shared = SHARED.lock().unwrap();
            let entry = shared.cache.entry(key.clone()).or_default();
            entry.running = false;
            entry.finished = Some((Instant::now(), result.is_some()));
            if let Some(v) = result {
                entry.value = Some(Arc::new(v));
            }
            drop(shared);
            let notify = *ON_DONE.lock().unwrap();
            if let Some(f) = notify {
                f(key);
            }
            shared = SHARED.lock().unwrap();
            continue;
        }
        shared.idle += 1;
        let (guard, timeout) = WAKE.wait_timeout(shared, IDLE).unwrap();
        shared = guard;
        shared.idle -= 1;
        if timeout.timed_out() && shared.queue.is_empty() {
            shared.workers -= 1;
            break;
        }
    }
    drop(shared);
    unsafe { CoUninitialize() };
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wait(key: &str) -> Fetched {
        for _ in 0..200 {
            match get(key, Duration::from_secs(60), || None) {
                Fetched::Loading => std::thread::sleep(Duration::from_millis(5)),
                done => return done,
            }
        }
        panic!("job never finished");
    }

    #[test]
    fn caches_results_and_failures() {
        assert!(matches!(get("ok", Duration::from_secs(60), || Some(json!(1))), Fetched::Loading));
        assert!(matches!(wait("ok"), Fetched::Ready(v) if *v == 1));
        get("bad", Duration::from_secs(60), || None);
        assert!(matches!(wait("bad"), Fetched::Failed));
    }
}
