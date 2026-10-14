//! TCP/UDP endpoints with owning PID — the data behind `netstat -nao`
//! (GetExtendedTcpTable / GetExtendedUdpTable, no elevation needed).

use std::collections::BTreeMap;

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetExtendedTcpTable(table: *mut u8, size: *mut u32, order: i32, af: u32, class: i32, reserved: u32) -> u32;
    fn GetExtendedUdpTable(table: *mut u8, size: *mut u32, order: i32, af: u32, class: i32, reserved: u32) -> u32;
}

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
const TCP_TABLE_OWNER_PID_ALL: i32 = 5;
const UDP_TABLE_OWNER_PID: i32 = 1;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

#[derive(Clone, PartialEq)]
pub struct Conn {
    pub tcp: bool,
    pub local: String,
    pub local_port: u16,
    pub remote: String,
    pub remote_port: u16,
    /// netstat state name ("LISTENING", "ESTABLISHED", ...); empty for UDP.
    pub state: &'static str,
    pub pid: u32,
}

impl Conn {
    pub fn listening(&self) -> bool {
        !self.tcp || self.state == "LISTENING"
    }
    pub fn key(&self) -> String {
        format!("{}|{}|{}|{}|{}|{}", self.tcp, self.local, self.local_port, self.remote, self.remote_port, self.pid)
    }
}

fn state_name(s: u32) -> &'static str {
    match s {
        1 => "CLOSED",
        2 => "LISTENING",
        3 => "SYN_SENT",
        4 => "SYN_RECEIVED",
        5 => "ESTABLISHED",
        6 => "FIN_WAIT_1",
        7 => "FIN_WAIT_2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "DELETE_TCB",
        _ => "",
    }
}

fn fetch(f: unsafe extern "system" fn(*mut u8, *mut u32, i32, u32, i32, u32) -> u32, af: u32, class: i32) -> Vec<u8> {
    let mut size = 64 * 1024u32;
    for _ in 0..4 {
        let mut buf = vec![0u8; size as usize];
        let rc = unsafe { f(buf.as_mut_ptr(), &mut size, 1, af, class, 0) };
        if rc == 0 {
            return buf;
        }
        if rc != ERROR_INSUFFICIENT_BUFFER {
            break;
        }
        size += 16 * 1024; // the table can grow between calls
    }
    Vec::new()
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// Ports are stored in network byte order in the low 16 bits.
fn port_at(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}

fn v4(b: &[u8], o: usize) -> String {
    format!("{}.{}.{}.{}", b[o], b[o + 1], b[o + 2], b[o + 3])
}

fn v6(b: &[u8], o: usize) -> String {
    std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&b[o..o + 16]).unwrap()).to_string()
}

/// All endpoints, like `netstat -nao` (IPv4 and IPv6, TCP and UDP).
pub fn connections() -> Vec<Conn> {
    let mut out = Vec::new();
    // Row layouts: MIB_TCPROW_OWNER_PID (24 bytes), MIB_TCP6ROW_OWNER_PID (56),
    // MIB_UDPROW_OWNER_PID (12), MIB_UDP6ROW_OWNER_PID (28); each table starts with a u32 count.
    let b = fetch(GetExtendedTcpTable, AF_INET, TCP_TABLE_OWNER_PID_ALL);
    if b.len() >= 4 {
        for i in 0..u32_at(&b, 0) as usize {
            let o = 4 + i * 24;
            if o + 24 > b.len() {
                break;
            }
            let state = state_name(u32_at(&b, o));
            let listening = state == "LISTENING";
            out.push(Conn {
                tcp: true,
                local: v4(&b, o + 4),
                local_port: port_at(&b, o + 8),
                remote: v4(&b, o + 12),
                remote_port: if listening { 0 } else { port_at(&b, o + 16) },
                state,
                pid: u32_at(&b, o + 20),
            });
        }
    }
    let b = fetch(GetExtendedTcpTable, AF_INET6, TCP_TABLE_OWNER_PID_ALL);
    if b.len() >= 4 {
        for i in 0..u32_at(&b, 0) as usize {
            let o = 4 + i * 56;
            if o + 56 > b.len() {
                break;
            }
            let state = state_name(u32_at(&b, o + 48));
            let listening = state == "LISTENING";
            out.push(Conn {
                tcp: true,
                local: v6(&b, o),
                local_port: port_at(&b, o + 20),
                remote: v6(&b, o + 24),
                remote_port: if listening { 0 } else { port_at(&b, o + 44) },
                state,
                pid: u32_at(&b, o + 52),
            });
        }
    }
    let b = fetch(GetExtendedUdpTable, AF_INET, UDP_TABLE_OWNER_PID);
    if b.len() >= 4 {
        for i in 0..u32_at(&b, 0) as usize {
            let o = 4 + i * 12;
            if o + 12 > b.len() {
                break;
            }
            out.push(Conn { tcp: false, local: v4(&b, o), local_port: port_at(&b, o + 4), remote: "*".into(), remote_port: 0, state: "", pid: u32_at(&b, o + 8) });
        }
    }
    let b = fetch(GetExtendedUdpTable, AF_INET6, UDP_TABLE_OWNER_PID);
    if b.len() >= 4 {
        for i in 0..u32_at(&b, 0) as usize {
            let o = 4 + i * 28;
            if o + 28 > b.len() {
                break;
            }
            out.push(Conn { tcp: false, local: v6(&b, o), local_port: port_at(&b, o + 20), remote: "*".into(), remote_port: 0, state: "", pid: u32_at(&b, o + 24) });
        }
    }
    out
}

/// "TCP 135, 445; UDP 5353" per PID, for the Details page.
pub fn listening_by_pid(conns: &[Conn]) -> BTreeMap<u32, String> {
    let mut ports: BTreeMap<u32, (Vec<u16>, Vec<u16>)> = BTreeMap::new();
    for c in conns.iter().filter(|c| c.listening()) {
        let e = ports.entry(c.pid).or_default();
        let list = if c.tcp { &mut e.0 } else { &mut e.1 };
        if !list.contains(&c.local_port) {
            list.push(c.local_port);
        }
    }
    ports
        .into_iter()
        .map(|(pid, (mut tcp, mut udp))| {
            tcp.sort_unstable();
            udp.sort_unstable();
            let join = |v: &[u16]| v.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
            let mut parts = Vec::new();
            if !tcp.is_empty() {
                parts.push(format!("TCP {}", join(&tcp)));
            }
            if !udp.is_empty() {
                parts.push(format!("UDP {}", join(&udp)));
            }
            (pid, parts.join("; "))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every LISTENING TCP endpoint netstat reports must also be found here.
    #[test]
    fn matches_netstat() {
        let ours = connections();
        let out = std::process::Command::new("netstat").arg("-nao").output().expect("netstat");
        let text = String::from_utf8_lossy(&out.stdout);
        let mut checked = 0;
        for line in text.lines() {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() == 5 && f[0] == "TCP" && f[3] == "LISTENING" {
                let port: u16 = f[1].rsplit(':').next().unwrap().parse().unwrap();
                let pid: u32 = f[4].parse().unwrap();
                assert!(ours.iter().any(|c| c.tcp && c.listening() && c.local_port == port && c.pid == pid), "missing {line}");
                checked += 1;
            }
        }
        let by_pid = listening_by_pid(&ours);
        println!("checked {checked} listening TCP endpoints against netstat; {} total endpoints; sample {:?}", ours.len(), by_pid.iter().take(3).collect::<Vec<_>>());
        assert!(checked > 0);
    }
}
