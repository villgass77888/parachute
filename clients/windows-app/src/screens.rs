//! Which screen a request with the full screen shared is about, and what the
//! user is told it is called. Pure; `win::app` asks Windows for the screens.

use freefall_windows::displays::Display;

use crate::settings;

/// One screen, for a session and for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    /// Its device path; empty when Windows names no screen.
    pub path: String,
    /// As in "Parachute sees {name}".
    pub name: String,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            path: String::new(),
            name: "your screen".into(),
        }
    }
}

fn overlap(a: [i32; 4], b: [i32; 4]) -> i64 {
    let across = i64::from(a[2].min(b[2])) - i64::from(a[0].max(b[0]));
    let down = i64::from(a[3].min(b[3])) - i64::from(a[1].max(b[1]));
    across.max(0) * down.max(0)
}

/// What screen `n` is called. `now` has the main screen first.
fn name(now: &[Display], n: usize) -> String {
    if now.len() == 1 {
        return "your screen".into();
    }
    if n == 0 {
        return "your main screen".into();
    }
    let (main, r) = (now[0].rect, now[n].rect);
    let side = if r[0] >= main[2] {
        " (on the right)"
    } else if r[2] <= main[0] {
        " (on the left)"
    } else if r[3] <= main[1] {
        " (above)"
    } else if r[1] >= main[3] {
        " (below)"
    } else {
        ""
    };
    format!("screen {}{side}", n + 1)
}

/// `text` with a capital at its start.
pub fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// The screen for the next request: the one picked in the settings if it is
/// there, else the one with the window the user was in (`front`), else the
/// one with the pointer, else the main one.
pub fn choose(
    now: &[Display],
    wanted: &settings::Display,
    front: Option<[i32; 4]>,
    pointer: Option<(i32, i32)>,
) -> Shared {
    let picked = match wanted {
        settings::Display::Auto => None,
        settings::Display::Path(path) => now.iter().position(|d| d.path == *path),
    };
    let most_of = |r: [i32; 4]| {
        let parts = now.iter().enumerate().map(|(n, d)| (overlap(d.rect, r), n));
        // The first of equal ones.
        let most = parts.max_by_key(|(area, n)| (*area, std::cmp::Reverse(*n)));
        most.filter(|(area, _)| *area > 0).map(|(_, n)| n)
    };
    let n = picked
        .or_else(|| front.and_then(most_of))
        .or_else(|| pointer.and_then(|(x, y)| most_of([x, y, x + 1, y + 1])))
        .unwrap_or(0);
    now.get(n).map_or_else(Shared::default, |d| Shared {
        path: d.path.clone(),
        name: name(now, n),
    })
}

/// The list in the settings, and the entry that is chosen.
pub fn choices(now: &[Display], wanted: &settings::Display) -> (Vec<(settings::Display, String)>, usize) {
    let mut list = vec![(settings::Display::Auto, "The screen I am working on".to_string())];
    for (n, d) in now.iter().enumerate() {
        let label = match (n, now.len()) {
            (0, 2..) => "Main screen".into(),
            _ => sentence(&name(now, n)),
        };
        list.push((settings::Display::Path(d.path.clone()), label));
    }
    let chosen = list.iter().position(|(d, _)| d == wanted).unwrap_or_else(|| {
        list.push((wanted.clone(), "A screen that is not connected".into()));
        list.len() - 1
    });
    (list, chosen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Display as Wanted;

    fn display(path: &str, rect: [i32; 4]) -> Display {
        Display {
            path: path.into(),
            rect,
        }
    }

    /// The main screen, one left of it and higher, one right of it.
    fn three() -> Vec<Display> {
        vec![
            display("main", [0, 0, 1920, 1080]),
            display("left", [-1280, -200, 0, 824]),
            display("right", [1920, 0, 3840, 1080]),
        ]
    }

    fn path(wanted: &Wanted, front: Option<[i32; 4]>, pointer: Option<(i32, i32)>) -> String {
        choose(&three(), wanted, front, pointer).path
    }

    #[test]
    fn automatic_is_the_screen_the_user_worked_on() {
        let on_left = Some([-1000, -100, -100, 700]);
        assert_eq!(path(&Wanted::Auto, on_left, Some((5, 5))), "left");
        // Most of it counts; a maximized window hangs over by a few pixels.
        assert_eq!(path(&Wanted::Auto, Some([1912, -8, 3848, 1088]), None), "right");
        assert_eq!(path(&Wanted::Auto, Some([-300, 10, 1000, 500]), None), "main");
        // No window, or a minimized one: where the pointer is.
        assert_eq!(path(&Wanted::Auto, None, Some((-1, -200))), "left");
        let minimized = Some([-32000, -32000, -31840, -31972]);
        assert_eq!(path(&Wanted::Auto, minimized, Some((1920, 0))), "right");
        // Neither: the main one.
        assert_eq!(path(&Wanted::Auto, None, None), "main");
        assert_eq!(path(&Wanted::Auto, None, Some((9000, 9000))), "main");
    }

    #[test]
    fn a_picked_screen_counts_while_it_is_there() {
        let front = Some([10, 10, 500, 500]);
        assert_eq!(path(&Wanted::Path("right".into()), front, None), "right");
        assert_eq!(path(&Wanted::Path("gone".into()), front, None), "main", "automatic");
        let on_left = Some([-1000, -100, -100, 700]);
        assert_eq!(path(&Wanted::Path("gone".into()), on_left, None), "left");
        assert_eq!(choose(&[], &Wanted::Auto, front, None), Shared::default());
    }

    #[test]
    fn a_screen_is_named_so_that_the_user_knows_which() {
        let of = |now: &[Display], path: &str| choose(now, &Wanted::Path(path.into()), None, None).name;
        assert_eq!(of(&three(), "main"), "your main screen");
        assert_eq!(of(&three(), "left"), "screen 2 (on the left)");
        assert_eq!(of(&three(), "right"), "screen 3 (on the right)");
        assert_eq!(of(&three()[..1], "main"), "your screen", "the only one");
        let above = display("other", [0, -1080, 1920, 0]);
        let below = display("other", [100, 1080, 1920, 2160]);
        for (other, name) in [(above, "screen 2 (above)"), (below, "screen 2 (below)")] {
            assert_eq!(of(&[three()[0].clone(), other], "other"), name);
        }
        assert_eq!(sentence("your main screen"), "Your main screen");
        assert_eq!(sentence(""), "");
    }

    #[test]
    fn the_settings_list_every_screen_and_the_one_that_is_away() {
        let (list, chosen) = choices(&three(), &Wanted::Path("left".into()));
        let labels: Vec<&str> = list.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "The screen I am working on",
                "Main screen",
                "Screen 2 (on the left)",
                "Screen 3 (on the right)"
            ]
        );
        assert_eq!((chosen, &list[chosen].0), (2, &Wanted::Path("left".into())));
        assert_eq!(choices(&three(), &Wanted::Auto).1, 0);
        let (list, chosen) = choices(&three()[..1], &Wanted::Path("left".into()));
        assert_eq!(list[1].1, "Your screen");
        assert_eq!(list[chosen].1, "A screen that is not connected");
        assert_eq!(list[chosen].0, Wanted::Path("left".into()), "it is kept");
    }
}
