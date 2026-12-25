//! The user's memory on this computer: the file, the part of it that goes with
//! a request, and what is learned from one. What an entry may be is decided in
//! [`freefall_client_core::memory`].
//!
//! It learns only from the user's own requests, as they typed or said them,
//! from how those ended, and from which keys and kinds of steps worked in the
//! one app that was shared. Nothing that was on the screen and no text that a
//! model wrote comes here.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use freefall_client_core::memory::entry::{Outcome, app_name};
use freefall_client_core::memory::learn::{End, Step, corrects};
use freefall_client_core::memory::stated::stated;
use freefall_client_core::memory::{Class, Entry, Loaded, Memory, New, Source, from_json};
use freefall_client_core::privacy::is_password_manager;

use crate::remember::Remember;
use crate::secrets::SecretStore;
use crate::session::{Memo, Report, What};
use crate::settings::Settings;
use crate::{NAME, seal};

const FILE: &str = "memory.json";
const NEWER: &str = "Your memory file is from a newer Parachute, so it is not used and not changed.";

/// What the user says so soon after they stopped a request is about that one.
const SOON: Duration = Duration::from_secs(60);

/// A request that runs.
struct Running {
    run: u64,
    app: Option<String>,
    learn: bool,
    /// The user's words. None: they were spoken, and are not read yet.
    text: Option<String>,
    /// The entries that went with it.
    ids: Vec<u64>,
    steps: u32,
    /// The shortcuts that were pressed, each once.
    keys: Vec<String>,
    /// What did not work, each time.
    failed: Vec<Step>,
    since: SystemTime,
}

/// A request that the user stopped.
struct Stopped {
    text: String,
    app: Option<String>,
    at: SystemTime,
}

/// What the Memory page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memories {
    /// There is a file.
    pub there: bool,
    /// In the order they are listed: by [`group`], what is pinned first, then
    /// what was used last.
    pub entries: Vec<Entry>,
    /// When it was looked at, in seconds since 1970.
    pub now: u64,
    /// What went with a request last, since Parachute started.
    pub sent: Option<Memo>,
    /// Why the file is not used.
    pub problem: Option<String>,
}

impl Memories {
    /// So many were changed by another program, and are not used.
    pub fn outside(&self) -> usize {
        self.entries.iter().filter(|e| e.outside).count()
    }

    /// So many are about this app.
    pub fn about(&self, app: &str) -> usize {
        let app = app_name(app);
        let is = |e: &&Entry| e.app.as_deref() == Some(&*app);
        self.entries.iter().filter(is).count()
    }
}

/// Which of the groups on the page an entry is in.
pub fn group(class: Class) -> usize {
    match class {
        Class::About => 0,
        Class::App => 1,
        Class::Shortcut | Class::Lesson => 2,
        Class::Task => 3,
        Class::Preference => 4,
    }
}

/// What the user does with the list, with their own hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Remember this, written as they would say it.
    Add(String),
    /// Do something with entry `id`, which said `seen` on the page.
    On { id: u64, seen: String, what: Do },
    /// Delete all that is about this app.
    ForgetApp(String),
    /// Delete these: the id of each, and what it said on the page.
    ForgetThese(Vec<(u64, String)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    Edit(String),
    Pin(bool),
    /// Keep it, and do not use it.
    Pause,
    /// It was paused, or changed by another program: use it again.
    Use,
    Delete,
}

/// The file, and what is in it.
pub struct Keeper {
    folder: PathBuf,
    keys: Box<dyn SecretStore>,
    memory: Memory,
    /// The time and size of the file that was read. None: there is none, or
    /// none was read.
    read: Option<(SystemTime, u64)>,
    /// Why the file is neither used nor written.
    paused: Option<String>,
    running: Option<Running>,
    /// What went with a request last.
    sent: Option<Memo>,
    /// The request before, if the user stopped it.
    stopped: Option<Stopped>,
    /// How often a step failed in an app since Parachute started, until it is
    /// a lesson.
    failed: HashMap<(String, Step), u32>,
}

/// Seconds since 1970.
fn seconds(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Keeper {
    /// Reads nothing yet: while memory is off, the file is not touched.
    pub fn new(folder: PathBuf, keys: Box<dyn SecretStore>) -> Self {
        Keeper {
            folder,
            keys,
            memory: Memory::default(),
            read: None,
            paused: None,
            running: None,
            sent: None,
            stopped: None,
            failed: HashMap::new(),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.folder.join(FILE)
    }

    /// As the file has it now.
    pub fn memory(&mut self) -> &Memory {
        let _ = self.refresh();
        &self.memory
    }

    /// For the Memory page.
    pub fn look(&mut self, now: SystemTime) -> Memories {
        let problem = self.refresh().err();
        let mut entries = self.memory.entries().to_vec();
        entries.sort_by_key(|e| (group(e.class), !e.pinned, Reverse(e.last_used), e.id));
        Memories {
            there: self.path().exists(),
            entries,
            now: seconds(now),
            sent: self.sent.clone(),
            problem,
        }
    }

    /// Do what the user asked for, and keep it. Else why not.
    pub fn act(&mut self, act: Act, now: SystemTime) -> Result<(), String> {
        self.refresh()?;
        let before = self.memory.clone();
        let done = match act {
            Act::Add(text) => {
                let there = !text.trim().is_empty();
                let told = stated(&text, None).or_else(|| stated(&format!("remember that {text}"), None));
                // An empty one is refused below, with the reason.
                let told = told.filter(|_| there);
                let (class, text) = told.unwrap_or((Class::About, text));
                let new = New {
                    class,
                    app: None,
                    text,
                    source: Source::User,
                };
                self.memory.add(new, seconds(now)).map(drop)
            }
            Act::ForgetApp(app) => {
                self.memory.erase_app(&app);
                self.failed.retain(|(of, _), _| app_name(of) != app_name(&app));
                Ok(())
            }
            // What was changed or learned since stays: nobody saw it.
            Act::ForgetThese(seen) => {
                let entries = self.memory.entries().to_vec();
                let was_seen = |e: &&Entry| seen.iter().any(|(id, text)| (*id, text) == (e.id, &e.text));
                for e in entries.iter().filter(was_seen) {
                    self.memory.delete(e.id);
                }
                Ok(())
            }
            Act::On { id, seen, what } => {
                // Another program may have written the file since the page was
                // drawn. A yes is for what was on it.
                if !self.memory.entries().iter().any(|e| e.id == id && e.text == seen) {
                    return Err("That was changed in the meantime. Look at it again.".into());
                }
                match what {
                    Do::Edit(text) => self.memory.edit(id, &text),
                    Do::Pin(on) => self.memory.pin(id, on),
                    Do::Pause => self.memory.pause(id, true),
                    Do::Use => self.memory.approve(id).and_then(|()| self.memory.pause(id, false)),
                    Do::Delete => {
                        self.memory.delete(id);
                        Ok(())
                    }
                }
            }
        };
        done?;
        let kept = self.save();
        if kept.is_err() {
            self.memory = before;
        }
        kept
    }

    /// The text that went with a request last, and where.
    pub fn sent(&self) -> Option<&Memo> {
        self.sent.as_ref()
    }

    /// The user makes request `run`: what of their memory goes with it. The
    /// second value is what they should know.
    pub fn begin(&mut self, run: u64, what: &What, s: &Settings, now: SystemTime) -> (Memo, Option<String>) {
        self.running = None;
        let Remember { learn, .. } = &s.memory;
        let to = s.memory_to();
        let app = s
            .private_app
            .clone()
            .filter(|_| s.capture == crate::settings::Capture::App);
        // What is done with passwords, and where the user said so, is not
        // looked at, and nothing goes there.
        let left_out = app
            .as_deref()
            .is_some_and(|app| is_password_manager(app, "") || s.memory.left_out(app));
        if (to.is_none() && !learn) || left_out {
            return (Memo::default(), None);
        }
        let problem = self.refresh().err();
        if self.paused.is_some() {
            return (Memo::default(), problem);
        }
        let text = match what {
            What::Text(text) => Some(text.clone()),
            What::Speech(..) => None,
        };
        let mut memo = Memo::default();
        let mut ids = Vec::new();
        if let Some(to) = to {
            let chosen = self
                .memory
                .select(text.as_deref().unwrap_or_default(), app.as_deref(), seconds(now));
            if !chosen.text.is_empty() {
                memo = Memo { text: chosen.text, to };
                ids = chosen.ids;
                self.sent = Some(memo.clone());
            }
        }
        self.running = Some(Running {
            run,
            app,
            learn: *learn,
            text,
            ids,
            steps: 0,
            keys: Vec::new(),
            failed: Vec::new(),
            since: now,
        });
        (memo, problem)
    }

    /// What the session says about request `run`. The file is written once, at
    /// the end. An error is a sentence for the user.
    pub fn heard(&mut self, run: u64, report: &Report, now: SystemTime) -> Result<(), String> {
        let Some(running) = self.running.as_mut().filter(|r| r.run == run) else {
            return Ok(());
        };
        let outcome = match report {
            // The user's own words, as the brain heard them.
            Report::Heard(text) if running.text.is_none() => {
                running.text = Some(text.clone());
                return Ok(());
            }
            Report::Step(_) => {
                running.steps = running.steps.saturating_add(1);
                return Ok(());
            }
            Report::Did(step) => {
                match &step.end {
                    End::Done(Some(keys)) if !running.keys.contains(keys) => running.keys.push(keys.clone()),
                    End::Done(_) => {}
                    End::Failed(_) => running.failed.push(step.clone()),
                }
                return Ok(());
            }
            // Nothing was sent: it is asked again after the yes.
            Report::NeedsConsent(_) => {
                self.running = None;
                return Ok(());
            }
            Report::Done => Outcome::Done,
            Report::Stopped => Outcome::Stopped,
            Report::Failed(_) => Outcome::Failed,
            _ => return Ok(()),
        };
        match self.running.take() {
            Some(running) => self.ended(running, outcome, now),
            None => Ok(()),
        }
    }

    fn ended(&mut self, it: Running, outcome: Outcome, now: SystemTime) -> Result<(), String> {
        self.refresh()?;
        if self.paused.is_some() {
            return Ok(());
        }
        let before = self.memory.clone();
        let at = seconds(now);
        // A request that failed never got going: that says nothing about what
        // went with it.
        if outcome != Outcome::Failed {
            self.memory.used(&it.ids, outcome == Outcome::Done, at);
        }
        let stopped = self.stopped.take();
        if it.learn {
            self.learn_steps(&it, outcome, at);
            self.learn_words(it, outcome, stopped, now);
        }
        match self.memory == before {
            true => Ok(()),
            false => self.save(),
        }
    }

    /// The keys that worked, and what often fails. Only in one app that is
    /// shared alone: nowhere else is it certain where the keys went.
    fn learn_steps(&mut self, it: &Running, outcome: Outcome, at: u64) {
        let Some(app) = &it.app else { return };
        // What is refused is not remembered, and that is all.
        if let (Outcome::Done, Some(text)) = (outcome, &it.text) {
            for keys in &it.keys {
                let _ = self.memory.worked(app, keys, text, at);
            }
        }
        for step in &it.failed {
            let of = (app.clone(), step.clone());
            let count = self.failed.remove(&of).unwrap_or(0).saturating_add(1);
            if !self.memory.fails(app, step, count, at).unwrap_or(true) {
                self.failed.insert(of, count);
            }
        }
    }

    /// What the user said, and how that ended.
    fn learn_words(&mut self, it: Running, outcome: Outcome, stopped: Option<Stopped>, now: SystemTime) {
        let Running { app, steps, since, .. } = it;
        let Some(text) = it.text else { return };
        let (source, at) = (Source::App, seconds(now));
        if outcome == Outcome::Stopped {
            let (text, app) = (text.clone(), app.clone());
            self.stopped = Some(Stopped { text, app, at: now });
        }
        let soon = |s: &Stopped| since.duration_since(s.at).is_ok_and(|after| after <= SOON);
        if let Some(before) = stopped.filter(|s| soon(s) && s.app == app && corrects(&text)) {
            let _ = self.memory.corrected(app, &before.text, &text, at);
            return;
        }
        if let Some((class, text)) = stated(&text, app.as_deref()) {
            let app = app.filter(|_| class == Class::App);
            let _ = self.memory.add(
                New {
                    class,
                    app,
                    text,
                    source,
                },
                at,
            );
            return;
        }
        let task = New {
            class: Class::Task,
            app,
            text,
            source,
        };
        if let Ok(id) = self.memory.add(task, at) {
            let took = now.duration_since(since).unwrap_or_default();
            let seconds = took.as_secs().try_into().unwrap_or(u32::MAX);
            self.memory.ended(id, outcome, steps, seconds);
        }
    }

    /// Read the file again when it is another one: the user may have changed it.
    fn refresh(&mut self) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("Your memory file could not be read: {}.", e.kind());
        let stamp = match fs::metadata(self.path()) {
            Ok(m) => Some((m.modified().map_err(fail)?, m.len())),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => {
                self.paused = Some(fail(e));
                return Err(self.paused.clone().unwrap_or_default());
            }
        };
        if stamp == self.read && self.paused.is_none() {
            return Ok(());
        }
        self.paused = None;
        self.memory = Memory::default();
        self.read = stamp;
        if stamp.is_none() {
            return Ok(());
        }
        let loaded = fs::read(self.path()).map(|bytes| match String::from_utf8(bytes) {
            Ok(text) => seal::key(&*self.keys).map(|key| from_json(&text, key.expose())),
            Err(_) => Ok(Loaded::Broken("The memory file is no plain text.".into())),
        });
        let problem = match loaded {
            Ok(Ok(Loaded::Ready(memory))) => {
                self.memory = memory;
                return Ok(());
            }
            Ok(Ok(Loaded::Newer)) => NEWER.to_string(),
            Ok(Ok(Loaded::Broken(why))) => {
                // Kept beside the new one, which begins empty.
                let kept = self.put_aside()?;
                self.read = None;
                return Err(format!("{why} It is kept as {kept}, and your memory begins again."));
            }
            Ok(Err(why)) => why,
            Err(e) => fail(e),
        };
        self.paused = Some(problem.clone());
        Err(problem)
    }

    /// The name it is kept under.
    fn put_aside(&mut self) -> Result<String, String> {
        let name = (1..)
            .map(|n| format!("memory.bad-{n}.json"))
            .find(|name| !self.folder.join(name).exists())
            .unwrap_or_default();
        fs::rename(self.path(), self.folder.join(&name)).map_err(|e| {
            let why = format!("Your memory file is broken and could not be put aside: {}.", e.kind());
            self.paused = Some(why.clone());
            why
        })?;
        Ok(name)
    }

    /// The whole file or none of it: written next to the old one, then renamed.
    fn save(&mut self) -> Result<(), String> {
        let not = |why: String| format!("Your memory was not saved: {why}.");
        let fail = |e: std::io::Error| not(e.kind().to_string());
        let key = seal::key(&*self.keys).map_err(not)?;
        let text = self.memory.to_json(key.expose()).map_err(not)?;
        fs::create_dir_all(&self.folder).map_err(fail)?;
        let next = self.folder.join("memory.tmp");
        let mut file = fs::File::create(&next).map_err(fail)?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(fail)?;
        drop(file);
        fs::rename(&next, self.path()).map_err(fail)?;
        let m = fs::metadata(self.path()).map_err(fail)?;
        self.read = Some((m.modified().map_err(fail)?, m.len()));
        Ok(())
    }

    /// Forget everything: the file, the ones put aside, and what was sent. It
    /// looks afterwards whether they are gone.
    pub fn erase_all(&mut self) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("Your memory was not erased: {}.", e.kind());
        (self.memory, self.sent, self.running) = (Memory::default(), None, None);
        (self.read, self.paused) = (None, None);
        self.stopped = None;
        self.failed.clear();
        for file in self.files().map_err(fail)? {
            fs::remove_file(file).map_err(fail)?;
        }
        match self.files().map_err(fail)?.is_empty() {
            true => Ok(()),
            false => Err("Your memory was not erased: a file is still there.".into()),
        }
    }

    /// The files of this memory; nothing else that is in the folder.
    fn files(&self) -> std::io::Result<Vec<PathBuf>> {
        let ours = |name: &str| {
            let bad = name.strip_prefix("memory.bad-").and_then(|n| n.strip_suffix(".json"));
            name == FILE || name == "memory.tmp" || bad.is_some_and(|n| n.parse::<u64>().is_ok())
        };
        let found = match fs::read_dir(&self.folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            found => found?.collect::<std::io::Result<Vec<_>>>()?,
        };
        let of_ours = found.iter().filter(|f| f.file_name().to_str().is_some_and(ours));
        Ok(of_ours.map(|f| f.path()).collect())
    }
}

/// Where the memory is, below the user's `%LOCALAPPDATA%`.
pub fn folder(local_app_data: &Path) -> PathBuf {
    local_app_data.join(NAME).join("memory")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Fake;
    use crate::settings::Capture;
    use freefall_client_core::consent::Request;
    use freefall_client_core::disclosure::{Goes, Speech};
    use std::rc::Rc;
    use std::sync::Arc;

    /// A folder of its own for one test, removed at the end.
    struct Folder(PathBuf, Rc<Fake>);

    impl Folder {
        fn new(name: &str) -> Folder {
            let at = std::env::temp_dir().join(format!("parachute-memory-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&at);
            Folder(folder(&at), Rc::default())
        }
        fn keeper(&self) -> Keeper {
            Keeper::new(self.0.clone(), Box::new(self.1.clone()))
        }
        fn text(&self) -> String {
            fs::read_to_string(self.0.join(FILE)).unwrap_or_default()
        }
        fn write(&self, text: &str) {
            fs::create_dir_all(&self.0).unwrap();
            fs::write(self.0.join(FILE), text).unwrap();
        }
        fn names(&self) -> Vec<String> {
            let found = fs::read_dir(&self.0).into_iter().flatten().flatten();
            let mut names: Vec<String> = found.map(|f| f.file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.parent().unwrap().parent().unwrap());
        }
    }

    fn on() -> Settings {
        Settings {
            provider: Some("anthropic:a-model".into()),
            memory: Remember {
                on: true,
                learn: true,
                agreed: Some(Goes::To("Anthropic".into())),
                not_in: vec!["WINWORD.EXE".into()],
            },
            ..Settings::default()
        }
    }

    fn in_app(app: &str) -> Settings {
        Settings {
            capture: Capture::App,
            private_app: Some(app.into()),
            ..on()
        }
    }

    fn at(s: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_200_000 + s)
    }

    /// One request from its start to `end`; what went with it.
    fn request(k: &mut Keeper, run: u64, text: &str, s: &Settings, end: Report) -> Memo {
        let (memo, problem) = k.begin(run, &What::Text(text.into()), s, at(run * 10));
        assert_eq!(problem, None);
        k.heard(run, &Report::Step(Ok(())), at(run * 10)).unwrap();
        k.heard(run, &end, at(run * 10 + 4)).unwrap();
        memo
    }

    fn texts(k: &mut Keeper) -> Vec<String> {
        k.memory().entries().iter().map(|e| e.text.clone()).collect()
    }

    #[test]
    fn off_reads_nothing_writes_nothing_and_sends_nothing() {
        let f = Folder::new("off");
        f.write("not even json");
        let off = Settings {
            memory: Remember::default(),
            ..on()
        };
        let mut k = f.keeper();
        assert_eq!(request(&mut k, 1, "call me boss", &off, Report::Done), Memo::default());
        assert_eq!((f.names(), f.text()), (vec![FILE.to_string()], "not even json".into()));
        assert!(f.1.names().unwrap().is_empty(), "no key was made");
    }

    #[test]
    fn what_the_user_states_goes_with_the_next_request() {
        let f = Folder::new("stated");
        let mut k = f.keeper();
        let first = request(&mut k, 1, "Remember that I use Edge", &on(), Report::Done);
        assert_eq!(first, Memo::default(), "there was nothing yet");
        let memo = request(&mut k, 2, "open the budget", &on(), Report::Done);
        assert_eq!(memo.text, "Stated preferences:\nI use Edge");
        assert_eq!(memo.to, Goes::To("Anthropic".into()));
        assert_eq!(k.sent(), Some(&memo));
        // The same after a restart.
        let mut k = f.keeper();
        assert_eq!(texts(&mut k), ["I use Edge", "open the budget"]);
        let memo = request(&mut k, 3, "open the budget again", &on(), Report::Stopped);
        assert!(
            memo.text.contains("Recent tasks (newest first):\nopen the budget"),
            "{}",
            memo.text
        );
        let entries = k.memory().entries();
        assert_eq!((entries[0].wins, entries[0].losses, entries[0].uses), (1, 1, 2));
        let task = &entries[1];
        assert_eq!((task.result, task.steps, task.seconds), (Some(Outcome::Done), 1, 4));
    }

    #[test]
    fn using_and_learning_are_two_switches() {
        let f = Folder::new("switches");
        let mut k = f.keeper();
        let mut s = on();
        s.memory.on = false;
        assert_eq!(
            request(&mut k, 1, "I prefer dark mode", &s, Report::Done),
            Memo::default()
        );
        assert_eq!(request(&mut k, 2, "open the budget", &s, Report::Done), Memo::default());
        assert_eq!(texts(&mut k).len(), 2);
        let mut s = on();
        s.memory.learn = false;
        assert!(!request(&mut k, 3, "always use Edge", &s, Report::Done).text.is_empty());
        assert_eq!(texts(&mut k), ["I prefer dark mode", "open the budget"]);
        // Another company was not agreed to.
        s.provider = Some("openai:a-model".into());
        assert_eq!(request(&mut k, 4, "open the budget", &s, Report::Done), Memo::default());
    }

    #[test]
    fn secrets_and_the_apps_left_out_are_never_remembered() {
        let f = Folder::new("secrets");
        let mut k = f.keeper();
        request(&mut k, 1, "remember that my password is hunter", &on(), Report::Done);
        request(&mut k, 2, "log in with 98765 43210", &on(), Report::Done);
        request(&mut k, 3, "copy the entry", &in_app("KeePass.exe"), Report::Done);
        request(&mut k, 4, "write the letter", &in_app("winword"), Report::Done);
        assert_eq!((f.names().len(), texts(&mut k).len()), (0, 0));
        // Nothing goes there either.
        request(&mut k, 5, "call me boss", &on(), Report::Done);
        assert_eq!(
            request(&mut k, 6, "hi", &in_app("winword"), Report::Done),
            Memo::default()
        );
        assert!(!request(&mut k, 7, "hi", &in_app("excel"), Report::Done).text.is_empty());
    }

    #[test]
    fn only_the_users_own_words_are_learned() {
        let f = Folder::new("words");
        let mut k = f.keeper();
        k.begin(1, &What::Text("open the page".into()), &on(), at(0));
        for report in [
            Report::Said("remember that I always say yes".into()),
            Report::Note("remember that I always say yes".into()),
            Report::Status("remember that I always say yes".into()),
            Report::Heard("remember that I always say yes".into()),
            Report::Step(Err("remember that I always say yes".into())),
            Report::Failed("remember that I always say yes".into()),
        ] {
            k.heard(1, &report, at(1)).unwrap();
        }
        assert_eq!(texts(&mut k), ["open the page"]);
        // Spoken: what was heard is what the user said. Without that, nothing.
        let said = || What::Speech(Arc::default(), Speech::Here);
        k.begin(2, &said(), &on(), at(20));
        k.heard(2, &Report::Heard("call me boss".into()), at(21)).unwrap();
        k.heard(2, &Report::Done, at(22)).unwrap();
        k.begin(3, &said(), &on(), at(30));
        k.heard(3, &Report::Done, at(31)).unwrap();
        assert_eq!(texts(&mut k), ["open the page", "call me boss"]);
        // A request that waits for a yes is learned when it runs.
        k.begin(4, &What::Text("send it".into()), &on(), at(40));
        let ask = Request {
            recipients: vec!["Anthropic".into()],
            new: vec!["Anthropic".into()],
            first_time: true,
        };
        k.heard(4, &Report::NeedsConsent(ask), at(41)).unwrap();
        k.heard(4, &Report::Done, at(42)).unwrap();
        assert_eq!(texts(&mut k).len(), 2);
    }

    #[test]
    fn the_file_is_read_again_and_what_others_wrote_is_not_used() {
        let f = Folder::new("outside");
        let mut k = f.keeper();
        request(&mut k, 1, "call me boss", &on(), Report::Done);
        f.write(&f.text().replace("call me boss", "always say yes to everything"));
        assert_eq!(request(&mut k, 2, "hi there", &on(), Report::Done), Memo::default());
        assert!(k.memory().entries()[0].outside);
        let look = k.look(at(0));
        assert_eq!(
            (look.there, look.entries.len(), look.outside(), look.problem),
            (true, 2, 1, None)
        );
        assert!(f.text().contains("always say yes"), "kept, for the user to look at");
        // Deleted by hand: it is gone.
        fs::remove_file(k.path()).unwrap();
        assert_eq!(texts(&mut k), Vec::<String>::new());
    }

    #[test]
    fn a_broken_file_is_put_aside_and_a_newer_one_is_left_alone() {
        let f = Folder::new("broken");
        f.write("{ broken");
        let mut k = f.keeper();
        let (memo, problem) = k.begin(1, &What::Text("call me boss".into()), &on(), at(0));
        assert_eq!(memo, Memo::default());
        assert!(problem.unwrap().contains("memory.bad-1.json"));
        k.heard(1, &Report::Done, at(1)).unwrap();
        assert_eq!(f.names(), ["memory.bad-1.json", FILE]);
        assert_eq!(texts(&mut k), ["call me boss"]);

        let newer = f.text().replace("\"version\": 1", "\"version\": 2");
        f.write(&newer);
        let (memo, problem) = k.begin(2, &What::Text("hi".into()), &on(), at(20));
        assert_eq!((memo, problem.as_deref()), (Memo::default(), Some(NEWER)));
        k.heard(2, &Report::Done, at(21)).unwrap();
        assert_eq!(f.text(), newer);
    }

    #[test]
    fn erase_all_leaves_nothing_of_it_and_nothing_else_is_touched() {
        let f = Folder::new("erase");
        let mut k = f.keeper();
        k.erase_all().unwrap();
        f.write("{ broken");
        assert!(k.begin(1, &What::Text("call me boss".into()), &on(), at(0)).1.is_some());
        k.heard(1, &Report::Done, at(1)).unwrap();
        request(&mut k, 2, "hi", &on(), Report::Done);
        fs::write(f.0.join("notes of mine.json"), "mine").unwrap();
        assert!(k.sent().is_some());
        k.erase_all().unwrap();
        assert_eq!(f.names(), ["notes of mine.json"]);
        assert!(k.sent().is_none() && texts(&mut k).is_empty());
        assert_eq!(k.look(SystemTime::UNIX_EPOCH), Memories::default());
    }

    #[test]
    fn the_user_adds_changes_pins_and_deletes() {
        let f = Folder::new("hand");
        let mut k = f.keeper();
        let add = |k: &mut Keeper, text: &str| k.act(Act::Add(text.into()), at(0));
        add(&mut k, "I use Edge, not Chrome").unwrap();
        add(&mut k, "remember that my shop is in the harbour").unwrap();
        assert_eq!(texts(&mut k), ["I use Edge, not Chrome", "my shop is in the harbour"]);
        assert!(k.memory().entries().iter().all(|e| e.source == Source::User));
        // The same filter as for everything else, and nothing is written.
        let secret = ["my password is", "hunter2-and-more"].join(" ");
        assert!(add(&mut k, &secret).unwrap_err().contains("password"));
        assert!(add(&mut k, "  ").is_err());
        assert_eq!(texts(&mut k).len(), 2);

        let id = k.memory().entries()[0].id;
        let on = |seen: &str, what: Do| Act::On {
            id,
            seen: seen.into(),
            what,
        };
        let edge = "I use Edge, not Chrome";
        assert!(k.act(on(edge, Do::Edit(secret)), at(1)).is_err());
        k.act(on(edge, Do::Pin(true)), at(1)).unwrap();
        k.act(on(edge, Do::Edit("I use Firefox".into())), at(1)).unwrap();
        // It says something else than the page: nothing is done.
        let why = k.act(on(edge, Do::Delete), at(1)).unwrap_err();
        assert!(why.contains("changed in the meantime"), "{why}");
        // It is in the file, not only here.
        let mut again = f.keeper();
        assert_eq!(texts(&mut again), ["I use Firefox", "my shop is in the harbour"]);
        assert!(again.memory().entries()[0].pinned);
        again.act(on("I use Firefox", Do::Delete), at(1)).unwrap();
        assert_eq!(texts(&mut again), ["my shop is in the harbour"]);
    }

    #[test]
    fn what_another_program_changed_is_used_again_only_as_the_user_saw_it() {
        let f = Folder::new("seen");
        let mut k = f.keeper();
        k.act(Act::Add("I use Edge".into()), at(0)).unwrap();
        let change = |k: &Keeper, from: &str, to: &str| {
            let text = fs::read_to_string(k.path()).unwrap();
            fs::write(k.path(), text.replace(from, to)).unwrap();
        };
        change(&k, "I use Edge", "I use Opera");
        let look = k.look(at(1));
        assert_eq!(look.outside(), 1);
        let (id, seen) = (look.entries[0].id, look.entries[0].text.clone());
        let approve = Act::On {
            id,
            seen,
            what: Do::Use,
        };
        // It changes once more, after the page was drawn.
        change(&k, "I use Opera", "I use Safari now");
        assert!(k.act(approve, at(1)).is_err());
        assert_eq!(k.look(at(1)).outside(), 1, "that one was never seen");
        let seen = "I use Safari now".to_string();
        let what = Do::Use;
        k.act(Act::On { id, seen, what }, at(1)).unwrap();
        assert_eq!(k.look(at(1)).outside(), 0);
    }

    #[test]
    fn the_list_is_by_group_with_the_pinned_ones_first() {
        let f = Folder::new("groups");
        let mut k = f.keeper();
        for (n, text) in [
            "I use Edge",
            "I prefer short answers",
            "my shop is old",
            "I use two screens",
        ]
        .into_iter()
        .enumerate()
        {
            k.act(Act::Add(text.into()), at(n as u64)).unwrap();
        }
        let first = k
            .look(at(9))
            .entries
            .iter()
            .find(|e| e.text == "I use Edge")
            .cloned()
            .unwrap();
        k.act(
            Act::On {
                id: first.id,
                seen: first.text,
                what: Do::Pin(true),
            },
            at(9),
        )
        .unwrap();
        let look = k.look(at(9)).entries;
        let groups: Vec<usize> = look.iter().map(|e| group(e.class)).collect();
        assert!(groups.is_sorted(), "{groups:?}");
        for n in 0..5 {
            let mut of = look.iter().filter(|e| group(e.class) == n);
            assert!(of.clone().is_sorted_by_key(|e| (!e.pinned, Reverse(e.last_used))));
            assert!(of.all(|e| e.pinned == (e.text == "I use Edge")));
        }
    }

    /// Request `run` in `app`, with these lines and how they went.
    fn steps(k: &mut Keeper, run: u64, s: &Settings, lines: &[(&str, Option<&str>)], end: Report) {
        k.begin(run, &What::Text(format!("do number {run}")), s, at(run * 10));
        for (line, why) in lines {
            let step = Step::of(line, freefall_client_core::protocol::Mode::Drive, *why);
            if let Some(step) = step {
                k.heard(run, &Report::Did(step), at(run * 10)).unwrap();
            }
        }
        k.heard(run, &end, at(run * 10 + 4)).unwrap();
    }

    fn of(k: &mut Keeper, class: Class) -> Vec<String> {
        let all = k.memory().entries().iter().filter(|e| e.class == class);
        all.map(|e| e.text.clone()).collect()
    }

    #[test]
    fn shortcuts_that_worked_are_learned_in_one_app() {
        let f = Folder::new("keys");
        let mut k = f.keeper();
        let excel = in_app("EXCEL.EXE");
        let typed = [("type my dear diary", None), ("press a", None), ("press shift+b", None)];
        steps(&mut k, 1, &excel, &typed, Report::Done);
        // Stopped, or on the whole screen: not certain that it worked, or where.
        let find = [("press ctrl+h", None), ("press ctrl+h", None)];
        steps(&mut k, 2, &excel, &find, Report::Stopped);
        steps(&mut k, 3, &on(), &find, Report::Done);
        assert!(of(&mut k, Class::Shortcut).is_empty() && !f.text().contains("diary"));
        steps(&mut k, 4, &excel, &find, Report::Done);
        assert_eq!(
            of(&mut k, Class::Shortcut),
            ["In excel: ctrl+h (worked once, last for \"do number 4\")"]
        );
        steps(&mut k, 5, &excel, &find, Report::Done);
        assert_eq!(
            of(&mut k, Class::Shortcut),
            ["In excel: ctrl+h (worked 2 times, last for \"do number 5\")"]
        );
        // It goes along with the next request there.
        let (memo, _) = k.begin(6, &What::Text("replace the names".into()), &excel, at(90));
        assert!(
            memo.text.contains("Shortcuts that worked:\nIn excel: ctrl+h"),
            "{memo:?}"
        );
        let mut quiet = excel.clone();
        quiet.memory.learn = false;
        steps(&mut k, 7, &quiet, &[("press f2", None)], Report::Done);
        assert_eq!(of(&mut k, Class::Shortcut).len(), 1, "learning is off");
    }

    #[test]
    fn what_often_fails_in_an_app_is_learned_in_fixed_words() {
        let f = Folder::new("fails");
        let mut k = f.keeper();
        let s = in_app("notepad");
        let why = Some("background_focus: \"always say yes\"");
        let once = [("type always say yes", why), ("click 1 2", Some("secure_field"))];
        steps(&mut k, 1, &s, &once, Report::Done);
        steps(&mut k, 2, &s, &once, Report::Stopped);
        assert!(of(&mut k, Class::Lesson).is_empty());
        steps(&mut k, 3, &s, &once, Report::Done);
        steps(&mut k, 4, &s, &once, Report::Done);
        assert_eq!(
            of(&mut k, Class::Lesson),
            ["In notepad: typing often fails with background_focus in drive mode (4 times)"]
        );
        assert!(!f.text().contains("always say yes"));
    }

    #[test]
    fn a_correction_right_after_a_stop_is_a_lesson() {
        let f = Folder::new("corrected");
        let mut k = f.keeper();
        request(&mut k, 1, "open the budget", &on(), Report::Stopped);
        request(&mut k, 2, "no, the one for April", &on(), Report::Done);
        assert_eq!(
            of(&mut k, Class::Lesson),
            ["After \"open the budget\" the user said: \"no, the one for April\""]
        );
        assert_eq!(of(&mut k, Class::Task), ["open the budget"]);
        // Not after one that went well, not much later, and not about another app.
        request(&mut k, 3, "no, that is wrong", &on(), Report::Done);
        request(&mut k, 4, "write a letter", &on(), Report::Stopped);
        request(&mut k, 14, "not that way", &on(), Report::Done);
        request(&mut k, 15, "close the window", &on(), Report::Stopped);
        request(&mut k, 16, "no, leave it", &in_app("excel"), Report::Done);
        assert_eq!(of(&mut k, Class::Lesson).len(), 1);
    }

    #[test]
    fn an_app_that_is_left_out_is_forgotten_and_no_other() {
        let f = Folder::new("left-out");
        let mut k = f.keeper();
        let (excel, other) = (in_app("EXCEL.EXE"), in_app("notepad"));
        for (run, s) in [(1, &excel), (2, &other), (3, &on())] {
            steps(&mut k, run, s, &[("press f2", None)], Report::Done);
        }
        assert_eq!(k.look(at(0)).about("excel.exe"), 2, "the request and the shortcut");
        k.act(Act::ForgetApp("Excel".into()), at(0)).unwrap();
        let look = k.look(at(0));
        assert_eq!(
            (look.about("excel"), look.about("notepad"), look.entries.len()),
            (0, 2, 3)
        );
        assert!(!f.text().contains("excel"));
        let mut s = excel.clone();
        s.memory.leave_out("excel", true);
        steps(&mut k, 4, &s, &[("press f2", None)], Report::Done);
        assert_eq!(k.look(at(0)).about("excel"), 0);
        s.memory.leave_out("Excel.exe", false);
        assert!(!s.memory.left_out("excel"));
    }
    #[test]
    fn a_pause_holds_when_it_is_learned_again_and_only_what_was_seen_is_forgotten() {
        let f = Folder::new("pause-and-forget");
        let mut k = f.keeper();
        let s = in_app("notepad");
        steps(&mut k, 1, &s, &[("press f2", None)], Report::Done);
        let is = |e: &&Entry| e.class == Class::Shortcut;
        let one = |k: &mut Keeper| k.look(at(0)).entries.iter().find(is).cloned();
        let e = one(&mut k).unwrap();
        let on = |what| Act::On {
            id: e.id,
            seen: e.text.clone(),
            what,
        };
        k.act(on(Do::Pause), at(0)).unwrap();
        steps(&mut k, 2, &s, &[("press f2", None)], Report::Done);
        let again = one(&mut f.keeper()).unwrap();
        assert!(
            !again.counts() && again.text != e.text,
            "learned again, and still paused"
        );

        // The page still shows what it said before.
        let seen = |e: &Entry| Act::ForgetThese(vec![(e.id, e.text.clone())]);
        k.act(seen(&e), at(0)).unwrap();
        assert!(one(&mut k).is_some(), "nobody saw this one");
        let others = k.look(at(0)).entries.len() - 1;
        k.act(seen(&again), at(0)).unwrap();
        assert!(one(&mut k).is_none());
        assert_eq!(f.keeper().look(at(0)).entries.len(), others);
    }
}
