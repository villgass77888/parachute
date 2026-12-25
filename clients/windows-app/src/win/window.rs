//! The one place that makes a top-level window. Each is left out of every
//! capture, and Windows is asked whether it really is.

use windows::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetCursorPos, GetWindowDisplayAffinity, HCURSOR, IDC_ARROW, LoadCursorW,
    RegisterClassW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowDisplayAffinity, SetWindowPos, ShowWindow,
    WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WNDPROC,
};
use windows::core::PCWSTR;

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

pub struct Spec {
    pub class: PCWSTR,
    pub title: PCWSTR,
    pub style: WINDOW_STYLE,
    pub ex_style: WINDOW_EX_STYLE,
    /// Left, top, width, height in physical pixels.
    pub rect: [i32; 4],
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
            None,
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
    /// Without the taskbar; None when Windows does not say.
    work: Option<RECT>,
}

/// The screen the pointer is on.
pub fn pointer_monitor() -> Monitor {
    let mut at = POINT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: valid out pointers.
    let known = unsafe {
        let _ = GetCursorPos(&mut at);
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        GetMonitorInfoW(monitor, &mut info).as_bool()
    };
    Monitor {
        dpi,
        work: known.then_some(info.rcWork),
    }
}

impl Monitor {
    /// Put a window whose inside is `width` by `height` in the middle.
    pub fn centre(&self, hwnd: HWND, style: WINDOW_STYLE, width: i32, height: i32) {
        let Some(work) = self.work else { return };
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
        if !crate::may_show(self.excluded, capturing) {
            return false;
        }
        // SAFETY: a window of this thread.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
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
