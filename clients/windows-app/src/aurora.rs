//! The aurora: colour that flows round the edge of a window while Casper
//! listens or works, and turns emerald when it is done. This is its time and
//! its measures, pure. On a card `shaders/aurora.hlsl` paints it, on a pill
//! one brush does; the design is section 5.7 of
//! `docs/windows-flow-motion-plan.md`.
//!
//! It is paint only, on edges, and says nothing that a word beside it does not
//! say.

use crate::glass::Look;
use crate::motion::{AURORA, AURORA_STOP, Envelope, Flags, Shape3, soft};
use crate::theme::{Glass, Paint, Rgb, Theme};

/// What goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The microphone is open: the light follows the voice.
    Listening,
    Working,
    /// Nothing does: a little light drifts round, so that the glass is alive.
    Resting,
}

/// How it ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum End {
    /// Every colour turns to emerald, stays a moment and goes.
    Done,
    /// Stopped, refused or failed: it goes at once, as it is.
    #[default]
    Stopped,
}

/// How it is painted in a window now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Flows,
    /// The same colours, still.
    Stands,
    /// Only a thin line of them: no graphics card, or a network between.
    Line,
    Never,
}

/// `lively`: lights may run by themselves here ([`crate::glass::lively`]).
/// `guarded`: the page asks for a yes.
pub fn way(look: Look, lively: bool, flags: Flags, guarded: bool, mode: Option<Mode>) -> Way {
    // Nothing else moves while the microphone is open.
    let listens = mode == Some(Mode::Listening);
    match look {
        _ if guarded => Way::Never,
        Look::Plain => Way::Never,
        Look::Painted { halo: false, .. } => Way::Line,
        _ if !lively || !flags.moving_light || flags.question || flags.microphone && !listens => Way::Stands,
        _ => Way::Flows,
    }
}

impl Mode {
    /// Rounds in a second.
    fn speed(self) -> f32 {
        match self {
            Mode::Listening => 0.10,
            Mode::Working => 0.14,
            Mode::Resting => 0.05,
        }
    }

    /// How strong it is, before breath and effort.
    fn strength(self, level: f32) -> f32 {
        match self {
            Mode::Listening => 0.55 + 0.45 * level,
            Mode::Working => WORKING,
            Mode::Resting => RESTING,
        }
    }
}

const WORKING: f32 = 1.0;
const RESTING: f32 = 0.62;
/// The one round when a company comes into use, in seconds.
const ONCE: f32 = 1.2;
/// It turns emerald in so many seconds.
const GREENS: f32 = 0.4;
/// So long all of it is there at first, and after each step.
const FRESH: f32 = 3.0;
const SPUR: f32 = 1.2;
/// Then it goes to half in so many seconds, and back in so many.
const TIRES: f32 = 1.0;
const WAKES: f32 = 0.2;
/// How quickly speed and strength follow, per second.
const FOLLOWS: f32 = 9.0;

/// Where on a round each colour is; between them they mix in straight lines.
/// Emerald is both the first and the last.
pub const LAP: [f32; 6] = [0.0, 0.14, 0.42, 0.68, 0.88, 1.0];

/// It ends so many units inside the edge.
pub const REACH: f32 = 28.0;
/// No word is nearer to the edge than this, and from here on in the light has
/// its ceiling.
pub const WORDS: f32 = 12.0;

/// The light inside ends so many units from a corner of the card.
pub const CORNER: f32 = 130.0;

/// At the edge, in the dark and the light look.
pub fn peak(theme: Theme) -> f32 {
    [0.90, 0.70][usize::from(theme == Theme::Light)]
}

/// The most there may be where words are.
pub fn cap(theme: Theme) -> f32 {
    [0.08, 0.06][usize::from(theme == Theme::Light)]
}

/// The most there may be of the slow light in the corners. In the
/// dark look it is added, so white words stay white; in the light look it
/// tints. Words stay readable over it (`tests/aurora_picture.rs`).
pub fn water(theme: Theme) -> f32 {
    [0.28, 0.14][usize::from(theme == Theme::Light)]
}

/// How strong it is `d` units inside the edge, of 1. The shader's sum.
pub fn inward(strength: f32, d: f32, cap: f32) -> f32 {
    let falls = 0.95 * (-d / 6.0).exp() + 0.30 * (-d / 22.0).exp();
    let ceiling = cap * ((WORDS - d).max(0.0) / 4.0).exp();
    (strength * falls).min(ceiling).min(1.0) * (1.0 - soft(d - 20.0, REACH - 20.0))
}

/// The colour at `at` of a round, 0 to 1.
pub fn lap(colors: &[Paint; 5], at: f32) -> [f32; 3] {
    let at = at.rem_euclid(1.0);
    let n = LAP[1..5].iter().filter(|stop| at >= **stop).count();
    let part = (at - LAP[n]) / (LAP[n + 1] - LAP[n]);
    let [a, b] = [n, (n + 1) % 5].map(|n| {
        let Rgb(r, g, b) = colors[n].rgb;
        [r, g, b].map(f32::from)
    });
    [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * part)
}

/// The same as stops of a brush, all of them so much on their way to emerald.
pub fn stops(colors: &[Paint; 5], green: f32, strength: f32) -> [(f32, Paint); 6] {
    let emerald = lap(colors, 0.0);
    LAP.map(|at| {
        let color = lap(colors, at);
        let [r, g, b] = [0, 1, 2].map(|c| (color[c] + (emerald[c] - color[c]) * green).round() as u8);
        let alpha = (strength.clamp(0.0, 1.0) * 1000.0).round() as u16;
        (
            at,
            Paint {
                rgb: Rgb(r, g, b),
                alpha,
            },
        )
    })
}

/// What the shader is told about one frame, in the order of its `cbuffer`.
pub type Block = [f32; 36];

/// The light at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    /// How far it has gone round, of 1.
    pub turn: f32,
    /// Seconds since it began.
    pub t: f32,
    /// Of 1; without [`peak`].
    pub strength: f32,
    /// How far every colour is on its way to emerald.
    pub green: f32,
}

impl Shown {
    /// The same colours where nothing may move.
    pub fn still(mode: Mode) -> Shown {
        Shown {
            turn: 0.0,
            t: 0.0,
            strength: mode.strength(0.0),
            green: 0.0,
        }
    }

    /// `pixels`: the size of the card in them; `scale`: how many there are in
    /// a unit.
    pub fn block(&self, pixels: (u32, u32), scale: f32, radius: f32, theme: Theme) -> Block {
        let glass = Glass::get(theme);
        let numbers = [
            pixels.0 as f32 / scale,
            pixels.1 as f32 / scale,
            radius,
            scale,
            self.turn,
            self.t,
            self.strength * peak(theme),
            cap(theme),
            self.green,
            water(theme),
            f32::from(u8::from(theme == Theme::Dark)),
        ];
        let mut block = [0.0; 36];
        block[..numbers.len()].copy_from_slice(&numbers);
        let colors = glass.aurora.iter().map(|p| p.rgb).chain([glass.prism.crest]);
        for (n, Rgb(r, g, b)) in colors.enumerate() {
            let part = [r, g, b].map(|v| f32::from(v) / 255.0);
            block[12 + n * 4..][..3].copy_from_slice(&part);
        }
        block
    }
}

/// The light of one window, from when it begins until it is gone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aurora {
    /// None: it is over, or never was.
    mode: Option<Mode>,
    lit: Envelope,
    shape: Shape3,
    turn: f32,
    t: f32,
    speed: f32,
    strength: f32,
    /// How loud it is.
    level: f32,
    /// So long still all of it is there.
    fresh: f32,
    /// 1: all of it; 0: half.
    effort: f32,
    /// It turns emerald, for so long already.
    green: Option<f32>,
    /// How far the colours are on that way, or on the way back.
    hue: f32,
    /// How deep it breathes, of 1.
    deep: f32,
    /// What is left of the one round, in seconds.
    once: Option<f32>,
    /// It drifts on when nothing goes on.
    rests: bool,
}

impl Default for Aurora {
    fn default() -> Aurora {
        Aurora {
            mode: None,
            lit: Envelope::at(false),
            shape: AURORA,
            turn: 0.0,
            t: 0.0,
            speed: 0.0,
            strength: 0.0,
            level: 0.0,
            fresh: 0.0,
            effort: 1.0,
            green: None,
            hue: 0.0,
            deep: 0.0,
            once: None,
            rests: false,
        }
    }
}

impl Aurora {
    pub fn mode(&self) -> Option<Mode> {
        self.mode
    }

    /// Nothing goes on and nothing is left to be seen.
    pub fn idle(&self) -> bool {
        self.mode.is_none() && !self.rests && self.once.is_none() && self.lit.value() <= 0.0 && self.lit.rests()
    }

    /// From dark it begins anew; else it goes on, and only its pace changes.
    fn light(&mut self, speed: f32, strength: f32) {
        if self.lit.value() <= 0.0 {
            *self = Aurora {
                mode: self.mode,
                level: self.level,
                rests: self.rests,
                ..Aurora::default()
            };
            (self.speed, self.strength) = (speed, strength);
            self.deep = f32::from(u8::from(self.mode == Some(Mode::Working)));
        }
        (self.shape, self.green, self.once) = (AURORA, None, None);
        self.fresh = FRESH;
        self.lit.turn(true);
    }

    /// Whether it drifts on when nothing goes on.
    pub fn rest(&mut self, on: bool) {
        self.rests = on;
        if !on && self.mode == Some(Mode::Resting) {
            self.mode = None;
            self.leave(End::Stopped);
        }
    }

    pub fn begin(&mut self, mode: Mode) {
        if self.mode != Some(mode) {
            self.mode = Some(mode);
            self.light(mode.speed(), mode.strength(self.level));
        }
    }

    pub fn end(&mut self, how: End) {
        if self.mode == Some(Mode::Resting) {
            return;
        }
        if how == End::Stopped && self.mode.is_some() {
            // From here on it only falls.
            self.strength *= self.breath();
            (self.deep, self.fresh) = (0.0, 0.0);
        }
        // The one round ends by itself.
        if self.mode.take().is_some() {
            self.leave(how);
        }
    }

    fn leave(&mut self, how: End) {
        match how {
            End::Done => self.green = Some(0.0),
            End::Stopped => {
                self.shape = AURORA_STOP;
                self.lit.turn(false);
            }
        }
    }

    /// Once round, then as if it were done: a company comes into use.
    pub fn once(&mut self) {
        if self.mode.is_none_or(|mode| mode == Mode::Resting) {
            self.mode = None;
            self.light(1.0 / ONCE, WORKING);
            // Also where the round before is still on its way out.
            (self.speed, self.strength) = (1.0 / ONCE, WORKING);
            self.once = Some(ONCE);
        }
    }

    /// A step is done, or an answer has come.
    pub fn spur(&mut self) {
        self.fresh = self.fresh.max(SPUR);
    }

    /// How loud it is now, of 1.
    pub fn hear(&mut self, level: f32) {
        self.level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
    }

    /// No light, at once. What goes on is still known.
    pub fn put_out(&mut self) {
        *self = Aurora {
            mode: self.mode,
            level: self.level,
            rests: self.rests,
            ..Aurora::default()
        };
    }

    /// It may flow again: what goes on lights up.
    pub fn light_up(&mut self) {
        if let Some(mode) = self.mode
            && self.lit.value() <= 0.0
        {
            self.light(mode.speed(), mode.strength(self.level));
        }
    }

    /// True while there is light, or some is to come.
    pub fn step(&mut self, dt: f32) -> bool {
        // As the envelope does it: never back, and no leaps.
        let dt = if dt > 0.0 { dt.min(crate::motion::LONGEST) } else { 0.0 };
        self.t += dt;
        if self.rests && self.mode.is_none() && self.once.is_none() && self.lit.value() <= 0.0 {
            self.begin(Mode::Resting);
        }
        if let Some(left) = &mut self.once {
            *left -= dt;
            if *left <= 0.0 {
                self.once = None;
                self.leave(End::Done);
            }
        }
        if let Some(since) = &mut self.green {
            *since += dt;
            if *since >= GREENS {
                self.lit.turn(false);
            }
        }
        self.hue = match self.green {
            Some(_) => (self.hue + dt / GREENS).min(1.0),
            None => (self.hue - dt / WAKES).max(0.0),
        };
        let (speed, strength) = match self.mode {
            _ if self.green.is_some() => (0.0, self.strength),
            Some(mode) => (mode.speed(), mode.strength(self.level)),
            None => (self.speed, self.strength),
        };
        let near = 1.0 - (-FOLLOWS * dt).exp();
        self.speed += (speed - self.speed) * near;
        self.strength += (strength - self.strength) * near;
        let deep = f32::from(u8::from(self.mode == Some(Mode::Working)));
        self.deep += (deep - self.deep) * near;
        self.turn = (self.turn + self.speed * dt).fract();
        self.fresh = (self.fresh - dt).max(0.0);
        self.effort = match self.fresh > 0.0 {
            true => (self.effort + dt / WAKES).min(1.0),
            false => (self.effort - dt / TIRES).max(0.0),
        };
        self.lit.step(self.shape, dt);
        !self.idle()
    }

    /// It needs every picture of the screen. While it works on and nothing
    /// happens, half of them do.
    pub fn brisk(&self) -> bool {
        !self.idle() && (self.mode != Some(Mode::Working) || self.effort > 0.0) && self.mode != Some(Mode::Resting)
    }

    /// How strong it is from 1 to a half.
    fn effort(&self) -> f32 {
        if self.mode == Some(Mode::Resting) {
            return 1.0;
        }
        0.5 + 0.5 * soft(self.effort, 1.0)
    }

    /// Around its middle while it works, once in 3.2 s.
    fn breath(&self) -> f32 {
        1.0 - self.deep * 0.22 * (1.0 - (std::f32::consts::TAU * self.t / BREATH).sin())
    }

    /// None: it is dark.
    pub fn now(&self) -> Option<Shown> {
        (self.lit.value() > 0.0).then(|| Shown {
            turn: self.turn,
            t: self.t,
            strength: self.lit.value() * self.strength * self.breath() * self.effort(),
            green: soft(self.hue, 1.0),
        })
    }
}

/// How long one breath takes, of the light on the edge and around the window.
pub const BREATH: f32 = 3.2;

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: [Theme; 2] = [Theme::Dark, Theme::Light];
    const FRAME: f32 = 1.0 / 60.0;

    /// Goes on for so many seconds.
    fn on(light: &mut Aurora, seconds: f32) {
        for _ in 0..(seconds / FRAME).round() as usize {
            light.step(FRAME);
        }
    }

    fn lit(mode: Mode) -> Aurora {
        let mut light = Aurora::default();
        light.begin(mode);
        on(&mut light, 1.0);
        light
    }

    #[test]
    fn a_round_has_every_colour_and_little_emerald() {
        for theme in BOTH {
            let colors = &Glass::get(theme).aurora;
            for (n, at) in LAP.into_iter().enumerate() {
                let Rgb(r, g, b) = colors[n % 5].rgb;
                assert_eq!(lap(colors, at), [r, g, b].map(f32::from), "{theme:?} at {at}");
            }
            let emerald = |k: f32| {
                let far = |n: usize| {
                    let Rgb(r, g, b) = colors[n].rgb;
                    let c = lap(colors, k);
                    [r, g, b]
                        .iter()
                        .zip(c)
                        .map(|(a, b)| (f32::from(*a) - b).powi(2))
                        .sum::<f32>()
                };
                (1..5).all(|n| far(0) < far(n))
            };
            let share = (0..1000).filter(|k| emerald(*k as f32 / 1000.0)).count();
            assert!((60..=150).contains(&share), "{theme:?}: {share} of 1000");
        }
    }

    #[test]
    fn no_word_has_more_light_under_it_than_the_ceiling() {
        for theme in BOTH {
            let cap = cap(theme);
            for strength in [0.1, 0.5, peak(theme), 1.0] {
                let at = |d: f32| inward(strength, d, cap);
                for tenth in (WORDS * 10.0) as i32..400 {
                    assert!(at(tenth as f32 / 10.0) <= cap, "{theme:?} {strength} at {tenth}");
                }
                assert_eq!(at(REACH), 0.0);
                assert!((0..280).all(|t| at(t as f32 / 10.0) >= at((t + 1) as f32 / 10.0)));
            }
            assert!(inward(peak(theme), 0.0, cap) > 5.0 * cap, "the edge is what is seen");
        }
    }

    #[test]
    fn it_flows_only_where_it_may() {
        let flags = Flags {
            moving_light: true,
            ..Flags::default()
        };
        let glass = Look::Painted {
            halo: true,
            loops: true,
        };
        let (works, listens) = (Some(Mode::Working), Some(Mode::Listening));
        assert_eq!(way(glass, true, flags, false, works), Way::Flows);
        assert_eq!(way(glass, true, flags, false, listens), Way::Flows);
        // Never around a yes, and none of it in the user's own colours.
        assert_eq!(way(glass, true, flags, true, works), Way::Never);
        assert_eq!(way(Look::Plain, true, flags, false, works), Way::Never);
        let asks = Flags {
            question: true,
            ..flags
        };
        assert_eq!(way(glass, true, asks, false, works), Way::Stands);
        let hears = Flags {
            microphone: true,
            ..flags
        };
        assert_eq!(way(glass, true, hears, false, works), Way::Stands);
        assert_eq!(way(glass, true, hears, false, listens), Way::Flows);
        let calm = Flags {
            moving_light: false,
            ..flags
        };
        assert_eq!(way(glass, true, calm, false, works), Way::Stands);
        assert_eq!(way(glass, false, flags, false, works), Way::Stands);
        let slow = Look::Painted {
            halo: false,
            loops: true,
        };
        assert_eq!(way(slow, true, flags, false, works), Way::Line);
    }

    #[test]
    fn done_turns_emerald_and_a_stop_only_goes() {
        let mut light = lit(Mode::Working);
        light.end(End::Done);
        on(&mut light, GREENS / 2.0);
        assert!((0.1..0.9).contains(&light.now().unwrap().green));
        on(&mut light, GREENS / 2.0);
        assert!(light.now().unwrap().green > 0.95, "{light:?}");
        on(&mut light, 2.0);
        assert!(light.idle() && light.now().is_none());

        let mut light = lit(Mode::Working);
        light.end(End::Stopped);
        on(&mut light, 0.1);
        assert_eq!(light.now().unwrap().green, 0.0);
        on(&mut light, 0.2);
        assert!(light.idle(), "{light:?}");
        // What was never there leaves nothing behind.
        let mut light = Aurora::default();
        light.end(End::Done);
        assert!(!light.step(FRAME) && light.now().is_none() && !light.brisk());
    }

    #[test]
    fn it_tires_when_nothing_happens_and_a_step_wakes_it() {
        let mut light = lit(Mode::Working);
        assert!(light.effort() == 1.0 && light.brisk());
        on(&mut light, FRESH + TIRES);
        assert!(light.effort() == 0.5 && !light.brisk());
        light.spur();
        on(&mut light, WAKES + 0.05);
        assert!(light.effort() == 1.0 && light.brisk());
        on(&mut light, SPUR + TIRES);
        assert_eq!(light.effort(), 0.5);
    }

    #[test]
    fn it_follows_the_voice_and_never_leaps() {
        let mut light = lit(Mode::Listening);
        let quiet = light.now().unwrap().strength;
        light.hear(1.0);
        light.step(FRAME);
        let next = light.now().unwrap().strength;
        assert!(next > quiet && next < quiet + 0.1, "{quiet} {next}");
        on(&mut light, 0.8);
        assert!(light.now().unwrap().strength > 0.95);
        for wrong in [f32::NAN, f32::INFINITY, -1.0] {
            light.hear(wrong);
            on(&mut light, 0.5);
            assert!((0.0..=1.0).contains(&light.now().unwrap().strength));
        }
        // From listening to working only its pace changes.
        let before = light.now().unwrap();
        light.begin(Mode::Working);
        light.step(FRAME);
        let after = light.now().unwrap();
        assert!((after.turn - before.turn).abs() < 0.01 && (after.strength - before.strength).abs() < 0.3);
        // No clock can throw it off.
        for wrong in [f32::NAN, -5.0, 1e9] {
            light.step(wrong);
            let now = light.now().unwrap();
            assert!((0.0..1.0).contains(&now.turn) && now.strength.is_finite());
        }
    }

    #[test]
    fn a_company_in_use_is_one_round_and_no_more() {
        let mut light = Aurora::default();
        light.once();
        on(&mut light, ONCE * 0.9);
        assert!(light.now().unwrap().turn > 0.8 && light.mode().is_none());
        on(&mut light, ONCE * 0.1 + GREENS + 0.05);
        assert!(light.now().is_none_or(|now| now.green > 0.95));
        on(&mut light, 2.0);
        assert!(light.idle());
        // While something goes on there is none on top of it.
        let mut light = lit(Mode::Working);
        let before = light;
        light.once();
        assert_eq!(light, before);
    }

    #[test]
    fn put_out_it_is_dark_at_once_and_comes_back_with_what_goes_on() {
        let mut light = lit(Mode::Working);
        light.put_out();
        assert!(light.now().is_none() && light.mode() == Some(Mode::Working));
        light.light_up();
        assert_eq!(light.mode(), Some(Mode::Working), "it is still known what for");
        on(&mut light, 0.5);
        assert!(light.now().is_some());
        light.end(End::Stopped);
        light.put_out();
        light.light_up();
        on(&mut light, 0.5);
        assert!(light.now().is_none());
    }

    /// Whatever happens, and whenever: no frame is much unlike the one before.
    #[test]
    fn nothing_jumps_when_one_thing_follows_another() {
        type Then = fn(&mut Aurora);
        let all: [(&str, Then); 5] = [
            ("stopped", |a| a.end(End::Stopped)),
            ("done", |a| a.end(End::Done)),
            ("listening", |a| a.begin(Mode::Listening)),
            ("again", |a| {
                a.end(End::Done);
                on(a, 0.6);
                a.begin(Mode::Working);
            }),
            ("a step", |a| a.spur()),
        ];
        for (name, then) in all {
            for wait in 0..32 {
                let mut light = lit(Mode::Working);
                on(&mut light, wait as f32 * 0.2);
                let mut before = light.now().unwrap();
                then(&mut light);
                if name == "again" {
                    before = light.now().unwrap();
                }
                for _ in 0..60 {
                    light.step(FRAME);
                    let Some(now) = light.now() else { break };
                    let more = now.strength - before.strength;
                    assert!(more < 0.12, "{name} after {wait}: {more} brighter");
                    assert!(name != "stopped" || more <= 0.0, "a stop only falls: {more}");
                    assert!((now.green - before.green).abs() < 0.2, "{name}: {before:?} {now:?}");
                    before = now;
                }
            }
        }
        // It is still emerald when the next thing begins.
        let mut light = lit(Mode::Working);
        light.end(End::Done);
        on(&mut light, 0.6);
        light.begin(Mode::Working);
        assert!(light.now().unwrap().green > 0.9);
        on(&mut light, 1.0);
        assert_eq!(light.now().unwrap().green, 0.0);
    }

    #[test]
    fn a_second_company_gets_its_round_too() {
        let mut light = Aurora::default();
        light.once();
        on(&mut light, ONCE + 0.6);
        let from = light.now().unwrap().turn;
        light.once();
        on(&mut light, ONCE / 2.0);
        let far = (light.now().unwrap().turn - from).rem_euclid(1.0);
        assert!((0.4..0.6).contains(&far), "{far}");
    }

    /// As a window does it: each frame says that it may flow.
    #[test]
    fn a_light_that_may_flow_in_every_frame_ends_all_the_same() {
        for (how, least, most) in [(End::Stopped, 0.1, 0.3), (End::Done, 1.2, 1.8)] {
            let mut light = Aurora::default();
            light.begin(Mode::Working);
            for _ in 0..60 {
                light.light_up();
                light.step(FRAME);
            }
            assert!(light.now().unwrap().strength > 0.5 && light.mode().is_some());
            light.end(how);
            let mut frames = 0;
            while light.step(FRAME) {
                light.light_up();
                frames += 1;
                assert!(frames < 600, "{how:?} never ends");
            }
            let took = frames as f32 * FRAME;
            assert!((least..most).contains(&took), "{how:?}: {took} s");
        }
    }

    #[test]
    fn the_brush_and_the_shader_have_the_same_colours() {
        for theme in BOTH {
            let colors = &Glass::get(theme).aurora;
            let plain = stops(colors, 0.0, 0.5);
            assert!(plain.iter().zip(LAP).all(|((at, p), lap)| *at == lap && p.alpha == 500));
            assert!((0..5).all(|n| plain[n].1.rgb == colors[n].rgb));
            assert!(stops(colors, 1.0, 1.0).iter().all(|(_, p)| p.rgb == colors[0].rgb));
        }
    }

    #[test]
    fn the_shader_is_told_in_its_own_order() {
        let hlsl = include_str!("../shaders/aurora.hlsl");
        let list = hlsl.split_once("cbuffer").unwrap().1.split_once('}').unwrap().0;
        let mut at = 0;
        for line in list.lines().filter(|l| l.trim_start().starts_with("float")) {
            let words: Vec<&str> = line.split_whitespace().collect();
            let place: usize = words[3].parse().unwrap();
            assert_eq!(place, at * 4, "{line}");
            at += words[0].strip_prefix("float").unwrap().parse().unwrap_or(1);
        }
        assert_eq!(at, 36);
        let shown = Shown {
            turn: 0.25,
            t: 3.0,
            strength: 0.5,
            green: 0.75,
        };
        for theme in BOTH {
            let block = shown.block((661, 582), 1.5, 28.0, theme);
            let first = [
                661.0 / 1.5,
                388.0,
                28.0,
                1.5,
                0.25,
                3.0,
                0.5 * peak(theme),
                cap(theme),
                0.75,
            ];
            assert_eq!(block[..9], first);
            let glass = Glass::get(theme);
            assert_eq!(block[12], f32::from(glass.aurora[0].rgb.0) / 255.0);
            assert_eq!(block[32], f32::from(glass.prism.crest.0) / 255.0);
        }
        // Where the colours are is said twice.
        for (n, stop) in LAP[1..5].iter().enumerate() {
            assert!(hlsl.contains(&format!("(k - {stop:.2})")), "stop {n}");
        }
    }

    #[test]
    fn the_built_shader_is_of_this_text() {
        let built = include_str!("../shaders/aurora.fnv").trim();
        let text = include_str!("../shaders/aurora.hlsl");
        assert_eq!(built, format!("{:016x}", crate::wave::sum(text)));
    }
}
