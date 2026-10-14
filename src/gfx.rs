//! Drawing helpers: GDI for text and flat shapes, GDI+ for anti-aliased graphs.

use core::ptr::null_mut;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;


pub fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

pub fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub fn fill(hdc: HDC, r: &RECT, color: u32) {
    unsafe {
        SetDCBrushColor(hdc, color);
        FillRect(hdc, r, GetStockObject(DC_BRUSH) as HBRUSH);
    }
}

pub fn round_rect(hdc: HDC, r: &RECT, radius: i32, fill_color: u32, border: Option<u32>) {
    unsafe {
        let old_brush = SelectObject(hdc, GetStockObject(DC_BRUSH));
        let old_pen = SelectObject(hdc, GetStockObject(DC_PEN));
        SetDCBrushColor(hdc, fill_color);
        SetDCPenColor(hdc, border.unwrap_or(fill_color));
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
    }
}

pub fn line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, color: u32) {
    unsafe {
        let old = SelectObject(hdc, GetStockObject(DC_PEN));
        SetDCPenColor(hdc, color);
        MoveToEx(hdc, x1, y1, null_mut());
        LineTo(hdc, x2, y2);
        SelectObject(hdc, old);
    }
}

pub fn text(hdc: HDC, s: &str, r: &RECT, font: HFONT, color: u32, flags: u32) {
    // An empty Vec's pointer is dangling; DrawTextW reads it even for length 0.
    if s.is_empty() {
        return;
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut rc = *r;
    unsafe {
        let old = SelectObject(hdc, font as HGDIOBJ);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        DrawTextW(hdc, w.as_ptr() as *mut u16, w.len() as i32, &mut rc, flags | DT_NOPREFIX);
        SelectObject(hdc, old);
    }
}

pub fn text_width(hdc: HDC, s: &str, font: HFONT) -> i32 {
    if s.is_empty() {
        return 0;
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut size = SIZE { cx: 0, cy: 0 };
    unsafe {
        let old = SelectObject(hdc, font as HGDIOBJ);
        GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &mut size);
        SelectObject(hdc, old);
    }
    size.cx
}

pub const LEFT: u32 = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
pub const RIGHT: u32 = DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
pub const CENTER: u32 = DT_CENTER | DT_VCENTER | DT_SINGLELINE;

/// Flicker-free painting: draw into a memory bitmap and blit once.
pub fn paint_buffered(hwnd: HWND, draw: impl FnOnce(HDC, &RECT)) {
    unsafe {
        let mut ps: PAINTSTRUCT = core::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc: RECT = core::mem::zeroed();
        windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right.max(1), rc.bottom.max(1));
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old = SelectObject(mem, bmp as HGDIOBJ);
        draw(mem, &rc);
        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
    }
}

// ---------- GDI+ ----------

pub fn gdiplus_start() {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    let mut token = 0usize;
    unsafe {
        GdiplusStartup(&mut token, &input, null_mut());
    }
}

fn argb(color: u32, alpha: u8) -> u32 {
    let (r, g, b) = (color & 0xff, (color >> 8) & 0xff, (color >> 16) & 0xff);
    (alpha as u32) << 24 | r << 16 | g << 8 | b
}

pub struct Graphics(*mut GpGraphics);

impl Graphics {
    pub fn new(hdc: HDC) -> Graphics {
        let mut g = null_mut();
        unsafe {
            GdipCreateFromHDC(hdc, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        }
        Graphics(g)
    }

    pub fn fill_polygon(&self, pts: &[PointF], color: u32, alpha: u8) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(argb(color, alpha), &mut brush);
            GdipFillPolygon(self.0, brush as *mut GpBrush, pts.as_ptr(), pts.len() as i32, FillModeAlternate);
            GdipDeleteBrush(brush as *mut GpBrush);
        }
    }

    pub fn lines(&self, pts: &[PointF], color: u32, width: f32, dashed: bool) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(argb(color, 255), width, UnitPixel, &mut pen);
            if dashed {
                GdipSetPenDashStyle(pen, DashStyleDash);
            }
            GdipDrawLines(self.0, pen, pts.as_ptr(), pts.len() as i32);
            GdipDeletePen(pen);
        }
    }

    pub fn ellipse(&self, x: f32, y: f32, w: f32, h: f32, fill: Option<u32>, border: Option<(u32, f32)>) {
        unsafe {
            if let Some(c) = fill {
                let mut brush = null_mut();
                GdipCreateSolidFill(argb(c, 255), &mut brush);
                GdipFillEllipse(self.0, brush as *mut GpBrush, x, y, w, h);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            if let Some((c, width)) = border {
                let mut pen = null_mut();
                GdipCreatePen1(argb(c, 255), width, UnitPixel, &mut pen);
                GdipDrawEllipse(self.0, pen, x, y, w, h);
                GdipDeletePen(pen);
            }
        }
    }

    /// Pill shape (fully rounded rectangle), used for toggle switches.
    pub fn pill(&self, x: f32, y: f32, w: f32, h: f32, fill: Option<u32>, border: Option<(u32, f32)>) {
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(FillModeAlternate, &mut path);
            GdipAddPathArc(path, x, y, h, h, 90.0, 180.0);
            GdipAddPathArc(path, x + w - h, y, h, h, 270.0, 180.0);
            GdipClosePathFigure(path);
            if let Some(c) = fill {
                let mut brush = null_mut();
                GdipCreateSolidFill(argb(c, 255), &mut brush);
                GdipFillPath(self.0, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            if let Some((c, width)) = border {
                let mut pen = null_mut();
                GdipCreatePen1(argb(c, 255), width, UnitPixel, &mut pen);
                GdipDrawPath(self.0, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.0) };
    }
}

pub struct Series<'a> {
    pub values: &'a [f64],
    /// Value that maps to the top of the graph.
    pub max: f64,
    pub dashed: bool,
    pub fill: bool,
}

/// Task Manager style graph: tinted background, 10×10 grid, filled area + line,
/// newest sample on the right. `capacity` is the number of samples across.
pub fn graph(hdc: HDC, r: &RECT, color: u32, bg: u32, series: &[Series], capacity: usize, grid: bool, dpi: u32) {
    fill(hdc, r, bg);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w < 4.0 || h < 4.0 {
        return;
    }
    let g = Graphics::new(hdc);
    let grid_color = crate::theme::blend(bg, color, 0.18);
    if grid {
        for i in 1..10 {
            let y = r.top + (h * i as f32 / 10.0) as i32;
            line(hdc, r.left, y, r.right, y, grid_color);
            let x = r.left + (w * i as f32 / 10.0) as i32;
            line(hdc, x, r.top, x, r.bottom, grid_color);
        }
    }
    let lw = (dpi as f32 / 96.0).max(1.0);
    for s in series {
        let n = s.values.len().min(capacity);
        if n < 2 || s.max <= 0.0 {
            continue;
        }
        let step = w / (capacity.max(2) - 1) as f32;
        let start = s.values.len() - n;
        let pts: Vec<PointF> = (0..n)
            .map(|i| {
                let v = (s.values[start + i] / s.max).clamp(0.0, 1.0) as f32;
                PointF { X: r.left as f32 + w - (n - 1 - i) as f32 * step, Y: r.top as f32 + h - v * (h - 1.0) }
            })
            .collect();
        if s.fill {
            let mut poly = pts.clone();
            poly.push(PointF { X: pts[n - 1].X, Y: r.bottom as f32 });
            poly.push(PointF { X: pts[0].X, Y: r.bottom as f32 });
            g.fill_polygon(&poly, color, 0x30);
        }
        g.lines(&pts, color, lw, s.dashed);
    }
    drop(g);
    frame(hdc, r, color);
}

pub fn frame(hdc: HDC, r: &RECT, color: u32) {
    unsafe {
        SetDCBrushColor(hdc, color);
        FrameRect(hdc, r, GetStockObject(DC_BRUSH) as HBRUSH);
    }
}

pub fn draw_icon(hdc: HDC, icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON, x: i32, y: i32, size: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx};
    unsafe {
        DrawIconEx(hdc, x, y, icon, size, size, 0, null_mut(), DI_NORMAL);
    }
}

pub fn glyph(hdc: HDC, code: u16, r: &RECT, font: HFONT, color: u32) {
    let s = [code];
    let mut rc = *r;
    unsafe {
        let old = SelectObject(hdc, font as HGDIOBJ);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        DrawTextW(hdc, s.as_ptr() as *mut u16, 1, &mut rc, CENTER | DT_NOPREFIX);
        SelectObject(hdc, old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws text (including empty strings), glyphs and a graph into an off-screen bitmap.
    #[test]
    fn drawing_does_not_crash() {
        gdiplus_start();
        unsafe {
            let screen = GetDC(null_mut());
            let hdc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, 400, 200);
            SelectObject(hdc, bmp as HGDIOBJ);
            let fonts = crate::theme::Fonts::new(96);
            let r = rect(0, 0, 400, 30);
            for s in ["", "Processes", "\u{2013}", "A very long text that will certainly need an ellipsis at the end of the cell"] {
                text(hdc, s, &rect(0, 0, 60, 20), fonts.body, 0, LEFT);
                text(hdc, s, &r, fonts.title, 0, RIGHT);
                let _ = text_width(hdc, s, fonts.body);
            }
            glyph(hdc, 0xE700, &r, fonts.icons, 0);
            let values = [0.0, 50.0, 100.0, 25.0];
            graph(hdc, &rect(0, 40, 300, 190), 0x00ff0000, 0x00ffffff, &[Series { values: &values, max: 100.0, dashed: false, fill: true }], 60, true, 96);
            fonts.destroy();
            DeleteDC(hdc);
            DeleteObject(bmp as HGDIOBJ);
            ReleaseDC(null_mut(), screen);
        }
    }
}
