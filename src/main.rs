#![windows_subsystem = "windows"]

//! LightTM — a lightweight Task Manager in plain Win32. Layout follows the
//! Windows 11 Task Manager: navigation rail, search box, page header with
//! actions, and Processes / Performance / Startup apps / Users / Details /
//! Services / Settings pages.

mod actions;
mod affinity;
mod elevation;
mod etw;
mod gfx;
mod i18n;
mod netconn;
mod ntdll;
mod pages;
mod pdh;
mod perf;
mod procmeta;
mod sampler;
mod services;
mod settings;
mod startup;
mod sysinfo;
mod table;
mod theme;
mod users;
mod util;
mod worker;

use core::ptr::{null, null_mut};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use gfx::rect;
use i18n::{t, t as t_, tf};
use pages::*;
use perf::{Dev, History, PerfState, Statics};
use procmeta::{AppWindow, MetaCache};
use sampler::Snapshot;
use services::{Service, ServiceList};
use settings::{Choice, Settings};
use startup::StartupItem;
use table::{Ctx, Key, Table};
use theme::{Fonts, Theme};
use users::Session;
use util::{scale, wide};

const TABLE_ID_BASE: usize = 1000;
const SEARCH_ID: usize = 900;
const WM_APP_SERVICE_DONE: u32 = WM_APP + 1;
const WM_APP_SNAPSHOT: u32 = WM_APP + 2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Processes,
    Performance,
    Startup,
    Users,
    Details,
    Services,
    Network,
    Settings,
}

const NAV: [(Page, u16, &str); 7] = [
    (Page::Processes, 0xE71D, "Processes"),
    (Page::Performance, 0xE9D9, "Performance"),
    (Page::Startup, 0xEC4A, "Startup apps"),
    (Page::Users, 0xE716, "Users"),
    (Page::Details, 0xE8FD, "Details"),
    (Page::Services, 0xEA86, "Services"),
    (Page::Network, 0xE968, "Network"),
];

/// Page indices for the "default start page" setting and `--page=`.
const PAGE_ORDER: [Page; 8] =
    [Page::Processes, Page::Performance, Page::Startup, Page::Users, Page::Details, Page::Services, Page::Network, Page::Settings];

fn window_title(elevated: bool) -> String {
    if elevated { format!("LightTM ({})", t("Administrator")) } else { "LightTM".to_string() }
}

fn page_title(p: Page) -> &'static str {
    match p {
        Page::Settings => t("Settings"),
        _ => t(NAV.iter().find(|n| n.0 == p).map_or("", |n| n.2)),
    }
}

// Commands (toolbar buttons and context menu items).
const C_RUN: u32 = 1;
const C_END: u32 = 2;
const C_EFF: u32 = 3;
const C_START_SVC: u32 = 4;
const C_STOP_SVC: u32 = 5;
const C_RESTART_SVC: u32 = 6;
const C_ENABLE: u32 = 7;
const C_DISABLE: u32 = 8;
const C_PROPS: u32 = 9;
const C_DISCONNECT: u32 = 10;
const C_SIGNOFF: u32 = 11;
const C_LISTEN_ONLY: u32 = 12;
const C_TOGGLE: u32 = 20;
const C_SWITCH: u32 = 21;
const C_TREE: u32 = 22;
const C_LOCATION: u32 = 23;
const C_SEARCH: u32 = 24;
const C_GO_DETAILS: u32 = 25;
const C_GO_SERVICES: u32 = 26;
const C_DUMP: u32 = 27;
const C_AFFINITY: u32 = 28;
const C_RESTART_EXPLORER: u32 = 29;
const C_OPEN_SERVICES: u32 = 30;
const C_MANAGE_USERS: u32 = 31;
const C_PRIORITY: u32 = 40; // + index into actions::PRIORITIES
const C_CPU_OVERALL: u32 = 50;
const C_CPU_LOGICAL: u32 = 51;

#[derive(Clone, Copy, PartialEq)]
pub enum Hit {
    Hamburger,
    Nav(Page),
    Button(u32),
    Elevate,
}

pub struct Ui {
    pub hwnd: HWND,
    pub dpi: u32,
    pub theme: Theme,
    pub fonts: Fonts,
    pub settings: Settings,
    pub page: Page,
    pub hover: Option<Hit>,
    pub search_edit: HWND,
    pub search: String,
    pub edit_brush: HBRUSH,
    pub tables: Vec<Table>,
    pub perf_hwnd: HWND,
    pub settings_hwnd: HWND,
    /// Background sampling thread (started once the window exists).
    pub worker: Option<worker::Worker>,
    pub snap: Snapshot,
    pub meta: MetaCache,
    pub windows: HashMap<u32, AppWindow>,
    pub hist: History,
    pub perf: PerfState,
    pub statics: Statics,
    pub expanded: HashSet<String>,
    pub expanded_users: HashSet<u32>,
    pub app_groups: HashMap<String, Vec<u32>>,
    pub services: Vec<Service>,
    pub svc_list: ServiceList,
    pub startup: Vec<StartupItem>,
    pub sessions: Vec<Session>,
    pub tick: u64,
    pub settings_hits: Vec<(Choice, RECT)>,
    pub settings_hover: Option<Choice>,
    pub bios_ms: Option<u32>,
    pub elevated: bool,
    pub conns: Vec<netconn::Conn>,
    pub listening: std::collections::BTreeMap<u32, String>,
    pub net_listen_only: bool,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static DPI: Cell<u32> = const { Cell::new(96) };
}

/// Mutable access for input/timer handlers; returns None if already borrowed.
fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Read access for paint-time callbacks; fails quietly if a mutable borrow is active.
fn read<R>(f: impl FnOnce(&Ui) -> R) -> Option<R> {
    UI.with(|u| u.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
}

pub fn with_ctx<R>(control_id: usize, f: impl FnOnce(&Table, &Ctx) -> R) -> Option<R> {
    read(|ui| {
        let t = ui.tables.get(control_id.checked_sub(TABLE_ID_BASE)?)?;
        let ctx = Ctx { theme: &ui.theme, fonts: &ui.fonts, icons: &ui.meta.icons, dpi: ui.dpi };
        Some(f(t, &ctx))
    })
    .flatten()
}

fn message(hwnd: HWND, text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (t, c) = (wide(text), wide("LightTM"));
    unsafe { MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), flags) }
}

fn main() {
    // With panic = "abort" a panic ends the process without a visible message;
    // keep a record so unexpected exits can be diagnosed.
    std::panic::set_hook(Box::new(|info| {
        let path = std::env::temp_dir().join("lighttm-panic.log");
        let line = format!("{:?} {info}\n", std::time::SystemTime::now());
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
    }));
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES | ICC_BAR_CLASSES | ICC_STANDARD_CLASSES };
        InitCommonControlsEx(&icc);
    }
    gfx::gdiplus_start();

    let settings = Settings::load();
    i18n::set_language(settings.language);
    let dpi = unsafe { GetDpiForSystem() };
    DPI.with(|d| d.set(dpi));
    let dark = settings.theme == 2 || (settings.theme == 0 && theme::system_prefers_dark());
    let start = elevation::page_argument()
        .and_then(|i| PAGE_ORDER.get(i).copied())
        .unwrap_or(PAGE_ORDER[settings.start_page as usize]);
    let ui = Ui {
        hwnd: null_mut(),
        dpi,
        theme: Theme::new(dark),
        fonts: Fonts::new(dpi),
        settings,
        page: start,
        hover: None,
        search_edit: null_mut(),
        search: String::new(),
        edit_brush: null_mut(),
        tables: make_tables(),
        perf_hwnd: null_mut(),
        settings_hwnd: null_mut(),
        worker: None,
        snap: Snapshot::default(),
        meta: MetaCache::new(),
        windows: HashMap::new(),
        hist: History::default(),
        perf: PerfState::default(),
        statics: Statics {
            cpu: sysinfo::cpu_info(),
            mem: sysinfo::mem_info(),
            gpus: sysinfo::gpu_adapters(),
            disks: HashMap::new(),
            ips: sysinfo::ip_addresses(),
        },
        expanded: HashSet::new(),
        expanded_users: HashSet::new(),
        app_groups: HashMap::new(),
        services: Vec::new(),
        svc_list: ServiceList::new(),
        startup: if start == Page::Startup { startup::enumerate() } else { Vec::new() },
        sessions: Vec::new(),
        tick: 0,
        settings_hits: Vec::new(),
        settings_hover: None,
        bios_ms: sysinfo::firmware_post_ms(),
        elevated: elevation::is_elevated(),
        conns: Vec::new(),
        listening: Default::default(),
        net_listen_only: false,
    };
    UI.with(|u| *u.borrow_mut() = Some(ui));

    unsafe {
        let hinstance = GetModuleHandleW(null());
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        // Icon resource 1 (assets/lighttm.ico, embedded by build.rs) at the system sizes.
        let load_icon = |metric_x, metric_y| -> HICON {
            let h = LoadImageW(hinstance, 1 as *const u16, IMAGE_ICON, GetSystemMetrics(metric_x), GetSystemMetrics(metric_y), LR_DEFAULTCOLOR);
            if h.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { h as HICON }
        };
        let icon = load_icon(SM_CXICON, SM_CYICON);
        let icon_small = load_icon(SM_CXSMICON, SM_CYSMICON);
        let procs: [(&str, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT); 3] =
            [("LightTMWindow", main_proc), ("LightTMPerf", perf_proc), ("LightTMSettings", settings_proc)];
        for (name, proc_) in procs {
            let class = wide(name);
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(proc_),
                hInstance: hinstance,
                hIcon: icon,
                hIconSm: icon_small,
                hCursor: cursor,
                lpszClassName: class.as_ptr(),
                ..core::mem::zeroed()
            };
            RegisterClassExW(&wc);
        }
        let class = wide("LightTMWindow");
        let title = wide(&window_title(elevation::is_elevated()));
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            scale(1180, dpi),
            scale(760, dpi),
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        ShowWindow(hwnd, SW_SHOW);

        let mut msg: MSG = core::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && handle_key(msg.wParam as u16) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    with(|ui| {
        if let Some(w) = ui.worker.as_mut() {
            w.stop();
        }
    });
    // The sampling thread normally stops the ETW session itself; make sure it
    // also ends when that thread is stuck in a hung Windows call.
    etw::stop_session();
    UI.with(|u| drop(u.borrow_mut().take()));
}

/// Global shortcuts: Ctrl+F search, F5 refresh, Esc clears search.
fn handle_key(vk: u16) -> bool {
    let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
    let edit = read(|ui| ui.search_edit).unwrap_or(null_mut());
    unsafe {
        if ctrl && vk == b'F' as u16 {
            SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, 0, -1);
            return true;
        }
        if vk == VK_F5 {
            request_refresh();
            return true;
        }
        if vk == VK_ESCAPE && GetFocus() == edit {
            SetWindowTextW(edit, wide("").as_ptr());
            return true;
        }
    }
    false
}

// ---------- layout & painting ----------

struct Layout {
    nav_w: i32,
    hamburger: RECT,
    nav: Vec<(Page, RECT)>,
    search: RECT,
    layer: RECT,
    header: RECT,
    body: RECT,
    buttons: Vec<(u32, u16, &'static str, bool, RECT)>,
    /// "Restart as administrator" (or the "Administrator" badge when elevated).
    elevate: RECT,
}

fn toolbar(ui: &mut Ui) -> Vec<(u32, u16, &'static str, bool)> {
    use windows_sys::Win32::System::Services::{SERVICE_RUNNING, SERVICE_STOPPED};
    let tg = target(ui);
    let any = tg.key.is_some() && !tg.pids.is_empty();
    let run = (C_RUN, 0xECC8, t("Run new task"), true);
    match ui.page {
        Page::Processes | Page::Details => vec![run, (C_END, 0xE711, t("End task"), any), (C_EFF, 0xEC0A, t("Efficiency mode"), any)],
        Page::Performance => vec![run],
        Page::Network => vec![
            run,
            (C_END, 0xE711, t("End task"), any),
            (C_LISTEN_ONLY, if ui.net_listen_only { 0xE73A } else { 0xE739 }, t("Listening only"), true),
        ],
        Page::Startup => {
            let s = tg.startup.as_ref();
            vec![
                run,
                (C_ENABLE, 0xE8FB, t("Enable"), s.is_some_and(|s| !s.enabled)),
                (C_DISABLE, 0xE711, t("Disable"), s.is_some_and(|s| s.enabled)),
                (C_PROPS, 0xE946, t("Properties"), s.is_some_and(|s| !s.path.is_empty())),
            ]
        }
        Page::Users => {
            let s = tg.session.is_some();
            vec![run, (C_DISCONNECT, 0xE8BB, t("Disconnect"), s), (C_SIGNOFF, 0xE7E8, t("Sign off"), s)]
        }
        Page::Services => {
            let state = tg.service.as_ref().map(|s| s.state);
            vec![
                run,
                (C_START_SVC, 0xE768, t("Start"), state == Some(SERVICE_STOPPED)),
                (C_STOP_SVC, 0xE71A, t("Stop"), state == Some(SERVICE_RUNNING)),
                (C_RESTART_SVC, 0xE72C, t("Restart"), state == Some(SERVICE_RUNNING)),
            ]
        }
        Page::Settings => vec![],
    }
}

fn layout(ui: &mut Ui) -> Layout {
    let dpi = ui.dpi;
    let s = |v: i32| scale(v, dpi);
    let mut rc: RECT = unsafe { core::mem::zeroed() };
    unsafe { GetClientRect(ui.hwnd, &mut rc) };
    let nav_w = if ui.settings.nav_collapsed { s(56) } else { s(220) };
    let top = s(52);
    let mut nav = Vec::new();
    let mut y = top + s(4);
    for (p, ..) in NAV {
        nav.push((p, rect(s(6), y, nav_w - s(6), y + s(40))));
        y += s(44);
    }
    nav.push((Page::Settings, rect(s(6), rc.bottom - s(52), nav_w - s(6), rc.bottom - s(12))));
    let elevate_label = if ui.elevated { t("Administrator") } else { t("Restart as administrator") };
    let elevate_w = {
        let hdc = unsafe { GetDC(ui.hwnd) };
        let w = s(48) + gfx::text_width(hdc, elevate_label, ui.fonts.body);
        unsafe { ReleaseDC(ui.hwnd, hdc) };
        w
    };
    let elevate = rect(rc.right - s(12) - elevate_w, s(10), rc.right - s(12), s(42));
    let room = elevate.left - nav_w - s(32);
    let sw = s(500).min(room).max(s(160));
    let sx = nav_w + (room + s(16) - sw) / 2;
    let header = rect(nav_w + s(24), top, rc.right - s(16), top + s(64));
    let mut buttons = Vec::new();
    let mut x = header.right;
    let items = toolbar(ui);
    let hdc = unsafe { GetDC(ui.hwnd) };
    for (cmd, glyph, label, enabled) in items.into_iter().rev() {
        let w = s(48) + gfx::text_width(hdc, label, ui.fonts.body);
        buttons.push((cmd, glyph, label, enabled, rect(x - w, top + s(14), x, top + s(50))));
        x -= w + s(4);
    }
    unsafe { ReleaseDC(ui.hwnd, hdc) };
    buttons.reverse();
    Layout {
        nav_w,
        hamburger: rect(s(6), s(8), s(50), s(44)),
        nav,
        search: rect(sx, s(10), sx + sw, s(42)),
        layer: rect(nav_w, top, rc.right + s(16), rc.bottom + s(16)),
        header,
        body: rect(nav_w + 1, top + s(64), rc.right, rc.bottom),
        buttons,
        elevate,
    }
}

fn hit_test(ui: &mut Ui, x: i32, y: i32) -> Option<Hit> {
    let l = layout(ui);
    if gfx::contains(&l.hamburger, x, y) {
        return Some(Hit::Hamburger);
    }
    if !ui.elevated && gfx::contains(&l.elevate, x, y) {
        return Some(Hit::Elevate);
    }
    if let Some((p, _)) = l.nav.iter().find(|(_, r)| gfx::contains(r, x, y)) {
        return Some(Hit::Nav(*p));
    }
    l.buttons.iter().find(|b| b.3 && gfx::contains(&b.4, x, y)).map(|b| Hit::Button(b.0))
}

fn paint_main(hdc: HDC, rc: &RECT, ui: &mut Ui) {
    let l = layout(ui);
    let t = ui.theme;
    let f = &ui.fonts;
    let s = |v: i32| scale(v, ui.dpi);
    gfx::fill(hdc, rc, t.bg);

    if ui.hover == Some(Hit::Hamburger) {
        gfx::round_rect(hdc, &l.hamburger, s(8), t.hover, None);
    }
    gfx::glyph(hdc, 0xE700, &l.hamburger, f.icons, t.text);
    if !ui.settings.nav_collapsed {
        gfx::text(hdc, "LightTM", &rect(l.hamburger.right + s(8), l.hamburger.top, l.nav_w + s(200), l.hamburger.bottom), f.body, t.text, gfx::LEFT);
    }

    for (page, r) in &l.nav {
        if *page == ui.page {
            gfx::round_rect(hdc, r, s(8), t.selected, None);
            gfx::round_rect(hdc, &rect(r.left, r.top + s(12), r.left + s(3), r.bottom - s(12)), s(3), t.accent, None);
        } else if ui.hover == Some(Hit::Nav(*page)) {
            gfx::round_rect(hdc, r, s(8), t.hover, None);
        }
        let glyph = if *page == Page::Settings { 0xE713 } else { NAV.iter().find(|n| n.0 == *page).map_or(0xE71D, |n| n.1) };
        gfx::glyph(hdc, glyph, &rect(r.left + s(4), r.top, r.left + s(40), r.bottom), f.icons, t.text);
        if !ui.settings.nav_collapsed {
            gfx::text(hdc, page_title(*page), &rect(r.left + s(48), r.top, r.right, r.bottom), f.body, t.text, gfx::LEFT);
        }
    }

    // Restart as administrator / Administrator badge (top right).
    let e = &l.elevate;
    if ui.elevated {
        gfx::glyph(hdc, 0xE7EF, &rect(e.left + s(10), e.top, e.left + s(34), e.bottom), f.icons, t.text2);
        gfx::text(hdc, t_("Administrator"), &rect(e.left + s(40), e.top, e.right, e.bottom), f.body, t.text2, gfx::LEFT);
    } else {
        if ui.hover == Some(Hit::Elevate) {
            gfx::round_rect(hdc, e, s(8), t.hover, None);
        }
        gfx::glyph(hdc, 0xE7EF, &rect(e.left + s(10), e.top, e.left + s(34), e.bottom), f.icons, t.text);
        gfx::text(hdc, t_("Restart as administrator"), &rect(e.left + s(40), e.top, e.right, e.bottom), f.body, t.text, gfx::LEFT);
    }

    // Search box frame (the edit control sits inside it).
    gfx::round_rect(hdc, &l.search, s(8), t.card, Some(t.layer_border));
    gfx::glyph(hdc, 0xE721, &rect(l.search.left + s(8), l.search.top, l.search.left + s(32), l.search.bottom), f.icons_small, t.text2);

    // Content layer with a rounded top-left corner.
    gfx::round_rect(hdc, &l.layer, s(16), t.layer, Some(t.layer_border));
    let title = page_title(ui.page);
    gfx::text(hdc, title, &l.header, f.title, t.text, gfx::LEFT);
    let tw = gfx::text_width(hdc, title, f.title);
    let note_r = rect(l.header.left + tw + s(24), l.header.top, l.buttons.first().map_or(l.header.right, |b| b.4.left) - s(8), l.header.bottom);
    if ui.page == Page::Startup {
        if let Some(ms) = ui.bios_ms {
            gfx::text(hdc, &tf("Last BIOS time: {0} seconds", &[&format!("{:.1}", ms as f64 / 1000.0)]), &note_r, f.small, t.text2, gfx::LEFT);
        }
    }
    if ui.page == Page::Processes && !ui.snap.sys.net_per_process {
        gfx::text(hdc, i18n::t("Run as administrator for per-process network data"), &note_r, f.small, t.text2, gfx::LEFT);
    }
    if ui.page == Page::Network {
        let n = ui.tables[T_NETWORK].rows.len();
        gfx::text(hdc, &tf("{0} connections", &[&n.to_string()]), &note_r, f.small, t.text2, gfx::LEFT);
    }
    for (cmd, glyph, label, enabled, r) in &l.buttons {
        if *enabled && ui.hover == Some(Hit::Button(*cmd)) {
            gfx::round_rect(hdc, r, s(8), t.hover, None);
        }
        let color = if *enabled { t.text } else { theme::blend(t.layer, t.text2, 0.55) };
        gfx::glyph(hdc, *glyph, &rect(r.left + s(10), r.top, r.left + s(34), r.bottom), f.icons, color);
        gfx::text(hdc, label, &rect(r.left + s(40), r.top, r.right, r.bottom), f.body, color, gfx::LEFT);
    }
}

fn place_children() {
    let Some((l, page, tables, perf, set, edit, dpi)) = with(|ui| {
        let l = layout(ui);
        (l, ui.page, ui.tables.iter().map(|t| t.hwnd).collect::<Vec<_>>(), ui.perf_hwnd, ui.settings_hwnd, ui.search_edit, ui.dpi)
    }) else {
        return;
    };
    let b = l.body;
    let (w, h) = (b.right - b.left, b.bottom - b.top);
    unsafe {
        for (i, hwnd) in tables.iter().enumerate() {
            if table_of(page) == Some(i) {
                MoveWindow(*hwnd, b.left, b.top, w, h, 1);
                ShowWindow(*hwnd, SW_SHOW);
            } else {
                ShowWindow(*hwnd, SW_HIDE);
            }
        }
        for (hwnd, p) in [(perf, Page::Performance), (set, Page::Settings)] {
            if page == p {
                MoveWindow(hwnd, b.left, b.top, w, h, 1);
                ShowWindow(hwnd, SW_SHOW);
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
        let eh = scale(20, dpi);
        let sr = l.search;
        MoveWindow(edit, sr.left + scale(36, dpi), sr.top + (sr.bottom - sr.top - eh) / 2, sr.right - sr.left - scale(46, dpi), eh, 1);
    }
}

fn invalidate_main() {
    if let Some(h) = read(|ui| ui.hwnd) {
        unsafe { InvalidateRect(h, null(), 0) };
    }
}

// ---------- data refresh ----------

/// Rebuilds the current table page and pushes it to the control.
fn refresh_page(ensure_visible: bool) {
    let info = with(|ui| {
        let t = table_of(ui.page)?;
        pages::rebuild(ui, t);
        let tb = &ui.tables[t];
        Some((tb.hwnd, tb.header, tb.rows.len(), tb.index_of(&tb.sel)))
    })
    .flatten();
    if let Some((hwnd, header, n, sel)) = info {
        table::sync(hwnd, n, sel, ensure_visible);
        unsafe { InvalidateRect(header, null(), 0) };
    }
    if let Some((perf, set, page)) = read(|ui| (ui.perf_hwnd, ui.settings_hwnd, ui.page)) {
        unsafe {
            if page == Page::Performance {
                InvalidateRect(perf, null(), 0);
            }
            if page == Page::Settings {
                InvalidateRect(set, null(), 0);
            }
        }
    }
    invalidate_main();
}

/// Asks the sampling thread for a new snapshot right away (F5, after actions).
fn request_refresh() {
    read(|ui| {
        if let Some(w) = &ui.worker {
            w.refresh_now();
        }
    });
}

/// Applies the latest snapshot from the sampling thread.
fn tick() {
    let applied = with(|ui| {
        let Some(update) = ui.worker.as_ref().and_then(|w| w.take()) else { return false };
        ui.snap = update.snap;
        ui.statics.disks = update.disks;
        ui.windows = procmeta::app_windows();
        let mut alive = HashSet::new();
        for p in &ui.snap.procs {
            ui.meta.get(p.pid, p.create_time);
            alive.insert((p.pid, p.create_time));
        }
        ui.meta.retain(&alive);
        if ui.tick % 5 == 4 {
            ui.meta.refresh_efficiency();
        }
        ui.hist.push(&ui.snap);
        if ui.tick % 3 == 0 || ui.page == Page::Services {
            ui.services = ui.svc_list.enumerate();
        }
        if ui.page == Page::Users || ui.tick == 0 {
            ui.sessions = users::sessions();
        }
        if ui.page == Page::Details || ui.page == Page::Network {
            refresh_connections(ui);
        }
        if ui.page == Page::Performance && ui.tick % 10 == 9 {
            ui.statics.ips = sysinfo::ip_addresses();
        }
        ui.tick += 1;
        true
    });
    if applied == Some(true) {
        refresh_page(false);
    }
}

fn refresh_connections(ui: &mut Ui) {
    ui.conns = netconn::connections();
    ui.listening = netconn::listening_by_pid(&ui.conns);
}

fn set_page(page: Page) {
    with(|ui| {
        ui.page = page;
        match page {
            Page::Startup => ui.startup = startup::enumerate(),
            Page::Services => ui.services = ui.svc_list.enumerate(),
            Page::Users => ui.sessions = users::sessions(),
            Page::Details | Page::Network => refresh_connections(ui),
            _ => {}
        }
    });
    place_children();
    refresh_page(false);
    if let Some(Some(h)) = read(|ui| table_of(ui.page).map(|t| ui.tables[t].hwnd)) {
        unsafe { SetFocus(h) };
    }
}

fn restart_timer() {
    read(|ui| {
        if let Some(w) = &ui.worker {
            w.set_interval(ui.settings.interval_ms().unwrap_or(0));
        }
    });
}

fn apply_theme() {
    let Some((hwnd, edit, dark)) = with(|ui| {
        let dark = ui.settings.theme == 2 || (ui.settings.theme == 0 && theme::system_prefers_dark());
        ui.theme = Theme::new(dark);
        theme::apply_window_theme(ui.hwnd, &ui.theme);
        for t in &ui.tables {
            t.apply_theme(&ui.theme);
        }
        unsafe {
            if !ui.edit_brush.is_null() {
                DeleteObject(ui.edit_brush as HGDIOBJ);
            }
            ui.edit_brush = CreateSolidBrush(ui.theme.card);
        }
        (ui.hwnd, ui.search_edit, dark)
    }) else {
        return;
    };
    unsafe {
        let th = wide(if dark { "DarkMode_CFD" } else { "CFD" });
        SetWindowTheme(edit, th.as_ptr(), null());
        RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_ERASE | RDW_FRAME);
    }
}

fn set_cue_banner(edit: HWND) {
    let cue = wide(t("Type a name, publisher, or PID to search"));
    unsafe { SendMessageW(edit, EM_SETCUEBANNER, 1, cue.as_ptr() as LPARAM) };
}

/// Re-applies the language everywhere after a change in Settings.
fn apply_language() {
    let Some((hwnd, edit, lang)) = read(|ui| (ui.hwnd, ui.search_edit, ui.settings.language)) else { return };
    i18n::set_language(lang);
    set_cue_banner(edit);
    let title = wide(&window_title(read(|ui| ui.elevated).unwrap_or(false)));
    unsafe { SetWindowTextW(hwnd, title.as_ptr()) };
    place_children();
    refresh_page(false);
    if let Some(headers) = read(|ui| ui.tables.iter().map(|t| t.header).collect::<Vec<_>>()) {
        for h in headers {
            unsafe { InvalidateRect(h, null(), 1) };
        }
    }
    unsafe { RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN) };
}

fn apply_topmost() {
    if let Some((hwnd, top)) = read(|ui| (ui.hwnd, ui.settings.always_on_top)) {
        unsafe {
            SetWindowPos(hwnd, if top { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

fn create_tables(hwnd: HWND) {
    with(|ui| {
        for (i, t) in ui.tables.iter_mut().enumerate() {
            t.destroy();
            t.create(hwnd, TABLE_ID_BASE + i, ui.dpi, &ui.theme);
        }
    });
}

// ---------- commands ----------

fn end_processes(hwnd: HWND, tg: &Target, page: Page, tree: bool) {
    if tg.pids.is_empty() {
        return;
    }
    let ask = if tree {
        Some(tf("End {0} and all processes it started?\n\nOpen windows of these processes close immediately; unsaved work is lost.", &[&tg.name]))
    } else if page == Page::Details || tg.system {
        Some(tf("End {0}?\n\nIts open windows close immediately and unsaved work is lost. Stopping a Windows process can make the system unstable.", &[&tg.name]))
    } else {
        None
    };
    if let Some(q) = ask {
        if message(hwnd, &q, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
            return;
        }
    }
    let procs = read(|ui| ui.snap.procs.clone()).unwrap_or_default();
    let mut err = None;
    for &pid in &tg.pids {
        let r = if tree { actions::end_process_tree(pid, &procs) } else { actions::end_process(pid) };
        if let Err(e) = r {
            err.get_or_insert(e);
        }
    }
    if let Some(e) = err {
        report_error(hwnd, e);
    }
    request_refresh();
}

/// Restarts LightTM elevated on the current page; closes this instance when the
/// elevated one started (the user may decline the UAC prompt).
fn restart_as_admin() {
    let Some((hwnd, page)) = read(|ui| (ui.hwnd, ui.page)) else { return };
    let index = PAGE_ORDER.iter().position(|p| *p == page).unwrap_or(0);
    if elevation::restart_elevated(hwnd, index) {
        unsafe { DestroyWindow(hwnd) };
    }
}

/// Shows an error; for "access denied" while not elevated, offers to restart
/// LightTM as administrator instead.
fn report_error(hwnd: HWND, code: u32) {
    let elevated = read(|ui| ui.elevated).unwrap_or(true);
    if code == ERROR_ACCESS_DENIED && !elevated {
        let q = t("This action needs administrator rights.\n\nRestart LightTM as administrator now?");
        if message(hwnd, q, MB_YESNO | MB_ICONWARNING) == IDYES {
            restart_as_admin();
        }
    } else {
        message(hwnd, &actions::error_text(code), MB_OK | MB_ICONERROR);
    }
}

fn select_in(t: usize, key: Key) {
    with(|ui| ui.tables[t].sel = key);
    refresh_page(true);
}

fn exec(cmd: u32) {
    let Some((tg, hwnd, page, minimize_on_use)) = with(|ui| (target(ui), ui.hwnd, ui.page, ui.settings.minimize_on_use)) else { return };
    match cmd {
        C_RUN => actions::run_new_task(hwnd),
        C_TOGGLE => {
            with(|ui| match &tg.key {
                Some(Key::App(k)) => {
                    if !ui.expanded.remove(k) {
                        ui.expanded.insert(k.clone());
                    }
                }
                Some(Key::Session(id)) => {
                    if !ui.expanded_users.remove(id) {
                        ui.expanded_users.insert(*id);
                    }
                }
                _ => {}
            });
        }
        C_SWITCH => {
            if let Some(w) = tg.window {
                actions::switch_to(w);
                if minimize_on_use {
                    unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
                }
            }
        }
        C_END => end_processes(hwnd, &tg, page, false),
        C_TREE => end_processes(hwnd, &tg, page, true),
        C_EFF => {
            let on = !tg.efficiency;
            if on && tg.system {
                let q = tf("{0} is a Windows process.\n\nLimiting its priority with Efficiency mode can make Windows unstable. Continue?", &[&tg.name]);
                if message(hwnd, &q, MB_YESNO | MB_ICONWARNING) != IDYES {
                    return;
                }
            }
            let mut err = None;
            for &pid in &tg.pids {
                match actions::set_efficiency(pid, on) {
                    Ok(()) => {
                        with(|ui| ui.meta.set_efficiency(pid, on));
                    }
                    Err(e) => {
                        err.get_or_insert(e);
                    }
                }
            }
            if let Some(e) = err {
                report_error(hwnd, e);
            }
        }
        C_LOCATION => util::open_file_location(&tg.path),
        C_SEARCH => util::search_online(&tg.name),
        C_PROPS => util::file_properties(hwnd, &tg.path),
        C_GO_DETAILS => {
            let pid = tg.pids.first().copied().or(tg.service.as_ref().map(|s| s.pid)).unwrap_or(0);
            if pid != 0 {
                set_page(Page::Details);
                select_in(T_DETAILS, Key::Proc(pid));
            }
            return;
        }
        C_GO_SERVICES => {
            let pid = tg.pids.first().copied().unwrap_or(0);
            set_page(Page::Services);
            if let Some(name) = read(|ui| ui.services.iter().find(|s| s.pid == pid).map(|s| s.name.clone())).flatten() {
                select_in(T_SERVICES, Key::Service(name));
            }
            return;
        }
        C_DUMP => {
            if let Some(&pid) = tg.pids.first() {
                unsafe { SetCursor(LoadCursorW(null_mut(), IDC_WAIT)) };
                match actions::create_dump(pid, &tg.name) {
                    Ok(path) => {
                        message(hwnd, &tf("Memory dump saved:\n{0}", &[&path]), MB_OK | MB_ICONINFORMATION);
                    }
                    Err(e) => {
                        report_error(hwnd, e);
                    }
                }
            }
        }
        C_AFFINITY => {
            if let Some(&pid) = tg.pids.first() {
                match actions::get_affinity(pid) {
                    Ok((current, system)) => {
                        let chosen = read(|ui| (ui.theme, ui.dpi)).and_then(|(theme, dpi)| {
                            let fonts = Fonts::new(dpi);
                            let r = affinity::choose(hwnd, &tg.name, current, system, &theme, &fonts, dpi);
                            fonts.destroy();
                            r
                        });
                        if let Some(mask) = chosen {
                            if let Err(e) = actions::set_affinity(pid, mask) {
                                report_error(hwnd, e);
                            }
                        }
                    }
                    Err(e) => {
                        report_error(hwnd, e);
                    }
                }
            }
        }
        C_RESTART_EXPLORER => {
            if let Some(&pid) = tg.pids.first() {
                if let Err(e) = actions::restart_explorer(pid) {
                    report_error(hwnd, e);
                }
            }
        }
        C_START_SVC | C_STOP_SVC | C_RESTART_SVC => {
            if let Some(s) = &tg.service {
                let op = match cmd {
                    C_START_SVC => services::Op::Start,
                    C_STOP_SVC => services::Op::Stop,
                    _ => services::Op::Restart,
                };
                services::control(hwnd, WM_APP_SERVICE_DONE, s.name.clone(), op);
            }
        }
        C_OPEN_SERVICES => util::shell_open("services.msc", ""),
        C_LISTEN_ONLY => {
            with(|ui| ui.net_listen_only = !ui.net_listen_only);
        }
        C_ENABLE | C_DISABLE => {
            if let Some(item) = &tg.startup {
                if let Err(e) = startup::set_enabled(item, cmd == C_ENABLE) {
                    report_error(hwnd, e);
                }
                with(|ui| ui.startup = startup::enumerate());
            }
        }
        C_DISCONNECT | C_SIGNOFF => {
            if let Some(s) = &tg.session {
                let q = if cmd == C_SIGNOFF {
                    tf("Sign off {0}?\n\nAll programs in this session close; unsaved work is lost.", &[&s.user])
                } else {
                    tf("Disconnect {0}?\n\nPrograms keep running, but the session is no longer shown on screen.", &[&s.user])
                };
                if message(hwnd, &q, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES {
                    let r = if cmd == C_SIGNOFF { users::sign_off(s.id) } else { users::disconnect(s.id) };
                    if let Err(e) = r {
                        report_error(hwnd, e);
                    }
                }
            }
        }
        C_MANAGE_USERS => util::shell_open("ms-settings:otherusers", ""),
        c if (C_PRIORITY..C_PRIORITY + 6).contains(&c) => {
            let (label, class, _) = actions::PRIORITIES[(c - C_PRIORITY) as usize];
            if let Some(&pid) = tg.pids.first() {
                let q = tf("Set the priority of {0} to {1}?\n\nAn unsuitable priority can slow down Windows or make it unstable.", &[&tg.name, t(label)]);
                if message(hwnd, &q, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES {
                    if let Err(e) = actions::set_priority(pid, class) {
                        report_error(hwnd, e);
                    }
                }
            }
        }
        _ => {}
    }
    refresh_page(false);
}

struct Menu(HMENU);

impl Menu {
    fn new() -> Menu {
        Menu(unsafe { CreatePopupMenu() })
    }
    fn item(&self, id: u32, text: &'static str, enabled: bool, checked: bool) {
        let t = wide(t(text));
        let flags = MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED } | if checked { MF_CHECKED } else { MF_UNCHECKED };
        unsafe { AppendMenuW(self.0, flags, id as usize, t.as_ptr()) };
    }
    fn sep(&self) {
        unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, null()) };
    }
    fn sub(&self, text: &'static str, sub: Menu) {
        let t = wide(t(text));
        unsafe { AppendMenuW(self.0, MF_POPUP, sub.0 as usize, t.as_ptr()) };
    }
    fn show(self, hwnd: HWND) -> u32 {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
            let cmd = TrackPopupMenu(self.0, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
            DestroyMenu(self.0);
            cmd as u32
        }
    }
}

fn context_menu() {
    use windows_sys::Win32::System::Services::{SERVICE_RUNNING, SERVICE_STOPPED};
    let Some((tg, hwnd, page)) = with(|ui| (target(ui), ui.hwnd, ui.page)) else { return };
    if tg.key.is_none() {
        return;
    }
    let m = Menu::new();
    let has_proc = !tg.pids.is_empty();
    let has_path = !tg.path.is_empty();
    match page {
        Page::Processes => {
            if let Some(e) = tg.expanded {
                m.item(C_TOGGLE, if e { "Collapse" } else { "Expand" }, true, false);
            }
            if tg.window.is_some() {
                m.item(C_SWITCH, "Switch to", true, false);
            }
            m.item(C_END, "End task", has_proc, false);
            if tg.name.eq_ignore_ascii_case("explorer.exe") || tg.name.starts_with("Windows Explorer") {
                m.item(C_RESTART_EXPLORER, "Restart", true, false);
            }
            m.item(C_EFF, "Efficiency mode", has_proc, tg.efficiency);
            m.sep();
            m.item(C_DUMP, "Create memory dump file", tg.pids.len() == 1, false);
            m.sep();
            m.item(C_GO_DETAILS, "Go to details", has_proc, false);
            m.item(C_LOCATION, "Open file location", has_path, false);
            m.item(C_SEARCH, "Search online", true, false);
            m.item(C_PROPS, "Properties", has_path, false);
        }
        Page::Details => {
            m.item(C_END, "End task", has_proc, false);
            m.item(C_TREE, "End process tree", has_proc, false);
            m.item(C_EFF, "Efficiency mode", has_proc, tg.efficiency);
            m.sep();
            let p = Menu::new();
            for (i, (label, _, base)) in actions::PRIORITIES.iter().enumerate() {
                p.item(C_PRIORITY + i as u32, label, true, *base == tg.base_priority);
            }
            m.sub("Set priority", p);
            m.item(C_AFFINITY, "Set affinity", has_proc, false);
            m.sep();
            m.item(C_DUMP, "Create memory dump file", has_proc, false);
            m.sep();
            m.item(C_LOCATION, "Open file location", has_path, false);
            m.item(C_SEARCH, "Search online", true, false);
            m.item(C_PROPS, "Properties", has_path, false);
            m.item(C_GO_SERVICES, "Go to service(s)", has_proc, false);
        }
        Page::Services => {
            let state = tg.service.as_ref().map(|s| s.state);
            m.item(C_START_SVC, "Start", state == Some(SERVICE_STOPPED), false);
            m.item(C_STOP_SVC, "Stop", state == Some(SERVICE_RUNNING), false);
            m.item(C_RESTART_SVC, "Restart", state == Some(SERVICE_RUNNING), false);
            m.sep();
            m.item(C_OPEN_SERVICES, "Open Services", true, false);
            m.item(C_SEARCH, "Search online", true, false);
            m.item(C_GO_DETAILS, "Go to details", tg.service.as_ref().is_some_and(|s| s.pid != 0), false);
        }
        Page::Startup => {
            let enabled = tg.startup.as_ref().is_some_and(|s| s.enabled);
            m.item(if enabled { C_DISABLE } else { C_ENABLE }, if enabled { "Disable" } else { "Enable" }, true, false);
            m.sep();
            m.item(C_LOCATION, "Open file location", has_path, false);
            m.item(C_SEARCH, "Search online", true, false);
            m.item(C_PROPS, "Properties", has_path, false);
        }
        Page::Network => {
            m.item(C_END, "End task", has_proc, false);
            m.item(C_GO_DETAILS, "Go to details", has_proc, false);
            m.sep();
            m.item(C_LOCATION, "Open file location", has_path, false);
            m.item(C_SEARCH, "Search online", true, false);
            m.item(C_PROPS, "Properties", has_path, false);
        }
        Page::Users => {
            if let Some(e) = tg.expanded {
                m.item(C_TOGGLE, if e { "Collapse" } else { "Expand" }, true, false);
            }
            if tg.session.is_some() {
                m.item(C_DISCONNECT, "Disconnect", true, false);
                m.item(C_SIGNOFF, "Sign off", true, false);
                m.sep();
                m.item(C_MANAGE_USERS, "Manage user accounts", true, false);
            } else if has_proc {
                m.item(C_END, "End task", true, false);
                m.item(C_GO_DETAILS, "Go to details", true, false);
            }
        }
        _ => return,
    }
    let cmd = m.show(hwnd);
    if cmd != 0 {
        exec(cmd);
    }
}

fn on_list_notify(t: usize, pnm: *const NMHDR) -> LRESULT {
    let hdr = unsafe { &*pnm };
    match hdr.code {
        LVN_ITEMCHANGED => {
            let nm = unsafe { &*(pnm as *const NMLISTVIEW) };
            if nm.uChanged & LVIF_STATE != 0 && nm.iItem >= 0 {
                let now = nm.uNewState & LVIS_SELECTED != 0;
                let was = nm.uOldState & LVIS_SELECTED != 0;
                if now != was {
                    with(|ui| {
                        let table = &mut ui.tables[t];
                        if now {
                            table.sel = table.rows.get(nm.iItem as usize).map_or(Key::None, |r| r.key.clone());
                        } else if table.rows.get(nm.iItem as usize).is_some_and(|r| r.key == table.sel) {
                            table.sel = Key::None;
                        }
                    });
                    invalidate_main();
                }
            }
        }
        LVN_COLUMNCLICK => {
            let nm = unsafe { &*(pnm as *const NMLISTVIEW) };
            with(|ui| {
                let table = &mut ui.tables[t];
                let c = nm.iSubItem as usize;
                if table.sort == c {
                    table.desc = !table.desc;
                } else {
                    table.sort = c;
                    table.desc = table.cols[c].right;
                }
            });
            refresh_page(false);
        }
        NM_CLICK | NM_DBLCLK => {
            let nm = unsafe { &*(pnm as *const NMITEMACTIVATE) };
            if nm.iItem < 0 {
                return 0;
            }
            let toggle = read(|ui| {
                let table = &ui.tables[t];
                let row = table.rows.get(nm.iItem as usize)?;
                row.expander?;
                if hdr.code == NM_DBLCLK {
                    return Some(true);
                }
                let mut r = rect(LVIR_BOUNDS as i32, 0, 0, 0);
                unsafe { SendMessageW(table.hwnd, LVM_GETITEMRECT, nm.iItem as usize, &mut r as *mut RECT as LPARAM) };
                let rel = nm.ptAction.x - r.left;
                let (pad, chev) = (scale(10, ui.dpi), scale(20, ui.dpi));
                let start = pad + row.indent * chev;
                Some(rel >= start - scale(4, ui.dpi) && rel < start + chev + scale(4, ui.dpi))
            })
            .flatten()
            .unwrap_or(false);
            if toggle {
                exec(C_TOGGLE);
            } else if hdr.code == NM_DBLCLK && t == T_SERVICES {
                exec(C_GO_DETAILS);
            }
        }
        LVN_KEYDOWN => {
            let nm = unsafe { &*(pnm as *const NMLVKEYDOWN) };
            let expanded = with(|ui| target(ui).expanded).flatten();
            match nm.wVKey {
                VK_DELETE if t == T_PROCESSES || t == T_DETAILS => exec(C_END),
                VK_RIGHT if expanded == Some(false) => exec(C_TOGGLE),
                VK_LEFT if expanded == Some(true) => exec(C_TOGGLE),
                VK_RETURN if expanded.is_some() => exec(C_TOGGLE),
                VK_APPS => context_menu(),
                _ => {}
            }
        }
        NM_RCLICK => context_menu(),
        LVN_ODFINDITEMW => return -1,
        _ => {}
    }
    0
}

// ---------- window procedures ----------

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => {
                let dpi = GetDpiForWindow(hwnd);
                DPI.with(|d| d.set(dpi));
                with(|ui| {
                    ui.hwnd = hwnd;
                    if dpi != ui.dpi {
                        ui.fonts.destroy();
                        ui.fonts = Fonts::new(dpi);
                        ui.dpi = dpi;
                    }
                });
                create_tables(hwnd);
                let hinst = GetModuleHandleW(null());
                let mk = |class: &str| CreateWindowExW(0, wide(class).as_ptr(), null(), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 0, 0, hwnd, null_mut(), hinst, null());
                let perf = mk("LightTMPerf");
                let set = mk("LightTMSettings");
                let edit = CreateWindowExW(
                    0,
                    wide("EDIT").as_ptr(),
                    null(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                    0,
                    0,
                    0,
                    0,
                    hwnd,
                    SEARCH_ID as HMENU,
                    hinst,
                    null(),
                );
                set_cue_banner(edit);
                let font = with(|ui| {
                    ui.perf_hwnd = perf;
                    ui.settings_hwnd = set;
                    ui.search_edit = edit;
                    ui.fonts.body
                });
                if let Some(f) = font {
                    SendMessageW(edit, WM_SETFONT, f as WPARAM, 0);
                }
                apply_theme();
                apply_topmost();
                place_children();
                // All measuring happens on a background thread so a hanging Windows data
                // source can never block the window.
                with(|ui| ui.worker = Some(worker::Worker::start(hwnd, WM_APP_SNAPSHOT, ui.settings.interval_ms().unwrap_or(0))));
                if let Some(h) = read(|ui| table_of(ui.page).map(|t| ui.tables[t].hwnd)).flatten() {
                    SetFocus(h);
                }
                0
            }
            WM_SIZE => {
                place_children();
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_GETMINMAXINFO => {
                let mm = &mut *(lparam as *mut MINMAXINFO);
                let dpi = DPI.with(Cell::get);
                mm.ptMinTrackSize = POINT { x: scale(760, dpi), y: scale(520, dpi) };
                0
            }
            WM_PAINT => {
                gfx::paint_buffered(hwnd, |hdc, rc| {
                    with(|ui| paint_main(hdc, rc, ui));
                });
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEMOVE => {
                let (x, y) = ((lparam & 0xffff) as i16 as i32, ((lparam >> 16) & 0xffff) as i16 as i32);
                let changed = with(|ui| {
                    let h = hit_test(ui, x, y);
                    let c = h != ui.hover;
                    ui.hover = h;
                    c
                })
                .unwrap_or(false);
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
                if changed {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_MOUSELEAVE => {
                with(|ui| ui.hover = None);
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_LBUTTONUP => {
                let (x, y) = ((lparam & 0xffff) as i16 as i32, ((lparam >> 16) & 0xffff) as i16 as i32);
                match with(|ui| hit_test(ui, x, y)).flatten() {
                    Some(Hit::Elevate) => restart_as_admin(),
                    Some(Hit::Hamburger) => {
                        with(|ui| {
                            ui.settings.nav_collapsed = !ui.settings.nav_collapsed;
                            ui.settings.save();
                        });
                        place_children();
                        InvalidateRect(hwnd, null(), 0);
                    }
                    Some(Hit::Nav(p)) => set_page(p),
                    Some(Hit::Button(c)) => exec(c),
                    None => {}
                }
                0
            }
            WM_APP_SNAPSHOT => {
                tick();
                0
            }
            WM_NOTIFY => {
                let hdr = &*(lparam as *const NMHDR);
                let id = hdr.idFrom;
                if (TABLE_ID_BASE..TABLE_ID_BASE + 6).contains(&id) {
                    return on_list_notify(id - TABLE_ID_BASE, lparam as *const NMHDR);
                }
                0
            }
            WM_MEASUREITEM => {
                let mis = &mut *(lparam as *mut MEASUREITEMSTRUCT);
                mis.itemHeight = table::row_height(DPI.with(Cell::get));
                1
            }
            WM_DRAWITEM => {
                let dis = &*(lparam as *const DRAWITEMSTRUCT);
                with_ctx(dis.CtlID as usize, |t, ctx| table::draw_row(dis, t, ctx));
                1
            }
            WM_COMMAND => {
                if (wparam & 0xffff) == SEARCH_ID && ((wparam >> 16) & 0xffff) as u32 == EN_CHANGE {
                    let edit = lparam as HWND;
                    let mut buf = [0u16; 256];
                    let n = GetWindowTextW(edit, buf.as_mut_ptr(), 256);
                    let text = String::from_utf16_lossy(&buf[..n as usize]).trim().to_lowercase();
                    let switch = with(|ui| {
                        ui.search = text;
                        ui.page == Page::Performance || ui.page == Page::Settings
                    })
                    .unwrap_or(false);
                    if switch {
                        set_page(Page::Processes);
                    } else {
                        refresh_page(false);
                    }
                }
                0
            }
            WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                read(|ui| {
                    SetTextColor(hdc, ui.theme.text);
                    SetBkColor(hdc, ui.theme.card);
                    ui.edit_brush as LRESULT
                })
                .unwrap_or(0)
            }
            WM_DPICHANGED => {
                let dpi = (wparam & 0xffff) as u32;
                DPI.with(|d| d.set(dpi));
                with(|ui| {
                    ui.dpi = dpi;
                    ui.fonts.destroy();
                    ui.fonts = Fonts::new(dpi);
                    SendMessageW(ui.search_edit, WM_SETFONT, ui.fonts.body as WPARAM, 0);
                });
                create_tables(hwnd);
                let r = &*(lparam as *const RECT);
                SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                apply_theme();
                place_children();
                refresh_page(false);
                0
            }
            WM_SETTINGCHANGE => {
                if lparam != 0 && util::from_wide_ptr(lparam as *const u16) == "ImmersiveColorSet" && read(|ui| ui.settings.theme == 0).unwrap_or(false) {
                    apply_theme();
                }
                0
            }
            WM_APP_SERVICE_DONE => {
                if wparam != 0 {
                    report_error(hwnd, wparam as u32);
                }
                with(|ui| ui.services = ui.svc_list.enumerate());
                refresh_page(false);
                0
            }
            WM_DESTROY => {
                if let Some(s) = read(|ui| ui.settings) {
                    s.save();
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe extern "system" fn perf_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let pt = || ((lparam & 0xffff) as i16 as i32, ((lparam >> 16) & 0xffff) as i16 as i32);
        match msg {
            WM_PAINT => {
                gfx::paint_buffered(hwnd, |hdc, rc| {
                    with(|ui| {
                        let v = perf::View { theme: &ui.theme, fonts: &ui.fonts, dpi: ui.dpi, snap: &ui.snap, hist: &ui.hist, statics: &ui.statics };
                        let (cards, graph) = perf::paint(hdc, rc, &v, &ui.perf);
                        ui.perf.cards = cards;
                        ui.perf.graph = graph;
                    });
                });
                0
            }
            WM_ERASEBKGND => 1,
            WM_LBUTTONDOWN => {
                let (x, y) = pt();
                with(|ui| {
                    if let Some((d, _)) = ui.perf.cards.iter().find(|(_, r)| gfx::contains(r, x, y)) {
                        ui.perf.selected = d.clone();
                        if matches!(d, Dev::Net(_)) {
                            ui.statics.ips = sysinfo::ip_addresses();
                        }
                    }
                });
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_RBUTTONUP => {
                let (x, y) = pt();
                let state = read(|ui| (ui.perf.selected == Dev::Cpu && gfx::contains(&ui.perf.graph, x, y), ui.perf.logical));
                if let Some((true, logical)) = state {
                    let m = Menu::new();
                    let sub = Menu::new();
                    sub.item(C_CPU_OVERALL, "Overall utilization", true, !logical);
                    sub.item(C_CPU_LOGICAL, "Logical processors", true, logical);
                    m.sub("Change graph to", sub);
                    let cmd = m.show(hwnd);
                    if cmd == C_CPU_OVERALL || cmd == C_CPU_LOGICAL {
                        with(|ui| ui.perf.logical = cmd == C_CPU_LOGICAL);
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let pt = || ((lparam & 0xffff) as i16 as i32, ((lparam >> 16) & 0xffff) as i16 as i32);
        match msg {
            WM_PAINT => {
                gfx::paint_buffered(hwnd, |hdc, rc| {
                    with(|ui| {
                        ui.settings_hits = settings::paint(hdc, rc, &ui.settings, &ui.theme, &ui.fonts, ui.dpi, ui.settings_hover);
                    });
                });
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEMOVE => {
                let (x, y) = pt();
                let changed = with(|ui| {
                    let h = ui.settings_hits.iter().find(|(_, r)| gfx::contains(r, x, y)).map(|h| h.0);
                    let c = h != ui.settings_hover;
                    ui.settings_hover = h;
                    c
                })
                .unwrap_or(false);
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
                if changed {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_MOUSELEAVE => {
                with(|ui| ui.settings_hover = None);
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_LBUTTONUP => {
                let (x, y) = pt();
                let choice = with(|ui| {
                    let c = ui.settings_hits.iter().find(|(_, r)| gfx::contains(r, x, y)).map(|h| h.0)?;
                    settings::apply(&mut ui.settings, c);
                    ui.settings.save();
                    Some(c)
                })
                .flatten();
                match choice {
                    Some(Choice::Theme(_)) => apply_theme(),
                    Some(Choice::Language(_)) => apply_language(),
                    Some(Choice::Speed(_)) => restart_timer(),
                    Some(Choice::AlwaysOnTop) => apply_topmost(),
                    _ => {}
                }
                InvalidateRect(hwnd, null(), 0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
