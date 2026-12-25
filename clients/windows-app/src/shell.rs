//! What the tray, its menu and the shortcuts do, pure. The Windows side
//! (`win::app`) turns what happened into an [`Event`] and carries out the
//! [`Effect`]s; it decides nothing.

use freefall_client_core::consent::Request;
use freefall_client_core::protocol::Mode;

use crate::settings::Settings;
use crate::tooltip;

/// The modes the menu offers, in its order.
pub const MODES: [Mode; 4] = [Mode::DryRun, Mode::Background, Mode::Guide, Mode::Drive];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    Stop,
    Mode(Mode),
    Settings,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The program started; `open` unless it was started with `--tray`.
    Started {
        open: bool,
    },
    /// The tray icon was clicked, or its shortcut pressed.
    Activated,
    /// Someone started Parachute again.
    SecondLaunch,
    /// The stop shortcut.
    StopPressed,
    Menu(Command),
    /// The user's yes was kept and its window closed.
    ConsentStored,
    /// The settings window saved these.
    SettingsChanged(Box<Settings>),
    /// Look whether these settings need a yes.
    ConsentDue,
    /// The user took back every yes.
    Revoked,
    /// The field for a key is on screen, or no longer.
    KeyField(bool),
    /// Explorer started again: the tray is empty.
    TaskbarCreated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Add the tray icon, or bring it up to date.
    ShowIcon,
    RemoveIcon,
    OpenWindow,
    /// Show who would receive data and ask. Nothing is sent before the yes.
    AskConsent(Request),
    OpenSettings,
    /// Send [`Event::ConsentDue`], with the new settings in place.
    CheckConsent,
    StopTask,
    /// The settings changed.
    SaveSettings,
    Exit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    /// None: a line of text.
    pub command: Option<Command>,
    pub enabled: bool,
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Item(Item),
    Submenu(String, Vec<Item>),
    Line,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub state: String,
    pub mode: String,
    pub meaning: &'static str,
    pub shortcut: String,
    pub problem: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Shell {
    settings: Settings,
    /// A task runs.
    running: bool,
    /// Windows gave us the shortcut.
    open_key_set: bool,
    /// What went wrong last, for the window.
    problem: Option<String>,
    /// What the user has not said yes to.
    pending: Option<Request>,
    /// A key is being typed or pasted.
    key_field: bool,
}

impl Shell {
    pub fn new(mut settings: Settings) -> Self {
        // Drive is not built yet, whatever the file says.
        if settings.mode == Mode::Drive {
            settings.mode = Mode::DryRun;
        }
        Shell {
            settings,
            running: false,
            open_key_set: false,
            problem: None,
            pending: None,
            key_field: false,
        }
    }

    /// What still needs a yes with these settings; None: nothing does.
    pub fn consent_pending(&mut self, request: Option<Request>) {
        self.pending = request;
    }

    /// No picture is taken while a key is on its way in, although the window
    /// is in none.
    pub fn may_capture(&self) -> bool {
        !self.key_field && self.pending.is_none()
    }

    /// The window to open: the question comes first while there is one.
    fn open(&self) -> Effect {
        match &self.pending {
            Some(request) => Effect::AskConsent(request.clone()),
            None => Effect::OpenWindow,
        }
    }

    pub fn mode(&self) -> Mode {
        self.settings.mode
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn open_key_registered(&mut self, ok: bool) {
        self.open_key_set = ok;
    }

    pub fn problem(&mut self, text: String) {
        self.problem = Some(text);
    }

    pub fn on(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Started { open: true } => vec![Effect::ShowIcon, self.open()],
            Event::Started { open: false } | Event::TaskbarCreated => vec![Effect::ShowIcon],
            Event::Activated | Event::SecondLaunch | Event::ConsentStored => vec![self.open()],
            Event::StopPressed | Event::Revoked => self.stop(),
            Event::Menu(command) if !self.allows(command) => Vec::new(),
            Event::Menu(Command::Open) => vec![self.open()],
            Event::Menu(Command::Stop) => self.stop(),
            Event::Menu(Command::Mode(mode)) => {
                self.settings.mode = mode;
                vec![Effect::ShowIcon, Effect::SaveSettings]
            }
            Event::Menu(Command::Settings) => vec![Effect::OpenSettings],
            Event::SettingsChanged(settings) => {
                self.settings = Shell::new(*settings).settings;
                vec![Effect::ShowIcon, Effect::CheckConsent]
            }
            Event::ConsentDue => match &self.pending {
                Some(request) => vec![Effect::AskConsent(request.clone())],
                None => Vec::new(),
            },
            Event::KeyField(open) => {
                self.key_field = open;
                if open { self.stop() } else { Vec::new() }
            }
            Event::Menu(Command::Quit) => {
                let mut effects = self.stop();
                effects.extend([Effect::RemoveIcon, Effect::Exit]);
                effects
            }
        }
    }

    fn stop(&self) -> Vec<Effect> {
        if self.running {
            vec![Effect::StopTask]
        } else {
            Vec::new()
        }
    }

    /// Greyed out in the menu, and refused if it comes anyway.
    fn allows(&self, command: Command) -> bool {
        match command {
            Command::Open | Command::Settings | Command::Quit => true,
            Command::Stop => self.running,
            // Drive has its own consent step, which is not built yet. The
            // mode of a running task never changes under it.
            Command::Mode(mode) => mode != Mode::Drive && !self.running,
        }
    }

    fn item(&self, label: impl Into<String>, command: Command) -> Item {
        Item {
            label: label.into(),
            command: Some(command),
            enabled: self.allows(command),
            checked: command == Command::Mode(self.mode()),
        }
    }

    pub fn menu(&self) -> Vec<Entry> {
        // Windows shows what follows a tab at the right edge, as a shortcut.
        let open = match self.open_key_set {
            true => format!("Open Parachute\t{}", self.settings.hotkey_open),
            false => "Open Parachute".to_string(),
        };
        let modes = MODES.map(|mode| {
            let label = match mode {
                Mode::Drive => "Drive (needs consent)",
                other => mode_name(other),
            };
            self.item(label, Command::Mode(mode))
        });
        let mut entries = vec![Entry::Item(self.item(open, Command::Open))];
        if !self.open_key_set {
            entries.push(Entry::Item(Item {
                label: "Shortcut not set (in use by another app)".into(),
                command: None,
                enabled: false,
                checked: false,
            }));
        }
        entries.extend([
            Entry::Item(self.item("Stop", Command::Stop)),
            Entry::Line,
            Entry::Submenu(format!("Mode: {}", mode_name(self.mode())), modes.to_vec()),
            Entry::Item(self.item("Settings", Command::Settings)),
            Entry::Line,
            Entry::Item(self.item("Quit", Command::Quit)),
        ]);
        entries
    }

    /// What the main window says.
    pub fn summary(&self) -> Summary {
        Summary {
            state: match self.running {
                true => "Working on your request".into(),
                false if self.settings.provider.is_none() => {
                    "No model yet. Right-click the icon and choose Settings.".into()
                }
                false => "Ready. Nothing is running.".into(),
            },
            mode: mode_name(self.mode()).into(),
            meaning: mode_meaning(self.mode()),
            shortcut: match self.open_key_set {
                true => format!("{} opens this window", self.settings.hotkey_open),
                false => format!("{} is in use by another app", self.settings.hotkey_open),
            },
            problem: self.problem.clone(),
        }
    }

    pub fn tooltip(&self) -> String {
        let state = if self.running { "working" } else { "ready" };
        let text = format!("Parachute: {state}. {}.", mode_name(self.mode()));
        tooltip::shorten(&text, tooltip::MAX_UNITS)
    }
}

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::DryRun => "Dry-run",
        Mode::Background => "Background",
        Mode::Guide => "Guide",
        Mode::Drive => "Drive",
    }
}

pub fn mode_meaning(mode: Mode) -> &'static str {
    match mode {
        Mode::DryRun => "Parachute only says what it would do. Nothing is clicked or typed.",
        Mode::Background => "Parachute works in one app you pick, without your mouse pointer.",
        Mode::Guide => "Parachute explains and points. It never clicks or types.",
        Mode::Drive => "Parachute uses your mouse and keyboard. Esc twice stops it.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey::Hotkey;

    fn shell(running: bool) -> Shell {
        Shell {
            running,
            ..Shell::new(Settings {
                provider: Some("fake:demo".into()),
                ..Settings::default()
            })
        }
    }

    fn items(s: &Shell) -> Vec<Item> {
        s.menu()
            .into_iter()
            .flat_map(|e| match e {
                Entry::Item(i) => vec![i],
                Entry::Submenu(_, items) => items,
                Entry::Line => Vec::new(),
            })
            .collect()
    }

    fn enabled(s: &Shell) -> Vec<Command> {
        items(s)
            .iter()
            .filter(|i| i.enabled)
            .filter_map(|i| i.command)
            .collect()
    }

    #[test]
    fn it_starts_in_dry_run_with_nothing_running() {
        let s = shell(false);
        assert_eq!(s.mode(), Mode::DryRun);
        assert!(!s.running());
        assert_eq!(s.tooltip(), "Parachute: ready. Dry-run.");
        assert_eq!(s.summary().state, "Ready. Nothing is running.");
        assert!(s.summary().meaning.contains("Nothing is clicked or typed"));
        assert_eq!(
            enabled(&s),
            [
                Command::Open,
                Command::Mode(Mode::DryRun),
                Command::Mode(Mode::Background),
                Command::Mode(Mode::Guide),
                Command::Settings,
                Command::Quit,
            ],
            "Stop and Drive are greyed out"
        );
        let checked: Vec<_> = items(&s)
            .into_iter()
            .filter(|i| i.checked)
            .filter_map(|i| i.command)
            .collect();
        assert_eq!(checked, [Command::Mode(Mode::DryRun)]);
    }

    #[test]
    fn the_mode_and_the_shortcut_come_from_the_settings() {
        let mut s = Shell::new(Settings {
            mode: Mode::Background,
            hotkey_open: Hotkey::parse("Ctrl+Shift+F9").unwrap(),
            ..Settings::default()
        });
        s.open_key_registered(true);
        assert_eq!(s.tooltip(), "Parachute: ready. Background.");
        assert_eq!(s.summary().shortcut, "Ctrl+Shift+F9 opens this window");
        let drive = Shell::new(Settings {
            mode: Mode::Drive,
            drive_consent: true,
            ..Settings::default()
        });
        assert_eq!(drive.mode(), Mode::DryRun, "not built yet");
    }

    #[test]
    fn the_question_comes_before_the_window_until_it_is_answered() {
        let request = Request {
            recipients: vec!["Anthropic".into()],
            new: vec!["Anthropic".into()],
            first_time: true,
        };
        let mut s = shell(false);
        s.consent_pending(Some(request.clone()));
        for event in [Event::Activated, Event::SecondLaunch, Event::Menu(Command::Open)] {
            assert_eq!(s.on(event), [Effect::AskConsent(request.clone())]);
        }
        assert_eq!(
            s.on(Event::Started { open: false }),
            [Effect::ShowIcon],
            "sign-in asks nothing"
        );
        s.consent_pending(None);
        assert_eq!(s.on(Event::ConsentStored), [Effect::OpenWindow]);
    }

    #[test]
    fn new_settings_count_at_once_and_a_new_company_is_asked_about() {
        let mut s = shell(false);
        assert_eq!(s.on(Event::Menu(Command::Settings)), [Effect::OpenSettings]);
        let new = Settings {
            provider: Some("openai:a-model".into()),
            mode: Mode::Drive,
            drive_consent: true,
            ..Settings::default()
        };
        assert_eq!(
            s.on(Event::SettingsChanged(Box::new(new))),
            [Effect::ShowIcon, Effect::CheckConsent]
        );
        assert_eq!(s.settings().provider.as_deref(), Some("openai:a-model"));
        assert_eq!(s.mode(), Mode::DryRun, "not built yet");
        assert_eq!(s.on(Event::ConsentDue), []);
        let request = Request {
            recipients: vec!["OpenAI".into()],
            new: vec!["OpenAI".into()],
            first_time: false,
        };
        s.consent_pending(Some(request.clone()));
        assert!(!s.may_capture());
        assert_eq!(s.on(Event::ConsentDue), [Effect::AskConsent(request)]);
        assert!(
            Shell::new(Settings::default()).summary().state.contains("No model yet"),
            "says what to do"
        );
    }

    #[test]
    fn no_picture_is_taken_while_a_key_is_typed() {
        let mut s = shell(true);
        assert!(s.may_capture());
        assert_eq!(s.on(Event::KeyField(true)), [Effect::StopTask]);
        assert!(!s.may_capture());
        assert_eq!(s.on(Event::KeyField(false)), []);
        assert_eq!(s.on(Event::Revoked), [Effect::StopTask], "a yes taken back");
        assert!(s.may_capture());
    }

    #[test]
    fn starting_in_the_tray_opens_nothing() {
        assert_eq!(shell(false).on(Event::Started { open: false }), [Effect::ShowIcon]);
        assert_eq!(
            shell(false).on(Event::Started { open: true }),
            [Effect::ShowIcon, Effect::OpenWindow]
        );
        assert_eq!(shell(false).on(Event::SecondLaunch), [Effect::OpenWindow]);
        assert_eq!(shell(false).on(Event::Activated), [Effect::OpenWindow]);
        assert_eq!(
            shell(false).on(Event::TaskbarCreated),
            [Effect::ShowIcon],
            "the icon comes back"
        );
    }

    #[test]
    fn a_greyed_out_command_does_nothing_even_when_it_arrives() {
        let mut s = shell(false);
        for c in [Command::Mode(Mode::Drive), Command::Stop] {
            assert_eq!(s.on(Event::Menu(c)), []);
            assert_eq!(s.mode(), Mode::DryRun, "{c:?}");
        }
        assert_eq!(
            s.on(Event::Menu(Command::Mode(Mode::Guide))),
            [Effect::ShowIcon, Effect::SaveSettings]
        );
        assert_eq!(s.settings().mode, Mode::Guide);
        assert_eq!(s.mode(), Mode::Guide);
        assert_eq!(s.tooltip(), "Parachute: ready. Guide.");
    }

    #[test]
    fn a_running_task_can_be_stopped_and_keeps_its_mode() {
        let mut s = shell(true);
        assert_eq!(s.on(Event::StopPressed), [Effect::StopTask]);
        assert_eq!(s.on(Event::Menu(Command::Stop)), [Effect::StopTask]);
        assert_eq!(s.on(Event::Menu(Command::Mode(Mode::Guide))), []);
        assert_eq!(s.mode(), Mode::DryRun);
        assert_eq!(
            s.on(Event::Menu(Command::Quit)),
            [Effect::StopTask, Effect::RemoveIcon, Effect::Exit],
            "Quit stops the task first"
        );
        assert_eq!(shell(false).on(Event::StopPressed), []);
        assert_eq!(
            shell(false).on(Event::Menu(Command::Quit)),
            [Effect::RemoveIcon, Effect::Exit]
        );
    }

    #[test]
    fn the_menu_says_when_the_shortcut_is_taken() {
        let mut s = shell(false);
        let labels = |s: &Shell| items(s).into_iter().map(|i| i.label).collect::<Vec<_>>();
        assert!(labels(&s).contains(&"Shortcut not set (in use by another app)".to_string()));
        s.open_key_registered(true);
        assert_eq!(labels(&s)[0], "Open Parachute\tCtrl+Alt+Space");
        assert!(!labels(&s).iter().any(|l| l.contains("not set")));
        s.open_key_registered(false);
        assert_eq!(labels(&s)[0], "Open Parachute");
    }
}
