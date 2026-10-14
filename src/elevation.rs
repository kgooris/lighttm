//! Running as administrator on demand. LightTM starts with normal rights (so
//! other apps' keyboard shortcuts keep working while it has focus) and can
//! restart itself elevated when an action needs it.

use core::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::util::{from_wide_buf, wide};

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        ) != 0;
        CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Starts a new elevated LightTM on `page` (UAC prompt). Returns true when it
/// started; false when the user declined the prompt or it failed.
pub fn restart_elevated(owner: HWND, page: usize) -> bool {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 {
        return false;
    }
    let exe = wide(&from_wide_buf(&buf[..n as usize]));
    let args = wide(&format!("--page={page}"));
    let verb = wide("runas");
    // ShellExecute returns a value > 32 on success.
    let r = unsafe { ShellExecuteW(owner, verb.as_ptr(), exe.as_ptr(), args.as_ptr(), null(), SW_SHOWNORMAL) };
    r as usize > 32
}

/// `--page=<n>` from the command line (used when restarting elevated).
pub fn page_argument() -> Option<usize> {
    std::env::args().find_map(|a| a.strip_prefix("--page=").and_then(|v| v.parse().ok()))
}
