//! Low-level keyboard and mouse hook data to the core's user events, pure.
//! The real monitor (`win::monitor`) installs WH_KEYBOARD_LL and WH_MOUSE_LL
//! on a thread of its own, never swallows an event (always CallNextHookEx),
//! and feeds these to the session: Esc twice stops everything, other user
//! input while the agent works takes over.
//!
//! The agent's own SendInput records carry `EVENT_TAG` in dwExtraInfo, so the
//! arbiter ignores them. Input injected by any other program has another tag
//! and counts as the user's, which is the safe side. Background mode posts
//! window messages that never pass through these hooks.

use std::time::Duration;

use freefall_client_core::safety::{UserEvent, UserEventKind};

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_XBUTTONDOWN: u32 = 0x020B;
pub const WM_XBUTTONUP: u32 = 0x020C;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const VK_ESCAPE: u32 = 0x1B;

/// What a GetMessageW return value means for a message loop: a message to
/// dispatch (non-zero), WM_QUIT (0), or an error (-1). Treating -1 as a
/// message, as `BOOL::as_bool` does, spins the loop forever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pumped {
    Message,
    Quit,
    Failed,
}

pub fn pumped(get_message: i32) -> Pumped {
    match get_message {
        0 => Pumped::Quit,
        -1 => Pumped::Failed,
        _ => Pumped::Message,
    }
}

/// When the hook thread dies, Esc twice can no longer be seen: the session
/// stops as if the user pressed it (fail-safe), and the run ends.
pub fn hooks_lost(t: f64) -> [UserEvent; 2] {
    let esc = |t| UserEvent {
        kind: UserEventKind::KeyDown { escape: true },
        tag: 0,
        t,
    };
    [esc(t), esc(t + 0.01)]
}

/// Input that stops a typed line in drive mode: a key or button press or a
/// scroll by the user, not the agent's own tagged input. Releases and plain
/// pointer moves do not count.
pub fn counts_as_user_input(e: &UserEvent) -> bool {
    e.tag != freefall_client_core::safety::EVENT_TAG
        && matches!(
            e.kind,
            UserEventKind::KeyDown { .. } | UserEventKind::MouseDown | UserEventKind::Scroll
        )
}

/// Windows takes a slow low-level hook away without telling its program. So
/// before the first drive input the agent sends one tagged move of zero
/// distance: the pointer stays, and hooks that are alive report it.
pub fn is_proof(e: &UserEvent) -> bool {
    e.tag == freefall_client_core::safety::EVENT_TAG && e.kind == UserEventKind::MouseMove
}

/// How long the hooks may take to report the move, and how often to look.
pub const PROOF_WAIT: Duration = Duration::from_millis(200);
const PROOF_LOOK: Duration = Duration::from_millis(5);

/// True when `seen` (a count of [`is_proof`] events) rises after `nudge`
/// within [`PROOF_WAIT`]. `pause` sleeps.
pub fn prove(seen: &dyn Fn() -> u64, nudge: &mut dyn FnMut(), pause: &mut dyn FnMut(Duration)) -> bool {
    let before = seen();
    nudge();
    let mut waited = Duration::ZERO;
    while seen() == before {
        if waited >= PROOF_WAIT {
            return false;
        }
        pause(PROOF_LOOK);
        waited += PROOF_LOOK;
    }
    true
}

/// KBDLLHOOKSTRUCT fields to an event. `extra` is dwExtraInfo.
pub fn keyboard(wparam: u32, vk: u32, extra: usize, t: f64) -> Option<UserEvent> {
    let kind = match wparam {
        WM_KEYDOWN | WM_SYSKEYDOWN => UserEventKind::KeyDown {
            escape: vk == VK_ESCAPE,
        },
        WM_KEYUP | WM_SYSKEYUP => UserEventKind::KeyUp,
        _ => return None,
    };
    Some(UserEvent {
        kind,
        tag: extra as i64,
        t,
    })
}

/// MSLLHOOKSTRUCT fields to an event. `extra` is dwExtraInfo.
pub fn mouse(wparam: u32, extra: usize, t: f64) -> Option<UserEvent> {
    let kind = match wparam {
        WM_MOUSEMOVE => UserEventKind::MouseMove,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => UserEventKind::MouseDown,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => UserEventKind::MouseUp,
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => UserEventKind::Scroll,
        _ => return None,
    };
    Some(UserEvent {
        kind,
        tag: extra as i64,
        t,
    })
}

/// LLMHF_INJECTED and LLMHF_LOWER_IL_INJECTED: a program made this event.
const INJECTED: u32 = 0x01 | 0x02;

/// The user pressed the button that clicks, with their own hand: no program
/// made the event and it carries no tag of the agent. `flags` is of the
/// MSLLHOOKSTRUCT. `swapped`: the user changed the buttons over; then either
/// one counts, as it is not said which of the two names Windows uses here.
pub fn is_the_users_click(wparam: u32, extra: usize, flags: u32, swapped: bool) -> bool {
    let button = wparam == WM_LBUTTONDOWN || (swapped && wparam == WM_RBUTTONDOWN);
    button && flags & INJECTED == 0 && extra as i64 != freefall_client_core::safety::EVENT_TAG
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::keys::EXTRA_INFO;
    use freefall_client_core::safety::{Decision, InputArbiter};

    #[test]
    fn user_escape_twice_kills_and_agent_input_is_ignored() {
        let mut a = InputArbiter::new();
        let esc = |t| keyboard(WM_KEYDOWN, VK_ESCAPE, 0, t).unwrap();
        assert_eq!(a.observe(esc(0.0), true), Decision::Interrupt);
        assert_eq!(a.observe(esc(0.4), true), Decision::KillAll);
        // The agent's own Esc (tagged) never counts toward Esc twice.
        let mut a = InputArbiter::new();
        let ours = |t| keyboard(WM_KEYDOWN, VK_ESCAPE, EXTRA_INFO, t).unwrap();
        assert_eq!(a.observe(ours(0.0), true), Decision::Ignore);
        assert_eq!(a.observe(ours(0.1), true), Decision::Ignore);
        assert!(!a.kill.stopped());
    }

    #[test]
    fn a_failed_message_loop_stops_instead_of_spinning() {
        assert_eq!(pumped(1), Pumped::Message);
        assert_eq!(pumped(0), Pumped::Quit);
        assert_eq!(pumped(-1), Pumped::Failed, "-1 is an error, not a message");
        let mut a = InputArbiter::new();
        let d: Vec<Decision> = hooks_lost(5.0).into_iter().map(|e| a.observe(e, false)).collect();
        assert_eq!(d.last(), Some(&Decision::KillAll), "losing the hooks stops the session");
    }

    #[test]
    fn user_clicks_take_over_and_unknown_messages_are_skipped() {
        let mut a = InputArbiter::new();
        assert_eq!(
            a.observe(mouse(WM_LBUTTONDOWN, 0, 1.0).unwrap(), true),
            Decision::Interrupt
        );
        assert_eq!(
            a.observe(mouse(WM_LBUTTONDOWN, EXTRA_INFO, 1.1).unwrap(), true),
            Decision::Ignore
        );
        assert_eq!(
            keyboard(WM_SYSKEYDOWN, 0x12, 0, 0.0).unwrap().kind,
            UserEventKind::KeyDown { escape: false }
        );
        assert_eq!(mouse(WM_MOUSEHWHEEL, 0, 0.0).unwrap().kind, UserEventKind::Scroll);
        assert!(mouse(0x0999, 0, 0.0).is_none());
        assert!(keyboard(0x0999, VK_ESCAPE, 0, 0.0).is_none());
    }

    #[test]
    fn only_the_users_presses_and_scrolls_stop_a_typed_line() {
        let user = |e: Option<UserEvent>| counts_as_user_input(&e.unwrap());
        assert!(user(keyboard(WM_KEYDOWN, VK_ESCAPE, 0, 0.0)));
        assert!(user(keyboard(WM_SYSKEYDOWN, 0x12, 0, 0.0)));
        assert!(user(mouse(WM_RBUTTONDOWN, 0, 0.0)));
        assert!(user(mouse(WM_MOUSEWHEEL, 0, 0.0)));
        // The agent's own typing is tagged and never stops itself.
        assert!(!user(keyboard(WM_KEYDOWN, 0x41, EXTRA_INFO, 0.0)));
        assert!(!user(mouse(WM_LBUTTONDOWN, EXTRA_INFO, 0.0)));
        // Releases and a bumped mouse do not count.
        assert!(!user(keyboard(WM_KEYUP, 0x10, 0, 0.0)));
        assert!(!user(mouse(WM_LBUTTONUP, 0, 0.0)));
        assert!(!user(mouse(WM_MOUSEMOVE, 0, 0.0)));
    }

    #[test]
    fn only_a_press_no_program_made_is_the_users_click() {
        assert!(is_the_users_click(WM_LBUTTONDOWN, 0, 0, false));
        // A touchpad or a pen driver may add its own value and flags.
        assert!(is_the_users_click(WM_LBUTTONDOWN, 0x1234, 0x10, false));
        for flags in [1, 2, 3] {
            assert!(!is_the_users_click(WM_LBUTTONDOWN, 0, flags, false), "{flags}");
        }
        assert!(!is_the_users_click(WM_LBUTTONDOWN, EXTRA_INFO, 0, false));
        for other in [WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_MBUTTONDOWN] {
            assert!(!is_the_users_click(other, 0, 0, false), "{other:#x}");
        }
        assert!(is_the_users_click(WM_RBUTTONDOWN, 0, 0, true));
        assert!(!is_the_users_click(WM_RBUTTONDOWN, 0, 1, true));
    }

    #[test]
    fn only_the_agents_own_move_proves_the_hooks() {
        assert!(is_proof(&mouse(WM_MOUSEMOVE, EXTRA_INFO, 0.0).unwrap()));
        assert!(!is_proof(&mouse(WM_MOUSEMOVE, 0, 0.0).unwrap()), "the user's mouse");
        assert!(!is_proof(&mouse(WM_LBUTTONDOWN, EXTRA_INFO, 0.0).unwrap()));
    }

    #[test]
    fn hooks_that_do_not_report_the_move_in_time_are_lost() {
        let seen = Cell::new(7);
        let waited = Cell::new(Duration::ZERO);
        // Reported after 20 ms.
        let alive = prove(&|| seen.get(), &mut || {}, &mut |d| {
            waited.set(waited.get() + d);
            if waited.get() >= Duration::from_millis(20) {
                seen.set(8);
            }
        });
        assert!(alive);
        assert_eq!(waited.get(), Duration::from_millis(20));
        // Reported while it was sent: no wait at all.
        assert!(prove(&|| seen.get(), &mut || seen.set(9), &mut |_| panic!(
            "no need to wait"
        )));
        // Never reported.
        waited.set(Duration::ZERO);
        assert!(!prove(&|| 0, &mut || {}, &mut |d| waited.set(waited.get() + d)));
        assert_eq!(waited.get(), PROOF_WAIT);
    }
}
