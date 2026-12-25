//! Consent before the first frame of a real run, as the Mac app's disclosure
//! screen (`Disclosure.Consent`): the user sees who receives the screen, text
//! and audio, and says yes before anything is captured. The answer is kept
//! per set of recipients in `~/.freefall/client-consent.json`: a run whose
//! recipients were all accepted before goes ahead, a new one (another model,
//! a hosted safety check) asks again. Everything staying on this computer
//! still needs the first yes.
//!
//! `--fake` runs send the fixture frame, never this computer's screen, and do
//! not ask.

use std::collections::BTreeSet;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file the accepted recipients live in, under `~/.freefall`.
pub const FILE: &str = "client-consent.json";

/// Shows the question and reads the answer; None when no one can answer.
pub type Ask = Box<dyn FnMut(&str) -> Option<String>>;

/// What the user said to a [`Request`] in a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Accept,
    Decline,
    /// No one could be asked, or no one answered yet.
    NoOne,
}

/// Shows a request in a window. It returns at once: when the answer comes
/// later it says [`Answer::NoOne`], and the yes is stored with [`Gate::record`].
pub type Dialog = Box<dyn FnMut(&Request) -> Answer>;

/// Names the recipients and asks for a yes, once per recipient set.
pub struct Gate {
    /// Where the accepted set is kept. None: nothing is remembered (no home).
    path: Option<PathBuf>,
    /// `--yes`: the user accepted on the command line.
    yes: bool,
    /// Shows the question and reads the answer. None: no one can answer
    /// (no terminal, end of input).
    ask: Ask,
    /// Asks instead of `ask`, in an app without a terminal.
    dialog: Option<Dialog>,
    /// What is shared and how to stop, printed once the user said yes.
    sharing: Option<String>,
}

/// What still needs the user's yes ([`Gate::pending`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Everyone who would receive the screen, text or audio. Empty: it all
    /// stays on this computer, which still needs the first yes.
    pub recipients: Vec<String>,
    /// Those of them not accepted yet.
    pub new: Vec<String>,
    /// Nothing was ever accepted (or the file is unreadable).
    pub first_time: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Stored {
    accepted: BTreeSet<String>,
}

impl Gate {
    pub fn new(path: Option<PathBuf>, yes: bool, ask: Ask) -> Self {
        Gate {
            path,
            yes,
            ask,
            dialog: None,
            sharing: None,
        }
    }

    /// The gate of an app with windows: the same rules, asked through `ask`.
    pub fn with_dialog(path: PathBuf, ask: Dialog) -> Self {
        Gate {
            dialog: Some(ask),
            ..Gate::new(Some(path), false, Box::new(|_| None))
        }
    }

    /// Keep the user's yes to `recipients`, next to those accepted before.
    pub fn record(&self, recipients: &[String]) -> Result<(), String> {
        let mut accepted = self.accepted().unwrap_or_default();
        accepted.extend(recipients.iter().cloned());
        self.remember(accepted)
    }

    /// Take back every yes: the next run asks as if it were the first.
    pub fn forget(&self) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("cannot forget the consent in {}: {e}", path.display()))
            }
            _ => Ok(()),
        }
    }

    /// Print `line` (what is shared, how to stop) after the yes, not before
    /// the question.
    pub fn sharing(mut self, line: String) -> Self {
        self.sharing = Some(line);
        self
    }

    /// The gate of a real run in a terminal: `~/.freefall/client-consent.json`,
    /// the question on stderr and the answer from stdin.
    pub fn terminal(yes: bool) -> Self {
        Gate::new(default_path(), yes, Box::new(ask_terminal))
    }

    /// The recipients accepted so far; None before the first yes.
    fn accepted(&self) -> Option<BTreeSet<String>> {
        let text = std::fs::read_to_string(self.path.as_ref()?).ok()?;
        serde_json::from_str::<Stored>(&text).ok().map(|s| s.accepted)
    }

    /// What `recipients` still needs a yes for; None when all were accepted
    /// before. Reads the stored answers only: it asks no one and never waits.
    pub fn pending(&self, recipients: &[String]) -> Option<Request> {
        let before = self.accepted();
        let new: Vec<String> = recipients
            .iter()
            .filter(|r| !before.as_ref().is_some_and(|a| a.contains(*r)))
            .cloned()
            .collect();
        if before.is_some() && new.is_empty() {
            return None;
        }
        Some(Request {
            recipients: recipients.to_vec(),
            new,
            first_time: before.is_none(),
        })
    }

    fn remember(&self, accepted: BTreeSet<String>) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            create_private_dir(dir).map_err(|e| format!("cannot keep the consent in {}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(&Stored { accepted }).expect("a set of strings serializes");
        std::fs::write(path, text).map_err(|e| format!("cannot keep the consent in {}: {e}", path.display()))
    }

    /// Ok once the user accepted every name in `recipients` (now or on an
    /// earlier run); an error, and no frame, otherwise. `output` gets the
    /// line that says which way it went.
    pub fn check(&mut self, recipients: &[String], output: &mut dyn FnMut(String)) -> Result<(), String> {
        let before = self.accepted();
        let Some(request) = self.pending(recipients) else {
            output("consent: accepted on an earlier run for these recipients".into());
            output_sharing(&self.sharing, output);
            return Ok(());
        };
        let whom = if recipients.is_empty() {
            "the brain on this computer; it names no hosted service".to_string()
        } else {
            recipients.join(", ")
        };
        if self.yes {
            output(format!("consent: accepted with --yes for {whom}"));
        } else if let Some(dialog) = &mut self.dialog {
            match dialog(&request) {
                Answer::Accept => output(format!("consent: accepted for {whom}")),
                Answer::Decline => return Err("no screen sent: you did not accept".into()),
                Answer::NoOne => return Err("no screen sent: Parachute needs your yes before the first frame".into()),
            }
        } else {
            let changed = if before.is_some() {
                format!(
                    " The recipients changed since you last accepted: {} is new.",
                    request.new.join(", ")
                )
            } else {
                String::new()
            };
            let question = format!(
                "Parachute sends your screen, the text you type and the text of the app you use to {whom}, \
                 while this run lasts.{changed} No screen is sent before you accept. \
                 Press Enter to accept, or type n and Enter to stop: "
            );
            let answer = (self.ask)(&question);
            let yes = answer.as_deref().is_some_and(|a| {
                let a = a.trim().to_ascii_lowercase();
                a.is_empty() || a == "y" || a == "yes"
            });
            if !yes {
                return Err(match answer {
                    None => "no screen sent: Parachute needs your yes before the first frame, and no one could \
                             answer (no terminal). Run it in a terminal, or add --yes to accept the recipients \
                             it names."
                        .into(),
                    Some(_) => "no screen sent: you did not accept".into(),
                });
            }
            output(format!("consent: accepted for {whom}"));
        }
        self.record(recipients)?;
        output_sharing(&self.sharing, output);
        Ok(())
    }
}

fn output_sharing(sharing: &Option<String>, output: &mut dyn FnMut(String)) {
    if let Some(line) = sharing {
        output(line.clone());
    }
}

/// `~/.freefall/client-consent.json`: the user's home, USERPROFILE first on
/// Windows (a HOME set by Git Bash or MSYS may point elsewhere), HOME first
/// everywhere else.
pub fn default_path() -> Option<PathBuf> {
    let order = if cfg!(windows) {
        ["USERPROFILE", "HOME"]
    } else {
        ["HOME", "USERPROFILE"]
    };
    let home = order
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|h| !h.is_empty()))?;
    Some(Path::new(&home).join(".freefall").join(FILE))
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// The question on stderr, the answer from stdin; None when stdin is not a
/// terminal (a menu entry, a pipe) or at end of input.
fn ask_terminal(question: &str) -> Option<String> {
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        return None;
    }
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    match stdin.lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("freefall-consent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// A gate that answers `answers` in order and records each question.
    fn gate(path: &Path, yes: bool, answers: &[Option<&str>]) -> (Gate, Rc<RefCell<Vec<String>>>) {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let log = asked.clone();
        let mut answers: Vec<Option<String>> = answers.iter().map(|a| a.map(String::from)).collect();
        answers.reverse();
        let ask = Box::new(move |q: &str| {
            log.borrow_mut().push(q.to_string());
            answers.pop().flatten()
        });
        (Gate::new(Some(path.to_path_buf()), yes, ask), asked)
    }

    #[test]
    fn enter_accepts_once_per_recipient_set_and_a_new_company_asks_again() {
        let d = dir("sets");
        let path = d.join(".freefall").join(FILE);
        let mut out = Vec::new();
        let (mut g, asked) = gate(&path, false, &[Some("\n"), Some("")]);
        g.check(&names(&["Anthropic"]), &mut |l| out.push(l)).unwrap();
        assert_eq!(asked.borrow().len(), 1);
        assert!(asked.borrow()[0].contains("to Anthropic"), "{:?}", asked.borrow());
        // The same set on a later run: no question.
        g.check(&names(&["Anthropic"]), &mut |l| out.push(l)).unwrap();
        assert_eq!(asked.borrow().len(), 1);
        // A hosted safety check adds OpenAI: ask again, naming what is new.
        g.check(&names(&["Anthropic", "OpenAI"]), &mut |l| out.push(l)).unwrap();
        assert_eq!(asked.borrow().len(), 2);
        assert!(asked.borrow()[1].contains("OpenAI is new"), "{:?}", asked.borrow());
        // A subset of what was accepted is covered.
        g.check(&names(&["OpenAI"]), &mut |l| out.push(l)).unwrap();
        assert_eq!(asked.borrow().len(), 2);
        assert!(out[0].starts_with("consent: accepted for Anthropic"), "{out:?}");
        assert!(out[1].contains("earlier run"), "{out:?}");
        let stored = std::fs::read_to_string(&path).unwrap();
        assert!(stored.contains("Anthropic") && stored.contains("OpenAI"), "{stored}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "~/.freefall stays private");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn no_answer_or_a_no_sends_nothing_and_remembers_nothing() {
        let d = dir("refuse");
        let path = d.join(FILE);
        let (mut g, _) = gate(&path, false, &[None, Some("n\n")]);
        let err = g.check(&names(&["OpenAI"]), &mut |_| {}).unwrap_err();
        assert!(err.starts_with("no screen sent") && err.contains("--yes"), "{err}");
        let err = g.check(&names(&["OpenAI"]), &mut |_| {}).unwrap_err();
        assert_eq!(err, "no screen sent: you did not accept");
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn everything_local_still_needs_the_first_yes() {
        let d = dir("local");
        let path = d.join(FILE);
        let (mut g, asked) = gate(&path, false, &[None]);
        assert!(g.check(&[], &mut |_| {}).is_err());
        assert!(asked.borrow()[0].contains("names no hosted service"));
        let (mut g, _) = gate(&path, false, &[Some("y\n")]);
        g.check(&[], &mut |_| {}).unwrap();
        let (mut g, asked) = gate(&path, false, &[]);
        g.check(&[], &mut |_| {}).unwrap();
        assert!(asked.borrow().is_empty(), "accepted once");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn yes_on_the_command_line_accepts_without_asking_and_is_kept() {
        let d = dir("yes");
        let path = d.join(FILE);
        let (mut g, asked) = gate(&path, true, &[]);
        let mut out = Vec::new();
        g.check(&names(&["Google"]), &mut |l| out.push(l)).unwrap();
        assert!(asked.borrow().is_empty());
        assert_eq!(out, ["consent: accepted with --yes for Google"]);
        let (mut g, asked) = gate(&path, false, &[]);
        g.check(&names(&["Google"]), &mut |_| {}).unwrap();
        assert!(asked.borrow().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_corrupt_consent_file_asks_again_and_is_replaced() {
        let d = dir("corrupt");
        let path = d.join(FILE);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&path, b"{not json").unwrap();
        let (mut g, asked) = gate(&path, false, &[None]);
        assert!(g.check(&names(&["OpenAI"]), &mut |_| {}).is_err());
        assert_eq!(asked.borrow().len(), 1, "an unreadable file is no yes");
        let (mut g, _) = gate(&path, false, &[Some("")]);
        g.check(&names(&["OpenAI"]), &mut |_| {}).unwrap();
        let (mut g, asked) = gate(&path, false, &[]);
        g.check(&names(&["OpenAI"]), &mut |_| {}).unwrap();
        assert!(asked.borrow().is_empty(), "the new yes replaced it");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A gate with a window that gives `answers` in order and records each request.
    fn window(path: &Path, answers: &[Answer]) -> (Gate, Rc<RefCell<Vec<Request>>>) {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let log = asked.clone();
        let mut answers = answers.to_vec();
        answers.reverse();
        let ask = Box::new(move |r: &Request| {
            log.borrow_mut().push(r.clone());
            answers.pop().unwrap_or(Answer::NoOne)
        });
        (Gate::with_dialog(path.to_path_buf(), ask), asked)
    }

    #[test]
    fn a_window_asks_once_per_recipient_set_and_names_what_is_new() {
        let d = dir("window");
        let path = d.join(FILE);
        let (mut g, asked) = window(&path, &[Answer::Accept, Answer::Accept]);
        let mut out = Vec::new();
        for to in [
            &["Anthropic"][..],
            &["Anthropic"],
            &["Anthropic", "OpenAI"],
            &["OpenAI"],
        ] {
            g.check(&names(to), &mut |l| out.push(l)).unwrap();
        }
        let request = |to: &[&str], new: &[&str], first_time| Request {
            recipients: names(to),
            new: names(new),
            first_time,
        };
        assert_eq!(
            *asked.borrow(),
            [
                request(&["Anthropic"], &["Anthropic"], true),
                request(&["Anthropic", "OpenAI"], &["OpenAI"], false)
            ]
        );
        assert_eq!(out[0], "consent: accepted for Anthropic");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_window_without_a_yes_sends_nothing_and_remembers_nothing() {
        let d = dir("window-no");
        let path = d.join(FILE);
        let (mut g, asked) = window(&path, &[Answer::Decline, Answer::NoOne]);
        for _ in 0..2 {
            let err = g.check(&names(&["OpenAI"]), &mut |_| {}).unwrap_err();
            assert!(err.starts_with("no screen sent"), "{err}");
        }
        assert!(g.check(&[], &mut |_| {}).is_err(), "all local needs the first yes too");
        assert_eq!(asked.borrow().len(), 3);
        assert!(!path.exists());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&path, b"{not json").unwrap();
        assert!(g.pending(&[]).unwrap().first_time, "an unreadable file is no yes");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_yes_stored_later_counts_and_can_be_taken_back() {
        let d = dir("record");
        let (g, asked) = window(&d.join(FILE), &[]);
        g.record(&names(&["Anthropic"])).unwrap();
        g.record(&names(&["OpenAI"])).unwrap();
        assert_eq!(g.pending(&names(&["OpenAI", "Anthropic"])), None, "both are kept");
        g.forget().unwrap();
        g.forget().unwrap();
        assert!(g.pending(&[]).unwrap().first_time);
        assert!(asked.borrow().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_sharing_line_comes_after_the_yes_only() {
        let d = dir("sharing");
        let path = d.join(FILE);
        let mut out = Vec::new();
        let (g, asked) = gate(&path, false, &[None, Some("")]);
        let mut g = g.sharing("Parachute is sharing your full screen".into());
        assert!(g.check(&names(&["OpenAI"]), &mut |l| out.push(l)).is_err());
        assert!(out.is_empty(), "{out:?}");
        assert!(asked.borrow()[0].contains("No screen is sent before you accept"));
        g.check(&names(&["OpenAI"]), &mut |l| out.push(l)).unwrap();
        assert_eq!(
            out,
            ["consent: accepted for OpenAI", "Parachute is sharing your full screen"]
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
