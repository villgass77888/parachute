//! Parachute never takes input from its own agent (plan, "Parachute's own
//! windows"). The input backend already refuses to post to a window of this
//! process; this drops what still arrives, before any window sees it.

use std::time::Duration;

use freefall_windows::keys::EXTRA_INFO;

/// How long after the last posted input untagged messages still count as the
/// agent's: window messages posted by the background mode carry no tag.
pub const SETTLE: Duration = Duration::from_millis(300);

/// Keyboard, mouse, touch and pen messages, in the window and in its frame.
fn is_input(msg: u32) -> bool {
    matches!(
        msg,
        0x00A0..=0x00AD // WM_NCMOUSEMOVE .. WM_NCXBUTTONDBLCLK
            | 0x00FF // WM_INPUT
            | 0x0100..=0x0109 // WM_KEYFIRST .. WM_KEYLAST
            | 0x0119 // WM_GESTURE
            | 0x0200..=0x020E // WM_MOUSEFIRST .. WM_MOUSELAST
            | 0x0240 // WM_TOUCH
            | 0x0241..=0x0257 // WM_NCPOINTERUPDATE .. DM_POINTERHITTEST
    )
}

/// The message being handled came from the agent, by the same two signs.
pub fn from_agent(extra: usize, posted: Option<Duration>) -> bool {
    extra == EXTRA_INFO || posted.is_some_and(|ago| ago < SETTLE)
}

/// True when the message loop must not dispatch `msg`. `extra` is
/// GetMessageExtraInfo; `posted` is how long ago the agent last posted input
/// (zero while it posts, None when it never did).
pub fn drop_message(msg: u32, extra: usize, posted: Option<Duration>) -> bool {
    is_input(msg) && from_agent(extra, posted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_windows::hooks::{WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_SYSKEYDOWN};

    const WM_CHAR: u32 = 0x0102;
    const WM_COMMAND: u32 = 0x0111;
    const WM_TIMER: u32 = 0x0113;
    const WM_HOTKEY: u32 = 0x0312;
    const WM_NCLBUTTONDOWN: u32 = 0x00A1;
    const INPUT: [u32; 6] = [
        WM_KEYDOWN,
        WM_SYSKEYDOWN,
        WM_CHAR,
        WM_LBUTTONDOWN,
        WM_MOUSEWHEEL,
        WM_NCLBUTTONDOWN,
    ];

    #[test]
    fn the_agents_tagged_input_is_dropped_and_the_users_is_not() {
        for msg in INPUT {
            assert!(drop_message(msg, EXTRA_INFO, None), "{msg:#x}");
            assert!(!drop_message(msg, 0, None), "{msg:#x}");
        }
    }

    #[test]
    fn untagged_input_is_dropped_while_the_agent_posts_and_just_after() {
        for msg in INPUT {
            assert!(drop_message(msg, 0, Some(Duration::ZERO)), "{msg:#x}");
            assert!(drop_message(msg, 0, Some(Duration::from_millis(299))), "{msg:#x}");
            assert!(!drop_message(msg, 0, Some(SETTLE)), "{msg:#x}");
        }
    }

    #[test]
    fn everything_else_goes_through() {
        // A stop shortcut must work while the agent types.
        for msg in [WM_COMMAND, WM_TIMER, WM_HOTKEY, 0x0010, 0x8001] {
            assert!(!drop_message(msg, EXTRA_INFO, Some(Duration::ZERO)), "{msg:#x}");
        }
    }
}
