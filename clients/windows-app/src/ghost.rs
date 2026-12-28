//! The ghost the ask box turns into when it is put away: its shape, what it
//! does, and how it and the box turn into each other. Pure; `win/ghost.rs`
//! and `shaders/ghost.hlsl` paint it.
//!
//! At rest it peeks in from the side of the screen, with its hands on the edge.
//! When something goes on it comes out, and while the agent uses mouse or
//! keyboard it sits at a small keyboard and types. The user can pick it up: it
//! comes out whole, swings below the pointer, and glides to a side when it is
//! let go.
//!
//! It only shows what goes on. It answers nothing: a click on it opens the
//! box, and a question is still asked, and answered, in its own window.

use std::f32::consts::{PI, TAU};

use freefall_client_core::memory::learn::{End, Step};

use crate::session::Report;
use crate::theme::Rgb;

pub type At = (f32, f32);

/// What it is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Act {
    #[default]
    Rest,
    /// The microphone is open.
    Listen,
    Think,
    /// The agent used the screen: little arrows fly.
    Shoot,
    /// The agent used the keyboard.
    Type,
    Done,
    Fail,
    /// A question is open, in its own window.
    Ask,
}

impl Act {
    /// It does this for so many seconds, then what goes on again. None: for as
    /// long as that goes on.
    fn lasts(self) -> Option<f32> {
        match self {
            Act::Shoot | Act::Type => Some(1.7),
            Act::Done => Some(2.2),
            Act::Fail => Some(4.5),
            Act::Rest | Act::Listen | Act::Think | Act::Ask => None,
        }
    }

    /// What a report from the session thread looks like.
    pub fn of(report: &Report) -> Option<Act> {
        Some(match report {
            Report::Did(Step {
                kind,
                end: End::Done(_),
                ..
            }) if kind.starts_with("typing") || *kind == "pressing keys" => Act::Type,
            Report::Did(Step { end: End::Done(_), .. }) | Report::Step(Ok(())) => Act::Shoot,
            Report::Done => Act::Done,
            Report::Failed(_) => Act::Fail,
            _ => return None,
        })
    }

    /// The light around it: always blue, brighter when there is news.
    fn light(self) -> Rgb {
        match self {
            Act::Rest => Rgb(0x4F, 0x9B, 0xFF),
            Act::Listen => Rgb(0x4F, 0xD2, 0xFF),
            Act::Think => Rgb(0x6A, 0x8E, 0xFF),
            Act::Shoot | Act::Type => Rgb(0x3F, 0xB4, 0xFF),
            Act::Done => Rgb(0x9A, 0xE4, 0xFF),
            Act::Fail => Rgb(0x6F, 0x8A, 0xBC),
            Act::Ask => Rgb(0x8C, 0xC8, 0xFF),
        }
    }
}

/// How it stands. Everything here glides from one act to the next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// From where it floats.
    pub dx: f32,
    pub dy: f32,
    /// To the right, in radians.
    pub lean: f32,
    pub wide: f32,
    pub high: f32,
    /// The arms, up from hanging down, in radians.
    pub left: f32,
    pub right: f32,
    /// Where it looks.
    pub look: At,
    /// Its eyes are so far closed, of 1.
    pub lids: f32,
    pub smile: f32,
    /// At rest: how far it looks in over the edge of the screen, about 1.
    pub out: f32,
    /// Its eyes are shut with joy; its mouth is open; its tongue is out; it
    /// squints. Each of 1.
    pub joy: f32,
    pub laugh: f32,
    pub tongue: f32,
    pub squint: f32,
    /// The light around it, of 1.
    pub glow: f32,
    pub light: [f32; 3],
}

const STILL: Pose = Pose {
    dx: 0.0,
    dy: 0.0,
    lean: 0.0,
    wide: 1.0,
    high: 1.0,
    left: 0.35,
    right: 0.35,
    look: (0.0, 0.0),
    lids: 0.0,
    smile: 0.55,
    out: 1.0,
    joy: 0.0,
    laugh: 0.0,
    tongue: 0.0,
    squint: 0.0,
    glow: 0.55,
    light: [79.0, 155.0, 255.0],
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Ghost {
    /// What goes on.
    mood: Act,
    /// What it does for a moment, and for how long already.
    act: Option<(Act, f32)>,
    /// Since it began, and since the last change.
    pub t: f32,
    since: f32,
    level: f32,
    /// Since the pointer is on it.
    tickled: Option<f32>,
    /// Since the user clicked on it at rest.
    tapped: Option<f32>,
    /// Which way the pointer is, of 1, as seen with the edge on the right.
    sees: At,
    /// The agent has used mouse or keyboard in this task.
    works: bool,
    /// 0: it peeks in at the side; 1: it is out.
    front: f32,
    /// The keyboard is there, of 1.
    desk: f32,
    pose: Option<Pose>,
    /// How far it has turned round itself, in radians.
    pub spin: f32,
    /// The user has picked it up, or it is still on its way to the side.
    carried: bool,
    /// How it swings below the hand that moves it, each about 1 when that is
    /// fast, and how fast this changes.
    wind: At,
    gust: At,
    /// 1 at the right side of the screen, -1 at the left.
    pub way: f32,
}

/// The shader's numbers, in its order.
pub const BLOCK: usize = 56;
pub type Block = [f32; BLOCK];

/// Where it is in a picture, at 96 DPI.
#[derive(Debug, Clone, Copy)]
pub struct View {
    /// Its middle when it is out.
    pub at: At,
    /// The side of the screen: it holds on to it, and nothing is beyond it.
    pub edge: f32,
    pub right: bool,
    /// It is away from the side: nothing is cut off there.
    pub free: bool,
    /// Pixels in a unit.
    pub scale: f32,
    /// So much of it is there, of 1.
    pub there: f32,
}

/// Out, it is so much smaller than it is drawn, and at rest so much.
pub const SMALLER: f32 = 0.92;
const LARGER: f32 = 0.92;
/// At rest it holds on to the side so much higher up.
pub const HIGHER: f32 = 34.0;
/// Its light ends so far from its middle.
pub const REACH: f32 = 110.0;

/// It hangs on a spring: from the pointer, or from its place at the side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
    pub at: At,
    pub speed: At,
    pub held: bool,
}

impl Flight {
    /// `dt` later it is nearer to `to`.
    pub fn step(&mut self, to: At, dt: f32) {
        // Close behind the hand; a long glide home that goes a little too far.
        let (pull, slows) = if self.held { (900.0, 46.0) } else { (70.0, 12.5) };
        let dt = if dt > 0.0 { dt.min(0.05) / 8.0 } else { 0.0 };
        for _ in 0..8 {
            self.speed.0 += ((to.0 - self.at.0) * pull - self.speed.0 * slows) * dt;
            self.speed.1 += ((to.1 - self.at.1) * pull - self.speed.1 * slows) * dt;
            self.at.0 += self.speed.0 * dt;
            self.at.1 += self.speed.1 * dt;
        }
    }

    pub fn far(&self, to: At) -> f32 {
        (to.0 - self.at.0).hypot(to.1 - self.at.1)
    }
}

fn mix(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

impl Ghost {
    /// What goes on now.
    pub fn mood(&mut self, mood: Act) {
        if self.mood != mood {
            self.mood = mood;
            self.since = 0.0;
            self.works &= mood == Act::Think;
        }
        // The user has the floor, or is asked: nothing plays over that.
        if matches!(mood, Act::Ask | Act::Listen) {
            self.act = None;
        }
    }

    /// Something happened.
    pub fn act(&mut self, act: Act) {
        self.works |= matches!(act, Act::Shoot | Act::Type);
        // A step is told twice: what it was, and that it was done.
        if act == Act::Shoot && self.act.is_some_and(|(now, since)| now == Act::Type && since < 0.3) {
            return;
        }
        self.act = Some((act, 0.0));
    }

    pub fn hear(&mut self, level: f32) {
        let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
        self.level = self.level.max(level.sqrt());
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn does(&self) -> Act {
        self.act.map_or(self.mood, |a| a.0)
    }

    /// For so many seconds.
    pub fn time(&self) -> f32 {
        self.act.map_or(self.since, |a| a.1)
    }

    /// The pointer came, or went: it tickles.
    pub fn hover(&mut self, on: bool) {
        if on != self.tickled.is_some() {
            self.tickled = on.then_some(0.0);
        }
    }

    /// The user clicked on it. True: it is at rest and does something silly
    /// for [`SILLY`] seconds first.
    pub fn tap(&mut self) -> bool {
        let first = !self.comes() && self.tapped.is_none();
        if first {
            self.tapped = Some(0.0);
        }
        first
    }

    /// Which way the pointer is, each of 1.
    pub fn sees(&mut self, way: At) {
        self.sees = way;
    }

    /// Something goes on: it is out, or on its way.
    pub fn comes(&self) -> bool {
        self.does() != Act::Rest
    }

    /// Picked up, or let go. It is out whole as long as this is on.
    pub fn carry(&mut self, on: bool) {
        if on && !self.carried {
            (self.tickled, self.tapped) = (None, None);
        }
        self.carried = on;
    }

    pub fn carried(&self) -> bool {
        self.carried
    }

    /// It moves over the screen so fast, in units a second: what hangs from it
    /// stays behind and swings.
    pub fn blows(&mut self, speed: At, dt: f32) {
        let dt = if dt > 0.0 { dt.min(0.05) } else { 0.0 };
        let of = |v: f32| (v / 1100.0).clamp(-1.0, 1.0);
        let one = |now: &mut f32, gust: &mut f32, to: f32| {
            for _ in 0..4 {
                *gust += ((to - *now) * 190.0 - *gust * 11.0) * dt / 4.0;
                *now += *gust * dt / 4.0;
            }
        };
        one(&mut self.wind.0, &mut self.gust.0, of(speed.0));
        one(&mut self.wind.1, &mut self.gust.1, of(speed.1));
    }

    /// How far it has come out from the side, and how far the keyboard has.
    pub fn front(&self) -> f32 {
        self.front
    }

    pub fn desk(&self) -> f32 {
        self.desk
    }

    /// It uses the keyboard just now.
    pub fn busy(&self) -> bool {
        matches!(self.does(), Act::Shoot | Act::Type)
    }

    /// Nothing is on its way: it is where it belongs.
    pub fn arrive(&mut self) {
        self.front = f32::from(u8::from(self.comes()));
        (self.tickled, self.tapped) = (None, None);
        (self.carried, self.wind, self.gust) = (false, (0.0, 0.0), (0.0, 0.0));
    }

    /// How far a finger is lifted, of 1: left hand 0 to 3, right hand 4 to 7.
    pub fn finger(&self, n: usize) -> f32 {
        let by = n as f32;
        if self.tickled.is_some() {
            return 0.5 + 0.5 * (self.t * 24.0 + by * 1.9).sin();
        }
        // One finger after the other, now and then.
        match self.quirk() {
            Some((Quirk::Drums, t)) if n >= 4 => (t * 9.0 - by * 0.8).sin().max(0.0),
            _ => 0.0,
        }
    }

    /// It needs every picture; at rest half of them do.
    pub fn brisk(&self) -> bool {
        let moves = self.front > 0.0 && self.front < 1.0;
        let swings = self.wind.0.abs() + self.wind.1.abs() + self.gust.0.abs() > 0.01;
        self.comes() || self.carried || swings || moves || self.tickled.is_some() || self.tapped.is_some()
    }

    pub fn step(&mut self, dt: f32) {
        let dt = if dt > 0.0 { dt.min(0.05) } else { 0.0 };
        self.t += dt;
        self.since += dt;
        self.level = (self.level - dt * 2.2).max(0.0);
        if let Some((act, since)) = &mut self.act {
            *since += dt;
            if act.lasts().is_some_and(|lasts| *since >= lasts) {
                self.act = None;
                self.since = 0.0;
            }
        }
        self.spin = match (self.does(), self.time()) {
            (Act::Done, t) if t < 1.1 => TAU * 2.0 * ease(t / 1.1),
            _ => 0.0,
        };
        for since in [&mut self.tickled, &mut self.tapped].into_iter().flatten() {
            *since += dt;
        }
        if self.tapped.is_some_and(|since| since > 2.0 * SILLY) {
            self.tapped = None;
        }
        let toward = |now: f32, on: bool, takes: f32| (now + (if on { dt } else { -dt }) / takes).clamp(0.0, 1.0);
        self.front = toward(self.front, self.comes() || self.carried, 0.40);
        let sits = self.works && matches!(self.does(), Act::Think | Act::Shoot | Act::Type);
        self.desk = toward(self.desk, sits, 0.22);
        let to = self.aims();
        let from = self.pose.unwrap_or(to);
        let (slow, fast) = (1.0 - (-9.0 * dt).exp(), 1.0 - (-20.0 * dt).exp());
        self.pose = Some(Pose {
            dx: mix(from.dx, to.dx, fast),
            dy: mix(from.dy, to.dy, fast),
            lean: mix(from.lean, to.lean, slow),
            wide: mix(from.wide, to.wide, fast),
            high: mix(from.high, to.high, fast),
            left: mix(from.left, to.left, fast),
            right: mix(from.right, to.right, fast),
            look: (mix(from.look.0, to.look.0, slow), mix(from.look.1, to.look.1, slow)),
            lids: mix(from.lids, to.lids, fast),
            smile: mix(from.smile, to.smile, slow),
            out: mix(from.out, to.out, slow),
            joy: mix(from.joy, to.joy, fast),
            laugh: mix(from.laugh, to.laugh, fast),
            tongue: mix(from.tongue, to.tongue, fast),
            squint: mix(from.squint, to.squint, fast),
            glow: mix(from.glow, to.glow, slow),
            light: std::array::from_fn(|n| mix(from.light[n], to.light[n], slow)),
        });
    }

    pub fn pose(&self) -> Pose {
        self.pose.unwrap_or(STILL)
    }

    /// What it does now and then at rest, and for so long already.
    fn quirk(&self) -> Option<(Quirk, f32)> {
        let turn = self.since.rem_euclid(17.0);
        let all = [
            (Quirk::Spies, 4.0, 2.2),
            (Quirk::Drums, 9.0, 1.7),
            (Quirk::Hides, 13.5, 1.0),
        ];
        all.into_iter()
            .find(|(_, from, lasts)| self.does() == Act::Rest && (*from..from + lasts).contains(&turn))
            .map(|(quirk, from, _)| (quirk, turn - from))
    }

    /// How it stands in the end.
    fn aims(&self) -> Pose {
        let (act, t, since) = (self.does(), self.t, self.time());
        let Rgb(r, g, b) = act.light();
        let mut p = Pose {
            dy: 2.6 * (t * 1.9).sin(),
            lean: 0.035 * (t * 1.1).sin(),
            left: 0.35 + 0.10 * (t * 1.9).sin(),
            right: 0.35 + 0.10 * (t * 1.9 + 0.6).sin(),
            look: (1.6 * (t * 0.45).sin(), 0.8 * (t * 0.31).sin()),
            light: [r, g, b].map(f32::from),
            ..STILL
        };
        // A blink takes 0.14 s, and two of them are not equally far apart.
        let blink = |every: f32| t.rem_euclid(every) < 0.14;
        if blink(3.7) || blink(5.9) {
            p.lids = 1.0;
        }
        match act {
            // Here it lies on its side: x goes up the screen, and y to the
            // edge that it holds on to.
            Act::Rest => {
                p.dy = 0.0;
                p.lean = 0.05 * (t * 0.9).sin();
                p.out = 1.0 + 0.03 * (t * 1.7).sin();
                p.look = (-2.6 * self.sees.1, 3.4 * self.sees.0);
                match self.quirk() {
                    Some((Quirk::Spies, t)) => {
                        p.out = 1.22;
                        p.look = (if t < 1.1 { 2.8 } else { -2.8 }, -2.0);
                    }
                    Some((Quirk::Hides, _)) => p.out = 0.12,
                    _ => {}
                }
                if let Some(since) = self.tickled {
                    // It giggles, and has to breathe in between.
                    let bout = since.rem_euclid(1.75);
                    if bout < 1.3 {
                        let shakes = (since * 25.0).sin();
                        p.lean = 0.17 * shakes;
                        p.out = 1.10 + 0.10 * (since * 12.5).sin();
                        (p.wide, p.high) = (1.0 + 0.08 * shakes, 1.0 - 0.09 * shakes);
                        (p.joy, p.lids) = (1.0, 0.0);
                        p.laugh = 0.65 + 0.35 * (since * 25.0 + 1.0).sin();
                    } else {
                        (p.out, p.high, p.laugh) = (1.16, 1.06, 0.25);
                    }
                    (p.glow, p.smile) = (0.95, 1.0);
                }
                if let Some(since) = self.tapped {
                    // A click: flat as a pancake, then long, with its tongue out.
                    let boing = (since * 15.0).cos() * (-3.0 * since).exp();
                    (p.wide, p.high) = (1.0 + 0.30 * boing, 1.0 - 0.34 * boing);
                    (p.out, p.lean) = (1.18, 0.10 * (since * 22.0).sin());
                    (p.tongue, p.squint, p.joy, p.laugh, p.lids) = (1.0, 1.0, 0.0, 0.0, 0.0);
                    (p.look, p.glow) = ((0.0, 1.0), 1.0);
                }
            }
            Act::Listen => {
                p.lean = -0.16;
                p.dx = -4.0;
                (p.wide, p.high) = (1.04 + 0.12 * self.level, 1.04 + 0.08 * self.level);
                p.glow = 0.7 + 0.3 * self.level;
                p.look = (-2.0, 0.0);
                // A hand at its ear.
                p.left = 2.5;
                p.smile = 0.3;
            }
            // Between two steps it stays at the keyboard and looks at the screen.
            Act::Think if self.works => {
                p.look = (-2.4 + 1.2 * (t * 1.1).sin(), -2.6);
                (p.smile, p.glow) = (0.5, 0.8);
            }
            Act::Think => {
                p.look = (4.0 * (t * 1.7).cos(), -2.0 + 2.6 * (t * 1.7).sin());
                p.lean = 0.10 * (t * 1.2).sin();
                p.right = 2.1 + 0.08 * (t * 5.0).sin();
                (p.smile, p.glow) = (0.1, 0.75);
            }
            // At the keyboard: eyes on the keys, and now and then a look up.
            Act::Shoot | Act::Type => {
                let up = (since * 2.6 + 0.4).sin() > 0.75;
                p.look = (1.6 * (since * 5.0).sin(), if up { -2.6 } else { 3.2 });
                p.dy = 1.0 * (since * 21.0).sin();
                p.lean = 0.045 * (since * 7.0).sin();
                (p.glow, p.smile) = (0.9, 1.0);
            }
            Act::Done => {
                let hop = (since * 2.8).sin().max(0.0) * (1.0 - since / 2.2).max(0.0);
                p.dy = -13.0 * hop;
                (p.left, p.right) = (2.5, 2.5);
                (p.glow, p.smile, p.lids) = (1.0, 1.0, 0.0);
            }
            Act::Fail => {
                (p.dy, p.wide, p.high) = (7.0 + 0.8 * (t * 1.2).sin(), 1.07, 0.88);
                (p.left, p.right) = (0.05, 0.05);
                p.look = (0.0, 3.5);
                p.lids = p.lids.max(0.45);
                (p.glow, p.smile, p.lean) = (0.25, -0.9, 0.05);
            }
            Act::Ask => {
                let hop = (t * 5.2).sin().abs();
                p.dy = 4.0 - 14.0 * hop;
                (p.wide, p.high) = (1.06 - 0.10 * hop, 0.94 + 0.12 * hop);
                p.right = 2.5 + 0.45 * (t * 15.0).sin();
                p.left = 1.0;
                (p.glow, p.smile, p.lids) = (1.0, 0.2, 0.0);
            }
        }
        if self.carried && act != Act::Ask {
            // It enjoys the ride, with its arms up.
            let fast = self.wind.0.hypot(self.wind.1).min(1.0);
            (p.dx, p.dy, p.lean) = (0.0, 0.0, 0.0);
            (p.left, p.right) = (
                1.75 + 0.7 * fast + 0.12 * (t * 9.0).sin(),
                1.75 + 0.7 * fast + 0.12 * (t * 9.0 + 1.0).sin(),
            );
            p.look = (3.0 * self.wind.0 * self.way, 3.0 * self.wind.1);
            (p.wide, p.high) = (1.0 - 0.07 * fast, 1.0 + 0.10 * fast);
            (p.joy, p.tongue, p.squint) = (0.0, 0.0, 0.0);
            (p.glow, p.smile, p.laugh) = (1.0, 1.0, 0.3 + 0.6 * fast);
        } else if act != Act::Rest {
            // Some of its look goes to the pointer.
            p.look.0 += 1.0 * self.sees.0;
            p.look.1 += 1.0 * self.sees.1;
        }
        p
    }

    /// The numbers for the shader.
    pub fn block(&self, v: &View) -> Block {
        let (p, way) = (self.pose(), if v.right { 1.0 } else { -1.0 });
        let out = ease(self.front);
        // At rest it lies on its side and holds on to the edge, which is so far
        // below its middle.
        let holds = 15.0 - 44.0 * (1.0 - p.out);
        let at = (
            mix(v.edge - way * holds, v.at.0 + way * p.dx * SMALLER, out),
            mix(v.at.1 - HIGHER, v.at.1 + p.dy * SMALLER, out),
        );
        let zoom = mix(LARGER, SMALLER, out);
        let desk = ease(self.desk) * out;
        let since = self.time();
        let busy = self.busy();
        let mut b = [0.0; BLOCK];
        b[..4].copy_from_slice(&[at.0, at.1, zoom, v.scale]);
        b[4] = self.t;
        b[5] = -way * PI / 2.0 * (1.0 - out) + 0.55 * self.wind.0 * out;
        b[6..8].copy_from_slice(&[v.edge, if v.free { 0.0 } else { way }]);
        let look = (p.look.0 * way, p.look.1);
        b[8..12].copy_from_slice(&[
            0.12 * look.0 + self.spin,
            0.065 * look.1,
            way * p.lean,
            if busy && desk > 0.5 {
                ((since * 13.0) as usize * 7 % 24) as f32
            } else {
                -1.0
            },
        ]);
        b[12..16].copy_from_slice(&[p.wide, p.high, desk, f32::from(u8::from(self.does() == Act::Ask))]);
        b[16..24].copy_from_slice(&[look.0, look.1, p.lids, p.smile, p.joy, p.laugh, p.tongue, p.squint]);
        b[24..28].copy_from_slice(&[p.glow, -15.0 * self.wind.0 * out, -7.0 * self.wind.1 * out, v.there]);
        for (to, from) in b[28..31].iter_mut().zip(p.light) {
            *to = from / 255.0;
        }
        b[31] = REACH;
        for n in 0..2usize {
            let side = n as f32 * 2.0 - 1.0;
            let up = if (n == 0) == v.right { p.left } else { p.right };
            let hold = [side * 24.0, holds / zoom + 1.0, 17.0];
            let hang = [side * (20.0 + 15.0 * up.sin()), 1.0 + 16.0 * up.cos(), 9.0];
            let wave = |fast: f32, by: f32| if busy { (since * fast + by).sin().max(0.0) } else { 0.0 };
            let along = if busy { 3.0 * (since * 4.3 + side).sin() } else { 0.0 };
            let taps = [side * 12.0 + along, 28.0 - 5.0 * wave(21.0, 1.5 + 1.5 * side), 31.0];
            for k in 0..3 {
                b[32 + 4 * n + k] = mix(mix(hold[k], hang[k], out), taps[k], desk);
            }
            // Hands on the edge have long fingers, and lifted ones short ones.
            let (long, points) = if out < 0.5 {
                (14.0 * (1.0 - 2.0 * out), (0.0, -1.0))
            } else {
                let open = 5.0 * ease((up - 1.0) / 0.8) * (2.0 * out - 1.0);
                (open, (side * up.sin(), up.cos()))
            };
            b[35 + 4 * n] = mix(long, 7.0, desk);
            let points = if desk > 0.3 { (0.0, 1.0) } else { points };
            b[40 + 2 * n..][..2].copy_from_slice(&[points.0, points.1]);
            for k in 0..4 {
                let lifts = wave(31.0, k as f32 * 2.3 + side);
                b[44 + 4 * n + k] = mix(self.finger(4 * n + k) * (1.0 - out), lifts, desk);
            }
        }
        b[52..54].copy_from_slice(&[at.0, at.1]);
        b
    }
}

/// What it does by itself at rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quirk {
    /// It leans in and looks up and down the screen.
    Spies,
    Drums,
    Hides,
}

/// For so many seconds it is silly before the box opens.
pub const SILLY: f32 = 0.42;

/// Slow, fast, slow.
pub fn ease(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// One arrow in so many seconds.
pub const SHOT: f32 = 0.42;

/// The outline of ghost and box has this many points: up the left side, over
/// the top, down the right side, then back along the bottom.
pub const POINTS: usize = 180;
const OVER: usize = 120;

/// So many points at equal distances along a line.
fn spread(line: &[At], n: usize) -> impl Iterator<Item = At> + '_ {
    let far = |w: &[At]| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
    let whole: f32 = line.windows(2).map(far).sum();
    let (mut at, mut gone) = (0, 0.0);
    (0..n).map(move |k| {
        let to = whole * k as f32 / n as f32;
        while at + 2 < line.len() && gone + far(&line[at..at + 2]) < to {
            gone += far(&line[at..at + 2]);
            at += 1;
        }
        let part = ((to - gone) / far(&line[at..at + 2]).max(1e-6)).clamp(0.0, 1.0);
        (
            mix(line[at].0, line[at + 1].0, part),
            mix(line[at].1, line[at + 1].1, part),
        )
    })
}

fn arc(middle: At, radius: f32, from: f32, to: f32) -> impl Iterator<Item = At> {
    (0..=24).map(move |k| {
        let a = mix(from, to, k as f32 / 24.0);
        (middle.0 + radius * a.cos(), middle.1 + radius * a.sin())
    })
}

/// Its head over an edge at y = 0, about 42 wide and 50 high; what is below
/// the edge is not seen.
pub fn peeking() -> Vec<At> {
    const HEAD: f32 = 21.0;
    let (low, top) = (22.0, -29.0);
    let mut over: Vec<At> = (0..=6).map(|k| (-HEAD, mix(low, top, k as f32 / 6.0))).collect();
    over.extend(arc((0.0, top), HEAD, PI, TAU));
    over.extend((0..=6).map(|k| (HEAD, mix(top, low, k as f32 / 6.0))));
    let under: Vec<At> = (0..=12).map(|k| (mix(HEAD, -HEAD, k as f32 / 12.0), low)).collect();
    spread(&over, OVER).chain(spread(&under, POINTS - OVER)).collect()
}

/// Half as wide and as high as the ghost is.
pub const HALF: At = (30.0, 40.0);

/// The ghost around (0, 0), about 56 wide and 76 high. Its skirt is on its way
/// at `t`.
pub fn outline(t: f32) -> Vec<At> {
    const HEAD: f32 = 21.5;
    let (top, foot) = (-16.5, 30.0);
    // The sides swing out a little to the foot.
    let side = |k: usize| {
        let u = k as f32 / 12.0;
        (HEAD + 6.6 * u * u, mix(top, foot, u))
    };
    let mut over: Vec<At> = (0..=12).rev().map(|k| (-side(k).0, side(k).1)).collect();
    over.extend(arc((0.0, top), HEAD, PI, TAU));
    over.extend((0..=12).map(side));
    let wide = side(12).0;
    let under: Vec<At> = (0..=60)
        .map(|k| {
            let u = k as f32 / 60.0;
            // Just under zero at the end, which has no such power.
            let hem = (PI * u).sin().max(0.0).powf(0.35);
            let waves = 0.5 - 0.5 * (TAU * 3.5 * u + 2.2 * t).cos();
            (wide * (1.0 - 2.0 * u), foot + hem * (-2.0 + 9.0 * waves))
        })
        .collect();
    spread(&over, OVER).chain(spread(&under, POINTS - OVER)).collect()
}

/// A box with round corners, in the same order.
pub fn card([x, y, w, h]: [f32; 4], radius: f32) -> Vec<At> {
    let r = radius.min(w / 2.0).min(h / 2.0);
    let (left, right, top, foot) = (x + r, x + w - r, y + r, y + h - r);
    let low = PI / 4.0;
    let mut over: Vec<At> = arc((left, foot), r, PI - low, PI).collect();
    over.extend(arc((left, top), r, PI, 1.5 * PI));
    over.extend(arc((right, top), r, 1.5 * PI, TAU));
    over.extend(arc((right, foot), r, 0.0, low));
    let mut under: Vec<At> = arc((right, foot), r, low, 2.0 * low).collect();
    under.extend(arc((left, foot), r, PI / 2.0, PI - low));
    spread(&over, OVER).chain(spread(&under, POINTS - OVER)).collect()
}

/// A capsule from one place to another: a finger.
pub fn limb(from: At, to: At, wide: f32) -> Vec<At> {
    let a = (to.1 - from.1).atan2(to.0 - from.0);
    arc(to, wide, a - PI / 2.0, a + PI / 2.0)
        .chain(arc(from, wide, a + PI / 2.0, a + 1.5 * PI))
        .collect()
}

pub fn oval(middle: At, radii: At) -> Vec<At> {
    (0..36)
        .map(|k| {
            let a = TAU * k as f32 / 36.0;
            (middle.0 + radii.0 * a.cos(), middle.1 + radii.1 * a.sin())
        })
        .collect()
}

/// A little star with four points.
pub fn star(middle: At, size: f32) -> Vec<At> {
    (0..8)
        .map(|k| {
            let (a, r) = (PI / 4.0 * k as f32, if k % 2 == 0 { size } else { size * 0.24 });
            (middle.0 + r * a.sin(), middle.1 - r * a.cos())
        })
        .collect()
}

/// The box turns into the ghost in so many seconds, and back.
pub const TURNS: f32 = 0.62;
/// What is farthest away starts so much later.
const LAG: f32 = 0.13;

/// How far a point is on its way so long after it began: a spring that goes a
/// little too far and comes back.
fn sprung(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let (falls, swings) = (10.5, 10.0);
    1.0 - (-falls * t).exp() * ((swings * t).cos() + falls / swings * (swings * t).sin())
}

/// The outline on its way from one shape to the other, so long after it began.
/// What is nearest to where it goes leads, so that it pours into the new shape.
pub fn between(from: &[At], to: &[At], t: f32) -> Vec<At> {
    let n = to.len().max(1) as f32;
    let middle = to
        .iter()
        .fold((0.0, 0.0), |sum: At, p| (sum.0 + p.0 / n, sum.1 + p.1 / n));
    let far = |p: &At| (p.0 - middle.0).hypot(p.1 - middle.1);
    let most = from.iter().map(far).fold(1.0, f32::max);
    from.iter()
        .zip(to)
        .map(|(a, b)| {
            let part = sprung(t - LAG * far(a) / most);
            (mix(a.0, b.0, part), mix(a.1, b.1, part))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_shapes_have_the_same_points_in_the_same_order() {
        let (ghost, card) = (outline(0.3), card([0.0, 0.0, 420.0, 300.0], 28.0));
        assert_eq!((ghost.len(), card.len()), (POINTS, POINTS));
        for shape in [&ghost, &card] {
            let low = shape[0].1;
            assert!(shape[OVER / 2].1 < low, "over the top first");
            assert!(shape[0].0 < shape[OVER].0, "from the left to the right");
        }
        assert!(ghost.iter().all(|p| p.0.abs() <= HALF.0 && p.1.abs() <= HALF.1));
    }

    #[test]
    fn it_begins_as_one_shape_and_ends_as_the_other() {
        let (ghost, card) = (outline(0.0), card([-400.0, -300.0, 420.0, 300.0], 28.0));
        assert_eq!(between(&card, &ghost, 0.0), card);
        let end = between(&card, &ghost, TURNS);
        let off = end.iter().zip(&ghost).map(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1));
        assert!(off.fold(0.0, f32::max) < 4.0);
    }

    #[test]
    fn a_moment_passes_and_a_question_is_not_played_over() {
        let mut g = Ghost::default();
        g.mood(Act::Think);
        g.act(Act::Shoot);
        assert_eq!(g.does(), Act::Shoot);
        for _ in 0..60 {
            g.step(0.05);
        }
        assert_eq!(g.does(), Act::Think);
        g.act(Act::Type);
        g.mood(Act::Ask);
        assert_eq!(g.does(), Act::Ask);
    }

    fn after(g: &mut Ghost, seconds: f32) {
        for _ in 0..(seconds / 0.02) as usize {
            g.step(0.02);
        }
    }

    #[test]
    fn it_peeks_at_rest_and_sits_at_the_keyboard_while_the_agent_works() {
        let mut g = Ghost::default();
        after(&mut g, 1.0);
        assert_eq!((g.front(), g.desk()), (0.0, 0.0));
        g.mood(Act::Think);
        after(&mut g, 1.0);
        assert_eq!((g.front(), g.desk()), (1.0, 0.0), "it only thinks");
        g.act(Act::Shoot);
        after(&mut g, 4.0);
        assert_eq!(
            (g.does(), g.desk()),
            (Act::Think, 1.0),
            "it stays there between two steps"
        );
        g.mood(Act::Ask);
        after(&mut g, 1.0);
        assert_eq!((g.front(), g.desk()), (1.0, 0.0));
        g.mood(Act::Rest);
        after(&mut g, 1.0);
        assert_eq!((g.front(), g.desk()), (0.0, 0.0));
    }

    #[test]
    fn it_giggles_when_it_is_tickled_and_is_silly_only_at_rest() {
        let mut g = Ghost::default();
        after(&mut g, 0.5);
        g.hover(true);
        after(&mut g, 0.6);
        assert!(g.pose().joy > 0.9 && g.pose().laugh > 0.1);
        g.hover(false);
        after(&mut g, 1.0);
        assert!(g.pose().joy < 0.01);
        assert!(g.tap());
        assert!(!g.tap(), "the second click opens the box at once");
        after(&mut g, 0.3);
        assert!(g.pose().tongue > 0.9);
        let mut g = Ghost::default();
        g.mood(Act::Ask);
        assert!(!g.tap(), "a question is open: nothing holds the box up");
    }

    #[test]
    fn it_looks_in_over_the_edge_and_not_too_far() {
        let shape = peeking();
        assert_eq!(shape.len(), POINTS);
        assert!(shape[OVER / 2].1 < -42.0 && shape[0].0 < shape[OVER].0);
        assert!(shape.iter().all(|p| p.0.abs() <= 21.1 && (-50.1..=22.1).contains(&p.1)));
    }

    #[test]
    fn picked_up_it_is_out_whole_and_let_go_it_glides_home() {
        let mut g = Ghost::default();
        after(&mut g, 0.5);
        g.carry(true);
        g.blows((900.0, 0.0), 0.02);
        after(&mut g, 0.6);
        assert_eq!((g.front(), g.does()), (1.0, Act::Rest));
        g.carry(false);
        after(&mut g, 0.6);
        assert_eq!(g.front(), 0.0);
        let (mut f, home) = (
            Flight {
                at: (400.0, 300.0),
                speed: (0.0, 0.0),
                held: false,
            },
            (1878.0, 900.0),
        );
        let mut most = 0.0f32;
        for _ in 0..120 {
            f.step(home, 0.016);
            most = most.max(f.at.0);
        }
        assert!(f.far(home) < 1.0, "{f:?}");
        assert!(most < home.0 + 150.0, "{most}");
        f.held = true;
        for _ in 0..15 {
            f.step((900.0, 500.0), 0.016);
        }
        assert!(f.far((900.0, 500.0)) < 12.0, "it stays with the hand: {f:?}");
    }

    #[test]
    fn the_shader_gets_its_numbers_in_its_order() {
        let hlsl = include_str!("../shaders/ghost.hlsl");
        let list = hlsl.split_once("cbuffer").unwrap().1.split_once('}').unwrap().0;
        let mut at = 0;
        for line in list.lines().filter(|l| l.trim_start().starts_with("float")) {
            let words: Vec<&str> = line.split_whitespace().collect();
            let size: usize = words[0].strip_prefix("float").unwrap().parse().unwrap_or(1);
            let said = line.split_once("//").unwrap().1.split_whitespace().next().unwrap();
            assert_eq!(said.trim_end_matches(','), (at * 4).to_string(), "{line}");
            assert!(at % 4 + size <= 4, "{line}");
            at += size;
        }
        assert_eq!(at, BLOCK);
        let all = [
            Act::Rest,
            Act::Listen,
            Act::Think,
            Act::Shoot,
            Act::Type,
            Act::Done,
            Act::Fail,
            Act::Ask,
        ];
        for right in [true, false] {
            let view = View {
                at: (120.0, 148.0),
                edge: if right { 162.0 } else { 78.0 },
                right,
                free: false,
                scale: 1.5,
                there: 1.0,
            };
            for act in all {
                let mut g = Ghost::default();
                g.mood(act);
                for _ in 0..80 {
                    g.step(0.02);
                    let b = g.block(&view);
                    assert!(b.iter().all(|v| v.is_finite()), "{act:?}");
                    assert_eq!((b[2] > 0.0, b[3], b[27]), (true, 1.5, 1.0));
                }
            }
        }
    }

    #[test]
    fn its_light_is_blue_whatever_it_does() {
        for act in [
            Act::Rest,
            Act::Listen,
            Act::Think,
            Act::Type,
            Act::Done,
            Act::Fail,
            Act::Ask,
        ] {
            let Rgb(r, g, b) = act.light();
            assert!(b > g && g > r, "{act:?}");
        }
    }

    /// `FREEFALL_WRITE_SHADER=ghost cargo test --test wave_shader` builds it anew.
    #[test]
    fn the_built_shader_is_of_this_text() {
        let built = include_str!("../shaders/ghost.fnv").trim();
        let sum = crate::wave::sum(include_str!("../shaders/ghost.hlsl"));
        assert_eq!(built, format!("{sum:016x}"));
    }

    /// One bad number and nothing of the body is painted.
    #[test]
    fn every_point_of_the_outline_is_a_number() {
        for t in [0.0, 0.7, 31.4] {
            assert!(outline(t).iter().all(|p| p.0.is_finite() && p.1.is_finite()), "{t}");
        }
    }
}
