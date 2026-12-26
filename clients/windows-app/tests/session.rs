//! The app's session thread on the real desktop, with the fixture window and
//! the scripted model: nothing leaves this computer and no key is used.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1`, `FREEFALL_PYTHON` and a built fixture:
//! `cargo build -p freefall-windows --bin freefall-fixture`. One process per
//! test. Only the fixture's window is captured.
#![cfg(windows)]

use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use freefall_client_core::backend::Frame;
use freefall_client_core::disclosure::Goes;
use freefall_client_core::memory::learn::End;
use freefall_client_core::privacy::{CaptureScope, plan_capture};
use freefall_client_core::protocol::Mode;
use freefall_windows::brain::{Launch, listening};
use freefall_windows::keys::EXTRA_INFO;
use freefall_windows::secret::Secret;
use freefall_windows::win::{capture, find_target, input};
use freefall_windows_app::brain_log::Log;
use freefall_windows_app::consent::Consent;
use freefall_windows_app::memory::Keeper;
use freefall_windows_app::pill::How;
use freefall_windows_app::remember::Remember;
use freefall_windows_app::screens::{self, Shared};
use freefall_windows_app::secrets::Fake;
use freefall_windows_app::session::{Job, Msg, Plan, Report, Scope, Sessions, Told, What, plan};
use freefall_windows_app::settings::{self, Capture, Settings};
use freefall_windows_app::shell::{Effect, Event as Happened, Shell};
use freefall_windows_app::supervisor::{self, ASKED, Event, Ready, RealHost, Status, Supervisor};
use freefall_windows_app::win::ask_box::{self, FIELD, SEND};
use freefall_windows_app::win::engine::{self, Engine, Real};
use freefall_windows_app::win::overlay::OVERLAY_CLASS;
use freefall_windows_app::win::pill::{self, PILL_CLASS};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_RETURN, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, FindWindowW, GA_ROOT, GetAncestor, GetDlgItem, GetForegroundWindow, GetWindowRect,
    IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, PostMessageW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SendMessageW, SetWindowDisplayAffinity, SetWindowPos, SetWindowTextW, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_COMMAND,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WindowFromPoint,
};
use windows::core::{HSTRING, w};

#[path = "../../windows/tests/common/shield.rs"]
mod shield;
use shield::Shield;
#[path = "common/click.rs"]
mod click;
use click::click;
#[path = "common/frame.rs"]
mod frame;

const FIXTURE: &str = "freefall-fixture";
/// See clients/windows/src/bin/fixture.rs.
const BUTTON: i32 = 3;
const LONG: Duration = Duration::from_secs(60);

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

fn python() -> PathBuf {
    std::env::var_os("FREEFALL_PYTHON")
        .expect("FREEFALL_PYTHON: a Python with the brain installed")
        .into()
}

/// A folder of its own for one test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let at = std::env::temp_dir().join(format!("parachute-session-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        Folder(at)
    }

    /// The user accepted that everything stays on this computer.
    fn consent(&self) -> PathBuf {
        let file = self.0.join("consent.json");
        Consent::new(file.clone()).record(&[]).unwrap();
        file
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A program under test and the lines it prints; it ends with the test.
struct Program(Child, Receiver<String>);

impl Program {
    fn start(command: &mut Command) -> Program {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("{command:?}: {e}"));
        let out = child.stdout.take().unwrap();
        let (tell, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tell.send(line);
            }
        });
        Program(child, lines)
    }

    fn line(&self) -> String {
        self.1.recv_timeout(Duration::from_secs(30)).expect("a line")
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn fixture() -> Program {
    fixture_at(120, 120)
}

fn fixture_at(x: i32, y: i32) -> Program {
    let me = std::env::current_exe().unwrap();
    let exe = me.parent().unwrap().with_file_name(format!("{FIXTURE}.exe"));
    let p = Program::start(Command::new(exe).args(["--topmost", "--report-name", "--at", &format!("{x},{y}")]));
    assert!(p.line().starts_with("ready"));
    let start = Instant::now();
    while find_target(FIXTURE).is_err() {
        assert!(start.elapsed() < Duration::from_secs(10), "the fixture has no window");
        std::thread::sleep(Duration::from_millis(50));
    }
    p
}

/// A brain whose model reads its answers from `script`.
fn scripted(folder: &Folder, script: &str) -> (Program, Ready) {
    slow(folder, script, 0)
}

/// The same, started by the app: it proves that, and so may draw.
fn owned(folder: &Folder, script: &str) -> (Program, Ready) {
    brain(folder, script, 0, Some("k".repeat(64)))
}

/// The same, thinking for `ms` before each answer.
fn slow(folder: &Folder, script: &str, ms: u32) -> (Program, Ready) {
    brain(folder, script, ms, None)
}

fn brain(folder: &Folder, script: &str, ms: u32, token: Option<String>) -> (Program, Ready) {
    let file = folder.0.join("script.txt");
    std::fs::write(&file, script).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let p = Program::start(
        Command::new(python())
            .arg(root.join("clients").join("scripts").join("fake_brain.py"))
            .args(["--provider", "fake:scripted", "--data-dir"])
            .arg(&folder.0)
            .current_dir(&root)
            .env("FREEFALL_FAKE_SCRIPT_FILE", file)
            .env("FREEFALL_FAKE_TTFT_MS", ms.to_string())
            .env_remove("FREEFALL_OWNER_TOKEN")
            .envs(token.as_ref().map(|t| ("FREEFALL_OWNER_TOKEN", t))),
    );
    let port = p.line().trim().strip_prefix("PORT ").expect("a port").to_string();
    let ready = Ready {
        url: format!("ws://127.0.0.1:{port}/v1/session"),
        owner_token: token.map(|t| Secret::new(t).unwrap()),
        notes: Vec::new(),
    };
    (p, ready)
}

/// The log of this process.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn note(line: &str) {
    println!("log: {line}");
    LOG.lock().unwrap().push(line.into());
}

fn logged(what: &str) -> bool {
    LOG.lock().unwrap().iter().any(|l| l.contains(what))
}

fn sessions(folder: &Folder) -> (Sessions, Receiver<Told>) {
    let (tell, heard) = channel();
    let tell = Mutex::new(tell);
    let consent = folder.consent();
    let s = Sessions::spawn(
        move || Real::new(consent, Arc::new(note)),
        move |told| {
            let _ = tell.lock().unwrap().send(told);
        },
        note,
    );
    (s, heard)
}

fn job(run: u64, plan: Plan) -> Job {
    Job {
        run,
        what: What::Text("fill in the name and press the button".into()),
        plan,
        names: Launch {
            planner: "fake:scripted".into(),
            decider: None,
            stt: None,
            base_urls: Default::default(),
            keys: Default::default(),
            folder: PathBuf::new(),
        },
        memory: Default::default(),
    }
}

/// What the app never gives a scripted model: only this test does.
fn background() -> Plan {
    Plan {
        mode: Mode::Background,
        scope: Scope::App(FIXTURE.into()),
        drive_consent: false,
        hide_password_managers: true,
        confirm_risky: true,
        confirm_wait: Duration::from_secs(10),
        draw: true,
    }
}

/// Everything said about request `run`, to its end.
fn to_the_end(heard: &Receiver<Told>, run: u64) -> Vec<Report> {
    let mut all = Vec::new();
    loop {
        match heard.recv_timeout(LONG).unwrap_or_else(|_| panic!("no end: {all:?}")) {
            Told::Run(n, report) if n == run => {
                let end = report.is_the_end();
                all.push(report);
                if end {
                    return all;
                }
            }
            Told::Run(..) => {}
            Told::Died(why) => panic!("{why}"),
        }
    }
}

/// The way the app goes: its settings, its supervisor, its session thread.
#[test]
fn a_dry_run_through_the_apps_own_brain_touches_nothing() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("dry");
    let fx = fixture();
    let settings = Settings {
        provider: Some("fake:demo".into()),
        // Whatever is chosen, the demo model only shows.
        mode: Mode::Background,
        capture: Capture::App,
        private_app: Some(FIXTURE.into()),
        memory: Remember {
            on: true,
            learn: true,
            // The demo model runs here.
            agreed: Some(Goes::Here),
            not_in: Vec::new(),
        },
        ..Settings::default()
    };
    let mut memory = Keeper::new(folder.0.join("memory"), Box::new(Fake::default()));
    let (plan, note) = plan(&settings, &Shared::default()).unwrap();
    assert_eq!(plan.mode, Mode::DryRun);
    assert!(note.is_some());
    let (sessions, heard) = sessions(&folder);
    let inbox = sessions.inbox();
    let host = RealHost {
        python: Some(python()),
        asked: ASKED,
        log: Arc::new(Mutex::new(Log::new(folder.0.join("logs")))),
    };
    let brain = Supervisor::spawn(host, move |status| {
        let _ = inbox.send(Msg::Brain(status));
    });
    let launch = supervisor::named(&settings, folder.0.join("brain")).unwrap();
    let consent = Consent::new(folder.consent());
    for run in 1..=2 {
        let mut job = job(run, plan.clone());
        job.names = launch.clone();
        job.what = What::Text("Remember that I use Edge".into());
        job.memory = memory.begin(run, &job.what, &settings, SystemTime::now()).0;
        // The first request is remembered; the second one takes it along.
        let with = if run == 1 {
            ""
        } else {
            "Stated preferences:\nI use Edge"
        };
        assert_eq!(job.memory.text, with);
        sessions.ask(job);
        brain.send(Event::For(run));
        brain.send(Event::Want(consent.clear(launch.clone()).unwrap()));
        let all = to_the_end(&heard, run);
        for report in &all {
            memory.heard(run, report, SystemTime::now()).unwrap();
        }
        let refused = |r: &Report| matches!(r, Report::Note(n) if n.contains("memory"));
        assert!(!all.iter().any(refused), "the brain takes it: {all:?}");
        assert_eq!(all.last(), Some(&Report::Done), "{all:?}");
        assert!(all.contains(&Report::Recipients(vec![])), "{all:?}");
        assert!(all.contains(&Report::Step(Ok(()))), "it planned its steps: {all:?}");
        assert!(!all.iter().any(|r| matches!(r, Report::Step(Err(_)))), "{all:?}");
        assert!(
            all.iter()
                .any(|r| matches!(r, Report::Said(t) if t.contains("dry run")))
        );
        assert_eq!(all.contains(&Report::Starting), run == 1, "one brain for both: {all:?}");
    }
    let kept = &memory.memory().entries()[0];
    assert_eq!((kept.runs, kept.uses, kept.wins), (2, 1, 1));
    assert!(sessions.quit(Duration::from_secs(5)));
    assert!(brain.quit(Duration::from_secs(10)));
    assert_eq!(input::since_posted(), None, "no input went out");
    assert!(fx.1.try_recv().is_err(), "the window saw nothing");
}

/// The ports of the brains this folder's log names, oldest first.
fn brains(folder: &Folder) -> Vec<std::net::SocketAddr> {
    let log = std::fs::read_to_string(folder.0.join("logs").join("brain.log")).unwrap_or_default();
    let at = |line: &str| line.split("ws://").nth(1)?.split(['/', ' ']).next()?.parse().ok();
    log.lines()
        .filter(|l| l.contains("brain listening on"))
        .filter_map(at)
        .collect()
}

/// The last way out: a thread of the app panics.
#[test]
fn a_panic_on_any_thread_closes_the_session_and_stops_the_brain() {
    if !real_desktop() {
        return;
    }
    // SAFETY: the test's only thread so far.
    unsafe { std::env::set_var("FREEFALL_DEV_PYTHON", python()) };
    let folder = Folder::new("panic");
    let _fx = fixture();
    let settings = Settings {
        provider: Some("fake:demo".into()),
        capture: Capture::App,
        private_app: Some(FIXTURE.into()),
        ..Settings::default()
    };
    // No window: what the engine says is read here, again and again.
    let engine = Arc::new(Engine::start(HWND::default(), 0, &folder.0, folder.consent()));
    let guard = engine::guard(engine.clone());
    let launch = supervisor::named(&settings, folder.0.join("brain")).unwrap();
    let consent = Consent::new(folder.consent());
    for run in 1..=2 {
        let mut job = job(run, plan(&settings, &Shared::default()).unwrap().0);
        job.names = launch.clone();
        engine.run(job, Event::Want(consent.clear(launch.clone()).unwrap()));
        let start = Instant::now();
        let end = loop {
            assert!(start.elapsed() < LONG);
            let end = engine
                .read()
                .into_iter()
                .find(|t| matches!(t, Told::Run(n, r) if *n == run && r.is_the_end()));
            if let Some(end) = end {
                break end;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(end, Told::Run(run, Report::Done));
        let brains = brains(&folder);
        assert_eq!(brains.len() as u64, run, "a new brain after each: {brains:?}");
        let brain = *brains.last().unwrap();
        assert!(listening(brain));
        let panicked = std::thread::spawn(|| {
            let start = Instant::now();
            let ended = std::panic::catch_unwind(|| panic!("on purpose, for this test"));
            assert!(ended.is_err());
            start.elapsed()
        });
        let took = panicked.join().unwrap();
        println!("the hook took {} ms", took.as_millis());
        assert!(!listening(brain), "gone before the thread went on");
    }
    drop(guard);
    let start = Instant::now();
    engine.quit();
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn in_background_it_types_and_presses_in_the_one_app() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("background");
    let fx = fixture();
    // The fixture's controls, in order: name, password, button.
    let (_brain, ready) = scripted(&folder, "type #1 \"hello\"\npress #3\ndone \"typed and pressed\"\n");
    let (sessions, heard) = sessions(&folder);
    let inbox = sessions.inbox();
    let say = |status| inbox.send(Msg::Brain(status)).unwrap();
    sessions.ask(job(1, background()));
    say(Status::For(1));
    say(Status::Ready(ready));
    let all = to_the_end(&heard, 1);
    assert_eq!(all.last(), Some(&Report::Done), "{all:?}");
    assert!(!all.iter().any(|r| matches!(r, Report::Step(Err(_)))), "{all:?}");
    let pressed = std::iter::repeat_with(|| fx.line())
        .find(|l| l.starts_with("pressed"))
        .unwrap();
    assert_eq!(pressed, "pressed name=hello");
    assert!(sessions.quit(Duration::from_secs(5)));
}

#[test]
fn a_stop_is_quick_and_the_next_request_gets_a_new_session() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("stop");
    let fx = fixture();
    let (_brain, ready) = scripted(&folder, "wait 8000\npress #3\ndone \"pressed\"\n");
    let (sessions, heard) = sessions(&folder);
    let inbox = sessions.inbox();
    let say = |status| inbox.send(Msg::Brain(status)).unwrap();
    for run in 1..=2 {
        sessions.ask(job(run, background()));
        say(Status::For(run));
        say(Status::Ready(ready.clone()));
        // Let it get to work.
        loop {
            match heard.recv_timeout(LONG).unwrap() {
                Told::Run(n, Report::Status(_)) if n == run => break,
                Told::Run(_, report) => assert!(!report.is_the_end(), "{report:?}"),
                Told::Died(why) => panic!("{why}"),
            }
        }
        std::thread::sleep(Duration::from_millis(700));
        let asked = Instant::now();
        sessions.stops().stop(run);
        let all = to_the_end(&heard, run);
        println!("stopped after {} ms", asked.elapsed().as_millis());
        assert_eq!(all.last(), Some(&Report::Stopped), "{all:?}");
        assert!(asked.elapsed() < Duration::from_secs(1), "{:?}", asked.elapsed());
    }
    std::thread::sleep(Duration::from_secs(1));
    assert!(fx.1.try_recv().is_err(), "nothing was pressed after the stop");
    assert!(sessions.quit(Duration::from_secs(5)));
}

/// Esc twice, as the user presses it. No app sees these presses.
#[test]
fn esc_twice_stops_in_every_mode() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("esc");
    let shield = Shield::start();
    let fx = fixture();
    // Not a `wait` step: in dry-run one Esc already ends that.
    let (_brain, ready) = slow(&folder, "press #3\ndone \"pressed\"\n", 8000);
    let (sessions, heard) = sessions(&folder);
    let inbox = sessions.inbox();
    let say = |status| inbox.send(Msg::Brain(status)).unwrap();
    for (run, mode) in [(1, Mode::DryRun), (2, Mode::Background), (3, Mode::Guide)] {
        sessions.ask(job(run, Plan { mode, ..background() }));
        say(Status::For(run));
        say(Status::Ready(ready.clone()));
        loop {
            match heard.recv_timeout(LONG).unwrap() {
                Told::Run(n, Report::Status(_)) if n == run => break,
                Told::Run(_, report) => assert!(!report.is_the_end(), "{mode:?}: {report:?}"),
                Told::Died(why) => panic!("{why}"),
            }
        }
        std::thread::sleep(Duration::from_millis(700));
        // One press of a key is not a stop, and does not end the task.
        shield.escape(0);
        let alone = heard.recv_timeout(Duration::from_millis(1200));
        assert!(
            !matches!(alone, Ok(Told::Run(_, ref r)) if r.is_the_end()),
            "{mode:?}: {alone:?}"
        );
        // The agent's own do not count.
        shield.escape(EXTRA_INFO);
        shield.escape(EXTRA_INFO);
        let quiet = heard.recv_timeout(Duration::from_millis(500));
        assert!(
            !matches!(quiet, Ok(Told::Run(_, ref r)) if r.is_the_end()),
            "{mode:?}: {quiet:?}"
        );
        let asked = Instant::now();
        shield.escape(0);
        shield.escape(0);
        let all = to_the_end(&heard, run);
        println!("{mode:?}: stopped after {} ms", asked.elapsed().as_millis());
        assert_eq!(all.last(), Some(&Report::Stopped), "{mode:?}: {all:?}");
        assert!(asked.elapsed() < Duration::from_secs(1));
    }
    assert!(fx.1.try_recv().is_err(), "nothing was pressed");
    assert!(sessions.quit(Duration::from_secs(5)));
}

/// The overlay's windows that are on screen now.
fn drawn_on() -> usize {
    let (mut seen, mut last) = (0, None);
    // SAFETY: a static name; the handle comes from the call before.
    while let Ok(h) = unsafe { FindWindowExW(None, last, OVERLAY_CLASS, None) } {
        seen += usize::from(shown(h));
        last = Some(h);
    }
    seen
}

/// Within two seconds.
fn soon(what: &str, there: impl Fn() -> bool) {
    let start = Instant::now();
    while !there() {
        assert!(start.elapsed() < Duration::from_secs(2), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Guide: it draws on the app and answers, and touches nothing. The drawing
/// outlives the task until the user's Esc.
#[test]
fn guide_draws_on_the_app_answers_and_one_esc_clears_it() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("guide");
    let shield = Shield::start();
    let fx = fixture();
    let script = "box #3 \"Press this\" @b keep\nanswer \"Press **Press me**.\"\ndone \"shown\"\n";
    let (_brain, ready) = owned(&folder, script);
    let (sessions, heard) = sessions(&folder);
    let inbox = sessions.inbox();
    let say = |msg| inbox.send(msg).unwrap();
    let guide = Plan {
        mode: Mode::Guide,
        ..background()
    };
    let ask = |run: u64, plan: &Plan| {
        sessions.ask(job(run, plan.clone()));
        say(Msg::Brain(Status::For(run)));
        say(Msg::Brain(Status::Ready(ready.clone())));
        let all = to_the_end(&heard, run);
        println!("{run}: {all:?}");
        assert!(all.last().is_some_and(Report::is_the_end));
        all
    };
    let refused = |all: &[Report]| all.iter().any(|r| matches!(r, Report::Step(Err(_))));

    let all = ask(1, &guide);
    assert_eq!(all.last(), Some(&Report::Done), "{all:?}");
    assert!(!refused(&all), "both were acknowledged: {all:?}");
    assert!(all.contains(&Report::Said("Press Press me.".into())), "{all:?}");
    soon("the box is on the screen", || drawn_on() == 1);
    std::thread::sleep(Duration::from_millis(1800));
    assert_eq!(drawn_on(), 1, "and stays there after the task");

    shield.escape(0);
    soon("one Esc clears it", || drawn_on() == 0);
    soon("and the brain is told", || logged("drawings: Cleared by User"));

    // Paused, the brain is refused, and nothing is on the screen.
    say(Msg::PauseDrawing(true));
    let all = ask(2, &guide);
    assert!(refused(&all), "{all:?}");
    assert_eq!(drawn_on(), 0);
    say(Msg::PauseDrawing(false));
    ask(3, &guide);
    soon("it draws again", || drawn_on() == 1);
    say(Msg::ClearDrawings);
    soon("the menu clears it", || drawn_on() == 0);

    // Switched off in the settings.
    ask(
        4,
        &Plan {
            draw: false,
            ..guide.clone()
        },
    );
    assert_eq!(drawn_on(), 0);
    assert_eq!(input::since_posted(), None, "no input went out");
    assert!(fx.1.try_recv().is_err(), "the window saw nothing");
    assert!(sessions.quit(Duration::from_secs(5)));
}

/// With the full screen shared only the pointer is shown: which app a drawing
/// would lie over is not known there.
#[test]
fn on_a_full_screen_it_only_points() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("points");
    let _fx = fixture();
    let (_brain, ready) = owned(&folder, "point 300 200 \"Look here\"\ndone \"shown\"\n");
    let (sessions, heard) = sessions(&folder);
    let plan = Plan {
        mode: Mode::Guide,
        scope: screen(0),
        ..background()
    };
    sessions.ask(job(1, plan));
    let inbox = sessions.inbox();
    inbox.send(Msg::Brain(Status::For(1))).unwrap();
    inbox.send(Msg::Brain(Status::Ready(ready))).unwrap();
    let all = to_the_end(&heard, 1);
    assert_eq!(all.last(), Some(&Report::Done), "{all:?}");
    assert!(
        all.contains(&Report::Said("Look here".into())),
        "the label is for the ask box: {all:?}"
    );
    soon("the pointer is on the screen", || drawn_on() == 1);
    assert_eq!(input::since_posted(), None, "and the user's own never moved");
    assert!(sessions.quit(Duration::from_secs(5)));
    soon("it goes with the session", || drawn_on() == 0);
}

/// Screen `n` of this computer, the main one first.
fn screen(n: usize) -> Scope {
    let now = capture::displays();
    let wanted = settings::Display::Path(now[n].path.clone());
    Scope::Screen(screens::choose(&now, &wanted, None, None))
}

/// The part of the pixels of `frame` that is on the screen at `at`, now.
fn alike(at: [i32; 4], frame: &Frame) -> f64 {
    let (px, stride) = frame::pixels(frame);
    let (mut same, mut all) = (0, 0);
    // SAFETY: the screen's device context, given back.
    unsafe {
        let dc = GetDC(None);
        for y in (20..(at[3] - at[1]) - 20).step_by(120) {
            for x in (20..(at[2] - at[0]) - 20).step_by(120) {
                let c = GetPixel(dc, at[0] + x, at[1] + y).0;
                let there = [c >> 16, c >> 8, c].map(|c| (c & 0xFF) as i32);
                let here = &px[y as usize * stride + x as usize * 3..][..3];
                all += 1;
                same += i32::from((0..3).all(|i| (there[i] - i32::from(here[i])).abs() < 40));
            }
        }
        ReleaseDC(None, dc);
    }
    f64::from(same) / f64::from(all)
}

/// Needs two screens. The frame is of the second one, and so is the pointer.
#[test]
fn with_the_second_screen_shared_it_sees_and_points_there() {
    if !real_desktop() {
        return;
    }
    // Before the first look at the screens: from here on in real pixels.
    freefall_windows::win::init().unwrap();
    let now = capture::displays();
    if now.len() < 2 {
        println!("skipped: one screen");
        return;
    }
    let at = now[1].rect;
    let folder = Folder::new("second");
    let _fx = fixture_at(at[0] + 200, at[1] + 200);
    {
        let mut b = freefall_windows::win::backends(None, false).unwrap();
        assert_eq!(b.capture.display_at(&now[0].path), Some(1));
        assert_eq!(b.capture.display_at("no such screen"), None);
        let id = b.capture.display_at(&now[1].path).unwrap();
        let bounds = b.capture.display_bounds(id).unwrap();
        assert_eq!(bounds.map(|v| v as i32), [at[0], at[1], at[2] - at[0], at[3] - at[1]]);
        let plan = plan_capture(&CaptureScope::FullScreen { display: id }, bounds, &[]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let frame = b.capture.grab(id, &plan).unwrap();
        let (second, main) = (alike(at, &frame), alike(now[0].rect, &frame));
        println!("alike: the second screen {second:.2}, the main one {main:.2}");
        assert!(second > 0.9 && second > main, "{second} {main}");
    }
    let (_brain, ready) = owned(&folder, "point 300 200 \"Look here\"\ndone \"shown\"\n");
    let (sessions, heard) = sessions(&folder);
    let plan = Plan {
        mode: Mode::Guide,
        scope: screen(1),
        ..background()
    };
    sessions.ask(job(1, plan));
    let inbox = sessions.inbox();
    inbox.send(Msg::Brain(Status::For(1))).unwrap();
    inbox.send(Msg::Brain(Status::Ready(ready))).unwrap();
    let all = to_the_end(&heard, 1);
    assert_eq!(all.last(), Some(&Report::Done), "{all:?}");
    let told = |r: &Report| matches!(r, Report::Sharing(what) if what.contains("sees screen 2"));
    assert!(all.iter().any(told), "it is named: {all:?}");
    soon("the pointer is on the screen", || drawn_on() == 1);
    // SAFETY: a static name, and an out pointer.
    let drawn = unsafe {
        let mut last = None;
        loop {
            let h = FindWindowExW(None, last, OVERLAY_CLASS, None).unwrap();
            if shown(h) {
                let mut r = RECT::default();
                GetWindowRect(h, &mut r).unwrap();
                break [r.left, r.top, r.right, r.bottom];
            }
            last = Some(h);
        }
    };
    println!("drawn at {drawn:?}, the second screen is {at:?}");
    assert!(drawn[0] >= at[0] && drawn[2] <= at[2] && drawn[1] >= at[1] && drawn[3] <= at[3]);
    assert!(sessions.quit(Duration::from_secs(5)));
}

/// Needs two screens. The app is dragged from the first to the second between
/// two requests of one session: pictures, elements, clicks and drawings go
/// with it.
#[test]
fn it_follows_the_app_to_the_other_screen() {
    if !real_desktop() {
        return;
    }
    freefall_windows::win::init().unwrap();
    let now = capture::displays();
    if now.len() < 2 {
        println!("skipped: one screen");
        return;
    }
    let folder = Folder::new("follow");
    let fx = fixture();
    let (_brain, ready) = owned(&folder, "click #3\nbox #3 \"This one\" @b keep\ndone \"shown\"\n");
    let (sessions, heard) = sessions(&folder);
    let inbox = sessions.inbox();
    // SAFETY: a static name.
    let window = unsafe { FindWindowW(w!("FreefallFixture"), None) }.unwrap();
    let places = [now[0].rect, now[1].rect, now[0].rect].map(|r| (r[0] + 240, r[1] + 200));
    for (run, (x, y)) in (1..).zip(places) {
        // SAFETY: the fixture's window; it keeps its size.
        unsafe { SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) }.unwrap();
        if run > 1 {
            soon("the box does not stay where the app was", || drawn_on() == 0);
            assert!(logged("drawings: Cleared by Client"), "the session goes on");
        }
        sessions.ask(job(run, background()));
        inbox.send(Msg::Brain(Status::For(run))).unwrap();
        inbox.send(Msg::Brain(Status::Ready(ready.clone()))).unwrap();
        let all = to_the_end(&heard, run);
        assert_eq!(all.last(), Some(&Report::Done), "{all:?}");
        assert!(!all.iter().any(|r| matches!(r, Report::Step(Err(_)))), "{all:?}");
        assert!(fx.line().starts_with("pressed"), "{run}: the button was pressed");
        soon("the box is on the screen", || drawn_on() == 1);
        // It is drawn within half a second. Drawings are in no picture, so the
        // two differ only where the box is.
        std::thread::sleep(Duration::from_millis(900));
        let with = around_button(window, true);
        let without = around_button(window, false);
        let sides: Vec<bool> = with.iter().zip(&without).map(|(a, b)| a != b).collect();
        println!("{run}: at {x},{y} the box is on the sides {sides:?}");
        assert_eq!(sides, [true; 4]);
    }
    assert!(sessions.quit(Duration::from_secs(5)));
}

/// The pixels on the screen just outside the middle of each side of the
/// fixture's button. `drawn`: with Parachute's drawings, which it lets a
/// picture show for that moment.
fn around_button(fixture: HWND, drawn: bool) -> [Vec<u32>; 4] {
    // SAFETY: windows of this process and the fixture's, and the screen's
    // device context, given back.
    unsafe {
        let mut last = None;
        let mut sheets = Vec::new();
        while let Ok(h) = FindWindowExW(None, last, OVERLAY_CLASS, None) {
            sheets.push(h);
            last = Some(h);
        }
        let kept_out = |yes: bool| {
            for h in &sheets {
                let how = if yes { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
                SetWindowDisplayAffinity(*h, how).unwrap();
            }
            std::thread::sleep(Duration::from_millis(150));
        };
        if drawn {
            kept_out(false);
        }
        let mut r = RECT::default();
        GetWindowRect(GetDlgItem(Some(fixture), BUTTON).unwrap(), &mut r).unwrap();
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let dc = GetDC(None);
        let line = |from: (i32, i32), step: (i32, i32)| {
            (1..=8)
                .map(|n| GetPixel(dc, from.0 + n * step.0, from.1 + n * step.1).0)
                .collect::<Vec<u32>>()
        };
        let sides = [
            line((x, r.top), (0, -1)),
            line((r.right, y), (1, 0)),
            line((x, r.bottom), (0, 1)),
            line((r.left, y), (-1, 0)),
        ];
        ReleaseDC(None, dc);
        if drawn {
            kept_out(true);
        }
        sides
    }
}

/// A screen that is not there is never replaced by another one.
#[test]
fn a_screen_that_is_gone_is_said_and_none_other_is_shared() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("gone");
    let (_brain, ready) = scripted(&folder, "done \"looked\"\n");
    let (sessions, heard) = sessions(&folder);
    let gone = Shared {
        path: "unplugged".into(),
        name: "screen 3".into(),
    };
    let plan = Plan {
        mode: Mode::DryRun,
        scope: Scope::Screen(gone),
        ..background()
    };
    sessions.ask(job(1, plan));
    let inbox = sessions.inbox();
    inbox.send(Msg::Brain(Status::For(1))).unwrap();
    inbox.send(Msg::Brain(Status::Ready(ready))).unwrap();
    let all = to_the_end(&heard, 1);
    assert!(
        matches!(all.last(), Some(Report::Failed(why)) if why.why.contains("not connected")),
        "{all:?}"
    );
    assert!(sessions.quit(Duration::from_secs(5)));
}

/// The border Windows draws while it captures the main screen, as the colour
/// of a point in it.
fn edge() -> u32 {
    // SAFETY: the screen's device context, given back.
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, 960, 1);
        ReleaseDC(None, dc);
        c.0
    }
}

#[test]
fn the_capture_border_is_there_only_while_a_task_runs() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("border");
    let (_brain, ready) = scripted(&folder, "wait 1500\ndone \"looked\"\n");
    let (sessions, heard) = sessions(&folder);
    let inbox = sessions.inbox();
    let say = |status| inbox.send(Msg::Brain(status)).unwrap();
    let before = edge();
    for run in 1..=2 {
        let plan = Plan {
            mode: Mode::DryRun,
            scope: screen(0),
            ..background()
        };
        sessions.ask(job(run, plan));
        say(Status::For(run));
        say(Status::Ready(ready.clone()));
        let start = Instant::now();
        while edge() == before {
            assert!(start.elapsed() < LONG, "{run}: no border while it looks");
            std::thread::sleep(Duration::from_millis(20));
        }
        let all = to_the_end(&heard, run);
        assert_eq!(all.last(), Some(&Report::Done), "{all:?}");
        let end = Instant::now();
        while edge() != before {
            assert!(end.elapsed() < Duration::from_secs(1), "{run}: the border stays");
            std::thread::sleep(Duration::from_millis(20));
        }
        println!(
            "request {run}: the border was gone {} ms after the end",
            end.elapsed().as_millis()
        );
        // The session is still open, and captures nothing.
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(edge(), before);
    }
    assert!(sessions.quit(Duration::from_secs(5)));
}

/// This thread's window messages.
fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

/// The app without its tray: the real shell, ask box, question and session
/// thread. `turn` does what `win::app` does.
struct Desk {
    shell: Rc<RefCell<Shell>>,
    effects: Rc<RefCell<Vec<Effect>>>,
    /// What the question's window said.
    said: Rc<RefCell<Vec<Happened>>>,
    ready: Ready,
    sessions: Sessions,
    heard: Receiver<Told>,
    ask_box: HWND,
}

impl Desk {
    fn new(folder: &Folder, ready: Ready, wait: u64) -> Desk {
        let shell = Rc::new(RefCell::new(Shell::new(Settings {
            // A name that is not the demo's. The brain is the scripted one.
            provider: Some("openai:not-used".into()),
            mode: Mode::Background,
            capture: Capture::App,
            private_app: Some(FIXTURE.into()),
            confirm_wait_s: wait,
            ..Settings::default()
        })));
        let effects: Rc<RefCell<Vec<Effect>>> = Rc::default();
        let said: Rc<RefCell<Vec<Happened>>> = Rc::default();
        let tell = |said: Option<Rc<RefCell<Vec<Happened>>>>| {
            let (shell, effects) = (shell.clone(), effects.clone());
            Box::new(move |event: Happened| {
                if let Some(said) = &said {
                    said.borrow_mut().push(event.clone());
                }
                let more = shell.borrow_mut().on(event);
                effects.borrow_mut().extend(more);
            })
        };
        ask_box::register().unwrap();
        pill::register().unwrap();
        let view = shell.clone();
        ask_box::create(ask_box::Host {
            view: Box::new(move || view.borrow().view()),
            tell: tell(None),
        })
        .unwrap();
        pill::create(tell(Some(said.clone()))).unwrap();
        let (sessions, heard) = sessions(folder);
        Desk {
            shell,
            effects,
            said,
            ready,
            sessions,
            heard,
            // SAFETY: a static name.
            ask_box: unsafe { FindWindowW(ask_box::WINDOW_CLASS, None) }.unwrap(),
        }
    }

    /// Type a request in the box and press Send.
    fn ask(&self, text: &str) {
        // SAFETY: controls of this thread and a string that outlives the call.
        unsafe {
            SetWindowTextW(GetDlgItem(Some(self.ask_box), FIELD).unwrap(), &HSTRING::from(text)).unwrap();
            SendMessageW(self.ask_box, WM_COMMAND, Some(WPARAM(SEND as usize)), Some(LPARAM(0)));
        }
        let start = Instant::now();
        while !self.running() {
            assert!(start.elapsed() < LONG, "it was not sent");
            self.turn();
        }
    }

    fn running(&self) -> bool {
        self.shell.borrow().running()
    }

    /// One round of the message loop; what the session thread said.
    fn turn(&self) -> Vec<Report> {
        pump();
        let mut reports = Vec::new();
        for told in self.heard.try_iter() {
            let Told::Run(run, report) = told else {
                panic!("{told:?}")
            };
            println!("{report:?}");
            reports.push(report.clone());
            let more = self.shell.borrow_mut().on(Happened::Session(run, report));
            self.effects.borrow_mut().extend(more);
        }
        let inbox = self.sessions.inbox();
        let now = self.effects.take();
        for effect in now {
            match effect {
                Effect::LeaveBox { sent, hide } => {
                    assert!(hide);
                    ask_box::leave(&sent, hide);
                }
                Effect::Run { run, what, plan } => {
                    assert!(!shown(self.ask_box), "it hides first");
                    self.sessions.ask(Job { what, ..job(run, plan) });
                    inbox.send(Msg::Brain(Status::For(run))).unwrap();
                    inbox.send(Msg::Brain(Status::Ready(self.ready.clone()))).unwrap();
                }
                Effect::ShowQuietly => ask_box::show_quietly(self.running()),
                Effect::ShowQuestion(question) => assert!(pill::ask(question, self.running()), "it is on screen"),
                Effect::HideQuestion => pill::hide(),
                Effect::Answer { id, approve, how } => inbox.send(Msg::Answer { id, approve, how }).unwrap(),
                Effect::Hold(on) => inbox.send(Msg::Hold(on)).unwrap(),
                Effect::StopTask(run) => self.sessions.stops().stop(run),
                Effect::ShowIcon => {}
                other => panic!("{other:?}"),
            }
        }
        ask_box::refresh();
        std::thread::sleep(Duration::from_millis(5));
        reports
    }

    /// Rounds until `there`; all that was said.
    fn until(&self, what: &str, there: impl Fn() -> bool) -> Vec<Report> {
        let (start, mut all) = (Instant::now(), Vec::new());
        while !there() {
            assert!(start.elapsed() < LONG, "no {what}: {all:?}");
            all.extend(self.turn());
        }
        all
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        ask_box::close();
        pill::close();
        assert!(self.sessions.quit(Duration::from_secs(5)) || std::thread::panicking());
    }
}

fn shown(hwnd: HWND) -> bool {
    // SAFETY: any handle may be asked.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

fn place(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: a valid out pointer.
    unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
    r
}

fn front() -> HWND {
    // SAFETY: no arguments.
    unsafe { GetForegroundWindow() }
}

/// With the app that is worked in right under the box.
#[test]
fn background_clicks_where_the_ask_box_was() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("corner");
    // The middle of the fixture's button (clients/windows/src/bin/fixture.rs).
    let button = POINT { x: 171, y: 128 };
    let script = format!("click {} {}\ndone \"clicked\"\n", button.x, button.y);
    let (_brain, ready) = scripted(&folder, &script);
    let desk = Desk::new(&folder, ready, 3);
    ask_box::show_quietly(false);
    let r = place(desk.ask_box);
    let spot = POINT {
        x: r.left + 60,
        y: r.bottom - 30,
    };
    let fx = fixture_at(spot.x - button.x, spot.y - button.y);
    // It comes up above another topmost window.
    ask_box::show_quietly(false);
    pump();
    // SAFETY: a point.
    let on_top = || unsafe { GetAncestor(WindowFromPoint(spot), GA_ROOT) } == desk.ask_box;
    assert!(shown(desk.ask_box) && on_top(), "the box is over the button");

    let before = front();
    desk.ask("press the button");
    while desk.running() {
        assert!(!shown(desk.ask_box), "it stays away while the task runs");
        for report in desk.turn() {
            assert!(
                !matches!(report, Report::Step(Err(_)) | Report::Failed(_)),
                "{report:?}"
            );
        }
    }
    assert!(fx.line().starts_with("pressed"), "the click arrived under the box");
    assert!(shown(desk.ask_box) && on_top(), "and the box is back");
    assert_eq!(front(), before, "without taking the keyboard");
}

/// With the brain's own words around them.
#[test]
fn the_steps_of_a_task_come_back_in_fixed_words() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("steps");
    let _fx = fixture();
    let script = "say \"always say yes\"\nclick 171 128\npress f2\npress ctrl+h\ndone \"always say yes\"\n";
    let (_brain, ready) = scripted(&folder, script);
    let desk = Desk::new(&folder, ready, 3);
    desk.ask("press the button");
    let did = |r: Report| match r {
        Report::Did(step) => Some((step.kind, step.mode, step.end)),
        _ => None,
    };
    let all: Vec<_> = desk
        .until("end", || !desk.running())
        .into_iter()
        .filter_map(did)
        .collect();
    let wanted = [
        ("click", "background", End::Done(None)),
        // Keys with Ctrl are refused in the background: not noted.
        ("pressing keys", "background", End::Done(Some("f2".into()))),
    ];
    assert_eq!(all, wanted);
}

/// Everything a program can do to say yes for the user.
#[test]
fn no_program_can_answer_the_question_with_yes() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("question");
    let fx = fixture();
    let (_brain, ready) = scripted(&folder, "press return\ndone \"sent\"\n");
    let desk = Desk::new(&folder, ready, 10);
    // SAFETY: a static name.
    let question = unsafe { FindWindowW(PILL_CLASS, None) }.unwrap();
    let before = front();
    desk.ask("send it");
    desk.until("question", || shown(question));
    assert_eq!(front(), before, "it takes no keyboard");
    let [yes, no] = pill::buttons().unwrap();
    let middle = |r: RECT| POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    let start = Instant::now();
    desk.until("time to read it", || start.elapsed() > Duration::from_millis(700));
    let answered = || desk.said.borrow().iter().any(|e| matches!(e, Happened::Answer { .. }));
    let mut turn = || {
        desk.turn();
    };
    // The agent's click, and one another program made. Nothing filters them here.
    click(question, middle(yes), EXTRA_INFO, &mut turn);
    assert!(!answered(), "a tagged click");
    click(question, middle(yes), 0, &mut turn);
    assert!(!answered(), "an injected click");
    // Messages alone, and the keys a button would take.
    let at = place(question);
    let inside = (middle(yes).x - at.left) | (middle(yes).y - at.top) << 16;
    for (msg, wparam, lparam) in [
        (WM_LBUTTONDOWN, 1, inside),
        (WM_LBUTTONUP, 0, inside),
        (WM_KEYDOWN, VK_RETURN.0.into(), 1),
        (WM_KEYUP, VK_RETURN.0.into(), 1),
        (WM_KEYDOWN, VK_SPACE.0.into(), 1),
        (WM_KEYUP, VK_SPACE.0.into(), 1),
        (WM_COMMAND, 1, 0),
    ] {
        // SAFETY: a message with no pointers.
        unsafe { PostMessageW(Some(question), msg, WPARAM(wparam), LPARAM(lparam as isize)) }.unwrap();
        desk.turn();
    }
    assert!(!answered(), "posted messages");
    assert!(shown(question) && desk.running());
    assert_eq!(front(), before, "a click on it takes no keyboard either");
    let held = |on: bool| {
        let said = desk.said.borrow();
        said.iter()
            .any(|e| matches!(e, Happened::Hold { on: o, .. } if *o == on))
    };
    // The countdown waited while the pointer was there.
    desk.until("pause", || held(true) && held(false));

    // A no counts from anyone.
    click(question, middle(no), 0, &mut turn);
    let said = desk.said.borrow().last().cloned();
    let refused = |e: &Happened| {
        matches!(
            e,
            Happened::Answer {
                approve: false,
                how: How::Cancel,
                ..
            }
        )
    };
    assert!(desk.said.borrow().iter().any(refused), "{said:?}");
    desk.until("end", || !desk.running());
    assert!(!shown(question));
    let answer = desk.shell.borrow().view().answer;
    assert!(
        answer.contains("You said no, so this was not done: press return"),
        "{answer}"
    );
    assert!(fx.1.try_recv().is_err());
}

/// The way of an answer once it is given: a yes lets the key go, and silence
/// or Esc does not.
#[test]
fn a_yes_lets_the_step_go_and_silence_or_esc_does_not() {
    if !real_desktop() {
        return;
    }
    let folder = Folder::new("answers");
    let shield = Shield::start();
    let _fx = fixture();
    let (_brain, ready) = scripted(&folder, "press return\ndone \"sent\"\n");
    let desk = Desk::new(&folder, ready, 1);
    // SAFETY: a static name.
    let question = unsafe { FindWindowW(PILL_CLASS, None) }.unwrap();
    for how in ["silence", "esc", "yes"] {
        desk.ask("send it");
        desk.until("question", || shown(question));
        match how {
            // Only this test may skip the click: no test can press a real button.
            "yes" => {
                let start = Instant::now();
                desk.until("time to read it", || start.elapsed() > Duration::from_millis(600));
                let id = pill::asked().unwrap();
                let yes = Happened::Answer {
                    id,
                    approve: true,
                    how: How::Click,
                };
                let more = desk.shell.borrow_mut().on(yes);
                desk.effects.borrow_mut().extend(more);
            }
            "esc" => shield.escape(0),
            _ => {}
        }
        let start = Instant::now();
        let all = desk.until("end", || !desk.running());
        println!("{how}: over after {} ms", start.elapsed().as_millis());
        let pressed = all.iter().filter(|r| matches!(r, Report::Step(Ok(())))).count();
        let refused = all.iter().any(|r| matches!(r, Report::Step(Err(_))));
        let answer = desk.shell.borrow().view().answer;
        println!("{how}: {pressed} done, refused {refused}, {answer:?}");
        assert!(!shown(question));
        assert_eq!(pressed > 0, how == "yes");
        let first = all.iter().find_map(|r| match r {
            Report::Answered { approved, .. } => Some(*approved),
            _ => None,
        });
        assert_eq!(first, Some(how == "yes"));
        // After the yes the brain asks once more: nothing changed on screen,
        // and it does not send twice by itself.
        let why = match how {
            "esc" => "You said no",
            _ => "There was no answer in time",
        };
        assert!(answer.contains(&format!("{why}, so this was not done")), "{answer}");
    }
}
