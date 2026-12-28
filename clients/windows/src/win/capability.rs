//! Look at what works here, without capturing, reading or pressing anything.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::{ax, capture, monitor};
use crate::capability::Capability;

/// Is this program elevated? No when Windows does not say.
pub fn administrator() -> bool {
    // SAFETY: a pseudo handle that needs no closing.
    elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

/// Is that process elevated? None: Windows does not say. A process that a
/// usual one may not ask is one with more rights.
pub(super) fn elevated(process: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0;
    // SAFETY: a token opened and closed here; a sized out structure.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let known = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        known.ok().map(|()| elevation.TokenIsElevated != 0)
    }
}

/// Not on a thread with windows: it joins COM as a session's thread does, and
/// can take a moment. The hooks are set and taken off again, so not while a
/// session is open.
pub fn look() -> Capability {
    let ready = super::init();
    let when_ready = |f: &dyn Fn() -> Result<(), String>| ready.clone().and_then(|()| f());
    Capability {
        capture: when_ready(&|| capture::WinCapture::new(None).map(drop)),
        ui_automation: when_ready(&|| ax::WinAx::new(false).map(drop)),
        stop_keys: when_ready(&|| monitor::Monitor::start().map(drop)),
        administrator: administrator(),
    }
}
