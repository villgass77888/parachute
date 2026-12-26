//! The one place that makes a top-level window. Each is left out of every
//! capture, and Windows is asked whether it really is.

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumThreadWindows, GetCursorPos, GetWindowDisplayAffinity, HCURSOR,
    HWND_TOPMOST, IDC_ARROW, LoadCursorW, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow,
    WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_SYSCOLORCHANGE, WNDCLASSW, WNDPROC,
};
use windows::core::{BOOL, PCWSTR};

use crate::ask_box::Sides;

pub fn instance() -> HINSTANCE {
    // SAFETY: the handle of this program itself; it is never freed.
    unsafe { GetModuleHandleW(None) }
        .map(|m| HINSTANCE(m.0))
        .unwrap_or_default()
}

/// Register a window class; an error when Windows refuses it.
pub fn register(class: PCWSTR, procedure: WNDPROC) -> Result<(), String> {
    // SAFETY: the class name is static and the procedure lives as long as the program.
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: procedure,
            hInstance: instance(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or(HCURSOR::default()),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(format!("window class: {}", windows::core::Error::from_thread()));
        }
    }
    Ok(())
}

/// For a window that only shows something.
pub extern "system" fn quiet(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // Only this program takes it away.
        WM_CLOSE => LRESULT(0),
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub struct Spec {
    pub class: PCWSTR,
    pub title: PCWSTR,
    pub style: WINDOW_STYLE,
    pub ex_style: WINDOW_EX_STYLE,
    /// Left, top, width, height in physical pixels.
    pub rect: [i32; 4],
    /// It stays right above this one, and goes with it.
    pub owner: Option<HWND>,
}

/// A top-level window of this program, made hidden. Destroyed when it drops.
pub struct Window {
    pub hwnd: HWND,
    excluded: bool,
}

/// Make a top-level window.
pub fn create(spec: &Spec) -> Result<Window, String> {
    // SAFETY: a registered class and static strings; the window is destroyed in Drop.
    let hwnd = unsafe {
        CreateWindowExW(
            spec.ex_style,
            spec.class,
            spec.title,
            spec.style,
            spec.rect[0],
            spec.rect[1],
            spec.rect[2],
            spec.rect[3],
            spec.owner,
            None,
            Some(instance()),
            None,
        )
    }
    .map_err(|e| format!("window: {e}"))?;
    let mut affinity = 0;
    // SAFETY: a window of this process and a valid out pointer.
    let excluded = unsafe {
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok()
            && GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
            && affinity == WDA_EXCLUDEFROMCAPTURE.0
    };
    Ok(Window { hwnd, excluded })
}

/// Windows does not paint it on the screen, but for all else it is there. For
/// a moment only.
pub fn cloak(hwnd: HWND, on: bool) {
    let on = BOOL::from(on);
    // SAFETY: a window of this thread, and a value that outlives the call.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            std::ptr::from_ref(&on).cast(),
            size_of::<BOOL>() as u32,
        )
    };
}

/// Every window of this thread gets its colours anew, soon.
pub fn dress_again() {
    extern "system" fn tell(hwnd: HWND, _: LPARAM) -> BOOL {
        // SAFETY: a window of this thread; no pointers.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_SYSCOLORCHANGE, WPARAM(0), LPARAM(0));
        }
        true.into()
    }
    // SAFETY: a static function that takes no data.
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(tell), LPARAM(0));
    }
}

/// A window whose inside is `width` by `height`, with its frame.
pub fn outer(style: WINDOW_STYLE, width: i32, height: i32, dpi: u32) -> (i32, i32) {
    let mut r = RECT {
        right: width,
        bottom: height,
        ..Default::default()
    };
    // SAFETY: a valid in and out structure.
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi);
    }
    (r.right - r.left, r.bottom - r.top)
}

/// A screen a window can go on.
pub struct Monitor {
    pub dpi: u32,
    /// All of it, and without the taskbar; None when Windows does not say.
    sides: Option<(RECT, RECT)>,
}

/// The screen the pointer is on.
pub fn pointer_monitor() -> Monitor {
    let mut at = POINT::default();
    // SAFETY: a valid out pointer.
    unsafe {
        let _ = GetCursorPos(&mut at);
        Monitor::asked(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY))
    }
}

impl Monitor {
    fn asked(monitor: HMONITOR) -> Monitor {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut dpi_y) = (96, 96);
        // SAFETY: valid out pointers.
        let known = unsafe {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            GetMonitorInfoW(monitor, &mut info).as_bool()
        };
        Monitor {
            dpi,
            sides: known.then_some((info.rcMonitor, info.rcWork)),
        }
    }

    /// The main one, which has the tray.
    pub fn main() -> Monitor {
        // SAFETY: a point; the main screen always starts there.
        Monitor::asked(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
    }

    /// The one most of a window is on.
    pub fn of(hwnd: HWND) -> Monitor {
        // SAFETY: any handle may be asked.
        Monitor::asked(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) })
    }

    /// All of the screen, and the part without the taskbar.
    pub fn sides(&self) -> Option<(Sides, Sides)> {
        let sides = |r: RECT| [r.left, r.top, r.right, r.bottom];
        self.sides.map(|(screen, work)| (sides(screen), sides(work)))
    }

    /// Put a window whose inside is `width` by `height` in the middle.
    pub fn centre(&self, hwnd: HWND, style: WINDOW_STYLE, width: i32, height: i32) {
        let Some((_, work)) = self.sides else { return };
        let (width, height) = outer(style, width, height, self.dpi);
        // SAFETY: a window of this thread.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                work.left + (work.right - work.left - width) / 2,
                (work.top + (work.bottom - work.top - height) / 2).max(work.top),
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

impl Window {
    /// Windows says it is in no capture.
    pub fn excluded(&self) -> bool {
        self.excluded
    }

    /// Show it, unless it would be captured. True when it is on screen.
    pub fn show(&self, capturing: bool) -> bool {
        self.show_as(capturing, false)
    }

    /// `quietly`: above everything, and whatever has the keyboard keeps it.
    pub fn show_as(&self, capturing: bool, quietly: bool) -> bool {
        if !crate::may_show(self.excluded, capturing) {
            return false;
        }
        // SAFETY: a window of this thread.
        unsafe {
            if quietly {
                // Showing it alone leaves it under other topmost windows.
                let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            } else {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
            }
        }
        true
    }

    pub fn hide(&self) {
        // SAFETY: a window of this thread.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: made on this thread; destroying it twice only fails.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
