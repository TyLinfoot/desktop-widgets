//! The notification-area icon, which also shows notifications.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{HICON, LoadIconW, WM_APP};
use windows::core::PCWSTR;

/// Sent to the owner window for clicks on the icon.
pub const WM_TRAY: u32 = WM_APP + 1;

pub struct Tray {
    data: NOTIFYICONDATAW,
}

pub fn app_icon() -> HICON {
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        LoadIconW(Some(module.into()), PCWSTR(1 as _)).unwrap_or_default()
    }
}

fn write<const N: usize>(field: &mut [u16; N], text: &str) {
    let mut wide: Vec<u16> = text.encode_utf16().take(N - 1).collect();
    wide.resize(N, 0);
    field.copy_from_slice(&wide);
}

impl Tray {
    pub fn new(owner: HWND) -> Self {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: owner,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: app_icon(),
            ..Default::default()
        };
        write(&mut data.szTip, "Desktop Widgets");
        let tray = Self { data };
        tray.show();
        tray
    }

    /// Adds the icon. Needed again whenever Explorer restarts.
    pub fn show(&self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data) };
    }

    pub fn notify(&self, title: &str, body: &str) {
        let mut data = self.data;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME;
        write(&mut data.szInfoTitle, title);
        write(&mut data.szInfo, body);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data) };
    }
}
