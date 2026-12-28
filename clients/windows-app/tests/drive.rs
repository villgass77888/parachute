//! Drive mode on the real desktop: what the `TODO(drive)` in the core's
//! `runner.rs` asks for, run and measured. These tests
//! open the session the way the app does and set `drive_consent`.
//!
//! THEY MOVE THE POINTER AND TYPE. Needs `FREEFALL_WINDOWS_E2E=1` and a built
//! fixture, one process per test, hands off, nothing unsaved open. Each waits
//! until mouse and keyboard rest. Only the fixture is clicked and typed into:
//! it is topmost, and the session is bound to it wherever a test types, but
//! for one half of the test about the yes. Nothing typed holds a Return or
//! means anything to a shell. `LetGo` puts Shift and the left button up at the
//! end of every test, also after a panic.
//!
//! The user is played by input without the agent's tag, which the hooks can
//! not tell from a hand. Esc goes through the shield and reaches no app.
#![cfg(windows)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use freefall_client_core::ClientConfig;
use freefall_client_core::confirm;
use freefall_client_core::consent::Gate;
use freefall_client_core::driver::{Command as Order, Driver, Event, Hooks};
use freefall_client_core::lines::Button;
use freefall_client_core::plan::PlannedEvent;
use freefall_client_core::privacy::{CaptureScope, TargetBinding};
use freefall_client_core::protocol::{CommandResult, Mode};
use freefall_client_core::safety::ConfirmPolicy;
use freefall_client_core::transport::{Incoming, MemTransport, Transport, mem_pair};
use freefall_windows::win::capture::screens;
use freefall_windows::win::input::{emergency_release, since_input};
use freefall_windows::win::{Runtime, monitor};
use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    LASTINPUTINFO, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEINPUT,
    SendInput, VIRTUAL_KEY, VK_LBUTTON, VK_LSHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetDlgItem, GetWindowRect};

#[path = "../../windows/tests/common/shield.rs"]
mod shield;
use shield::Shield;

const FIXTURE: &str = "freefall-fixture";
/// The fixture's controls (clients/windows/src/bin/fixture.rs).
const NAME: i32 = 1;
const BUTTON: i32 = 3;
/// As the app steps its session.
const TURN: Duration = Duration::from_millis(50);
/// Set for the process that is killed while it holds Shift.
const HOLDS: &str = "PARACHUTE_TEST_HOLDS_SHIFT";

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

// ---- the user's hand ----

fn send(input: INPUT) {
    // SAFETY: one initialized record.
    assert_eq!(
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) },
        1,
        "Windows took no input"
    );
}

fn mouse(dx: i32, dy: i32, flags: MOUSE_EVENT_FLAGS) {
    send(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                dwFlags: flags,
                ..Default::default()
            },
        },
    });
}

fn user_clicks() {
    mouse(0, 0, MOUSEEVENTF_LEFTDOWN);
    std::thread::sleep(Duration::from_millis(30));
    mouse(0, 0, MOUSEEVENTF_LEFTUP);
}

/// A hand on the mouse, 125 times a second for `ms`.
fn user_moves(ms: u64) {
    for _ in 0..ms / 8 {
        mouse(3, 1, MOUSEEVENTF_MOVE);
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: reads key state only.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Nothing a test pressed stays down.
struct LetGo;

impl Drop for LetGo {
    fn drop(&mut self) {
        let _ = emergency_release();
        if is_down(VK_LSHIFT) {
            shift_up();
        }
        if is_down(VK_LBUTTON) {
            mouse(0, 0, MOUSEEVENTF_LEFTUP);
        }
    }
}

fn shift_up() {
    send(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_LSHIFT,
                dwFlags: KEYEVENTF_KEYUP,
                ..Default::default()
            },
        },
    });
}

/// Wait until nobody has touched mouse or keyboard for three seconds.
fn hands_off() -> LetGo {
    let start = Instant::now();
    loop {
        let mut last = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: an out struct of the right size, and a plain read.
        let now = unsafe {
            assert!(GetLastInputInfo(&mut last).as_bool());
            GetTickCount()
        };
        if now.wrapping_sub(last.dwTime) >= 3000 {
            return LetGo;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "somebody uses this computer");
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---- the fixture ----

struct Fixture {
    child: Child,
    said: Receiver<(Instant, String)>,
    target: TargetBinding,
    window: HWND,
    name: String,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Fixture {
    fn at(x: i32, y: i32) -> Fixture {
        let me = std::env::current_exe().unwrap();
        let exe = me.parent().unwrap().with_file_name(format!("{FIXTURE}.exe"));
        let mut child = Command::new(exe)
            .args(["--topmost", "--report-name", "--at", &format!("{x},{y}")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("build the fixture first");
        let out = child.stdout.take().unwrap();
        let (tell, said) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tell.send((Instant::now(), line));
            }
        });
        let (_, ready) = said.recv_timeout(Duration::from_secs(10)).expect("the fixture");
        assert!(ready.starts_with("ready"), "{ready}");
        let pid = child.id();
        let start = Instant::now();
        let (raw, info) = loop {
            let mut all = freefall_windows::win::probe::windows().into_iter();
            if let Some(found) = all.find(|(_, w)| w.owner.pid == pid) {
                break found;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "the fixture has no window");
            std::thread::sleep(Duration::from_millis(50));
        };
        Fixture {
            child,
            said,
            target: info.owner,
            window: freefall_windows::win::probe::hwnd(raw),
            name: String::new(),
        }
    }

    /// The middle of a control, on the screen.
    fn middle(&self, control: i32) -> (f64, f64) {
        let mut r = RECT::default();
        // SAFETY: the fixture's window and its control.
        unsafe { GetWindowRect(GetDlgItem(Some(self.window), control).unwrap(), &mut r) }.unwrap();
        (f64::from(r.left + r.right) / 2.0, f64::from(r.top + r.bottom) / 2.0)
    }

    /// Everything it says until it is quiet for `ms`: the presses, and when
    /// its Name field last changed.
    fn hear(&mut self, ms: u64) -> (Vec<String>, Option<Instant>) {
        let (mut pressed, mut changed) = (Vec::new(), None);
        while let Ok((at, line)) = self.said.recv_timeout(Duration::from_millis(ms)) {
            match line.strip_prefix("name=") {
                Some(name) => {
                    self.name = name.into();
                    changed = Some(at);
                }
                None => pressed.push(line),
            }
        }
        (pressed, changed)
    }
}

// ---- a session, with this test as its brain ----

struct Desk {
    driver: Driver<MemTransport>,
    brain: MemTransport,
    /// The newest frame: its number, what it shows and its size.
    frame: (u64, [f64; 4], [f64; 2]),
    nacks: Vec<Value>,
    events: Vec<Event>,
    ids: u32,
}

impl Desk {
    /// Bound to the fixture; None: the full screen.
    fn open(runtime: &Runtime, fixture: Option<&Fixture>) -> Desk {
        let (client, mut brain) = mem_pair();
        let mut cfg = ClientConfig::new("freefall-windows-app/test");
        cfg.mode = Mode::Drive;
        cfg.drive_consent = true;
        cfg.confirm = ConfirmPolicy::Ask;
        cfg.confirm_wait = Duration::from_secs(10);
        if let Some(f) = fixture {
            cfg.scope = CaptureScope::Private {
                display: 1,
                binding: f.target,
                name: FIXTURE.into(),
            };
            cfg.follow_target_display = true;
        }
        let consent = std::env::temp_dir().join(format!("parachute-drive-test-{}.json", std::process::id()));
        std::fs::write(&consent, json!({"accepted": []}).to_string()).unwrap();
        say(
            &mut brain,
            "session.created",
            json!({"session": "s_1", "brain": "test", "provider": "fake:demo", "decider": "local", "stt": "off"}),
        );
        let (backends, user_events) = runtime.session(fixture.map(|f| f.target), false).unwrap();
        let hooks = Hooks {
            consent: Gate::new(Some(consent.clone()), false, Box::new(|_| panic!("asked a person"))),
            brain_url: "ws://127.0.0.1:8765/v1/session".into(),
            base_url: Box::new(|_| None),
            sharing: String::new(),
            user_events,
        };
        let (driver, events) = Driver::open(cfg, client, backends, None, hooks)
            .unwrap_or_else(|e| panic!("the session did not open: {e:?}"));
        let _ = std::fs::remove_file(consent);
        let mut desk = Desk {
            driver,
            brain,
            frame: (0, [0.0; 4], [0.0; 2]),
            nacks: Vec::new(),
            events,
            ids: 0,
        };
        desk.events = desk.driver.send(Order::Ask("go".into())).unwrap();
        desk.listen();
        assert_ne!(desk.frame.0, 0, "no frame: {:?}", desk.events);
        desk
    }

    /// The user says yes to `q`. How long it was kept until the hand rested.
    fn says_yes(&mut self) -> Duration {
        let said = Instant::now();
        let yes = Order::AnswerConfirm {
            id: "q".into(),
            approve: true,
        };
        self.events = self.driver.send(yes).unwrap();
        let closed = |e: &Event| match e {
            Event::Confirm(confirm::Event::Closed { approved, .. }) => Some(*approved),
            _ => None,
        };
        loop {
            if let Some(approved) = self.events.iter().find_map(closed) {
                assert!(approved, "the yes counts: {:?}", self.events);
                return said.elapsed();
            }
            assert!(said.elapsed() < Duration::from_secs(3), "the yes never went out");
            self.events = self.driver.step(TURN).unwrap();
        }
    }

    /// What the session told its brain.
    fn listen(&mut self) {
        while let Some(said) = self.brain.recv(Duration::ZERO).unwrap() {
            let Incoming::Text(text) = said else { continue };
            let v: Value = serde_json::from_str(&text).unwrap();
            let d = &v["data"];
            match v["type"].as_str().unwrap() {
                "media.frame.meta" => {
                    let bounds = screens()[0].bounds;
                    let region = serde_json::from_value(d["region"].clone()).unwrap_or(bounds);
                    let size = [d["width"].as_f64().unwrap(), d["height"].as_f64().unwrap()];
                    self.frame = (d["seq"].as_u64().unwrap(), region, size);
                }
                "computer.input.nack" => self.nacks.push(d.clone()),
                _ => {}
            }
        }
    }

    fn step(&mut self) {
        self.events.extend(self.driver.step(TURN).unwrap());
        self.listen();
    }

    /// `x y` on the newest frame for a point on the screen.
    fn at(&self, (x, y): (f64, f64)) -> String {
        let (_, [rx, ry, rw, rh], [w, h]) = self.frame;
        format!("{} {}", ((x - rx) * w / rw) as i64, ((y - ry) * h / rh) as i64)
    }

    /// Give it these lines, each with the user's yes.
    fn order(&mut self, lines: &[String]) {
        let cmds: Vec<Value> = lines
            .iter()
            .map(|line| {
                self.ids += 1;
                json!({"cmd_id": format!("c{}", self.ids), "line": line, "frame_seq": self.frame.0,
                       "mode": "drive", "confirmed": true})
            })
            .collect();
        say(&mut self.brain, "computer.commands", json!({ "cmds": cmds }));
    }

    /// Run `lines` to the end, or to a stop, and take their results.
    fn run(&mut self, lines: &[String]) -> Vec<CommandResult> {
        self.order(lines);
        self.results(lines.len())
    }

    fn results(&mut self, n: usize) -> Vec<CommandResult> {
        let start = Instant::now();
        let mut results = Vec::new();
        while results.len() < n {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{results:?} {:?}",
                self.events
            );
            self.step();
            self.events.retain(|e| match e {
                Event::Result(r) => {
                    results.push(r.clone());
                    false
                }
                _ => true,
            });
        }
        results
    }

    fn stopped(&self) -> bool {
        self.events.contains(&Event::Stopped)
    }
}

fn say(brain: &mut MemTransport, kind: &str, data: Value) {
    let message = json!({"type": kind, "id": "evt_b", "session": "s_1", "ts": 1.0, "data": data});
    brain.send_text(message.to_string()).unwrap();
}

/// When this process last sent input.
fn last_input() -> Instant {
    Instant::now() - since_input().expect("no input went out")
}

/// From `asked` to the last input, in milliseconds; 0: nothing went out after it.
fn late(asked: Instant) -> u128 {
    last_input().saturating_duration_since(asked).as_millis()
}

fn pointer() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: an out pointer.
    unsafe { GetCursorPos(&mut p) }.unwrap();
    (p.x, p.y)
}

fn failed(results: &[CommandResult]) -> usize {
    results.iter().filter(|r| !r.ok).count()
}

/// Shift goes down by the agent, in the Name field.
fn hold_shift(desk: &mut Desk, f: &Fixture) {
    let click = format!("click {}", desk.at(f.middle(NAME)));
    let r = desk.run(&[click, "hold shift".into()]);
    assert_eq!(failed(&r), 0, "{r:?}");
    assert!(is_down(VK_LSHIFT), "shift is down");
}

// ---- the checks ----

#[test]
fn a_click_and_typed_text_land_in_the_fixture_on_every_screen() {
    if !real_desktop() {
        return;
    }
    let _up = hands_off();
    let runtime = Runtime::new().unwrap();
    for (n, screen) in screens().into_iter().enumerate() {
        let mut f = Fixture::at(screen.bounds[0] as i32 + 240, screen.bounds[1] as i32 + 200);
        let mut desk = Desk::open(&runtime, Some(&f));
        let (name, button) = (f.middle(NAME), f.middle(BUTTON));
        let text = "a line of plain words, typed by the agent";
        let r = desk.run(&[
            format!("click {}", desk.at(name)),
            format!("type \"{text}\""),
            format!("click {}", desk.at(button)),
        ]);
        assert_eq!(failed(&r), 0, "{r:?}");
        let (x, y) = pointer();
        let off = (f64::from(x) - button.0).abs().max((f64::from(y) - button.1).abs());
        let (pressed, _) = f.hear(300);
        println!(
            "screen {}: read back {:?}, {pressed:?}, the pointer is {off} px off",
            n + 1,
            f.name
        );
        assert_eq!(f.name, text);
        assert_eq!(pressed, [format!("pressed name={text}")]);
        assert!(off <= 1.5, "{off}");
    }
}

#[test]
fn escape_twice_stops_a_typed_line_and_lets_go() {
    if !real_desktop() {
        return;
    }
    let _up = hands_off();
    let shield = Shield::start();
    let runtime = Runtime::new().unwrap();
    let mut f = Fixture::at(240, 200);
    for round in 1..=5 {
        let before = f.name.len();
        let mut desk = Desk::open(&runtime, Some(&f));
        let batch = [
            format!("click {}", desk.at(f.middle(NAME))),
            "hold shift".into(),
            format!("type \"{}\"", "word ".repeat(40)),
            "release shift".into(),
        ];
        let (r, first) = std::thread::scope(|s| {
            let hand = s.spawn(|| {
                std::thread::sleep(Duration::from_millis(700));
                let first = Instant::now();
                shield.escape(0);
                shield.escape(0);
                first
            });
            let r = desk.run(&batch);
            (r, hand.join().unwrap())
        });
        let late = late(first);
        while !desk.stopped() {
            assert!(
                first.elapsed() < Duration::from_secs(3),
                "not stopped: {:?}",
                desk.events
            );
            desk.step();
        }
        let shift = is_down(VK_LSHIFT);
        f.hear(300);
        let typed = f.name.len() - before;
        println!(
            "round {round}: {typed} of 200 characters, last input {late} ms after the first Esc, {:?}",
            r[2]
        );
        assert!(!shift, "shift is up");
        assert!(typed > 10 && typed < 200, "stopped in the middle: {typed}");
        assert!(!r[2].ok && !r[3].ok, "{r:?}");
        assert!(late < 100, "{late}");
    }
}

#[test]
fn a_takeover_lets_go_in_the_middle_of_a_batch() {
    if !real_desktop() {
        return;
    }
    let _up = hands_off();
    let runtime = Runtime::new().unwrap();
    let mut f = Fixture::at(240, 200);
    for (how, hand) in [
        ("moves the mouse", (|| user_moves(200)) as fn()),
        ("clicks", user_clicks as fn()),
    ] {
        for round in 1..=3 {
            let mut desk = Desk::open(&runtime, Some(&f));
            let mut batch = vec![format!("click {}", desk.at(f.middle(NAME))), "hold shift".into()];
            batch.extend(vec!["type \"word \"".to_string(); 40]);
            batch.push("release shift".into());
            let (r, asked) = std::thread::scope(|s| {
                let hand = s.spawn(move || {
                    std::thread::sleep(Duration::from_millis(700));
                    let asked = Instant::now();
                    hand();
                    asked
                });
                let r = desk.run(&batch);
                (r, hand.join().unwrap())
            });
            let late = late(asked);
            desk.step();
            println!(
                "{how}, round {round}: {} of {} lines ran, last input {late} ms after the hand began, let go {:?}",
                r.len() - failed(&r),
                r.len(),
                desk.nacks.iter().map(|n| n["released"].clone()).collect::<Vec<_>>(),
            );
            assert!(!is_down(VK_LSHIFT), "shift is up");
            assert!(failed(&r) > 0 && r[3].ok, "in the middle: {r:?}");
            assert_eq!(desk.nacks[0]["scope"], "user-input", "{:?}", desk.nacks);
            assert!(!desk.stopped(), "a takeover is no stop");
            assert!(late < 200, "{late}");
            f.hear(100);
        }
    }
}

/// What the app does for its Stop: the flag, then the input backend. A click on
/// Stop is input of the user too, but a lock, a sleep or a changed setting is
/// not, so nothing of a hand is played here.
#[test]
fn the_stop_flag_ends_a_drag_and_a_long_batch() {
    if !real_desktop() {
        return;
    }
    let _up = hands_off();
    let shield = Shield::start();
    let runtime = Runtime::new().unwrap();
    let f = Fixture::at(240, 200);
    let (x, y) = f.middle(NAME);
    for what in ["drag", "drag, by Esc twice", "batch", "one line"] {
        let mut desk = Desk::open(&runtime, Some(&f));
        let click = format!("click {}", desk.at((x, y)));
        let batch = match what {
            "batch" => {
                let mut b = vec![click];
                b.extend(vec!["type \"word \"".to_string(); 40]);
                b
            }
            "one line" => vec![click, format!("type \"{}\"", "word ".repeat(40))],
            _ => {
                // Along the Name field: at worst it selects what is in it.
                let mut b = vec![format!("move {}", desk.at((x - 100.0, y))), "hold mouse_left".into()];
                for n in 0..100 {
                    b.push(format!("move {}", desk.at((x - 100.0 + f64::from(n), y))));
                    b.push("wait 20".into());
                }
                b.push("release mouse_left".into());
                b
            }
        };
        let flag = desk.driver.stop_flag();
        let (r, asked) = std::thread::scope(|s| {
            let hand = s.spawn(|| {
                std::thread::sleep(Duration::from_millis(700));
                let asked = Instant::now();
                if what.ends_with("twice") {
                    shield.escape(0);
                    shield.escape(0);
                } else {
                    flag.store(true, Ordering::SeqCst);
                    monitor::stop();
                }
                asked
            });
            let r = desk.run(&batch);
            (r, hand.join().unwrap())
        });
        let late = late(asked);
        for _ in 0..4 {
            desk.step();
        }
        println!(
            "{what}: {} of {} lines ran, last input {late} ms after the stop, pointer at {:?}",
            r.len() - failed(&r),
            r.len(),
            pointer()
        );
        assert!(desk.stopped(), "{:?}", desk.events);
        assert!(!is_down(VK_LBUTTON), "the button is up");
        assert!(late < 100 && failed(&r) > 0, "in the middle: {late}");
        if what.starts_with("drag") {
            let back = (f64::from(pointer().0) - (x - 100.0)).abs();
            assert!(back <= 2.0, "the drag ends where it began: {back}");
        }
    }
}

#[test]
fn what_is_held_is_let_go_when_the_session_ends() {
    if !real_desktop() {
        return;
    }
    let _up = hands_off();
    let runtime = Runtime::new().unwrap();
    let f = Fixture::at(240, 200);

    let mut desk = Desk::open(&runtime, Some(&f));
    hold_shift(&mut desk, &f);
    desk.driver.send(Order::Close).unwrap();
    assert!(!is_down(VK_LSHIFT), "closed: shift is up");

    let mut desk = Desk::open(&runtime, Some(&f));
    hold_shift(&mut desk, &f);
    drop(desk);
    assert!(!is_down(VK_LSHIFT), "dropped: shift is up");

    // As the app's own Stop does it, whatever the session thread is doing.
    let mut desk = Desk::open(&runtime, Some(&f));
    hold_shift(&mut desk, &f);
    desk.driver.stop_flag().store(true, Ordering::SeqCst);
    let released = std::thread::spawn(emergency_release).join().unwrap();
    assert_eq!(released, Ok(1));
    assert!(!is_down(VK_LSHIFT), "from another thread: shift is up");
    desk.step();
    assert!(desk.stopped());
    println!("closed, dropped and from another thread: shift was up each time");
}

#[test]
fn a_bound_session_acts_on_no_other_app() {
    if !real_desktop() {
        return;
    }
    let _up = hands_off();
    let runtime = Runtime::new().unwrap();
    let mine = Fixture::at(240, 200);
    let mut other = Fixture::at(240, 500);
    let (mut b, _hooks) = runtime.session(Some(mine.target), false).unwrap();
    let click = |(x, y): (f64, f64)| {
        [
            PlannedEvent::MouseMove { x, y },
            PlannedEvent::MouseDown { button: Button::Left },
            PlannedEvent::MouseUp { button: Button::Left },
        ]
    };
    let text = [PlannedEvent::Unicode { text: "words".into() }];
    let shift = [PlannedEvent::KeyDown { key: "shift".into() }];
    let bound = Some(mine.target);

    b.input.post(&click(mine.middle(NAME)), Mode::Drive, bound).unwrap();
    b.input.post(&text, Mode::Drive, bound).unwrap();
    let was = pointer();
    let e = b
        .input
        .post(&click(other.middle(BUTTON)), Mode::Drive, bound)
        .unwrap_err();
    println!("a point on another app: {e}");
    assert!(e.contains("off_target_window"), "{e}");
    assert_eq!(pointer(), was, "the pointer stays");

    // Another app comes to the front: by a click, as a user would do it.
    b.input.post(&click(other.middle(NAME)), Mode::Drive, None).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    for keys in [&text[..], &shift[..]] {
        let e = b.input.post(keys, Mode::Drive, bound).unwrap_err();
        println!("keys while another app is in front: {e}");
        assert!(e.contains("off_target_window"), "{e}");
    }
    assert!(!is_down(VK_LSHIFT));
    let (pressed, _) = other.hear(300);
    assert_eq!((other.name.as_str(), pressed.len()), ("", 0), "it got nothing");
}

/// D12: a yes is a click, and then the hand leaves the button. How often is
/// that taken for a takeover, so that what was approved does not run? The
/// answer comes from a thread of its own, at any moment of the session's turn,
/// as a brain's does. This hand is played: the owner's own comes before drive
/// is switched on. It measures; whether it is good enough is not decided here.
#[test]
fn a_hand_that_leaves_after_a_yes() {
    if !real_desktop() {
        return;
    }
    let _up = hands_off();
    let runtime = Runtime::new().unwrap();
    let mut f = Fixture::at(240, 200);
    for bound in [true, false] {
        for (hand, after) in [("leaves at once", 0), ("rests a second", 1000)] {
            let (mut ran, mut waited) = (0, Duration::ZERO);
            for round in 0..10 {
                let mut desk = Desk::open(&runtime, bound.then_some(&f));
                let click = format!("click {}", desk.at(f.middle(NAME)));
                let r = desk.run(&[click]);
                assert_eq!(failed(&r), 0, "{r:?}");
                say(
                    &mut desk.brain,
                    "confirm.request",
                    json!({"confirm_id": "q", "cmd_id": "c9", "summary": "type", "countdown_s": 60}),
                );
                let start = Instant::now();
                while start.elapsed() < Duration::from_millis(700) {
                    desk.step();
                }
                user_clicks();
                let seq = desk.frame.0;
                let r = std::thread::scope(|s| {
                    s.spawn(move || {
                        std::thread::sleep(Duration::from_millis(after));
                        user_moves(400);
                    });
                    waited = waited.max(desk.says_yes());
                    let mut brain = std::mem::replace(&mut desk.brain, mem_pair().0);
                    let answers = s.spawn(move || {
                        std::thread::sleep(Duration::from_millis(20 + 23 * round));
                        let line = json!({"cmd_id": "a", "line": "type \"word\"", "frame_seq": seq,
                                          "mode": "drive", "confirmed": true});
                        say(&mut brain, "computer.commands", json!({ "cmds": [line] }));
                        brain
                    });
                    let mut results = Vec::new();
                    while results.is_empty() {
                        assert!(start.elapsed() < Duration::from_secs(10), "no answer");
                        let events = desk.driver.step(TURN).unwrap();
                        results.extend(events.into_iter().filter_map(|e| match e {
                            Event::Result(r) => Some(r),
                            _ => None,
                        }));
                    }
                    desk.brain = answers.join().unwrap();
                    results
                });
                ran += usize::from(r[0].ok);
                f.hear(20);
            }
            let scope = if bound { "one app" } else { "full screen" };
            println!("{scope}, the hand {hand}: {ran} of 10 approved lines ran; a yes waited {waited:?} at most");
            // A hand that starts to move again later is a takeover, as it should be.
            assert!(after > 0 || ran == 10, "{scope}: {ran} of 10");
        }
    }
}

#[test]
fn a_killed_program_that_holds_shift() {
    if !real_desktop() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let hold = [PlannedEvent::KeyDown { key: "shift".into() }];
    if std::env::var_os(HOLDS).is_some() {
        let (mut b, _hooks) = runtime.session(None, false).unwrap();
        b.input.post(&hold, Mode::Drive, None).unwrap();
        println!("\nholds");
        std::io::stdout().flush().unwrap();
        std::thread::sleep(Duration::from_secs(20));
        return;
    }
    let _up = hands_off();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_killed_program_that_holds_shift", "--nocapture"])
        .env(HOLDS, "1")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let out = BufReader::new(child.stdout.take().unwrap());
    assert!(
        out.lines().map_while(Result::ok).any(|l| l == "holds"),
        "it never held shift"
    );
    assert!(is_down(VK_LSHIFT));
    child.kill().unwrap();
    child.wait().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let left = is_down(VK_LSHIFT);
    // The next session: does it act while that key is down?
    let (mut b, _hooks) = runtime.session(None, false).unwrap();
    let next = b.input.post(&[PlannedEvent::Sleep { ms: 1 }], Mode::Drive, None);
    println!("killed while it holds shift: still down {left}; the next session: {next:?}");
    if left {
        assert!(next.is_err(), "nothing is typed with a stray shift");
        shift_up();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!is_down(VK_LSHIFT));
}

/// Set to `1` when the owner sits at the PC, to `played` to try the test out.
fn by_hand() -> Option<bool> {
    let how = std::env::var("FREEFALL_BY_HAND").ok()?;
    real_desktop().then_some(how == "played")
}

/// Check 8 with a real hand: ten times "Press me" is the yes, and then the
/// hand goes away as it likes. The agent types into the same window. It
/// measures; nothing is asserted about how often it works.
#[test]
fn by_hand_ten_approvals() {
    ten_approvals(true);
}

#[test]
fn by_hand_ten_approvals_on_the_whole_screen() {
    ten_approvals(false);
}

fn ten_approvals(bound: bool) {
    let Some(played) = by_hand() else { return };
    let runtime = Runtime::new().unwrap();
    let mut f = Fixture::at(240, 200);
    if played {
        let (x, y) = f.middle(BUTTON);
        // SAFETY: plain coordinates.
        unsafe { windows::Win32::UI::WindowsAndMessaging::SetCursorPos(x as i32, y as i32) }.unwrap();
    }
    let mut ran = 0;
    for round in 1..=10u64 {
        let mut desk = Desk::open(&runtime, bound.then_some(&f));
        say(
            &mut desk.brain,
            "confirm.request",
            json!({"confirm_id": "q", "cmd_id": "c9", "summary": "type", "countdown_s": 300}),
        );
        let start = Instant::now();
        while f.hear(1).0.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(300), "nobody pressed the button");
            desk.step();
            if played && start.elapsed() > Duration::from_millis(700) {
                user_clicks();
                std::thread::sleep(Duration::from_millis(60));
            }
        }
        let waited = desk.says_yes();
        std::thread::sleep(Duration::from_millis(20 + 23 * (round - 1)));
        desk.order(&["type \"word\"".into()]);
        let r = desk.results(1);
        ran += usize::from(r[0].ok);
        println!(
            "approval {round}: ran {}, the yes waited {waited:?}, {:?}",
            r[0].ok, r[0]
        );
    }
    let scope = if bound { "one app" } else { "full screen" };
    println!("{scope}, a real hand: {ran} of 10 approved lines ran");
}

/// Check 4: Windows asks about an administrator program while the agent types
/// with Shift held. The owner answers No. Afterwards nothing is held.
#[test]
fn by_hand_an_administrator_prompt_cuts_the_typing_short() {
    if by_hand() != Some(false) {
        return;
    }
    let _up = hands_off();
    let runtime = Runtime::new().unwrap();
    let mut f = Fixture::at(240, 200);
    let mut desk = Desk::open(&runtime, Some(&f));
    let mut batch = vec![format!("click {}", desk.at(f.middle(NAME))), "hold shift".into()];
    batch.extend(vec![format!("type \"{}\"", "word ".repeat(40)); 6]);
    batch.push("release shift".into());
    // It only prints a name; No is the answer that is wanted anyway.
    let mut asks = Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command"])
        .arg("Start-Process whoami.exe -Verb RunAs -WindowStyle Hidden")
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let r = desk.run(&batch);
    println!("held right after the lines: shift {}", is_down(VK_LSHIFT));
    let start = Instant::now();
    while asks.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(90), "the prompt was not answered");
        desk.step();
    }
    std::thread::sleep(Duration::from_millis(500));
    desk.step();
    let (shift, button) = (is_down(VK_LSHIFT), is_down(VK_LBUTTON));
    f.hear(300);
    println!(
        "{} of 1200 characters arrived; the fixture tells 511 at most",
        f.name.len()
    );
    println!("{} of {} lines ran; {:?}", r.len() - failed(&r), r.len(), r);
    println!("nacks {:?}, stopped {}", desk.nacks, desk.stopped());
    println!("after the prompt: shift down {shift}, button down {button}");
    assert!(!shift && !button, "something is still held");
    assert!(
        failed(&r) > 0,
        "nothing was cut short: does Windows show a prompt here at all?"
    );
}
