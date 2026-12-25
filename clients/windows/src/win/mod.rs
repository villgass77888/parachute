//! The real Windows backends. Compiled on Windows only; every decision they
//! make lives in the OS-neutral modules next to this one, tested on any OS.

pub mod ax;
pub mod capability;
pub mod capture;
pub mod input;
pub mod jpeg;
pub mod mic;
pub mod monitor;
pub mod probe;

use std::marker::PhantomData;
use std::sync::{Mutex, PoisonError};

use freefall_client_core::backend::Backends;
use freefall_client_core::privacy::TargetBinding;
use freefall_client_core::session::UserMonitor;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx};
use windows::Win32::UI::HiDpi::{
    AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetThreadDpiAwarenessContext,
    SetProcessDpiAwarenessContext,
};

use crate::winlist;

/// The COM apartment is kept for the life of the process (see [`init`]).
static MTA_KEPT: Mutex<bool> = Mutex::new(false);

/// On the thread that runs a session, before anything else here: per-monitor
/// DPI awareness (every coordinate is a physical pixel) and a COM apartment.
///
/// The apartment never ends. Left to itself it is torn down when the last
/// thread in it ends, and Windows' screen capture does not survive that: the
/// process crashes within half a second, before a second session starts.
pub fn init() -> Result<(), String> {
    let mut kept = MTA_KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: process-wide settings, called before any window or COM object.
    unsafe {
        // Fails when already set (by a manifest): checked below.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if !*kept {
            // The cookie would release it: dropped on purpose.
            let _ = CoIncrementMTAUsage().map_err(|e| format!("COM: {e}"))?;
            *kept = true;
        }
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_err() {
            return Err(format!("COM: {}", windows::core::Error::from(hr)));
        }
    }
    require_physical_pixels()
}

/// Capture, element rects and input all assume physical pixels: an error
/// unless this thread runs per-monitor DPI aware (v2).
pub fn require_physical_pixels() -> Result<(), String> {
    // SAFETY: no pointers; reads this thread's own setting.
    let aware = unsafe {
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
    };
    if !aware.as_bool() {
        return Err("display scaling: this program does not run per-monitor DPI aware (v2)".into());
    }
    Ok(())
}

/// The Windows side of a program that runs many sessions, one after another.
/// Make it once, on the thread that runs them; it stays there, as the COM
/// objects of its sessions do.
pub struct Runtime {
    _this_thread: PhantomData<*const ()>,
}

impl Runtime {
    pub fn new() -> Result<Runtime, String> {
        init()?;
        Ok(Runtime {
            _this_thread: PhantomData,
        })
    }

    /// Backends for one session, with nothing left over from the one before.
    pub fn backends(&self, target: Option<TargetBinding>, background: bool) -> Result<Backends, String> {
        backends(target, background)
    }

    /// What a session needs: its backends, and its own input hooks behind the
    /// monitor. Without live hooks there is no session. The hooks come off
    /// when the monitor drops, with the session.
    pub fn session(&self, target: Option<TargetBinding>, background: bool) -> Result<(Backends, UserMonitor), String> {
        let monitor = monitor::Monitor::start()?;
        let backends = self.backends(target, background)?;
        Ok((backends, Box::new(move || monitor.drain())))
    }
}

/// The app instance for `--private NAME`: the process of the topmost visible
/// window whose executable is NAME.exe (a Store app's through its frame).
/// When none matches, the error lists the windows that were considered.
pub fn find_target(name: &str) -> Result<TargetBinding, String> {
    winlist::find_target_in(
        &probe::raw_windows(),
        name,
        std::process::id(),
        &probe::memo_start_time(),
        &probe::image_path,
        &probe::title,
    )
}

/// The running apps `--private NAME` could share, topmost first.
pub fn shareable_apps() -> Vec<String> {
    winlist::shareable(
        &probe::raw_windows(),
        std::process::id(),
        &probe::memo_start_time(),
        &probe::image_path,
    )
}

/// Capture, UI Automation, input and the process probe. `target` is the
/// bound instance in Private mode; None for full screen.
pub fn backends(target: Option<TargetBinding>, background: bool) -> Result<Backends, String> {
    Ok(Backends {
        capture: Box::new(capture::WinCapture::new(target)?),
        ax: Box::new(ax::WinAx::new(background)?),
        input: Box::new(input::WinInput::default()),
        probe: Box::new(probe::WinProbe),
    })
}
