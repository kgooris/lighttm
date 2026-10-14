//! Turns raw snapshots into per-interval rates: processes, CPU, memory,
//! disks, network adapters and GPUs.

use std::collections::{BTreeMap, HashMap};

use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetActiveProcessorCount;

use crate::etw::NetMonitor;
use crate::ntdll;
use crate::pdh::{Counter, Query};
use crate::sysinfo;

#[derive(Clone)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub session: u32,
    pub create_time: i64,
    pub cpu: f64,
    pub mem: u64,
    pub io: f64,
    /// Bytes/s; `None` when per-process network monitoring is unavailable.
    pub net: Option<f64>,
    pub gpu: f64,
    pub threads: u32,
    pub handles: u32,
    pub base_priority: i32,
    pub suspended: bool,
    /// Accumulated CPU time (100 ns units).
    pub cpu_time: u64,
}

#[derive(Clone, Default)]
pub struct Disk {
    pub instance: String,
    pub number: u32,
    pub letters: String,
    pub active: f64,
    pub read: f64,
    pub write: f64,
    pub response_ms: f64,
}

#[derive(Clone, Default)]
pub struct Net {
    pub index: u32,
    pub alias: String,
    pub description: String,
    pub wireless: bool,
    pub link_bps: u64,
    pub rx: f64,
    pub tx: f64,
}

#[derive(Clone, Default)]
pub struct Gpu {
    pub luid: String,
    pub util: f64,
    /// Engine type ("3D", "Copy", "VideoDecode", ...) → utilization.
    pub engines: BTreeMap<String, f64>,
    pub dedicated_used: f64,
    pub shared_used: f64,
}

#[derive(Clone, Default)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub committed: u64,
    pub commit_limit: u64,
    pub cached: u64,
    pub modified: u64,
    pub standby: u64,
    pub free: u64,
    pub paged_pool: u64,
    pub nonpaged_pool: u64,
    pub compressed: u64,
}

#[derive(Clone, Default)]
pub struct System {
    pub cpu: f64,
    pub cpu_speed_pct: f64,
    pub per_cpu: Vec<f64>,
    pub mem: Memory,
    pub disks: Vec<Disk>,
    pub nets: Vec<Net>,
    pub gpus: Vec<Gpu>,
    pub processes: usize,
    pub threads: u64,
    pub handles: u64,
    pub uptime_ms: u64,
    pub net_per_process: bool,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub procs: Vec<Proc>,
    pub sys: System,
}

struct Prev {
    create_time: i64,
    cpu_time: u64,
    io_bytes: u64,
}

struct Counters {
    query: Query,
    cpu: Option<Counter>,
    cpu_perf: Option<Counter>,
    per_cpu: Option<Counter>,
    disk_idle: Option<Counter>,
    disk_read: Option<Counter>,
    disk_write: Option<Counter>,
    disk_resp: Option<Counter>,
    gpu_engine: Option<Counter>,
    gpu_dedicated: Option<Counter>,
    gpu_shared: Option<Counter>,
    mem_modified: Option<Counter>,
    mem_standby: [Option<Counter>; 3],
    mem_free: Option<Counter>,
}

pub struct Sampler {
    buf: Vec<u64>,
    pdh_buf: Vec<u64>,
    prev: HashMap<u32, Prev>,
    prev_net: HashMap<u32, (u64, u64)>,
    prev_qpc: i64,
    qpc_freq: i64,
    ncpu: u32,
    counters: Option<Counters>,
    net_monitor: Option<NetMonitor>,
}

impl Sampler {
    pub fn new() -> Self {
        let mut freq = 0i64;
        unsafe { QueryPerformanceFrequency(&mut freq) };
        let ncpu = unsafe { GetActiveProcessorCount(0xffff) }.max(1);
        let counters = Query::new().map(|q| Counters {
            // % Processor Utility is frequency-scaled, matching the CPU % Windows shows
            // in its own tools.
            cpu: q
                .add(r"\Processor Information(_Total)\% Processor Utility")
                .or_else(|| q.add(r"\Processor(_Total)\% Processor Time")),
            cpu_perf: q.add(r"\Processor Information(_Total)\% Processor Performance"),
            per_cpu: q
                .add(r"\Processor Information(*)\% Processor Utility")
                .or_else(|| q.add(r"\Processor Information(*)\% Processor Time")),
            disk_idle: q.add(r"\PhysicalDisk(*)\% Idle Time"),
            disk_read: q.add(r"\PhysicalDisk(*)\Disk Read Bytes/sec"),
            disk_write: q.add(r"\PhysicalDisk(*)\Disk Write Bytes/sec"),
            disk_resp: q.add(r"\PhysicalDisk(*)\Avg. Disk sec/Transfer"),
            gpu_engine: q.add(r"\GPU Engine(*)\Utilization Percentage"),
            gpu_dedicated: q.add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            gpu_shared: q.add(r"\GPU Adapter Memory(*)\Shared Usage"),
            mem_modified: q.add(r"\Memory\Modified Page List Bytes"),
            mem_standby: [
                q.add(r"\Memory\Standby Cache Reserve Bytes"),
                q.add(r"\Memory\Standby Cache Normal Priority Bytes"),
                q.add(r"\Memory\Standby Cache Core Bytes"),
            ],
            mem_free: q.add(r"\Memory\Free & Zero Page List Bytes"),
            query: q,
        });
        Sampler {
            buf: Vec::new(),
            pdh_buf: Vec::new(),
            prev: HashMap::new(),
            prev_net: HashMap::new(),
            prev_qpc: 0,
            qpc_freq: freq,
            ncpu,
            counters,
            net_monitor: NetMonitor::start(),
        }
    }

    pub fn sample(&mut self) -> Snapshot {
        let mut now = 0i64;
        unsafe { QueryPerformanceCounter(&mut now) };
        let elapsed = if self.prev_qpc != 0 { (now - self.prev_qpc) as f64 / self.qpc_freq as f64 } else { 0.0 };
        self.prev_qpc = now;

        let mut sys = System { uptime_ms: unsafe { GetTickCount64() }, ..Default::default() };
        let mut gpu_by_pid: HashMap<u32, f64> = HashMap::new();
        if let Some(c) = &self.counters {
            c.query.collect();
            let buf = &mut self.pdh_buf;
            sys.cpu = c.cpu.as_ref().and_then(Counter::value).unwrap_or(0.0).clamp(0.0, 100.0);
            sys.cpu_speed_pct = c.cpu_perf.as_ref().and_then(Counter::value).unwrap_or(0.0);
            if let Some(ctr) = &c.per_cpu {
                // Instances look like "0,7"; skip "_Total" and "0,_Total".
                let mut cores: Vec<((u32, u32), f64)> = ctr
                    .array(buf)
                    .into_iter()
                    .filter_map(|(name, v)| {
                        let (g, i) = name.split_once(',')?;
                        Some(((g.parse().ok()?, i.parse().ok()?), v.clamp(0.0, 100.0)))
                    })
                    .collect();
                cores.sort_by_key(|(k, _)| *k);
                sys.per_cpu = cores.into_iter().map(|(_, v)| v).collect();
            }
            sys.disks = disks(c, buf);
            sys.gpus = gpus(c, buf, &mut gpu_by_pid);
            let val = |c: &Option<Counter>| c.as_ref().and_then(Counter::value).unwrap_or(0.0) as u64;
            sys.mem.modified = val(&c.mem_modified);
            sys.mem.standby = c.mem_standby.iter().map(val).sum();
            sys.mem.free = val(&c.mem_free);
        }

        let mut ms: MEMORYSTATUSEX = unsafe { core::mem::zeroed() };
        ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut ms) } != 0 {
            sys.mem.total = ms.ullTotalPhys;
            sys.mem.available = ms.ullAvailPhys;
            sys.mem.used = ms.ullTotalPhys - ms.ullAvailPhys;
        }
        let mut pi: PERFORMANCE_INFORMATION = unsafe { core::mem::zeroed() };
        if unsafe { GetPerformanceInfo(&mut pi, size_of::<PERFORMANCE_INFORMATION>() as u32) } != 0 {
            let page = pi.PageSize as u64;
            sys.mem.committed = pi.CommitTotal as u64 * page;
            sys.mem.commit_limit = pi.CommitLimit as u64 * page;
            sys.mem.paged_pool = pi.KernelPaged as u64 * page;
            sys.mem.nonpaged_pool = pi.KernelNonpaged as u64 * page;
        }
        sys.mem.cached = sys.mem.standby + sys.mem.modified;

        // Network adapters (system-wide).
        let mut next_net = HashMap::new();
        for i in sysinfo::net_ifaces() {
            let (mut rx, mut tx) = (0.0, 0.0);
            if let Some(&(prx, ptx)) = self.prev_net.get(&i.index).filter(|_| elapsed > 0.0) {
                rx = i.rx.saturating_sub(prx) as f64 / elapsed;
                tx = i.tx.saturating_sub(ptx) as f64 / elapsed;
            }
            next_net.insert(i.index, (i.rx, i.tx));
            sys.nets.push(Net { index: i.index, alias: i.alias, description: i.description, wireless: i.wireless, link_bps: i.link_bps, rx, tx });
        }
        self.prev_net = next_net;

        // Processes.
        sys.net_per_process = self.net_monitor.is_some();
        let net_bytes = if self.net_monitor.is_some() { NetMonitor::take() } else { HashMap::new() };
        let procs = ntdll::processes(&mut self.buf);
        let mut next = HashMap::with_capacity(procs.len());
        let mut out = Vec::with_capacity(procs.len());
        for p in procs {
            sys.threads += p.threads as u64;
            sys.handles += p.handles as u64;
            if p.name.eq_ignore_ascii_case("Memory Compression") {
                sys.mem.compressed = p.private_ws;
            }
            if p.pid == 0 {
                continue; // System Idle Process is hidden, like in Task Manager
            }
            let (mut cpu, mut io) = (0.0, 0.0);
            if elapsed > 0.0 {
                if let Some(old) = self.prev.get(&p.pid).filter(|o| o.create_time == p.create_time) {
                    let dcpu = p.cpu_time.saturating_sub(old.cpu_time) as f64; // 100 ns units
                    // Scale by the frequency ratio so the per-process sum tracks the
                    // utility-based total, like Task Manager.
                    let scale = if sys.cpu_speed_pct > 0.0 { sys.cpu_speed_pct / 100.0 } else { 1.0 };
                    cpu = (dcpu / (elapsed * 1e7 * self.ncpu as f64) * 100.0 * scale).clamp(0.0, 100.0);
                    io = p.io_bytes.saturating_sub(old.io_bytes) as f64 / elapsed;
                }
            }
            next.insert(p.pid, Prev { create_time: p.create_time, cpu_time: p.cpu_time, io_bytes: p.io_bytes });
            let net = sys
                .net_per_process
                .then(|| if elapsed > 0.0 { net_bytes.get(&p.pid).copied().unwrap_or(0) as f64 / elapsed } else { 0.0 });
            out.push(Proc {
                pid: p.pid,
                ppid: p.ppid,
                session: p.session,
                create_time: p.create_time,
                cpu,
                mem: p.private_ws,
                io,
                net,
                gpu: gpu_by_pid.get(&p.pid).copied().unwrap_or(0.0),
                threads: p.threads,
                handles: p.handles,
                base_priority: p.base_priority,
                suspended: p.suspended,
                cpu_time: p.cpu_time,
                name: p.name,
            });
        }
        self.prev = next;
        sys.processes = out.len();
        Snapshot { procs: out, sys }
    }
}

fn disks(c: &Counters, buf: &mut Vec<u64>) -> Vec<Disk> {
    let mut map: BTreeMap<String, Disk> = BTreeMap::new();
    let mut put = |ctr: &Option<Counter>, f: &dyn Fn(&mut Disk, f64), buf: &mut Vec<u64>| {
        if let Some(ctr) = ctr {
            for (name, v) in ctr.array(buf) {
                if name == "_Total" {
                    continue;
                }
                let d = map.entry(name.clone()).or_insert_with(|| {
                    let (num, letters) = name.split_once(' ').unwrap_or((&name, ""));
                    Disk { number: num.parse().unwrap_or(0), letters: letters.trim().to_string(), instance: name.clone(), ..Default::default() }
                });
                f(d, v);
            }
        }
    };
    put(&c.disk_idle, &|d, v| d.active = (100.0 - v).clamp(0.0, 100.0), buf);
    put(&c.disk_read, &|d, v| d.read = v, buf);
    put(&c.disk_write, &|d, v| d.write = v, buf);
    put(&c.disk_resp, &|d, v| d.response_ms = v * 1000.0, buf);
    let mut v: Vec<Disk> = map.into_values().collect();
    v.sort_by_key(|d| d.number);
    v
}

/// Instance names look like `pid_1234_luid_0x0_0xD1A3_phys_0_eng_3_engtype_3D`.
/// Like Task Manager: usage is summed per engine; the busiest engine is the GPU
/// (or process) value.
fn gpus(c: &Counters, buf: &mut Vec<u64>, by_pid: &mut HashMap<u32, f64>) -> Vec<Gpu> {
    let mut adapters: BTreeMap<String, Gpu> = BTreeMap::new();
    let adapter_of = |name: &str| -> Option<String> {
        let start = name.find("luid_")?;
        let rest = &name[start..];
        // luid_0xHHHHHHHH_0xLLLLLLLL
        Some(rest.get(..26)?.to_ascii_uppercase().replace("LUID_0X", "luid_0x").replace("_0X", "_0x"))
    };
    if let Some(ctr) = &c.gpu_engine {
        let items = ctr.array(buf);
        let mut per_engine: HashMap<String, (String, String, f64)> = HashMap::new(); // engine id → (adapter, type, sum)
        let mut per_pid_engine: HashMap<(u32, String), f64> = HashMap::new();
        for (name, v) in &items {
            let Some(rest) = name.strip_prefix("pid_") else { continue };
            let Some((pid, rest)) = rest.split_once('_') else { continue };
            let Ok(pid) = pid.parse::<u32>() else { continue };
            let (engine, kind) = rest.split_once("_engtype_").unwrap_or((rest, ""));
            let Some(adapter) = adapter_of(engine) else { continue };
            let e = per_engine.entry(engine.to_string()).or_insert_with(|| (adapter, kind.to_string(), 0.0));
            e.2 += v;
            *per_pid_engine.entry((pid, engine.to_string())).or_default() += v;
        }
        for ((pid, _), v) in per_pid_engine {
            let e = by_pid.entry(pid).or_default();
            *e = e.max(v.min(100.0));
        }
        for (_, (adapter, kind, v)) in per_engine {
            let g = adapters.entry(adapter.clone()).or_insert_with(|| Gpu { luid: adapter, ..Default::default() });
            let v = v.min(100.0);
            let k = g.engines.entry(if kind.is_empty() { "Other".into() } else { kind }).or_default();
            *k = k.max(v);
            g.util = g.util.max(v);
        }
    }
    for (ctr, dedicated) in [(&c.gpu_dedicated, true), (&c.gpu_shared, false)] {
        if let Some(ctr) = ctr {
            for (name, v) in ctr.array(buf) {
                let Some(adapter) = adapter_of(&name) else { continue };
                let g = adapters.entry(adapter.clone()).or_insert_with(|| Gpu { luid: adapter, ..Default::default() });
                if dedicated { g.dedicated_used += v } else { g.shared_used += v }
            }
        }
    }
    adapters.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_plausible() {
        let mut s = Sampler::new();
        let _ = s.sample();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let snap = s.sample();
        let me = std::process::id();
        let own = snap.procs.iter().find(|r| r.pid == me).expect("own process listed");
        assert!(own.mem > 0 && own.threads > 0);
        let t = &snap.sys;
        assert!(t.mem.total > t.mem.used && t.mem.used > 0);
        let cpu_sum: f64 = snap.procs.iter().map(|r| r.cpu).sum();
        assert!(cpu_sum <= 100.5, "per-process CPU sums to {cpu_sum}");
        println!(
            "procs={} cpu={:.1} speed={:.0}% cores={} cpu_sum={cpu_sum:.1} mem used={:.1}GB standby={:.1}GB modified={:.2}GB free={:.1}GB compressed={:.0}MB",
            t.processes, t.cpu, t.cpu_speed_pct, t.per_cpu.len(), t.mem.used as f64 / 1e9,
            t.mem.standby as f64 / 1e9, t.mem.modified as f64 / 1e9, t.mem.free as f64 / 1e9, t.mem.compressed as f64 / 1e6
        );
        for d in &t.disks {
            println!("disk {} [{}] active={:.1}% r={:.0} w={:.0} resp={:.2}ms", d.number, d.letters, d.active, d.read, d.write, d.response_ms);
        }
        for n in &t.nets {
            println!("net {} ({}) rx={:.0} tx={:.0} link={}", n.alias, n.description, n.rx, n.tx, n.link_bps);
        }
        for g in &t.gpus {
            println!("gpu {} util={:.1} engines={:?} ded={:.0}MB", g.luid, g.util, g.engines.keys().collect::<Vec<_>>(), g.dedicated_used / 1e6);
        }
        println!("net per process: {}", t.net_per_process);
    }

    #[test]
    fn other_sources() {
        let svcs = crate::services::ServiceList::new().enumerate();
        let running = svcs.iter().filter(|s| s.state == 4).count();
        println!("services={} running={} sample={:?}", svcs.len(), running, svcs.iter().take(3).map(|s| (&s.name, &s.display, s.pid, &s.group)).collect::<Vec<_>>());
        assert!(svcs.len() > 50);
        for it in crate::startup::enumerate() {
            println!("startup {:<30} pub={:<25} enabled={} path={}", it.name, it.publisher, it.enabled, it.path);
        }
        let sessions = crate::users::sessions();
        println!("sessions {:?}", sessions.iter().map(|s| (s.id, &s.user, s.active)).collect::<Vec<_>>());
        assert!(!sessions.is_empty());
        let wins = crate::procmeta::app_windows();
        println!("app windows {}", wins.len());
        let mut meta = crate::procmeta::MetaCache::new();
        let snap = Sampler::new().sample();
        let mut with_path = 0;
        for p in &snap.procs {
            if !meta.get(p.pid, p.create_time).path.is_empty() {
                with_path += 1;
            }
        }
        let me = snap.procs.iter().find(|p| p.pid == std::process::id()).unwrap();
        let m = meta.get(me.pid, me.create_time).clone();
        println!("procs={} with_path={} icons={} self: user={} arch={} eff={} path={}", snap.procs.len(), with_path, meta.icons.len(), m.user, m.arch, m.efficiency, m.path);
        assert!(!m.user.is_empty() && !m.path.is_empty());
        let explorer = snap.procs.iter().find(|p| p.name.eq_ignore_ascii_case("explorer.exe"));
        if let Some(e) = explorer {
            let em = meta.get(e.pid, e.create_time).clone();
            println!("explorer desc={} company={} window={}", em.description, em.company, wins.contains_key(&e.pid));
        }
        let suspended: Vec<&str> = snap.procs.iter().filter(|p| p.suspended).map(|p| p.name.as_str()).collect();
        println!("suspended: {suspended:?}");
    }

    #[test]
    fn static_info() {
        let c = sysinfo::cpu_info();
        println!("cpu {} {}MHz sockets={} cores={} logical={} L1={} L2={} L3={} virt={}", c.name, c.base_mhz, c.sockets, c.cores, c.logical, c.l1, c.l2, c.l3, c.virtualization);
        assert!(c.cores > 0 && c.logical >= c.cores);
        let m = sysinfo::mem_info();
        println!("mem installed={} speed={} slots={}/{} {}", m.installed, m.speed_mts, m.slots_used, m.slots_total, m.form_factor);
        for g in sysinfo::gpu_adapters() {
            println!("gpu adapter {} {} ded={}MB", g.name, g.luid, g.dedicated / 1048576);
        }
        let d = sysinfo::disk_info(0);
        println!("disk0 {} {}GB {}", d.model, d.capacity / 1_000_000_000, d.kind);
        println!("ips {:?}", sysinfo::ip_addresses().iter().filter(|x| !x.1.is_empty()).collect::<Vec<_>>());
        println!("bios post ms {:?}", sysinfo::firmware_post_ms());
    }
}
