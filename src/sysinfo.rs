//! Static hardware information shown on the Performance page (read once or rarely).

use core::ffi::c_void;
use core::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::NetworkManagement::IpHelper::*;
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR_IN};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows_sys::Win32::System::SystemInformation::*;
use windows_sys::Win32::System::Threading::{GetActiveProcessorCount, IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::core::GUID;

use crate::util::{from_wide_buf, reg_dword, reg_string, wide};

// ---------- CPU ----------

#[derive(Default, Clone)]
pub struct CpuInfo {
    pub name: String,
    pub base_mhz: u32,
    pub sockets: u32,
    pub cores: u32,
    pub logical: u32,
    pub l1: u64,
    pub l2: u64,
    pub l3: u64,
    pub virtualization: bool,
}

pub fn cpu_info() -> CpuInfo {
    let key = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
    let mut info = CpuInfo {
        name: reg_string(HKEY_LOCAL_MACHINE, key, "ProcessorNameString").unwrap_or_default().trim().to_string(),
        base_mhz: reg_dword(HKEY_LOCAL_MACHINE, key, "~MHz").unwrap_or(0),
        logical: unsafe { GetActiveProcessorCount(0xffff) },
        virtualization: unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) != 0 },
        ..Default::default()
    };
    let mut len = 0u32;
    unsafe {
        GetLogicalProcessorInformationEx(RelationAll, null_mut(), &mut len);
        let mut buf = vec![0u64; len as usize / 8 + 1];
        if GetLogicalProcessorInformationEx(RelationAll, buf.as_mut_ptr().cast(), &mut len) == 0 {
            return info;
        }
        let base = buf.as_ptr() as *const u8;
        let mut off = 0usize;
        while off + 8 <= len as usize {
            let rel = *(base.add(off) as *const u32);
            let size = *(base.add(off + 4) as *const u32) as usize;
            match rel {
                0 => info.cores += 1,   // RelationProcessorCore
                3 => info.sockets += 1, // RelationProcessorPackage
                2 => {
                    // CACHE_RELATIONSHIP: Level u8, Associativity u8, LineSize u16, CacheSize u32
                    let level = *base.add(off + 8);
                    let bytes = *(base.add(off + 12) as *const u32) as u64;
                    match level {
                        1 => info.l1 += bytes,
                        2 => info.l2 += bytes,
                        3 => info.l3 += bytes,
                        _ => {}
                    }
                }
                _ => {}
            }
            if size == 0 {
                break;
            }
            off += size;
        }
    }
    info
}

// ---------- memory ----------

#[derive(Default, Clone)]
pub struct MemInfo {
    pub installed: u64,
    pub speed_mts: u32,
    pub slots_used: u32,
    pub slots_total: u32,
    pub form_factor: String,
}

/// Installed memory + SMBIOS type 17 (memory device) records for speed and slots,
/// like Task Manager's memory details.
pub fn mem_info() -> MemInfo {
    let mut info = MemInfo::default();
    let mut kb = 0u64;
    unsafe {
        if GetPhysicallyInstalledSystemMemory(&mut kb) != 0 {
            info.installed = kb * 1024;
        }
        let sig = u32::from_be_bytes(*b"RSMB");
        let n = GetSystemFirmwareTable(sig, 0, null_mut(), 0);
        if n == 0 {
            return info;
        }
        let mut buf = vec![0u8; n as usize];
        if GetSystemFirmwareTable(sig, 0, buf.as_mut_ptr().cast(), n) != n {
            return info;
        }
        // RawSMBIOSData: 8-byte header, then the structure table.
        let table = &buf[8.min(buf.len())..];
        let mut i = 0usize;
        while i + 4 <= table.len() {
            let kind = table[i];
            let len = table[i + 1] as usize;
            if len < 4 || i + len > table.len() {
                break;
            }
            if kind == 17 && len >= 0x17 {
                let s = &table[i..i + len];
                let size = u16::from_le_bytes([s[0x0c], s[0x0d]]);
                info.slots_total += 1;
                if size != 0 && size != 0xffff {
                    info.slots_used += 1;
                    let speed = u16::from_le_bytes([s[0x15], s[0x16]]) as u32;
                    let configured = if len >= 0x22 { u16::from_le_bytes([s[0x20], s[0x21]]) as u32 } else { 0 };
                    info.speed_mts = info.speed_mts.max(if configured != 0 { configured } else { speed });
                    info.form_factor = match s[0x0e] {
                        0x09 => "DIMM",
                        0x0d => "SODIMM",
                        0x0b => "Row of chips",
                        _ => "Other",
                    }
                    .into();
                }
            }
            if kind == 127 {
                break;
            }
            // Skip the formatted area and the string set (ends with a double NUL).
            let mut j = i + len;
            while j + 1 < table.len() && !(table[j] == 0 && table[j + 1] == 0) {
                j += 1;
            }
            i = j + 2;
        }
    }
    info
}

// ---------- disks ----------

#[derive(Default, Clone)]
pub struct DiskInfo {
    pub model: String,
    pub capacity: u64,
    pub kind: String,
}

/// Model, capacity and SSD/HDD type for \\.\PhysicalDriveN. Opened with no
/// access rights, which these IOCTLs allow without elevation.
pub fn disk_info(number: u32) -> DiskInfo {
    let mut info = DiskInfo::default();
    let path = wide(&format!(r"\\.\PhysicalDrive{number}"));
    unsafe {
        let h = CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return info;
        }
        let mut ret = 0u32;
        let mut geo = [0u8; 256];
        const IOCTL_DISK_GET_DRIVE_GEOMETRY_EX: u32 = 0x0007_00A0;
        if DeviceIoControl(h, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, null(), 0, geo.as_mut_ptr().cast(), 256, &mut ret, null_mut()) != 0 {
            info.capacity = u64::from_le_bytes(geo[24..32].try_into().unwrap());
        }
        const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
        let mut query = [0u32; 3]; // PropertyId, QueryType, AdditionalParameters
        let mut desc = vec![0u8; 1024];
        if DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, query.as_ptr().cast(), 12, desc.as_mut_ptr().cast(), 1024, &mut ret, null_mut()) != 0 {
            let product = u32::from_le_bytes(desc[16..20].try_into().unwrap()) as usize;
            let bus = u32::from_le_bytes(desc[28..32].try_into().unwrap());
            if product != 0 && product < desc.len() {
                let end = desc[product..].iter().position(|&b| b == 0).unwrap_or(0);
                info.model = String::from_utf8_lossy(&desc[product..product + end]).trim().to_string();
            }
            query[0] = 7; // StorageDeviceSeekPenaltyProperty
            let mut seek = [0u8; 12];
            let ssd = DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, query.as_ptr().cast(), 12, seek.as_mut_ptr().cast(), 12, &mut ret, null_mut()) != 0
                && seek[8] == 0;
            info.kind = match (ssd, bus) {
                (true, 17) => "SSD (NVMe)".into(),
                (true, _) => "SSD".into(),
                (false, 7) => "Removable".into(),
                _ => "HDD".into(),
            };
        }
        CloseHandle(h);
    }
    info
}

// ---------- network ----------

#[derive(Clone, Default)]
pub struct NetIface {
    pub index: u32,
    pub alias: String,
    pub description: String,
    pub wireless: bool,
    pub link_bps: u64,
    pub rx: u64,
    pub tx: u64,
}

/// Physical, connected adapters with their byte counters (GetIfTable2).
pub fn net_ifaces() -> Vec<NetIface> {
    let mut out = Vec::new();
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return out;
        }
        let n = (*table).NumEntries as usize;
        let rows = core::slice::from_raw_parts((*table).Table.as_ptr(), n);
        for r in rows {
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            let hardware = flags & 1 != 0;
            let filter = flags & 2 != 0;
            if !hardware || filter || r.OperStatus != IfOperStatusUp || r.Type == 24 {
                continue;
            }
            out.push(NetIface {
                index: r.InterfaceIndex,
                alias: from_wide_buf(&r.Alias),
                description: from_wide_buf(&r.Description),
                wireless: r.Type == 71,
                link_bps: r.ReceiveLinkSpeed,
                rx: r.InOctets,
                tx: r.OutOctets,
            });
        }
        FreeMibTable(table.cast());
    }
    out
}

/// IPv4 / IPv6 addresses per interface index.
pub fn ip_addresses() -> Vec<(u32, Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    let mut size = 32 * 1024u32;
    let mut buf = vec![0u64; size as usize / 8];
    unsafe {
        let mut rc = GetAdaptersAddresses(AF_UNSPEC as u32, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, null(), buf.as_mut_ptr().cast(), &mut size);
        if rc == ERROR_BUFFER_OVERFLOW {
            buf = vec![0u64; size as usize / 8 + 1];
            rc = GetAdaptersAddresses(AF_UNSPEC as u32, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, null(), buf.as_mut_ptr().cast(), &mut size);
        }
        if rc != 0 {
            return out;
        }
        let mut a = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !a.is_null() {
            let ad = &*a;
            let (mut v4, mut v6) = (Vec::new(), Vec::new());
            let mut u = ad.FirstUnicastAddress;
            while !u.is_null() {
                let sa = (*u).Address.lpSockaddr;
                if !sa.is_null() {
                    if (*sa).sa_family == AF_INET {
                        let sin = &*(sa as *const SOCKADDR_IN);
                        let b = sin.sin_addr.S_un.S_un_b;
                        v4.push(format!("{}.{}.{}.{}", b.s_b1, b.s_b2, b.s_b3, b.s_b4));
                    } else {
                        // sockaddr_in6: family u16, port u16, flowinfo u32, addr [u8;16]
                        let bytes = core::slice::from_raw_parts((sa as *const u8).add(8), 16);
                        let groups: Vec<String> = bytes.chunks(2).map(|c| format!("{:x}", u16::from_be_bytes([c[0], c[1]]))).collect();
                        v6.push(compress_v6(&groups));
                    }
                }
                u = (*u).Next;
            }
            out.push((ad.Anonymous1.Anonymous.IfIndex, v4, v6));
            a = ad.Next;
        }
    }
    out
}

fn compress_v6(groups: &[String]) -> String {
    // Collapse the longest run of zero groups to "::".
    let (mut best, mut best_len, mut cur, mut cur_len) = (0, 0, 0, 0);
    for (i, g) in groups.iter().enumerate() {
        if g == "0" {
            if cur_len == 0 {
                cur = i;
            }
            cur_len += 1;
            if cur_len > best_len {
                best = cur;
                best_len = cur_len;
            }
        } else {
            cur_len = 0;
        }
    }
    if best_len < 2 {
        return groups.join(":");
    }
    format!("{}::{}", groups[..best].join(":"), groups[best + best_len..].join(":"))
}

// ---------- GPU ----------

#[derive(Clone)]
pub struct GpuAdapter {
    pub name: String,
    /// "luid_0x00000000_0x0000D1A3", the prefix PDH uses in GPU counter instances.
    pub luid: String,
    pub dedicated: u64,
    pub shared: u64,
}

#[repr(C)]
struct DxgiAdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    luid_low: u32,
    luid_high: i32,
    flags: u32,
}

#[link(name = "dxgi")]
unsafe extern "system" {
    fn CreateDXGIFactory1(riid: *const GUID, factory: *mut *mut c_void) -> i32;
}

/// Hardware adapters via IDXGIFactory1::EnumAdapters1. Minimal hand-written COM
/// vtable calls keep dependencies at zero.
pub fn gpu_adapters() -> Vec<GpuAdapter> {
    const IID_IDXGI_FACTORY1: GUID = GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);
    let mut out = Vec::new();
    unsafe {
        let mut factory: *mut c_void = null_mut();
        if CreateDXGIFactory1(&IID_IDXGI_FACTORY1, &mut factory) < 0 || factory.is_null() {
            return out;
        }
        let fvt = *(factory as *const *const usize);
        let enum_adapters1: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 = core::mem::transmute(*fvt.add(12));
        let release: extern "system" fn(*mut c_void) -> u32 = core::mem::transmute(*fvt.add(2));
        let mut i = 0;
        loop {
            let mut adapter: *mut c_void = null_mut();
            if enum_adapters1(factory, i, &mut adapter) < 0 || adapter.is_null() {
                break;
            }
            i += 1;
            let avt = *(adapter as *const *const usize);
            let get_desc1: extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32 = core::mem::transmute(*avt.add(10));
            let a_release: extern "system" fn(*mut c_void) -> u32 = core::mem::transmute(*avt.add(2));
            let mut d: DxgiAdapterDesc1 = core::mem::zeroed();
            if get_desc1(adapter, &mut d) >= 0 && d.flags & 2 == 0 {
                out.push(GpuAdapter {
                    name: from_wide_buf(&d.description),
                    luid: format!("luid_0x{:08X}_0x{:08X}", d.luid_high as u32, d.luid_low),
                    dedicated: d.dedicated_video_memory as u64,
                    shared: d.shared_system_memory as u64,
                });
            }
            a_release(adapter);
        }
        release(factory);
    }
    out
}

pub fn firmware_post_ms() -> Option<u32> {
    reg_dword(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Power", "FwPOSTTime")
}
