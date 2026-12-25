//! What the ask box says and where it goes, pure. [`crate::shell`] fills a
//! [`View`]; `win::ask_box` shows it.

use freefall_client_core::protocol::Mode;
use freefall_windows::winlist::{RawWindow, SHELL_CLASSES};

use crate::screens::sentence;
use crate::session::Scope;
use crate::tooltip;

/// Everything in the box but the request being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub mode: Mode,
    pub meaning: &'static str,
    /// Who receives what, in full.
    pub who: String,
    pub state: String,
    /// A task runs: Stop instead of Send, and the mode stays as it is.
    pub busy: bool,
    /// What Parachute said, then what the user should know; may be empty.
    pub answer: String,
    pub problem: Option<String>,
    pub retry: bool,
    /// What the button that opens the microphone says.
    pub talk: &'static str,
    pub shortcut: String,
}

/// "A", "A and B", "A, B and C".
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// The line that names who receives data.
pub fn who(names: &[String], scope: &Scope) -> String {
    if names.is_empty() {
        return "Everything stays on this computer.".into();
    }
    let what = match scope {
        Scope::Screen(screen) => sentence(&screen.name),
        Scope::App(app) => format!("The windows of {app}"),
    };
    format!("{what} and what you type go to {}.", list(names))
}

/// The same for the tray while a task runs. It never leaves out that there
/// are more who receive data than it names.
pub fn working(names: &[String], scope: &Scope) -> String {
    let what = match scope {
        Scope::Screen(screen) => screen.name.clone(),
        Scope::App(app) => format!("the windows of {app}"),
    };
    let stop = "Esc twice stops it.";
    let said = match names {
        [] => format!("Parachute sees {what}. Nothing leaves this PC. {stop}"),
        names => format!("Parachute sends {what} to {}. {stop}", list(names)),
    };
    if said.encode_utf16().count() <= tooltip::MAX_UNITS {
        return said;
    }
    let short = match names {
        [] => "Parachute sees one app. Nothing leaves this PC.".to_string(),
        [_] => "Parachute sends what it sees to one company.".to_string(),
        names => format!("Parachute sends what it sees to {} companies.", names.len()),
    };
    format!("{short} Open it to read more. {stop}")
}

/// The window the user was in: `front`, or the topmost app window when that
/// is ours or the taskbar, which a click on the tray icon brings to the front.
/// `all` is every top-level window, topmost first.
pub fn in_use(front: isize, all: &[RawWindow], own: u32) -> Option<isize> {
    let shell = |w: &RawWindow| SHELL_CLASSES.contains(&w.class.as_str());
    let an_app = |w: &&RawWindow| {
        let [left, top, right, bottom] = w.bounds;
        w.visible && !w.cloaked && !w.iconic && w.pid != own && !shell(w) && right > left && bottom > top
    };
    let mut apps = all.iter().filter(an_app);
    let first = apps
        .clone()
        .find(|w| w.hwnd == front && !TRAY_CLASSES.contains(&w.class.as_str()));
    // Tool windows float above the app they belong to.
    let below = || apps.find(|w| !w.tool && !w.see_through && !TRAY_CLASSES.contains(&w.class.as_str()));
    first.or_else(below).map(|w| w.hwnd)
}

/// Where the tray keeps the icons that do not fit, on Windows 11 and 10.
const TRAY_CLASSES: [&str; 2] = ["TopLevelWindowForOverflowXamlIsland", "NotifyIconOverflowWindow"];

/// Left, top, right, bottom in pixels.
pub type Sides = [i32; 4];

/// Where a box of `size` goes: `gap` from the corner of the screen that has
/// the tray. `work` is `screen` without the taskbar. Never above or left of
/// `work`, so that the field and the title stay in reach.
pub fn corner(screen: Sides, work: Sides, size: (i32, i32), gap: i32) -> (i32, i32) {
    // The tray is at the end of the taskbar: right, or at the bottom of an
    // upright one.
    let left_bar = work[0] > screen[0];
    let top_bar = work[1] > screen[1];
    let x = if left_bar {
        work[0] + gap
    } else {
        work[2] - gap - size.0
    };
    let y = if top_bar { work[1] + gap } else { work[3] - gap - size.1 };
    (x.max(work[0]), y.max(work[1]))
}

/// A box the user moved keeps its place, inside `work`.
pub fn keep_inside(at: (i32, i32), work: Sides, size: (i32, i32)) -> (i32, i32) {
    (
        at.0.min(work[2] - size.0).max(work[0]),
        at.1.min(work[3] - size.1).max(work[1]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Scope {
        Scope::Screen(crate::screens::Shared {
            path: "right".into(),
            name: "screen 2 (on the right)".into(),
        })
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn everyone_who_receives_data_is_named() {
        let app = Scope::App("notepad".into());
        assert_eq!(who(&[], &screen()), "Everything stays on this computer.");
        assert_eq!(
            who(&names(&["OpenAI"]), &screen()),
            "Screen 2 (on the right) and what you type go to OpenAI."
        );
        assert_eq!(
            who(&names(&["OpenAI", "Google", "Example"]), &app),
            "The windows of notepad and what you type go to OpenAI, Google and Example."
        );
    }

    #[test]
    fn the_tray_says_what_goes_where_and_never_names_only_some() {
        assert_eq!(
            working(&names(&["OpenAI"]), &screen()),
            "Parachute sends screen 2 (on the right) to OpenAI. Esc twice stops it."
        );
        assert_eq!(
            working(&[], &Scope::App("notepad".into())),
            "Parachute sees the windows of notepad. Nothing leaves this PC. Esc twice stops it."
        );
        let long = "x".repeat(tooltip::MAX_UNITS);
        for (who, scope, says) in [
            (names(&[&long, "Google"]), screen(), "2 companies"),
            (names(&["Google"]), Scope::App(long.clone()), "one company"),
            (names(&[]), Scope::App(long.clone()), "Nothing leaves"),
        ] {
            let said = working(&who, &scope);
            assert!(said.contains(says) && said.contains("Esc twice"), "{said}");
            assert!(said.encode_utf16().count() <= tooltip::MAX_UNITS, "{said}");
        }
    }

    #[test]
    fn the_box_goes_to_the_tray_wherever_the_taskbar_is() {
        let screen = [0, 0, 1920, 1080];
        let at = |work| corner(screen, work, (400, 300), 12);
        assert_eq!(at([0, 0, 1920, 1032]), (1508, 720), "bottom");
        assert_eq!(at([0, 48, 1920, 1080]), (1508, 60), "top");
        assert_eq!(at([64, 0, 1920, 1080]), (76, 768), "left");
        assert_eq!(at([0, 0, 1856, 1080]), (1444, 768), "right");
        assert_eq!(at(screen), (1508, 768), "hidden");
        assert_eq!(corner(screen, screen, (400, 2000), 12).1, 0, "its top stays in reach");
        // The main screen may be right of another one.
        assert_eq!(
            corner([-1920, 0, 0, 1080], [-1920, 0, 0, 1032], (400, 300), 12),
            (-412, 720)
        );
    }

    #[test]
    fn the_front_goes_back_to_the_app_and_not_to_the_taskbar() {
        let window = |hwnd: isize, class: &str| RawWindow {
            hwnd,
            pid: 7,
            visible: true,
            cloaked: false,
            iconic: false,
            tool: false,
            bounds: [0, 0, 800, 600],
            class: class.into(),
            hosted: vec![],
            frame_host: false,
            see_through: false,
            excluded_from_capture: false,
        };
        let ours = RawWindow {
            pid: 1,
            ..window(1, "ParachuteWindow")
        };
        let palette = RawWindow {
            tool: true,
            ..window(4, "Palette")
        };
        let hidden = RawWindow {
            iconic: true,
            ..window(5, "Notepad")
        };
        let all = [
            ours,
            window(2, "Shell_TrayWnd"),
            window(3, TRAY_CLASSES[0]),
            palette,
            hidden,
            window(6, "Notepad"),
            window(8, "Browser"),
            window(9, "Progman"),
        ];
        assert_eq!(in_use(8, &all, 1), Some(8), "the one in front");
        assert_eq!(in_use(4, &all, 1), Some(4), "also when it is a tool window");
        for front in [1, 2, 3, 5, 9, 77] {
            assert_eq!(in_use(front, &all, 1), Some(6), "{front}: the topmost app");
        }
        assert_eq!(in_use(9, &all[7..], 1), None, "only the desktop");
    }

    #[test]
    fn a_moved_box_stays_where_it_is_and_on_the_screen() {
        let work = [0, 0, 1920, 1032];
        assert_eq!(keep_inside((100, 200), work, (400, 300)), (100, 200));
        assert_eq!(keep_inside((1800, 900), work, (400, 300)), (1520, 732));
        assert_eq!(keep_inside((-50, -50), work, (400, 300)), (0, 0));
    }
}
