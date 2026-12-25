//! The wave: light crosses a card once, from where something happened, and
//! the new page comes out of it. This is its time and its measures, pure.
//! `shaders/wave.hlsl` paints it; the design is section 7.1 of
//! `docs/windows-ui-design.md`.
//!
//! It is paint only. Nothing waits for it, except that a button counts only
//! once it can be seen where it is.

use crate::ask_box::View;
use crate::first_run::Page;
use crate::glass::Look;
use crate::theme::{Prism, Rgb, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A request goes out: the only one with ember in it.
    Send,
    Done,
    /// Stopped, refused or failed: half the light, and no show.
    Stopped,
    /// Light only; nothing moves.
    Saved,
}

/// The ring is not a perfect circle: a place can be this much nearer or
/// farther than it is.
const UNEVEN: f32 = 14.0;
/// After the crest, so long until the page behind it gets sharp.
const DELAY: f32 = 0.08;
/// Sparks are born until so long after the crossing, and live so long.
const LAST_SPARK: f32 = 0.4;
const SPARK_LIFE: f32 = 0.9;

/// One wave, as it is from its start. Units are pixels at 96 DPI, times are
/// seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wave {
    pub kind: Kind,
    size: [f32; 2],
    from: [f32; 2],
    radius: f32,
    /// How long the pull lasts, the crossing, and until a place is sharp.
    pull_time: f32,
    cross: f32,
    focus_time: f32,
    /// From here on the picture is the new page and nothing else.
    pub end: f32,
    /// How far the front goes, and how wide it is.
    span: f32,
    band: f32,
    /// How strong the light is, the moving and blurring, and the pull.
    amp: f32,
    warp: f32,
    pull: f32,
    sparks: f32,
    edge: f32,
    /// 1: coloured spots on the edge; 0: an even one.
    spots: f32,
}

/// What the shader is told about one frame, in the order of its `cbuffer`.
pub type Block = [f32; 44];

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Wave {
    /// On a card of this size with these corners, starting at `from`.
    pub fn new(kind: Kind, size: (i32, i32), radius: i32, from: (i32, i32)) -> Wave {
        let (size, from) = ([size.0 as f32, size.1 as f32], [from.0 as f32, from.1 as f32]);
        let far = farthest(from, [0.0, 0.0, size[0], size[1]]);
        let band = (0.16 * far).clamp(28.0, 56.0);
        let cross = (0.26 + far / 2000.0).clamp(0.36, 0.60);
        let [pull_time, pull, amp, warp, sparks, edge, spots, focus_time, tail] = match kind {
            Kind::Send => [0.30, 1.0, 1.0, 1.0, 28.0, 1.0, 1.0, 0.42, 1.45],
            Kind::Done => [0.22, 0.6, 1.0, 1.0, 28.0, 1.0, 1.0, 0.42, 1.45],
            Kind::Stopped => [0.12, 0.0, 0.5, 0.5, 0.0, 0.45, 0.0, 0.30, 0.60],
            Kind::Saved => [0.10, 0.0, 0.6, 0.0, 8.0, 0.60, 1.0, 0.30, 1.30],
        };
        Wave {
            kind,
            size,
            from,
            radius: radius as f32,
            pull_time,
            cross,
            focus_time,
            end: pull_time + cross + tail,
            span: far + 2.0 * band,
            band,
            amp,
            warp,
            pull,
            sparks,
            edge,
            spots,
        }
    }

    /// How far from its start the crest is.
    pub fn front(&self, t: f32) -> f32 {
        let u = ((t - self.pull_time) / self.cross).clamp(0.0, 1.0);
        self.span * (1.0 - (1.0 - u).powi(3))
    }

    /// When the crest is `d` away from its start.
    pub fn passed(&self, d: f32) -> f32 {
        let left = (1.0 - d / self.span).clamp(0.0, 1.0);
        self.pull_time + self.cross * (1.0 - left.cbrt())
    }

    /// How blurred the new page is there: 1 at the crest, 0 when it is sharp.
    pub fn focus(&self, d: f32, t: f32) -> f32 {
        1.0 - smoothstep(DELAY, DELAY + self.focus_time, t - self.passed(d))
    }

    /// When all of this place `[x, y, w, h]` shows the new page, sharp.
    pub fn settles(&self, [x, y, w, h]: [i32; 4]) -> f32 {
        let place = [x as f32, y as f32, (x + w) as f32, (y + h) as f32];
        self.passed(farthest(self.from, place) + UNEVEN) + DELAY + self.focus_time
    }

    /// The old page is still all there.
    pub fn pulls(&self, t: f32) -> bool {
        t < self.pull_time
    }

    /// The same wave on a card that has another size now.
    pub fn resized(&self, size: (i32, i32)) -> Wave {
        let [x, y] = self.from.map(|v| v as i32);
        Wave::new(self.kind, size, self.radius as i32, (x, y))
    }

    /// No place has more light than this. The shader's times.
    pub fn light(&self, t: f32) -> f32 {
        if t >= self.end {
            return 0.0;
        }
        let crossed = self.pull_time + self.cross;
        let front = 1.0 - smoothstep(crossed, crossed + 0.25, t);
        let edge = self.edge * (1.0 - smoothstep(crossed + 0.30, self.end, t));
        let sparks = self.sparks > 0.0 && t < crossed + LAST_SPARK + SPARK_LIFE;
        self.amp * front.max(edge).max(f32::from(u8::from(sparks)))
    }

    /// For the shader. `pixels`: the size of the card in them; `scale`: how
    /// many there are in a unit.
    pub fn block(&self, t: f32, pixels: (u32, u32), scale: f32, theme: Theme, prism: &Prism) -> Block {
        let quiet = self.kind == Kind::Stopped;
        let warm = match self.kind {
            Kind::Send => prism.warm,
            Kind::Done | Kind::Saved => prism.calm,
            Kind::Stopped => prism.grey,
        };
        let inner = match quiet {
            true => [prism.grey, prism.grey, prism.stopped, prism.stopped],
            false => [prism.mint, prism.emerald, prism.sky, prism.violet],
        };
        let light = f32::from(u8::from(theme == Theme::Light));
        let numbers = [
            // Not `size`, which is rounded: each pixel is read in its middle.
            pixels.0 as f32 / scale,
            pixels.1 as f32 / scale,
            self.from[0],
            self.from[1],
            self.radius,
            scale,
            t,
            self.end,
            self.pull_time,
            self.cross,
            self.focus_time,
            self.span,
            self.band,
            self.amp,
            self.warp,
            self.pull,
            self.sparks,
            self.edge,
            self.spots,
            light,
        ];
        let mut block = [0.0; 44];
        block[..20].copy_from_slice(&numbers);
        for (n, Rgb(r, g, b)) in [warm, prism.crest].into_iter().chain(inner).enumerate() {
            let part = [r, g, b].map(|v| f32::from(v) / 255.0);
            block[20 + n * 4..][..3].copy_from_slice(&part);
        }
        block
    }
}

/// From `from` to the farthest corner of `[left, top, right, bottom]`.
fn farthest([x, y]: [f32; 2], [left, top, right, bottom]: [f32; 4]) -> f32 {
    let across = (left - x).abs().max((right - x).abs());
    let down = (top - y).abs().max((bottom - y).abs());
    across.hypot(down)
}

/// May a wave run at all? `lively`: Windows shows things that move, on a
/// graphics card, here, and not to save the battery. `wanted`: the setting.
pub fn allowed(look: Look, lively: bool, wanted: bool) -> bool {
    look != Look::Plain && lively && wanted
}

/// The ask box: what happened between these two views, if anything did.
pub fn ask_box(before: &View, after: &View) -> Option<Kind> {
    match (before.busy, after.busy) {
        (false, true) => Some(Kind::Send),
        (true, false) if after.problem.is_none() && after.chip == "Done" => Some(Kind::Done),
        (true, false) => Some(Kind::Stopped),
        _ => None,
    }
}

/// The first run: only between the two pages that lead to no yes.
pub fn first_run(from: Page, to: Page) -> Option<Kind> {
    match (from, to) {
        (Page::Stopping, Page::Checks) | (Page::Checks, Page::Stopping) => Some(Kind::Done),
        _ => None,
    }
}

/// FNV-1a, to tell whether the built shader belongs to its text. Line ends
/// do not count: git may change them.
pub fn sum(text: &str) -> u64 {
    let bytes = text.bytes().filter(|b| *b != b'\r');
    bytes.fold(0xcbf2_9ce4_8422_2325, |sum, b| {
        (sum ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Glass;

    const KINDS: [Kind; 4] = [Kind::Send, Kind::Done, Kind::Stopped, Kind::Saved];

    /// Every kind, on small and large cards, from a corner, an edge and the
    /// middle.
    fn all() -> impl Iterator<Item = (Wave, f32)> {
        let sizes = [(340, 56), (440, 388), (440, 700), (760, 560)];
        KINDS.into_iter().flat_map(move |kind| {
            sizes.into_iter().flat_map(move |(w, h)| {
                [(0, 0), (w, h / 2), (w / 2, h / 2)].map(|from| {
                    let wave = Wave::new(kind, (w, h), 28, from);
                    (wave, wave.span - 2.0 * wave.band)
                })
            })
        })
    }

    fn times(wave: &Wave) -> impl Iterator<Item = f32> + use<> {
        let end = wave.end;
        (0..=100).map(move |n| end * n as f32 / 100.0)
    }

    #[test]
    fn the_front_only_goes_out_and_crosses_all_of_the_card() {
        for (wave, far) in all() {
            assert_eq!(wave.front(wave.pull_time), 0.0);
            assert!((wave.front(wave.pull_time + wave.cross) - wave.span).abs() < 0.01);
            let mut last = 0.0;
            for t in times(&wave) {
                assert!(wave.front(t) >= last, "{wave:?} at {t}");
                last = wave.front(t);
            }
            let mut last = 0.0;
            for d in (0..=20).map(|n| far * n as f32 / 20.0) {
                let when = wave.passed(d);
                assert!(when >= last && (wave.front(when) - d).abs() < 0.05, "{wave:?} at {d}");
                last = when;
            }
        }
    }

    #[test]
    fn a_place_only_gets_sharper() {
        for (wave, far) in all() {
            for d in [0.0, far / 2.0, far] {
                let mut last = 1.0;
                for t in times(&wave) {
                    let now = wave.focus(d, t);
                    assert!((0.0..=last).contains(&now), "{wave:?} {d} at {t}");
                    last = now;
                }
            }
        }
    }

    #[test]
    fn it_ends_at_rest_and_soon() {
        for (wave, far) in all() {
            assert!(wave.end <= 2.5, "{wave:?}");
            assert_eq!(wave.light(wave.end), 0.0);
            assert_eq!(wave.focus(far + UNEVEN, wave.end), 0.0);
            if wave.sparks > 0.0 {
                assert!(wave.pull_time + wave.cross + LAST_SPARK + SPARK_LIFE <= wave.end + 0.001);
            }
        }
    }

    #[test]
    fn a_button_counts_when_it_is_there_and_never_later_than_the_end() {
        let settled = |wave: &Wave, place, t| t >= wave.settles(place);
        for (wave, _) in all() {
            let [w, h] = wave.size.map(|v| v as i32);
            let card = [0, 0, w, h];
            assert!(settled(&wave, card, wave.end));
            assert!(!settled(&wave, card, wave.pull_time + wave.cross / 2.0));
            // As soon as it counts, all of it is sharp.
            let place = [w - 50, h - 50, 40, 40];
            let when = times(&wave).find(|t| settled(&wave, place, *t)).unwrap();
            let corner = farthest(wave.from, [w - 50, h - 50, w - 10, h - 10].map(|v| v as f32));
            assert_eq!(wave.focus(corner + UNEVEN, when), 0.0, "{wave:?}");
        }
        // Send in the ask box, and the farthest thing from it.
        let wave = Wave::new(Kind::Send, (440, 547), 28, (386, 144));
        let [send, last] = [[366, 124, 40, 40], [24, 500, 40, 24]].map(|place| wave.settles(place));
        assert!(
            (0.75..0.95).contains(&send) && (send..1.15).contains(&last),
            "{send} {last}"
        );
    }

    #[test]
    fn the_shader_is_told_in_its_own_order() {
        let hlsl = include_str!("../shaders/wave.hlsl");
        let list = hlsl.split_once("cbuffer").unwrap().1.split_once('}').unwrap().0;
        let mut at = 0;
        for line in list.lines().filter(|l| l.trim_start().starts_with("float")) {
            let words: Vec<&str> = line.split_whitespace().collect();
            let place: usize = words[3].parse().unwrap();
            assert_eq!(place, at * 4, "{line}");
            at += words[0].strip_prefix("float").unwrap().parse().unwrap_or(1);
        }
        assert_eq!(at, 44);
        let wave = Wave::new(Kind::Send, (440, 388), 28, (386, 144));
        for theme in [Theme::Dark, Theme::Light] {
            let prism = &Glass::get(theme).prism;
            let block = wave.block(0.5, (661, 582), 1.5, theme, prism);
            assert_eq!(block[..8], [661.0 / 1.5, 388.0, 386.0, 144.0, 28.0, 1.5, 0.5, wave.end]);
            assert_eq!(block[19], f32::from(u8::from(theme == Theme::Light)));
            assert_eq!(block[20], f32::from(prism.warm.0) / 255.0);
            assert!((0..6).all(|n| block[23 + n * 4] == 0.0));
        }
    }

    #[test]
    fn only_sending_has_ember_and_a_stop_makes_no_show() {
        for theme in [Theme::Dark, Theme::Light] {
            let glass = Glass::get(theme);
            assert_eq!(glass.prism.warm, glass.ember);
            let Rgb(r, g, b) = glass.ember;
            let ember = [r, g, b].map(|v| f32::from(v) / 255.0);
            for kind in KINDS {
                let wave = Wave::new(kind, (440, 388), 28, (300, 40));
                let block = wave.block(0.4, (440, 388), 1.0, theme, &glass.prism);
                let has = block[20..].chunks(4).any(|c| c[..3] == ember);
                assert_eq!(has, kind == Kind::Send, "{kind:?}");
            }
        }
        let [send, stopped] = [Kind::Send, Kind::Stopped].map(|k| Wave::new(k, (440, 388), 28, (300, 40)));
        assert_eq!((stopped.sparks, stopped.pull, stopped.amp), (0.0, 0.0, send.amp / 2.0));
        assert!(stopped.end < send.end);
    }

    #[test]
    fn the_ask_box_waves_when_a_task_starts_and_ends() {
        let view = |busy, chip, problem: Option<&str>| View {
            busy,
            chip,
            problem: problem.map(Into::into),
            ..crate::ask_box::tests::view()
        };
        let (ready, working) = (view(false, "Ready", None), view(true, "Working", None));
        assert_eq!(ask_box(&ready, &working), Some(Kind::Send));
        assert_eq!(ask_box(&working, &view(false, "Done", None)), Some(Kind::Done));
        for after in [view(false, "Stopped", None), view(false, "Done", Some("No model."))] {
            assert_eq!(ask_box(&working, &after), Some(Kind::Stopped));
        }
        assert_eq!(ask_box(&ready, &ready), None);
        assert_eq!(ask_box(&working, &view(true, "Waiting", None)), None);
    }

    #[test]
    fn no_wave_leads_to_a_yes_or_comes_from_one() {
        let pages = [Page::What, Page::Shares, Page::Stopping, Page::Checks];
        for from in pages {
            for to in pages {
                let near_a_yes = [from, to].iter().any(|p| matches!(p, Page::What | Page::Shares));
                assert_eq!(
                    first_run(from, to).is_some(),
                    !near_a_yes && from != to,
                    "{from:?} {to:?}"
                );
            }
        }
    }

    #[test]
    fn no_wave_where_nothing_may_move() {
        let painted = Look::Painted {
            halo: true,
            loops: true,
        };
        assert!(allowed(painted, true, true));
        assert!(!allowed(Look::Plain, true, true));
        assert!(!allowed(painted, false, true) && !allowed(painted, true, false));
    }

    /// `FREEFALL_WRITE_SHADER=1 cargo test --test wave_shader` builds it anew.
    #[test]
    fn the_built_shader_is_of_this_text() {
        let built = include_str!("../shaders/wave.fnv").trim();
        assert_eq!(built, format!("{:016x}", sum(include_str!("../shaders/wave.hlsl"))));
    }
}
