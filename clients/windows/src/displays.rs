//! Which screen is which, OS-neutral. Windows numbers its screens anew when
//! one is added or taken away, so a number that stood for one screen could
//! come to mean another. Here a screen is known by its device path, and keeps
//! its number for as long as [`Numbers`] lives.

/// A screen as Windows has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Display {
    /// The monitor's device interface path; the same after it was unplugged
    /// and plugged in again.
    pub path: String,
    /// `[left, top, right, bottom]`, physical pixels.
    pub rect: [i32; 4],
}

/// The screens seen so far. Number 1 is the first.
#[derive(Debug, Default)]
pub struct Numbers(Vec<String>);

impl Numbers {
    /// The number of the screen at `path`: its old one, else the next.
    pub fn of(&mut self, path: &str) -> u32 {
        let at = self.0.iter().position(|p| p == path).unwrap_or_else(|| {
            self.0.push(path.to_string());
            self.0.len() - 1
        });
        at as u32 + 1
    }

    /// `now` in the order of the numbers, for `winlist::stale_monitor_keys`.
    /// A screen that is gone leaves a gap that is equal to no screen.
    pub fn in_order(&self, now: impl Iterator<Item = (u32, (isize, [i32; 4]))>) -> Vec<(isize, [i32; 4])> {
        let mut all = vec![(0, [0; 4]); self.0.len()];
        for (number, screen) in now {
            if let Some(slot) = all.get_mut(number as usize - 1) {
                *slot = screen;
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::winlist::stale_monitor_keys;

    #[test]
    fn a_number_never_comes_to_mean_another_screen() {
        let mut n = Numbers::default();
        assert_eq!(["main", "left", "right"].map(|p| n.of(p)), [1, 2, 3]);
        // "left" is unplugged: "right" does not move up.
        assert_eq!(["main", "right"].map(|p| n.of(p)), [1, 3]);
        // Another one is plugged in, then "left" comes back.
        assert_eq!(["new", "left"].map(|p| n.of(p)), [4, 2]);
    }

    #[test]
    fn the_capture_of_a_screen_that_is_gone_ends_and_the_others_go_on() {
        let mut n = Numbers::default();
        let screen = |n: &mut Numbers, path: &str, handle, left| (n.of(path), (handle, [left, 0, left + 100, 100]));
        let old = [
            screen(&mut n, "main", 1, 0),
            screen(&mut n, "left", 2, -100),
            screen(&mut n, "right", 3, 100),
        ];
        let old = n.in_order(old.into_iter());
        let now = [screen(&mut n, "main", 1, 0), screen(&mut n, "right", 3, 100)];
        let now = n.in_order(now.into_iter());
        assert_eq!(stale_monitor_keys(&old, &now), [-2]);
        // It comes back: nothing else ends, and it had no capture.
        let back = [
            screen(&mut n, "main", 1, 0),
            screen(&mut n, "left", 5, -100),
            screen(&mut n, "right", 3, 100),
        ];
        let back = n.in_order(back.into_iter());
        assert_eq!(stale_monitor_keys(&now, &back), [-2]);
    }
}
