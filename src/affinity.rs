//! "Set affinity" dialog: which processors may run the process. A small modal
//! window with a checkbox list, like Task Manager's.

use core::ptr::{null, null_mut};
use std::cell::Cell;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx;
use crate::i18n::{t, tf};
use crate::theme::{Fonts, Theme};
use crate::util::{scale, wide};

thread_local! {
    static DONE: Cell<Option<bool>> = const { Cell::new(None) };
    static LIST: Cell<HWND> = const { Cell::new(null_mut()) };
    static SYNCING: Cell<bool> = const { Cell::new(false) };
    static COLORS: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    static TEXT: Cell<*const String> = const { Cell::new(null()) };
    static FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
}

fn checked(list: HWND, i: usize) -> bool {
    unsafe { (SendMessageW(list, LVM_GETITEMSTATE, i, LVIS_STATEIMAGEMASK as LPARAM) as u32 >> 12) == 2 }
}

fn set_checked(list: HWND, i: usize, on: bool) {
    unsafe {
        let mut item: LVITEMW = core::mem::zeroed();
        item.stateMask = LVIS_STATEIMAGEMASK;
        item.state = (if on { 2 } else { 1 }) << 12;
        SendMessageW(list, LVM_SETITEMSTATE, i, &item as *const _ as LPARAM);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COMMAND => {
                let id = (wparam & 0xffff) as i32;
                if id == IDOK || id == IDCANCEL {
                    DONE.with(|d| d.set(Some(id == IDOK)));
                }
                0
            }
            WM_CLOSE => {
                DONE.with(|d| d.set(Some(false)));
                0
            }
            WM_NOTIFY => {
                let nm = &*(lparam as *const NMLISTVIEW);
                if nm.hdr.code == LVN_ITEMCHANGED && nm.uChanged & LVIF_STATE != 0 && !SYNCING.with(Cell::get) {
                    let list = nm.hdr.hwndFrom;
                    let n = SendMessageW(list, LVM_GETITEMCOUNT, 0, 0) as usize;
                    SYNCING.with(|s| s.set(true));
                    if nm.iItem == 0 {
                        let on = checked(list, 0);
                        for i in 1..n {
                            set_checked(list, i, on);
                        }
                    } else {
                        let all = (1..n).all(|i| checked(list, i));
                        set_checked(list, 0, all);
                    }
                    SYNCING.with(|s| s.set(false));
                }
                0
            }
            WM_PAINT => {
                let (bg, fg) = COLORS.with(Cell::get);
                let text = TEXT.with(Cell::get);
                let font = FONT.with(Cell::get);
                gfx::paint_buffered(hwnd, |hdc, rc| {
                    gfx::fill(hdc, rc, bg);
                    if !text.is_null() {
                        let r = gfx::rect(rc.left + 16, rc.top + 12, rc.right - 16, rc.top + 52);
                        gfx::text(hdc, &*text, &r, font, fg, DT_LEFT | DT_WORDBREAK);
                    }
                });
                0
            }
            WM_ERASEBKGND => 1,
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Returns the new mask, or None when cancelled.
pub fn choose(owner: HWND, name: &str, current: usize, system: usize, theme: &Theme, fonts: &Fonts, dpi: u32) -> Option<usize> {
    let s = |v: i32| scale(v, dpi);
    let cpus: Vec<usize> = (0..usize::BITS as usize).filter(|b| system & (1 << b) != 0).collect();
    let prompt = tf("Which processors are allowed to run \"{0}\"?", &[name]);
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("LightTMAffinity");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_),
            hInstance: hinst,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..core::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let mut orc: RECT = core::mem::zeroed();
        GetWindowRect(owner, &mut orc);
        let (w, h) = (s(360), s(440));
        let title = wide(t("Processor affinity"));
        let dlg = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            orc.left + ((orc.right - orc.left) - w) / 2,
            orc.top + ((orc.bottom - orc.top) - h) / 2,
            w,
            h,
            owner,
            null_mut(),
            hinst,
            null(),
        );
        crate::theme::apply_window_theme(dlg, theme);
        COLORS.with(|c| c.set((theme.layer, theme.text)));
        TEXT.with(|t| t.set(&prompt));
        FONT.with(|f| f.set(fonts.body));
        let mut crc: RECT = core::mem::zeroed();
        GetClientRect(dlg, &mut crc);
        let list = CreateWindowExW(
            0,
            WC_LISTVIEWW,
            null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SINGLESEL,
            s(16),
            s(60),
            crc.right - s(32),
            crc.bottom - s(120),
            dlg,
            null_mut(),
            hinst,
            null(),
        );
        LIST.with(|l| l.set(list));
        SendMessageW(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT) as LPARAM);
        SendMessageW(list, WM_SETFONT, fonts.body as WPARAM, 0);
        crate::theme::theme_list(list, null_mut(), theme.dark);
        SendMessageW(list, LVM_SETBKCOLOR, 0, theme.layer as LPARAM);
        SendMessageW(list, LVM_SETTEXTBKCOLOR, 0, theme.layer as LPARAM);
        SendMessageW(list, LVM_SETTEXTCOLOR, 0, theme.text as LPARAM);
        let mut col: LVCOLUMNW = core::mem::zeroed();
        col.mask = LVCF_WIDTH;
        col.cx = crc.right - s(60);
        SendMessageW(list, LVM_INSERTCOLUMNW, 0, &col as *const _ as LPARAM);
        SYNCING.with(|x| x.set(true));
        let mut labels = vec![t("<All processors>").to_string()];
        labels.extend(cpus.iter().map(|c| format!("CPU {c}")));
        for (i, l) in labels.iter().enumerate() {
            let text = wide(l);
            let mut item: LVITEMW = core::mem::zeroed();
            item.mask = LVIF_TEXT;
            item.iItem = i as i32;
            item.pszText = text.as_ptr() as *mut u16;
            SendMessageW(list, LVM_INSERTITEMW, 0, &item as *const _ as LPARAM);
        }
        for (i, c) in cpus.iter().enumerate() {
            set_checked(list, i + 1, current & (1 << c) != 0);
        }
        set_checked(list, 0, cpus.iter().all(|c| current & (1 << c) != 0));
        SYNCING.with(|x| x.set(false));

        let button = |text: &str, id: i32, x: i32, default: bool| {
            let t = wide(text);
            let b = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                t.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | if default { BS_DEFPUSHBUTTON as u32 } else { BS_PUSHBUTTON as u32 },
                x,
                crc.bottom - s(48),
                s(96),
                s(32),
                dlg,
                id as isize as HMENU,
                hinst,
                null(),
            );
            SendMessageW(b, WM_SETFONT, fonts.body as WPARAM, 0);
            let th = wide(if theme.dark { "DarkMode_Explorer" } else { "Explorer" });
            SetWindowTheme(b, th.as_ptr(), null());
        };
        button("OK", IDOK, crc.right - s(16) - s(96) * 2 - s(8), true);
        button(t("Cancel"), IDCANCEL, crc.right - s(16) - s(96), false);

        DONE.with(|d| d.set(None));
        EnableWindow(owner, 0);
        ShowWindow(dlg, SW_SHOW);
        SetFocus(list);
        let mut msg: MSG = core::mem::zeroed();
        while DONE.with(Cell::get).is_none() && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(dlg, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let ok = DONE.with(Cell::get) == Some(true);
        let mut mask = 0usize;
        for (i, c) in cpus.iter().enumerate() {
            if checked(list, i + 1) {
                mask |= 1 << c;
            }
        }
        EnableWindow(owner, 1);
        DestroyWindow(dlg);
        TEXT.with(|t| t.set(null()));
        SetForegroundWindow(owner);
        if ok && mask == 0 {
            let m = wide(t("The process must be allowed to run on at least one processor."));
            let c = wide("LightTM");
            MessageBoxW(owner, m.as_ptr(), c.as_ptr(), MB_OK | MB_ICONWARNING);
            return None;
        }
        (ok && mask != current).then_some(mask)
    }
}
