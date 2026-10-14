//! Process actions from Task Manager's context menus.

use core::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Diagnostics::Debug::{MiniDumpWithFullMemory, MiniDumpWriteDump};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::i18n::{t, tf};
use crate::sampler::Proc;
use crate::util::wide;

fn with_process<T>(pid: u32, access: PROCESS_ACCESS_RIGHTS, f: impl FnOnce(HANDLE) -> Result<T, u32>) -> Result<T, u32> {
    unsafe {
        let h = OpenProcess(access, 0, pid);
        if h.is_null() {
            return Err(GetLastError());
        }
        let r = f(h);
        CloseHandle(h);
        r
    }
}

fn check(ok: windows_sys::core::BOOL) -> Result<(), u32> {
    if ok != 0 { Ok(()) } else { Err(unsafe { GetLastError() }) }
}

pub fn end_process(pid: u32) -> Result<(), u32> {
    with_process(pid, PROCESS_TERMINATE, |h| check(unsafe { TerminateProcess(h, 1) }))
}

/// Ends a process and all its descendants (children first). Parent links are
/// validated with start times, since PIDs are reused.
pub fn end_process_tree(pid: u32, procs: &[Proc]) -> Result<(), u32> {
    fn collect(pid: u32, created: i64, procs: &[Proc], out: &mut Vec<u32>) {
        for c in procs.iter().filter(|c| c.ppid == pid && c.create_time >= created && c.pid != pid) {
            collect(c.pid, c.create_time, procs, out);
        }
        out.push(pid);
    }
    let created = procs.iter().find(|p| p.pid == pid).map_or(0, |p| p.create_time);
    let mut order = Vec::new();
    collect(pid, created, procs, &mut order);
    let mut first_err = Ok(());
    for p in order {
        if let Err(e) = end_process(p) {
            if first_err.is_ok() {
                first_err = Err(e);
            }
        }
    }
    first_err
}

pub const PRIORITIES: [(&str, PROCESS_CREATION_FLAGS, i32); 6] = [
    ("Realtime", REALTIME_PRIORITY_CLASS, 24),
    ("High", HIGH_PRIORITY_CLASS, 13),
    ("Above normal", ABOVE_NORMAL_PRIORITY_CLASS, 10),
    ("Normal", NORMAL_PRIORITY_CLASS, 8),
    ("Below normal", BELOW_NORMAL_PRIORITY_CLASS, 6),
    ("Low", IDLE_PRIORITY_CLASS, 4),
];

pub fn set_priority(pid: u32, class: PROCESS_CREATION_FLAGS) -> Result<(), u32> {
    with_process(pid, PROCESS_SET_INFORMATION, |h| check(unsafe { SetPriorityClass(h, class) }))
}

/// Task Manager's Efficiency mode = EcoQoS (execution-speed power throttling)
/// plus low base priority. Turning it off restores normal priority.
pub fn set_efficiency(pid: u32, on: bool) -> Result<(), u32> {
    with_process(pid, PROCESS_SET_INFORMATION, |h| unsafe {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        };
        check(SetProcessInformation(h, ProcessPowerThrottling, (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(), size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32))?;
        check(SetPriorityClass(h, if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS }))
    })
}

pub fn get_affinity(pid: u32) -> Result<(usize, usize), u32> {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| unsafe {
        let (mut process, mut system) = (0usize, 0usize);
        check(GetProcessAffinityMask(h, &mut process, &mut system))?;
        Ok((process, system))
    })
}

pub fn set_affinity(pid: u32, mask: usize) -> Result<(), u32> {
    with_process(pid, PROCESS_SET_INFORMATION, |h| check(unsafe { SetProcessAffinityMask(h, mask) }))
}

/// Full memory dump to %TEMP%\<name>.DMP, like Task Manager's "Create memory dump file".
pub fn create_dump(pid: u32, name: &str) -> Result<String, u32> {
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    let path = format!("{}\\{stem}.DMP", std::env::temp_dir().display());
    let wpath = wide(&path);
    with_process(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, |h| unsafe {
        let file = CreateFileW(wpath.as_ptr(), GENERIC_WRITE, 0, null(), CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, null_mut());
        if file == INVALID_HANDLE_VALUE {
            return Err(GetLastError());
        }
        let ok = MiniDumpWriteDump(h, pid, file, MiniDumpWithFullMemory, null(), null(), null());
        let err = GetLastError();
        CloseHandle(file);
        if ok == 0 { Err(err) } else { Ok(path.clone()) }
    })
}

pub fn switch_to(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

/// The shell's Run dialog (shell32 ordinal 61) for "Run new task".
pub fn run_new_task(owner: HWND) {
    unsafe {
        let lib = LoadLibraryW(wide("shell32.dll").as_ptr());
        if lib.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(lib, 61usize as *const u8) {
            let run: extern "system" fn(HWND, HICON, *const u16, *const u16, *const u16, u32) = core::mem::transmute(f);
            let title = wide(t("Create new task"));
            let desc = wide(t("Type the name of a program, folder, document, or Internet resource, and Windows will open it for you."));
            run(owner, null_mut(), null(), title.as_ptr(), desc.as_ptr(), 0);
        }
    }
}

pub fn restart_explorer(pid: u32) -> Result<(), u32> {
    end_process(pid)?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    crate::util::shell_open("explorer.exe", "");
    Ok(())
}

pub fn error_text(code: u32) -> String {
    match code {
        ERROR_ACCESS_DENIED => t("Access is denied. Run LightTM as administrator to manage this process.").into(),
        ERROR_INVALID_PARAMETER => t("The process no longer exists.").into(),
        _ => tf("The operation failed (error {0}).", &[&code.to_string()]),
    }
}
