//! Owner-drawn virtual ListView used by all table pages: Task Manager style rows
//! (heat-map cells, expand chevrons, icons) and two-line headers with totals.

use core::ptr::{null, null_mut};
use std::cmp::Ordering;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{self, rect};
use crate::theme::{Fonts, Theme, blend};
use crate::util::scale;

#[derive(Clone, PartialEq, Debug)]
pub enum Key {
    None,
    Section(u8),
    Proc(u32),
    App(String),
    Session(u32),
    Service(String),
    Startup(String),
    Conn(String),
}

#[derive(Clone)]
pub enum SortVal {
    N(f64),
    S(String),
}

pub fn cmp_vals(a: &SortVal, b: &SortVal) -> Ordering {
    match (a, b) {
        (SortVal::N(x), SortVal::N(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (SortVal::S(x), SortVal::S(y)) => x.cmp(y),
        _ => Ordering::Equal,
    }
}

#[derive(Clone)]
pub struct Row {
    pub key: Key,
    pub cells: Vec<String>,
    /// Heat intensity 0..1 per cell (None = no shading).
    pub heat: Vec<Option<f64>>,
    pub icon: Option<usize>,
    pub indent: i32,
    pub expander: Option<bool>,
    pub section: bool,
    pub sort: Vec<SortVal>,
}

impl Row {
    pub fn new(key: Key, cells: Vec<String>) -> Row {
        let n = cells.len();
        Row { key, cells, heat: vec![None; n], icon: None, indent: 0, expander: None, section: false, sort: Vec::new() }
    }
}

#[derive(Clone, Copy)]
pub struct Column {
    pub title: &'static str,
    pub width: i32,
    pub right: bool,
}

pub struct Table {
    pub hwnd: HWND,
    pub header: HWND,
    pub cols: Vec<Column>,
    /// Second header line (totals like "12%"), per column.
    pub totals: Vec<String>,
    pub rows: Vec<Row>,
    pub sort: usize,
    pub desc: bool,
    pub sel: Key,
}

pub struct Ctx<'a> {
    pub theme: &'a Theme,
    pub fonts: &'a Fonts,
    pub icons: &'a [HICON],
    pub dpi: u32,
}

impl Table {
    pub fn new(cols: Vec<Column>, sort: usize, desc: bool) -> Table {
        let n = cols.len();
        Table { hwnd: null_mut(), header: null_mut(), cols, totals: vec![String::new(); n], rows: Vec::new(), sort, desc, sel: Key::None }
    }

    /// Creates the ListView. `id` identifies the table in notifications.
    pub fn create(&mut self, parent: HWND, id: usize, dpi: u32, theme: &Theme) {
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                WC_LISTVIEWW,
                null(),
                WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP | LVS_REPORT | LVS_OWNERDATA | LVS_OWNERDRAWFIXED | LVS_SINGLESEL | LVS_SHOWSELALWAYS,
                0,
                0,
                0,
                0,
                parent,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
            SendMessageW(hwnd, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as WPARAM, ex as LPARAM);
            for (i, c) in self.cols.iter().enumerate() {
                let mut col: LVCOLUMNW = core::mem::zeroed();
                col.mask = LVCF_WIDTH | LVCF_SUBITEM;
                col.cx = scale(c.width, dpi);
                col.iSubItem = i as i32;
                SendMessageW(hwnd, LVM_INSERTCOLUMNW, i, &col as *const _ as LPARAM);
            }
            let header = SendMessageW(hwnd, LVM_GETHEADER, 0, 0) as HWND;
            SetWindowSubclass(hwnd, Some(list_subclass), 1, id);
            SetWindowSubclass(header, Some(header_subclass), 2, dpi as usize);
            self.hwnd = hwnd;
            self.header = header;
            self.apply_theme(theme);
            // Make the header pick up its new height.
            SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        }
    }

    pub fn apply_theme(&self, theme: &Theme) {
        crate::theme::theme_list(self.hwnd, null_mut(), theme.dark);
        unsafe {
            SendMessageW(self.hwnd, LVM_SETBKCOLOR, 0, theme.layer as LPARAM);
            InvalidateRect(self.hwnd, null(), 1);
            InvalidateRect(self.header, null(), 1);
        }
    }

    pub fn destroy(&mut self) {
        if !self.hwnd.is_null() {
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
    }

    pub fn index_of(&self, key: &Key) -> Option<usize> {
        if *key == Key::None {
            return None;
        }
        self.rows.iter().position(|r| r.key == *key)
    }

    pub fn selected_row(&self) -> Option<&Row> {
        self.index_of(&self.sel).map(|i| &self.rows[i])
    }

    /// Sorts rows by the current column (ties by name), keeping `section` rows where they are.
    pub fn sort_rows(&self, rows: &mut [Row]) {
        let (col, desc) = (self.sort, self.desc);
        rows.sort_by(|a, b| {
            let o = match (a.sort.get(col), b.sort.get(col)) {
                (Some(x), Some(y)) => cmp_vals(x, y),
                _ => Ordering::Equal,
            };
            let o = if desc { o.reverse() } else { o };
            o.then_with(|| match (a.sort.first(), b.sort.first()) {
                (Some(x), Some(y)) => cmp_vals(x, y),
                _ => Ordering::Equal,
            })
        });
    }
}

/// Pushes row count / selection to the control. Call without holding UI borrows.
pub fn sync(hwnd: HWND, count: usize, sel: Option<usize>, ensure_visible: bool) {
    unsafe {
        SendMessageW(hwnd, LVM_SETITEMCOUNT, count, (LVSICF_NOSCROLL | LVSICF_NOINVALIDATEALL) as LPARAM);
        let mut item: LVITEMW = core::mem::zeroed();
        item.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
        let current = SendMessageW(hwnd, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as LPARAM);
        if current >= 0 && Some(current as usize) != sel {
            SendMessageW(hwnd, LVM_SETITEMSTATE, current as usize, &item as *const _ as LPARAM);
        }
        if let Some(i) = sel {
            if current as isize != i as isize {
                item.state = LVIS_SELECTED | LVIS_FOCUSED;
                SendMessageW(hwnd, LVM_SETITEMSTATE, i, &item as *const _ as LPARAM);
            }
            if ensure_visible {
                SendMessageW(hwnd, LVM_ENSUREVISIBLE, i, 0);
            }
        }
        InvalidateRect(hwnd, null(), 0);
    }
}

pub fn row_height(dpi: u32) -> u32 {
    scale(32, dpi) as u32
}

/// WM_DRAWITEM for one row.
pub fn draw_row(dis: &DRAWITEMSTRUCT, table: &Table, ctx: &Ctx) {
    let Some(row) = table.rows.get(dis.itemID as usize) else { return };
    let t = ctx.theme;
    let hdc = dis.hDC;
    let rc = dis.rcItem;
    let selected = dis.itemState & ODS_SELECTED != 0;
    let pad = scale(10, ctx.dpi);
    gfx::fill(hdc, &rc, t.layer);

    let mut x = rc.left;
    for (i, _) in table.cols.iter().enumerate() {
        let w = unsafe { SendMessageW(table.hwnd, LVM_GETCOLUMNWIDTH, i, 0) } as i32;
        let cell = rect(x, rc.top, x + w, rc.bottom);
        if let Some(Some(h)) = row.heat.get(i).filter(|_| !selected) {
            gfx::fill(hdc, &rect(cell.left, cell.top, cell.right - 1, cell.bottom), t.heat(*h));
        }
        x += w;
    }
    if selected {
        let sel = rect(rc.left + 2, rc.top + 1, rc.right - 2, rc.bottom - 1);
        gfx::round_rect(hdc, &sel, scale(6, ctx.dpi), t.row_sel, None);
    }

    let mut x = rc.left;
    for (i, col) in table.cols.iter().enumerate() {
        let w = unsafe { SendMessageW(table.hwnd, LVM_GETCOLUMNWIDTH, i, 0) } as i32;
        let mut cell = rect(x + pad, rc.top, x + w - pad, rc.bottom);
        x += w;
        let text = row.cells.get(i).map(String::as_str).unwrap_or("");
        if i == 0 {
            if row.section {
                gfx::text(hdc, text, &rect(cell.left, cell.top + scale(6, ctx.dpi), rc.right, cell.bottom), ctx.fonts.body_bold, t.text, gfx::LEFT);
                break;
            }
            let chev = scale(20, ctx.dpi);
            let icon = scale(16, ctx.dpi);
            let left = cell.left + row.indent * chev;
            if let Some(expanded) = row.expander {
                let code = if expanded { 0xE70D } else { 0xE76C };
                gfx::glyph(hdc, code, &rect(left, rc.top, left + chev, rc.bottom), ctx.fonts.icons_small, t.text2);
            }
            let ix = left + chev;
            if let Some(idx) = row.icon {
                if let Some(&h) = ctx.icons.get(idx) {
                    gfx::draw_icon(hdc, h, ix, rc.top + (rc.bottom - rc.top - icon) / 2, icon);
                }
            }
            cell.left = ix + icon + scale(10, ctx.dpi);
        }
        let flags = if col.right { gfx::RIGHT } else { gfx::LEFT };
        let color = if i > 0 && table.cols.len() > 3 && text.is_empty() { t.text2 } else { t.text };
        gfx::text(hdc, text, &cell, ctx.fonts.body, color, flags);
    }
}

/// Header custom draw: two lines (total on top, title below), sort chevron at the top.
fn draw_header(nm: &NMCUSTOMDRAW, table: &Table, ctx: &Ctx) {
    let t = ctx.theme;
    let i = nm.dwItemSpec;
    let r = nm.rc;
    let Some(col) = table.cols.get(i) else { return };
    let hdc = nm.hdc;
    let hot = nm.uItemState & CDIS_HOT != 0;
    gfx::fill(hdc, &r, if hot { blend(t.layer, t.text, 0.06) } else { t.layer });
    gfx::line(hdc, r.right - 1, r.top + scale(8, ctx.dpi), r.right - 1, r.bottom - scale(4, ctx.dpi), t.layer_border);
    gfx::line(hdc, r.left, r.bottom - 1, r.right, r.bottom - 1, t.layer_border);
    let pad = scale(10, ctx.dpi);
    let flags = if col.right { gfx::RIGHT } else { gfx::LEFT };
    let title = crate::i18n::t(col.title);
    let mid = r.top + (r.bottom - r.top) / 2;
    let total = table.totals.get(i).map(String::as_str).unwrap_or("");
    if !total.is_empty() {
        gfx::text(hdc, total, &rect(r.left + pad, r.top + scale(4, ctx.dpi), r.right - pad, mid + scale(2, ctx.dpi)), ctx.fonts.subtitle, t.text, flags);
        gfx::text(hdc, title, &rect(r.left + pad, mid, r.right - pad, r.bottom - scale(4, ctx.dpi)), ctx.fonts.small, t.text2, flags);
    } else {
        gfx::text(hdc, title, &rect(r.left + pad, mid, r.right - pad, r.bottom - scale(4, ctx.dpi)), ctx.fonts.small, t.text2, flags);
    }
    if table.sort == i {
        let code = if table.desc { 0xE70D } else { 0xE70E };
        gfx::glyph(hdc, code, &rect(r.left, r.top, r.right, r.top + scale(14, ctx.dpi)), ctx.fonts.icons_small, t.text2);
    }
}

fn fill_header_bg(nm: &NMCUSTOMDRAW, ctx: &Ctx) {
    gfx::fill(nm.hdc, &nm.rc, ctx.theme.layer);
}

/// The ListView receives its header's NM_CUSTOMDRAW; draw it ourselves.
unsafe extern "system" fn list_subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, table_id: usize) -> LRESULT {
    unsafe {
        if msg == WM_NOTIFY {
            let hdr = &*(lparam as *const NMHDR);
            if hdr.code == NM_CUSTOMDRAW {
                let nm = &*(lparam as *const NMCUSTOMDRAW);
                if nm.dwDrawStage == CDDS_PREPAINT {
                    crate::with_ctx(table_id, |_, ctx| fill_header_bg(nm, ctx));
                    return (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as LRESULT;
                }
                if nm.dwDrawStage == CDDS_POSTPAINT {
                    // The area right of the last column is painted by the control's own
                    // theme after our items; repaint it in our colours.
                    let header = hdr.hwndFrom;
                    let count = SendMessageW(header, HDM_GETITEMCOUNT, 0, 0);
                    let mut last = rect(0, 0, 0, 0);
                    if count > 0 {
                        SendMessageW(header, HDM_GETITEMRECT, (count - 1) as usize, &mut last as *mut RECT as LPARAM);
                    }
                    let mut client = rect(0, 0, 0, 0);
                    GetClientRect(header, &mut client);
                    crate::with_ctx(table_id, |_, ctx| {
                        let filler = rect(last.right, client.top, client.right, client.bottom);
                        gfx::fill(nm.hdc, &filler, ctx.theme.layer);
                        gfx::line(nm.hdc, filler.left, filler.bottom - 1, filler.right, filler.bottom - 1, ctx.theme.layer_border);
                    });
                    return CDRF_DODEFAULT as LRESULT;
                }
                if nm.dwDrawStage == CDDS_ITEMPREPAINT {
                    let done = crate::with_ctx(table_id, |table, ctx| draw_header(nm, table, ctx)).is_some();
                    if done {
                        return CDRF_SKIPDEFAULT as LRESULT;
                    }
                }
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}

/// Taller header so totals fit above the column titles.
unsafe extern "system" fn header_subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, dpi: usize) -> LRESULT {
    unsafe {
        let r = DefSubclassProc(hwnd, msg, wparam, lparam);
        if msg == HDM_LAYOUT {
            let layout = &*(lparam as *const HDLAYOUT);
            let h = scale(52, dpi as u32);
            (*layout.pwpos).cy = h;
            (*layout.prc).top = (*layout.pwpos).y + h;
        }
        r
    }
}
