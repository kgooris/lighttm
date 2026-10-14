//! Process enumeration via NtQuerySystemInformation(SystemProcessInformation).

use core::ffi::c_void;
use core::mem::offset_of;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, info: *mut c_void, len: u32, ret_len: *mut u32) -> i32;
}

const SYSTEM_PROCESS_INFORMATION: u32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

/// x64 layout of SYSTEM_PROCESS_INFORMATION (thread array follows, unused here).
#[repr(C)]
struct SystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    read_operation_count: i64,
    write_operation_count: i64,
    other_operation_count: i64,
    read_transfer_count: i64,
    write_transfer_count: i64,
    other_transfer_count: i64,
}

const _: () = assert!(offset_of!(SystemProcessInformation, image_name) == 56);
const _: () = assert!(offset_of!(SystemProcessInformation, unique_process_id) == 80);
const _: () = assert!(offset_of!(SystemProcessInformation, read_transfer_count) == 232);
const _: () = assert!(size_of::<SystemProcessInformation>() == 256);

pub struct ProcInfo {
    pub pid: u32,
    pub ppid: u32,
    pub session: u32,
    pub base_priority: i32,
    /// All threads are suspended (Task Manager's "Suspended" status).
    pub suspended: bool,
    pub name: String,
    pub create_time: i64,
    /// Kernel + user time in 100 ns units.
    pub cpu_time: u64,
    pub private_ws: u64,
    /// Read + write transfer bytes (all I/O, not only disk).
    pub io_bytes: u64,
    pub threads: u32,
    pub handles: u32,
}

/// Snapshot of all processes. `buf` is reused between calls to avoid reallocation.
pub fn processes(buf: &mut Vec<u64>) -> Vec<ProcInfo> {
    if buf.is_empty() {
        buf.resize(256 * 1024 / 8, 0);
    }
    loop {
        let bytes = (buf.len() * 8) as u32;
        let mut needed = 0u32;
        let status = unsafe {
            NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, buf.as_mut_ptr().cast(), bytes, &mut needed)
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            // Processes can appear between calls; leave headroom.
            let want = (needed as usize).max(bytes as usize) + 64 * 1024;
            buf.resize(want / 8 + 1, 0);
            continue;
        }
        if status < 0 {
            return Vec::new();
        }
        break;
    }

    let mut out = Vec::with_capacity(400);
    let base = buf.as_ptr().cast::<u8>();
    let mut offset = 0usize;
    loop {
        let p = unsafe { &*base.add(offset).cast::<SystemProcessInformation>() };
        let pid = p.unique_process_id as u32;
        let name = if p.image_name.buffer.is_null() {
            if pid == 0 { "System Idle Process".to_string() } else { "System".to_string() }
        } else {
            let s = unsafe {
                core::slice::from_raw_parts(p.image_name.buffer, p.image_name.length as usize / 2)
            };
            String::from_utf16_lossy(s)
        };
        // SYSTEM_THREAD_INFORMATION entries (80 bytes each) follow the process entry.
        let threads = unsafe { base.add(offset + size_of::<SystemProcessInformation>()) };
        let suspended = p.number_of_threads > 0
            && (0..p.number_of_threads as usize).all(|i| unsafe {
                let t = threads.add(i * 80);
                let state = *(t.add(68) as *const u32);
                let wait_reason = *(t.add(72) as *const u32);
                state == 5 && wait_reason == 5 // Waiting / Suspended
            });
        out.push(ProcInfo {
            pid,
            ppid: p.inherited_from_unique_process_id as u32,
            session: p.session_id,
            base_priority: p.base_priority,
            suspended,
            name,
            create_time: p.create_time,
            cpu_time: (p.kernel_time + p.user_time) as u64,
            private_ws: p.working_set_private_size as u64,
            io_bytes: (p.read_transfer_count + p.write_transfer_count) as u64,
            threads: p.number_of_threads,
            handles: p.handle_count,
        });
        if p.next_entry_offset == 0 {
            break;
        }
        offset += p.next_entry_offset as usize;
    }
    out
}
