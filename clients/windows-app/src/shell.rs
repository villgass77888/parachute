//! What the tray, its menu and the shortcuts do, pure. The Windows side
//! (`win::app`) turns what happened into an [`Event`] and carries out the
//! [`Effect`]s; it decides nothing.

use freefall_client_core::confirm::End;
use freefall_client_core::consent::Request;
use freefall_client_core::protocol::Mode;

use crate::ask_box::{self, View};
use crate::consent;
use crate::pill::{self, How, Question};
use crate::screens::Shared;
use crate::session::{self, Plan, Report, Scope};
use crate::settings::Settings;
use crate::supervisor::Change;
use crate::tooltip;

/// The modes the menu offers, in its order.
pub const MODES: [Mode; 4] = [Mode::DryRun, Mode::Background, Mode::Guide, Mode::Drive];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    Stop,
    ClearDrawings,
    /// Off, or on again.
    PauseDrawing,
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
    /// A request was sent. `by_agent`: with input the agent made.
    Ask {
        text: String,
        by_agent: bool,
    },
    /// The user went on to another window.
    TurnedAway,
    /// The last request again: it failed.
    Retry,
    /// The answer to question `id`.
    Answer {
        id: String,
        approve: bool,
        how: How,
    },
    /// The pointer is over question `id`, or no longer.
    Hold {
        id: String,
        on: bool,
    },
    /// From the session thread, about request `n`.
    Session(u64, Report),
    /// The session thread is gone: why.
    SessionDied(String),
    /// The user's yes was kept and its window closed.
    ConsentStored,
    /// The question was closed without a yes.
    ConsentRefused,
    /// The settings window saved these, and what they mean for what runs.
    SettingsChanged(Box<Settings>, Change),
    /// A key was saved or deleted, and what that means for what runs.
    KeysChanged(Change),
    /// Look whether these settings need a yes.
    ConsentDue,
    /// The user took back every yes.
    Revoked,
    /// The field for a key is on screen, or no longer.
    KeyField(bool),
    /// Explorer started again: the tray is empty.
    TaskbarCreated,
    /// A screen was added, removed or changed.
    DisplaysChanged,
    /// The PC was locked, goes to sleep, or its screen went elsewhere.
    Away,
    /// Windows is closing, or may be.
    Leaving,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Add the tray icon, or bring it up to date.
    ShowIcon,
    RemoveIcon,
    /// Bring up the ask box, for the user to type in.
    OpenWindow,
    /// Show the ask box as it is, without taking the keyboard.
    ShowQuietly,
    /// Request `sent` left the box: give the front back to the window that
    /// had it. `hide`: the agent works in windows, so the box is not over one.
    LeaveBox {
        sent: String,
        hide: bool,
    },
    HideBox,
    /// Show who would receive data and ask. Nothing is sent before the yes.
    AskConsent(Request),
    OpenSettings,
    /// Send [`Event::ConsentDue`], with the new settings in place.
    CheckConsent,
    /// Give request `run` to the session thread, and see to its brain.
    Run {
        run: u64,
        text: String,
        plan: Plan,
    },
    /// Ask the user. When it can not be shown, send [`Event::Answer`] with a no.
    ShowQuestion(Question),
    HideQuestion,
    /// Pass the answer to question `id` on.
    Answer {
        id: String,
        approve: bool,
        how: How,
    },
    /// Pause the countdown of the question, or let it go on.
    Hold(bool),
    /// Take what the agent drew off the screen.
    ClearDrawings,
    /// Let the agent draw nothing for now, or again.
    PauseDrawing(bool),
    /// Stop request `n`, now.
    StopTask(u64),
    /// Let go of every key and button the agent holds.
    Release,
    EndSession,
    /// The brain starts again with the new settings, if one runs.
    ChangeBrain,
    StopBrain,
    /// Start a brain that failed again.
    RetryBrain,
    /// Release, close the session and stop the brain, before this returns.
    Leave,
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

/// What the user asked for.
#[derive(Debug, Clone, PartialEq)]
enum Task {
    None,
    /// It waits for the first yes, or one more.
    Waiting(String),
    Running {
        run: u64,
        text: String,
    },
    /// Told to stop; the session thread has not said that it did.
    Stopping {
        run: u64,
    },
}

/// What came of the last request so far.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// Everyone who receives data; None: not known yet.
    pub recipients: Option<Vec<String>>,
    /// What is shared and how to stop.
    pub sharing: Option<String>,
    /// What the brain is doing, in a word.
    pub status: String,
    /// What Parachute said, a line each.
    pub answer: Vec<String>,
    /// What the user should know.
    pub notes: Vec<String>,
}

/// What the brain asked last.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    question: Question,
    /// Set by the first answer; the question is gone from the screen then.
    how: Option<How>,
}

/// How the core says that the user's own key or click ended a step.
const TAKEN_OVER: &str = "interrupted by the user";
const YOURS: &str = "You used the mouse or the keyboard, so Parachute stopped there.";
const NOT_DRAWN: &str = "Drawing is paused, so nothing was drawn. The menu of the tray icon turns it on again.";
const BUSY: &str = "A request is still running. Stop it first.";
const KEY_OPEN: &str = "Finish the key in Settings first: nothing runs while a key is typed.";

#[derive(Debug, Clone)]
pub struct Shell {
    settings: Settings,
    task: Task,
    /// The number of the newest request.
    last_run: u64,
    progress: Progress,
    /// What the last request ran with.
    plan: Option<Plan>,
    asked: Option<Asked>,
    /// How the last request ended, in a word.
    ended: &'static str,
    /// The request that failed, for Retry.
    failed: Option<String>,
    /// Why no request can run any more.
    dead: Option<String>,
    /// Windows gave us the shortcut.
    open_key_set: bool,
    /// What went wrong last, for the window.
    problem: Option<String>,
    /// What the user has not said yes to.
    pending: Option<Request>,
    /// A key is being typed or pasted.
    key_field: bool,
    /// Until Parachute ends, or the user lets it draw again.
    drawing_paused: bool,
    /// The one the next request shares, when a full screen is shared.
    screen: Shared,
}

impl Shell {
    pub fn new(mut settings: Settings) -> Self {
        // Whatever the file says.
        let no_drive = session::no_drive(&settings).filter(|_| settings.mode == Mode::Drive);
        if no_drive.is_some() {
            settings.mode = Mode::DryRun;
        }
        Shell {
            settings,
            task: Task::None,
            last_run: 0,
            progress: Progress::default(),
            plan: None,
            asked: None,
            ended: "Ready",
            failed: None,
            dead: None,
            open_key_set: false,
            problem: no_drive.map(session::dry_run_instead),
            pending: None,
            key_field: false,
            drawing_paused: false,
            screen: Shared::default(),
        }
    }

    /// What still needs a yes with these settings; None: nothing does.
    pub fn consent_pending(&mut self, request: Option<Request>) {
        self.pending = request;
    }

    /// The screen the user works on now, or the one picked in the settings.
    pub fn works_on(&mut self, screen: Shared) {
        self.screen = screen;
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

    /// A task runs, or is still being stopped.
    pub fn running(&self) -> bool {
        matches!(self.task, Task::Running { .. } | Task::Stopping { .. })
    }

    /// A task runs that works in other windows: the box must not cover them.
    fn works_in_windows(&self) -> bool {
        let acts = |p: &Plan| matches!(p.mode, Mode::Background | Mode::Drive);
        self.running() && self.plan.as_ref().is_some_and(acts)
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    /// Retry would do something.
    pub fn can_retry(&self) -> bool {
        self.failed.is_some() && self.task == Task::None
    }

    pub fn open_key_registered(&mut self, ok: bool) {
        self.open_key_set = ok;
    }

    pub fn problem(&mut self, text: String) {
        self.problem = Some(text);
    }

    pub fn on(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = self.act(event);
        // A question never outlives its task.
        if !matches!(self.task, Task::Running { .. })
            && let Some(asked) = self.asked.take()
            && asked.how.is_none()
        {
            effects.insert(0, Effect::HideQuestion);
        }
        effects
    }

    /// The question on screen.
    fn question(&self) -> Option<&Question> {
        self.asked.as_ref().filter(|a| a.how.is_none()).map(|a| &a.question)
    }

    fn act(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Started { open: true } => vec![Effect::ShowIcon, self.open()],
            Event::Started { open: false } | Event::TaskbarCreated => vec![Effect::ShowIcon],
            Event::Activated | Event::SecondLaunch => vec![self.open()],
            Event::ConsentStored => match std::mem::replace(&mut self.task, Task::None) {
                Task::Waiting(text) => self.ask(text),
                task => {
                    self.task = task;
                    vec![self.open()]
                }
            },
            Event::ConsentRefused => {
                if let Task::Waiting(_) = self.task {
                    self.task = Task::None;
                    self.problem = Some("Nothing was sent: that needs your yes first.".into());
                    return vec![Effect::ShowQuietly];
                }
                Vec::new()
            }
            // The agent never gives itself something to do.
            Event::Ask { by_agent: true, .. } => Vec::new(),
            Event::Ask { text, .. } => self.ask(text),
            Event::TurnedAway if self.works_in_windows() => vec![Effect::HideBox],
            Event::TurnedAway => Vec::new(),
            Event::Retry => match self.failed.clone().filter(|_| self.can_retry()) {
                Some(text) => [vec![Effect::RetryBrain], self.ask(text)].concat(),
                None => Vec::new(),
            },
            Event::Answer { id, approve, how } => match &mut self.asked {
                Some(asked) if asked.question.id == id && asked.how.is_none() => {
                    asked.how = Some(how);
                    vec![Effect::HideQuestion, Effect::Answer { id, approve, how }]
                }
                _ => Vec::new(),
            },
            Event::Hold { id, on } if self.question().is_some_and(|q| q.id == id) => vec![Effect::Hold(on)],
            Event::Hold { .. } => Vec::new(),
            Event::Session(run, report) => self.heard(run, report),
            Event::SessionDied(why) => {
                self.task = Task::None;
                self.problem = Some(why.clone());
                self.dead = Some(why);
                vec![Effect::ShowIcon, Effect::ShowQuietly]
            }
            Event::StopPressed => self.stop(),
            Event::Revoked => [self.stop(), vec![Effect::EndSession, Effect::StopBrain]].concat(),
            Event::Menu(command) if !self.allows(command) => Vec::new(),
            Event::Menu(Command::Open) => vec![self.open()],
            Event::Menu(Command::Stop) => self.stop(),
            Event::Menu(Command::ClearDrawings) => vec![Effect::ClearDrawings],
            Event::Menu(Command::PauseDrawing) => {
                self.drawing_paused = !self.drawing_paused;
                vec![Effect::PauseDrawing(self.drawing_paused)]
            }
            Event::Menu(Command::Mode(mode)) => {
                self.settings.mode = mode;
                vec![Effect::ShowIcon, Effect::SaveSettings, Effect::EndSession]
            }
            Event::Menu(Command::Settings) => vec![Effect::OpenSettings],
            Event::SettingsChanged(settings, change) => {
                let effects = self.changed(change);
                let new = Shell::new(*settings);
                self.settings = new.settings;
                self.problem = new.problem.or(self.problem.take());
                [effects, vec![Effect::ShowIcon, Effect::CheckConsent]].concat()
            }
            Event::KeysChanged(change) => self.changed(change),
            Event::DisplaysChanged => self.interrupted("The screens changed, so the task was stopped."),
            Event::Away => {
                let mut effects = self.interrupted("This PC was locked or left, so the task was stopped.");
                effects.push(Effect::Release);
                effects
            }
            Event::Leaving => [self.stop(), vec![Effect::Leave]].concat(),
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

    /// A request that only waits is forgotten.
    fn stop(&mut self) -> Vec<Effect> {
        match self.task {
            Task::Running { run, .. } | Task::Stopping { run } => {
                self.task = Task::Stopping { run };
                vec![Effect::StopTask(run), Effect::ShowIcon]
            }
            Task::Waiting(_) | Task::None => {
                self.task = Task::None;
                Vec::new()
            }
        }
    }

    /// Stop what runs because of something else than a Stop, and say why.
    fn interrupted(&mut self, why: &str) -> Vec<Effect> {
        if let Task::Running { .. } = self.task {
            self.problem = Some(why.into());
        }
        [self.stop(), vec![Effect::EndSession]].concat()
    }

    /// The settings or the keys changed under what runs.
    fn changed(&mut self, change: Change) -> Vec<Effect> {
        let brain = match change {
            Change::Nothing => return Vec::new(),
            Change::Reconnect => None,
            Change::Restart => Some(Effect::ChangeBrain),
            Change::Ask => Some(Effect::StopBrain),
        };
        let mut effects = self.interrupted("The settings changed, so the task was stopped.");
        effects.extend(brain);
        effects
    }

    /// A request, from the user. One that cannot run says why.
    fn ask(&mut self, text: String) -> Vec<Effect> {
        let text = text.trim().to_string();
        if text.is_empty() {
            return Vec::new();
        }
        let no = if let Some(dead) = &self.dead {
            Err(dead.clone())
        } else if let Task::Running { .. } = self.task {
            Err(BUSY.into())
        } else if self.key_field {
            Err(KEY_OPEN.into())
        } else if self.settings.provider.is_none() {
            Err("Pick a model in Settings first.".into())
        } else {
            session::plan(&self.settings, &self.screen)
        };
        let (plan, note) = match no {
            Ok(plan) => plan,
            Err(why) => {
                self.problem = Some(why);
                return Vec::new();
            }
        };
        self.problem = None;
        self.failed = None;
        if let Some(request) = &self.pending {
            // One that is being stopped is over for the user.
            self.task = Task::Waiting(text);
            return vec![Effect::ShowIcon, Effect::AskConsent(request.clone())];
        }
        self.last_run += 1;
        self.progress = Progress {
            notes: note.into_iter().map(str::to_string).collect(),
            ..Progress::default()
        };
        self.task = Task::Running {
            run: self.last_run,
            text: text.clone(),
        };
        self.plan = Some(plan.clone());
        let leave = Effect::LeaveBox {
            sent: text.clone(),
            hide: self.works_in_windows(),
        };
        let run = Effect::Run {
            run: self.last_run,
            text,
            plan,
        };
        vec![Effect::ShowIcon, leave, run]
    }

    /// Only the newest request counts: what an older one still says is late.
    fn heard(&mut self, run: u64, report: Report) -> Vec<Effect> {
        match &self.task {
            Task::Stopping { run: now } if *now == run => {
                if !report.is_the_end() {
                    return Vec::new();
                }
                self.task = Task::None;
                self.ended = "Stopped";
                return vec![Effect::ShowIcon, Effect::ShowQuietly];
            }
            Task::Running { run: now, .. } if *now == run => {}
            _ => return Vec::new(),
        }
        let p = &mut self.progress;
        match report {
            Report::Starting => p.status = "Starting".into(),
            Report::Note(note) => p.notes.push(note),
            Report::Recipients(names) => {
                p.recipients = Some(names);
                // Its text names them.
                return vec![Effect::ShowIcon];
            }
            Report::Sharing(what) => p.sharing = Some(what),
            Report::Status(word) => p.status = word,
            Report::Said(text) => p.answer.push(text),
            Report::Question(question) => {
                let show = Effect::ShowQuestion(question.clone());
                self.asked = Some(Asked { question, how: None });
                return vec![show];
            }
            Report::Answered { id, approved, end } => {
                let Some(asked) = self.asked.take_if(|a| a.question.id == id) else {
                    return Vec::new();
                };
                let why = match (approved, end, asked.how) {
                    (true, ..) => None,
                    (_, End::Answered, Some(How::NotShown)) => Some("Parachute could not show its question"),
                    (_, End::Answered | End::Escape, _) => Some("You said no"),
                    (_, End::TimedOut, _) => Some("There was no answer in time"),
                    _ => None,
                };
                if let Some(why) = why {
                    let what = pill::readable(&asked.question.summary);
                    p.notes.push(format!("{why}, so this was not done: {what}"));
                }
                if asked.how.is_none() {
                    return vec![Effect::HideQuestion];
                }
            }
            Report::Step(Ok(())) => {}
            Report::Step(Err(why)) if why.contains(TAKEN_OVER) => p.notes.push(YOURS.into()),
            // Said once, however often the brain tries.
            Report::Step(Err(why)) if why.starts_with("draw_paused") => {
                if !p.notes.iter().any(|n| n == NOT_DRAWN) {
                    p.notes.push(NOT_DRAWN.into());
                }
            }
            Report::Step(Err(why)) => p.notes.push(format!("One step did not work: {why}")),
            Report::NeedsConsent(_) | Report::Done | Report::Stopped | Report::Failed(_) => {
                return self.ended(report);
            }
        }
        Vec::new()
    }

    fn ended(&mut self, report: Report) -> Vec<Effect> {
        let Task::Running { text, .. } = std::mem::replace(&mut self.task, Task::None) else {
            return Vec::new();
        };
        let mut effects = vec![Effect::ShowIcon];
        self.ended = match report {
            Report::Done => "Done",
            Report::Stopped => "Stopped",
            _ => "Ready",
        };
        match report {
            // The brain names someone the settings did not: ask, then again.
            Report::NeedsConsent(request) => {
                self.task = Task::Waiting(text);
                effects.push(Effect::AskConsent(request));
            }
            Report::Failed(why) => {
                self.problem = Some(why);
                self.failed = Some(text);
                effects.push(Effect::ShowQuietly);
            }
            _ => effects.push(Effect::ShowQuietly),
        }
        effects
    }

    /// Greyed out in the menu, and refused if it comes anyway.
    fn allows(&self, command: Command) -> bool {
        match command {
            Command::Open | Command::Settings | Command::Quit => true,
            Command::Stop => self.running(),
            // A drawing can still be there when the task is over.
            Command::ClearDrawings | Command::PauseDrawing => self.settings.draw,
            // The mode of a running task never changes under it.
            Command::Mode(mode) => {
                !self.running() && (mode != Mode::Drive || session::no_drive(&self.settings).is_none())
            }
        }
    }

    fn item(&self, label: impl Into<String>, command: Command) -> Item {
        Item {
            label: label.into(),
            command: Some(command),
            enabled: self.allows(command),
            checked: match command {
                Command::Mode(mode) => mode == self.mode(),
                Command::PauseDrawing => self.drawing_paused,
                _ => false,
            },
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
                Mode::Drive if !self.settings.drive_consent => "Drive (needs consent)",
                Mode::Drive if !self.allows(Command::Mode(mode)) => "Drive (not available)",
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
            Entry::Item(self.item("Clear drawings", Command::ClearDrawings)),
            Entry::Item(self.item("Pause drawing", Command::PauseDrawing)),
            Entry::Line,
            Entry::Submenu(format!("Mode: {}", mode_name(self.mode())), modes.to_vec()),
            Entry::Item(self.item("Settings", Command::Settings)),
            Entry::Line,
            Entry::Item(self.item("Quit", Command::Quit)),
        ]);
        entries
    }

    /// Who receives data: of what runs, else of the next request.
    fn recipients(&self) -> Vec<String> {
        let known = self.progress.recipients.clone().filter(|_| self.running());
        known.unwrap_or_else(|| consent::recipients(&self.settings))
    }

    /// What is seen by what runs, else by the next request.
    fn scope(&self) -> Scope {
        match &self.plan {
            Some(plan) if self.running() => plan.scope.clone(),
            _ => session::plan(&self.settings, &self.screen)
                .map_or_else(|_| Scope::Screen(self.screen.clone()), |(plan, _)| plan.scope),
        }
    }

    /// What the ask box says.
    pub fn view(&self) -> View {
        let p = &self.progress;
        let mut who = ask_box::who(&self.recipients(), &self.scope());
        if let Some(sharing) = p.sharing.as_ref().filter(|_| self.running()) {
            who += &format!(" {sharing}");
        }
        View {
            who,
            busy: self.running(),
            answer: [&p.answer[..], &p.notes].concat().join("\n"),
            retry: self.can_retry(),
            state: match &self.task {
                Task::Running { .. } if self.progress.status == "Starting" => "Starting Parachute's brain".into(),
                Task::Running { .. } if self.question().is_some() => "Waiting for your answer".into(),
                Task::Running { .. } => "Working on your request".into(),
                Task::Stopping { .. } => "Stopping".into(),
                Task::Waiting(_) => "Your request waits for your yes.".into(),
                Task::None if self.settings.provider.is_none() => "No model yet. Choose Settings to pick one.".into(),
                Task::None => format!("{}. Nothing is running.", self.ended),
            },
            mode: self.mode(),
            meaning: mode_meaning(self.mode()),
            shortcut: match self.open_key_set {
                true => format!("{} opens this box", self.settings.hotkey_open),
                false => format!("{} is in use by another app", self.settings.hotkey_open),
            },
            problem: self.problem.clone(),
        }
    }

    pub fn tooltip(&self) -> String {
        let state = match self.task {
            Task::Running { .. } => return ask_box::working(&self.recipients(), &self.scope()),
            Task::Stopping { .. } => "stopping",
            Task::Waiting(_) | Task::None => "ready",
        };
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
        let mut s = Shell::new(Settings {
            provider: Some("fake:demo".into()),
            ..Settings::default()
        });
        if running {
            assert_eq!(s.on(ask("do it")), sent(1, "do it"));
        }
        s
    }

    /// The effect of a request in dry-run.
    fn run(run: u64, text: &str) -> Effect {
        Effect::Run {
            run,
            text: text.into(),
            plan: session::plan(&Settings::default(), &Shared::default()).unwrap().0,
        }
    }

    fn ask(text: &str) -> Event {
        Event::Ask {
            text: text.into(),
            by_agent: false,
        }
    }

    /// All that a request in dry-run does.
    fn sent(n: u64, text: &str) -> [Effect; 3] {
        let leave = Effect::LeaveBox {
            sent: text.into(),
            hide: false,
        };
        [Effect::ShowIcon, leave, run(n, text)]
    }

    const END: [Effect; 2] = [Effect::ShowIcon, Effect::ShowQuietly];

    fn request(names: &[&str]) -> Request {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        Request {
            recipients: names.clone(),
            new: names,
            first_time: false,
        }
    }

    const STOP: [Effect; 2] = [Effect::StopTask(1), Effect::ShowIcon];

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
        assert_eq!(s.view().state, "Ready. Nothing is running.");
        assert!(s.view().meaning.contains("Nothing is clicked or typed"));
        assert_eq!(
            enabled(&s),
            [
                Command::Open,
                Command::ClearDrawings,
                Command::PauseDrawing,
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
        assert_eq!(s.view().shortcut, "Ctrl+Shift+F9 opens this box");
        let drive = Shell::new(Settings {
            mode: Mode::Drive,
            drive_consent: true,
            ..Settings::default()
        });
        assert_eq!(drive.mode(), Mode::DryRun, "not built yet");
        assert!(drive.view().problem.unwrap().ends_with("Dry-run is used instead."));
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
            s.on(Event::SettingsChanged(Box::new(new), Change::Nothing)),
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
            Shell::new(Settings::default()).view().state.contains("No model yet"),
            "says what to do"
        );
    }

    #[test]
    fn no_picture_is_taken_while_a_key_is_typed() {
        let mut s = shell(true);
        assert!(s.may_capture());
        assert_eq!(s.on(Event::KeyField(true)), STOP);
        assert!(!s.may_capture());
        assert_eq!(s.on(ask("more")), []);
        assert_eq!(s.view().problem.as_deref(), Some(KEY_OPEN));
        assert_eq!(s.on(Event::KeyField(false)), []);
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
            [Effect::ShowIcon, Effect::SaveSettings, Effect::EndSession]
        );
        assert_eq!(s.settings().mode, Mode::Guide);
        assert_eq!(s.mode(), Mode::Guide);
        assert_eq!(s.tooltip(), "Parachute: ready. Guide.");
    }

    #[test]
    fn drawings_can_be_cleared_and_paused_at_any_time() {
        let paused = |s: &Shell| {
            let of = |i: &Item| i.command == Some(Command::PauseDrawing);
            items(s).into_iter().find(of).unwrap().checked
        };
        for running in [false, true] {
            let mut s = shell(running);
            assert_eq!(s.on(Event::Menu(Command::ClearDrawings)), [Effect::ClearDrawings]);
            assert!(!paused(&s));
            for on in [true, false, true] {
                assert_eq!(s.on(Event::Menu(Command::PauseDrawing)), [Effect::PauseDrawing(on)]);
                assert_eq!(paused(&s), on);
            }
            assert_eq!(s.running(), running, "the task goes on");
        }
        let mut s = shell(true);
        for _ in 0..2 {
            let refused = "draw_paused: the user turned drawing off".to_string();
            s.on(Event::Session(1, Report::Step(Err(refused))));
        }
        assert_eq!(s.view().answer, NOT_DRAWN, "once, in plain words");
        // Switched off in the settings: there is nothing to clear or pause.
        let mut off = Shell::new(Settings {
            draw: false,
            ..Settings::default()
        });
        assert_eq!(off.on(Event::Menu(Command::ClearDrawings)), []);
        assert_eq!(off.on(Event::Menu(Command::PauseDrawing)), []);
        assert!(!enabled(&off).contains(&Command::PauseDrawing));
        assert!(!session::plan(off.settings(), &Shared::default()).unwrap().0.draw);
    }

    #[test]
    fn a_running_task_can_be_stopped_and_keeps_its_mode() {
        let mut s = shell(true);
        assert_eq!(s.on(Event::StopPressed), STOP);
        assert_eq!(s.tooltip(), "Parachute: stopping. Dry-run.");
        assert_eq!(s.on(Event::Menu(Command::Stop)), STOP, "again, in case");
        assert_eq!(s.on(Event::Menu(Command::Mode(Mode::Guide))), []);
        assert_eq!(s.mode(), Mode::DryRun);
        assert_eq!(
            s.on(Event::Menu(Command::Quit)),
            [&STOP[..], &[Effect::RemoveIcon, Effect::Exit]].concat(),
            "Quit stops the task first"
        );
        assert_eq!(shell(false).on(Event::StopPressed), []);
        assert_eq!(
            shell(false).on(Event::Menu(Command::Quit)),
            [Effect::RemoveIcon, Effect::Exit]
        );
    }

    #[test]
    fn a_request_runs_and_its_end_is_heard() {
        let mut s = shell(false);
        assert_eq!(s.on(ask("  ")), [], "nothing was typed");
        assert_eq!(s.on(ask(" look around ")), sent(1, "look around"));
        assert!(s.running() && s.view().busy);
        assert_eq!(
            s.tooltip(),
            "Parachute sees your screen. Nothing leaves this PC. Esc twice stops it."
        );
        assert_eq!(s.on(ask("more")), [], "one at a time");
        assert_eq!(s.view().problem.as_deref(), Some(BUSY));
        for (report, state) in [
            (Report::Starting, "Starting Parachute's brain"),
            (Report::Status("Thinking".into()), "Working on your request"),
        ] {
            assert_eq!(s.on(Event::Session(1, report)), []);
            assert_eq!(s.view().state, state);
        }
        let named = Report::Recipients(vec!["OpenAI".into()]);
        assert_eq!(s.on(Event::Session(1, named)), [Effect::ShowIcon]);
        assert_eq!(
            s.tooltip(),
            "Parachute sends your screen to OpenAI. Esc twice stops it."
        );
        for report in [
            Report::Sharing("the screen".into()),
            Report::Said("Here".into()),
            Report::Said("and there".into()),
            Report::Note("a note".into()),
            Report::Step(Ok(())),
            Report::Step(Err("off_target_window".into())),
        ] {
            assert_eq!(s.on(Event::Session(1, report)), []);
        }
        let v = s.view();
        assert_eq!(v.who, "Your screen and what you type go to OpenAI. the screen");
        assert_eq!(
            v.answer,
            "Here\nand there\na note\nOne step did not work: off_target_window"
        );
        assert_eq!(s.on(Event::Session(1, Report::Done)), END);
        assert!(!s.running() && s.view().who.contains("stays on this computer"));
        assert_eq!(s.view().state, "Done. Nothing is running.");
        assert_eq!(s.view().answer, v.answer, "it stays to be read");
        let p = s.progress();
        assert_eq!(p.recipients, Some(vec!["OpenAI".to_string()]));
        assert_eq!(p.sharing.as_deref(), Some("the screen"));
        assert_eq!(p.answer, ["Here", "and there"]);
        assert_eq!(p.notes, ["a note", "One step did not work: off_target_window"]);
        assert_eq!(s.on(ask("more")), sent(2, "more"));
        assert_eq!(*s.progress(), Progress::default(), "nothing of the last one");
    }

    #[test]
    fn a_request_shares_the_screen_the_user_was_on_when_they_sent_it() {
        let screen = |n: &str| Shared {
            path: n.into(),
            name: format!("screen {n}"),
        };
        let mut s = shell(false);
        s.works_on(screen("2"));
        let sent = s.on(ask("look"));
        assert!(
            matches!(&sent[2], Effect::Run { plan, .. } if plan.scope == Scope::Screen(screen("2"))),
            "{sent:?}"
        );
        // What runs keeps its screen, whatever the user does.
        s.works_on(screen("1"));
        assert!(s.tooltip().contains("screen 2"), "{}", s.tooltip());
    }

    #[test]
    fn a_tagged_enter_sends_nothing() {
        let mut s = shell(false);
        let agents = Event::Ask {
            text: "delete everything".into(),
            by_agent: true,
        };
        assert_eq!(s.on(agents.clone()), []);
        assert!(!s.running() && s.view().problem.is_none());
        assert_eq!(s.on(ask("go")), sent(1, "go"), "the user's own does");
        assert_eq!(s.on(agents), []);
    }

    #[test]
    fn the_box_is_never_over_the_windows_the_agent_works_in() {
        let mut s = Shell::new(Settings {
            provider: Some("openai:a-model".into()),
            mode: Mode::Background,
            capture: crate::settings::Capture::App,
            private_app: Some("notepad".into()),
            ..Settings::default()
        });
        assert_eq!(s.on(Event::TurnedAway), [], "nothing runs");
        let effects = s.on(ask("go"));
        assert!(
            matches!(&effects[1], Effect::LeaveBox { hide: true, .. }),
            "it hides before the task starts: {effects:?}"
        );
        assert_eq!(
            s.tooltip(),
            "Parachute sends the windows of notepad to OpenAI. Esc twice stops it."
        );
        // Not even for an answer: it is there at the end.
        assert_eq!(s.on(Event::Session(1, Report::Said("half way".into()))), []);
        // The user may open it, and it goes when they turn away.
        assert_eq!(s.on(Event::Activated), [Effect::OpenWindow]);
        assert_eq!(s.on(Event::TurnedAway), [Effect::HideBox]);
        s.on(Event::StopPressed);
        assert_eq!(s.on(Event::TurnedAway), [Effect::HideBox], "not stopped yet");
        assert_eq!(s.on(Event::Session(1, Report::Stopped)), END);
        assert_eq!(s.on(Event::TurnedAway), []);
        assert_eq!(shell(true).on(Event::TurnedAway), [], "a dry run touches no window");
    }

    #[test]
    fn a_no_brings_the_box_back_with_the_reason() {
        let mut s = shell(false);
        s.consent_pending(Some(request(&["Anthropic"])));
        s.on(ask("go"));
        assert_eq!(s.on(Event::ConsentRefused), [Effect::ShowQuietly]);
        assert!(s.view().problem.unwrap().contains("Nothing was sent"));
        assert_eq!(s.on(Event::ConsentRefused), [], "nothing waited");
    }

    fn question(id: &str) -> Question {
        Question {
            id: id.into(),
            summary: "press return (send)".into(),
            wait: std::time::Duration::from_secs(3),
        }
    }

    fn answer(id: &str, approve: bool, how: How) -> Event {
        Event::Answer {
            id: id.into(),
            approve,
            how,
        }
    }

    fn over(id: &str, approved: bool, end: End) -> Event {
        let id = id.into();
        Event::Session(1, Report::Answered { id, approved, end })
    }

    #[test]
    fn a_question_is_shown_answered_once_and_said() {
        for (approve, how, said) in [
            (true, How::Click, ""),
            (false, How::Cancel, "You said no"),
            (false, How::Closed, "You said no"),
            (false, How::NotShown, "Parachute could not show its question"),
        ] {
            let mut s = shell(true);
            let shown = s.on(Event::Session(1, Report::Question(question("k"))));
            assert_eq!(shown, [Effect::ShowQuestion(question("k"))]);
            assert_eq!(s.view().state, "Waiting for your answer");
            let hold = |id: &str| Event::Hold {
                id: id.into(),
                on: true,
            };
            assert_eq!(s.on(hold("k")), [Effect::Hold(true)]);
            assert_eq!(s.on(hold("old")), []);
            assert_eq!(s.on(answer("old", true, How::Click)), []);
            let id = "k".to_string();
            let passed_on = Effect::Answer { id, approve, how };
            assert_eq!(s.on(answer("k", approve, how)), [Effect::HideQuestion, passed_on]);
            assert_eq!(s.view().state, "Working on your request");
            assert_eq!(s.on(answer("k", true, How::Click)), [], "the first one counts");
            assert_eq!(s.on(hold("k")), []);
            assert_eq!(s.on(over("k", approve, End::Answered)), []);
            let answer = s.view().answer;
            assert!(
                answer.starts_with(said) && answer.is_empty() == said.is_empty(),
                "{answer}"
            );
        }
    }

    #[test]
    fn a_question_goes_when_its_time_its_task_or_the_esc_key_ends_it() {
        for (end, said) in [
            (End::TimedOut, "There was no answer in time"),
            (End::Escape, "You said no"),
            (End::TaskEnded, ""),
            (End::Replaced, ""),
        ] {
            let mut s = shell(true);
            s.on(Event::Session(1, Report::Question(question("k"))));
            assert_eq!(s.on(over("older", false, end)), []);
            assert_eq!(s.on(over("k", false, end)), [Effect::HideQuestion]);
            assert!(s.view().answer.starts_with(said), "{end:?}");
            assert_eq!(s.view().answer.is_empty(), said.is_empty(), "{end:?}");
        }
        let hides = |event: Event| {
            let mut s = shell(true);
            s.on(Event::Session(1, Report::Question(question("k"))));
            let effects = s.on(event);
            assert_eq!(s.on(answer("k", true, How::Click)), [], "too late");
            effects.first() == Some(&Effect::HideQuestion)
        };
        assert!(hides(Event::StopPressed) && hides(Event::Away) && hides(Event::Leaving));
        assert!(hides(Event::Session(1, Report::Done)) && hides(Event::Session(1, Report::Failed("x".into()))));
        assert!(hides(Event::SessionDied("gone".into())) && hides(Event::KeyField(true)));
        // One of a task that is being stopped is never shown.
        let mut s = shell(true);
        s.on(Event::StopPressed);
        assert_eq!(s.on(Event::Session(1, Report::Question(question("k")))), []);
    }

    #[test]
    fn taking_over_is_said_in_plain_words() {
        let mut s = shell(true);
        let why = format!("bad_command: {TAKEN_OVER}");
        s.on(Event::Session(1, Report::Step(Err(why))));
        assert_eq!(s.view().answer, YOURS);
    }

    #[test]
    fn a_request_that_cannot_run_says_why() {
        let mut none = Shell::new(Settings::default());
        assert_eq!(none.on(ask("go")), []);
        assert!(none.view().problem.unwrap().contains("Pick a model"));
        let mut s = Shell::new(Settings {
            provider: Some("openai:a-model".into()),
            mode: Mode::Background,
            ..Settings::default()
        });
        assert_eq!(s.on(ask("go")), []);
        assert!(s.view().problem.unwrap().contains("one app"));
        // The demo model in background: it only shows, and says so.
        let mut demo = Shell::new(Settings {
            provider: Some("fake:demo".into()),
            mode: Mode::Background,
            ..Settings::default()
        });
        let effects = demo.on(ask("go"));
        assert!(matches!(&effects[2], Effect::Run { plan, .. } if plan.mode == Mode::DryRun));
        assert_eq!(demo.progress().notes, [session::DEMO]);
    }

    #[test]
    fn a_request_typed_before_consent_waits_for_it() {
        let mut s = shell(false);
        let who = request(&["Anthropic"]);
        s.consent_pending(Some(who.clone()));
        let asked = [Effect::ShowIcon, Effect::AskConsent(who)];
        assert_eq!(s.on(ask("go")), asked);
        assert!(!s.running() && s.view().state.contains("waits"));
        assert_eq!(s.on(Event::ConsentStored), asked, "still not everyone");
        s.consent_pending(None);
        assert_eq!(s.on(Event::ConsentStored), sent(1, "go"));
        // A no, a stop and new settings each end the wait: a later yes to
        // something else must not send it.
        for over in [
            Event::ConsentRefused,
            Event::StopPressed,
            Event::Revoked,
            Event::Away,
            Event::SettingsChanged(Box::default(), Change::Ask),
        ] {
            let mut s = shell(false);
            s.consent_pending(Some(request(&[])));
            s.on(ask("go"));
            s.on(over.clone());
            s.consent_pending(None);
            assert_eq!(s.on(Event::ConsentStored), [Effect::OpenWindow], "{over:?}");
        }
    }

    #[test]
    fn a_company_only_the_brain_names_is_asked_about_and_then_it_runs() {
        let mut s = shell(true);
        let who = request(&["Example"]);
        assert_eq!(
            s.on(Event::Session(1, Report::NeedsConsent(who.clone()))),
            [Effect::ShowIcon, Effect::AskConsent(who)]
        );
        assert!(!s.running());
        assert_eq!(s.on(Event::ConsentStored), sent(2, "do it"));
    }

    #[test]
    fn a_stale_sessions_late_events_are_ignored() {
        let mut s = shell(true);
        s.on(Event::StopPressed);
        assert_eq!(s.on(Event::Session(1, Report::Said("late".into()))), []);
        assert!(s.progress().answer.is_empty() && s.running(), "not stopped yet");
        // A new request does not wait for the end of the old one.
        assert_eq!(s.on(ask("next")), sent(2, "next"));
        for late in [
            Report::Said("late".into()),
            Report::Stopped,
            Report::Failed("late".into()),
            Report::NeedsConsent(request(&["Late"])),
        ] {
            assert_eq!(s.on(Event::Session(1, late)), []);
        }
        assert!(s.running() && s.progress().answer.is_empty() && s.view().problem.is_none());
        s.on(Event::Session(2, Report::Done));
        assert_eq!(s.on(Event::Session(2, Report::Said("after the end".into()))), []);
        assert!(s.progress().answer.is_empty());
    }

    #[test]
    fn a_request_after_stop_opens_a_new_session() {
        // The session thread does (`session`); here: it is a new request with
        // a number of its own.
        let mut s = shell(true);
        assert_eq!(s.on(Event::StopPressed), STOP);
        assert_eq!(s.view().state, "Stopping");
        assert_eq!(s.on(Event::Session(1, Report::Stopped)), END);
        assert_eq!(s.view().state, "Stopped. Nothing is running.");
        assert!(!s.can_retry(), "the user stopped it");
        assert_eq!(s.on(ask("next")), sent(2, "next"));
    }

    #[test]
    fn a_failed_request_can_be_tried_again() {
        let mut s = shell(true);
        assert_eq!(s.on(Event::Retry), []);
        assert_eq!(s.on(Event::Session(1, Report::Failed("no brain".into()))), END);
        assert_eq!(s.view().problem.as_deref(), Some("no brain"));
        assert!(s.can_retry() && s.view().retry);
        assert_eq!(
            s.on(Event::Retry),
            [&[Effect::RetryBrain][..], &sent(2, "do it")].concat()
        );
        assert!(s.view().problem.is_none() && !s.can_retry());
    }

    #[test]
    fn a_change_closes_the_session_and_stops_what_runs() {
        let same = || Box::new(shell(false).settings().clone());
        let after = [Effect::ShowIcon, Effect::CheckConsent];
        for (change, brain) in [
            (Change::Reconnect, None),
            (Change::Restart, Some(Effect::ChangeBrain)),
            (Change::Ask, Some(Effect::StopBrain)),
        ] {
            let end = [vec![Effect::EndSession], brain.into_iter().collect()].concat();
            let stopped = [&STOP[..], &end].concat();
            assert_eq!(shell(true).on(Event::KeysChanged(change)), stopped);
            assert_eq!(shell(false).on(Event::KeysChanged(change)), end);
            let mut s = shell(true);
            assert_eq!(
                s.on(Event::SettingsChanged(same(), change)),
                [&stopped[..], &after].concat()
            );
            assert!(s.view().problem.unwrap().contains("settings changed"));
        }
        assert_eq!(shell(true).on(Event::KeysChanged(Change::Nothing)), []);
        let mut s = shell(true);
        assert_eq!(s.on(Event::SettingsChanged(same(), Change::Nothing)), after);
        assert!(s.running(), "nothing it uses changed");
        let revoked = [&STOP[..], &[Effect::EndSession, Effect::StopBrain]].concat();
        assert_eq!(shell(true).on(Event::Revoked), revoked, "a yes taken back");
    }

    #[test]
    fn a_task_never_goes_on_where_nobody_can_see_it() {
        let end = [Effect::EndSession];
        let gone = [Effect::EndSession, Effect::Release];
        for (event, effects) in [
            (Event::DisplaysChanged, &end[..]),
            (Event::Away, &gone[..]),
            (Event::Leaving, &[Effect::Leave][..]),
        ] {
            assert_eq!(shell(false).on(event.clone()), effects, "{event:?}");
            let mut s = shell(true);
            assert_eq!(s.on(event.clone()), [&STOP[..], effects].concat(), "{event:?}");
            assert_eq!(s.view().problem.is_some(), event != Event::Leaving, "{event:?}");
        }
    }

    #[test]
    fn without_its_session_thread_it_asks_to_be_restarted() {
        let mut s = shell(true);
        assert_eq!(
            s.on(Event::SessionDied("start it again".into())),
            END,
            "it comes up without taking the keyboard"
        );
        assert!(!s.running());
        assert_eq!(s.on(ask("go")), []);
        assert_eq!(s.view().problem.as_deref(), Some("start it again"));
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
