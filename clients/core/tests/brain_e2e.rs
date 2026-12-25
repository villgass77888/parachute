//! The client against the real Python brain with the scripted fake model
//! (`fake:demo`), over a loopback WebSocket. Fake OS backends: nothing on
//! this machine is captured or touched.
//!
//! Runs when FREEFALL_PYTHON points at a Python with the brain installed
//! (`make test-clients` sets it); skipped otherwise.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_client_core::confirm;
use freefall_client_core::consent::{self, Gate};
use freefall_client_core::disclosure::Speech;
use freefall_client_core::driver::{self, Driver, Event, Hooks};
use freefall_client_core::fakes;
use freefall_client_core::privacy::{AxNode, CaptureScope, TargetBinding};
use freefall_client_core::protocol::{BrainEvent, Mode};
use freefall_client_core::safety::ConfirmPolicy;
use freefall_client_core::transport::WsTransport;
use freefall_client_core::voice::{self, Recording};
use freefall_client_core::{Client, ClientConfig};

const APP: TargetBinding = TargetBinding {
    pid: 4242,
    start_time: 1,
};

struct FakeBrain {
    child: Child,
    url: String,
}

impl Drop for FakeBrain {
    fn drop(&mut self) {
        drop(self.child.stdin.take()); // the script exits when stdin closes
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn repo() -> PathBuf {
    // No canonicalize: on Windows it yields a \\?\ path some tools reject.
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn brain() -> Option<FakeBrain> {
    brain_with_token(None)
}

/// The fake brain, started with `token` as its owner token (as a launcher does).
fn brain_with_token(token: Option<&str>) -> Option<FakeBrain> {
    let Ok(python) = std::env::var("FREEFALL_PYTHON") else {
        eprintln!("skipped: set FREEFALL_PYTHON to a Python with the brain installed");
        return None;
    };
    let root = repo();
    let data = root.join(".scratch/fake-brain");
    std::fs::create_dir_all(&data).unwrap();
    let mut child = Command::new(python)
        .arg(root.join("clients/scripts/fake_brain.py"))
        .arg("--data-dir")
        .arg(&data)
        .current_dir(&root)
        .env_remove("OPENAI_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        // Only the token given here: never one from the test's environment.
        .env_remove("FREEFALL_OWNER_TOKEN")
        .envs(token.map(|t| ("FREEFALL_OWNER_TOKEN", t)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start the fake brain");
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let port = line
        .trim()
        .strip_prefix("PORT ")
        .unwrap_or_else(|| panic!("fake brain said {line:?}"));
    Some(FakeBrain {
        child,
        url: format!("ws://127.0.0.1:{port}/v1/session"),
    })
}

/// One agent acts on a computer at a time (the brain's own lock): the tests
/// that act take turns.
static ACTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn my_turn_to_act() -> std::sync::MutexGuard<'static, ()> {
    ACTING.lock().unwrap_or_else(|e| e.into_inner())
}

fn run_demo(c: &mut Client<WsTransport>) {
    c.capture_once().unwrap();
    c.send_text("show me a dry run").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut last = Instant::now();
    while Instant::now() < deadline {
        if let Some(BrainEvent::TaskUpdated(t)) = c.pump(Duration::from_millis(100)).unwrap()
            && t.state == "done"
        {
            return;
        }
        if last.elapsed() > Duration::from_millis(500) {
            c.capture_once().unwrap();
            last = Instant::now();
        }
    }
    panic!("task did not finish: results {:?} log {:?}", c.results, c.log);
}

#[test]
fn dry_run_demo_with_the_real_brain_posts_nothing() {
    let Some(b) = brain() else { return };
    let (backends, h) = fakes::backends(None);
    let t = WsTransport::connect(&b.url, Duration::from_secs(5)).unwrap();
    let mut c = Client::new(ClientConfig::new("freefall-test/0.1"), t, backends);
    let created = c.start(Duration::from_secs(5)).unwrap();
    assert_eq!(created.brain, "freefall/0.2");
    run_demo(&mut c);
    let lines: Vec<&str> = c.results.iter().map(|r| r.cmd_id.as_str()).collect();
    assert!(c.results.len() >= 4, "{lines:?}");
    assert!(c.results.iter().all(|r| r.ok), "{:?}", c.results);
    let click = c.results.iter().find(|r| {
        r.observed
            .as_ref()
            .is_some_and(|o| o["planned"].to_string().contains("mouse_down"))
    });
    assert!(click.is_some(), "the demo click was planned: {:?}", c.results);
    assert!(c.said.iter().any(|s| s.contains("dry run")), "{:?}", c.said);
    assert!(h.posted.borrow().is_empty(), "dry-run posts nothing");
}

#[test]
fn runner_distinguishes_a_connection_check_from_an_unfinished_request() {
    use freefall_client_core::runner::{Args, parse_args, run};

    let Some(b) = brain() else { return };
    let mut args = parse_args(&["--fake".into(), "--brain".into(), b.url.clone()]).unwrap();
    let request = |args: &Args| run("freefall-test/0.1", args, fakes::backends(None).0);
    args.seconds = 0;
    assert!(request(&args).is_ok());
    args.text = Some("show me a dry run".into());
    assert_eq!(request(&args).unwrap_err(), "timed out before the task ended");

    // A typed click has no pointer. The brain stops this instant task before it can act.
    args.text = Some("click".into());
    args.seconds = 5;
    assert_eq!(request(&args).unwrap_err(), "task stopped");
}

#[test]
fn a_bare_run_says_it_was_a_connection_check() {
    // No --text used to print only the session line and exit 0 (#793).
    let Some(b) = brain() else { return };
    let args: Vec<String> = ["--fake", "--brain", &b.url].iter().map(|s| s.to_string()).collect();
    let a = freefall_client_core::runner::parse_args(&args).unwrap();
    let out = freefall_client_core::runner::run("freefall-test/0.1", &a, fakes::backends(None).0).unwrap();
    assert!(
        out.iter().any(|l| l == freefall_client_core::runner::NO_SCREEN_SENT),
        "{out:?}"
    );
    // No request, no frame: nothing was captured.
    assert!(
        !out.iter().any(|l| l.starts_with("capture") || l.contains("frame")),
        "{out:?}"
    );
}

#[test]
fn a_refused_first_capture_leaves_a_line() {
    // Private mode with no window of the bound app: the run used to exit 0
    // and say nothing (#793).
    let Some(b) = brain() else { return };
    let args: Vec<String> = [
        "--fake",
        "--brain",
        &b.url,
        "--private",
        "FakeApp",
        "--text",
        "hi",
        "--seconds",
        "2",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let a = freefall_client_core::runner::parse_args(&args).unwrap();
    // backends(None): the bound app has no window, so the plan refuses.
    // The task itself may time out; its lines are printed either way.
    let mut out = Vec::new();
    let _ = freefall_client_core::runner::run_with_output(
        "freefall-test/0.1",
        &a,
        fakes::backends(None).0,
        freefall_client_core::runner::RunHooks::fake(),
        |l| out.push(l),
    );
    assert!(out.iter().any(|l| l == "first capture sent no frame"), "{out:?}");
    assert!(out.iter().any(|l| l == "capture: no frame: NoTargetWindow"), "{out:?}");
}

#[test]
fn runner_takes_the_largest_seconds_without_overflowing() {
    // --seconds is a budget, not a deadline added to Instant::now().
    let Some(b) = brain() else { return };
    let args: Vec<String> = ["--fake", "--brain", &b.url, "--text", "show me a dry run"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut a = freefall_client_core::runner::parse_args(&args).unwrap();
    a.seconds = u64::MAX;
    let out = freefall_client_core::runner::run("freefall-test/0.1", &a, fakes::backends(None).0).unwrap();
    assert!(out.iter().any(|l| l.starts_with("say: ")), "{out:?}");
}

#[test]
fn the_binaries_runner_finishes_the_demo() {
    let Some(b) = brain() else { return };
    let args: Vec<String> = [
        "--fake",
        "--brain",
        &b.url,
        "--text",
        "show me a dry run",
        "--seconds",
        "20",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let a = freefall_client_core::runner::parse_args(&args).unwrap();
    let out = freefall_client_core::runner::run("freefall-test/0.1", &a, fakes::backends(None).0).unwrap();
    assert!(out[0].starts_with("session s_"), "{out:?}");
    assert!(out.iter().any(|l| l.starts_with("say: ")), "{out:?}");
    assert!(
        !out.iter().any(|l| l.contains("ok=false") || l.contains("timed out")),
        "{out:?}"
    );
}

#[test]
fn the_runner_stops_on_escape_twice_from_the_monitor() {
    let Some(b) = brain() else { return };
    let args: Vec<String> = [
        "--fake",
        "--brain",
        &b.url,
        "--text",
        "show me a dry run",
        "--seconds",
        "20",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let a = freefall_client_core::runner::parse_args(&args).unwrap();
    // The user presses Esc twice on the monitor's second poll.
    let mut polls = 0;
    let esc = |t| freefall_client_core::safety::UserEvent {
        kind: freefall_client_core::safety::UserEventKind::KeyDown { escape: true },
        tag: 0,
        t,
    };
    let hooks = freefall_client_core::runner::RunHooks {
        target: freefall_client_core::runner::FAKE_TARGET,
        consent: None,
        owner_token: None,
        user_events: Box::new(move || {
            polls += 1;
            if polls == 2 { vec![esc(1.0), esc(1.3)] } else { vec![] }
        }),
    };
    let out = freefall_client_core::runner::run_with("freefall-test/0.1", &a, fakes::backends(None).0, hooks).unwrap();
    assert!(out.iter().any(|l| l == "stopped: Esc pressed twice"), "{out:?}");
    assert!(!out.iter().any(|l| l.contains("timed out")), "{out:?}");
}

#[test]
fn private_background_demo_with_the_real_brain_stays_on_the_target() {
    let _turn = my_turn_to_act();
    let Some(b) = brain() else { return };
    let (backends, h) = fakes::backends(Some(APP));
    h.tree.borrow_mut().push(AxNode {
        role: "button".into(),
        title: Some("Search".into()),
        enabled: true,
        owner: Some(APP),
        rect: [600, 300, 80, 30],
        ..Default::default()
    });
    // The text field the demo clicks before it types.
    h.tree.borrow_mut().push(AxNode {
        role: "field".into(),
        title: Some("Message".into()),
        enabled: true,
        owner: Some(APP),
        rect: [540, 340, 200, 40],
        ..Default::default()
    });
    let mut cfg = ClientConfig::new("freefall-test/0.1");
    cfg.mode = Mode::Background;
    cfg.scope = CaptureScope::Private {
        display: 1,
        binding: APP,
        name: "FixtureApp".into(),
    };
    // This client reports no keyboard focus and cannot approve (Deny). The
    // demo clicks the text field under (640, 360) and types a phrase with
    // spaces: the click names the focus (a "field"), so nothing asks.
    assert_eq!(cfg.confirm, ConfirmPolicy::Deny);
    let t = WsTransport::connect(&b.url, Duration::from_secs(5)).unwrap();
    let mut c = Client::new(cfg, t, backends);
    c.start(Duration::from_secs(5)).unwrap();
    run_demo(&mut c);
    assert!(!c.log.iter().any(|l| l.starts_with("confirm ")), "{:?}", c.log);
    assert!(c.results.iter().all(|r| r.ok), "{:?}", c.results);
    let posted = h.posted.borrow();
    assert!(!posted.is_empty(), "background input went to the fake target");
    assert!(posted.iter().all(|(m, _)| *m == Mode::Background));
    assert!(h.ax_reads.borrow().iter().all(|r| *r == APP));
    assert!(!c.log.iter().any(|l| l.starts_with("brain error")), "{:?}", c.log);
}

#[test]
fn the_brain_this_launch_started_proves_its_owner_token_before_any_frame() {
    use freefall_client_core::owner::{self, Listener};
    use freefall_client_core::runner::{RunHooks, parse_args, run_with_output};

    let token = owner::random_hex().unwrap();
    let Some(b) = brain_with_token(Some(&token)) else {
        return;
    };
    let addr = freefall_client_core::transport::loopback_addr(&b.url).unwrap();
    assert_eq!(owner::listener(addr, Duration::from_secs(1)), Listener::Freefall);

    let a = parse_args(&[
        "--fake".into(),
        "--brain".into(),
        b.url.clone(),
        "--text".into(),
        "show me a dry run".into(),
    ])
    .unwrap();
    let hooks = |token: Option<String>| RunHooks {
        owner_token: token,
        ..RunHooks::fake()
    };
    let mut out = Vec::new();
    run_with_output(
        "freefall-test/0.1",
        &a,
        fakes::backends(None).0,
        hooks(Some(token)),
        |l| out.push(l),
    )
    .unwrap();
    assert!(out.iter().any(|l| l.starts_with("brain verified")), "{out:?}");

    // The wrong token: the brain cannot prove it, so the run stops before any frame.
    let (backends, h) = fakes::backends(None);
    let err = run_with_output(
        "freefall-test/0.1",
        &a,
        backends,
        hooks(Some(owner::random_hex().unwrap())),
        |_| {},
    )
    .unwrap_err();
    // The brain closes a session that does not prove its token, with a reason
    // the client turns into plain words: another Freefall owns that brain.
    assert_eq!(err, freefall_client_core::session::ANOTHER_FREEFALL);
    assert_eq!(*h.grabs.borrow(), 0, "nothing captured");

    // A second launch without a token (a second Start menu entry or AppImage
    // while the first brain runs): the same plain words and exit code 3, not a
    // minute of waiting for a brain that cannot get the port.
    let (backends, h) = fakes::backends(None);
    let err = run_with_output("freefall-test/0.1", &a, backends, hooks(None), |_| {}).unwrap_err();
    assert_eq!(err, freefall_client_core::session::ANOTHER_FREEFALL);
    assert_eq!(freefall_client_core::runner::exit_code(Err(err)), 3);
    assert_eq!(*h.grabs.borrow(), 0, "nothing captured");
}

#[test]
fn a_brain_this_launch_did_not_start_is_named_unverified() {
    let Some(b) = brain() else { return };
    let a = freefall_client_core::runner::parse_args(&["--fake".into(), "--brain".into(), b.url.clone()]).unwrap();
    let out = freefall_client_core::runner::run("freefall-test/0.1", &a, fakes::backends(None).0).unwrap();
    assert!(
        out.iter()
            .any(|l| l == &format!("{} at {}", freefall_client_core::runner::NOT_VERIFIED, b.url)),
        "{out:?}"
    );
}

/// A driver on the real brain. The scripted model sends nothing anywhere, and
/// the stored consent says so was accepted.
fn open_driver(url: &str, name: &str) -> (Driver<WsTransport>, fakes::FakeHandles) {
    open_driver_with(url, name, ClientConfig::new("freefall-test/0.1"))
}

fn open_driver_with(url: &str, name: &str, cfg: ClientConfig) -> (Driver<WsTransport>, fakes::FakeHandles) {
    let dir = std::env::temp_dir().join(format!("freefall-driver-e2e-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(consent::FILE);
    std::fs::write(&path, r#"{"accepted":[]}"#).unwrap();
    let hooks = Hooks {
        consent: Gate::new(Some(path), false, Box::new(|_| panic!("the driver asked a person"))),
        brain_url: url.into(),
        base_url: Box::new(|_| None),
        sharing: "Sharing the test screen".into(),
        user_events: Box::new(Vec::new),
    };
    let (backends, h) = fakes::backends(cfg.scope.binding());
    let t = WsTransport::connect(url, Duration::from_secs(5)).unwrap();
    let (d, events) = Driver::open(cfg, t, backends, None, hooks).unwrap();
    assert!(events.contains(&Event::Recipients(Vec::new())), "{events:?}");
    (d, h)
}

/// One request to its end: the results, and that a task of its own finished.
fn one_request(d: &mut Driver<WsTransport>) {
    let events = request(d, "show me a dry run");
    let ok = events.iter().filter(|e| matches!(e, Event::Result(r) if r.ok)).count();
    assert!(ok >= 3, "{events:?}");
}

fn request(d: &mut Driver<WsTransport>, text: &str) -> Vec<Event> {
    send(d, driver::Command::Ask(text.into()), text)
}

fn send(d: &mut Driver<WsTransport>, command: driver::Command, text: &str) -> Vec<Event> {
    let mut events = d.send(command).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while events.last() != Some(&Event::Idle) {
        assert!(Instant::now() < deadline, "{text} did not end: {events:?}");
        events.extend(d.step(Duration::from_millis(100)).unwrap());
    }
    let bad: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, Event::BrainError { .. } | Event::Refused { .. }))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Task { state, .. } if state == "done"))
    );
    events
}

/// "scroll down" runs without a model. The brain sends a label only when it
/// changes, so a request like this can end without one.
#[test]
fn an_instant_request_ends_too() {
    let Some(b) = brain() else { return };
    let (mut d, _h) = open_driver(&b.url, "instant");
    for text in ["scroll down", "scroll down", "show me a dry run", "scroll up"] {
        request(&mut d, text);
    }
}

/// Two seconds of a tone. The scripted speech-to-text makes the word "search"
/// of whatever it hears.
#[test]
fn what_is_said_becomes_a_task_in_the_real_brain() {
    let token = freefall_client_core::owner::random_hex().unwrap();
    let Some(b) = brain_with_token(Some(&token)) else {
        return;
    };
    let cfg = ClientConfig {
        owner_token: Some(token),
        ..ClientConfig::new("freefall-test/0.1")
    };
    let (mut d, h) = open_driver_with(&b.url, "said", cfg);
    assert_eq!(d.speech(), &Speech::Here, "a scripted one sends nothing anywhere");
    for _ in 0..2 {
        let mut said = Recording::default();
        for n in 0..2 * voice::RATE {
            let at = n as f32 * 440.0 * std::f32::consts::TAU / voice::RATE as f32;
            said.push(&((at.sin() * 9000.0) as i16).to_le_bytes());
        }
        let command = driver::Command::Speech {
            what: Arc::new(said),
            to: Speech::Here,
        };
        let events = send(&mut d, command, "what was said");
        let titled = |e: &Event| matches!(e, Event::Task { title, .. } if title == "search");
        assert!(events.iter().any(titled), "{events:?}");
    }
    assert!(h.posted.borrow().is_empty(), "dry-run");
}

#[test]
fn one_session_takes_two_requests_from_the_real_brain() {
    let Some(b) = brain() else { return };
    let (mut d, h) = open_driver(&b.url, "two");
    one_request(&mut d);
    one_request(&mut d);
    assert!(*h.grabs.borrow() >= 2, "a frame for each");
    assert_eq!(*h.idles.borrow(), 2);
    assert!(h.posted.borrow().is_empty(), "dry-run");
}

/// The brain drops a client that does not read for about 40 s. An idle driver
/// that keeps stepping stays connected.
#[test]
#[ignore = "45 s: cargo test -p freefall-client-core --test brain_e2e -- --ignored"]
fn an_idle_session_outlives_the_brains_keepalive() {
    let Some(b) = brain() else { return };
    let (mut d, _h) = open_driver(&b.url, "idle");
    let until = Instant::now() + Duration::from_secs(45);
    while Instant::now() < until {
        let events = d.step(driver::MAX_STEP_GAP).unwrap();
        assert!(!events.iter().any(|e| matches!(e, Event::Closed(_))), "{events:?}");
    }
    one_request(&mut d);
}

/// The real gate asks before Return in an app; the answer decides whether the
/// key goes out.
#[test]
fn the_real_brain_asks_and_only_a_yes_presses_the_key() {
    let _turn = my_turn_to_act();
    let Some(b) = brain() else { return };
    for (answer, name) in [(Some(true), "yes"), (Some(false), "no"), (None, "silence")] {
        let mut cfg = ClientConfig::new("freefall-test/0.1");
        cfg.mode = Mode::Background;
        cfg.confirm = ConfirmPolicy::Ask;
        cfg.confirm_wait = Duration::from_secs(1);
        cfg.scope = CaptureScope::Private {
            display: 1,
            binding: freefall_client_core::runner::FAKE_TARGET,
            name: "FixtureApp".into(),
        };
        let (mut d, h) = open_driver_with(&b.url, name, cfg);
        let mut events = d.send(driver::Command::Ask("press return".into())).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut asked = 0;
        while events.last() != Some(&Event::Idle) {
            assert!(Instant::now() < deadline, "{name} did not end: {events:?}");
            let new = d.step(Duration::from_millis(100)).unwrap();
            for e in &new {
                if let Event::Confirm(confirm::Event::Asked { id, .. }) = e {
                    asked += 1;
                    if let Some(approve) = answer {
                        std::thread::sleep(confirm::SETTLE);
                        let id = id.clone();
                        events.extend(d.send(driver::Command::AnswerConfirm { id, approve }).unwrap());
                    }
                }
            }
            events.extend(new);
        }
        assert_eq!(asked, 1, "{name}: {events:?}");
        assert_eq!(
            !h.posted.borrow().is_empty(),
            answer == Some(true),
            "{name}: {events:?}"
        );
    }
}
