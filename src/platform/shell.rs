//! Files, registry, clipboard and other everyday Windows chores. Nothing here needs admin rights.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use windows::Win32::Foundation::{HANDLE, HWND, POINT};
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Gdi::{CLR_INVALID, GetDC, GetPixel, ReleaseDC};
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

/// Opens a file, folder, app or web address with its default program.
pub fn open(target: &str) {
    if target.trim().is_empty() {
        return;
    }
    let target = HSTRING::from(target.trim());
    unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
}

/// Opens a web address. Anything else is ignored, so data from the network cannot start programs.
pub fn open_url(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        open(url);
    }
}

pub fn known_folder(name: &str) -> Option<PathBuf> {
    let id = match name {
        "Desktop" => &FOLDERID_Desktop,
        "Documents" => &FOLDERID_Documents,
        "Downloads" => &FOLDERID_Downloads,
        "Music" => &FOLDERID_Music,
        "Pictures" => &FOLDERID_Pictures,
        "Videos" => &FOLDERID_Videos,
        _ => return None,
    };
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        path.map(PathBuf::from)
    }
}

/// Shows the Windows file or folder picker.
pub fn pick(owner: HWND, folder: bool) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if folder {
            dialog.SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS).ok()?;
        }
        dialog.Show(Some(owner)).ok()?;
        let raw = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        path
    }
}

/// Puts text on the clipboard. The app never reads the clipboard, since it may hold a password.
pub fn copy(text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), GlobalLock(memory).cast(), wide.len());
            let _ = GlobalUnlock(memory);
            let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0)));
        }
        let _ = CloseClipboard();
    }
}

/// `{"items", "bytes"}` across all drives. Can be slow; run it as a job.
pub fn recycle_bin() -> Option<Value> {
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut info) }.ok()?;
    // Copied out first because the struct is packed on 32-bit Windows.
    let (items, bytes) = (info.i64NumItems, info.i64Size);
    Some(json!({"items": items, "bytes": bytes}))
}

/// Empties the recycle bin after Windows asks for confirmation.
pub fn empty_recycle_bin() {
    let _ = unsafe { SHEmptyRecycleBinW(None, None, 0) };
}

pub fn lock() {
    let _ = unsafe { LockWorkStation() };
}

pub fn sleep() {
    unsafe { SetSuspendState(false, false, false) };
}

/// The colour under the mouse pointer.
pub fn color_at_cursor() -> Option<u32> {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p).ok()?;
        let dc = GetDC(None);
        let c = GetPixel(dc, p.x, p.y).0;
        ReleaseDC(None, dc);
        (c != CLR_INVALID).then_some((c & 0xff) << 16 | (c & 0xff00) | c >> 16)
    }
}

/// Whether a lock key such as Caps Lock is on.
pub fn key_on(vk: u16) -> bool {
    unsafe { GetKeyState(vk as i32) & 1 != 0 }
}

fn read_string(root: HKEY, path: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buffer = [0u16; 512];
    let mut size = size_of_val(&buffer) as u32;
    unsafe {
        RegGetValueW(
            root,
            path,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
}

pub fn read_machine_string(path: PCWSTR, name: PCWSTR) -> Option<String> {
    read_string(HKEY_LOCAL_MACHINE, path, name)
}

fn read_user_dword(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    Some(value)
}

/// Whether Windows is set to dark mode.
pub fn dark_mode() -> bool {
    let path = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    read_user_dword(path, w!("AppsUseLightTheme")) == Some(0)
}

/// The user's Windows accent colour as 0xRRGGBB.
pub fn system_accent() -> Option<u32> {
    let c = read_user_dword(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor"))?;
    Some((c & 0xff) << 16 | (c & 0xff00) | (c >> 16) & 0xff)
}

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_NAME: PCWSTR = w!("DesktopWidgets");

fn run_command() -> Option<String> {
    Some(format!("\"{}\" --background", std::env::current_exe().ok()?.display()))
}

pub fn autostart() -> bool {
    read_string(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME).is_some_and(|v| Some(v) == run_command())
}

/// Starts the app at sign-in, through the per-user Run key.
pub fn set_autostart(on: bool) {
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        } else if let Some(command) = run_command() {
            let wide: Vec<u16> = command.encode_utf16().chain([0]).collect();
            let size = (wide.len() * 2) as u32;
            let data = Some(wide.as_ptr().cast());
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, data, size);
        }
    }
}

fn locale_number(kind: u32) -> Option<u32> {
    let mut buffer = [0u16; 8];
    let len = unsafe { GetLocaleInfoEx(None, kind, Some(&mut buffer)) };
    String::from_utf16_lossy(&buffer[..(len as usize).checked_sub(1)?]).parse().ok()
}

pub fn locale_is_24h() -> bool {
    locale_number(LOCALE_ITIME) != Some(0)
}

pub fn locale_is_metric() -> bool {
    locale_number(LOCALE_IMEASURE) != Some(1)
}

/// Whether weeks start on Sunday in the user's region.
pub fn locale_sunday_first() -> bool {
    locale_number(LOCALE_IFIRSTDAYOFWEEK) == Some(6)
}

/// Pictures directly inside `folder`, sorted by name.
pub fn pictures_in(folder: &Path) -> Vec<PathBuf> {
    const KINDS: [&str; 6] = ["jpg", "jpeg", "png", "bmp", "gif", "webp"];
    let is_picture = |p: &PathBuf| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|e| KINDS.contains(&e.to_lowercase().as_str()))
    };
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<_> = entries.map(|e| e.path()).filter(is_picture).collect();
    files.sort();
    files
}
