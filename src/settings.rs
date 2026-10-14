//! Settings page and persistence (HKCU\Software\LightTM).

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::gfx::{self, Graphics, rect};
use crate::i18n::{LANGUAGES, t};
use crate::theme::{Fonts, Theme};
use crate::util::{reg_dword, reg_set_dword, scale};

const KEY: &str = r"Software\LightTM";

#[derive(Clone, Copy, PartialEq)]
pub struct Settings {
    /// 0 = system, 1 = light, 2 = dark
    pub theme: u32,
    /// Index into the navigation pages.
    pub start_page: u32,
    /// 0 = high, 1 = normal, 2 = low, 3 = paused
    pub speed: u32,
    pub always_on_top: bool,
    pub minimize_on_use: bool,
    pub nav_collapsed: bool,
    /// 0 = follow Windows, 1..=6 = i18n::LANGUAGES index + 1
    pub language: u32,
}

impl Settings {
    pub fn load() -> Settings {
        let get = |name: &str, default: u32| reg_dword(HKEY_CURRENT_USER, KEY, name).unwrap_or(default);
        Settings {
            theme: get("Theme", 0).min(2),
            start_page: get("StartPage", 0).min(6),
            speed: get("UpdateSpeed", 1).min(3),
            always_on_top: get("AlwaysOnTop", 0) != 0,
            minimize_on_use: get("MinimizeOnUse", 0) != 0,
            nav_collapsed: get("NavCollapsed", 0) != 0,
            language: get("Language", 0).min(LANGUAGES.len() as u32),
        }
    }

    pub fn save(&self) {
        for (name, v) in [
            ("Theme", self.theme),
            ("StartPage", self.start_page),
            ("UpdateSpeed", self.speed),
            ("AlwaysOnTop", self.always_on_top as u32),
            ("MinimizeOnUse", self.minimize_on_use as u32),
            ("NavCollapsed", self.nav_collapsed as u32),
            ("Language", self.language),
        ] {
            reg_set_dword(HKEY_CURRENT_USER, KEY, name, v);
        }
    }

    pub fn interval_ms(&self) -> Option<u32> {
        [Some(500), Some(1000), Some(4000), None][self.speed as usize]
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Choice {
    Theme(u32),
    Language(u32),
    StartPage(u32),
    Speed(u32),
    AlwaysOnTop,
    MinimizeOnUse,
}

struct Group {
    title: &'static str,
    description: &'static str,
    options: Vec<(&'static str, Choice)>,
    toggles: bool,
}

fn groups() -> Vec<Group> {
    vec![
        Group {
            title: "App theme",
            description: "Select which app theme to display",
            options: vec![("Use system setting", Choice::Theme(0)), ("Light", Choice::Theme(1)), ("Dark", Choice::Theme(2))],
            toggles: false,
        },
        Group {
            title: "Language",
            description: "Select the display language",
            options: std::iter::once(("Use system setting", Choice::Language(0)))
                .chain(LANGUAGES.iter().enumerate().map(|(i, l)| (*l, Choice::Language(i as u32 + 1))))
                .collect(),
            toggles: false,
        },
        Group {
            title: "Default start page",
            description: "Select the page you see when LightTM opens",
            options: vec![
                ("Processes", Choice::StartPage(0)),
                ("Performance", Choice::StartPage(1)),
                ("Startup apps", Choice::StartPage(2)),
                ("Users", Choice::StartPage(3)),
                ("Details", Choice::StartPage(4)),
                ("Services", Choice::StartPage(5)),
                ("Network", Choice::StartPage(6)),
            ],
            toggles: false,
        },
        Group {
            title: "Real time update speed",
            description: "How often the data refreshes",
            options: vec![("High (0.5 s)", Choice::Speed(0)), ("Normal (1 s)", Choice::Speed(1)), ("Low (4 s)", Choice::Speed(2)), ("Paused", Choice::Speed(3))],
            toggles: false,
        },
        Group {
            title: "Window management",
            description: "",
            options: vec![("Always on top", Choice::AlwaysOnTop), ("Minimize on use", Choice::MinimizeOnUse)],
            toggles: true,
        },
    ]
}

fn is_on(s: &Settings, c: Choice) -> bool {
    match c {
        Choice::Theme(v) => s.theme == v,
        Choice::Language(v) => s.language == v,
        Choice::StartPage(v) => s.start_page == v,
        Choice::Speed(v) => s.speed == v,
        Choice::AlwaysOnTop => s.always_on_top,
        Choice::MinimizeOnUse => s.minimize_on_use,
    }
}

pub fn apply(s: &mut Settings, c: Choice) {
    match c {
        Choice::Theme(v) => s.theme = v,
        Choice::Language(v) => s.language = v,
        Choice::StartPage(v) => s.start_page = v,
        Choice::Speed(v) => s.speed = v,
        Choice::AlwaysOnTop => s.always_on_top = !s.always_on_top,
        Choice::MinimizeOnUse => s.minimize_on_use = !s.minimize_on_use,
    }
}

/// Paints the settings cards; returns clickable option rects.
pub fn paint(hdc: HDC, rc: &RECT, s: &Settings, theme: &Theme, fonts: &Fonts, dpi: u32, hover: Option<Choice>) -> Vec<(Choice, RECT)> {
    let sc = |v: i32| scale(v, dpi);
    gfx::fill(hdc, rc, theme.layer);
    let mut hits = Vec::new();
    let mut y = rc.top + sc(4);
    let left = rc.left + sc(24);
    let right = rc.right - sc(24);
    for g in groups() {
        // Lay options out left to right, wrapping when needed.
        let mut positions = Vec::new();
        let (mut ox, mut oy) = (left + sc(16), sc(52));
        for (label, c) in &g.options {
            let label: &'static str = t(label);
            let w = gfx::text_width(hdc, label, fonts.body) + if g.toggles { sc(64) } else { sc(40) };
            if ox + w > right - sc(16) && ox > left + sc(16) {
                ox = left + sc(16);
                oy += sc(34);
            }
            positions.push((ox, oy, w, label, *c));
            ox += w + sc(28);
        }
        let card_h = oy + sc(44);
        let card = rect(left, y, right, y + card_h);
        gfx::round_rect(hdc, &card, sc(8), theme.card, Some(theme.layer_border));
        gfx::text(hdc, t(g.title), &rect(left + sc(16), y + sc(10), right, y + sc(30)), fonts.body_bold, theme.text, gfx::LEFT);
        gfx::text(hdc, t(g.description), &rect(left + sc(16), y + sc(29), right, y + sc(46)), fonts.small, theme.text2, gfx::LEFT);
        for (x, oy, w, label, c) in positions {
            let r = rect(x - sc(6), y + oy - sc(4), x + w, y + oy + sc(28));
            if hover == Some(c) {
                gfx::round_rect(hdc, &r, sc(6), theme.hover, None);
            }
            let cy = y + oy + sc(12);
            let on = is_on(s, c);
            let gp = Graphics::new(hdc);
            if g.toggles {
                let (tw, th) = (sc(40) as f32, sc(20) as f32);
                let (tx, ty) = (x as f32, cy as f32 - th / 2.0);
                if on {
                    gp.pill(tx, ty, tw, th, Some(theme.accent), None);
                    gp.ellipse(tx + tw - th + 4.0, ty + 4.0, th - 8.0, th - 8.0, Some(crate::util::rgb(255, 255, 255)), None);
                } else {
                    gp.pill(tx, ty, tw, th, None, Some((theme.text2, 1.0)));
                    gp.ellipse(tx + 4.0, ty + 4.0, th - 8.0, th - 8.0, Some(theme.text2), None);
                }
            } else {
                let d = sc(18) as f32;
                let (rx, ry) = (x as f32, cy as f32 - d / 2.0);
                if on {
                    gp.ellipse(rx, ry, d, d, Some(theme.accent), None);
                    let inner = d * 0.45;
                    gp.ellipse(rx + (d - inner) / 2.0, ry + (d - inner) / 2.0, inner, inner, Some(crate::util::rgb(255, 255, 255)), None);
                } else {
                    gp.ellipse(rx, ry, d, d, None, Some((theme.text2, 1.0)));
                }
            }
            drop(gp);
            let tx = x + if g.toggles { sc(50) } else { sc(26) };
            gfx::text(hdc, label, &rect(tx, cy - sc(12), x + w, cy + sc(12)), fonts.body, theme.text, gfx::LEFT);
            hits.push((c, r));
        }
        y += card_h + sc(12);
    }
    let note = t("LightTM — a lightweight Task Manager. Per-process network data needs administrator rights.");
    gfx::text(hdc, note, &rect(left, y + sc(4), right, y + sc(24)), fonts.small, theme.text2, gfx::LEFT);
    hits
}
