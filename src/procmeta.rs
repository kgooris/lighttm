//! Per-process details that don't change while a process runs: image path,
//! description, publisher, user, architecture, icon. Cached by (PID, start time).

use core::ptr::{null, null_mut};
use std::collections::HashMap;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::util::{from_wide_buf, from_wide_ptr, wide};

#[derive(Clone, Default)]
pub struct Meta {
    pub path: String,
    pub description: String,
    pub company: String,
    pub user: String,
    pub arch: &'static str,
    pub icon: usize,
    pub efficiency: bool,
}

#[derive(Clone, Default)]
struct FileMeta {
    description: String,
    company: String,
    icon: usize,
}

pub struct MetaCache {
    procs: HashMap<(u32, i64), Meta>,
    files: HashMap<String, FileMeta>,
    users: HashMap<Vec<u8>, String>,
    pub icons: Vec<HICON>,
    native_arch: &'static str,
}

fn arch_name(machine: u16) -> &'static str {
    match machine {
        0x014c => "x86",
        0x8664 => "x64",
        0xaa64 => "ARM64",
        0x01c4 => "ARM",
        _ => "",
    }
}

impl MetaCache {
    pub fn new() -> MetaCache {
        let mut cache = MetaCache { procs: HashMap::new(), files: HashMap::new(), users: HashMap::new(), icons: Vec::new(), native_arch: "x64" };
        // Icon 0: generic application icon for processes we can't open.
        cache.icons.push(shell_icon(".exe", true));
        unsafe {
            let (mut pm, mut nm): (IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE) = (0, 0);
            if IsWow64Process2(GetCurrentProcess(), &mut pm, &mut nm) != 0 {
                cache.native_arch = arch_name(nm);
            }
        }
        cache
    }

    pub fn get(&mut self, pid: u32, create_time: i64) -> &Meta {
        let key = (pid, create_time);
        if !self.procs.contains_key(&key) {
            let meta = self.load(pid);
            self.procs.insert(key, meta);
        }
        &self.procs[&key]
    }

    /// Drops entries for processes that no longer exist.
    pub fn retain(&mut self, alive: &std::collections::HashSet<(u32, i64)>) {
        self.procs.retain(|k, _| alive.contains(k));
    }

    /// Efficiency mode can be toggled from outside; refresh it periodically.
    pub fn refresh_efficiency(&mut self) {
        for ((pid, _), m) in self.procs.iter_mut() {
            m.efficiency = efficiency_mode(*pid).unwrap_or(false);
        }
    }

    pub fn set_efficiency(&mut self, pid: u32, on: bool) {
        for ((p, _), m) in self.procs.iter_mut() {
            if *p == pid {
                m.efficiency = on;
            }
        }
    }

    /// Description, publisher and icon index for any executable (Startup apps).
    pub fn file_meta(&mut self, path: &str) -> (String, String, usize) {
        let key = path.to_lowercase();
        if !self.files.contains_key(&key) {
            let (description, company) = version_strings(path);
            let icon = shell_icon(path, false);
            let index = if icon.is_null() {
                0
            } else {
                self.icons.push(icon);
                self.icons.len() - 1
            };
            self.files.insert(key.clone(), FileMeta { description, company, icon: index });
        }
        let f = &self.files[&key];
        (f.description.clone(), f.company.clone(), f.icon)
    }

    fn load(&mut self, pid: u32) -> Meta {
        let mut meta = Meta { arch: self.native_arch, ..Default::default() };
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return meta;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 {
                meta.path = String::from_utf16_lossy(&buf[..len as usize]);
            }
            let (mut pm, mut nm): (IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE) = (0, 0);
            if IsWow64Process2(h, &mut pm, &mut nm) != 0 {
                meta.arch = if pm != 0 { arch_name(pm) } else { arch_name(nm) };
            }
            meta.user = self.user_of(h);
            meta.efficiency = efficiency_of(h).unwrap_or(false);
            CloseHandle(h);
        }
        if !meta.path.is_empty() {
            let key = meta.path.to_lowercase();
            if !self.files.contains_key(&key) {
                let (description, company) = version_strings(&meta.path);
                let icon = shell_icon(&meta.path, false);
                let index = if icon.is_null() {
                    0
                } else {
                    self.icons.push(icon);
                    self.icons.len() - 1
                };
                self.files.insert(key.clone(), FileMeta { description, company, icon: index });
            }
            let f = &self.files[&key];
            meta.description = f.description.clone();
            meta.company = f.company.clone();
            meta.icon = f.icon;
        }
        meta
    }

    fn user_of(&mut self, process: HANDLE) -> String {
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                return String::new();
            }
            let mut buf = [0u64; 64];
            let mut len = 0u32;
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), 512, &mut len) != 0;
            CloseHandle(token);
            if !ok {
                return String::new();
            }
            let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
            let sid_len = GetLengthSid(sid) as usize;
            let key = core::slice::from_raw_parts(sid as *const u8, sid_len).to_vec();
            if let Some(name) = self.users.get(&key) {
                return name.clone();
            }
            let mut name = [0u16; 256];
            let mut domain = [0u16; 256];
            let (mut nl, mut dl) = (256u32, 256u32);
            let mut use_: SID_NAME_USE = 0;
            let user = if LookupAccountSidW(null(), sid, name.as_mut_ptr(), &mut nl, domain.as_mut_ptr(), &mut dl, &mut use_) != 0 {
                from_wide_buf(&name)
            } else {
                String::new()
            };
            self.users.insert(key, user.clone());
            user
        }
    }
}

fn efficiency_of(h: HANDLE) -> Option<bool> {
    let mut state = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: 0, StateMask: 0 };
    let ok = unsafe {
        GetProcessInformation(h, ProcessPowerThrottling, (&mut state as *mut PROCESS_POWER_THROTTLING_STATE).cast(), size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32)
    };
    (ok != 0).then(|| state.ControlMask & state.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0)
}

pub fn efficiency_mode(pid: u32) -> Option<bool> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let r = efficiency_of(h);
        CloseHandle(h);
        r
    }
}

fn shell_icon(path: &str, generic: bool) -> HICON {
    let p = wide(path);
    let mut info: SHFILEINFOW = unsafe { core::mem::zeroed() };
    let mut flags = SHGFI_ICON | SHGFI_SMALLICON;
    if generic {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    unsafe {
        SHGetFileInfoW(p.as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut info, size_of::<SHFILEINFOW>() as u32, flags);
    }
    info.hIcon
}

/// FileDescription and CompanyName from the version resource.
pub fn version_strings(path: &str) -> (String, String) {
    let p = wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(p.as_ptr(), null_mut());
        if size == 0 {
            return Default::default();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(p.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return Default::default();
        }
        let mut ptr: *mut core::ffi::c_void = null_mut();
        let mut len = 0u32;
        let tr = wide(r"\VarFileInfo\Translation");
        let mut lang = "040904B0".to_string();
        if VerQueryValueW(data.as_ptr().cast(), tr.as_ptr(), &mut ptr, &mut len) != 0 && len >= 4 {
            let w = ptr as *const u16;
            lang = format!("{:04X}{:04X}", *w, *w.add(1));
        }
        let mut get = |field: &str| -> String {
            for l in [lang.as_str(), "040904B0", "040904E4", "04090000"] {
                let q = wide(&format!(r"\StringFileInfo\{l}\{field}"));
                if VerQueryValueW(data.as_ptr().cast(), q.as_ptr(), &mut ptr, &mut len) != 0 && len > 0 {
                    return from_wide_ptr(ptr as *const u16).trim().to_string();
                }
            }
            String::new()
        };
        (get("FileDescription"), get("CompanyName"))
    }
}

// ---------- windows ----------

pub struct AppWindow {
    pub hwnd: HWND,
    pub title: String,
    pub hung: bool,
}

/// Visible, un-owned top-level windows per PID: Task Manager's "Apps" group.
pub fn app_windows() -> HashMap<u32, AppWindow> {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let map = &mut *(lparam as *mut HashMap<u32, AppWindow>);
            if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() {
                return 1;
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW != 0 {
                return 1;
            }
            let mut cloaked = 0u32;
            windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(hwnd, 14, (&mut cloaked as *mut u32).cast(), 4);
            if cloaked != 0 {
                return 1;
            }
            let mut title = [0u16; 256];
            let n = GetWindowTextW(hwnd, title.as_mut_ptr(), 256);
            if n == 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            map.entry(pid).or_insert_with(|| AppWindow {
                hwnd,
                title: String::from_utf16_lossy(&title[..n as usize]),
                hung: IsHungAppWindow(hwnd) != 0,
            });
            1
        }
    }
    let mut map: HashMap<u32, AppWindow> = HashMap::new();
    unsafe {
        EnumWindows(Some(cb), &mut map as *mut _ as LPARAM);
    }
    map
}
