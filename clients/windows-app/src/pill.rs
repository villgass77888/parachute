//! The question before a risky step, pure: which click is the user's yes.
//! `win::pill` shows it. A no counts from anywhere; a yes needs every rule of
//! [`Pill::down`] and [`Pill::up`], so the agent can not give one.

use std::time::{Duration, Instant};

use freefall_client_core::confirm;
use freefall_windows::keys::EXTRA_INFO;

use crate::filter;

/// The question must have been on screen this long. The core counts the same
/// from its arrival, which is earlier.
pub const READ: Duration = confirm::SETTLE;
/// How old the press that the input hooks saw may be.
pub const FRESH: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    /// What Parachute wants to do. It can hold text about to be typed.
    pub summary: String,
    pub wait: Duration,
}

/// Where an answer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// "Do it now", by every rule here.
    Click,
    Cancel,
    /// Its window was closed.
    Closed,
    /// It could not be shown.
    NotShown,
}

impl How {
    /// For the log.
    pub fn words(self) -> &'static str {
        match self {
            How::Click => "the user clicked \"Do it now\"",
            How::Cancel => "Cancel was clicked",
            How::Closed => "its window was closed",
            How::NotShown => "it could not be shown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Yes,
    No,
    Elsewhere,
}

/// What Windows says about a press of the left button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    /// GetMessageExtraInfo.
    pub extra: usize,
    /// How long ago the agent last sent or posted input.
    pub agent: Option<Duration>,
    /// The button is down right now, whatever the message says.
    pub held: bool,
    /// How long ago the hooks saw the user press the button on "Do it now".
    pub seen: Option<Duration>,
}

#[derive(Debug, Clone)]
pub struct Pill {
    pub question: Question,
    shown: Instant,
    until: Instant,
    /// The time left when the countdown was paused.
    paused: Option<Duration>,
    /// Where the button went down.
    armed: Spot,
}

impl Pill {
    /// `now`: the moment it came on screen.
    pub fn new(question: Question, now: Instant) -> Pill {
        Pill {
            shown: now,
            until: now + question.wait,
            paused: None,
            armed: Spot::Elsewhere,
            question,
        }
    }

    /// The countdown, for the screen. The core's own ends the question.
    pub fn left(&self, now: Instant) -> Duration {
        self.paused.unwrap_or(self.until.saturating_duration_since(now))
    }

    pub fn paused(&self) -> bool {
        self.paused.is_some()
    }

    /// The pointer is over it, or no longer. True when that is new.
    pub fn hold(&mut self, on: bool, now: Instant) -> bool {
        match (on, self.paused) {
            (true, None) => self.paused = Some(self.left(now)),
            (false, Some(left)) => {
                self.until = now + left;
                self.paused = None;
            }
            _ => return false,
        }
        true
    }

    /// The button went down. An error says why it can not become a yes.
    pub fn down(&mut self, spot: Spot, press: Press, now: Instant) -> Result<(), &'static str> {
        self.armed = Spot::Elsewhere;
        if spot == Spot::Yes {
            by_the_user(press.extra, press.agent)?;
            if !press.held {
                return Err("the button is not down");
            }
            if press.seen.is_none_or(|ago| ago > FRESH) {
                return Err("the input hooks saw no such press");
            }
            if now.saturating_duration_since(self.shown) < READ {
                return Err("too soon to have been read");
            }
        }
        self.armed = spot;
        Ok(())
    }

    /// The button went up. The answer, if this is one.
    pub fn up(&mut self, spot: Spot, extra: usize, agent: Option<Duration>) -> Option<bool> {
        let armed = std::mem::replace(&mut self.armed, Spot::Elsewhere);
        match (armed, spot) {
            (Spot::Yes, Spot::Yes) => by_the_user(extra, agent).ok().map(|()| true),
            (Spot::No, Spot::No) => Some(false),
            _ => None,
        }
    }

    /// The press is over without a click.
    pub fn disarm(&mut self) {
        self.armed = Spot::Elsewhere;
    }

    pub fn armed(&self) -> Spot {
        self.armed
    }
}

fn by_the_user(extra: usize, agent: Option<Duration>) -> Result<(), &'static str> {
    if extra == EXTRA_INFO {
        return Err("the agent sent it");
    }
    if filter::from_agent(extra, agent) {
        return Err("too close to the agent's own input");
    }
    Ok(())
}

/// Text of the summary that is shown at most, before and after the gap.
const START: usize = 420;
const END: usize = 120;

/// The summary for the screen. It names what it leaves out, and shows what
/// could turn or hide text as a dot.
pub fn readable(summary: &str) -> String {
    let hides = |c: char| {
        c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
    };
    let clean: Vec<char> = summary.chars().map(|c| if hides(c) { '\u{B7}' } else { c }).collect();
    if clean.len() <= START + END {
        return clean.into_iter().collect();
    }
    let (start, end) = (&clean[..START], &clean[clean.len() - END..]);
    let gone = clean.len() - START - END;
    format!(
        "{} [{gone} more characters] {}",
        start.iter().collect::<String>(),
        end.iter().collect::<String>()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pill(wait: u64) -> (Pill, Instant) {
        let now = Instant::now();
        let question = Question {
            id: "k".into(),
            summary: "press return (send)".into(),
            wait: Duration::from_secs(wait),
        };
        (Pill::new(question, now), now)
    }

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A press by the user's hand.
    const USER: Press = Press {
        extra: 0,
        agent: None,
        held: true,
        seen: Some(ms(2)),
    };

    #[test]
    fn a_click_by_the_user_is_a_yes() {
        let (mut p, t) = pill(3);
        assert_eq!(p.down(Spot::Yes, USER, t + READ), Ok(()));
        assert_eq!(p.up(Spot::Yes, 0, None), Some(true));
        assert_eq!(p.up(Spot::Yes, 0, None), None, "one press, one answer");
        let long_ago = Press {
            agent: Some(filter::SETTLE),
            seen: Some(FRESH),
            ..USER
        };
        assert_eq!(p.down(Spot::Yes, long_ago, t + ms(900)), Ok(()));
        assert_eq!(p.up(Spot::Yes, 0, Some(filter::SETTLE)), Some(true));
    }

    #[test]
    fn each_rule_alone_keeps_a_press_from_being_a_yes() {
        for (name, press, at) in [
            (
                "tagged",
                Press {
                    extra: EXTRA_INFO,
                    ..USER
                },
                READ,
            ),
            (
                "the agent just now",
                Press {
                    agent: Some(ms(299)),
                    ..USER
                },
                READ,
            ),
            (
                "the agent right now",
                Press {
                    agent: Some(ms(0)),
                    ..USER
                },
                READ,
            ),
            ("a posted message", Press { held: false, ..USER }, READ),
            ("no hook saw it", Press { seen: None, ..USER }, READ),
            (
                "an older press",
                Press {
                    seen: Some(ms(501)),
                    ..USER
                },
                READ,
            ),
            ("too soon", USER, ms(499)),
        ] {
            let (mut p, t) = pill(3);
            assert!(p.down(Spot::Yes, press, t + at).is_err(), "{name}");
            assert_eq!(p.up(Spot::Yes, 0, None), None, "{name}");
        }
        // The release too.
        for (extra, agent) in [(EXTRA_INFO, None), (0, Some(ms(299)))] {
            let (mut p, t) = pill(3);
            p.down(Spot::Yes, USER, t + READ).unwrap();
            assert_eq!(p.up(Spot::Yes, extra, agent), None);
        }
    }

    #[test]
    fn both_halves_must_be_on_the_same_button() {
        for (down, up) in [
            (Spot::Elsewhere, Spot::Yes),
            (Spot::No, Spot::Yes),
            (Spot::Yes, Spot::Elsewhere),
            (Spot::Yes, Spot::No),
        ] {
            let (mut p, t) = pill(3);
            p.down(down, USER, t + READ).unwrap();
            assert_eq!(p.up(up, 0, None), None, "{down:?} {up:?}");
        }
        let (mut p, t) = pill(3);
        assert_eq!(p.up(Spot::Yes, 0, None), None, "a release alone");
        p.down(Spot::Yes, USER, t + READ).unwrap();
        p.disarm();
        assert_eq!(p.up(Spot::Yes, 0, None), None);
        // A press that did not count also ends the one before it.
        p.down(Spot::Yes, USER, t + READ).unwrap();
        assert!(p.down(Spot::Yes, Press { held: false, ..USER }, t + READ).is_err());
        assert_eq!(p.up(Spot::Yes, 0, None), None);
    }

    #[test]
    fn a_no_counts_whatever_it_came_from() {
        let (mut p, t) = pill(3);
        let anything = Press {
            extra: EXTRA_INFO,
            agent: Some(ms(0)),
            held: false,
            seen: None,
        };
        assert_eq!(p.down(Spot::No, anything, t), Ok(()));
        assert_eq!(p.up(Spot::No, EXTRA_INFO, Some(ms(0))), Some(false));
    }

    #[test]
    fn the_countdown_waits_while_the_pointer_is_over_it() {
        let (mut p, t) = pill(3);
        assert_eq!(p.left(t + ms(1000)), ms(2000));
        assert!(p.hold(true, t + ms(1000)));
        assert!(!p.hold(true, t + ms(1500)), "nothing new");
        assert_eq!((p.left(t + ms(9000)), p.paused()), (ms(2000), true));
        assert!(p.hold(false, t + ms(9000)));
        assert!(!p.hold(false, t + ms(9100)));
        assert_eq!(p.left(t + ms(10_000)), ms(1000));
        assert_eq!(p.left(t + ms(60_000)), ms(0));
    }

    #[test]
    fn a_summary_hides_nothing_without_saying_so() {
        assert_eq!(readable("press return (send)"), "press return (send)");
        assert_eq!(readable("a\nb\u{202E}c\u{200B}"), "a\u{B7}b\u{B7}c\u{B7}");
        let long = readable(&("x".repeat(START) + &"y".repeat(1000) + &"z".repeat(END)));
        assert!(long.contains(&format!(
            "{} [1000 more characters] {}",
            "x".repeat(START),
            "z".repeat(END)
        )));
        assert!(!long.contains('y'));
        let whole = "\u{e9}".repeat(START + END);
        assert_eq!(readable(&whole), whole);
    }
}
