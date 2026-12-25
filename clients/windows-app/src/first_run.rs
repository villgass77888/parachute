//! The pages before the first request, and the question when a new company
//! would receive data: what each says, and what each button does. Pure; the
//! window is `win::pages`.
//!
//! There is one way to a yes: the page that names the recipients was shown,
//! its "I agree" was pressed, and at the first run the page on how to stop
//! came after it. Closing the window anywhere means no.

use std::time::Duration;

use freefall_client_core::consent::Request;
use freefall_client_core::protocol::Mode;
use freefall_windows::capability::Capability;

use crate::shell::{MODES, mode_meaning, mode_name};

/// A yes counts only this long after its page appeared: the second click of a
/// double click on "Next" lands on the next page's button.
pub const SETTLE: Duration = Duration::from_millis(700);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// What Parachute does, and the modes.
    What,
    /// What is captured and who receives it.
    Shares,
    /// How to stop it.
    Stopping,
    /// Can this computer do it?
    Checks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// The main button, this long after the page appeared.
    Main(Duration),
    Back,
    /// "Not now", Esc, or the window was closed.
    Leave,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Draw the page again: it changed, or the press did not count.
    Show,
    /// The user's yes to these. Keep it, then call [`Pages::stored`].
    Store(Vec<String>),
    /// Close; no yes was given.
    Declined,
    /// Close; the yes is stored.
    Done,
}

pub struct Pages {
    request: Request,
    page: Page,
    agreed: bool,
    stored: bool,
    problem: Option<String>,
    /// None while the checks run.
    capability: Option<Capability>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Title,
    Heading,
    Body,
    Muted,
    /// Something is wrong.
    Problem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub style: Style,
    pub text: String,
}

/// One page as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub blocks: Vec<Block>,
    pub main: &'static str,
    pub back: bool,
    pub leave: Option<&'static str>,
    /// The button that has the keyboard first. Never the one that agrees.
    pub focus_leave: bool,
}

impl Pages {
    pub fn new(request: Request) -> Pages {
        Pages {
            page: if request.first_time { Page::What } else { Page::Shares },
            request,
            agreed: false,
            stored: false,
            problem: None,
            capability: None,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn press(&mut self, press: Press) -> Outcome {
        match (self.page, press) {
            (Page::Checks, _) => Outcome::Done,
            (_, Press::Leave) => Outcome::Declined,
            (Page::What, Press::Main(_)) => self.show(Page::Shares),
            (Page::Shares, Press::Main(after)) => {
                if after < SETTLE {
                    return Outcome::Show;
                }
                self.agreed = true;
                match self.request.first_time {
                    true => self.show(Page::Stopping),
                    false => Outcome::Store(self.request.recipients.clone()),
                }
            }
            (Page::Stopping, Press::Main(_)) if self.agreed => Outcome::Store(self.request.recipients.clone()),
            (Page::Stopping, _) => {
                self.agreed = false;
                self.show(Page::Shares)
            }
            (Page::Shares, Press::Back) if self.request.first_time => self.show(Page::What),
            (Page::What | Page::Shares, Press::Back) => Outcome::Show,
        }
    }

    fn show(&mut self, page: Page) -> Outcome {
        self.page = page;
        self.problem = None;
        Outcome::Show
    }

    /// Whether the yes could be kept. Only then does it count.
    pub fn stored(&mut self, result: Result<(), String>) -> Outcome {
        match result {
            Ok(()) if self.request.first_time => {
                self.stored = true;
                self.show(Page::Checks)
            }
            Ok(()) => {
                self.stored = true;
                Outcome::Done
            }
            Err(problem) => {
                self.problem = Some(problem);
                Outcome::Show
            }
        }
    }

    /// The user said yes and it is kept: requests may be sent.
    pub fn may_send(&self) -> bool {
        self.stored
    }

    pub fn checked(&mut self, capability: Capability) {
        self.capability = Some(capability);
    }

    pub fn view(&self) -> View {
        let mut blocks = Vec::new();
        let mut add = |style, text: String| blocks.push(Block { style, text });
        match self.page {
            Page::What => {
                add(Style::Title, "Welcome".into());
                add(
                    Style::Body,
                    "Ask for something in your own words. Parachute looks at your screen and works out the steps. \
                     The mode decides what it may do:"
                        .into(),
                );
                for mode in MODES {
                    let later = if mode == Mode::Drive {
                        " (not available yet)"
                    } else {
                        ""
                    };
                    add(Style::Heading, format!("{}{later}", mode_name(mode)));
                    add(Style::Body, mode_meaning(mode).into());
                }
                add(Style::Muted, "It starts in Dry-run.".into());
            }
            Page::Shares => {
                let first = self.request.first_time;
                add(
                    Style::Title,
                    if first {
                        "What is shared, and with whom"
                    } else {
                        "Someone new would receive your data"
                    }
                    .into(),
                );
                add(
                    Style::Body,
                    "While it works on a request, Parachute sends pictures of your screen, the text of the app you \
                     use, and what you type to it. Between requests it captures nothing."
                        .into(),
                );
                if self.request.recipients.is_empty() {
                    add(Style::Heading, "Who receives it: nobody yet".into());
                    add(
                        Style::Body,
                        "Everything stays on this computer. When you pick a model that runs elsewhere, Parachute \
                         names the company and asks you first."
                            .into(),
                    );
                } else {
                    add(Style::Heading, "Who receives it".into());
                    for name in &self.request.recipients {
                        let new = if !first && self.request.new.contains(name) {
                            " (new)"
                        } else {
                            ""
                        };
                        add(Style::Body, format!("\u{2022} {name}{new}"));
                    }
                    add(
                        Style::Muted,
                        "What they keep, and for how long, is in their own terms.".into(),
                    );
                }
                add(Style::Muted, "Nothing is captured or sent before you agree.".into());
            }
            Page::Stopping => {
                add(Style::Title, "How to stop it".into());
                add(Style::Heading, "Press Esc twice".into());
                add(Style::Body, "It works from any app and stops the task at once.".into());
                add(
                    Style::Heading,
                    "Or right-click the Parachute icon and choose Stop".into(),
                );
                add(
                    Style::Body,
                    "The icon is at the right end of the taskbar, perhaps behind the small arrow.".into(),
                );
                add(Style::Heading, "One exception".into());
                add(
                    Style::Body,
                    "While a window that runs as administrator is in front, Windows may keep Esc from Parachute. \
                     Click another window first, or use the icon."
                        .into(),
                );
            }
            Page::Checks => {
                add(Style::Title, "Can this computer do it?".into());
                match &self.capability {
                    None => add(Style::Body, "Checking\u{2026}".into()),
                    Some(found) => {
                        for (ok, text) in check_lines(found) {
                            add(if ok { Style::Body } else { Style::Problem }, text);
                        }
                    }
                }
            }
        }
        if let Some(problem) = &self.problem {
            add(Style::Problem, problem.clone());
        }
        View {
            blocks,
            main: match self.page {
                Page::What | Page::Stopping => "Next",
                Page::Shares => "I agree",
                Page::Checks => "Done",
            },
            back: self.page == Page::Stopping || self.page == Page::Shares && self.request.first_time,
            leave: (self.page != Page::Checks).then_some("Not now"),
            focus_leave: self.page == Page::Shares,
        }
    }
}

/// What the checks found, one line each; false when something is wrong.
fn check_lines(found: &Capability) -> Vec<(bool, String)> {
    let line = |result: &Result<(), String>, good: &str, bad: &str| match result {
        Ok(()) => (true, format!("\u{2713} {good}")),
        Err(why) => (false, format!("{bad} ({why})")),
    };
    let mut lines = vec![
        line(
            &found.capture,
            "It can see your screen while it works.",
            "It cannot see the screen here.",
        ),
        line(
            &found.ui_automation,
            "It can read the buttons and text of other apps.",
            "It cannot read other apps here.",
        ),
        line(
            &found.stop_keys,
            "Esc twice will stop it.",
            "It cannot hear Esc here, so it will not start a task.",
        ),
    ];
    if found.administrator {
        lines.push((
            false,
            "Parachute runs as administrator. It does not need that, and it gives a mistake more power. Quit it and \
             start it normally."
                .into(),
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATER: Duration = Duration::from_secs(2);

    fn request(to: &[&str], new: &[&str], first_time: bool) -> Request {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        Request {
            recipients: names(to),
            new: names(new),
            first_time,
        }
    }

    fn first() -> Pages {
        Pages::new(request(&["Anthropic"], &["Anthropic"], true))
    }

    fn text(p: &Pages) -> String {
        p.view().blocks.iter().map(|b| b.text.clone() + "\n").collect()
    }

    #[test]
    fn the_first_run_goes_through_every_page_and_stores_the_yes_at_the_end() {
        let mut p = first();
        let yes = vec!["Anthropic".to_string()];
        assert_eq!(p.page(), Page::What);
        assert_eq!(p.press(Press::Main(LATER)), Outcome::Show);
        assert_eq!(p.page(), Page::Shares);
        assert_eq!(p.press(Press::Main(LATER)), Outcome::Show);
        assert_eq!(p.page(), Page::Stopping);
        assert!(!p.may_send());
        assert_eq!(p.press(Press::Main(LATER)), Outcome::Store(yes));
        assert!(!p.may_send(), "not kept yet");
        assert_eq!(p.stored(Err("the disk is full".into())), Outcome::Show);
        assert!(!p.may_send() && p.page() == Page::Stopping && text(&p).contains("the disk is full"));
        assert_eq!(p.stored(Ok(())), Outcome::Show);
        assert!(p.may_send() && p.page() == Page::Checks);
        assert_eq!(p.press(Press::Leave), Outcome::Done);
    }

    /// Every way to press three kinds of buttons, up to seven presses long.
    #[test]
    fn no_way_through_the_pages_gives_a_yes_without_the_recipients_accepted() {
        let presses = [
            Press::Main(LATER),
            Press::Main(Duration::ZERO),
            Press::Back,
            Press::Leave,
        ];
        let mut yes = 0;
        for first_time in [true, false] {
            for mut n in 0..4usize.pow(7) {
                let mut p = Pages::new(request(&["Anthropic"], &["Anthropic"], first_time));
                // The recipients' page was shown and its button pressed in time.
                let mut accepted = false;
                for _ in 0..7 {
                    let press = presses[n % 4];
                    n /= 4;
                    if p.page() == Page::Shares {
                        assert!(text(&p).contains("Anthropic"));
                        accepted = press == Press::Main(LATER);
                    }
                    match p.press(press) {
                        Outcome::Show => assert!(!p.may_send()),
                        Outcome::Store(_) => {
                            assert!(accepted);
                            p.stored(Ok(()));
                            yes += 1;
                            break;
                        }
                        Outcome::Declined | Outcome::Done => {
                            assert!(!p.may_send());
                            break;
                        }
                    }
                }
            }
        }
        assert!(yes > 0);
    }

    #[test]
    fn the_second_click_of_a_double_click_does_not_agree() {
        let mut p = first();
        p.press(Press::Main(LATER));
        assert_eq!(p.press(Press::Main(Duration::from_millis(400))), Outcome::Show);
        assert_eq!(p.page(), Page::Shares);
        assert!(p.view().focus_leave, "nor does Enter pressed twice");
    }

    #[test]
    fn a_new_company_is_named_as_new_and_needs_one_page() {
        let mut p = Pages::new(request(&["Anthropic", "OpenAI"], &["OpenAI"], false));
        let said = text(&p);
        assert!(
            said.contains("OpenAI (new)") && said.contains("Anthropic\n") && said.contains("Someone new"),
            "{said}"
        );
        assert!(!p.view().back);
        assert_eq!(p.press(Press::Back), Outcome::Show);
        assert_eq!(
            p.press(Press::Main(LATER)),
            Outcome::Store(vec!["Anthropic".into(), "OpenAI".into()])
        );
        assert_eq!(p.stored(Ok(())), Outcome::Done);
        assert!(p.may_send());
    }

    #[test]
    fn the_pages_say_what_the_user_has_to_know() {
        let mut p = Pages::new(request(&[], &[], true));
        for mode in ["Dry-run", "Background", "Guide", "Drive (not available yet)"] {
            assert!(text(&p).contains(mode), "{mode}");
        }
        p.press(Press::Main(LATER));
        assert!(text(&p).contains("nobody yet") && text(&p).contains("before you agree"));
        p.press(Press::Main(LATER));
        for words in ["Esc twice", "choose Stop", "runs as administrator"] {
            assert!(text(&p).contains(words), "{words}");
        }
        p.press(Press::Main(LATER));
        p.stored(Ok(()));
        assert!(text(&p).contains("Checking"));
        p.checked(Capability {
            capture: Ok(()),
            ui_automation: Err("COM".into()),
            stop_keys: Ok(()),
            administrator: true,
        });
        let wrong: Vec<_> = p
            .view()
            .blocks
            .into_iter()
            .filter(|b| b.style == Style::Problem)
            .collect();
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert!(wrong[0].text.contains("cannot read other apps") && wrong[1].text.contains("administrator"));
    }
}
