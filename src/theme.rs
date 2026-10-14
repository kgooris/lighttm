//! Windows 11 look: light/dark palette, accent colour, fonts, dark title bar
//! and dark context menus.

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::util::{reg_dword, rgb, scale, wide};

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    /// Window background (navigation, top bar).
    pub bg: u32,
    /// Content layer background (pages, tables).
    pub layer: u32,
    pub layer_border: u32,
    pub text: u32,
    pub text2: u32,
    pub hover: u32,
    pub pressed: u32,
    pub selected: u32,
    pub row_sel: u32,
    pub grid: u32,
    pub accent: u32,
    pub heat_lo: u32,
    pub heat_hi: u32,
    pub card: u32,
}

impl Theme {
    pub fn new(dark: bool) -> Theme {
        let accent = accent_color();
        if dark {
            Theme {
                dark,
                bg: rgb(32, 32, 32),
                layer: rgb(39, 39, 39),
                layer_border: rgb(24, 24, 24),
                text: rgb(255, 255, 255),
                text2: rgb(170, 170, 170),
                hover: rgb(45, 45, 45),
                pressed: rgb(52, 52, 52),
                selected: rgb(45, 45, 45),
                row_sel: rgb(66, 66, 66),
                grid: rgb(70, 70, 70),
                accent,
                heat_lo: rgb(58, 50, 26),
                heat_hi: rgb(150, 82, 10),
                card: rgb(45, 45, 45),
            }
        } else {
            Theme {
                dark,
                bg: rgb(243, 243, 243),
                layer: rgb(250, 250, 250),
                layer_border: rgb(229, 229, 229),
                text: rgb(26, 26, 26),
                text2: rgb(96, 96, 96),
                hover: rgb(234, 234, 234),
                pressed: rgb(224, 224, 224),
                selected: rgb(234, 234, 234),
                row_sel: rgb(217, 234, 251),
                grid: rgb(218, 218, 218),
                accent,
                heat_lo: rgb(255, 244, 196),
                heat_hi: rgb(255, 170, 64),
                card: rgb(255, 255, 255),
            }
        }
    }

    /// Heat-map shading like Task Manager: pale at 0, saturated at `t` = 1.
    pub fn heat(&self, t: f64) -> u32 {
        blend(self.heat_lo, self.heat_hi, t.clamp(0.0, 1.0).sqrt())
    }
}

pub fn blend(a: u32, b: u32, t: f64) -> u32 {
    let ch = |c: u32, s: u32| ((c >> s) & 0xff) as f64;
    let mix = |s: u32| (ch(a, s) + (ch(b, s) - ch(a, s)) * t).round() as u32;
    mix(0) | mix(8) << 8 | mix(16) << 16
}

pub fn system_prefers_dark() -> bool {
    reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(0)
}

fn accent_color() -> u32 {
    // Stored as 0xAABBGGRR, which matches COLORREF once alpha is dropped.
    reg_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\DWM", "AccentColor")
        .map(|c| c & 0x00ff_ffff)
        .unwrap_or(rgb(0, 120, 212))
}

/// Dark caption + caption colour matching our background.
pub fn apply_window_theme(hwnd: HWND, t: &Theme) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    let dark: i32 = t.dark as i32;
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as _, (&dark as *const i32).cast(), 4);
        DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as _, (&t.bg as *const u32).cast(), 4);
    }
    set_menu_dark(t.dark);
}

/// Undocumented uxtheme exports (ordinals 135/136) that make popup menus dark.
/// Silently ignored if missing.
fn set_menu_dark(dark: bool) {
    unsafe {
        let name = wide("uxtheme.dll");
        let lib = LoadLibraryW(name.as_ptr());
        if lib.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(lib, 135usize as *const u8) {
            let set_preferred_app_mode: extern "system" fn(i32) -> i32 = core::mem::transmute(f);
            set_preferred_app_mode(if dark { 2 } else { 3 }); // ForceDark / ForceLight
        }
        if let Some(f) = GetProcAddress(lib, 136usize as *const u8) {
            let flush_menu_themes: extern "system" fn() = core::mem::transmute(f);
            flush_menu_themes();
        }
    }
}

pub struct Fonts {
    pub body: HFONT,
    pub body_bold: HFONT,
    pub small: HFONT,
    pub title: HFONT,
    pub subtitle: HFONT,
    pub big: HFONT,
    pub icons: HFONT,
    pub icons_small: HFONT,
}

fn make_font(face: &str, px: i32, weight: i32, dpi: u32) -> HFONT {
    let f = wide(face);
    unsafe {
        CreateFontW(
            -scale(px, dpi),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            f.as_ptr(),
        )
    }
}

/// True when Windows really provides `face` (GDI silently substitutes missing fonts).
fn font_installed(face: &str) -> bool {
    unsafe {
        let font = make_font(face, 12, 400, 96);
        let dc = GetDC(core::ptr::null_mut());
        let old = SelectObject(dc, font as HGDIOBJ);
        let mut buf = [0u16; 64];
        let n = GetTextFaceW(dc, buf.len() as i32, buf.as_mut_ptr());
        SelectObject(dc, old);
        ReleaseDC(core::ptr::null_mut(), dc);
        DeleteObject(font as HGDIOBJ);
        n > 0 && String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]).eq_ignore_ascii_case(face)
    }
}

/// Uses the Windows 11 fonts when present, else their Windows 10 equivalents.
/// Fonts are only referenced from the system, never shipped with LightTM.
fn pick(preferred: &'static str, fallback: &'static str) -> &'static str {
    if font_installed(preferred) { preferred } else { fallback }
}

impl Fonts {
    pub fn new(dpi: u32) -> Fonts {
        let text = pick("Segoe UI Variable Text", "Segoe UI");
        let display = pick("Segoe UI Variable Display", "Segoe UI");
        let icon_face = pick("Segoe Fluent Icons", "Segoe MDL2 Assets");
        Fonts {
            body: make_font(text, 14, 400, dpi),
            body_bold: make_font(text, 14, 600, dpi),
            small: make_font(text, 12, 400, dpi),
            title: make_font(display, 20, 600, dpi),
            subtitle: make_font(display, 16, 600, dpi),
            big: make_font(display, 22, 400, dpi),
            icons: make_font(icon_face, 16, 400, dpi),
            icons_small: make_font(icon_face, 10, 400, dpi),
        }
    }

    pub fn destroy(&self) {
        for f in [self.body, self.body_bold, self.small, self.title, self.subtitle, self.big, self.icons, self.icons_small] {
            unsafe { DeleteObject(f as HGDIOBJ) };
        }
    }
}

/// Window theme for list views/headers so scrollbars and headers follow the theme.
pub fn theme_list(list: HWND, header: HWND, dark: bool) {
    use windows_sys::Win32::UI::Controls::SetWindowTheme;
    let lv = wide(if dark { "DarkMode_Explorer" } else { "Explorer" });
    let hd = wide(if dark { "DarkMode_ItemsView" } else { "ItemsView" });
    unsafe {
        SetWindowTheme(list, lv.as_ptr(), core::ptr::null());
        if !header.is_null() {
            SetWindowTheme(header, hd.as_ptr(), core::ptr::null());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn font_detection() {
        assert!(super::font_installed("Segoe UI"));
        assert!(!super::font_installed("No Such Font LightTM"));
    }
}
