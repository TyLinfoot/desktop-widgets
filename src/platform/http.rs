//! HTTPS GET through WinHTTP, which uses the system's proxy and certificate settings.
//! No cookies are kept and nothing identifying is sent.

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

const MAX_BODY: usize = 4 * 1024 * 1024;

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn session() -> Option<*mut core::ffi::c_void> {
    static SESSION: OnceLock<usize> = OnceLock::new();
    let raw = *SESSION.get_or_init(|| unsafe {
        let agent = HSTRING::from(concat!("DesktopWidgets/", env!("CARGO_PKG_VERSION")));
        let s = WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0);
        if !s.is_null() {
            let _ = WinHttpSetTimeouts(s, 8000, 8000, 8000, 12_000);
            let gzip = WINHTTP_DECOMPRESSION_FLAG_GZIP.to_ne_bytes();
            let _ = WinHttpSetOption(Some(s), WINHTTP_OPTION_DECOMPRESSION, Some(&gzip));
        }
        s as usize
    });
    (raw != 0).then_some(raw as *mut _)
}

/// Splits `https://host/path` and rejects anything that is not HTTPS.
fn split(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    (!host.is_empty() && !host.contains(['@', ':'])).then_some((host, path))
}

/// Sends a request and returns the status code and body.
fn request(url: &str) -> Option<(u32, Vec<u8>)> {
    let (host, path) = split(url)?;
    let path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
    unsafe {
        let connection =
            Handle::new(WinHttpConnect(session()?, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            std::ptr::null::<PCWSTR>(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let features = (WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).to_ne_bytes();
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&features)).ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .ok()?;
        let mut body = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read).ok()?;
            if read == 0 {
                return Some((status, body));
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > MAX_BODY {
                return None;
            }
        }
    }
}

pub fn get_text(url: &str) -> Option<String> {
    // A dropped connection is common just after waking or signing in, so try once more.
    let (status, body) = request(url).or_else(|| {
        std::thread::sleep(Duration::from_secs(1));
        request(url)
    })?;
    (200..300).contains(&status).then(|| String::from_utf8_lossy(&body).into_owned())
}

pub fn get_json(url: &str) -> Option<Value> {
    serde_json::from_str(&get_text(url)?).ok()
}

/// The status code alone, for the site monitor.
pub fn status(url: &str) -> Option<u32> {
    request(url).map(|r| r.0)
}

/// Percent-encodes a query value.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_urls_are_accepted() {
        assert_eq!(split("https://a.b/c?d"), Some(("a.b", "/c?d")));
        assert_eq!(split("https://a.b"), Some(("a.b", "")));
        assert_eq!(split("http://a.b/"), None);
        assert_eq!(split("https://user:pw@a.b/"), None);
        assert_eq!(split("file:///c:/x"), None);
    }

    /// Needs the internet, so it only runs with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn fetches_compressed_json() {
        let v = get_json("https://geocoding-api.open-meteo.com/v1/search?count=1&name=London").unwrap();
        assert_eq!(v["results"][0]["country_code"], "GB");
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(encode("São Paulo&x"), "S%C3%A3o%20Paulo%26x");
    }
}
