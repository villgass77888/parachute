//! FixtureApp for Windows: the end-to-end test's target. A borderless window
//! (no title bar, so its accessibility tree holds only these controls) with
//! a Name field, a Password field holding a known secret, and a button.
//! It prints `ready pid=N` once shown, `pressed name=TEXT` on every press of
//! the button, and exits by itself after two minutes.
//!
//! ```text
//! freefall-fixture [--at X,Y] [--topmost] [--dpi unaware|system|permonitor] [--report-name]
//! ```
//!
//! Without switches it sits at 120,120, is not topmost and sets no DPI
//! awareness. `--report-name` also prints `name=TEXT` on every change of the
//! Name field; it is a switch because tests that wait for `pressed` read the
//! first line after `ready`.

/// `--dpi`: the awareness the window runs with. Not given: none is set, so
/// Windows treats the process as unaware and scales it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dpi {
    Unaware,
    System,
    PerMonitor,
}

#[derive(Debug, PartialEq)]
struct Options {
    at: (i32, i32),
    topmost: bool,
    dpi: Option<Dpi>,
    report_name: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut o = Options {
        at: (120, 120),
        topmost: false,
        dpi: None,
        report_name: false,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--topmost" => o.topmost = true,
            "--report-name" => o.report_name = true,
            "--at" => {
                let v = args.next().ok_or("--at needs X,Y")?;
                let at = v
                    .split_once(',')
                    .and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)));
                o.at = at.ok_or(format!("--at needs X,Y in whole pixels, not {v:?}"))?;
            }
            "--dpi" => {
                o.dpi = Some(match args.next().as_deref() {
                    Some("unaware") => Dpi::Unaware,
                    Some("system") => Dpi::System,
                    Some("permonitor") => Dpi::PerMonitor,
                    _ => return Err("--dpi needs unaware, system or permonitor".into()),
                });
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(o)
}

fn main() {
    let options = match parse(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("fixture: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = app::run(options) {
        eprintln!("fixture: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
mod app {
    pub fn run(options: super::Options) -> Result<(), String> {
        let super::Options {
            at,
            topmost,
            dpi,
            report_name,
        } = options;
        let _ = (at, topmost, dpi, report_name);
        Err("a Win32 app; it runs on Windows only".into())
    }
}

#[cfg(windows)]
mod app {
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, DPI_AWARENESS_CONTEXT_UNAWARE,
        SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BN_CLICKED, BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW, DispatchMessageW, EN_CHANGE, ES_AUTOHSCROLL,
        ES_PASSWORD, GetDlgItem, GetMessageW, GetWindowTextW, HMENU, IDC_ARROW, KillTimer, LoadCursorW, MSG,
        PostQuitMessage, RegisterClassW, SW_SHOW, SetTimer, ShowWindow, TranslateMessage, WINDOW_EX_STYLE,
        WINDOW_STYLE, WM_COMMAND, WM_DESTROY, WM_TIMER, WNDCLASSW, WS_BORDER, WS_CHILD, WS_EX_TOPMOST, WS_POPUP,
        WS_TABSTOP, WS_VISIBLE,
    };
    use windows::core::{PCWSTR, w};

    pub const NAME_ID: i32 = 1;
    pub const PASSWORD_ID: i32 = 2;
    pub const BUTTON_ID: i32 = 3;
    /// The fixture's secret: the test checks it never leaves the client.
    pub const SECRET: &str = "fixture-secret-7f3a";
    const LIFETIME_MS: u32 = 120_000;
    /// `--report-name`, set once `ready` is printed, so `ready` stays the first line.
    static REPORT_NAME: AtomicBool = AtomicBool::new(false);

    fn text(hwnd: HWND, id: i32) -> String {
        // SAFETY: a child of our own window; the buffer outlives the call.
        unsafe {
            let Ok(child) = GetDlgItem(Some(hwnd), id) else {
                return String::new();
            };
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(child, &mut buf);
            String::from_utf16_lossy(&buf[..n.max(0) as usize])
        }
    }

    extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_COMMAND
                if (wparam.0 & 0xFFFF) as i32 == BUTTON_ID && ((wparam.0 >> 16) & 0xFFFF) as u32 == BN_CLICKED =>
            {
                println!("pressed name={}", text(hwnd, NAME_ID));
                let _ = std::io::stdout().flush();
                LRESULT(0)
            }
            WM_COMMAND
                if (wparam.0 & 0xFFFF) as i32 == NAME_ID
                    && ((wparam.0 >> 16) & 0xFFFF) as u32 == EN_CHANGE
                    && REPORT_NAME.load(Ordering::Relaxed) =>
            {
                println!("name={}", text(hwnd, NAME_ID));
                let _ = std::io::stdout().flush();
                LRESULT(0)
            }
            WM_TIMER => {
                // SAFETY: our own window and timer.
                unsafe {
                    let _ = KillTimer(Some(hwnd), 1);
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            // SAFETY: default handling for everything else.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn child(
        parent: HWND,
        class: PCWSTR,
        title: PCWSTR,
        style: u32,
        id: i32,
        rect: [i32; 4],
    ) -> windows::core::Result<HWND> {
        // SAFETY: a child window of our own top-level window.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                title,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                Some(parent),
                Some(HMENU(id as isize as *mut _)),
                None,
                None,
            )
        }
    }

    pub fn run(options: super::Options) -> windows::core::Result<()> {
        if let Some(dpi) = options.dpi {
            let context = match dpi {
                super::Dpi::Unaware => DPI_AWARENESS_CONTEXT_UNAWARE,
                super::Dpi::System => DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
                super::Dpi::PerMonitor => DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            };
            // SAFETY: a process-wide setting, before any window exists.
            unsafe { SetProcessDpiAwarenessContext(context) }?;
        }
        // SAFETY: a plain Win32 window on this thread with its message loop.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("FreefallFixture");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as isize as *mut _),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                if options.topmost {
                    WS_EX_TOPMOST
                } else {
                    WINDOW_EX_STYLE(0)
                },
                class,
                w!("Freefall Fixture"),
                WS_POPUP | WS_BORDER | WS_VISIBLE,
                options.at.0,
                options.at.1,
                440,
                200,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            child(hwnd, w!("STATIC"), w!("Name"), 0, 100, [12, 16, 80, 20])?;
            child(
                hwnd,
                w!("EDIT"),
                w!(""),
                (WS_BORDER | WS_TABSTOP).0 | ES_AUTOHSCROLL as u32,
                NAME_ID,
                [100, 12, 300, 26],
            )?;
            child(hwnd, w!("STATIC"), w!("Password"), 0, 101, [12, 56, 80, 20])?;
            let secret: Vec<u16> = SECRET.encode_utf16().chain(Some(0)).collect();
            child(
                hwnd,
                w!("EDIT"),
                PCWSTR(secret.as_ptr()),
                (WS_BORDER | WS_TABSTOP).0 | (ES_PASSWORD | ES_AUTOHSCROLL) as u32,
                PASSWORD_ID,
                [100, 52, 300, 26],
            )?;
            child(
                hwnd,
                w!("BUTTON"),
                w!("Press me"),
                WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                BUTTON_ID,
                [100, 110, 140, 34],
            )?;
            let _ = ShowWindow(hwnd, SW_SHOW);
            SetTimer(Some(hwnd), 1, LIFETIME_MS, None);
            println!("ready pid={}", std::process::id());
            let _ = std::io::stdout().flush();
            REPORT_NAME.store(options.report_name, Ordering::Relaxed);
            let mut msg = MSG::default();
            // 0 is WM_QUIT and -1 an error: both end the loop (never spin on -1).
            while freefall_windows::hooks::pumped(GetMessageW(&mut msg, None, 0, 0).0)
                == freefall_windows::hooks::Pumped::Message
            {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Options, String> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn no_switches_is_the_window_the_older_tests_know() {
        let o = p(&[]).unwrap();
        assert_eq!(
            (o.at, o.topmost, o.dpi, o.report_name),
            ((120, 120), false, None, false)
        );
    }

    #[test]
    fn every_switch_is_read() {
        let o = p(&["--at", "-1900,40", "--topmost", "--dpi", "permonitor", "--report-name"]).unwrap();
        assert_eq!(
            (o.at, o.topmost, o.dpi, o.report_name),
            ((-1900, 40), true, Some(Dpi::PerMonitor), true)
        );
        assert_eq!(p(&["--dpi", "unaware"]).unwrap().dpi, Some(Dpi::Unaware));
        assert_eq!(p(&["--dpi", "system"]).unwrap().dpi, Some(Dpi::System));
    }

    #[test]
    fn a_wrong_switch_is_an_error_not_a_default() {
        for bad in [
            &["--at"][..],
            &["--at", "5"],
            &["--at", "a,b"],
            &["--dpi"],
            &["--dpi", "high"],
            &["--bogus"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }
}
