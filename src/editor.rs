//! Typing. A real Windows edit box is placed over the widget, which brings text selection,
//! undo, input methods and accessibility for free.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_SETCUEBANNER, EM_SETMARGINS, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use crate::app::{self, Input, Target};
use crate::theme::Color;

pub struct Request {
    /// Pixels on screen.
    pub rect: RECT,
    pub text: String,
    pub hint: &'static str,
    pub multiline: bool,
    pub font_px: i32,
    pub ink: Color,
    pub paper: Color,
    pub target: Target,
    pub id: u32,
}

struct Open {
    popup: HWND,
    edit: HWND,
    font: HFONT,
    paper: HBRUSH,
    colors: (COLORREF, COLORREF),
    target: Target,
    id: u32,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static EDIT_PROC: Cell<WNDPROC> = const { Cell::new(None) };
}

fn colorref(c: Color) -> COLORREF {
    let rgb = c.to_hex();
    COLORREF((rgb & 0xff) << 16 | (rgb & 0xff00) | rgb >> 16)
}

/// Opens an edit box, finishing any that is already open.
pub fn open(r: Request) {
    close(true);
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW {
            lpfnWndProc: Some(popup_proc),
            hInstance: module.into(),
            lpszClassName: w!("DesktopWidgetsEditor"),
            hCursor: LoadCursorW(None, IDC_IBEAM).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class); // Fails harmlessly after the first time.
        let (w, h) = (r.rect.right - r.rect.left, r.rect.bottom - r.rect.top);
        let Ok(popup) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.lpszClassName,
            None,
            WS_POPUP,
            r.rect.left,
            r.rect.top,
            w,
            h,
            None,
            None,
            Some(module.into()),
            None,
        ) else {
            return;
        };
        let lines = if r.multiline { ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL } else { ES_AUTOHSCROLL };
        // A single-line box draws at its top, so centre it by making it only as tall as its text.
        let height = if r.multiline { h } else { (r.font_px * 3 / 2).min(h) };
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            &HSTRING::from(r.text.replace('\n', "\r\n")),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(lines as u32),
            0,
            (h - height) / 2,
            w,
            height,
            Some(popup),
            None,
            Some(module.into()),
            None,
        )
        .unwrap_or_default();
        let font = CreateFontW(
            -r.font_px,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let margins = (r.font_px / 3) as isize;
        let both = (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize;
        SendMessageW(edit, EM_SETMARGINS, Some(WPARAM(both)), Some(LPARAM(margins << 16 | margins)));
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(HSTRING::from(r.hint).as_ptr() as isize)),
        );
        let end = if r.multiline { r.text.len() as isize * 2 } else { 0 };
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(end as usize)), Some(LPARAM(-1)));
        let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        EDIT_PROC.set(std::mem::transmute::<isize, WNDPROC>(old));
        OPEN.set(Some(Open {
            popup,
            edit,
            font,
            paper: CreateSolidBrush(colorref(r.paper)),
            colors: (colorref(r.ink), colorref(r.paper)),
            target: r.target,
            id: r.id,
        }));
        let _ = ShowWindow(popup, SW_SHOW);
        let _ = SetForegroundWindow(popup);
        let _ = SetFocus(Some(edit));
    }
}

/// Types a character into the open edit box, replacing what is selected.
pub fn type_char(ch: char) {
    let edit = OPEN.with_borrow(|o| o.as_ref().map(|o| o.edit));
    for unit in edit.into_iter().flat_map(|_| ch.encode_utf16(&mut [0; 2]).to_vec()) {
        unsafe { SendMessageW(edit.unwrap(), WM_CHAR, Some(WPARAM(unit as usize)), Some(LPARAM(1))) };
    }
}

/// Closes the edit box, sending its text on if `keep`.
pub fn close(keep: bool) {
    finish(keep, false);
}

fn finish(keep: bool, enter: bool) {
    // Taking it first means the focus change caused by closing does not get here twice.
    let Some(open) = OPEN.take() else { return };
    if keep {
        app::dispatch(Input::Typed {
            target: open.target,
            id: open.id,
            text: read(open.edit),
            done: true,
            enter,
        });
    }
    unsafe {
        let _ = DestroyWindow(open.popup);
        let _ = DeleteObject(open.font.into());
        let _ = DeleteObject(open.paper.into());
    }
}

fn read(edit: HWND) -> String {
    unsafe {
        let mut buffer = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
        let len = GetWindowTextW(edit, &mut buffer) as usize;
        String::from_utf16_lossy(&buffer[..len]).replace("\r\n", "\n")
    }
}

extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let open = |f: &dyn Fn(&Open) -> LRESULT| OPEN.with_borrow(|o| o.as_ref().map(f));
    let handled = match msg {
        WM_CTLCOLOREDIT => open(&|o| unsafe {
            let dc = HDC(wp.0 as _);
            SetTextColor(dc, o.colors.0);
            SetBkColor(dc, o.colors.1);
            LRESULT(o.paper.0 as isize)
        }),
        WM_ERASEBKGND => open(&|o| unsafe {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            FillRect(HDC(wp.0 as _), &r, o.paper);
            LRESULT(1)
        }),
        WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE => {
            let change = OPEN.with_borrow(|o| o.as_ref().map(|o| (o.target, o.id, o.edit)));
            if let Some((target, id, edit)) = change {
                app::dispatch(Input::Typed { target, id, text: read(edit), done: false, enter: false });
            }
            Some(LRESULT(0))
        }
        _ => None,
    };
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let multiline = GetWindowLongW(hwnd, GWL_STYLE) & ES_MULTILINE != 0;
        let key = wp.0 as u16;
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        match msg {
            // A box that is already being replaced must not take the new one with it.
            WM_KILLFOCUS if OPEN.with_borrow(|o| o.as_ref().is_some_and(|o| o.edit == hwnd)) => close(true),
            // Escape in a long note keeps the text, as losing it would hurt more.
            WM_KEYDOWN if key == VK_ESCAPE.0 => {
                close(multiline);
                return LRESULT(0);
            }
            WM_KEYDOWN if key == VK_RETURN.0 && (!multiline || ctrl) => {
                finish(true, true);
                return LRESULT(0);
            }
            WM_KEYDOWN if key == b'A' as u16 && ctrl => {
                SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                return LRESULT(0);
            }
            // Swallows the beep Windows makes for these in a single-line box.
            WM_CHAR if matches!(key, 1 | 27) || (key == 13 && !multiline) => return LRESULT(0),
            _ => {}
        }
        CallWindowProcW(EDIT_PROC.get(), hwnd, msg, wp, lp)
    }
}
