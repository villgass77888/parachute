//! The one place that makes a top-level window. Each is left out of every
//! capture, and Windows is asked whether it really is.

use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetWindowDisplayAffinity, HCURSOR, IDC_ARROW, LoadCursorW, RegisterClassW, SW_HIDE,
    SW_SHOW, SetWindowDisplayAffinity, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
    WNDPROC,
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
