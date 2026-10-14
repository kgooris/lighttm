//! Row building for the table pages (Processes, Users, Details, Services,
//! Startup apps) and the target of context-menu / toolbar commands.

use std::collections::HashMap;

use windows_sys::Win32::Foundation::HWND;

use crate::sampler::Proc;
use crate::table::{Column, Key, Row, SortVal, Table};
use crate::i18n::t;
use crate::util::*;
use crate::{Page, Ui};

pub const T_PROCESSES: usize = 0;
pub const T_USERS: usize = 1;
pub const T_DETAILS: usize = 2;
pub const T_SERVICES: usize = 3;
pub const T_STARTUP: usize = 4;
pub const T_NETWORK: usize = 5;

const fn col(title: &'static str, width: i32, right: bool) -> Column {
    Column { title, width, right }
}

pub fn make_tables() -> Vec<Table> {
    vec![
        Table::new(
            vec![
                col("Name", 300, false),
                col("Status", 120, false),
                col("CPU", 80, true),
                col("Memory", 100, true),
                col("Disk", 90, true),
                col("Network", 90, true),
                col("GPU", 80, true),
            ],
            0,
            false,
        ),
        Table::new(
            vec![
                col("User", 280, false),
                col("Status", 120, false),
                col("CPU", 80, true),
                col("Memory", 100, true),
                col("Disk", 90, true),
                col("Network", 90, true),
                col("GPU", 80, true),
            ],
            0,
            false,
        ),
        Table::new(
            vec![
                col("Name", 220, false),
                col("PID", 70, true),
                col("Status", 110, false),
                col("User name", 120, false),
                col("CPU", 60, true),
                col("Memory (private working set)", 190, true),
                col("Architecture", 100, false),
                col("Listening ports", 200, false),
                col("Description", 280, false),
            ],
            0,
            false,
        ),
        Table::new(
            vec![col("Name", 200, false), col("PID", 70, true), col("Description", 320, false), col("Status", 100, false), col("Group", 160, false)],
            0,
            false,
        ),
        Table::new(vec![col("Name", 300, false), col("Publisher", 240, false), col("Status", 110, false), col("Startup impact", 130, false)], 0, false),
        Table::new(
            vec![
                col("Process", 240, false),
                col("PID", 70, true),
                col("Protocol", 80, false),
                col("Local address", 200, false),
                col("Local port", 90, true),
                col("Remote address", 200, false),
                col("Remote port", 100, true),
                col("State", 130, false),
            ],
            0,
            false,
        ),
    ]
}

pub fn table_of(page: Page) -> Option<usize> {
    match page {
        Page::Processes => Some(T_PROCESSES),
        Page::Users => Some(T_USERS),
        Page::Details => Some(T_DETAILS),
        Page::Services => Some(T_SERVICES),
        Page::Startup => Some(T_STARTUP),
        Page::Network => Some(T_NETWORK),
        _ => None,
    }
}

fn matches(search: &str, fields: &[&str]) -> bool {
    search.is_empty() || fields.iter().any(|f| f.to_lowercase().contains(search))
}

/// Cells and heat for the shared resource columns (CPU, Memory, Disk, Network, GPU).
struct Usage {
    cpu: f64,
    mem: u64,
    io: f64,
    net: Option<f64>,
    gpu: f64,
}

impl Usage {
    fn of(procs: &[&Proc]) -> Usage {
        let mut u = Usage { cpu: 0.0, mem: 0, io: 0.0, net: None, gpu: 0.0 };
        for p in procs {
            u.cpu += p.cpu;
            u.mem += p.mem;
            u.io += p.io;
            if let Some(n) = p.net {
                u.net = Some(u.net.unwrap_or(0.0) + n);
            }
            u.gpu += p.gpu;
        }
        u.cpu = u.cpu.min(100.0);
        u.gpu = u.gpu.min(100.0);
        u
    }

    fn fill(&self, row: &mut Row, first: usize, total_mem: u64, net_available: bool) {
        let net = match self.net {
            Some(n) => fmt_bits(n).replace("0 Kbps", "0 Mbps"),
            None if net_available => "0 Mbps".into(),
            None => "–".into(),
        };
        let cells = [fmt_pct(self.cpu), fmt_mb(self.mem), fmt_rate(self.io), net, fmt_pct(self.gpu)];
        let heat = [
            self.cpu / 30.0,
            self.mem as f64 / (total_mem.max(1) as f64 / 10.0),
            self.io / (5.0 * 1048576.0),
            self.net.unwrap_or(0.0) / (1048576.0),
            self.gpu / 30.0,
        ];
        for (i, (c, h)) in cells.into_iter().zip(heat).enumerate() {
            row.cells[first + i] = c;
            row.heat[first + i] = Some(h);
        }
        row.sort.extend([SortVal::N(self.cpu), SortVal::N(self.mem as f64), SortVal::N(self.io), SortVal::N(self.net.unwrap_or(0.0)), SortVal::N(self.gpu)]);
    }
}

fn resource_totals(ui: &Ui) -> Vec<String> {
    let s = &ui.snap.sys;
    let disk = s.disks.iter().map(|d| d.active).fold(0.0, f64::max);
    let link: u64 = s.nets.iter().map(|n| n.link_bps).sum();
    let net = if link > 0 { s.nets.iter().map(|n| (n.rx + n.tx) * 8.0).sum::<f64>() * 100.0 / link as f64 } else { 0.0 };
    let gpu = s.gpus.iter().filter(|g| ui.statics.gpus.iter().any(|a| a.luid.eq_ignore_ascii_case(&g.luid))).map(|g| g.util).fold(0.0, f64::max);
    vec![
        format!("{:.0}%", s.cpu),
        format!("{:.0}%", s.mem.used as f64 * 100.0 / s.mem.total.max(1) as f64),
        format!("{disk:.0}%"),
        format!("{net:.0}%"),
        format!("{gpu:.0}%"),
    ]
}

pub fn rebuild(ui: &mut Ui, t: usize) {
    match t {
        T_PROCESSES => processes(ui),
        T_USERS => users(ui),
        T_DETAILS => details(ui),
        T_SERVICES => services(ui),
        T_STARTUP => startup(ui),
        T_NETWORK => network(ui),
        _ => {}
    }
}

fn status_text(procs: &[&Proc], hung: bool, efficiency: bool) -> String {
    if !procs.is_empty() && procs.iter().all(|p| p.suspended) {
        t("Suspended").into()
    } else if hung {
        t("Not responding").into()
    } else if efficiency {
        t("Efficiency mode").into()
    } else {
        String::new()
    }
}

struct Group {
    key: String,
    name: String,
    category: u8,
    members: Vec<usize>,
    icon: usize,
}

fn processes(ui: &mut Ui) {
    let search = ui.search.clone();
    let windir = format!("{}\\", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase());
    let mut by_pid_services: HashMap<u32, Vec<String>> = HashMap::new();
    for s in &ui.services {
        if s.pid != 0 {
            by_pid_services.entry(s.pid).or_default().push(s.display.clone());
        }
    }
    let mut groups: Vec<Group> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut names: Vec<String> = Vec::with_capacity(ui.snap.procs.len());
    for (i, p) in ui.snap.procs.iter().enumerate() {
        let m = ui.meta.get(p.pid, p.create_time).clone();
        let lname = p.name.to_lowercase();
        let svchost = lname == "svchost.exe";
        let display = if svchost {
            match by_pid_services.get(&p.pid) {
                Some(s) if s.len() == 1 => format!("{}: {}", t("Service Host"), s[0]),
                Some(s) => format!("{}: {} ({})", t("Service Host"), s[0], s.len()),
                None => t("Service Host").into(),
            }
        } else if !m.description.is_empty() {
            m.description.clone()
        } else {
            p.name.clone()
        };
        names.push(display.clone());
        if !matches(&search, &[&display, &p.name, &m.company, &p.pid.to_string()]) {
            continue;
        }
        let key = if svchost {
            format!("pid:{}", p.pid)
        } else if !m.path.is_empty() {
            m.path.to_lowercase()
        } else {
            lname
        };
        let category = if ui.windows.contains_key(&p.pid) {
            0
        } else if m.path.is_empty() || m.path.to_lowercase().starts_with(&windir) {
            2
        } else {
            1
        };
        match index.get(&key) {
            Some(&g) => {
                groups[g].members.push(i);
                groups[g].category = groups[g].category.min(category);
            }
            None => {
                index.insert(key.clone(), groups.len());
                groups.push(Group { key, name: display, category, members: vec![i], icon: m.icon });
            }
        }
    }

    let total_mem = ui.snap.sys.mem.total;
    let net_available = ui.snap.sys.net_per_process;
    let mut out = Vec::new();
    let mut app_groups = HashMap::new();
    let table = &ui.tables[T_PROCESSES];
    for (cat, title) in [(0u8, t("Apps")), (1, t("Background processes")), (2, t("Windows processes"))] {
        let mut rows: Vec<(Row, Vec<Row>)> = Vec::new();
        for g in groups.iter().filter(|g| g.category == cat) {
            let procs: Vec<&Proc> = g.members.iter().map(|&i| &ui.snap.procs[i]).collect();
            let hung = procs.iter().any(|p| ui.windows.get(&p.pid).is_some_and(|w| w.hung));
            let eff = procs.iter().any(|p| ui.meta.get(p.pid, p.create_time).efficiency);
            let multi = procs.len() > 1;
            let key = if multi { Key::App(g.key.clone()) } else { Key::Proc(procs[0].pid) };
            let name = if multi { format!("{} ({})", g.name, procs.len()) } else { g.name.clone() };
            let mut row = Row::new(key, vec![String::new(); 7]);
            row.cells[0] = name;
            row.cells[1] = status_text(&procs, hung, eff);
            row.icon = Some(g.icon);
            row.sort = vec![SortVal::S(g.name.to_lowercase()), SortVal::S(row.cells[1].clone())];
            Usage::of(&procs).fill(&mut row, 2, total_mem, net_available);
            let expanded = multi && ui.expanded.contains(&g.key);
            if multi {
                row.expander = Some(expanded);
                app_groups.insert(g.key.clone(), procs.iter().map(|p| p.pid).collect::<Vec<u32>>());
            }
            let mut children = Vec::new();
            if expanded {
                for &i in &g.members {
                    let p = &ui.snap.procs[i];
                    let m = ui.meta.get(p.pid, p.create_time);
                    let mut c = Row::new(Key::Proc(p.pid), vec![String::new(); 7]);
                    c.cells[0] = ui.windows.get(&p.pid).map(|w| w.title.clone()).unwrap_or_else(|| names[i].clone());
                    c.cells[1] = status_text(&[p], ui.windows.get(&p.pid).is_some_and(|w| w.hung), m.efficiency);
                    c.icon = Some(m.icon);
                    c.indent = 1;
                    c.sort = vec![SortVal::S(c.cells[0].to_lowercase()), SortVal::S(c.cells[1].clone())];
                    Usage::of(&[p]).fill(&mut c, 2, total_mem, net_available);
                    children.push(c);
                }
                table.sort_rows(&mut children);
            }
            rows.push((row, children));
        }
        if rows.is_empty() {
            continue;
        }
        let mut header = Row::new(Key::Section(cat), vec![format!("{title} ({})", rows.len())]);
        header.section = true;
        out.push(header);
        let mut parents: Vec<Row> = rows.iter().map(|(r, _)| r.clone()).collect();
        table.sort_rows(&mut parents);
        let mut by_key: HashMap<String, Vec<Row>> = rows.into_iter().map(|(r, c)| (format!("{:?}", r.key), c)).collect();
        for p in parents {
            let children = by_key.remove(&format!("{:?}", p.key)).unwrap_or_default();
            out.push(p);
            out.extend(children);
        }
    }
    ui.app_groups = app_groups;
    let mut totals = vec![String::new(); 2];
    totals.extend(resource_totals(ui));
    let t = &mut ui.tables[T_PROCESSES];
    t.rows = out;
    t.totals = totals;
}

fn users(ui: &mut Ui) {
    let search = ui.search.clone();
    let total_mem = ui.snap.sys.mem.total;
    let net_available = ui.snap.sys.net_per_process;
    let mut out = Vec::new();
    let sessions = ui.sessions.clone();
    let mut parents = Vec::new();
    let mut kids: HashMap<u32, Vec<Row>> = HashMap::new();
    for s in &sessions {
        let procs: Vec<&Proc> = ui.snap.procs.iter().filter(|p| p.session == s.id).collect();
        if !matches(&search, &[&s.user]) && !procs.iter().any(|p| matches(&search, &[&p.name])) {
            continue;
        }
        let mut row = Row::new(Key::Session(s.id), vec![String::new(); 7]);
        row.cells[0] = format!("{} ({})", s.user, procs.len());
        row.cells[1] = if s.active { String::new() } else { t("Disconnected").into() };
        row.sort = vec![SortVal::S(s.user.to_lowercase()), SortVal::S(row.cells[1].clone())];
        Usage::of(&procs).fill(&mut row, 2, total_mem, net_available);
        let expanded = ui.expanded_users.contains(&s.id);
        row.expander = Some(expanded);
        if expanded {
            let mut children = Vec::new();
            for p in &procs {
                let m = ui.meta.get(p.pid, p.create_time);
                let mut c = Row::new(Key::Proc(p.pid), vec![String::new(); 7]);
                c.cells[0] = if m.description.is_empty() { p.name.clone() } else { m.description.clone() };
                c.icon = Some(m.icon);
                c.indent = 1;
                c.sort = vec![SortVal::S(c.cells[0].to_lowercase()), SortVal::S(String::new())];
                Usage::of(&[*p]).fill(&mut c, 2, total_mem, net_available);
                children.push(c);
            }
            ui.tables[T_USERS].sort_rows(&mut children);
            kids.insert(s.id, children);
        }
        parents.push(row);
    }
    ui.tables[T_USERS].sort_rows(&mut parents);
    for p in parents {
        let id = if let Key::Session(id) = p.key { id } else { 0 };
        out.push(p);
        out.extend(kids.remove(&id).unwrap_or_default());
    }
    let mut totals = vec![String::new(); 2];
    totals.extend(resource_totals(ui));
    let t = &mut ui.tables[T_USERS];
    t.rows = out;
    t.totals = totals;
}

fn details(ui: &mut Ui) {
    let search = ui.search.clone();
    let mut rows = Vec::new();
    for p in &ui.snap.procs {
        let m = ui.meta.get(p.pid, p.create_time).clone();
        if !matches(&search, &[&p.name, &m.description, &m.user, &p.pid.to_string()]) {
            continue;
        }
        let hung = ui.windows.get(&p.pid).is_some_and(|w| w.hung);
        let status = t(if p.suspended { "Suspended" } else if hung { "Not responding" } else { "Running" });
        let mut r = Row::new(
            Key::Proc(p.pid),
            vec![
                p.name.clone(),
                p.pid.to_string(),
                status.into(),
                m.user.clone(),
                format!("{:02.0}", p.cpu.round()),
                format!("{} K", fmt_thousands(p.mem / 1024)),
                m.arch.to_string(),
                ui.listening.get(&p.pid).cloned().unwrap_or_default(),
                m.description.clone(),
            ],
        );
        r.icon = Some(m.icon);
        r.sort = vec![
            SortVal::S(p.name.to_lowercase()),
            SortVal::N(p.pid as f64),
            SortVal::S(status.into()),
            SortVal::S(m.user.to_lowercase()),
            SortVal::N(p.cpu),
            SortVal::N(p.mem as f64),
            SortVal::S(m.arch.into()),
            SortVal::S(ui.listening.get(&p.pid).cloned().unwrap_or_default()),
            SortVal::S(m.description.to_lowercase()),
        ];
        rows.push(r);
    }
    ui.tables[T_DETAILS].sort_rows(&mut rows);
    ui.tables[T_DETAILS].rows = rows;
}

fn services(ui: &mut Ui) {
    let search = ui.search.clone();
    let mut rows = Vec::new();
    for s in &ui.services {
        let pid = if s.pid != 0 { s.pid.to_string() } else { String::new() };
        if !matches(&search, &[&s.name, &s.display, &s.group, &pid]) {
            continue;
        }
        let state = t(crate::services::state_name(s.state));
        let mut r = Row::new(Key::Service(s.name.clone()), vec![s.name.clone(), pid, s.display.clone(), state.into(), s.group.clone()]);
        r.sort = vec![
            SortVal::S(s.name.to_lowercase()),
            SortVal::N(s.pid as f64),
            SortVal::S(s.display.to_lowercase()),
            SortVal::S(state.into()),
            SortVal::S(s.group.to_lowercase()),
        ];
        rows.push(r);
    }
    ui.tables[T_SERVICES].sort_rows(&mut rows);
    ui.tables[T_SERVICES].rows = rows;
}

fn startup(ui: &mut Ui) {
    let search = ui.search.clone();
    let mut rows = Vec::new();
    let items = ui.startup.clone();
    for it in &items {
        if !matches(&search, &[&it.name, &it.publisher]) {
            continue;
        }
        let icon = if it.path.is_empty() { 0 } else { ui.meta.file_meta(&it.path).2 };
        let status = t(if it.enabled { "Enabled" } else { "Disabled" });
        let mut r = Row::new(Key::Startup(it.key()), vec![it.name.clone(), it.publisher.clone(), status.into(), t("Not measured").into()]);
        r.icon = Some(icon);
        r.sort = vec![SortVal::S(it.name.to_lowercase()), SortVal::S(it.publisher.to_lowercase()), SortVal::S(status.into()), SortVal::S(String::new())];
        rows.push(r);
    }
    ui.tables[T_STARTUP].sort_rows(&mut rows);
    ui.tables[T_STARTUP].rows = rows;
}

fn network(ui: &mut Ui) {
    let search = ui.search.clone();
    let names: HashMap<u32, (String, i64)> = ui.snap.procs.iter().map(|p| (p.pid, (p.name.clone(), p.create_time))).collect();
    let conns = ui.conns.clone();
    let mut rows = Vec::new();
    for c in conns.iter().filter(|c| !ui.net_listen_only || c.listening()) {
        let (name, icon) = match names.get(&c.pid) {
            Some((n, ct)) => (n.clone(), Some(ui.meta.get(c.pid, *ct).icon)),
            None if c.pid == 0 => ("System Idle Process".to_string(), None),
            None => (String::new(), None),
        };
        let proto = match (c.tcp, c.local.contains(':')) {
            (true, false) => "TCP",
            (true, true) => "TCPv6",
            (false, false) => "UDP",
            (false, true) => "UDPv6",
        };
        let remote_port = if c.tcp && !c.listening() { c.remote_port.to_string() } else { String::new() };
        let pid = c.pid.to_string();
        let lport = c.local_port.to_string();
        if !matches(&search, &[&name, &pid, &lport, &remote_port, &c.local, &c.remote, c.state]) {
            continue;
        }
        let mut r = Row::new(Key::Conn(c.key()), vec![name.clone(), pid, proto.into(), c.local.clone(), lport, c.remote.clone(), remote_port, c.state.into()]);
        r.icon = icon;
        r.sort = vec![
            SortVal::S(name.to_lowercase()),
            SortVal::N(c.pid as f64),
            SortVal::S(proto.into()),
            SortVal::S(c.local.clone()),
            SortVal::N(c.local_port as f64),
            SortVal::S(c.remote.clone()),
            SortVal::N(c.remote_port as f64),
            SortVal::S(c.state.into()),
        ];
        rows.push(r);
    }
    ui.tables[T_NETWORK].sort_rows(&mut rows);
    ui.tables[T_NETWORK].totals = vec![String::new(); 8];
    ui.tables[T_NETWORK].rows = rows;
}

/// Everything a command needs about the current selection, copied out of the
/// UI state so actions run without holding a borrow.
#[derive(Default, Clone)]
pub struct Target {
    pub key: Option<Key>,
    pub pids: Vec<u32>,
    pub name: String,
    pub path: String,
    pub window: Option<HWND>,
    pub expanded: Option<bool>,
    pub efficiency: bool,
    pub base_priority: i32,
    pub system: bool,
    pub service: Option<crate::services::Service>,
    pub startup: Option<crate::startup::StartupItem>,
    pub session: Option<crate::users::Session>,
}

pub fn target(ui: &mut Ui) -> Target {
    let Some(t) = table_of(ui.page) else { return Target::default() };
    let Some(row) = ui.tables[t].selected_row().cloned() else { return Target::default() };
    let mut tg = Target { key: Some(row.key.clone()), expanded: row.expander, ..Default::default() };
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let fill_proc = |ui: &mut Ui, tg: &mut Target, pid: u32| {
        if let Some(p) = ui.snap.procs.iter().find(|p| p.pid == pid).cloned() {
            let m = ui.meta.get(p.pid, p.create_time).clone();
            if tg.name.is_empty() {
                tg.name = p.name.clone();
                tg.path = m.path.clone();
                tg.base_priority = p.base_priority;
                tg.system = m.path.is_empty() || m.path.to_lowercase().starts_with(&windir);
            }
            tg.efficiency |= m.efficiency;
            if tg.window.is_none() {
                tg.window = ui.windows.get(&pid).map(|w| w.hwnd);
            }
            tg.pids.push(pid);
        }
    };
    match &row.key {
        Key::Proc(pid) => fill_proc(ui, &mut tg, *pid),
        Key::App(k) => {
            for pid in ui.app_groups.get(k).cloned().unwrap_or_default() {
                fill_proc(ui, &mut tg, pid);
            }
            tg.name = row.cells[0].clone();
        }
        Key::Service(name) => {
            tg.service = ui.services.iter().find(|s| &s.name == name).cloned();
            tg.name = name.clone();
        }
        Key::Startup(k) => {
            tg.startup = ui.startup.iter().find(|s| &s.key() == k).cloned();
            if let Some(s) = &tg.startup {
                tg.name = s.name.clone();
                tg.path = s.path.clone();
            }
        }
        Key::Conn(k) => {
            if let Some(pid) = ui.conns.iter().find(|c| &c.key() == k).map(|c| c.pid) {
                fill_proc(ui, &mut tg, pid);
            }
        }
        Key::Session(id) => {
            tg.session = ui.sessions.iter().find(|s| s.id == *id).cloned();
            tg.name = tg.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
        }
        _ => tg.key = None,
    }
    tg
}
