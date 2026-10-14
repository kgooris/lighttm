//! Users tab: interactive sessions from Remote Desktop Services (WTS).

use core::ptr::null_mut;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::RemoteDesktop::*;

use crate::util::from_wide_ptr;

#[derive(Clone)]
pub struct Session {
    pub id: u32,
    pub user: String,
    pub active: bool,
}

pub fn sessions() -> Vec<Session> {
    let mut out = Vec::new();
    unsafe {
        let mut info: *mut WTS_SESSION_INFOW = null_mut();
        let mut count = 0u32;
        if WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count) == 0 {
            return out;
        }
        for s in core::slice::from_raw_parts(info, count as usize) {
            let mut name: *mut u16 = null_mut();
            let mut bytes = 0u32;
            if WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, s.SessionId, WTSUserName, &mut name, &mut bytes) != 0 {
                let user = from_wide_ptr(name);
                WTSFreeMemory(name.cast());
                if !user.is_empty() {
                    out.push(Session { id: s.SessionId, user, active: s.State == WTSActive });
                }
            }
        }
        WTSFreeMemory(info.cast());
    }
    out
}

pub fn disconnect(id: u32) -> Result<(), u32> {
    if unsafe { WTSDisconnectSession(WTS_CURRENT_SERVER_HANDLE, id, 0) } != 0 { Ok(()) } else { Err(unsafe { GetLastError() }) }
}

pub fn sign_off(id: u32) -> Result<(), u32> {
    if unsafe { WTSLogoffSession(WTS_CURRENT_SERVER_HANDLE, id, 0) } != 0 { Ok(()) } else { Err(unsafe { GetLastError() }) }
}
