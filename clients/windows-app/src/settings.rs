//! The app's settings: `%APPDATA%\Parachute\settings.json`. Never a key. The
//! yes to the microphone counts only with its seal ([`crate::voice`]).
//!
//! A file that cannot be read, or that another version wrote, gives the
//! defaults. So does each single value that makes no sense. The defaults that
//! keep the user safe are those of the Mac app
//! (`app/Sources/FreefallApp/AppState.swift`).

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use freefall_client_core::disclosure::{self, Goes, Speech};
use freefall_client_core::protocol::Mode;
use serde_json::{Value, json};

use crate::hotkey::{DEFAULT_OPEN, DEFAULT_TALK, Hotkey, SPARE_TALK};
use crate::remember::Remember;
use crate::secrets::SecretStore;
use crate::session;
use crate::theme::Theme;
use crate::voice::Voice;

const VERSION: u64 = 1;
/// How many apps the picker remembers.
pub const RECENT_APPS: usize = 8;
/// The confirmation's countdown, in seconds.
pub const CONFIRM_WAIT_S: std::ops::RangeInclusive<u64> = 1..=10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    Screen,
    /// Only `Settings::private_app`.
    App,
}

/// Which screen is shared when a full screen is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Display {
    /// The one the user works on.
    Auto,
    /// The one with this device path, while it is connected.
    Path(String),
}

/// Dark or light windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Dark,
    Light,
    /// As Windows shows its apps.
    System,
}

impl Look {
    fn name(self) -> &'static str {
        match self {
            Look::Dark => "dark",
            Look::Light => "light",
            Look::System => "system",
        }
    }

    fn parse(name: &str) -> Option<Look> {
        [Look::Dark, Look::Light, Look::System]
            .into_iter()
            .find(|l| l.name() == name)
    }

    /// `light`: Windows shows its apps light.
    pub fn theme(self, light: bool) -> Theme {
        match self {
            Look::Light => Theme::Light,
            Look::System if light => Theme::Light,
            Look::Dark | Look::System => Theme::Dark,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub capture: Capture,
    /// An executable's name, as `--private` takes it.
    pub private_app: Option<String>,
    /// Newest first.
    pub recent_private_apps: Vec<String>,
    pub display: Display,
    /// The planner, `vendor:model`.
    pub provider: Option<String>,
    pub decider: String,
    pub voice: Voice,
    pub memory: Remember,
    /// Vendor to address.
    pub base_urls: BTreeMap<String, String>,
    pub hide_password_managers: bool,
    pub confirm_risky: bool,
    pub confirm_wait_s: u64,
    pub drive_consent: bool,
    /// Drive may use the whole shared screen too, not one app only. Never
    /// without `drive_consent`.
    pub drive_screen_consent: bool,
    pub hotkey_open: Hotkey,
    pub hotkey_stop: Option<Hotkey>,
    /// Held while the user talks.
    pub hotkey_talk: Hotkey,
    pub auto_start_brain: bool,
    pub launch_at_login: bool,
    pub draw: bool,
    pub look: Look,
    /// Light crosses a window when something changes (`crate::wave`).
    pub wave: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::DryRun,
            capture: Capture::Screen,
            private_app: None,
            recent_private_apps: Vec::new(),
            display: Display::Auto,
            provider: None,
            decider: "local".into(),
            voice: Voice::default(),
            memory: Remember::default(),
            base_urls: BTreeMap::new(),
            hide_password_managers: true,
            confirm_risky: true,
            confirm_wait_s: 3,
            drive_consent: false,
            drive_screen_consent: false,
            hotkey_open: DEFAULT_OPEN,
            hotkey_stop: None,
            hotkey_talk: DEFAULT_TALK,
            auto_start_brain: true,
            launch_at_login: false,
            draw: true,
            look: Look::default(),
            wave: true,
        }
    }
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

impl Settings {
    /// Where the user's voice goes. None: the microphone stays closed.
    pub fn speech(&self) -> Option<Speech> {
        self.voice.goes_to(&|vendor| self.base_urls.get(vendor).cloned())
    }

    /// Who the model is from that plans the steps. `Off`: none is picked.
    pub fn planner(&self) -> Goes {
        let address = |vendor: &str| self.base_urls.get(vendor).cloned();
        let provider = self.provider.as_deref().unwrap_or_default();
        disclosure::planner_to(provider, &address)
    }

    /// Where a part of the user's memory goes. None: none is sent. A brain
    /// that the user started cannot prove itself, so it gets none.
    pub fn memory_to(&self) -> Option<Goes> {
        let address = |vendor: &str| self.base_urls.get(vendor).cloned();
        let to = self.memory.goes_to(self.provider.as_deref(), &address);
        to.filter(|_| self.auto_start_brain)
    }

    /// None when the file is no settings file of this version. The second value
    /// is what the user should know. An older file's `stt` is no yes to the
    /// microphone, so it is not read.
    fn from_json(file: &str, keys: &dyn SecretStore) -> Option<(Settings, Option<String>)> {
        let v: Value = serde_json::from_str(file).ok()?;
        if v["version"].as_u64() != Some(VERSION) {
            return None;
        }
        let d = Settings::default();
        let yes = |name: &str, default: bool| v[name].as_bool().unwrap_or(default);
        let (voice, no_voice) = Voice::from_json(&v["voice"], keys);
        let (memory, no_memory) = Remember::from_json(&v["memory"], keys);
        let changed = match (no_voice, no_memory) {
            (Some(one), Some(other)) => Some(format!("{one} {other}")),
            (one, other) => one.or(other),
        };
        let mut s = Settings {
            mode: serde_json::from_value(v["mode"].clone()).unwrap_or(d.mode),
            capture: match v["capture"].as_str() {
                Some("app") => Capture::App,
                _ => Capture::Screen,
            },
            private_app: text(&v["private_app"]),
            recent_private_apps: v["recent_private_apps"]
                .as_array()
                .map(|apps| apps.iter().filter_map(text).take(RECENT_APPS).collect())
                .unwrap_or_default(),
            display: match text(&v["display"]) {
                Some(path) if path != "auto" => Display::Path(path),
                _ => Display::Auto,
            },
            provider: text(&v["provider"]),
            decider: text(&v["decider"]).unwrap_or(d.decider),
            voice,
            memory,
            base_urls: v["base_urls"]
                .as_object()
                .map(|urls| urls.iter().filter_map(|(k, v)| Some((k.clone(), text(v)?))).collect())
                .unwrap_or_default(),
            hide_password_managers: yes("hide_password_managers", d.hide_password_managers),
            confirm_risky: yes("confirm_risky", d.confirm_risky),
            confirm_wait_s: match v["confirm_wait_s"].as_i64() {
                Some(n) => n.clamp(*CONFIRM_WAIT_S.start() as i64, *CONFIRM_WAIT_S.end() as i64) as u64,
                None => d.confirm_wait_s,
            },
            drive_consent: yes("drive_consent", d.drive_consent),
            drive_screen_consent: yes("drive_screen_consent", d.drive_screen_consent),
            hotkey_open: v["hotkey_open"]
                .as_str()
                .and_then(|k| Hotkey::parse(k).ok())
                .unwrap_or(d.hotkey_open),
            hotkey_stop: v["hotkey_stop"].as_str().and_then(|k| Hotkey::parse(k).ok()),
            hotkey_talk: v["hotkey_talk"]
                .as_str()
                .and_then(|k| Hotkey::parse(k).ok())
                .unwrap_or(d.hotkey_talk),
            auto_start_brain: yes("auto_start_brain", d.auto_start_brain),
            launch_at_login: yes("launch_at_login", d.launch_at_login),
            draw: yes("draw", d.draw),
            look: v["look"].as_str().and_then(Look::parse).unwrap_or(d.look),
            wave: yes("wave", d.wave),
        };
        // `capture` "app" stays as it is without a `private_app`: whoever opens a
        // session asks for one then, and never shares the whole screen instead.
        if s.hotkey_stop == Some(s.hotkey_open) {
            s.hotkey_stop = None;
        }
        // The talk keys give way: the others open Casper and stop it.
        if s.hotkey_talk == s.hotkey_open || s.hotkey_stop == Some(s.hotkey_talk) {
            s.hotkey_talk = [DEFAULT_TALK, DEFAULT_OPEN, SPARE_TALK]
                .into_iter()
                .find(|k| *k != s.hotkey_open && s.hotkey_stop != Some(*k))
                .unwrap_or(SPARE_TALK);
        }
        s.drive_screen_consent &= s.drive_consent;
        if s.mode == Mode::Drive && !s.drive_consent {
            s.mode = d.mode;
        }
        Some((s, changed))
    }

    fn to_json(&self, keys: &dyn SecretStore) -> Result<String, String> {
        let v = json!({
            "version": VERSION,
            "mode": self.mode,
            "capture": match self.capture { Capture::Screen => "screen", Capture::App => "app" },
            "private_app": self.private_app,
            "recent_private_apps": self.recent_private_apps,
            "display": match &self.display { Display::Auto => "auto", Display::Path(path) => path },
            "provider": self.provider,
            "decider": self.decider,
            "voice": self.voice.to_json(keys)?,
            "memory": self.memory.to_json(keys)?,
            "base_urls": self.base_urls,
            "hide_password_managers": self.hide_password_managers,
            "confirm_risky": self.confirm_risky,
            "confirm_wait_s": self.confirm_wait_s,
            "drive_consent": self.drive_consent,
            "drive_screen_consent": self.drive_screen_consent,
            "hotkey_open": self.hotkey_open.to_string(),
            "hotkey_stop": self.hotkey_stop.map(|k| k.to_string()),
            "hotkey_talk": self.hotkey_talk.to_string(),
            "auto_start_brain": self.auto_start_brain,
            "launch_at_login": self.launch_at_login,
            "draw": self.draw,
            "look": self.look.name(),
            "wave": self.wave,
        });
        Ok(format!("{v:#}\n"))
    }

    /// Put `app` first in the picker's list.
    pub fn remember_app(&mut self, app: &str) {
        self.recent_private_apps.retain(|a| !a.eq_ignore_ascii_case(app));
        self.recent_private_apps.insert(0, app.to_string());
        self.recent_private_apps.truncate(RECENT_APPS);
    }
}

fn asks_for_drive(file: &str) -> bool {
    serde_json::from_str::<Value>(file).is_ok_and(|v| v["mode"] == json!(Mode::Drive))
}

/// The settings file and what is in it.
pub struct Store {
    path: PathBuf,
    /// Where the key of the seal is.
    keys: Box<dyn SecretStore>,
    /// There is a file this version cannot read: it is kept, not overwritten.
    foreign: bool,
}

impl Store {
    /// Never fails: at worst these are the defaults, and the second value
    /// says why.
    pub fn open(path: PathBuf, keys: Box<dyn SecretStore>) -> (Store, Settings, Option<String>) {
        let mut foreign = true;
        let (settings, problem) = match fs::read_to_string(&path) {
            Ok(file) => match Settings::from_json(&file, &*keys) {
                Some((s, changed)) => {
                    foreign = false;
                    let lost = s.mode != Mode::Drive && asks_for_drive(&file);
                    let why = session::no_drive(&s).filter(|_| lost);
                    (s, why.map(session::dry_run_instead).or(changed))
                }
                None => (
                    Settings::default(),
                    Some("The settings file could not be read, so the defaults are used.".to_string()),
                ),
            },
            Err(e) if e.kind() == ErrorKind::NotFound => {
                foreign = false;
                (Settings::default(), None)
            }
            Err(e) => (
                Settings::default(),
                Some(format!(
                    "The settings file could not be read ({}), so the defaults are used.",
                    e.kind()
                )),
            ),
        };
        (Store { path, keys, foreign }, settings, problem)
    }

    /// The whole file or none of it: written next to the old one, then renamed.
    pub fn save(&mut self, settings: &Settings) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("the settings were not saved: {}", e.kind());
        let text = settings.to_json(&*self.keys)?;
        let folder = self.path.parent().ok_or("the settings have no folder")?;
        fs::create_dir_all(folder).map_err(fail)?;
        if self.foreign {
            fs::rename(&self.path, self.path.with_extension("old.json")).map_err(fail)?;
            self.foreign = false;
        }
        let next = self.path.with_extension("tmp");
        let mut file = fs::File::create(&next).map_err(fail)?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(fail)?;
        drop(file);
        fs::rename(&next, &self.path).map_err(fail)
    }
}

/// Where the settings file is, below the user's `%APPDATA%`.
pub fn path(app_data: &Path) -> PathBuf {
    app_data.join(crate::FOLDER).join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Fake;
    use std::rc::Rc;

    /// With a key store that stays the same for a whole test.
    fn open_with(path: PathBuf, keys: &Rc<Fake>) -> (Store, Settings, Option<String>) {
        Store::open(path, Box::new(keys.clone()))
    }

    fn open(path: PathBuf) -> (Store, Settings, Option<String>) {
        open_with(path, &Rc::default())
    }

    fn read(file: &str) -> Settings {
        Settings::from_json(file, &Fake::default()).unwrap().0
    }

    /// A folder of its own for one test, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let at = std::env::temp_dir().join(format!("parachute-settings-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&at);
            Folder(at)
        }
        fn file(&self) -> PathBuf {
            path(&self.0)
        }
        fn write(&self, text: &str) {
            fs::create_dir_all(self.file().parent().unwrap()).unwrap();
            fs::write(self.file(), text).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn chosen() -> Settings {
        Settings {
            mode: Mode::Background,
            capture: Capture::App,
            private_app: Some("notepad".into()),
            recent_private_apps: vec!["notepad".into(), "calc".into()],
            display: Display::Path(r"\\?\DISPLAY#ABC1234#5&1&0&UID256#{0}".into()),
            provider: Some("ollama:a-model".into()),
            decider: "openai:a-model".into(),
            voice: Voice {
                on: true,
                stt: "gemini:a-model".into(),
                agreed: Some(Speech::To("Google".into())),
            },
            memory: Remember {
                on: true,
                learn: true,
                agreed: Some(Goes::Here),
                not_in: vec!["winword".into()],
            },
            base_urls: [("ollama".to_string(), "http://127.0.0.1:11434/v1".to_string())].into(),
            hide_password_managers: false,
            confirm_risky: false,
            confirm_wait_s: 7,
            drive_consent: true,
            drive_screen_consent: true,
            hotkey_open: Hotkey::parse("Ctrl+Shift+F9").unwrap(),
            hotkey_stop: Hotkey::parse("Ctrl+Shift+F10").ok(),
            hotkey_talk: Hotkey::parse("Ctrl+Shift+F11").unwrap(),
            auto_start_brain: false,
            launch_at_login: true,
            draw: false,
            look: Look::System,
            wave: false,
        }
    }

    #[test]
    fn the_defaults_are_the_safe_ones() {
        let s = Settings::default();
        assert_eq!(s.mode, Mode::DryRun);
        assert!(!s.drive_consent && !s.drive_screen_consent && s.confirm_risky && s.hide_password_managers);
        assert_eq!((&s.memory, s.memory_to()), (&Remember::default(), None));
        assert_eq!((s.confirm_wait_s, s.provider, s.decider), (3, None, "local".into()));
        assert!(!s.launch_at_login && !s.voice.on && s.voice.agreed.is_none());
        // The Mac app's own lines, so a change there is noticed here.
        let mac = include_str!("../../../app/Sources/FreefallApp/AppState.swift");
        for line in [
            r#"driveConsent = d.bool(forKey: "driveConsent")"#,
            r#"confirmRisky = d.object(forKey: "confirmRisky") as? Bool ?? true"#,
            r#"let storedCountdown = d.object(forKey: "countdown") as? Int ?? 3"#,
            "countdown = min(10, max(1, storedCountdown))",
            r#"hidePasswordManagers = d.object(forKey: "hidePasswordManagers") as? Bool ?? true"#,
        ] {
            assert!(mac.contains(line), "{line}");
        }
    }

    #[test]
    fn what_was_saved_comes_back() {
        let f = Folder::new("round-trip");
        let keys = Rc::default();
        let (mut store, s, problem) = open_with(f.file(), &keys);
        assert_eq!((s, problem), (Settings::default(), None), "no file yet");
        for s in [chosen(), Settings::default()] {
            store.save(&s).unwrap();
            let (_, again, problem) = open_with(f.file(), &keys);
            assert_eq!((again, problem), (s, None));
        }
        let left: Vec<_> = fs::read_dir(f.file().parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1, "no temp file stays: {left:?}");
    }

    #[test]
    fn a_file_that_is_not_ours_gives_the_defaults_and_is_kept() {
        for (name, text) in [
            ("broken", "{\"version\": 1, \"drive_consent\": tr"),
            (
                "newer",
                "{\"version\": 2, \"drive_consent\": true, \"confirm_risky\": false}",
            ),
            ("older", "{\"drive_consent\": true, \"confirm_risky\": false}"),
            ("empty", ""),
        ] {
            let f = Folder::new(name);
            f.write(text);
            let (mut store, s, problem) = open(f.file());
            assert_eq!(s, Settings::default(), "{name}");
            assert!(problem.is_some(), "{name}: it says so");
            store.save(&s).unwrap();
            let old = f.file().with_extension("old.json");
            assert_eq!(fs::read_to_string(old).unwrap(), text, "{name}");
            assert_eq!(open(f.file()).2, None, "{name}");
        }
    }

    #[test]
    fn a_value_that_makes_no_sense_is_the_default_and_the_rest_stays() {
        let s = read(
            r#"{"version": 1, "mode": "fast", "capture": 3, "display": 0, "confirm_risky": "no", "confirm_wait_s": 99,
                "hide_password_managers": 0, "drive_consent": 1, "hotkey_open": "Esc", "hotkey_stop": "A", "look": "pink",
                "decider": "", "provider": "ollama:a-model"}"#,
        );
        let want = Settings {
            provider: Some("ollama:a-model".into()),
            confirm_wait_s: 10,
            ..Settings::default()
        };
        assert_eq!(s, want);
        let wait = |n: &str| read(&format!("{{\"version\": 1, \"confirm_wait_s\": {n}}}"));
        assert_eq!(
            ["0", "-5", "1", "10", "11"].map(|n| wait(n).confirm_wait_s),
            [1, 1, 1, 10, 10]
        );
    }

    #[test]
    fn the_look_is_dark_unless_the_user_or_windows_says_light() {
        assert_eq!(read(r#"{"version": 1}"#).look, Look::Dark);
        assert!(read(r#"{"version": 1}"#).wave && read(r#"{"version": 1, "wave": "x"}"#).wave);
        let themes = |look: Look| [true, false].map(|light| look.theme(light));
        assert_eq!(themes(Look::Dark), [Theme::Dark; 2]);
        assert_eq!(themes(Look::Light), [Theme::Light; 2]);
        assert_eq!(themes(Look::System), [Theme::Light, Theme::Dark]);
    }

    #[test]
    fn an_old_file_or_a_typed_yes_leaves_the_microphone_off() {
        assert!(!read(r#"{"version": 1, "stt": "openai:a-voice"}"#).voice.on);
        let f = Folder::new("voice");
        f.write(r#"{"version": 1, "confirm_wait_s": 7, "voice": {"on": true, "stt": "openai:a", "agreed": {"to": "OpenAI"}}}"#);
        let (_, s, problem) = open(f.file());
        assert_eq!((s.voice.on, s.voice.agreed, s.confirm_wait_s), (false, None, 7));
        assert!(problem.unwrap().contains("voice is off"));
    }

    #[test]
    fn drive_without_its_consent_is_dry_run() {
        let mode = |consent: bool| {
            read(&format!(
                "{{\"version\": 1, \"mode\": \"drive\", \"drive_consent\": {consent}}}"
            ))
            .mode
        };
        assert_eq!((mode(false), mode(true)), (Mode::DryRun, Mode::Drive));
    }

    #[test]
    fn a_file_that_asks_for_drive_without_the_consent_says_so_and_is_kept() {
        let f = Folder::new("drive");
        f.write(r#"{"version": 1, "mode": "drive", "confirm_wait_s": 7}"#);
        let (mut store, s, problem) = open(f.file());
        assert_eq!((s.mode, s.drive_consent, s.confirm_wait_s), (Mode::DryRun, false, 7));
        assert!(problem.unwrap().ends_with("Dry-run is used instead."));
        store.save(&s).unwrap();
        assert!(!f.file().with_extension("old.json").exists(), "it was ours");
        assert_eq!(open(f.file()).2, None);
    }

    #[test]
    fn one_shortcut_does_one_thing() {
        let s = read(r#"{"version": 1, "hotkey_open": "Ctrl+Alt+Q", "hotkey_stop": "Alt+Ctrl+Q"}"#);
        assert_eq!(s.hotkey_stop, None);
        let with = |open: &str, stop: &str, talk: &str| {
            read(&format!(
                r#"{{"version": 1, "hotkey_open": "{open}", "hotkey_stop": "{stop}", "hotkey_talk": "{talk}"}}"#
            ))
        };
        for (open, stop, talk) in [
            ("Ctrl+Alt+Q", "", "Ctrl+Alt+Q"),
            ("Ctrl+Alt+Q", "Ctrl+Alt+W", "Ctrl+Alt+W"),
            ("Ctrl+Shift+Space", "Ctrl+Alt+Space", "Ctrl+Alt+Space"),
        ] {
            let s = with(open, stop, talk);
            assert!(
                s.hotkey_talk != s.hotkey_open && s.hotkey_stop != Some(s.hotkey_talk),
                "{s:?}"
            );
        }
        assert_eq!(
            with("Ctrl+Alt+Q", "", "Ctrl+Alt+W").hotkey_talk.to_string(),
            "Ctrl+Alt+W"
        );
    }

    #[test]
    fn the_picker_remembers_eight_apps_once_each() {
        let mut s = Settings::default();
        for app in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "B"] {
            s.remember_app(app);
        }
        assert_eq!(s.recent_private_apps, ["B", "i", "h", "g", "f", "e", "d", "c"]);
    }
}
