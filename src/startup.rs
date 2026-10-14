//! Startup apps: Run keys and Startup folders, with enabled/disabled state in
//! Explorer\StartupApproved (the enabled/disabled state Windows' startup settings use).

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

use crate::procmeta::version_strings;
use crate::util::{expand_env, reg_binary, reg_set_binary, reg_string_values};

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[derive(Clone)]
pub struct StartupItem {
    /// Value or file name, used as the StartupApproved value name.
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub enabled: bool,
    pub path: String,
    pub command: String,
    root: HKEY,
    approved_key: String,
}

impl StartupItem {
    pub fn key(&self) -> String {
        format!("{}|{}", self.approved_key, self.id)
    }
}

fn approved_state(root: HKEY, sub: &str, id: &str) -> bool {
    // First byte: even (02/06) = enabled, odd (03/07) = disabled. Missing = enabled.
    reg_binary(root, &format!(r"{APPROVED}\{sub}"), id).map_or(true, |b| b.first().map_or(true, |x| x & 1 == 0))
}

/// Executable path from a Run command line ("C:\x\a.exe" -arg, or C:\x\a.exe /arg).
fn exe_from_command(cmd: &str) -> String {
    let cmd = expand_env(cmd.trim());
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").to_string();
    }
    let lower = cmd.to_lowercase();
    if let Some(i) = lower.find(".exe") {
        return cmd[..i + 4].to_string();
    }
    cmd.split_whitespace().next().unwrap_or("").to_string()
}

/// Target path of a .lnk file from its LinkInfo block (MS-SHLLINK).
fn lnk_target(path: &str) -> Option<String> {
    let d = std::fs::read(path).ok()?;
    let u32_at = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    if u32_at(0)? != 0x4c {
        return None;
    }
    let flags = u32_at(0x14)?;
    let mut pos = 0x4c;
    if flags & 1 != 0 {
        pos += 2 + u16::from_le_bytes(d.get(pos..pos + 2)?.try_into().ok()?) as usize;
    }
    if flags & 2 == 0 {
        return None;
    }
    let li = pos;
    let header = u32_at(li + 4)? as usize;
    let li_flags = u32_at(li + 8)?;
    if li_flags & 1 == 0 {
        return None;
    }
    if header >= 0x24 {
        let off = li + u32_at(li + 0x1c)? as usize;
        let units: Vec<u16> = d[off..].chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).take_while(|&c| c != 0).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let off = li + u32_at(li + 0x10)? as usize;
    let end = d[off..].iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&d[off..off + end]).into_owned())
}

fn make_item(id: String, fallback_name: String, path: String, command: String, root: HKEY, sub: &str) -> StartupItem {
    let (desc, company) = if path.is_empty() { Default::default() } else { version_strings(&path) };
    StartupItem {
        enabled: approved_state(root, sub, &id),
        name: if desc.is_empty() { fallback_name } else { desc },
        publisher: company,
        id,
        path,
        command,
        root,
        approved_key: sub.to_string(),
    }
}

pub fn enumerate() -> Vec<StartupItem> {
    let mut items = Vec::new();
    for (root, key, wow32, sub) in [
        (HKEY_CURRENT_USER, RUN, false, "Run"),
        (HKEY_LOCAL_MACHINE, RUN, false, "Run"),
        (HKEY_LOCAL_MACHINE, RUN, true, "Run32"),
    ] {
        for (id, cmd) in reg_string_values(root, key, wow32) {
            let path = exe_from_command(&cmd);
            items.push(make_item(id.clone(), id, path, cmd, root, sub));
        }
    }
    let folders = [
        (HKEY_CURRENT_USER, expand_env(r"%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup")),
        (HKEY_LOCAL_MACHINE, expand_env(r"%ProgramData%\Microsoft\Windows\Start Menu\Programs\Startup")),
    ];
    for (root, dir) in folders {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let full = e.path().to_string_lossy().into_owned();
            let target = if file.to_lowercase().ends_with(".lnk") { lnk_target(&full).unwrap_or_default() } else { full.clone() };
            let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s).to_string();
            items.push(make_item(file, stem, target, full, root, "StartupFolder"));
        }
    }
    items
}

/// Writes the StartupApproved state: 02 + zeros = enabled, 03 + FILETIME = disabled.
/// Items under HKLM need administrator rights.
pub fn set_enabled(item: &StartupItem, enabled: bool) -> Result<(), u32> {
    let mut data = [0u8; 12];
    if enabled {
        data[0] = 2;
    } else {
        data[0] = 3;
        let mut ft = unsafe { core::mem::zeroed() };
        unsafe { GetSystemTimeAsFileTime(&mut ft) };
        let t = (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64;
        data[4..].copy_from_slice(&t.to_le_bytes());
    }
    let rc = reg_set_binary(item.root, &format!(r"{APPROVED}\{}", item.approved_key), &item.id, &data);
    if rc == ERROR_SUCCESS { Ok(()) } else { Err(rc) }
}
