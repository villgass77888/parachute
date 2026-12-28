//! A `confirm.request` waiting for the user. Silence is a no: the question
//! closes itself, and only a yes given to it, after it had time to be read,
//! is a yes. [`crate::Client`] keeps the one open question and answers the brain.

use std::time::{Duration, Instant};

use crate::protocol::ConfirmRequest;

/// How long a question stays open without an answer.
pub const WAIT: Duration = Duration::from_secs(3);
const WAIT_MIN: Duration = Duration::from_secs(1);
const WAIT_MAX: Duration = Duration::from_secs(10);
/// A yes this soon was meant for something else: a click or a key already on
/// its way when the question appeared.
pub const SETTLE: Duration = Duration::from_millis(500);
/// In drive mode a yes goes out once the user's hands have rested this long,
/// so that a hand on its way from the button is no takeover of what it allowed.
pub const REST: Duration = Duration::from_millis(300);
/// Then at the latest, resting or not.
pub const REST_MAX: Duration = Duration::from_millis(1500);
/// The brain gives up after 60 s and ignores a later reply.
const HOLD_MAX: Duration = Duration::from_secs(55);

/// Why a question closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Answered,
    TimedOut,
    /// One Esc from the user.
    Escape,
    /// The user stopped the session.
    Stopped,
    /// The brain asked something else.
    Replaced,
    TaskEnded,
    SessionEnded,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Show this and wait for an answer. `summary` is for the screen: it can
    /// hold text about to be typed, so a log takes it through
    /// [`crate::typed::without_typed_text`].
    Asked {
        id: String,
        summary: String,
        wait: Duration,
    },
    /// The question is over; said once. Everything but a yes is a no.
    Closed { id: String, approved: bool, end: End },
}

#[derive(Debug, Clone)]
pub(crate) struct Pending {
    pub id: String,
    pub summary: String,
    arrived: Instant,
    until: Instant,
    /// Never open past this, held or not.
    last: Instant,
    /// The time left when the countdown was paused.
    paused: Option<Duration>,
    /// The user said yes then, and it has not gone out yet.
    yes: Option<Instant>,
    /// They last moved, pressed or let go of something then.
    moved: Instant,
}

impl Pending {
    pub fn new(r: &ConfirmRequest, wait: Duration, now: Instant) -> Self {
        let (mut wait, mut longest) = (wait.clamp(WAIT_MIN, WAIT_MAX), HOLD_MAX);
        if r.countdown_s > 0.0 {
            // A brain that gives up sooner than this client does.
            let theirs = Duration::from_secs_f64(r.countdown_s.min(60.0));
            (wait, longest) = (wait.min(theirs), longest.min(theirs));
        }
        Pending {
            id: r.confirm_id.clone(),
            summary: r.summary.clone(),
            arrived: now,
            until: now + wait,
            last: now + longest,
            paused: None,
            yes: None,
            moved: now,
        }
    }

    pub fn wait(&self) -> Duration {
        self.until - self.arrived
    }

    /// When it closes by itself.
    pub fn deadline(&self) -> Instant {
        if self.paused.is_some() || self.yes.is_some() {
            self.last
        } else {
            self.until
        }
    }

    pub fn takes_a_yes(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.arrived) >= SETTLE && now < self.deadline()
    }

    /// A yes that counts, kept until the hands rest. The first one stays.
    pub fn say_yes(&mut self, now: Instant) {
        if self.yes.is_none() {
            (self.yes, self.moved) = (Some(now), now);
        }
    }

    /// The user did something.
    pub fn moved(&mut self, now: Instant) {
        self.moved = now;
    }

    /// When a kept yes goes out, if nothing more happens. None: there is none.
    pub fn yes_goes(&self) -> Option<Instant> {
        self.yes.map(|yes| (self.moved + REST).min(yes + REST_MAX))
    }

    /// Pause the countdown, or carry on with the time that was left.
    pub fn hold(&mut self, on: bool, now: Instant) {
        match (on, self.paused) {
            (true, None) => self.paused = Some(self.until.saturating_duration_since(now)),
            (false, Some(left)) => {
                self.until = (now + left).min(self.last);
                self.paused = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(countdown_s: f64, wait: Duration) -> (Pending, Instant) {
        let now = Instant::now();
        let r = ConfirmRequest {
            confirm_id: "k".into(),
            cmd_id: None,
            summary: "press return (send)".into(),
            countdown_s,
        };
        (Pending::new(&r, wait, now), now)
    }
    const fn s(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn the_wait_is_the_clients_within_its_limits() {
        for (countdown, wait, want) in [
            (60.0, WAIT, s(3)),
            (0.0, WAIT, s(3)),
            (-1.0, s(4), s(4)),
            (60.0, Duration::ZERO, s(1)),
            (60.0, s(600), s(10)),
            (f64::MAX, s(5), s(5)),
            (2.0, s(5), s(2)),
        ] {
            assert_eq!(ask(countdown, wait).0.wait(), want, "{countdown} {wait:?}");
        }
    }

    #[test]
    fn a_yes_counts_only_between_the_settle_time_and_the_end() {
        let (p, t) = ask(60.0, s(3));
        assert!(!p.takes_a_yes(t));
        assert!(!p.takes_a_yes(t + Duration::from_millis(499)));
        assert!(p.takes_a_yes(t + SETTLE));
        assert!(p.takes_a_yes(t + Duration::from_millis(2999)));
        assert!(!p.takes_a_yes(t + s(3)));
    }

    #[test]
    fn a_kept_yes_goes_when_the_hands_rest_and_never_later_than_its_limit() {
        let ms = Duration::from_millis;
        let (mut p, t) = ask(60.0, s(3));
        assert_eq!(p.yes_goes(), None);
        p.moved(t + s(1));
        let yes = t + ms(2900);
        p.say_yes(yes);
        assert_eq!(p.yes_goes(), Some(yes + REST));
        assert_eq!(p.deadline(), t + s(55), "it came in time: the countdown is over");
        p.moved(yes + ms(200));
        assert_eq!(p.yes_goes(), Some(yes + ms(500)));
        p.say_yes(yes + ms(400));
        p.moved(yes + ms(1400));
        assert_eq!(p.yes_goes(), Some(yes + REST_MAX));
    }

    #[test]
    fn a_held_countdown_carries_on_where_it_was_and_never_passes_the_cap() {
        let (mut p, t) = ask(60.0, s(3));
        p.hold(true, t + s(1));
        assert_eq!(p.deadline(), t + s(55));
        p.hold(true, t + s(2)); // said again: the pause does not start over
        p.hold(false, t + s(20));
        assert_eq!(p.deadline(), t + s(22));
        p.hold(false, t + s(21));
        assert_eq!(p.deadline(), t + s(22));
        p.hold(true, t + s(21));
        p.hold(false, t + Duration::from_millis(54_500));
        assert_eq!(p.deadline(), t + s(55));
        assert!(!p.takes_a_yes(t + s(55)));
        // Pausing can not reopen one that is over.
        let (mut p, t) = ask(60.0, s(3));
        p.hold(true, t + s(9));
        p.hold(false, t + s(9));
        assert_eq!(p.deadline(), t + s(9));
    }
}
