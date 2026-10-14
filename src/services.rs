//! Services tab: enumeration through the Service Control Manager, plus
//! start / stop / restart on a worker thread.

use core::ptr::null;
use std::collections::HashMap;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::util::{from_wide_ptr, wide};

#[derive(Clone)]
pub struct Service {
    pub name: String,
    pub display: String,
    pub pid: u32,
    pub state: u32,
    pub group: String,
}

pub fn state_name(state: u32) -> &'static str {
    match state {
        SERVICE_RUNNING => "Running",
        SERVICE_STOPPED => "Stopped",
        SERVICE_START_PENDING => "Starting",
        SERVICE_STOP_PENDING => "Stopping",
        SERVICE_PAUSED => "Paused",
        SERVICE_PAUSE_PENDING => "Pausing",
        SERVICE_CONTINUE_PENDING => "Continuing",
        _ => "",
    }
}

/// Service host group (`svchost.exe -k <group>`), cached because it needs a
/// QueryServiceConfig call per service.
pub struct ServiceList {
    groups: HashMap<String, String>,
}

impl ServiceList {
    pub fn new() -> Self {
        ServiceList { groups: HashMap::new() }
    }

    pub fn enumerate(&mut self) -> Vec<Service> {
        let mut out = Vec::new();
        unsafe {
            let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE);
            if scm.is_null() {
                return out;
            }
            let mut resume = 0u32;
            // The API rejects buffers larger than 256 KB; the resume handle pages through the rest.
            let mut buf = vec![0u64; 256 * 1024 / 8];
            loop {
                let (mut needed, mut count) = (0u32, 0u32);
                let ok = EnumServicesStatusExW(
                    scm,
                    SC_ENUM_PROCESS_INFO,
                    SERVICE_WIN32,
                    SERVICE_STATE_ALL,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 8) as u32,
                    &mut needed,
                    &mut count,
                    &mut resume,
                    null(),
                );
                let more = ok == 0 && GetLastError() == ERROR_MORE_DATA;
                if ok == 0 && !more {
                    break;
                }
                let items = core::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
                for s in items {
                    let name = from_wide_ptr(s.lpServiceName);
                    let group = match self.groups.get(&name) {
                        Some(g) => g.clone(),
                        None => {
                            let g = service_group(scm, &name);
                            self.groups.insert(name.clone(), g.clone());
                            g
                        }
                    };
                    out.push(Service {
                        display: from_wide_ptr(s.lpDisplayName),
                        pid: s.ServiceStatusProcess.dwProcessId,
                        state: s.ServiceStatusProcess.dwCurrentState,
                        group,
                        name,
                    });
                }
                if !more {
                    break;
                }
            }
            CloseServiceHandle(scm);
        }
        out
    }
}

fn service_group(scm: SC_HANDLE, name: &str) -> String {
    let n = wide(name);
    unsafe {
        let svc = OpenServiceW(scm, n.as_ptr(), SERVICE_QUERY_CONFIG);
        if svc.is_null() {
            return String::new();
        }
        let mut needed = 0u32;
        let mut buf = vec![0u64; 1024];
        let mut group = String::new();
        if QueryServiceConfigW(svc, buf.as_mut_ptr().cast(), 8192, &mut needed) != 0 {
            let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
            let bin = from_wide_ptr(cfg.lpBinaryPathName);
            if let Some(i) = bin.find(" -k ") {
                group = bin[i + 4..].split_whitespace().next().unwrap_or("").to_string();
            }
        }
        CloseServiceHandle(svc);
        group
    }
}

#[derive(Clone, Copy)]
pub enum Op {
    Start,
    Stop,
    Restart,
}

/// Runs the operation on a background thread and posts `msg` to `hwnd` when
/// finished (wParam = Win32 error code, 0 on success).
pub fn control(hwnd: HWND, msg: u32, name: String, op: Op) {
    let hwnd_bits = hwnd as usize;
    std::thread::spawn(move || {
        let err = run(&name, op);
        unsafe {
            PostMessageW(hwnd_bits as HWND, msg, err as usize, 0);
        }
    });
}

fn run(name: &str, op: Op) -> u32 {
    let n = wide(name);
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return GetLastError();
        }
        let svc = OpenServiceW(scm, n.as_ptr(), SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS);
        if svc.is_null() {
            let e = GetLastError();
            CloseServiceHandle(scm);
            return e;
        }
        let mut err = 0;
        let mut status: SERVICE_STATUS = core::mem::zeroed();
        if matches!(op, Op::Stop | Op::Restart) {
            if ControlService(svc, SERVICE_CONTROL_STOP, &mut status) == 0 && GetLastError() != ERROR_SERVICE_NOT_ACTIVE {
                err = GetLastError();
            } else {
                for _ in 0..100 {
                    if QueryServiceStatus(svc, &mut status) == 0 || status.dwCurrentState == SERVICE_STOPPED {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            }
        }
        if err == 0 && matches!(op, Op::Start | Op::Restart) && StartServiceW(svc, 0, null()) == 0 {
            err = GetLastError();
        }
        CloseServiceHandle(svc);
        CloseServiceHandle(scm);
        err
    }
}
