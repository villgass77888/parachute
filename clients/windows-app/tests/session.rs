//! The app's session thread on the real desktop, with the fixture window and
//! the scripted model: nothing leaves this computer and no key is used.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1`, `FREEFALL_PYTHON` and a built fixture:
//! `cargo build -p freefall-windows --bin freefall-fixture`. One process per
//! test. Only the fixture's window is captured.
#![cfg(windows)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use freefall_client_core::protocol::Mode;
use freefall_windows::brain::{Launch, listening};
use freefall_windows::win::{find_target, input};
use freefall_windows_app::brain_log::Log;
use freefall_windows_app::consent::Consent;
use freefall_windows_app::session::{Job, Msg, Plan, Report, Scope, Sessions, Told, plan};
use freefall_windows_app::settings::{Capture, Settings};
use freefall_windows_app::supervisor::{self, ASKED, Event, Ready, RealHost, Status, Supervisor};
use freefall_windows_app::win::engine::{self, Engine, Real};
use windows::Win32::Foundation::HWND;

const FIXTURE: &str = "freefall-fixture";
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
    let me = std::env::current_exe().unwrap();
    let exe = me.parent().unwrap().with_file_name(format!("{FIXTURE}.exe"));
    let p = Program::start(Command::new(exe).args(["--topmost", "--report-name"]));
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
    let file = folder.0.join("script.txt");
    std::fs::write(&file, script).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let p = Program::start(
        Command::new(python())
            .arg(root.join("clients").join("scripts").join("fake_brain.py"))
            .args(["--provider", "fake:scripted", "--data-dir"])
            .arg(&folder.0)
            .current_dir(&root)
            .env("FREEFALL_FAKE_SCRIPT_FILE", file),
    );
    let port = p.line().trim().strip_prefix("PORT ").expect("a port").to_string();
    let ready = Ready {
        url: format!("ws://127.0.0.1:{port}/v1/session"),
        owner_token: None,
        notes: Vec::new(),
    };
    (p, ready)
}

fn sessions(folder: &Folder) -> (Sessions, Receiver<Told>) {
    let (tell, heard) = channel();
    let tell = Mutex::new(tell);
    let consent = folder.consent();
    let s = Sessions::spawn(
        move || Real::new(consent),
        move |told| {
            let _ = tell.lock().unwrap().send(told);
        },
        |line| println!("log: {line}"),
    );
    (s, heard)
}

fn job(run: u64, plan: Plan) -> Job {
    Job {
        run,
        text: "fill in the name and press the button".into(),
        plan,
        names: Launch {
            planner: "fake:scripted".into(),
            decider: None,
            stt: None,
            base_urls: Default::default(),
            keys: Default::default(),
            folder: PathBuf::new(),
        },
    }
}

/// What the app never gives a scripted model: only this test does.
fn background() -> Plan {
    Plan {
        mode: Mode::Background,
        scope: Scope::App(FIXTURE.into()),
        hide_password_managers: true,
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
        ..Settings::default()
    };
    let (plan, note) = plan(&settings).unwrap();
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
        sessions.ask(job);
        brain.send(Event::For(run));
        brain.send(Event::Want(consent.clear(launch.clone()).unwrap()));
        let all = to_the_end(&heard, run);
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
        let mut job = job(run, plan(&settings).unwrap().0);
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
