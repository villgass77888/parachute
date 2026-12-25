//! End to end on a real Windows desktop (the windows-latest runner): the real
//! backends against the Win32 fixture app and the real brain with a scripted
//! fake model. Private mode, background mode: the client reads the fixture's
//! UI Automation tree, the scripted planner types into the Name field and
//! presses the button by element number, and the fixture reports the press.
//! Also: a full-screen frame, and the hooks seeing Esc twice.
//!
//! These inject input and capture the screen, so they only run when
//! FREEFALL_WINDOWS_E2E=1 (CI sets it); elsewhere they return at once. With
//! it set, the Private-mode test needs FREEFALL_PYTHON pointing at a Python
//! with the brain installed, and fails without it rather than skipping.
#![cfg(windows)]

use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use freefall_client_core::backend::{Accessibility, AxAction, Capture, Frame};
use freefall_client_core::privacy::{self, AxNode, CapturePlan, CaptureScope, TargetBinding, WindowInfo};
use freefall_client_core::protocol::{AxElement, BrainEvent, DisplayInfo, Mode};
use freefall_client_core::safety::{Decision, InputArbiter, UserEvent, UserEventKind};
use freefall_client_core::transport::WsTransport;
use freefall_client_core::{Client, ClientConfig};
use freefall_windows::hooks::WM_KEYDOWN;
use freefall_windows::{CLIENT_NAME, win};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_ESCAPE,
    VK_F24,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_QUIT,
};

const SECRET: &str = "fixture-secret-7f3a";

fn enabled() -> bool {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        eprintln!("skipped: set FREEFALL_WINDOWS_E2E=1 on a Windows desktop you can give to the test");
        return false;
    }
    true
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn lines(child: &mut Child) -> Receiver<String> {
    let (tx, rx) = channel();
    let out = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

/// The real brain with the scripted fake model, reading its replies from `script`.
/// Only called once `enabled()`: with FREEFALL_WINDOWS_E2E=1 a missing
/// FREEFALL_PYTHON fails the test, so a CI step without it cannot pass by
/// skipping.
fn brain(script: &PathBuf) -> (Proc, String) {
    let python = std::env::var("FREEFALL_PYTHON")
        .expect("FREEFALL_WINDOWS_E2E=1 needs FREEFALL_PYTHON: a Python with the brain installed");
    let root = repo();
    let data = root.join(".scratch").join("fake-brain-windows");
    std::fs::create_dir_all(&data).unwrap();
    let mut child = Command::new(python)
        .arg(root.join("clients").join("scripts").join("fake_brain.py"))
        .args(["--provider", "fake:scripted", "--data-dir"])
        .arg(&data)
        .current_dir(&root)
        .env("FREEFALL_FAKE_SCRIPT_FILE", script)
        .env_remove("OPENAI_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start the fake brain");
    let rx = lines(&mut child);
    let line = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("fake brain printed no port");
    let port = line
        .trim()
        .strip_prefix("PORT ")
        .unwrap_or_else(|| panic!("fake brain said {line:?}"))
        .to_string();
    (Proc(child), format!("ws://127.0.0.1:{port}/v1/session"))
}

struct Fixture {
    _proc: Proc,
    pid: u32,
    out: Receiver<String>,
}

fn fixture() -> Fixture {
    let mut child = Command::new(env!("CARGO_BIN_EXE_freefall-fixture"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the fixture");
    let out = lines(&mut child);
    let ready = out.recv_timeout(Duration::from_secs(10)).expect("fixture not ready");
    let pid = ready
        .strip_prefix("ready pid=")
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("{ready:?}"));
    Fixture {
        _proc: Proc(child),
        pid,
        out,
    }
}

/// Records every tree the real backend returns.
struct RecordingAx {
    inner: Box<dyn Accessibility>,
    trees: Rc<RefCell<Vec<Vec<AxNode>>>>,
    reads: Rc<RefCell<Vec<TargetBinding>>>,
}

impl Accessibility for RecordingAx {
    fn tree(&mut self, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Result<Vec<AxNode>, String> {
        self.reads.borrow_mut().push(target);
        let t = self.inner.tree(target, region, frame)?;
        self.trees.borrow_mut().push(t.clone());
        Ok(t)
    }
    fn act(&mut self, target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<&'static str, String> {
        self.inner.act(target, element, action)
    }
}

/// Owner, width and height of one captured frame.
type FrameRecord = (Option<TargetBinding>, u32, u32);

/// Records the owner and size of every frame.
struct RecordingCapture {
    inner: Box<dyn Capture>,
    frames: Rc<RefCell<Vec<FrameRecord>>>,
}

impl Capture for RecordingCapture {
    fn displays(&self) -> Vec<DisplayInfo> {
        self.inner.displays()
    }
    fn display_bounds(&self, display: u32) -> Option<[f64; 4]> {
        self.inner.display_bounds(display)
    }
    fn windows(&self) -> Vec<WindowInfo> {
        self.inner.windows()
    }
    fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String> {
        let f = self.inner.grab(display, plan)?;
        assert_eq!(&f.jpeg[..2], &[0xFF, 0xD8], "a JPEG");
        self.frames.borrow_mut().push((f.owner, f.width, f.height));
        Ok(f)
    }
}

fn values(nodes: &[AxNode], out: &mut Vec<String>) {
    for n in nodes {
        out.extend(n.value.clone());
        out.extend(n.title.clone());
        out.extend(n.label.clone());
        values(&n.children, out);
    }
}

#[test]
fn private_background_session_types_and_presses_through_ui_automation() {
    if !enabled() {
        return;
    }
    let script = repo().join(".scratch").join("windows-e2e-script.txt");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "done \"nothing yet\"\n").unwrap();
    let (_brain, url) = brain(&script);
    win::init().unwrap();
    let fx = fixture();

    let deadline = Instant::now() + Duration::from_secs(10);
    let target = loop {
        match win::find_target("freefall-fixture") {
            Ok(t) => break t,
            Err(e) if Instant::now() > deadline => panic!("{e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    assert_eq!(target.pid, fx.pid);

    // A Background session: focus-stealing UIA actions are refused (#747);
    // typing (SetValue) and pressing (Invoke) still run.
    let mut b = win::backends(Some(target), true).unwrap();
    let trees = Rc::new(RefCell::new(Vec::new()));
    let reads = Rc::new(RefCell::new(Vec::new()));
    let frames = Rc::new(RefCell::new(Vec::new()));
    b.ax = Box::new(RecordingAx {
        inner: b.ax,
        trees: trees.clone(),
        reads: reads.clone(),
    });
    b.capture = Box::new(RecordingCapture {
        inner: b.capture,
        frames: frames.clone(),
    });

    let mut cfg = ClientConfig::new(CLIENT_NAME);
    cfg.mode = Mode::Background;
    cfg.scope = CaptureScope::Private {
        display: 1,
        binding: target,
        name: "freefall-fixture".into(),
    };
    assert_eq!(cfg.platform.as_deref(), Some("windows"));
    let t = WsTransport::connect(&url, Duration::from_secs(5)).unwrap();
    let mut c = Client::new(cfg, t, b);
    c.start(Duration::from_secs(10)).unwrap();
    assert!(c.capture_once().unwrap(), "first Private-mode frame: {:?}", c.log);

    // Number the elements exactly as the client did, then script the planner.
    let (owner, w, h) = *frames.borrow().last().unwrap();
    assert_eq!(owner, Some(target), "Private-mode frames come from the target only");
    let tree = trees.borrow().last().unwrap().clone();
    let (table, _) = privacy::element_table(&tree, target, [w, h]);
    let field = table
        .iter()
        .find(|e| e.role == "field")
        .unwrap_or_else(|| panic!("no field in {table:?}"));
    let button = table
        .iter()
        .find(|e| e.title.as_deref() == Some("Press me"))
        .unwrap_or_else(|| panic!("no button in {table:?}"));
    assert_eq!(
        table.iter().filter(|e| e.role == "field").count(),
        1,
        "the password field is not listed as a plain field: {table:?}"
    );
    let pw: Vec<_> = table.iter().filter(|e| e.role == "password").collect();
    assert_eq!(pw.len(), 1, "the password field is listed by role: {table:?}");
    assert!(
        pw[0].title.is_none() && pw[0].label.is_none() && pw[0].id.is_none() && pw[0].value.is_none(),
        "the password field is listed by role and frame only: {table:?}"
    );
    std::fs::write(
        &script,
        format!(
            "type #{} \"hello from freefall\"\npress #{}\ndone \"typed and pressed\"\n",
            field.n.unwrap(),
            button.n.unwrap()
        ),
    )
    .unwrap();

    c.send_text("fill in the name and press the button").unwrap();
    let deadline = Instant::now() + Duration::from_secs(40);
    let mut last = Instant::now();
    loop {
        assert!(
            Instant::now() < deadline,
            "task did not finish: {:?} {:?}",
            c.results,
            c.log
        );
        if let Some(BrainEvent::TaskUpdated(t)) = c.pump(Duration::from_millis(100)).unwrap()
            && t.state == "done"
        {
            break;
        }
        if last.elapsed() > Duration::from_millis(500) {
            c.capture_once().unwrap();
            last = Instant::now();
        }
    }
    let via: Vec<String> = c
        .results
        .iter()
        .map(|r| r.observed.as_ref().map(|o| o["via"].to_string()).unwrap_or_default())
        .collect();
    assert!(c.results.iter().all(|r| r.ok), "{:?}", c.results);
    assert!(via.iter().any(|v| v.contains("ax-value")), "{via:?}");
    assert!(via.iter().any(|v| v.contains("ax-press")), "{via:?}");
    let pressed = fx
        .out
        .recv_timeout(Duration::from_secs(5))
        .expect("the fixture saw no press");
    assert_eq!(pressed, "pressed name=hello from freefall");

    // Privacy: the secret never left the client, nothing else was read.
    let mut seen = Vec::new();
    for t in trees.borrow().iter() {
        values(t, &mut seen);
    }
    assert!(
        !seen.iter().any(|v| v.contains(SECRET)),
        "the password field was read: {seen:?}"
    );
    assert!(reads.borrow().iter().all(|r| *r == target));
    assert!(frames.borrow().iter().all(|(o, _, _)| *o == Some(target)));
}

#[test]
fn full_screen_capture_sends_the_primary_display() {
    if !enabled() {
        return;
    }
    // Each step is logged first, so a crash in native code names its call.
    eprintln!("capture e2e: backends");
    win::init().unwrap();
    let mut b = win::backends(None, false).unwrap();
    let bounds = b.capture.display_bounds(1).unwrap();
    eprintln!("capture e2e: display 1 is {bounds:?}, grabbing");
    let plan = privacy::plan_capture(&CaptureScope::FullScreen { display: 1 }, bounds, &[]).unwrap();
    let f = b.capture.grab(1, &plan).unwrap();
    eprintln!("capture e2e: frame {}x{}", f.width, f.height);
    assert_eq!(&f.jpeg[..2], &[0xFF, 0xD8]);
    assert_eq!(f.owner, None);
    assert!(f.width as f64 <= bounds[2] && f.width <= 1920 && f.height > 0);
}

#[test]
fn the_hooks_see_the_users_escape_twice_and_ignore_the_agents() {
    if !enabled() {
        return;
    }
    let shield = Shield::start();
    let monitor = win::monitor::Monitor::start().unwrap();
    // The agent's own Esc (tagged) twice: ignored.
    shield.escape(freefall_windows::keys::EXTRA_INFO);
    shield.escape(freefall_windows::keys::EXTRA_INFO);
    std::thread::sleep(Duration::from_millis(200));
    let mut a = InputArbiter::new();
    let decisions: Vec<Decision> = key_events(monitor.drain())
        .into_iter()
        .map(|e| a.observe(e, true))
        .collect();
    assert!(!decisions.is_empty(), "the hooks saw nothing");
    assert!(decisions.iter().all(|d| *d == Decision::Ignore), "{decisions:?}");
    // The same keys untagged (as if the user pressed them): Esc twice stops everything.
    escape_twice_stops(&shield, &mut || monitor.drain());
}

/// Drive mode is not reachable from the binary yet (runner.rs refuses it);
/// this drives the real input backend directly on the runner's desktop.
#[test]
fn drive_holds_are_tracked_released_and_kept_on_the_target() {
    if !enabled() {
        return;
    }
    use freefall_client_core::plan::PlannedEvent;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    win::init().unwrap();
    let fx = fixture();
    let deadline = Instant::now() + Duration::from_secs(10);
    let target = loop {
        match win::find_target("freefall-fixture") {
            Ok(t) => break t,
            Err(e) if Instant::now() > deadline => panic!("{e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    assert_eq!(target.pid, fx.pid);
    let runtime = win::Runtime::new().unwrap();
    let (mut b, _hooks) = runtime.session(Some(target), false).unwrap();
    // SAFETY: reads key state only.
    let lshift_down = || unsafe { GetAsyncKeyState(0xA0) } < 0;

    // Full screen drive: hold shift, then a second post is not blocked by
    // the agent's own shift (the modifier guard leaves it out).
    let hold = [PlannedEvent::KeyDown { key: "shift".into() }];
    assert_eq!(b.input.post(&hold, Mode::Drive, None).unwrap(), "hid-events");
    assert!(lshift_down());
    assert_eq!(b.input.held(), ["shift"]);
    assert!(
        b.input
            .post(&[PlannedEvent::Sleep { ms: 1 }], Mode::Drive, None)
            .is_ok(),
        "own hold is not the user's"
    );
    // Esc twice, takeover and exit all go through release_all.
    assert_eq!(b.input.release_all().unwrap(), ["shift"]);
    assert!(!lshift_down(), "shift is up again");
    assert!(b.input.held().is_empty());

    // The emergency release works from another thread, once.
    b.input.post(&hold, Mode::Drive, None).unwrap();
    assert!(lshift_down());
    let released = std::thread::spawn(win::input::emergency_release).join().unwrap();
    assert_eq!(released, Ok(1));
    assert!(!lshift_down(), "shift is up again");
    assert_eq!(win::input::emergency_release(), Ok(0), "nothing is left to release");
    b.input.release_all().unwrap();

    // Private mode drive: a point far outside the fixture's window is refused
    // before anything is sent (the fixture sits at 120,120, 440x200).
    let away = [
        PlannedEvent::MouseMove { x: 5.0, y: 5.0 },
        PlannedEvent::MouseDown {
            button: freefall_client_core::lines::Button::Left,
        },
    ];
    assert!(
        b.input
            .post(&away, Mode::Drive, Some(target))
            .unwrap_err()
            .contains("off_target_window")
    );
    assert!(b.input.held().is_empty(), "nothing went down");
}

/// Injected Esc presses the shield below kept from every app.
static SHIELDED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn shield(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let ours = [VK_ESCAPE.0 as u32, VK_F24.0 as u32].contains(&k.vkCode);
        if ours && k.flags.contains(LLKHF_INJECTED) {
            if wparam.0 as u32 == WM_KEYDOWN {
                SHIELDED.fetch_add(1, Ordering::SeqCst);
            }
            return LRESULT(1);
        }
    }
    // SAFETY: every other key is passed on.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Keeps the test's own Esc presses from the app in front: Esc cancels things
/// in most apps, also in the one that started this test. Windows calls the
/// newest hook first, so a monitor started after the shield still sees them.
struct Shield {
    thread: u32,
}

impl Shield {
    fn start() -> Shield {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // SAFETY: the hook is installed and removed on this thread, which
            // runs the message loop it needs.
            unsafe {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(shield), None, 0).expect("the shield's hook");
                tx.send(GetCurrentThreadId()).unwrap();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            }
        });
        let shield = Shield {
            thread: rx
                .recv_timeout(Duration::from_secs(5))
                .expect("the shield did not start"),
        };
        // Prove it with a key no app uses before any Esc is sent.
        shield.press(VK_F24, 0);
        shield
    }

    /// Press and release `key` with `extra` as its dwExtraInfo (0: as the user).
    fn press(&self, key: VIRTUAL_KEY, extra: usize) {
        let before = SHIELDED.load(Ordering::SeqCst);
        let record = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: extra,
                },
            },
        };
        let inputs = [record(KEYBD_EVENT_FLAGS(0)), record(KEYEVENTF_KEYUP)];
        // SAFETY: two initialized keyboard records.
        unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(SHIELDED.load(Ordering::SeqCst), before + 1, "the shield missed a key");
    }

    fn escape(&self, extra: usize) {
        self.press(VK_ESCAPE, extra);
    }
}

impl Drop for Shield {
    fn drop(&mut self) {
        // SAFETY: ends the shield thread's message loop; it unhooks itself.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn fixture_target(fx: &Fixture) -> TargetBinding {
    let deadline = Instant::now() + Duration::from_secs(10);
    let target = loop {
        match win::find_target("freefall-fixture") {
            Ok(t) => break t,
            Err(e) if Instant::now() > deadline => panic!("{e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    assert_eq!(target.pid, fx.pid);
    target
}

fn key_events(events: Vec<UserEvent>) -> Vec<UserEvent> {
    // Keys only: someone may bump the mouse while the test runs.
    let key = |e: &UserEvent| matches!(e.kind, UserEventKind::KeyDown { .. } | UserEventKind::KeyUp);
    events.into_iter().filter(key).collect()
}

/// Esc twice, as the user, stops a session with these hooks.
fn escape_twice_stops(shield: &Shield, events: &mut dyn FnMut() -> Vec<UserEvent>) {
    shield.escape(0);
    shield.escape(0);
    std::thread::sleep(Duration::from_millis(200));
    let mut a = InputArbiter::new();
    let decisions: Vec<Decision> = key_events(events()).into_iter().map(|e| a.observe(e, true)).collect();
    assert!(decisions.contains(&Decision::KillAll), "{decisions:?}");
}

/// What one session does with the real backends: a full-screen frame, a frame
/// and the tree of the bound app, and Esc twice through the hooks.
fn session(name: &str, target: TargetBinding, shield: &Shield) {
    eprintln!("{name}: open");
    // While no session is open, nothing is seen or kept.
    shield.escape(0);
    let runtime = win::Runtime::new().unwrap();
    let (mut b, mut events) = runtime.session(Some(target), true).unwrap();
    assert_eq!(key_events(events()), [], "{name}: a key from before this session");
    let bounds = b.capture.display_bounds(1).unwrap();
    let full = privacy::plan_capture(&CaptureScope::FullScreen { display: 1 }, bounds, &[]).unwrap();
    for turn in ["full screen", "full screen after a rest"] {
        eprintln!("{name}: {turn}");
        let f = b.capture.grab(1, &full).unwrap();
        assert_eq!(&f.jpeg[..2], &[0xFF, 0xD8]);
        b.capture.idle();
    }
    eprintln!("{name}: bound app");
    let scope = CaptureScope::Private {
        display: 1,
        binding: target,
        name: "freefall-fixture".into(),
    };
    let plan = privacy::plan_capture(&scope, bounds, &b.capture.windows()).unwrap();
    let f = b.capture.grab(1, &plan).unwrap();
    assert_eq!(f.owner, Some(target));
    let tree = b.ax.tree(target, plan.region, [f.width, f.height]).unwrap();
    let (table, _) = privacy::element_table(&tree, target, [f.width, f.height]);
    assert!(
        table.iter().any(|e| e.title.as_deref() == Some("Press me")),
        "{name}: {table:?}"
    );
    eprintln!("{name}: Esc twice");
    escape_twice_stops(shield, &mut events);
}

/// A tray app runs many sessions in one process.
#[test]
fn many_sessions_on_one_thread() {
    if !enabled() {
        return;
    }
    let fx = fixture();
    let target = fixture_target(&fx);
    let shield = Shield::start();
    for name in ["first", "second", "third"] {
        session(name, target, &shield);
    }
}

/// Between two sessions no thread of ours is in the COM apartment. Without
/// `win::init` keeping it, the process crashed in the pause after the first.
#[test]
fn many_sessions_on_successive_threads() {
    if !enabled() {
        return;
    }
    let fx = fixture();
    let target = fixture_target(&fx);
    let shield = Shield::start();
    std::thread::scope(|s| {
        for name in ["first", "second", "third"] {
            let shield = &shield;
            s.spawn(move || session(name, target, shield)).join().unwrap();
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// The hook thread's loop ends (as when Windows fails it): the session stops,
/// typing stops, and the next session gets hooks of its own.
#[test]
fn dead_hooks_stop_the_session_and_the_next_one_gets_new_hooks() {
    if !enabled() {
        return;
    }
    use win::monitor::{Monitor, user_input_count};
    let shield = Shield::start();
    assert_eq!(user_input_count(), u64::MAX, "no hooks yet");
    let first = Monitor::start().unwrap();
    assert_ne!(user_input_count(), u64::MAX);
    assert!(Monitor::start().is_err(), "one session at a time");
    // SAFETY: a plain message to the hook thread's own loop.
    unsafe { PostThreadMessageW(first.thread(), WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while user_input_count() != u64::MAX {
        assert!(Instant::now() < deadline, "the dead hooks were not noticed");
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..2 {
        let mut a = InputArbiter::new();
        let d: Vec<Decision> = first.drain().into_iter().map(|e| a.observe(e, false)).collect();
        assert_eq!(d.last(), Some(&Decision::KillAll), "lost hooks stay lost");
    }
    // The old monitor may still be there when the next session opens.
    let second = Monitor::start().unwrap();
    drop(first);
    assert_ne!(
        user_input_count(),
        u64::MAX,
        "the first took the second's hooks with it"
    );
    escape_twice_stops(&shield, &mut || second.drain());
}

/// Before the first drive input the hooks must report the agent's own move,
/// which leaves the pointer where it is.
#[test]
fn drive_input_waits_for_live_hooks() {
    if !enabled() {
        return;
    }
    use freefall_client_core::plan::PlannedEvent;
    use win::monitor::{Monitor, user_input_count};
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    win::init().unwrap();
    // SAFETY: plain reads.
    let lshift_down = || unsafe { GetAsyncKeyState(0xA0) } < 0;
    let pointer = || {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.unwrap();
        (p.x, p.y)
    };
    let hold = [PlannedEvent::KeyDown { key: "shift".into() }];
    let nothing = [PlannedEvent::Sleep { ms: 1 }];

    let mut b = win::backends(None, false).unwrap();
    let e = b.input.post(&hold, Mode::Drive, None).unwrap_err();
    assert!(e.contains("hooks are lost"), "{e}");
    assert!(!lshift_down(), "nothing was pressed");

    let monitor = Monitor::start().unwrap();
    // Someone may bump the mouse meanwhile: one quiet try is enough.
    let quiet = (0..20).any(|_| {
        let mut b = win::backends(None, false).unwrap();
        let before = pointer();
        let start = Instant::now();
        b.input.post(&nothing, Mode::Drive, None).unwrap();
        eprintln!("the hooks answered in {:?}", start.elapsed());
        pointer() == before
    });
    assert!(quiet, "the proof moved the pointer");

    // SAFETY: a plain message to the hook thread's own loop.
    unsafe { PostThreadMessageW(monitor.thread(), WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while user_input_count() != u64::MAX {
        assert!(Instant::now() < deadline, "the dead hooks were not noticed");
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut b = win::backends(None, false).unwrap();
    assert!(b.input.post(&hold, Mode::Drive, None).is_err());
    assert!(!lshift_down(), "nothing was pressed");
}

/// This process stands in for Parachute: it is never the target, and no input
/// reaches its window.
#[test]
fn parachute_never_acts_on_its_own_windows() {
    if !enabled() {
        return;
    }
    use freefall_client_core::lines::Button;
    use freefall_client_core::plan::PlannedEvent;
    use freefall_windows::keys::OWN_WINDOW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::w;
    let runtime = win::Runtime::new().unwrap();
    let fx = fixture();
    let target = fixture_target(&fx);
    // SAFETY: a plain window of a system class, destroyed below.
    let own = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("EDIT"),
            w!("own"),
            WS_POPUP | WS_VISIBLE,
            700,
            300,
            200,
            100,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    let me = std::env::current_exe().unwrap();
    let e = win::find_target(me.file_stem().unwrap().to_str().unwrap()).unwrap_err();
    assert!(e.contains("cannot share Parachute itself"), "{e}");

    let (mut b, _hooks) = runtime.session(Some(target), false).unwrap();
    let click = [
        PlannedEvent::MouseMove { x: 800.0, y: 350.0 },
        PlannedEvent::MouseDown { button: Button::Left },
        PlannedEvent::MouseUp { button: Button::Left },
    ];
    for (mode, target) in [
        (Mode::Drive, None),
        (Mode::Drive, Some(target)),
        (Mode::Background, Some(target)),
    ] {
        let refused = b.input.post(&click, mode, target);
        assert_eq!(refused, Err(OWN_WINDOW.to_string()), "{mode:?} {target:?}");
    }
    assert!(b.input.held().is_empty());
    // SAFETY: the window made above, on this thread.
    unsafe { DestroyWindow(own) }.unwrap();
}
