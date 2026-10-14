//! Performance page: device sidebar with mini graphs and a detail panel per
//! device (CPU, Memory, Disk N, network adapters, GPU N).

use std::collections::{BTreeMap, HashMap};

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::HDC;

use crate::gfx::{self, Series, rect};
use crate::sampler::Snapshot;
use crate::sysinfo::{CpuInfo, DiskInfo, GpuAdapter, MemInfo};
use crate::theme::{Fonts, Theme, blend};
use crate::i18n::{t as tr, tf};
use crate::util::*;

pub const HISTORY: usize = 60;

#[derive(Default, Clone)]
pub struct Ring(Vec<f64>);

impl Ring {
    pub fn push(&mut self, v: f64) {
        if self.0.len() == HISTORY {
            self.0.remove(0);
        }
        self.0.push(v);
    }
    pub fn values(&self) -> &[f64] {
        &self.0
    }
    pub fn last(&self) -> f64 {
        self.0.last().copied().unwrap_or(0.0)
    }
    pub fn max(&self) -> f64 {
        self.0.iter().copied().fold(0.0, f64::max)
    }
}

#[derive(Default)]
pub struct GpuHist {
    pub util: Ring,
    pub engines: BTreeMap<String, Ring>,
    pub dedicated: Ring,
    pub shared: Ring,
}

#[derive(Default)]
pub struct History {
    pub cpu: Ring,
    pub per_cpu: Vec<Ring>,
    pub mem: Ring,
    pub disks: HashMap<u32, (Ring, Ring, Ring)>,
    pub nets: HashMap<u32, (Ring, Ring)>,
    pub gpus: HashMap<String, GpuHist>,
}

impl History {
    pub fn push(&mut self, s: &Snapshot) {
        let sys = &s.sys;
        self.cpu.push(sys.cpu);
        self.per_cpu.resize(sys.per_cpu.len(), Ring::default());
        for (r, v) in self.per_cpu.iter_mut().zip(&sys.per_cpu) {
            r.push(*v);
        }
        self.mem.push(sys.mem.used as f64);
        for d in &sys.disks {
            let e = self.disks.entry(d.number).or_default();
            e.0.push(d.active);
            e.1.push(d.read);
            e.2.push(d.write);
        }
        for n in &sys.nets {
            let e = self.nets.entry(n.index).or_default();
            e.0.push(n.rx);
            e.1.push(n.tx);
        }
        for g in &sys.gpus {
            let e = self.gpus.entry(g.luid.clone()).or_default();
            e.util.push(g.util);
            for (k, v) in &g.engines {
                e.engines.entry(k.clone()).or_default().push(*v);
            }
            e.dedicated.push(g.dedicated_used);
            e.shared.push(g.shared_used);
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum Dev {
    Cpu,
    Mem,
    Disk(u32),
    Net(u32),
    Gpu(String),
}

#[derive(Default)]
pub struct Statics {
    pub cpu: CpuInfo,
    pub mem: MemInfo,
    pub gpus: Vec<GpuAdapter>,
    pub disks: HashMap<u32, DiskInfo>,
    pub ips: Vec<(u32, Vec<String>, Vec<String>)>,
}

pub struct PerfState {
    pub selected: Dev,
    pub logical: bool,
    pub cards: Vec<(Dev, RECT)>,
    pub graph: RECT,
}

impl Default for PerfState {
    fn default() -> Self {
        PerfState { selected: Dev::Cpu, logical: false, cards: Vec::new(), graph: rect(0, 0, 0, 0) }
    }
}

const CPU_COLOR: u32 = rgb(17, 125, 187);
const MEM_COLOR: u32 = rgb(139, 18, 174);
const DISK_COLOR: u32 = rgb(77, 166, 12);
const NET_COLOR: u32 = rgb(167, 79, 1);
const GPU_COLOR: u32 = rgb(172, 57, 49);

pub struct View<'a> {
    pub theme: &'a Theme,
    pub fonts: &'a Fonts,
    pub dpi: u32,
    pub snap: &'a Snapshot,
    pub hist: &'a History,
    pub statics: &'a Statics,
}

impl View<'_> {
    fn s(&self, v: i32) -> i32 {
        scale(v, self.dpi)
    }
    fn color(&self, c: u32) -> u32 {
        if self.theme.dark { blend(c, rgb(255, 255, 255), 0.25) } else { c }
    }
    fn graph_bg(&self) -> u32 {
        if self.theme.dark { rgb(28, 28, 28) } else { rgb(255, 255, 255) }
    }
}

fn gpu_index(statics: &Statics, luid: &str) -> Option<usize> {
    statics.gpus.iter().position(|g| g.luid.eq_ignore_ascii_case(luid))
}

pub fn devices(v: &View) -> Vec<Dev> {
    let mut d = vec![Dev::Cpu, Dev::Mem];
    d.extend(v.snap.sys.disks.iter().map(|x| Dev::Disk(x.number)));
    d.extend(v.snap.sys.nets.iter().map(|x| Dev::Net(x.index)));
    d.extend(v.statics.gpus.iter().map(|g| Dev::Gpu(g.luid.clone())));
    d
}

fn dev_color(dev: &Dev) -> u32 {
    match dev {
        Dev::Cpu => CPU_COLOR,
        Dev::Mem => MEM_COLOR,
        Dev::Disk(_) => DISK_COLOR,
        Dev::Net(_) => NET_COLOR,
        Dev::Gpu(_) => GPU_COLOR,
    }
}

/// Rounds a maximum up to a readable graph scale.
fn nice_scale(max: f64, steps: &[f64]) -> f64 {
    steps.iter().copied().find(|&s| s >= max).unwrap_or(*steps.last().unwrap())
}

const BYTE_STEPS: [f64; 10] = [102400.0, 512000.0, 1048576.0, 10485760.0, 104857600.0, 262144000.0, 524288000.0, 1073741824.0, 10737418240.0, 107374182400.0];
const BIT_STEPS: [f64; 10] = [100e3, 500e3, 1e6, 10e6, 100e6, 500e6, 1e9, 10e9, 40e9, 100e9];

fn byte_label(v: f64) -> String {
    if v >= 1073741824.0 { format!("{:.0} GB/s", v / 1073741824.0) } else if v >= 1048576.0 { format!("{:.0} MB/s", v / 1048576.0) } else { format!("{:.0} KB/s", v / 1024.0) }
}

fn bit_label(v: f64) -> String {
    if v >= 1e9 { format!("{:.0} Gbps", v / 1e9) } else if v >= 1e6 { format!("{:.0} Mbps", v / 1e6) } else { format!("{:.0} Kbps", v / 1e3) }
}

fn disk_title(n: u32, letters: &str) -> String {
    let base = tf("Disk {0}", &[&n.to_string()]);
    if letters.is_empty() { base } else { format!("{base} ({letters})") }
}

struct Card {
    title: String,
    line1: String,
    line2: String,
    values: Vec<f64>,
    max: f64,
}

fn card(v: &View, dev: &Dev) -> Card {
    let sys = &v.snap.sys;
    let h = v.hist;
    match dev {
        Dev::Cpu => Card {
            title: tr("CPU").into(),
            line1: format!("{:.0}%  {:.2} GHz", sys.cpu, v.statics.cpu.base_mhz as f64 * sys.cpu_speed_pct / 100.0 / 1000.0),
            line2: String::new(),
            values: h.cpu.values().to_vec(),
            max: 100.0,
        },
        Dev::Mem => Card {
            title: tr("Memory").into(),
            line1: format!(
                "{:.1}/{:.1} GB ({:.0}%)",
                sys.mem.used as f64 / 1073741824.0,
                sys.mem.total as f64 / 1073741824.0,
                sys.mem.used as f64 * 100.0 / sys.mem.total.max(1) as f64
            ),
            line2: String::new(),
            values: h.mem.values().to_vec(),
            max: sys.mem.total as f64,
        },
        Dev::Disk(n) => {
            let d = sys.disks.iter().find(|d| d.number == *n).cloned().unwrap_or_default();
            let info = v.statics.disks.get(n).cloned().unwrap_or_default();
            Card {
                title: disk_title(*n, &d.letters),
                line1: info.kind,
                line2: format!("{:.0}%", d.active),
                values: h.disks.get(n).map(|x| x.0.values().to_vec()).unwrap_or_default(),
                max: 100.0,
            }
        }
        Dev::Net(i) => {
            let n = sys.nets.iter().find(|x| x.index == *i).cloned().unwrap_or_default();
            let hist = h.nets.get(i);
            let max = hist.map_or(0.0, |x| x.0.max().max(x.1.max())) * 8.0;
            let values = hist.map(|x| x.0.values().iter().zip(x.1.values()).map(|(a, b)| (a + b) * 8.0).collect()).unwrap_or_default();
            Card {
                title: if n.wireless { "Wi-Fi".into() } else { "Ethernet".into() },
                line1: n.alias.clone(),
                line2: format!("S: {} R: {}", fmt_bits(n.tx), fmt_bits(n.rx)),
                values,
                max: nice_scale(max, &BIT_STEPS),
            }
        }
        Dev::Gpu(luid) => {
            let idx = gpu_index(v.statics, luid).unwrap_or(0);
            let util = sys.gpus.iter().find(|g| g.luid.eq_ignore_ascii_case(luid)).map_or(0.0, |g| g.util);
            Card {
                title: format!("GPU {idx}"),
                line1: v.statics.gpus.get(idx).map(|g| g.name.clone()).unwrap_or_default(),
                line2: format!("{util:.0}%"),
                values: h.gpus.get(luid).map(|g| g.util.values().to_vec()).unwrap_or_default(),
                max: 100.0,
            }
        }
    }
}

/// Paints the whole Performance page. Returns sidebar card rects for hit testing
/// and the main graph rect (for its context menu).
pub fn paint(hdc: HDC, rc: &RECT, v: &View, state: &PerfState) -> (Vec<(Dev, RECT)>, RECT) {
    let t = v.theme;
    gfx::fill(hdc, rc, t.layer);
    let side_w = v.s(230);
    let mut cards = Vec::new();
    let mut y = rc.top + v.s(4);
    let card_h = v.s(66);
    for dev in devices(v) {
        let r = rect(rc.left + v.s(8), y, rc.left + side_w, y + card_h);
        let c = card(v, &dev);
        if dev == state.selected {
            gfx::round_rect(hdc, &r, v.s(8), t.selected, None);
            let bar = rect(r.left, r.top + v.s(22), r.left + v.s(3), r.bottom - v.s(22));
            gfx::round_rect(hdc, &bar, v.s(3), t.accent, None);
        }
        let color = v.color(dev_color(&dev));
        let g = rect(r.left + v.s(12), r.top + v.s(11), r.left + v.s(76), r.bottom - v.s(11));
        gfx::graph(hdc, &g, color, v.graph_bg(), &[Series { values: &c.values, max: c.max, dashed: false, fill: true }], HISTORY, false, v.dpi);
        let tx = g.right + v.s(12);
        gfx::text(hdc, &c.title, &rect(tx, r.top + v.s(8), r.right - v.s(4), r.top + v.s(28)), v.fonts.body_bold, t.text, gfx::LEFT);
        gfx::text(hdc, &c.line1, &rect(tx, r.top + v.s(27), r.right - v.s(4), r.top + v.s(44)), v.fonts.small, t.text2, gfx::LEFT);
        gfx::text(hdc, &c.line2, &rect(tx, r.top + v.s(43), r.right - v.s(4), r.top + v.s(60)), v.fonts.small, t.text2, gfx::LEFT);
        cards.push((dev, r));
        y += card_h + v.s(2);
    }
    gfx::line(hdc, rc.left + side_w + v.s(12), rc.top, rc.left + side_w + v.s(12), rc.bottom, t.layer_border);

    let panel = rect(rc.left + side_w + v.s(32), rc.top + v.s(8), rc.right - v.s(24), rc.bottom - v.s(12));
    let graph = match &state.selected {
        Dev::Cpu => cpu_panel(hdc, &panel, v, state.logical),
        Dev::Mem => mem_panel(hdc, &panel, v),
        Dev::Disk(n) => disk_panel(hdc, &panel, v, *n),
        Dev::Net(i) => net_panel(hdc, &panel, v, *i),
        Dev::Gpu(l) => gpu_panel(hdc, &panel, v, l),
    };
    (cards, graph)
}

fn header(hdc: HDC, p: &RECT, v: &View, title: &str, subtitle: &str) -> i32 {
    let t = v.theme;
    gfx::text(hdc, title, &rect(p.left, p.top, p.right, p.top + v.s(36)), v.fonts.big, t.text, gfx::LEFT);
    let tw = gfx::text_width(hdc, title, v.fonts.big);
    gfx::text(hdc, subtitle, &rect(p.left + tw + v.s(24), p.top, p.right, p.top + v.s(36)), v.fonts.subtitle, t.text, gfx::RIGHT);
    p.top + v.s(44)
}

/// Graph with labels above ("label" ... "max") and below ("60 seconds" ... "0").
fn graph_block(hdc: HDC, r: &RECT, v: &View, color: u32, label: &str, max_label: &str, series: &[Series], footer: bool) -> RECT {
    let t = v.theme;
    let lh = v.s(18);
    gfx::text(hdc, label, &rect(r.left, r.top, r.right, r.top + lh), v.fonts.small, t.text2, gfx::LEFT);
    gfx::text(hdc, max_label, &rect(r.left, r.top, r.right, r.top + lh), v.fonts.small, t.text2, gfx::RIGHT);
    let bottom = if footer { r.bottom - lh } else { r.bottom };
    let g = rect(r.left, r.top + lh + v.s(2), r.right, bottom);
    gfx::graph(hdc, &g, v.color(color), v.graph_bg(), series, HISTORY, true, v.dpi);
    if footer {
        gfx::text(hdc, tr("60 seconds"), &rect(r.left, bottom, r.right, r.bottom), v.fonts.small, t.text2, gfx::LEFT);
        gfx::text(hdc, "0", &rect(r.left, bottom, r.right, r.bottom), v.fonts.small, t.text2, gfx::RIGHT);
    }
    g
}

/// Big statistics (label above large value) on the left, key/value table on the right.
fn stats(hdc: HDC, r: &RECT, v: &View, big: &[(&str, String)], table: &[(&str, String)]) {
    let t = v.theme;
    let left_w = (r.right - r.left) * 55 / 100;
    let col_w = v.s(150);
    let per_row = ((left_w / col_w).max(1)) as usize;
    let row_h = v.s(56);
    for (i, (label, value)) in big.iter().enumerate() {
        let x = r.left + (i % per_row) as i32 * col_w;
        let y = r.top + (i / per_row) as i32 * row_h;
        if y + row_h > r.bottom + v.s(8) {
            break;
        }
        gfx::text(hdc, label, &rect(x, y, x + col_w - v.s(8), y + v.s(18)), v.fonts.small, t.text2, gfx::LEFT);
        gfx::text(hdc, value, &rect(x, y + v.s(18), x + col_w - v.s(8), y + v.s(48)), v.fonts.big, t.text, gfx::LEFT);
    }
    let tx = r.left + left_w + v.s(16);
    let line_h = v.s(21);
    for (i, (label, value)) in table.iter().enumerate() {
        let y = r.top + i as i32 * line_h;
        if y + line_h > r.bottom + v.s(4) {
            break;
        }
        gfx::text(hdc, label, &rect(tx, y, tx + v.s(150), y + line_h), v.fonts.small, t.text2, gfx::LEFT);
        gfx::text(hdc, value, &rect(tx + v.s(150), y, r.right, y + line_h), v.fonts.small, t.text, gfx::LEFT);
    }
}

fn split(p: &RECT, top: i32, graph_frac: f64) -> (RECT, RECT) {
    let h = p.bottom - top;
    let gh = (h as f64 * graph_frac) as i32;
    (rect(p.left, top, p.right, top + gh), rect(p.left, top + gh + 16, p.right, p.bottom))
}

fn cpu_panel(hdc: HDC, p: &RECT, v: &View, logical: bool) -> RECT {
    let sys = &v.snap.sys;
    let c = &v.statics.cpu;
    let top = header(hdc, p, v, tr("CPU"), &c.name);
    let (gr, sr) = split(p, top, 0.58);
    let g = if logical && !v.hist.per_cpu.is_empty() {
        let n = v.hist.per_cpu.len();
        let w = (gr.right - gr.left) as f64;
        let h = (gr.bottom - gr.top - v.s(36)) as f64;
        let cols = ((n as f64 * w / h).sqrt().ceil() as usize).clamp(1, n);
        let rows = n.div_ceil(cols);
        let lh = v.s(18);
        gfx::text(hdc, tr("% Utilization over 60 seconds"), &rect(gr.left, gr.top, gr.right, gr.top + lh), v.fonts.small, v.theme.text2, gfx::LEFT);
        gfx::text(hdc, "100%", &rect(gr.left, gr.top, gr.right, gr.top + lh), v.fonts.small, v.theme.text2, gfx::RIGHT);
        let area = rect(gr.left, gr.top + lh + v.s(2), gr.right, gr.bottom - lh);
        let gap = v.s(4);
        let cw = (area.right - area.left - gap * (cols as i32 - 1)) / cols as i32;
        let ch = (area.bottom - area.top - gap * (rows as i32 - 1)) / rows as i32;
        for (i, ring) in v.hist.per_cpu.iter().enumerate() {
            let x = area.left + (i % cols) as i32 * (cw + gap);
            let y = area.top + (i / cols) as i32 * (ch + gap);
            gfx::graph(hdc, &rect(x, y, x + cw, y + ch), v.color(CPU_COLOR), v.graph_bg(), &[Series { values: ring.values(), max: 100.0, dashed: false, fill: true }], HISTORY, false, v.dpi);
        }
        area
    } else {
        graph_block(hdc, &gr, v, CPU_COLOR, tr("% Utilization over 60 seconds"), "100%", &[Series { values: v.hist.cpu.values(), max: 100.0, dashed: false, fill: true }], true)
    };
    let speed = c.base_mhz as f64 * sys.cpu_speed_pct / 100.0 / 1000.0;
    let kb = |b: u64| if b >= 1048576 { format!("{:.1} MB", b as f64 / 1048576.0) } else { format!("{} KB", b / 1024) };
    stats(
        hdc,
        &sr,
        v,
        &[
            (tr("Utilization"), format!("{:.0}%", sys.cpu)),
            (tr("Speed"), format!("{speed:.2} GHz")),
            (tr("Processes"), sys.processes.to_string()),
            (tr("Threads"), fmt_thousands(sys.threads)),
            (tr("Handles"), fmt_thousands(sys.handles)),
            (tr("Up time"), fmt_uptime(sys.uptime_ms)),
        ],
        &[
            (tr("Base speed:"), format!("{:.2} GHz", c.base_mhz as f64 / 1000.0)),
            (tr("Sockets:"), c.sockets.to_string()),
            (tr("Cores:"), c.cores.to_string()),
            (tr("Logical processors:"), c.logical.to_string()),
            (tr("Virtualization:"), tr(if c.virtualization { "Enabled" } else { "Disabled" }).into()),
            (tr("L1 cache:"), kb(c.l1)),
            (tr("L2 cache:"), kb(c.l2)),
            (tr("L3 cache:"), kb(c.l3)),
        ],
    );
    g
}

fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / 1073741824.0)
}

fn mem_panel(hdc: HDC, p: &RECT, v: &View) -> RECT {
    let m = &v.snap.sys.mem;
    let s = &v.statics.mem;
    let t = v.theme;
    let top = header(hdc, p, v, tr("Memory"), &gb(s.installed.max(m.total)));
    let (gr, sr) = split(p, top, 0.62);
    let comp_h = v.s(56);
    let graph_r = rect(gr.left, gr.top, gr.right, gr.bottom - comp_h);
    let g = graph_block(hdc, &graph_r, v, MEM_COLOR, tr("Memory usage"), &gb(m.total), &[Series { values: v.hist.mem.values(), max: m.total as f64, dashed: false, fill: true }], false);

    // Memory composition bar: In use | Modified | Standby | Free.
    let lh = v.s(18);
    let bar = rect(gr.left, gr.bottom - comp_h + lh + v.s(6), gr.right, gr.bottom - v.s(4));
    gfx::text(hdc, tr("Memory composition"), &rect(gr.left, gr.bottom - comp_h + v.s(4), gr.right, gr.bottom - comp_h + lh + v.s(4)), v.fonts.small, t.text2, gfx::LEFT);
    let color = v.color(MEM_COLOR);
    let bg = v.graph_bg();
    gfx::fill(hdc, &bar, bg);
    let total = m.total.max(1) as f64;
    let in_use = m.total.saturating_sub(m.standby + m.modified + m.free);
    let mut x = bar.left as f64;
    let w = (bar.right - bar.left) as f64;
    for (bytes, alpha) in [(in_use, 0.45), (m.modified, 0.25), (m.standby, 0.1), (m.free, 0.0)] {
        let seg = w * bytes as f64 / total;
        let r = rect(x as i32, bar.top, (x + seg) as i32, bar.bottom);
        if alpha > 0.0 {
            gfx::fill(hdc, &r, blend(bg, color, alpha));
        }
        gfx::line(hdc, r.right, bar.top, r.right, bar.bottom, color);
        x += seg;
    }
    gfx::frame(hdc, &bar, color);

    let hw_reserved = s.installed.saturating_sub(m.total);
    stats(
        hdc,
        &sr,
        v,
        &[
            (tr("In use (Compressed)"), format!("{} ({})", gb(m.used), if m.compressed >= 1073741824 { gb(m.compressed) } else { format!("{:.0} MB", m.compressed as f64 / 1048576.0) })),
            (tr("Available"), gb(m.available)),
            (tr("Committed"), format!("{:.1}/{:.1} GB", m.committed as f64 / 1073741824.0, m.commit_limit as f64 / 1073741824.0)),
            (tr("Cached"), gb(m.cached)),
            (tr("Paged pool"), format!("{:.0} MB", m.paged_pool as f64 / 1048576.0)),
            (tr("Non-paged pool"), format!("{:.0} MB", m.nonpaged_pool as f64 / 1048576.0)),
        ],
        &[
            (tr("Speed:"), if s.speed_mts > 0 { format!("{} MT/s", s.speed_mts) } else { "—".into() }),
            (tr("Slots used:"), if s.slots_total > 0 { tf("{0} of {1}", &[&s.slots_used.to_string(), &s.slots_total.to_string()]) } else { "—".into() }),
            (tr("Form factor:"), if s.form_factor.is_empty() { "—".into() } else { s.form_factor.clone() }),
            (tr("Hardware reserved:"), format!("{:.0} MB", hw_reserved as f64 / 1048576.0)),
        ],
    );
    g
}

fn disk_panel(hdc: HDC, p: &RECT, v: &View, n: u32) -> RECT {
    let d = v.snap.sys.disks.iter().find(|d| d.number == n).cloned().unwrap_or_default();
    let info = v.statics.disks.get(&n).cloned().unwrap_or_default();
    let title = disk_title(n, &d.letters);
    let top = header(hdc, p, v, &title, &info.model);
    let (gr, sr) = split(p, top, 0.62);
    let empty = (Ring::default(), Ring::default(), Ring::default());
    let h = v.hist.disks.get(&n).unwrap_or(&empty);
    let half = gr.top + (gr.bottom - gr.top) * 55 / 100;
    let g = graph_block(hdc, &rect(gr.left, gr.top, gr.right, half - v.s(6)), v, DISK_COLOR, tr("Active time"), "100%", &[Series { values: h.0.values(), max: 100.0, dashed: false, fill: true }], false);
    let max = nice_scale(h.1.max().max(h.2.max()), &BYTE_STEPS);
    graph_block(
        hdc,
        &rect(gr.left, half, gr.right, gr.bottom),
        v,
        DISK_COLOR,
        tr("Disk transfer rate"),
        &byte_label(max),
        &[Series { values: h.1.values(), max, dashed: false, fill: true }, Series { values: h.2.values(), max, dashed: true, fill: false }],
        true,
    );
    stats(
        hdc,
        &sr,
        v,
        &[
            (tr("Active time"), format!("{:.0}%", d.active)),
            (tr("Average response time"), format!("{:.1} ms", d.response_ms)),
            (tr("Read speed"), fmt_rate_kb(d.read)),
            (tr("Write speed"), fmt_rate_kb(d.write)),
        ],
        &[
            (tr("Capacity:"), if info.capacity > 0 { fmt_size(info.capacity as f64) } else { "—".into() }),
            (tr("System disk:"), tr(if d.letters.to_uppercase().contains("C:") { "Yes" } else { "No" }).into()),
            (tr("Type:"), if info.kind.is_empty() { "—".into() } else { info.kind.clone() }),
        ],
    );
    g
}

fn net_panel(hdc: HDC, p: &RECT, v: &View, index: u32) -> RECT {
    let n = v.snap.sys.nets.iter().find(|x| x.index == index).cloned().unwrap_or_default();
    let title = if n.wireless { "Wi-Fi" } else { "Ethernet" };
    let top = header(hdc, p, v, title, &n.description);
    let (gr, sr) = split(p, top, 0.62);
    let empty = (Ring::default(), Ring::default());
    let h = v.hist.nets.get(&index).unwrap_or(&empty);
    let rx: Vec<f64> = h.0.values().iter().map(|x| x * 8.0).collect();
    let tx: Vec<f64> = h.1.values().iter().map(|x| x * 8.0).collect();
    let max = nice_scale(rx.iter().chain(&tx).copied().fold(0.0, f64::max), &BIT_STEPS);
    let g = graph_block(
        hdc,
        &gr,
        v,
        NET_COLOR,
        tr("Throughput"),
        &bit_label(max),
        &[Series { values: &rx, max, dashed: false, fill: true }, Series { values: &tx, max, dashed: true, fill: false }],
        true,
    );
    let ips = v.statics.ips.iter().find(|x| x.0 == index);
    stats(
        hdc,
        &sr,
        v,
        &[(tr("Send"), fmt_bits(n.tx)), (tr("Receive"), fmt_bits(n.rx))],
        &[
            (tr("Adapter name:"), n.alias.clone()),
            (tr("Connection type:"), if n.wireless { "802.11".into() } else { "Ethernet".into() }),
            (tr("Link speed:"), fmt_link(n.link_bps)),
            (tr("IPv4 address:"), ips.and_then(|x| x.1.first().cloned()).unwrap_or_else(|| "—".into())),
            (tr("IPv6 address:"), ips.and_then(|x| x.2.first().cloned()).unwrap_or_else(|| "—".into())),
        ],
    );
    g
}

fn gpu_panel(hdc: HDC, p: &RECT, v: &View, luid: &str) -> RECT {
    let idx = gpu_index(v.statics, luid).unwrap_or(0);
    let adapter = v.statics.gpus.get(idx).cloned();
    let name = adapter.as_ref().map(|a| a.name.clone()).unwrap_or_default();
    let top = header(hdc, p, v, &format!("GPU {idx}"), &name);
    let (gr, sr) = split(p, top, 0.66);
    let empty = GpuHist::default();
    let h = v.hist.gpus.iter().find(|(k, _)| k.eq_ignore_ascii_case(luid)).map(|x| x.1).unwrap_or(&empty);
    let snap_gpu = v.snap.sys.gpus.iter().find(|g| g.luid.eq_ignore_ascii_case(luid)).cloned().unwrap_or_default();

    // Four engine graphs like Task Manager: 3D, Copy, then video engines, then the rest.
    let rank = |k: &str| match k {
        "3D" => 0,
        "Copy" => 1,
        k if k.starts_with("Video") => 2,
        k if k.starts_with("Compute") => 3,
        _ => 4,
    };
    let mut engines: Vec<(&String, &Ring)> = h.engines.iter().collect();
    engines.sort_by_key(|(k, _)| (rank(k), (*k).clone()));
    engines.truncate(4);
    let mem_h = (gr.bottom - gr.top) * 30 / 100;
    let eng_area = rect(gr.left, gr.top, gr.right, gr.bottom - mem_h - v.s(8));
    let gap = v.s(12);
    let ew = (eng_area.right - eng_area.left - gap) / 2;
    let eh = (eng_area.bottom - eng_area.top - gap) / 2;
    let mut first = rect(0, 0, 0, 0);
    for (i, (name, ring)) in engines.iter().enumerate() {
        let x = eng_area.left + (i % 2) as i32 * (ew + gap);
        let y = eng_area.top + (i / 2) as i32 * (eh + gap);
        let label = format!("{name}   {:.0}%", ring.last());
        let g = graph_block(hdc, &rect(x, y, x + ew, y + eh), v, GPU_COLOR, &label, "", &[Series { values: ring.values(), max: 100.0, dashed: false, fill: true }], false);
        if i == 0 {
            first = g;
        }
    }
    let (ded_total, shared_total) = adapter.as_ref().map_or((0, 0), |a| (a.dedicated, a.shared));
    let my = gr.bottom - mem_h;
    let mw = (gr.right - gr.left - gap) / 2;
    graph_block(hdc, &rect(gr.left, my, gr.left + mw, gr.bottom), v, GPU_COLOR, tr("Dedicated GPU memory usage"), &gb(ded_total), &[Series { values: h.dedicated.values(), max: ded_total as f64, dashed: false, fill: true }], false);
    graph_block(hdc, &rect(gr.left + mw + gap, my, gr.right, gr.bottom), v, GPU_COLOR, tr("Shared GPU memory usage"), &gb(shared_total), &[Series { values: h.shared.values(), max: shared_total as f64, dashed: false, fill: true }], false);
    let gb1 = |b: f64| format!("{:.1}", b / 1073741824.0);
    stats(
        hdc,
        &sr,
        v,
        &[
            (tr("Utilization"), format!("{:.0}%", snap_gpu.util)),
            (tr("Dedicated GPU memory"), format!("{}/{} GB", gb1(snap_gpu.dedicated_used), gb1(ded_total as f64))),
            (tr("Shared GPU memory"), format!("{}/{} GB", gb1(snap_gpu.shared_used), gb1(shared_total as f64))),
            (tr("GPU Memory"), format!("{}/{} GB", gb1(snap_gpu.dedicated_used + snap_gpu.shared_used), gb1((ded_total + shared_total) as f64))),
        ],
        &[("Adapter LUID:", luid.to_string())],
    );
    first
}
