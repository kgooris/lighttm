//! Small shared helpers: UTF-16 strings, registry, shell actions, formatting.

use core::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::{SHOP_FILEPATH, SHObjectProperties, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Reads a NUL-terminated UTF-16 string.
pub fn from_wide_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(core::slice::from_raw_parts(p, len))
    }
}

pub fn from_wide_buf(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn scale(v: i32, dpi: u32) -> i32 {
    (v as i64 * dpi as i64 / 96) as i32
}

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

pub fn expand_env(s: &str) -> String {
    let src = wide(s);
    let mut buf = vec![0u16; 1024];
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize > buf.len() {
        return s.to_string();
    }
    from_wide_buf(&buf)
}

// ---------- registry ----------

pub fn reg_dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let (k, v) = (wide(key), wide(value));
    let mut data = 0u32;
    let mut size = 4u32;
    let rc = unsafe {
        RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&mut data as *mut u32).cast(), &mut size)
    };
    (rc == ERROR_SUCCESS).then_some(data)
}

pub fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (k, v) = (wide(key), wide(value));
    let mut size = 0u32;
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    unsafe {
        if RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, null_mut(), null_mut(), &mut size) != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        size = (buf.len() * 2) as u32;
        if RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, null_mut(), buf.as_mut_ptr().cast(), &mut size) != ERROR_SUCCESS {
            return None;
        }
        Some(from_wide_buf(&buf))
    }
}

pub fn reg_binary(root: HKEY, key: &str, value: &str) -> Option<Vec<u8>> {
    let (k, v) = (wide(key), wide(value));
    let mut buf = vec![0u8; 64];
    let mut size = buf.len() as u32;
    let rc = unsafe {
        RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_BINARY, null_mut(), buf.as_mut_ptr().cast(), &mut size)
    };
    if rc != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    Some(buf)
}

pub fn reg_set_dword(root: HKEY, key: &str, value: &str, data: u32) -> bool {
    let (k, v) = (wide(key), wide(value));
    unsafe { RegSetKeyValueW(root, k.as_ptr(), v.as_ptr(), REG_DWORD, (&data as *const u32).cast(), 4) == ERROR_SUCCESS }
}

pub fn reg_set_binary(root: HKEY, key: &str, value: &str, data: &[u8]) -> u32 {
    let (k, v) = (wide(key), wide(value));
    unsafe { RegSetKeyValueW(root, k.as_ptr(), v.as_ptr(), REG_BINARY, data.as_ptr().cast(), data.len() as u32) }
}

/// Lists (name, data) of REG_SZ / REG_EXPAND_SZ values in a key.
pub fn reg_string_values(root: HKEY, key: &str, wow64_32: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let k = wide(key);
    let mut hkey: HKEY = null_mut();
    let access = KEY_READ | if wow64_32 { KEY_WOW64_32KEY } else { KEY_WOW64_64KEY };
    unsafe {
        if RegOpenKeyExW(root, k.as_ptr(), 0, access, &mut hkey) != ERROR_SUCCESS {
            return out;
        }
        let mut index = 0;
        loop {
            let mut name = [0u16; 512];
            let mut name_len = name.len() as u32;
            let mut data = vec![0u16; 2048];
            let mut data_len = (data.len() * 2) as u32;
            let mut kind = 0u32;
            let rc = RegEnumValueW(
                hkey,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut data_len,
            );
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            index += 1;
            if rc != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
                continue;
            }
            out.push((from_wide_buf(&name[..name_len as usize]), from_wide_buf(&data)));
        }
        RegCloseKey(hkey);
    }
    out
}

// ---------- shell ----------

pub fn shell_open(file: &str, params: &str) {
    let (f, p, verb) = (wide(file), wide(params), wide("open"));
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), f.as_ptr(), if params.is_empty() { null() } else { p.as_ptr() }, null(), SW_SHOWNORMAL);
    }
}

pub fn open_file_location(path: &str) {
    if !path.is_empty() {
        shell_open("explorer.exe", &format!("/select,\"{path}\""));
    }
}

pub fn search_online(term: &str) {
    let mut q = String::new();
    for b in term.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => q.push(b as char),
            b' ' => q.push('+'),
            _ => q.push_str(&format!("%{b:02X}")),
        }
    }
    shell_open(&format!("https://www.bing.com/search?q={q}"), "");
}

pub fn file_properties(hwnd: HWND, path: &str) {
    if path.is_empty() {
        return;
    }
    let p = wide(path);
    unsafe {
        SHObjectProperties(hwnd, SHOP_FILEPATH as u32, p.as_ptr(), null());
    }
}

// ---------- formatting ----------

pub fn fmt_pct(v: f64) -> String {
    if v >= 99.95 { "100%".into() } else { format!("{v:.1}%") }
}

pub fn fmt_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1048576.0)
}

pub fn fmt_size(bytes: f64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{v:.0} {}", U[i]) } else if v >= 100.0 { format!("{v:.0} {}", U[i]) } else { format!("{v:.1} {}", U[i]) }
}

pub fn fmt_rate(bps: f64) -> String {
    if bps < 0.05 * 1048576.0 && bps > 0.0 {
        format!("{:.1} MB/s", (bps / 1048576.0).max(0.1))
    } else if bps <= 0.0 {
        "0 MB/s".into()
    } else {
        format!("{:.1} MB/s", bps / 1048576.0)
    }
}

pub fn fmt_rate_kb(bps: f64) -> String {
    if bps >= 1048576.0 { format!("{:.1} MB/s", bps / 1048576.0) } else { format!("{:.0} KB/s", bps / 1024.0) }
}

pub fn fmt_bits(bytes_per_sec: f64) -> String {
    let b = bytes_per_sec * 8.0;
    if b >= 1e9 {
        format!("{:.1} Gbps", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} Mbps", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} Kbps", b / 1e3)
    } else {
        "0 Kbps".into()
    }
}

pub fn fmt_link(bits: u64) -> String {
    let b = bits as f64;
    if b >= 1e9 { format!("{:.0} Gbps", b / 1e9) } else { format!("{:.0} Mbps", b / 1e6) }
}

pub fn fmt_uptime(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}:{:02}:{:02}", s / 86400, s / 3600 % 24, s / 60 % 60, s % 60)
}

pub fn fmt_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
