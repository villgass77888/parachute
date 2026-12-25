//! The bundled brain (public #1213).
//!
//! The MSI puts the client in `bin\` (on PATH) and the brain's Python one
//! folder up, in `brain\python\`. A client started by hand connected to a
//! brain nobody had started and stopped at "connection refused". Now, when
//! nothing listens at `--brain` and the bundled brain is there, the client
//! starts it, waits until it listens, and stops it when the run ends, as the
//! Linux AppImage's AppRun does. If the brain exits first, or never listens,
//! the error carries the brain's own output.
//!
//! OS-neutral: the tests stand a shell script in for the brain's Python.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use freefall_client_core::disclosure;
use freefall_client_core::owner::{self, Place};

use crate::secret::Secret;

/// How long a brain may take to listen. Its first start can be slow while
/// Windows scans the files; the Start menu entry waits as long.
pub const START_WAIT: Duration = Duration::from_secs(60);
/// The most brain output lines kept for an error (the last ones).
const KEEP_LINES: usize = 200;

/// The bundled brain's Python for the client at `exe`:
/// `<install>\bin\freefall-windows.exe` -> `<install>\brain\python\python.exe`.
/// None outside an install (a cargo build, a copied binary).
pub fn bundled_python(exe: &Path) -> Option<PathBuf> {
    let python = exe.parent()?.parent()?.join("brain").join("python").join("python.exe");
    python.is_file().then_some(python)
}

/// The brain command `freefall-brain.cmd` runs, on `addr`.
/// `token`: the owner token the brain proves to this client.
pub fn command(python: &Path, addr: SocketAddr, token: &str) -> Command {
    let mut cmd = Command::new(python);
    // -I: isolated, so user site-packages, PYTHONPATH and PYTHONUSERBASE
    // cannot load code into the brain (as freefall-brain.cmd).
    cmd.args(["-I", "-B", "-m", "freefall.cli", "serve", "--host"])
        .arg(addr.ip().to_string())
        .arg("--port")
        .arg(addr.port().to_string())
        // The brain keeps the shell's keys (the planner's key lives there),
        // but uses a hosted safety checker or speech-to-text only when the
        // user named one (config file, FREEFALL_DECIDER / _STT): a key
        // in the environment alone never sends anything to its company.
        .arg("--only-named-hosted")
        // The brain exits when its stdin closes: when this client exits,
        // even if it crashes, so no brain outlives the run.
        .env("FREEFALL_EXIT_WITH_APP", "1")
        // A brain given an owner token serves only the app holding it.
        // The brain reads it once and removes it from its environment.
        .env(owner::TOKEN_ENV, token);
    cmd
}

/// Key variables by the vendor that uses them, tried in order:
/// `DEFAULT_KEY_ENVS` in `src/freefall/config.py`. A test holds the two together.
pub const KEY_ENVS: [(&str, &[&str]); 12] = [
    ("openai", &["OPENAI_API_KEY"]),
    ("anthropic", &["ANTHROPIC_API_KEY", "CLAUDE_API_KEY"]),
    ("gemini", &["GEMINI_API_KEY", "GOOGLE_API_KEY"]),
    ("openrouter", &["OPENROUTER_API_KEY"]),
    ("deepseek", &["DEEPSEEK_API_KEY"]),
    ("vercel", &["AI_GATEWAY_API_KEY"]),
    ("openai-compatible", &["OPENAI_COMPATIBLE_API_KEY"]),
    ("ollama", &["OLLAMA_API_KEY"]),
    ("deepgram", &["DEEPGRAM_API_KEY"]),
    ("typesafe", &["TYPESAFE_API_KEY"]),
    ("dashscope", &["DASHSCOPE_API_KEY"]),
    ("dexter", &["FREEFALL_DEXTER_KEY"]),
];

/// The variables the key for `spec` may be in, the first one set wins. Empty:
/// it uses none (`_key_vendor` in `src/freefall/cli.py`). A server the user
/// runs may ask for a key, so its variable is here although it is optional.
pub fn key_names(spec: &str) -> &'static [&'static str] {
    let (vendor, rest) = spec.split_once(':').unwrap_or((spec, ""));
    let (vendor, rest) = (vendor.trim().to_ascii_lowercase(), rest.trim());
    let vendor = match vendor.as_str() {
        "structured" => return key_names(rest),
        "jev" | "typesafe" if rest.starts_with("openrouter:") => "openrouter",
        "jev" => "typesafe",
        "claude" => "anthropic",
        "google" | "gemini-decision" | "gemini-live" | "gemini-duplex" | "gemini-computer-use" => "gemini",
        "openai-decisions" | "decisions" | "openai-responses" | "openai-realtime" | "realtime" => "openai",
        "qwen" | "qwen-omni" => "dashscope",
        "lmstudio" | "vllm" => "openai-compatible",
        other => other,
    };
    KEY_ENVS
        .iter()
        .find(|(v, _)| *v == vendor)
        .map_or(&[], |(_, names)| names)
}

/// What the app hands to the brain it starts. Everything the brain can send
/// to is in here, so who receives data is read from here too
/// ([`Launch::recipients`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    /// The planner, `vendor:model`.
    pub planner: String,
    /// None: the check on this computer.
    pub decider: Option<String>,
    /// None: no speech.
    pub stt: Option<String>,
    /// Addresses of servers the user runs, by vendor. Any other vendor's
    /// address is ignored: the consent screen names those by company.
    pub base_urls: BTreeMap<String, String>,
    /// The saved keys. Only the ones in use are passed on.
    pub keys: BTreeMap<String, Secret>,
    pub folder: PathBuf,
}

impl Launch {
    fn specs(&self) -> impl Iterator<Item = &str> {
        [Some(&self.planner), self.decider.as_ref(), self.stt.as_ref()]
            .into_iter()
            .flatten()
            .map(String::as_str)
    }

    /// The address of a server the user runs, as this brain will read it.
    pub fn base_url(&self, vendor: &str) -> Option<String> {
        disclosure::self_hosted(vendor)?;
        self.base_urls.get(vendor).filter(|url| !url.trim().is_empty()).cloned()
    }

    /// The keys this brain gets: for each job the first saved one of its
    /// vendor's variables.
    pub fn keys_in_use(&self) -> BTreeMap<&str, &Secret> {
        self.specs()
            .filter_map(|spec| key_names(spec).iter().find_map(|name| self.keys.get_key_value(*name)))
            .map(|(name, key)| (name.as_str(), key))
            .collect()
    }

    /// Who receives the screen, text or speech, in the consent screen's words.
    pub fn recipients(&self) -> Vec<String> {
        let mut to = Vec::new();
        for name in self
            .specs()
            .filter_map(|s| disclosure::recipient(s, &|v| self.base_url(v)))
        {
            if !to.contains(&name) {
                to.push(name);
            }
        }
        to
    }

    /// A brain started with `other` would be the same brain.
    pub fn same_brain(&self, other: &Launch) -> bool {
        let urls = |l: &Launch| -> Vec<_> {
            l.base_urls
                .keys()
                .filter_map(|v| Some((v.clone(), l.base_url(v)?)))
                .collect()
        };
        self.specs().eq(other.specs())
            && self.decider == other.decider
            && self.folder == other.folder
            && urls(self) == urls(other)
            && self.keys_in_use() == other.keys_in_use()
    }

    /// The brain's config file: the app's own, so it reads no other one.
    pub fn config_file(&self) -> PathBuf {
        self.folder.join("config.toml")
    }

    /// Make the folder and the config file, which is empty.
    pub fn prepare(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.folder)
            .and_then(|()| std::fs::write(self.config_file(), ""))
            .map_err(|e| format!("cannot write the brain's folder {}: {e}", self.folder.display()))
    }
}

/// A variable of the app's own environment that its brain must not see: it
/// could name a server, a rule or a company the consent screen did not (D6, D10).
fn withheld(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("FREEFALL_")
        || upper.ends_with("_API_KEY")
        || KEY_ENVS.iter().any(|(_, names)| names.contains(&upper.as_str()))
}

/// The command for the brain the app starts. It inherits this process's
/// environment without anything [`withheld`]; keys go in its environment only.
pub fn command_with(python: &Path, addr: SocketAddr, token: &str, launch: &Launch) -> Command {
    command_from(std::env::vars_os().map(|(name, _)| name), python, addr, token, launch)
}

fn command_from(
    inherited: impl Iterator<Item = OsString>,
    python: &Path,
    addr: SocketAddr,
    token: &str,
    launch: &Launch,
) -> Command {
    let mut cmd = command(python, addr, token);
    // First, so that what is set below stays.
    for name in inherited.filter(|name| withheld(&name.to_string_lossy())) {
        cmd.env_remove(name);
    }
    cmd.env("FREEFALL_EXIT_WITH_APP", "1").env(owner::TOKEN_ENV, token);
    for vendor in launch.base_urls.keys() {
        if let Some(url) = launch.base_url(vendor) {
            cmd.env(disclosure::base_url_name(vendor), url.trim());
        }
    }
    let keys = launch.keys_in_use();
    let names: Vec<&str> = keys.keys().copied().collect();
    cmd.env("FREEFALL_APP_KEYS", names.join(","));
    for (name, key) in keys {
        cmd.env(name, key.expose());
    }
    // `--name=value`: a value that starts with a dash stays a value.
    cmd.arg(format!("--config={}", launch.config_file().display()));
    cmd.arg(format!("--app-provider={}", launch.planner));
    for (option, spec) in [("--decider", &launch.decider), ("--stt", &launch.stt)] {
        if let Some(spec) = spec {
            cmd.arg(format!("{option}={spec}"));
        }
    }
    cmd.current_dir(&launch.folder);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the app has no console, and none may flash up.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Whether something accepts connections at `addr`.
pub fn listening(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// A brain this client started. Dropping it stops the brain.
pub struct StartedBrain {
    child: Child,
    output: Arc<Mutex<Vec<String>>>,
    readers: Vec<JoinHandle<()>>,
}

/// Sees each line the brain prints and returns what may be kept of it.
pub type OnLine = Arc<dyn Fn(String) -> String + Send + Sync>;

impl StartedBrain {
    /// Start `cmd` and wait up to `wait` for it to listen at `addr`. The
    /// error says why it did not, with what the brain printed.
    pub fn start(cmd: Command, addr: SocketAddr, wait: Duration) -> Result<Self, String> {
        Self::start_watched(cmd, addr, wait, Arc::new(|line| line), &AtomicBool::new(false))
    }

    /// As [`StartedBrain::start`], with every line through `on_line`, and given
    /// up when `cancel` is set.
    pub fn start_watched(
        mut cmd: Command,
        addr: SocketAddr,
        wait: Duration,
        on_line: OnLine,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                format!(
                    "cannot start the bundled brain ({}): {e}",
                    cmd.get_program().to_string_lossy()
                )
            })?;
        let output = Arc::new(Mutex::new(Vec::new()));
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            readers.push(read_lines(out, output.clone(), on_line.clone()));
        }
        if let Some(err) = child.stderr.take() {
            readers.push(read_lines(err, output.clone(), on_line));
        }
        let mut brain = StartedBrain { child, output, readers };
        let start = Instant::now();
        loop {
            if let Ok(Some(status)) = brain.child.try_wait() {
                brain.stop();
                return Err(format!(
                    "the brain exited ({}) before it listened on {addr}.{}",
                    describe(status),
                    brain.printed()
                ));
            }
            if cancel.load(Ordering::Relaxed) {
                return Err("the brain was stopped while it started.".into());
            }
            if listening(addr) {
                return Ok(brain);
            }
            if start.elapsed() >= wait {
                brain.stop();
                return Err(format!(
                    "the brain did not listen on {addr} within {} s, so it was stopped.{}",
                    wait.as_secs(),
                    brain.printed()
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The brain's notes so far (missing keys, the checker it fell back to).
    pub fn notes(&self) -> Vec<String> {
        let lines = self.output.lock().unwrap_or_else(|e| e.into_inner());
        lines.iter().filter(|l| l.starts_with("note:")).cloned().collect()
    }

    /// When the brain has exited during the run: why, with its output.
    pub fn exited(&mut self) -> Option<String> {
        let status = self.child.try_wait().ok().flatten()?;
        self.stop();
        Some(format!(
            "the brain exited ({}) during the run.{}",
            describe(status),
            self.printed()
        ))
    }

    /// Stop the brain and collect the rest of its output. Safe to repeat.
    fn stop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
    }

    /// What the brain printed, one `brain:` line each, for an error.
    fn printed(&self) -> String {
        let lines = self.output.lock().unwrap_or_else(|e| e.into_inner());
        if lines.is_empty() {
            return " It printed nothing.".into();
        }
        let mut text = String::from(" Its output:");
        for line in lines.iter() {
            text.push_str("\nbrain: ");
            text.push_str(line);
        }
        text
    }
}

impl Drop for StartedBrain {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_lines(stream: impl Read + Send + 'static, output: Arc<Mutex<Vec<String>>>, on_line: OnLine) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            let line = on_line(String::from_utf8_lossy(&buf).trim_end().to_string());
            buf.clear();
            let mut lines = output.lock().unwrap_or_else(|e| e.into_inner());
            lines.push(line);
            if lines.len() > KEEP_LINES {
                lines.remove(0);
            }
        }
    })
}

fn describe(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "stopped by a signal".into(),
    }
}

/// The brain a real run talks to.
pub struct Ensured {
    /// The brain this run started; dropping it stops the brain.
    pub started: Option<StartedBrain>,
    /// Where to connect: the asked URL, or the next free port when another
    /// program holds the asked one.
    pub url: String,
    /// The token the brain must prove (None: a brain this run did not start).
    pub owner_token: Option<String>,
}

/// How long one probe of the brain port may take.
const PROBE_WAIT: Duration = Duration::from_secs(1);

/// Before a run. A launcher (the Start menu entry) that started a brain for
/// `url` gave its token in the environment: while something listens there,
/// that brain must prove it. Otherwise,
/// in an install, start the bundled brain with a fresh owner token when
/// nothing listens at `url`, or on the next free port when another program
/// (not a Freefall brain) holds it. A Freefall brain someone else runs is
/// used as it is, unverified. Outside an install nothing is started.
pub fn ensure(url: &str, exe: &Path, wait: Duration) -> Result<Ensured, String> {
    ensure_with(url, exe, wait, owner::from_env(url))
}

/// [`ensure`] with the launcher's token for `url` (None: no launcher).
pub fn ensure_with(url: &str, exe: &Path, wait: Duration, launcher: Option<String>) -> Result<Ensured, String> {
    let unverified = || Ensured {
        started: None,
        url: url.to_string(),
        owner_token: None,
    };
    let addr = freefall_client_core::transport::loopback_addr(url)?;
    // The launcher's brain, while it still listens. If it has gone (its
    // window was closed), start our own below with a fresh token, as when no
    // launcher was involved.
    if let Some(token) = launcher
        && listening(addr)
    {
        return Ok(Ensured {
            owner_token: Some(token),
            ..unverified()
        });
    }
    let Some(python) = bundled_python(exe) else {
        return Ok(unverified());
    };
    match owner::place(addr, &|a| owner::listener(a, PROBE_WAIT))? {
        Place::Use(_) => Ok(unverified()),
        Place::Start { addr, moved } => {
            if let Some(note) = moved {
                eprintln!("{note}");
            }
            eprintln!("Starting the bundled brain on {addr}. It stops when this run ends.");
            let token = owner::random_hex()?;
            let started = StartedBrain::start(command(&python, addr, &token), addr, wait)?;
            Ok(Ensured {
                started: Some(started),
                url: owner::url(addr),
                owner_token: Some(token),
            })
        }
    }
}

/// The hint added to "cannot reach the brain" when this client did not
/// start one (no bundled brain next to it, or a brain that stopped).
pub const START_HINT: &str = "Start the brain first: run freefall-brain.cmd in another terminal and leave it open, \
     or start Parachute from the Start menu. If you pass --brain with another port, give the brain the same port \
     (freefall-brain.cmd --port N).";

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn free_addr() -> SocketAddr {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
    }

    #[test]
    fn the_bundled_python_is_one_folder_above_bin() {
        let root = std::env::temp_dir().join(format!("freefall-brain-layout-{}", std::process::id()));
        let python = root.join("brain").join("python");
        std::fs::create_dir_all(&python).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let exe = root.join("bin").join("freefall-windows.exe");
        assert_eq!(bundled_python(&exe), None, "no python.exe yet");
        std::fs::write(python.join("python.exe"), b"").unwrap();
        assert_eq!(bundled_python(&exe), Some(python.join("python.exe")));
        assert_eq!(bundled_python(Path::new("freefall-windows.exe")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_command_is_freefall_brain_cmd_on_the_clients_port() {
        let addr: SocketAddr = "127.0.0.1:8799".parse().unwrap();
        let cmd = command(Path::new("python.exe"), addr, &"a".repeat(64));
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(
            args,
            [
                "-I",
                "-B",
                "-m",
                "freefall.cli",
                "serve",
                "--host",
                "127.0.0.1",
                "--port",
                "8799",
                "--only-named-hosted"
            ]
        );
        let envs: Vec<_> = cmd.get_envs().collect();
        assert!(envs.contains(&("FREEFALL_EXIT_WITH_APP".as_ref(), Some("1".as_ref()))));
        let token = "a".repeat(64);
        assert!(envs.contains(&("FREEFALL_OWNER_TOKEN".as_ref(), Some(token.as_ref()))));
    }

    fn launch(planner: &str) -> Launch {
        Launch {
            planner: planner.into(),
            decider: None,
            stt: None,
            base_urls: BTreeMap::new(),
            keys: BTreeMap::new(),
            folder: PathBuf::from("brain-folder"),
        }
    }

    fn made_up(word: &str) -> Secret {
        Secret::new([word, "made", "up"].join("-")).unwrap()
    }

    /// The arguments after the ones every brain gets, and the variables: None
    /// is one taken away.
    fn child(launch: &Launch, inherited: &[&str]) -> (Vec<String>, BTreeMap<String, Option<String>>) {
        let addr: SocketAddr = "127.0.0.1:8799".parse().unwrap();
        let names = inherited.iter().map(OsString::from);
        let cmd = command_from(names, Path::new("python.exe"), addr, "the-token", launch);
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let plain: Vec<_> = command(Path::new("python.exe"), addr, "the-token")
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args[..plain.len()],
            plain,
            "the loopback host and --only-named-hosted among them"
        );
        assert_eq!(cmd.get_current_dir(), Some(Path::new("brain-folder")));
        let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
        (
            args[plain.len()..].to_vec(),
            cmd.get_envs().map(|(k, v)| (text(k), v.map(text))).collect(),
        )
    }

    fn config() -> String {
        format!("--config={}", Path::new("brain-folder").join("config.toml").display())
    }

    #[test]
    fn the_apps_brain_gets_its_own_settings_and_only_the_keys_in_use() {
        let mut l = launch("anthropic:a-model");
        for name in [
            "ANTHROPIC_API_KEY",
            "CLAUDE_API_KEY",
            "OPENAI_API_KEY",
            "GEMINI_API_KEY",
        ] {
            l.keys.insert(name.into(), made_up(name));
        }
        let (args, env) = child(&l, &[]);
        assert_eq!(args, [config(), "--app-provider=anthropic:a-model".into()]);
        let some = |s: &str| Some(s.to_string());
        let mut want: BTreeMap<String, Option<String>> = [
            ("FREEFALL_EXIT_WITH_APP".to_string(), some("1")),
            ("FREEFALL_OWNER_TOKEN".to_string(), some("the-token")),
            ("FREEFALL_APP_KEYS".to_string(), some("ANTHROPIC_API_KEY")),
            ("ANTHROPIC_API_KEY".to_string(), some("ANTHROPIC_API_KEY-made-up")),
        ]
        .into();
        assert_eq!(env, want, "the other saved keys stay where they are");

        l.decider = Some("openai:a-check".into());
        l.stt = Some("gemini:a-voice".into());
        let (args, env) = child(&l, &[]);
        assert_eq!(args[2..], ["--decider=openai:a-check", "--stt=gemini:a-voice"]);
        assert!(
            !args.iter().any(|a| a.contains("made-up") || a.contains("the-token")),
            "{args:?}"
        );
        want.insert("OPENAI_API_KEY".into(), some("OPENAI_API_KEY-made-up"));
        want.insert("GEMINI_API_KEY".into(), some("GEMINI_API_KEY-made-up"));
        want.insert(
            "FREEFALL_APP_KEYS".into(),
            some("ANTHROPIC_API_KEY,GEMINI_API_KEY,OPENAI_API_KEY"),
        );
        assert_eq!(env, want);
    }

    #[test]
    fn nothing_the_shell_set_reaches_the_apps_brain() {
        let shell = [
            "PATH",
            "FREEFALL_OLLAMA_BASE_URL",
            "FREEFALL_POINTER",
            "FREEFALL_CONFIRMATIONS",
            "Freefall_Decider",
            "FREEFALL_ALLOW_CLEARTEXT_BASE_URL",
            "openai_api_key",
            "SOME_OTHER_API_KEY",
            "FREEFALL_OWNER_TOKEN",
        ];
        let (_, env) = child(&launch("fake:demo"), &shell);
        for name in &shell[1..8] {
            // Windows compares names without case, so it keeps one spelling.
            let gone = env.iter().find(|(k, _)| k.eq_ignore_ascii_case(name));
            assert_eq!(gone.map(|(_, v)| v), Some(&None), "{name}");
        }
        assert!(!env.contains_key("PATH"), "left as it is");
        assert_eq!(
            env["FREEFALL_OWNER_TOKEN"].as_deref(),
            Some("the-token"),
            "ours, not theirs"
        );
        assert_eq!(env["FREEFALL_APP_KEYS"].as_deref(), Some(""));

        // A key saved in the app wins over one the shell has.
        let mut l = launch("openai:a-model");
        l.keys.insert("OPENAI_API_KEY".into(), made_up("saved"));
        let (_, env) = child(&l, &["OPENAI_API_KEY"]);
        assert_eq!(env["OPENAI_API_KEY"].as_deref(), Some("saved-made-up"));
    }

    #[test]
    fn a_servers_address_reaches_the_brain_and_the_consent_screen_alike() {
        let mut l = launch("ollama:a-model");
        assert_eq!(l.recipients(), Vec::<String>::new());
        l.base_urls.insert("ollama".into(), "https://box.example/v1".into());
        // A hosted company's address cannot be moved behind its name.
        l.base_urls.insert("openai".into(), "https://elsewhere.example".into());
        l.decider = Some("openai:a-check".into());
        let (_, env) = child(&l, &[]);
        assert_eq!(
            env["FREEFALL_OLLAMA_BASE_URL"].as_deref(),
            Some("https://box.example/v1")
        );
        assert!(!env.contains_key("FREEFALL_OPENAI_BASE_URL"));
        assert_eq!(l.recipients(), ["the Ollama server at box.example", "OpenAI"]);
        l.base_urls
            .insert("openai-compatible".into(), "http://127.0.0.1:9/v1".into());
        assert!(child(&l, &[]).1.contains_key("FREEFALL_OPENAI_COMPATIBLE_BASE_URL"));
    }

    #[test]
    fn a_change_the_brain_would_not_see_is_no_change() {
        let mut l = launch("anthropic:a-model");
        l.keys.insert("ANTHROPIC_API_KEY".into(), made_up("one"));
        let changed = |change: &dyn Fn(&mut Launch)| {
            let mut other = l.clone();
            change(&mut other);
            !l.same_brain(&other)
        };
        assert!(!changed(&|_| ()));
        assert!(!changed(&|o| drop(
            o.keys.insert("OPENAI_API_KEY".into(), made_up("two"))
        )));
        assert!(!changed(&|o| drop(
            o.base_urls.insert("openai".into(), "https://x.example".into())
        )));
        assert!(changed(&|o| drop(
            o.keys.insert("ANTHROPIC_API_KEY".into(), made_up("two"))
        )));
        assert!(changed(&|o| o.keys.clear()));
        assert!(changed(&|o| o.planner = "anthropic:another".into()));
        assert!(changed(&|o| o.decider = Some("ollama:a".into())));
        assert!(changed(&|o| o.stt = Some("whisper-local".into())));
        assert!(changed(&|o| drop(
            o.base_urls.insert("ollama".into(), "http://127.0.0.1:1".into())
        )));
        let (mut a, mut b) = (l.clone(), l.clone());
        a.decider = Some("ollama:a".into());
        b.stt = Some("ollama:a".into());
        assert!(!a.same_brain(&b), "the same model in another job");
    }

    #[test]
    fn the_key_tables_are_the_brains_own() {
        let config = include_str!("../../../src/freefall/config.py");
        let start = config.find("DEFAULT_KEY_ENVS: ").unwrap();
        let block = &config[start..start + config[start..].find("\n}").unwrap()];
        let table: Vec<Vec<&str>> = block
            .lines()
            .filter(|line| line.trim_start().starts_with('"'))
            .map(|line| line.split('"').skip(1).step_by(2).collect())
            .collect();
        let ours: Vec<Vec<&str>> = KEY_ENVS
            .iter()
            .map(|(vendor, names)| [&[*vendor], *names].concat())
            .collect();
        assert_eq!(table, ours);

        // `_key_vendor`: each alias there leads to the same variables here.
        let cli = include_str!("../../../src/freefall/cli.py");
        let start = cli.find("def _key_vendor").unwrap();
        let body = &cli[start..start + cli[start..].find("}.get(vendor, vendor)").unwrap()];
        let aliases: Vec<Vec<&str>> = body[body.rfind("return {").unwrap()..]
            .lines()
            .filter(|line| line.contains("\": \""))
            .map(|line| line.split('"').skip(1).step_by(2).collect())
            .collect();
        assert!(aliases.len() > 10, "{aliases:?}");
        for alias in aliases {
            assert!(!key_names(alias[1]).is_empty(), "{alias:?}");
            assert_eq!(key_names(&format!("{}:m", alias[0])), key_names(alias[1]), "{alias:?}");
        }
        assert_eq!(key_names("jev:openrouter:a/b"), ["OPENROUTER_API_KEY"]);
        assert_eq!(
            key_names("structured: Claude:m"),
            ["ANTHROPIC_API_KEY", "CLAUDE_API_KEY"]
        );
        assert_eq!(key_names("lmstudio:m"), ["OPENAI_COMPATIBLE_API_KEY"]);
        for free in ["local", "off", "fake:demo", "whisper-local", "chatgpt:default", ""] {
            assert!(key_names(free).is_empty(), "{free}");
        }
    }

    #[test]
    fn nothing_starts_outside_an_install_or_when_a_brain_listens() {
        let exe = Path::new("freefall-windows.exe");
        let addr = free_addr();
        assert!(
            ensure(&format!("ws://{addr}/v1/session"), exe, START_WAIT)
                .unwrap()
                .started
                .is_none()
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/v1/session", listener.local_addr().unwrap());
        let ensured = ensure(&url, exe, START_WAIT).unwrap();
        assert!(ensured.started.is_none() && ensured.owner_token.is_none());
        assert_eq!(ensured.url, url);
        assert!(ensure("ws://example.com:8765/v1/session", exe, START_WAIT).is_err());
    }

    #[test]
    fn a_launcher_token_is_used_only_while_its_brain_listens() {
        let exe = Path::new("freefall-windows.exe");
        let token = Some("a".repeat(64));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/v1/session", listener.local_addr().unwrap());
        let ensured = ensure_with(&url, exe, START_WAIT, token.clone()).unwrap();
        assert_eq!(ensured.owner_token, token, "the launcher's brain proves its token");
        // The launcher's brain has gone: the token is not offered to whatever
        // comes next; the run goes on as if no launcher were involved (here
        // outside an install, so nothing starts and nothing is verified).
        // (Port 1: nothing listens there, and no other test can take it.)
        let gone = "ws://127.0.0.1:1/v1/session";
        let ensured = ensure_with(gone, exe, START_WAIT, token).unwrap();
        assert!(ensured.started.is_none() && ensured.owner_token.is_none());
    }

    #[test]
    fn a_missing_brain_program_says_so() {
        let err = StartedBrain::start(Command::new("freefall-no-such-python"), free_addr(), START_WAIT)
            .err()
            .unwrap();
        assert!(
            err.starts_with("cannot start the bundled brain (freefall-no-such-python):"),
            "{err}"
        );
    }

    #[cfg(unix)]
    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        cmd
    }

    #[cfg(unix)]
    #[test]
    fn a_brain_that_exits_at_once_reports_its_own_output() {
        let cmd = sh("echo 'brain python: test'; echo 'ModuleNotFoundError: No module named freefall' >&2; exit 3");
        let addr = free_addr();
        let err = StartedBrain::start(cmd, addr, START_WAIT).err().unwrap();
        assert!(
            err.starts_with(&format!("the brain exited (exit code 3) before it listened on {addr}.")),
            "{err}"
        );
        assert!(
            err.contains("\nbrain: ModuleNotFoundError: No module named freefall"),
            "{err}"
        );
        assert!(err.contains("\nbrain: brain python: test"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_silent_brain_that_never_listens_is_stopped() {
        let start = Instant::now();
        let err = StartedBrain::start(sh("exec sleep 30"), free_addr(), Duration::from_millis(500))
            .err()
            .unwrap();
        assert!(err.contains("did not listen"), "{err}");
        assert!(err.ends_with("It printed nothing."), "{err}");
        assert!(start.elapsed() < Duration::from_secs(10), "stopped, not waited out");
    }

    #[cfg(unix)]
    #[test]
    fn a_listening_brain_is_used_and_stopped_on_drop() {
        // A stand-in brain that prints a note and then listens until killed.
        let addr = free_addr();
        let script = format!(
            "echo 'note: model x needs KEY, which is not set'; \
             exec python3 -c 'import socket, time; s = socket.socket(); \
             s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind((\"127.0.0.1\", {})); s.listen(); time.sleep(60)'",
            addr.port()
        );
        let mut brain = StartedBrain::start(sh(&script), addr, Duration::from_secs(20)).unwrap();
        assert_eq!(brain.notes(), ["note: model x needs KEY, which is not set"]);
        assert!(brain.exited().is_none(), "still running");
        drop(brain);
        assert!(!listening(addr), "the brain stopped with the run");
    }

    #[cfg(unix)]
    #[test]
    fn a_brain_that_dies_during_the_run_says_why() {
        let addr = free_addr();
        let script = format!(
            "exec python3 -c 'import socket, sys, time; s = socket.socket(); \
             s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind((\"127.0.0.1\", {})); s.listen(); \
             time.sleep(1); print(\"error: boom\", file=sys.stderr); sys.exit(4)'",
            addr.port()
        );
        let mut brain = StartedBrain::start(sh(&script), addr, Duration::from_secs(20)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let why = loop {
            if let Some(why) = brain.exited() {
                break why;
            }
            assert!(Instant::now() < deadline, "the stand-in brain should exit");
            std::thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(
            why,
            "the brain exited (exit code 4) during the run. Its output:\nbrain: error: boom"
        );
    }
}
