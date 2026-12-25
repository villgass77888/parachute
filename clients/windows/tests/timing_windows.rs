//! How long the real Windows backends take on this desktop: one frame to
//! JPEG (full screen and Private mode) and one accessibility tree. These
//! print numbers and never assert a time: a slow PC is not a failure.
//!
//! They open the fixture window on display 1 and capture the screen in
//! memory only: no frame is saved or sent, and no key or pointer event is
//! posted. They run only with FREEFALL_WINDOWS_E2E=1, each in its own process
//! (the capture scope is fixed when the backends are built):
//! `clients/windows/scripts/dev.ps1 timing -OnThisDesktop`.
//!
//! Windows sends a frame only when something changed; a still screen reuses
//! the last one and skips the readback. So "changed" changes the fixture's
//! Name field before each grab, and "still" shows the cheaper case.
#![cfg(windows)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use freefall_client_core::backend::{Backends, Frame};
use freefall_client_core::privacy::{self, CaptureScope, TargetBinding};
use freefall_windows::win;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetDlgItem, SendMessageW, WM_SETTEXT};
use windows::core::{HSTRING, PCWSTR, w};

const WARM_UP: usize = 5;
const GRABS: usize = 50;
const TREES: usize = 20;
/// Two frames at 60 Hz and some room: the change is on screen and queued.
const SETTLE: Duration = Duration::from_millis(50);
/// The fixture's Name field (`NAME_ID` in src/bin/fixture.rs).
const NAME_ID: i32 = 1;

fn enabled() -> bool {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        eprintln!("skipped: set FREEFALL_WINDOWS_E2E=1 on a Windows desktop you can give to the test");
        return false;
    }
    true
}

struct Fixture {
    child: Child,
    name_field: HWND,
    target: TargetBinding,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Fixture {
    /// Topmost, so its changes really are on the captured screen.
    fn start() -> Fixture {
        let mut child = Command::new(env!("CARGO_BIN_EXE_freefall-fixture"))
            .arg("--topmost")
            .stdout(Stdio::piped())
            .spawn()
            .expect("start the fixture");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .expect("the fixture's first line");
        assert_eq!(line.trim(), format!("ready pid={}", child.id()));
        let deadline = Instant::now() + Duration::from_secs(10);
        let target = loop {
            match win::find_target("freefall-fixture") {
                Ok(t) => break t,
                Err(e) if Instant::now() > deadline => panic!("{e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        assert_eq!(target.pid, child.id(), "another fixture is open; close it first");
        // SAFETY: window lookups; the fixture is this test's own process.
        let name_field = unsafe {
            let window = FindWindowW(w!("FreefallFixture"), PCWSTR::null()).expect("the fixture window");
            GetDlgItem(Some(window), NAME_ID).expect("the Name field")
        };
        Fixture {
            child,
            name_field,
            target,
        }
    }

    /// Change what is on screen, as an app the agent works in does.
    fn change(&self, i: usize) {
        let text = HSTRING::from(format!("frame {i}"));
        // SAFETY: WM_SETTEXT is marshalled between processes; the string
        // outlives the call, which returns once the field took it.
        unsafe {
            SendMessageW(
                self.name_field,
                WM_SETTEXT,
                Some(WPARAM(0)),
                Some(LPARAM(text.as_ptr() as isize)),
            );
        }
    }
}

/// One capture as `Client::capture_once` makes it, password managers hidden:
/// layout, windows, plan, grab, JPEG.
fn grab(b: &mut Backends, scope: &CaptureScope) -> Frame {
    b.capture.refresh();
    let display = scope.display();
    let bounds = b.capture.display_bounds(display).expect("display 1");
    let mut plan = privacy::plan_capture(scope, bounds, &b.capture.windows()).expect("a capture plan");
    plan.hide = privacy::hidden_rects(&b.capture.password_manager_windows(), plan.region);
    plan.hide_password_managers = true;
    let f = b.capture.grab(display, &plan).expect("a frame");
    assert_eq!(&f.jpeg[..2], &[0xFF, 0xD8], "a JPEG");
    f
}

fn report(what: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    // Nearest rank: always a time that was measured.
    let at = |q: f64| ms[((ms.len() as f64 * q).ceil() as usize).clamp(1, ms.len()) - 1];
    println!(
        "timing: {what}: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms (n={}, {} build)",
        at(0.50),
        at(0.95),
        at(1.0),
        ms.len(),
        if cfg!(debug_assertions) { "debug" } else { "release" }
    );
}

fn time_grabs(what: &str, b: &mut Backends, scope: &CaptureScope, fx: &Fixture) {
    let mut size = (0, 0);
    for i in 0..WARM_UP {
        fx.change(i);
        std::thread::sleep(SETTLE);
        let f = grab(b, scope);
        size = (f.width, f.height);
    }
    for changed in [true, false] {
        let mut ms = Vec::with_capacity(GRABS);
        for i in 0..GRABS {
            if changed {
                fx.change(WARM_UP + i);
                std::thread::sleep(SETTLE);
            }
            let start = Instant::now();
            grab(b, scope);
            ms.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        let screen = if changed { "changed" } else { "still" };
        report(&format!("{what} {}x{}, {screen} screen", size.0, size.1), ms);
    }
}

#[test]
fn full_screen_frame_to_jpeg() {
    if !enabled() {
        return;
    }
    win::init().unwrap();
    let fx = Fixture::start();
    let mut b = win::backends(None, false).unwrap();
    time_grabs(
        "full-screen frame",
        &mut b,
        &CaptureScope::FullScreen { display: 1 },
        &fx,
    );
}

#[test]
fn private_mode_frame_to_jpeg() {
    if !enabled() {
        return;
    }
    win::init().unwrap();
    let fx = Fixture::start();
    let mut b = win::backends(Some(fx.target), true).unwrap();
    let scope = CaptureScope::Private {
        display: 1,
        binding: fx.target,
        name: "freefall-fixture".into(),
    };
    time_grabs("Private-mode frame", &mut b, &scope, &fx);
}

#[test]
fn accessibility_tree_read() {
    if !enabled() {
        return;
    }
    win::init().unwrap();
    let fx = Fixture::start();
    let mut b = win::backends(Some(fx.target), true).unwrap();
    let region = b.capture.display_bounds(1).unwrap();
    let size = [region[2] as u32, region[3] as u32];
    let mut ms = Vec::with_capacity(TREES);
    for _ in 0..TREES {
        let start = Instant::now();
        let tree = b.ax.tree(fx.target, region, size).unwrap();
        ms.push(start.elapsed().as_secs_f64() * 1000.0);
        assert!(!tree.is_empty(), "the fixture has a tree");
    }
    report("accessibility tree of the fixture", ms);
}
