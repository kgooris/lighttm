//! Per-process network bytes from a real-time ETW session on the
//! Microsoft-Windows-Kernel-Network provider. Needs administrator rights;
//! without them `NetMonitor::start` returns `None` and the column shows "–".

use core::ptr::null;
use std::collections::HashMap;
use std::sync::Mutex;

use windows_sys::Win32::System::Diagnostics::Etw::*;
use windows_sys::core::GUID;

use crate::util::wide;

const SESSION: &str = "LightTM-Network";
const KERNEL_NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);

static BYTES: Mutex<Option<HashMap<u32, u64>>> = Mutex::new(None);

pub struct NetMonitor {
    properties: Vec<u64>,
}

fn h64<T>(h: &T) -> u64 {
    unsafe { core::mem::transmute_copy(h) }
}

fn new_properties() -> Vec<u64> {
    let size = size_of::<EVENT_TRACE_PROPERTIES>() + 1024;
    let mut buf = vec![0u64; size / 8 + 1];
    let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    unsafe {
        (*p).Wnode.BufferSize = size as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1; // QPC timestamps
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).FlushTimer = 1;
        (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    }
    buf
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    let r = unsafe { &*record };
    // 10/11 TCP v4 send/recv, 26/27 TCP v6, 42/43 UDP v4, 58/59 UDP v6.
    // All templates start with: PID (u32), size (u32).
    if !matches!(r.EventHeader.EventDescriptor.Id, 10 | 11 | 26 | 27 | 42 | 43 | 58 | 59) || r.UserDataLength < 8 {
        return;
    }
    let (pid, size) = unsafe {
        let d = r.UserData as *const u32;
        (d.read_unaligned(), d.add(1).read_unaligned())
    };
    if let Ok(mut g) = BYTES.lock() {
        *g.get_or_insert_with(HashMap::new).entry(pid).or_default() += size as u64;
    }
}

impl NetMonitor {
    pub fn start() -> Option<NetMonitor> {
        let name = wide(SESSION);
        let mut properties = new_properties();
        unsafe {
            // A previous run that crashed may have left the session running.
            let mut stale = new_properties();
            ControlTraceW(core::mem::zeroed(), name.as_ptr(), stale.as_mut_ptr().cast(), EVENT_TRACE_CONTROL_STOP);

            let mut session: CONTROLTRACE_HANDLE = core::mem::zeroed();
            if StartTraceW(&mut session, name.as_ptr(), properties.as_mut_ptr().cast()) != 0 {
                return None;
            }
            let rc = EnableTraceEx2(
                session,
                &KERNEL_NETWORK,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                TRACE_LEVEL_INFORMATION as u8,
                0x10 | 0x20, // KERNEL_NETWORK_KEYWORD_IPV4 | IPV6
                0,
                0,
                null(),
            );
            if rc != 0 {
                ControlTraceW(session, null(), properties.as_mut_ptr().cast(), EVENT_TRACE_CONTROL_STOP);
                return None;
            }
        }
        std::thread::spawn(|| unsafe {
            let mut name = wide(SESSION);
            let mut log: EVENT_TRACE_LOGFILEW = core::mem::zeroed();
            log.LoggerName = name.as_mut_ptr();
            log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            log.Anonymous2.EventRecordCallback = Some(on_event);
            let h = OpenTraceW(&mut log);
            if h64(&h) == u64::MAX {
                return;
            }
            ProcessTrace(&h, 1, null(), null()); // returns when the session stops
            CloseTrace(h);
        });
        Some(NetMonitor { properties })
    }

    /// Bytes per PID since the previous call.
    pub fn take() -> HashMap<u32, u64> {
        BYTES.lock().ok().and_then(|mut g| g.take()).unwrap_or_default()
    }
}

/// Stops the trace session by name (no-op when it isn't running). Used at exit in
/// case the sampling thread that owns the monitor is stuck.
pub fn stop_session() {
    let name = wide(SESSION);
    let mut properties = new_properties();
    unsafe {
        ControlTraceW(core::mem::zeroed(), name.as_ptr(), properties.as_mut_ptr().cast(), EVENT_TRACE_CONTROL_STOP);
    }
}

impl Drop for NetMonitor {
    fn drop(&mut self) {
        let name = wide(SESSION);
        unsafe {
            ControlTraceW(core::mem::zeroed(), name.as_ptr(), self.properties.as_mut_ptr().cast(), EVENT_TRACE_CONTROL_STOP);
        }
    }
}
