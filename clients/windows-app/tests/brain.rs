//! The supervisor with the real Python brain: it starts, proves its token,
//! reports the companies the app names, and goes away. No model is called.
//!
//! Runs when FREEFALL_PYTHON points at a Python with the brain installed;
//! skipped otherwise. The last test looks at the desktop, so it also needs
//! FREEFALL_WINDOWS_E2E=1.

use std::collections::BTreeMap;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use freefall_client_core::transport::WsTransport;
use freefall_client_core::{Client, ClientConfig, disclosure, fakes};
use freefall_windows::brain::{Launch, listening};
use freefall_windows_app::brain_log::Log;
use freefall_windows_app::consent::{self, Cleared, Consent};
use freefall_windows_app::secrets::Secret;
use freefall_windows_app::supervisor::{Event, Ready, RealHost, Status, Supervisor};

/// A folder of its own for one test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let at = std::env::temp_dir().join(format!("parachute-brain-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        Folder(at)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn python() -> Option<PathBuf> {
    let python = std::env::var_os("FREEFALL_PYTHON").map(PathBuf::from);
    if python.is_none() {
        eprintln!("skipped: set FREEFALL_PYTHON to a Python with the brain installed");
    }
    python
}

/// One test at a time: Windows hands out ports in a row, so the port after one
/// test's brain, which another test takes, may be this test's own.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn free_addr() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
}

fn supervisor(python: PathBuf, asked: SocketAddr, folder: &Folder) -> (Supervisor, Receiver<Status>) {
    let host = RealHost {
        python: Some(python),
        asked,
        log: Arc::new(Mutex::new(Log::new(folder.0.join("logs")))),
    };
    let (tell, heard) = channel();
    let s = Supervisor::spawn(host, move |status| {
        let _ = tell.send(status);
    });
    (s, heard)
}

fn launch(planner: &str, folder: &Folder) -> Launch {
    Launch {
        planner: planner.into(),
        decider: None,
        stt: None,
        base_urls: BTreeMap::new(),
        keys: BTreeMap::new(),
        folder: folder.0.join("brain"),
    }
}

/// The user accepted everyone in it.
fn cleared(launch: Launch, folder: &Folder) -> Cleared {
    let consent = Consent::new(consent::path(&folder.0));
    consent.record(&launch.recipients()).unwrap();
    consent.clear(launch).unwrap()
}

fn ready(heard: &Receiver<Status>) -> Ready {
    loop {
        match heard.recv_timeout(Duration::from_secs(90)).unwrap() {
            Status::Ready(ready) => return ready,
            Status::Problem(why) => panic!("{why}"),
            Status::Off | Status::Starting | Status::For(_) => {}
        }
    }
}

fn addr(ready: &Ready) -> SocketAddr {
    let rest = ready.url.strip_prefix("ws://").unwrap();
    rest.split('/').next().unwrap().parse().unwrap()
}

/// Open a session that needs the owner's proof; who the brain says receives data.
fn recipients(ready: &Ready, launch: &Launch) -> Vec<String> {
    let mut cfg = ClientConfig::new(freefall_windows::CLIENT_NAME);
    cfg.owner_token = Some(ready.owner_token.as_ref().unwrap().expose().to_string());
    let transport = WsTransport::connect(&ready.url, Duration::from_secs(5)).unwrap();
    let mut client = Client::new(cfg, transport, fakes::backends(None).0);
    let created = client.start(Duration::from_secs(10)).unwrap();
    disclosure::recipients(&created, &|vendor| launch.base_url(vendor))
}

#[test]
fn the_brain_reports_the_companies_the_app_names() {
    let Some(python) = python() else { return };
    let _alone = alone();
    let folder = Folder::new("recipients");
    let key = |word: &str| Secret::new([word, "made", "up"].join("-")).unwrap();
    let (s, heard) = supervisor(python, free_addr(), &folder);

    let demo = launch("fake:demo", &folder);
    let mut hosted = launch("anthropic:a-model", &folder);
    hosted.decider = Some("openai:a-check".into());
    hosted.keys.insert("ANTHROPIC_API_KEY".into(), key("planner"));
    hosted.keys.insert("OPENAI_API_KEY".into(), key("check"));
    let mut own_server = launch("ollama:a-model", &folder);
    own_server
        .base_urls
        .insert("ollama".into(), "https://box.example/v1".into());

    let mut before: Option<Ready> = None;
    for (launch, want) in [
        (demo, vec![]),
        (hosted, vec!["Anthropic", "OpenAI"]),
        (own_server, vec!["the Ollama server at box.example"]),
    ] {
        s.send(Event::Want(cleared(launch.clone(), &folder)));
        let now = ready(&heard);
        assert_eq!(launch.recipients(), want);
        assert_eq!(recipients(&now, &launch), want, "{}", launch.planner);
        if let Some(before) = before.replace(now.clone()) {
            assert_ne!(before.owner_token, now.owner_token, "a fresh token for each start");
        }
    }

    let last = before.unwrap();
    assert!(s.quit(Duration::from_secs(10)));
    assert!(!listening(addr(&last)), "it went with the app");
    let log = std::fs::read_to_string(folder.0.join("logs").join("brain.log")).unwrap();
    assert_eq!(log.matches("brain listening on").count(), 3, "{log}");
    for secret in [key("planner"), key("check"), last.owner_token.unwrap()] {
        assert!(!log.contains(secret.expose()));
    }
}

#[test]
fn a_brain_the_app_did_not_start_is_left_alone() {
    let Some(python) = python() else { return };
    let _alone = alone();
    let folder = Folder::new("theirs");
    // Any port with a free one after it.
    let asked = free_addr();
    let (theirs, heard_theirs) = supervisor(python.clone(), asked, &folder);
    theirs.send(Event::Want(cleared(launch("fake:demo", &folder), &folder)));
    assert_eq!(addr(&ready(&heard_theirs)), asked);

    let (ours, heard) = supervisor(python, asked, &folder);
    ours.send(Event::Want(cleared(launch("fake:demo", &folder), &folder)));
    let found = ready(&heard);
    assert_ne!(addr(&found), asked);
    assert!(found.notes[0].contains("did not start"), "{:?}", found.notes);
    assert_eq!(recipients(&found, &launch("fake:demo", &folder)), Vec::<String>::new());
    assert!(ours.quit(Duration::from_secs(10)));
    assert!(listening(asked), "theirs still runs");
    assert!(theirs.quit(Duration::from_secs(10)));
}

/// A program without a console starts the brain: no console window may show.
#[cfg(windows)]
#[test]
fn no_console_window_flashes_up() {
    use std::collections::BTreeSet;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Console::FreeConsole;
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, IsWindowVisible};
    use windows::core::BOOL;

    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        return;
    }
    let Some(python) = python() else { return };

    extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
        let mut class = [0; 64];
        // SAFETY: EnumWindows passes on the set below, which outlives the call.
        unsafe {
            let n = GetClassNameW(hwnd, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            if ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"].contains(&class.as_str())
                && IsWindowVisible(hwnd).as_bool()
            {
                (*(list.0 as *mut BTreeSet<isize>)).insert(hwnd.0 as isize);
            }
        }
        true.into()
    }
    fn consoles() -> BTreeSet<isize> {
        let mut set = BTreeSet::new();
        // SAFETY: `add` only touches the set.
        let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut set as *mut _ as isize)) };
        set
    }
    /// Whether a console that was not there before shows up while `f` runs.
    fn flashes(f: impl FnOnce()) -> bool {
        let before = consoles();
        let done = Arc::new(AtomicBool::new(false));
        let ended = done.clone();
        let looking = std::thread::spawn(move || {
            let mut seen = false;
            while !ended.load(Ordering::Relaxed) {
                seen |= !consoles().is_subset(&before);
                std::thread::sleep(Duration::from_millis(5));
            }
            seen
        });
        f();
        done.store(true, Ordering::Relaxed);
        looking.join().unwrap()
    }

    // As the app: with a console, a child would only use this one.
    // SAFETY: gives up this process's console, if it has one.
    let _ = unsafe { FreeConsole() };
    let folder = Folder::new("console");
    let (s, heard) = supervisor(python.clone(), free_addr(), &folder);
    let demo = cleared(launch("fake:demo", &folder), &folder);
    let seen = flashes(|| {
        s.send(Event::Want(demo));
        ready(&heard);
    });
    assert!(s.quit(Duration::from_secs(10)));
    let control = flashes(|| {
        let mut plain = Command::new(&python)
            .args(["-c", "import time; time.sleep(1.5)"])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        plain.wait().unwrap();
    });
    println!("a console showed: the brain {seen}, a plain start {control}");
    assert!(control, "the look finds a console when there is one");
    assert!(!seen);
}
