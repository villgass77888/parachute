//! What moves in a window: springs, lights that come and go, and one store
//! that keeps them for every part. All of it is sums; time comes from the
//! caller, in seconds, and places are in units (pixels at 96 DPI).
//!
//! The controls stay the truth. The store only eases towards what they say, and
//! only paint follows it: no click area, no guard and no press waits for it.
//!
//! One frame: [`Store::aim`] with what is true now, `let moving =
//! store.step(dt)`, paint each part with [`Store::of`], and stop the clock when
//! nothing moves.

/// `[x, y, w, h]`, as in `layout::Place`.
pub type Place = [i32; 4];

/// The same while it is on its way.
pub type Area = [f32; 4];

/// The id of a part that nobody asks about, as `layout::PLAIN`. Many share it,
/// so it is never a key.
const PLAIN: i32 = -1;

/// No step is longer, however long the last frame was ago.
pub const LONGEST: f32 = 0.05;

/// How a spring moves: its speed (per second, 4 to 60) and its damping (0.3 to
/// 1). At 1 it never goes past its goal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
    pub w: f32,
    pub z: f32,
}

// Every feel there is; no part has numbers of its own.
/// Fill, glow and ink under the pointer.
pub const HOVER: Feel = Feel { w: 30.0, z: 1.0 };
/// Going down.
pub const PRESS: Feel = Feel { w: 25.0, z: 1.0 };
/// Coming back up, once a little too far.
pub const RELEASE: Feel = Feel { w: 28.0, z: 0.55 };
/// The edge of a plate that goes first; a knob, a dot.
pub const SLIDE: Feel = Feel { w: 28.0, z: 0.8 };
/// The edge of a plate that comes after: this gives the stretch.
pub const TRAIL: Feel = Feel { w: 20.0, z: 1.0 };
/// The light behind the pointer.
pub const FOLLOW: Feel = Feel { w: 18.0, z: 1.0 };
/// One icon becomes another.
pub const ICON: Feel = Feel { w: 24.0, z: 0.8 };

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub x: f32,
    /// Its speed, per second.
    pub v: f32,
    pub goal: f32,
}

impl Spring {
    /// At rest there.
    pub fn at(x: f32) -> Spring {
        Spring { x, v: 0.0, goal: x }
    }

    /// Where it is `t` later. In closed form: many small steps and a large one
    /// come to the same place.
    pub fn after(&self, Feel { w, z }: Feel, t: f32) -> Spring {
        let (d, v) = (self.x - self.goal, self.v);
        let (d, v) = if z >= 1.0 {
            let fade = (-w * t).exp();
            let push = v + w * d;
            ((d + push * t) * fade, (v - push * w * t) * fade)
        } else {
            let q = w * (1.0 - z * z).sqrt();
            let fade = (-z * w * t).exp();
            let (sin, cos) = (q * t).sin_cos();
            (
                fade * (d * cos + (v + z * w * d) / q * sin),
                fade * (v * cos - (z * w * v + w * w * d) / q * sin),
            )
        };
        Spring {
            x: self.goal + d,
            v,
            goal: self.goal,
        }
    }

    /// `unit`: its values are places in units; else they go from 0 to 1.
    pub fn step(&mut self, feel: Feel, dt: f32, unit: bool) {
        *self = self.after(feel, tidy(dt));
        if self.rests(unit) {
            self.snap();
        }
    }

    pub fn rests(&self, unit: bool) -> bool {
        let (near, slow) = if unit { (0.1, 1.0) } else { (0.002, 0.02) };
        (self.x - self.goal).abs() < near && self.v.abs() < slow
    }

    pub fn snap(&mut self) {
        *self = Spring::at(self.goal);
    }

    /// Straight to the goal, never past it: from 0 to 1 in [`FADE`].
    fn fade(&mut self, dt: f32) {
        let most = tidy(dt) / FADE;
        self.x += (self.goal - self.x).clamp(-most, most);
        self.v = 0.0;
        if self.rests(false) {
            self.snap();
        }
    }
}

/// How long a fill takes where nothing may move.
pub const FADE: f32 = 0.08;

/// Never back, never far, and never not a number.
fn tidy(dt: f32) -> f32 {
    if dt > 0.0 { dt.min(LONGEST) } else { 0.0 }
}

/// From 0 at 0 to 1 at `long`, soft at both ends.
pub fn soft(t: f32, long: f32) -> f32 {
    if t >= long {
        return 1.0;
    }
    let u = (t / long).max(0.0);
    u * u * (3.0 - 2.0 * u)
}

/// How a light comes, stays and leaves, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape3 {
    pub rise: f32,
    pub hold: f32,
    pub fall: f32,
}

const fn shape(rise: f32, hold: f32, fall: f32) -> Shape3 {
    Shape3 { rise, hold, fall }
}

/// The light at the pointer.
pub const LIGHT: Shape3 = shape(0.12, 0.15, 0.70);
/// What stays on a row that the pointer has left.
pub const ROW: Shape3 = shape(0.07, 0.08, 0.55);
/// The glow around a part that was pressed.
pub const PRESS_GLOW: Shape3 = shape(0.08, 0.10, 0.45);
pub const AURORA: Shape3 = shape(0.35, 0.25, 0.90);
pub const AURORA_STOP: Shape3 = shape(0.35, 0.0, 0.20);
/// A row where nothing may move.
const ROW_FADE: Shape3 = shape(FADE, 0.0, FADE);

/// A light that comes quickly and leaves slowly, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Envelope {
    value: f32,
    on: bool,
    /// How long ago it turned, and what it was then.
    since: f32,
    from: f32,
}

impl Envelope {
    /// At rest, lit or dark.
    pub fn at(on: bool) -> Envelope {
        let value = f32::from(u8::from(on));
        Envelope {
            value,
            on,
            since: 0.0,
            from: value,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    /// Goes on from what it is now, so it never jumps.
    pub fn turn(&mut self, on: bool) {
        if on != self.on {
            *self = Envelope {
                value: self.value,
                on,
                since: 0.0,
                from: self.value,
            };
        }
    }

    pub fn step(&mut self, shape: Shape3, dt: f32) -> f32 {
        self.since += tidy(dt);
        self.value = match self.on {
            true if self.since >= shape.rise => 1.0,
            true => self.from + (1.0 - self.from) * soft(self.since, shape.rise),
            false => self.from * (1.0 - soft(self.since - shape.hold, shape.fall)),
        };
        if self.rests() {
            self.snap();
        }
        self.value
    }

    pub fn rests(&self) -> bool {
        if self.on { self.value >= 1.0 } else { self.value <= 0.0 }
    }

    pub fn snap(&mut self) {
        *self = Envelope::at(self.on);
    }
}

/// One run with a start and an end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    /// How long ago it began.
    pub since: f32,
    pub long: f32,
    /// So long nothing happens at first.
    pub wait: f32,
}

impl Track {
    pub fn new(long: f32, wait: f32) -> Track {
        Track { since: 0.0, long, wait }
    }

    pub fn step(&mut self, dt: f32) {
        self.since += tidy(dt);
    }

    /// How much of it is done, of 1.
    pub fn linear(&self) -> f32 {
        ((self.since - self.wait) / self.long).clamp(0.0, 1.0)
    }

    /// The same, quick at first.
    pub fn out(&self) -> f32 {
        out(self.linear())
    }

    pub fn ended(&self) -> bool {
        self.since >= self.wait + self.long
    }
}

fn out(u: f32) -> f32 {
    1.0 - (1.0 - u).powi(3)
}

/// Moves a track on and lets go of it at its end. True while it runs.
fn run(track: &mut Option<Track>, dt: f32) -> bool {
    if let Some(t) = track {
        t.step(dt);
    }
    *track = track.filter(|t| !t.ended());
    track.is_some()
}

/// How much may move here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Calm {
    Full,
    /// Only fills, in [`FADE`]: no scale, no travel, no light.
    Fades,
    /// What is true shows at once.
    #[default]
    Still,
}

/// The same for the whole process, asked for each frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Flags {
    /// A task runs: no light at the pointer.
    pub task: bool,
    /// The question is on screen, or the microphone is open: all is still.
    pub question: bool,
    pub microphone: bool,
    /// The setting "Moving light".
    pub moving_light: bool,
}

/// What a part does when it is touched.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum React {
    /// Only painted, or typed into: the store does not know it.
    #[default]
    Nothing,
    /// Grows under the pointer.
    Button,
    /// A button that is one of a few: light runs round it when it is chosen.
    Pick,
    /// It touches its neighbours, so it lights and does not grow, and stays
    /// lit a moment.
    Row,
    /// A row that is one of a few: light runs round it when it is chosen.
    Model,
    /// A row whose plate is that of its group: the id of the first of them.
    Member(i32),
    /// Its knob does what others do with their size, and it has no press light.
    Switch,
}

impl React {
    fn grows(self) -> bool {
        matches!(self, React::Button | React::Pick)
    }

    fn trails(self) -> bool {
        matches!(self, React::Row | React::Model | React::Member(_))
    }

    fn flows(self) -> bool {
        matches!(self, React::Pick | React::Model)
    }

    fn lights(self) -> bool {
        !matches!(self, React::Nothing | React::Switch)
    }

    fn group(self) -> Option<i32> {
        match self {
            React::Member(group) if group != PLAIN => Some(group),
            _ => None,
        }
    }
}

/// What is true of one part now.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Truth {
    pub id: i32,
    pub react: React,
    pub at: Place,
    pub over: bool,
    pub down: bool,
    pub on: bool,
    /// It cannot be used: it does nothing under the pointer.
    pub off: bool,
    pub focus: bool,
    /// Where the pointer pressed it, in the window. None: by a key.
    pub press: Option<(f32, f32)>,
    /// `Icon::code` of its icon, if that can change; else 0.
    pub icon: u16,
    /// What it stands for ([`what`]), where its id is used again for something
    /// else, as for the rows of each company; else 0. Another number is another
    /// part: it is there at rest, as a new one is.
    pub what: u32,
}

/// A number for [`Truth::what`], made from words that stay the same as long as
/// the part is the same: the name of a model, not the mark beside it.
pub fn what(words: &str) -> u32 {
    let add = |sum: u32, byte| (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193);
    words.bytes().fold(0x811c_9dc5, add)
}

impl Truth {
    fn same(&self, other: &Truth) -> bool {
        (self.id, self.react, self.what) == (other.id, other.react, other.what)
    }

    fn hovered(&self) -> bool {
        self.over && !self.off
    }

    fn pressed(&self) -> bool {
        self.down && !self.off
    }
}

fn number(yes: bool) -> f32 {
    f32::from(u8::from(yes))
}

fn floats(at: Place) -> Area {
    at.map(|v| v as f32)
}

/// One part, on its way to what is true of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Lively {
    pub over: Spring,
    pub down: Spring,
    pub on: Spring,
    /// The fill of a row, which stays a moment.
    pub lit: Envelope,
    /// The light from where it was pressed.
    pub press: Option<(Track, (f32, f32))>,
    /// The light that runs once round a part just chosen.
    pub lap: Option<Track>,
    /// From the icon before to the one now.
    pub icon: Spring,
    /// It comes in with its page.
    pub enter: Option<Track>,
    /// Around the part under the pointer, where lights may be.
    halo: Spring,
    /// Makes that stronger after a press.
    glow: Envelope,
    /// The icon before.
    was: u16,
    truth: Truth,
    calm: Calm,
}

impl Lively {
    /// At rest: what is painted where nothing moves.
    pub fn still(truth: &Truth) -> Lively {
        let over = Spring::at(number(truth.hovered()));
        Lively {
            over,
            down: Spring::at(number(truth.pressed())),
            on: Spring::at(number(truth.on)),
            lit: Envelope::at(truth.hovered()),
            press: None,
            lap: None,
            icon: Spring::at(1.0),
            enter: None,
            halo: Spring::at(0.0),
            glow: Envelope::at(false),
            was: truth.icon,
            truth: *truth,
            calm: Calm::Still,
        }
    }

    fn aim(&mut self, truth: &Truth, allowed: Allowed) {
        let was = std::mem::replace(&mut self.truth, *truth);
        self.calm = allowed.calm;
        self.over.goal = number(truth.hovered());
        self.down.goal = number(truth.pressed());
        self.on.goal = number(truth.on);
        self.halo.goal = number(truth.hovered() && allowed.halo && truth.react != React::Switch);
        if !allowed.halo {
            self.halo.snap();
        }
        self.lit.turn(truth.hovered());
        self.change_icon(was.icon, truth.icon);
        if truth.pressed() && !was.pressed() && truth.react.lights() {
            let [x, y, w, h] = floats(truth.at);
            let from = truth.press.unwrap_or((x + w / 2.0, y + h / 2.0));
            self.press = Some((Track::new(PRESS_LONG, 0.0), from));
            self.glow.turn(true);
        }
        if truth.on && !was.on && truth.react.flows() {
            self.lap = Some(Track::new(LAP, 0.0));
        }
        if !truth.on {
            self.lap = None;
        }
        // Its light belongs to that place, and to a part that can be used.
        if truth.off || truth.at != was.at || !allowed.lights {
            self.darken();
        }
        if !allowed.lights {
            (self.lap, self.enter) = (None, None);
        }
    }

    /// The one that is seen best stays where it is and becomes the old one.
    fn change_icon(&mut self, was: u16, now: u16) {
        if was == now {
            return;
        }
        if now == self.was || self.icon.x >= 0.5 {
            self.was = was;
            self.icon.x = 1.0 - self.icon.x;
            self.icon.v = -self.icon.v;
        }
    }

    /// Enter pressed it: a short dip, and light from its middle.
    fn tap(&mut self) {
        if self.truth.off || !self.truth.react.lights() {
            return;
        }
        let [x, y, w, h] = floats(self.truth.at);
        self.press = Some((Track::new(PRESS_LONG, 0.0), (x + w / 2.0, y + h / 2.0)));
        self.glow.turn(true);
        self.down.v = TAP;
    }

    fn darken(&mut self) {
        self.press = None;
        self.glow = Envelope::at(false);
    }

    /// True while it moves.
    fn step(&mut self, dt: f32) -> bool {
        match self.calm {
            Calm::Full => self.spring(dt),
            Calm::Fades => {
                for s in [&mut self.over, &mut self.down, &mut self.on, &mut self.icon] {
                    s.fade(dt);
                }
                self.lit.step(ROW_FADE, dt);
            }
            Calm::Still => self.settle(),
        }
        if let Some((t, _)) = &mut self.press {
            t.step(dt);
        }
        self.press = self.press.filter(|(t, _)| !t.ended());
        let runs = [run(&mut self.lap, dt), run(&mut self.enter, dt), self.press.is_some()];
        runs.contains(&true) || !self.rests()
    }

    fn spring(&mut self, dt: f32) {
        self.over.step(HOVER, dt, false);
        self.halo.step(HOVER, dt, false);
        let feel = if self.truth.pressed() { PRESS } else { RELEASE };
        self.down.step(feel, dt, false);
        self.on.step(SLIDE, dt, false);
        self.icon.step(ICON, dt, false);
        self.lit.step(ROW, dt);
        // It comes and goes by itself, however short the press was.
        if self.glow.step(PRESS_GLOW, dt) >= 1.0 {
            self.glow.turn(false);
        }
    }

    fn rests(&self) -> bool {
        let springs = [self.over, self.down, self.on, self.icon, self.halo];
        springs.iter().all(|s| s.rests(false)) && self.lit.rests() && self.glow.rests()
    }

    fn settle(&mut self) {
        for s in [&mut self.over, &mut self.down, &mut self.on, &mut self.icon] {
            s.snap();
        }
        self.halo.snap();
        self.lit.snap();
        self.darken();
        (self.lap, self.enter) = (None, None);
    }

    fn moves(&self) -> bool {
        self.calm == Calm::Full
    }

    // For the painter.

    /// It has the keyboard. The ring is there at once.
    pub fn focus(&self) -> bool {
        self.truth.focus
    }

    /// How much of `over` is in its fill, and of `text` in its muted words.
    pub fn bright(&self) -> f32 {
        match self.truth.react.trails() {
            true => self.lit.value(),
            false => self.over.x.clamp(0.0, 1.0),
        }
    }

    /// How much of `down` is in its fill, after that.
    pub fn pressed(&self) -> f32 {
        self.down.x.clamp(0.0, 1.0)
    }

    /// How much of `text` is in its muted words: the light of a press would
    /// make them hard to read.
    pub fn words(&self) -> f32 {
        let ring = self.ring().map_or(0.0, |ring| ring.strength);
        self.bright().max(self.pressed()).max(ring)
    }

    /// How much of the light of a press is in its body. One that is chosen has
    /// a ground of its own, and only its rim lights.
    pub fn body(&self) -> f32 {
        1.0 - self.chosen()
    }

    /// How much of what a chosen one wears it wears.
    pub fn chosen(&self) -> f32 {
        self.on.x.clamp(0.0, 1.0)
    }

    /// Its quiet line is so many times as strong. Where all is still it stays
    /// as it is: such a page looks as it does without a store.
    pub fn line(&self) -> f32 {
        if self.calm == Calm::Still {
            1.0
        } else {
            1.0 + 1.2 * self.bright()
        }
    }

    /// The three strokes of [`GLOW`] times this.
    pub fn glow(&self) -> f32 {
        self.halo.x.clamp(0.0, 1.0) * (1.0 + 1.2 * self.glow.value())
    }

    /// Its size around its middle, across and down.
    pub fn squash(&self) -> (f32, f32) {
        if !self.moves() || self.truth.react == React::Switch {
            return (1.0, 1.0);
        }
        let over = if self.truth.react.grows() { self.over.x } else { 0.0 };
        squash(self.truth.at, over, self.down.x)
    }

    pub fn ring(&self) -> Option<Ring> {
        self.press.map(|(t, from)| Ring::new(self.truth.at, from, t.since))
    }

    /// The knob of a switch.
    pub fn knob(&self) -> Knob {
        let (k, v) = self.place_of_on();
        let down = if self.moves() { self.down.x } else { 0.0 };
        Knob {
            // Its colours may fade where it does not travel.
            on: self.chosen(),
            ..Knob::new(self.truth.at, k, v, down)
        }
    }

    /// The radius of the dot in the round mark of a row.
    pub fn dot(&self) -> f32 {
        3.0 * self.place_of_on().0.max(0.0)
    }

    /// Where it may not travel, it is there at once.
    fn place_of_on(&self) -> (f32, f32) {
        if self.moves() {
            (self.on.x, self.on.v)
        } else {
            (self.on.goal, 0.0)
        }
    }

    /// While its icon changes: the code of the one before, how that one is
    /// painted, and how the new one.
    pub fn swap(&self) -> Option<(u16, Pose, Pose)> {
        if self.icon.rests(false) {
            return None;
        }
        let [mut old, mut new] = swap(self.icon.x);
        if !self.moves() {
            (old.scale, old.turn, new.scale, new.turn) = (1.0, 0.0, 1.0, 0.0);
        }
        Some((self.was, old, new))
    }

    /// How far the two ends of the border of a chosen part have gone round its
    /// middle, of one turn.
    pub fn turned(&self) -> f32 {
        self.lap.map_or(0.0, |lap| lap.out())
    }

    /// How much of the tick of a chosen part is drawn, of 1.
    pub fn tick(&self) -> f32 {
        self.lap.map_or(1.0, |lap| tick(lap.since))
    }
}

/// How long the light round a chosen part and the drawing of a tick last.
pub const LAP: f32 = 2.0;
pub const TICK: f32 = 0.22;

/// The line of a tick in a box of 1: so much of it, by length. It goes from the
/// left to the right.
pub fn tick_line(part: f32) -> Vec<(f32, f32)> {
    const ALL: [(f32, f32); 3] = [(0.12, 0.54), (0.38, 0.80), (0.90, 0.24)];
    let long = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
    let whole = long(ALL[0], ALL[1]) + long(ALL[1], ALL[2]);
    let (mut left, mut line) = (whole * part.clamp(0.0, 1.0), vec![ALL[0]]);
    for ends in ALL.windows(2) {
        let (a, b) = (ends[0], ends[1]);
        let u = (left / long(a, b)).min(1.0);
        if u <= 0.0 {
            break;
        }
        line.push((a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u));
        left -= long(a, b);
    }
    line
}

/// How much of a tick is drawn, so long after it began.
pub fn tick(since: f32) -> f32 {
    out((since / TICK).clamp(0.0, 1.0))
}

// The sums of the painter.

/// The glow around a part: how far outside it, how wide, and how strong.
pub const GLOW: [(f32, f32, f32); 3] = [(2.0, 4.0, 0.22), (5.0, 6.0, 0.10), (9.0, 8.0, 0.04)];

/// `[r, g, b, alpha]`, each to 1, mixed as light and not as numbers: a clear
/// one lends no colour.
pub fn mix(from: [f32; 4], to: [f32; 4], t: f32) -> [f32; 4] {
    let (a, b) = (from[3] * (1.0 - t), to[3] * t);
    let alpha = a + b;
    if alpha <= 0.0 {
        return [to[0], to[1], to[2], 0.0];
    }
    let [r, g, blue] = [0, 1, 2].map(|n| (from[n] * a + to[n] * b) / alpha);
    [r, g, blue, alpha]
}

/// A part is at most so much larger than its place, on each side.
pub const ROOM: f32 = 2.0;

fn squash([_, _, w, h]: Place, over: f32, down: f32) -> (f32, f32) {
    let (over, down) = (over.clamp(0.0, 1.0), down.min(1.0));
    let size = |by: f32, long: i32| {
        let most = 1.0 + 2.0 * ROOM / long.max(1) as f32;
        (1.0 + 0.02 * over - by * down).min(most)
    };
    (size(0.045, w), size(0.025, h))
}

/// So fast a part goes down when Enter presses it: about half of the way.
const TAP: f32 = 25.0;

/// How long the light of a press lasts, and from when on it fades.
const PRESS_LONG: f32 = 0.52;
const PRESS_FADES: f32 = 0.22;
/// Before its front there is nothing, after so many units.
const SOFT: f32 = 3.0;

/// The light of a press, at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub from: (f32, f32),
    /// How far its front is, and how wide the light behind it.
    pub front: f32,
    pub band: f32,
    /// Of its peak ([`peaks`]).
    pub strength: f32,
}

impl Ring {
    pub fn new(at: Place, from: (f32, f32), t: f32) -> Ring {
        let front = (farthest(at, from) + 8.0) * (1.0 - (-t / 0.11).exp());
        Ring {
            from,
            front,
            band: (0.45 * front).max(18.0),
            strength: 1.0 - soft(t - PRESS_FADES, PRESS_LONG - PRESS_FADES),
        }
    }

    /// The radius of its brush.
    pub fn reach(&self) -> f32 {
        self.front + SOFT
    }

    /// Where the stops of the brush are, of its radius, and how strong the
    /// colour is there: nothing, violet, blue, the crest, nothing.
    pub fn stops(&self) -> [(f32, f32); 5] {
        let behind = |part: f32| ((self.front - part * self.band) / self.reach()).max(0.0);
        let a = self.strength;
        [
            (behind(1.0), 0.0),
            (behind(0.6), 0.5 * a),
            (behind(0.3), 0.7 * a),
            (behind(0.0), a),
            (1.0, 0.0),
        ]
    }
}

/// How strong the light of a press is at most: in the body of the part, and on
/// its rim. `main`: the one main button, whose body in the light look is ink.
pub fn peaks(main: bool, light_look: bool) -> (f32, f32) {
    match (main, light_look) {
        (false, false) => (0.12, 0.60),
        (false, true) => (0.18, 0.50),
        (true, false) => (0.22, 0.60),
        (true, true) => (0.08, 0.50),
    }
}

/// From there to the farthest corner.
fn farthest(at: Place, (px, py): (f32, f32)) -> f32 {
    let [x, y, w, h] = floats(at);
    let across = (x - px).abs().max((x + w - px).abs());
    let down = (y - py).abs().max((y + h - py).abs());
    across.hypot(down)
}

/// From there to the nearest point; 0 inside.
fn nearest(at: Place, (px, py): (f32, f32)) -> f32 {
    let [x, y, w, h] = floats(at);
    let across = (x - px).max(px - x - w).max(0.0);
    let down = (y - py).max(py - y - h).max(0.0);
    across.hypot(down)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knob {
    pub left: f32,
    pub width: f32,
    /// How much of the colours of "on" the track and the knob have.
    pub on: f32,
}

impl Knob {
    /// `k` of the way, at `v` ways a second. What makes it longer makes it so
    /// towards the middle: it never leaves its track.
    pub fn new([x, _, w, _]: Place, k: f32, v: f32, down: f32) -> Knob {
        let width = 18.0 + 4.0 * down.clamp(0.0, 1.0) + (0.9 * v.abs()).min(4.0);
        Knob {
            left: x as f32 + 3.0 + (w as f32 - 6.0 - width) * k,
            width,
            on: k.clamp(0.0, 1.0),
        }
    }
}

/// How an icon is painted while it changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub scale: f32,
    /// In degrees, as the clock goes.
    pub turn: f32,
    pub alpha: f32,
}

/// The old one and the new one, `s` of the way.
pub fn swap(s: f32) -> [Pose; 2] {
    let old = Pose {
        scale: 1.0 - 0.4 * s,
        turn: 30.0 * s,
        alpha: (1.0 - s).clamp(0.0, 1.0),
    };
    let new = Pose {
        scale: 0.6 + 0.4 * s,
        turn: 30.0 * (s - 1.0),
        alpha: s.clamp(0.0, 1.0),
    };
    [old, new]
}

/// Where the middle of a part is across a window so wide, of 1.
pub fn across([x, _, w, _]: Place, wide: i32) -> f32 {
    (x as f32 + w as f32 / 2.0) / wide.max(1) as f32
}

/// The colour by place: how much blue, violet and magenta there is at `x`,
/// of 1.
pub fn hue(x: f32) -> [f32; 3] {
    let x = 2.0 * x.clamp(0.0, 1.0);
    [(1.0 - x).max(0.0), 1.0 - (1.0 - x).abs(), (x - 1.0).max(0.0)]
}

/// The light at the pointer, at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub at: (f32, f32),
    pub strength: f32,
    /// 1 at 1800 units a second and above.
    pub speed: f32,
}

/// The stops of its two brushes: where, of the radius, and how strong.
pub const WASH: [(f32, f32); 3] = [(0.0, 1.0), (0.45, 0.4), (1.0, 0.0)];
pub const EDGE: [(f32, f32); 3] = [(0.0, 1.0), (0.5, 0.3), (1.0, 0.0)];
/// How strong the light on edges is at most, in the dark and the light look.
pub const EDGE_PEAK: [f32; 2] = [0.70, 0.55];

impl Light {
    /// The radius of the wash under everything.
    pub fn wash(&self) -> f32 {
        180.0 + 60.0 * self.speed
    }

    /// The radius of the light on edges.
    pub fn edge(&self) -> f32 {
        140.0 + 40.0 * self.speed
    }

    /// Does it light the edge of this one?
    pub fn reaches(&self, at: Place) -> bool {
        nearest(at, self.at) < self.edge()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Pointer {
    x: Spring,
    y: Spring,
    lit: Envelope,
}

impl Pointer {
    /// Where it may not be it is out at once, and does not hear where the
    /// pointer goes: in a task the agent moves that.
    fn aim(&mut self, at: Option<(f32, f32)>, allowed: bool) {
        if !allowed {
            return self.put_out();
        }
        let at = at.filter(|(x, y)| x.is_finite() && y.is_finite());
        if let Some((x, y)) = at {
            (self.x.goal, self.y.goal) = (x, y);
        }
        // A light that is not there yet begins where the pointer is.
        if self.lit.value() <= 0.0 {
            self.x.snap();
            self.y.snap();
        }
        self.lit.turn(at.is_some());
    }

    fn step(&mut self, dt: f32) -> bool {
        self.x.step(FOLLOW, dt, true);
        self.y.step(FOLLOW, dt, true);
        let dark = self.lit.step(LIGHT, dt) <= 0.0;
        let there = self.x.rests(true) && self.y.rests(true);
        !(self.lit.rests() && (dark || there))
    }

    fn put_out(&mut self) {
        self.x.snap();
        self.y.snap();
        self.lit = Envelope::at(false);
    }

    fn light(&self) -> Option<Light> {
        (self.lit.value() > 0.0).then(|| Light {
            at: (self.x.x, self.y.x),
            strength: self.lit.value(),
            speed: (self.x.v.hypot(self.y.v) / 1800.0).min(1.0),
        })
    }
}

/// The two ends of a plate, in one direction.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ends {
    low: Spring,
    high: Spring,
    /// It goes to where the numbers are larger, so the high end leads.
    up: bool,
}

impl Ends {
    fn at(from: i32, long: i32) -> Ends {
        Ends {
            low: Spring::at(from as f32),
            high: Spring::at((from + long) as f32),
            up: false,
        }
    }

    fn aim(&mut self, from: i32, long: i32) {
        (self.low.goal, self.high.goal) = (from as f32, (from + long) as f32);
        self.up = self.low.goal + self.high.goal > self.low.x + self.high.x;
    }

    fn step(&mut self, dt: f32) -> bool {
        let (low, high) = if self.up { (TRAIL, SLIDE) } else { (SLIDE, TRAIL) };
        self.low.step(low, dt, true);
        self.high.step(high, dt, true);
        !(self.low.rests(true) && self.high.rests(true))
    }

    fn snap(&mut self) {
        self.low.snap();
        self.high.snap();
    }
}

/// What lies under the chosen one of a group. It is painted before the group.
#[derive(Debug, Clone, PartialEq)]
pub struct Plate {
    group: i32,
    /// The chosen one, what it stands for, and its place.
    chosen: (i32, u32),
    to: Place,
    x: Ends,
    y: Ends,
    /// Around the whole group: left, top, right, bottom. It never leaves that.
    bar: Area,
    /// Where it may not travel: it goes here while it comes there.
    left: Option<(Place, Track)>,
}

impl Plate {
    fn new(group: i32, truth: &Truth, bar: Area) -> Plate {
        let [x, y, w, h] = truth.at;
        Plate {
            group,
            chosen: (truth.id, truth.what),
            to: truth.at,
            x: Ends::at(x, w),
            y: Ends::at(y, h),
            bar,
            left: None,
        }
    }

    /// `before`: where the one it was under is now.
    fn aim(&mut self, truth: &Truth, before: Option<Place>, bar: Area, calm: Calm) {
        self.bar = bar;
        // The group itself has moved: it moves with it, at once.
        if before != Some(self.to) {
            let at = before.unwrap_or(truth.at);
            *self = Plate::new(self.group, &Truth { at, ..*truth }, bar);
        } else if self.chosen == (truth.id, truth.what) {
            return;
        }
        if self.to != truth.at {
            self.left = (calm == Calm::Fades).then(|| (self.to, Track::new(FADE, 0.0)));
            let [x, y, w, h] = truth.at;
            self.x.aim(x, w);
            self.y.aim(y, h);
        }
        (self.chosen, self.to) = ((truth.id, truth.what), truth.at);
    }

    fn step(&mut self, dt: f32, calm: Calm) -> bool {
        if calm != Calm::Full {
            self.x.snap();
            self.y.snap();
        }
        if let Some((_, fade)) = &mut self.left {
            fade.step(dt);
        }
        self.left = self.left.filter(|(_, fade)| !fade.ended());
        let moves = [self.x.step(dt), self.y.step(dt), self.left.is_some()];
        moves.contains(&true)
    }

    fn settle(&mut self) {
        self.x.snap();
        self.y.snap();
        self.left = None;
    }

    /// Where it is, and how much of it is seen.
    pub fn now(&self) -> (Area, f32) {
        let [left, top, right, bottom] = self.bar;
        let (l, r) = (self.x.low.x.max(left), self.x.high.x.min(right));
        let (t, b) = (self.y.low.x.max(top), self.y.high.x.min(bottom));
        let seen = self.left.map_or(1.0, |(_, fade)| fade.linear());
        ([l, t, (r - l).max(0.0), (b - t).max(0.0)], seen)
    }

    /// Where it may not travel: the one that goes, and how much of that is
    /// still seen.
    pub fn leaving(&self) -> Option<(Area, f32)> {
        self.left.map(|(at, fade)| (floats(at), 1.0 - fade.linear()))
    }

    /// The bar near its left end, 3 by 16 at rest, as long as the plate lets it.
    pub fn mark(&self) -> Area {
        let ([x, y, _, h], _) = self.now();
        let long = (h - (self.to[3] as f32 - 16.0)).clamp(3.0, h.max(3.0));
        [x + 5.0, y + (h - long) / 2.0, 3.0, long]
    }
}

/// A part of a page that comes in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Newcomer {
    pub id: i32,
    pub at: Place,
    /// It is there in full from the first frame.
    pub steady: bool,
}

/// How long a part takes to come, how much later the next group begins, and
/// how many groups there are at most.
const ENTER: f32 = 0.14;
const NEXT: f32 = 0.024;
const GROUPS: usize = 6;
/// Tops so far apart are two groups.
const GAP: i32 = 16;

/// When each of them begins: from top to bottom, in groups.
fn waits(parts: &[Newcomer]) -> Vec<f32> {
    let mut tops: Vec<i32> = parts.iter().map(|p| p.at[1]).collect();
    tops.sort_unstable();
    // The first top of each group but the first.
    let cuts: Vec<i32> = tops.windows(2).filter(|t| t[1] - t[0] >= GAP).map(|t| t[1]).collect();
    let group = |p: &Newcomer| cuts.iter().filter(|cut| p.at[1] >= **cut).count().min(GROUPS - 1);
    parts.iter().map(|p| NEXT * group(p) as f32).collect()
}

/// How a part looks that comes in: how much of it is seen, and how many units
/// it is below its place. `used`: it can be clicked, and hardly leaves it.
pub fn arrives(enter: &Track, used: bool) -> (f32, f32) {
    let u = enter.out();
    (u, (1.0 - u) * if used { 4.0 } else { 12.0 })
}

/// What may be, by [`Calm`] and [`Flags`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Allowed {
    calm: Calm,
    /// Lights that answer: a press, a choice, a page that comes in.
    lights: bool,
    /// Lights of the pointer: those around it, and around what is under it.
    halo: bool,
}

impl Allowed {
    fn new(flags: Flags, calm: Calm) -> Allowed {
        let calm = if flags.question || flags.microphone {
            Calm::Still
        } else {
            calm
        };
        let lights = calm == Calm::Full && flags.moving_light;
        Allowed {
            calm,
            lights,
            halo: lights && !flags.task,
        }
    }
}

/// Everything that moves in one window.
#[derive(Debug, Clone, PartialEq)]
pub struct Store {
    parts: Vec<(i32, Lively)>,
    plates: Vec<Plate>,
    pointer: Pointer,
    /// Parts without an id that come in with their page, by their place.
    enters: Vec<(Place, Option<Track>)>,
    allowed: Allowed,
    /// The last step moved something, so the clock runs.
    awake: bool,
}

impl Default for Store {
    fn default() -> Store {
        Store {
            parts: Vec::new(),
            plates: Vec::new(),
            pointer: Pointer {
                x: Spring::at(0.0),
                y: Spring::at(0.0),
                lit: Envelope::at(false),
            },
            enters: Vec::new(),
            allowed: Allowed::default(),
            awake: false,
        }
    }
}

impl Store {
    /// What is true now. `truths`: every part of the page; `pointer`: where it
    /// is, or None when it is not over this window. A new part is at rest, one
    /// that is gone is dropped.
    pub fn aim(&mut self, truths: &[Truth], pointer: Option<(f32, f32)>, flags: Flags, calm: Calm) {
        self.allowed = Allowed::new(flags, calm);
        self.aim_parts(truths);
        self.aim_plates(truths);
        self.pointer.aim(pointer, self.allowed.halo);
        if !self.allowed.lights {
            self.enters.clear();
        }
        if self.allowed.calm == Calm::Still {
            self.settle();
        }
    }

    /// Enter pressed this part. Whether that may show, `aim` says after it.
    pub fn tap(&mut self, id: i32) {
        if let Some((_, part)) = self.parts.iter_mut().find(|(of, _)| *of == id) {
            part.tap();
            self.awake = true;
        }
    }

    fn aim_parts(&mut self, truths: &[Truth]) {
        let known = |t: &&Truth| t.id != PLAIN && t.react != React::Nothing;
        let before = self.parts.len();
        self.parts
            .retain(|(_, part)| truths.iter().filter(known).any(|t| t.same(&part.truth)));
        let mut other = self.parts.len() < before;
        for truth in truths.iter().filter(known) {
            match self.parts.iter_mut().find(|(id, _)| *id == truth.id) {
                Some((_, part)) => part.aim(truth, self.allowed),
                None => {
                    let mut part = Lively::still(truth);
                    part.aim(truth, self.allowed);
                    part.settle();
                    self.parts.push((truth.id, part));
                    other = true;
                }
            }
        }
        // Another page: nothing of it may still come in as the last one did.
        if other {
            self.enters.clear();
            for (_, part) in &mut self.parts {
                part.enter = None;
            }
        }
    }

    fn aim_plates(&mut self, truths: &[Truth]) {
        let chosen = |group: i32| truths.iter().find(move |t| t.on && t.react.group() == Some(group));
        self.plates.retain(|p| chosen(p.group).is_some());
        for (n, truth) in truths.iter().enumerate() {
            let Some(group) = truth.react.group() else { continue };
            // Once for each group.
            if truths[..n].iter().any(|t| t.react.group() == Some(group)) {
                continue;
            }
            let Some(truth) = chosen(group) else { continue };
            let members = || truths.iter().filter(|t| t.react.group() == Some(group));
            let bar = around(members().map(|t| t.at));
            match self.plates.iter_mut().find(|p| p.group == group) {
                Some(plate) => {
                    let before = members().find(|t| (t.id, t.what) == plate.chosen).map(|t| t.at);
                    plate.aim(truth, before, bar, self.allowed.calm);
                }
                None => self.plates.push(Plate::new(group, truth, bar)),
            }
        }
    }

    /// Moves everything on. True while something moves; the first step after
    /// a rest moves nothing, because `dt` is then as long as the rest was.
    pub fn step(&mut self, dt: f32) -> bool {
        let dt = if self.awake { dt } else { 0.0 };
        let mut moves = self.pointer.step(dt);
        for (_, part) in &mut self.parts {
            moves |= part.step(dt);
        }
        for plate in &mut self.plates {
            moves |= plate.step(dt, self.allowed.calm);
        }
        for (_, enter) in &mut self.enters {
            moves |= run(enter, dt);
        }
        self.enters.retain(|(_, enter)| enter.is_some());
        self.awake = moves;
        moves
    }

    /// None: a part that the store does not know; paint it as it is.
    pub fn of(&self, id: i32) -> Option<&Lively> {
        self.parts.iter().find(|(known, _)| *known == id).map(|(_, part)| part)
    }

    /// None: nobody in that group is chosen.
    pub fn plate(&self, group: i32) -> Option<&Plate> {
        self.plates.iter().find(|p| p.group == group)
    }

    /// The light at the pointer. None: there is none.
    pub fn light(&self) -> Option<Light> {
        self.pointer.light()
    }

    /// Another page has come, and [`Store::aim`] knows it already: its parts
    /// come in, from top to bottom. Those with an id say so in
    /// [`Lively::enter`], the others in [`Store::enters`].
    pub fn enter(&mut self, parts: &[Newcomer]) {
        self.enters.clear();
        if !self.allowed.lights {
            return;
        }
        for (part, wait) in parts.iter().zip(waits(parts)) {
            let track = (!part.steady).then(|| Track::new(ENTER, wait));
            match self.parts.iter_mut().find(|(id, _)| *id == part.id) {
                Some((_, lively)) => lively.enter = track,
                None if track.is_some() => self.enters.push((part.at, track)),
                None => {}
            }
        }
    }

    /// A part without an id that comes in. None: it is there. Never ask for a
    /// steady one: another may have the same place.
    pub fn enters(&self, at: Place) -> Option<Track> {
        self.enters
            .iter()
            .find(|(place, _)| *place == at)
            .and_then(|(_, enter)| *enter)
    }

    /// Everything is where it goes, at once, and every light is out: when a wave
    /// starts, and when the clock is taken away. As long as there is no clock,
    /// aim with [`Calm::Still`]: any other gives new goals, and a light that
    /// begins, which nothing would move on.
    pub fn settle(&mut self) {
        for (_, part) in &mut self.parts {
            part.settle();
            part.halo = Spring::at(0.0);
        }
        for plate in &mut self.plates {
            plate.settle();
        }
        self.pointer.put_out();
        self.enters.clear();
        self.awake = false;
    }
}

/// Left, top, right and bottom of all of them.
fn around(places: impl Iterator<Item = Place>) -> Area {
    let none = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    places.map(floats).fold(none, |[l, t, r, b], [x, y, w, h]| {
        [l.min(x), t.min(y), r.max(x + w), b.max(y + h)]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEELS: [(&str, Feel); 7] = [
        ("hover", HOVER),
        ("press", PRESS),
        ("release", RELEASE),
        ("slide", SLIDE),
        ("trail", TRAIL),
        ("follow", FOLLOW),
        ("icon", ICON),
    ];
    const SHAPES: [Shape3; 6] = [LIGHT, ROW, PRESS_GLOW, AURORA, AURORA_STOP, ROW_FADE];
    const FRAME: f32 = 0.016;
    const LIT: Flags = Flags {
        task: false,
        question: false,
        microphone: false,
        moving_light: true,
    };

    fn to_one() -> Spring {
        Spring {
            goal: 1.0,
            ..Spring::at(0.0)
        }
    }

    /// Every speed and damping that is allowed, and the ends of both.
    fn all_feels() -> impl Iterator<Item = Feel> {
        let speeds = (4..=60).step_by(4).map(|w| w as f32);
        speeds.flat_map(|w| {
            let some = (30..=100).step_by(5).map(|z| z as f32 / 100.0);
            some.chain([0.999, 0.999_999, 0.999_999_94]).map(move |z| Feel { w, z })
        })
    }

    fn button(id: i32) -> Truth {
        Truth {
            id,
            react: React::Button,
            at: [100, 40 * id, 200, 36],
            ..Truth::default()
        }
    }

    /// Three beside each other, in a group named after the first.
    fn segments(chosen: usize) -> Vec<Truth> {
        let places = [[12, 8, 100, 32], [112, 8, 60, 32], [172, 8, 140, 32]];
        let one = |(n, at)| Truth {
            id: 10 + n as i32,
            react: React::Member(10),
            at,
            on: n == chosen,
            ..Truth::default()
        };
        places.into_iter().enumerate().map(one).collect()
    }

    fn aim(store: &mut Store, truths: &[Truth]) {
        store.aim(truths, None, LIT, Calm::Full);
    }

    /// Until nothing moves. How long that took.
    fn rest(store: &mut Store) -> f32 {
        let mut frames = 0;
        while store.step(FRAME) {
            frames += 1;
            assert!(frames < 500, "it never rests: {store:?}");
        }
        frames as f32 * FRAME
    }

    fn sound(what: &impl std::fmt::Debug) -> bool {
        let text = format!("{what:?}");
        !text.contains("NaN") && !text.contains("inf")
    }

    // The spring.

    #[test]
    fn every_feel_reaches_its_goal_and_rests_soon() {
        for (name, feel) in FEELS {
            let (mut spring, mut t) = (to_one(), 0.0);
            while !spring.rests(false) {
                spring.step(feel, 0.005, false);
                t += 0.005;
                assert!(t < 10.0 / (feel.z * feel.w), "{name} after {t}: {spring:?}");
            }
            assert_eq!(spring, Spring::at(1.0), "{name}");
        }
    }

    #[test]
    fn a_feel_goes_too_far_once_and_as_much_as_its_damping_says() {
        for (name, feel) in FEELS {
            let ways = (0..4000).map(|n| to_one().after(feel, n as f32 / 4000.0).x);
            let most = ways.fold(0.0_f32, f32::max) - 1.0;
            let z = f64::from(feel.z);
            let known = match feel.z < 1.0 {
                true => (-std::f64::consts::PI * z / (1.0 - z * z).sqrt()).exp() as f32,
                false => 0.0,
            };
            assert!((most - known).abs() < 0.005, "{name}: {most} and not {known}");
        }
    }

    #[test]
    fn the_table_of_feels_is_what_the_plan_says() {
        // 63 % after so many milliseconds.
        let known = [
            (HOVER, 72.0),
            (PRESS, 86.0),
            (SLIDE, 67.0),
            (TRAIL, 107.0),
            (FOLLOW, 119.0),
        ];
        for (feel, ms) in known {
            let when = (0..500).find(|n| to_one().after(feel, *n as f32 / 1000.0).x >= 0.632);
            let when = when.unwrap() as f32;
            assert!((when - ms).abs() <= 4.0, "{feel:?}: {when} and not {ms}");
        }
        for (_, Feel { w, z }) in FEELS {
            assert!((4.0..=60.0).contains(&w) && (0.3..=1.0).contains(&z));
        }
    }

    #[test]
    fn a_new_goal_keeps_the_place_and_the_speed() {
        for (name, feel) in FEELS {
            let mut spring = to_one();
            spring.step(feel, 0.03, false);
            let (x, v) = (spring.x, spring.v);
            spring.goal = 0.0;
            for (_, other) in FEELS {
                let mut turned = spring;
                turned.step(other, 0.0, false);
                assert!((turned.x - x).abs() < 1e-4 && (turned.v - v).abs() < 1e-4, "{name}");
            }
        }
    }

    #[test]
    fn sixty_small_steps_are_one_large_one() {
        for feel in all_feels() {
            let once = to_one().after(feel, 0.96);
            let steps = (0..60).fold(to_one(), |s, _| s.after(feel, 0.016));
            assert!((once.x - steps.x).abs() < 1e-3, "{feel:?}: {once:?} {steps:?}");
            assert!((once.v - steps.v).abs() < 1e-3 * feel.w, "{feel:?}: {once:?} {steps:?}");
        }
        // With the rest at the end, too.
        for (name, feel) in FEELS {
            let mut spring = to_one();
            (0..60).for_each(|_| spring.step(feel, 0.016, false));
            assert!((spring.x - to_one().after(feel, 0.96).x).abs() < 1e-3, "{name}");
        }
    }

    #[test]
    fn a_long_gap_is_one_short_step() {
        for feel in all_feels() {
            let [mut gap, mut short] = [to_one(); 2];
            gap.step(feel, 10.0, false);
            short.step(feel, LONGEST, false);
            assert_eq!(gap, short);
            for odd in [f32::NAN, -1.0, 0.0] {
                let mut spring = gap;
                spring.step(feel, odd, false);
                assert!((spring.x - gap.x).abs() < 1e-4, "{feel:?} {odd}");
            }
        }
    }

    #[test]
    fn no_feel_ever_gives_something_that_is_no_number() {
        for feel in all_feels() {
            let mut spring = Spring {
                x: -3000.0,
                v: 90_000.0,
                goal: 4000.0,
            };
            for dt in [0.0, 1e-9, 0.001, 0.016, 0.05, f32::INFINITY].repeat(40) {
                spring.step(feel, dt, true);
                assert!(spring.x.is_finite() && spring.v.is_finite(), "{feel:?}: {spring:?}");
            }
            assert!(to_one().after(feel, 3600.0).x.is_finite(), "{feel:?}");
        }
    }

    // Lights that come and go.

    #[test]
    fn an_envelope_comes_stays_and_leaves() {
        for shape in SHAPES {
            let mut light = Envelope::at(false);
            assert!(light.rests());
            light.turn(true);
            assert!(!light.rests());
            let mut last = 0.0;
            for _ in 0..100 {
                let now = light.step(shape, 0.01);
                assert!(now >= last && now <= 1.0);
                last = now;
            }
            assert!(light.rests() && last == 1.0);
            light.turn(false);
            let mut t = 0.0;
            while !light.rests() {
                t += 0.01;
                let now = light.step(shape, 0.01);
                assert!(now <= last && now >= 0.0, "{shape:?}");
                assert!(t > shape.hold || now == 1.0, "{shape:?} at {t}");
                last = now;
            }
            assert!((t - shape.hold - shape.fall).abs() < 0.02, "{shape:?}: {t}");
        }
    }

    #[test]
    fn an_envelope_turned_round_does_not_jump() {
        for shape in SHAPES {
            for turns_after in 1..30 {
                let (mut light, mut last) = (Envelope::at(false), 0.0);
                for n in 0..200 {
                    if n % turns_after == 0 {
                        light.turn(n / turns_after % 2 == 0);
                        assert_eq!(light.value(), last);
                    }
                    let now = light.step(shape, 0.004);
                    // The steepest place of a soft step is 1.5 of its mean.
                    let most = 1.6 * 0.004 / shape.rise.min(shape.fall);
                    assert!((now - last).abs() <= most, "{shape:?} {turns_after} {n}");
                    last = now;
                }
            }
        }
    }

    #[test]
    fn a_track_waits_runs_and_ends() {
        let mut track = Track::new(0.2, 0.1);
        let mut seen = Vec::new();
        while !track.ended() {
            seen.push((track.linear(), track.out()));
            track.step(0.01);
        }
        assert_eq!(seen[9], (0.0, 0.0));
        assert!((29..=31).contains(&seen.len()));
        assert!(seen.windows(2).all(|s| s[1].0 >= s[0].0 && s[1].1 >= s[0].1));
        assert!(seen.iter().all(|(u, out)| out >= u));
        assert_eq!((track.linear(), track.out()), (1.0, 1.0));
    }

    // The store.

    #[test]
    fn a_new_part_is_at_rest_and_one_that_is_gone_is_dropped() {
        let mut store = Store::default();
        let hovered = Truth {
            over: true,
            down: true,
            on: true,
            icon: 7,
            ..button(1)
        };
        let plain = Truth { id: PLAIN, ..button(2) };
        let field = Truth {
            react: React::Nothing,
            ..button(3)
        };
        aim(&mut store, &[hovered, plain, field]);
        assert!(!store.step(FRAME), "a page that opens is no storm");
        let part = store.of(1).unwrap();
        assert_eq!((part.over.x, part.down.x, part.on.x, part.icon.x), (1.0, 1.0, 1.0, 1.0));
        assert_eq!((part.press, part.lap, part.enter), (None, None, None));
        assert!(part.swap().is_none() && part.ring().is_none());
        for id in [PLAIN, 3, 99] {
            assert!(store.of(id).is_none(), "{id}");
        }
        aim(&mut store, &[button(5)]);
        assert!(store.of(1).is_none() && store.of(5).is_some());
        // Another part with the same id is another part.
        let row = Truth {
            react: React::Row,
            over: true,
            ..button(5)
        };
        aim(&mut store, &[row]);
        assert!(!store.step(FRAME));
        assert_eq!(store.of(5).unwrap().bright(), 1.0);
    }

    /// All that a painter asks of a part.
    fn picture(part: &Lively) -> String {
        let fills = [part.bright(), part.pressed(), part.chosen(), part.line(), part.glow()];
        let light = (part.ring(), part.turned(), part.tick(), part.enter);
        let shape = (part.squash(), part.knob(), part.dot(), part.swap());
        format!("{:?}", (part.focus(), fills, light, shape))
    }

    #[test]
    fn where_all_is_still_a_part_looks_as_it_does_without_a_store() {
        for react in [React::Button, React::Pick, React::Row, React::Model, React::Member(1)] {
            let touched = Truth {
                react,
                over: true,
                down: true,
                ..button(1)
            };
            let mut store = Store::default();
            store.aim(&[Truth { react, ..button(1) }], None, LIT, Calm::Still);
            store.aim(&[touched], Some((120.0, 50.0)), LIT, Calm::Still);
            let part = store.of(1).unwrap();
            assert_eq!(picture(part), picture(&Lively::still(&touched)));
            assert_eq!((part.bright(), part.pressed(), part.line()), (1.0, 1.0, 1.0));
            assert_eq!((part.squash(), part.glow(), part.ring()), ((1.0, 1.0), 0.0, None));
            store.aim(&[touched], None, LIT, Calm::Full);
            assert_eq!(store.of(1).unwrap().line(), 2.2);
        }
    }

    #[test]
    fn each_part_moves_with_the_feel_of_the_plan() {
        let mut store = Store::default();
        let row = Truth { icon: 1, ..button(1) };
        aim(&mut store, &[row]);
        let touched = Truth {
            over: true,
            down: true,
            on: true,
            icon: 2,
            ..row
        };
        let mut truths = vec![touched];
        store.aim(&truths, Some((0.0, 0.0)), LIT, Calm::Full);
        assert!(store.step(FRAME) && store.step(FRAME));
        let part = store.of(1).unwrap();
        assert_eq!(part.over, to_one().after(HOVER, FRAME));
        assert_eq!(part.halo, to_one().after(HOVER, FRAME));
        assert_eq!(part.down, to_one().after(PRESS, FRAME));
        assert_eq!(part.on, to_one().after(SLIDE, FRAME));
        assert_eq!(part.icon, to_one().after(ICON, FRAME));
        assert_eq!(part.lit.value(), soft(FRAME, ROW.rise));
        assert_eq!(part.glow.value(), soft(FRAME, PRESS_GLOW.rise));
        assert_eq!(store.light().unwrap().strength, soft(FRAME, LIGHT.rise));
        rest(&mut store);

        // Up again, the pointer goes on, and a plate goes to the right.
        truths[0].down = false;
        truths.extend(segments(0));
        store.aim(&truths, Some((0.0, 0.0)), LIT, Calm::Full);
        rest(&mut store);
        truths[0].down = true;
        store.aim(&truths, Some((0.0, 0.0)), LIT, Calm::Full);
        rest(&mut store);
        truths[0].down = false;
        (truths[1].on, truths[3].on) = (false, true);
        store.aim(&truths, Some((100.0, 0.0)), LIT, Calm::Full);
        assert!(store.step(FRAME) && store.step(FRAME));
        let from = |x, goal| Spring { goal, ..Spring::at(x) };
        assert_eq!(store.of(1).unwrap().down, from(1.0, 0.0).after(RELEASE, FRAME));
        assert_eq!(store.pointer.x, from(0.0, 100.0).after(FOLLOW, FRAME));
        let plate = store.plate(10).unwrap();
        assert_eq!(plate.x.low, from(12.0, 172.0).after(TRAIL, FRAME));
        assert_eq!(plate.x.high, from(112.0, 312.0).after(SLIDE, FRAME));
    }

    #[test]
    fn each_kind_of_part_does_what_the_plan_says_and_nothing_else() {
        // It grows, stays lit, gets a lap, and answers a press with light.
        let known = [
            (React::Button, [true, false, false, true]),
            (React::Pick, [true, false, true, true]),
            (React::Row, [false, true, false, true]),
            (React::Model, [false, true, true, true]),
            (React::Member(1), [false, true, false, true]),
            (React::Switch, [false, false, false, false]),
        ];
        for (react, does) in known {
            let part = Truth { react, ..button(1) };
            let mut store = Store::default();
            aim(&mut store, &[part]);
            aim(&mut store, &[over(part)]);
            rest(&mut store);
            let grows = store.of(1).unwrap().squash().0 > 1.0;
            aim(&mut store, &[part]);
            // The trail holds for 0.08 s; a spring has left long before.
            (0..4).for_each(|_| assert!(store.step(FRAME)));
            let stays = store.of(1).unwrap().bright() == 1.0;
            let chosen = Truth {
                on: true,
                down: true,
                ..part
            };
            aim(&mut store, &[chosen]);
            let part = store.of(1).unwrap();
            let did = [grows, stays, part.lap.is_some(), part.ring().is_some()];
            assert_eq!(did, does, "{react:?}");
        }
    }

    #[test]
    fn a_settled_store_says_so_and_is_what_the_parts_are() {
        let mut store = Store::default();
        let mut truths = segments(0);
        truths.extend([button(1), button(2)]);
        aim(&mut store, &truths);
        truths[1].on = true;
        truths[0].on = false;
        truths[3].over = true;
        truths[3].down = true;
        store.aim(&truths, Some((150.0, 50.0)), LIT, Calm::Full);
        assert!(store.step(FRAME) && store.step(FRAME));
        store.settle();
        assert!(!store.step(FRAME) && !store.step(FRAME));
        for truth in &truths {
            let (part, still) = (store.of(truth.id).unwrap(), Lively::still(truth));
            assert_eq!((part.over, part.down, part.on), (still.over, still.down, still.on));
            assert_eq!((part.ring(), part.tick(), part.turned()), (None, 1.0, 0.0));
            // Point for point, but for the one under the pointer: that is
            // larger only where things may move.
            assert_eq!(picture(part) == picture(&still), !truth.over, "{truth:?}");
        }
        assert_eq!(store.plate(10).unwrap().now(), (floats(truths[1].at), 1.0));
        // By itself it gets to the same, but for the light that ran.
        let mut slow = Store::default();
        aim(&mut slow, &segments(0));
        aim(&mut slow, &segments(1));
        assert!(rest(&mut slow) < 1.0);
        assert_eq!(slow.plate(10).unwrap().now(), store.plate(10).unwrap().now());
        for truth in segments(1) {
            assert_eq!(slow.of(truth.id).unwrap().on, store.of(truth.id).unwrap().on);
        }
    }

    #[test]
    fn where_all_is_still_every_aim_is_there_at_once() {
        let question = Flags { question: true, ..LIT };
        let microphone = Flags {
            microphone: true,
            ..LIT
        };
        let cases = [(LIT, Calm::Still), (question, Calm::Full), (microphone, Calm::Fades)];
        for (flags, calm) in cases {
            let mut store = Store::default();
            let mut truths = segments(0);
            truths.push(button(1));
            // Something moves, and a light runs, when it comes.
            aim(&mut store, &truths);
            truths[3].down = true;
            store.aim(&truths, Some((9.0, 9.0)), LIT, Calm::Full);
            (0..5).for_each(|_| assert!(store.step(FRAME)));
            assert!(store.light().is_some() && store.of(1).unwrap().ring().is_some());

            truths[3].down = false;
            truths[3].over = true;
            (truths[0].on, truths[2].on) = (false, true);
            store.aim(&truths, Some((300.0, 9.0)), flags, calm);
            let part = store.of(1).unwrap();
            assert_eq!((part.over.x, part.down.x, part.glow()), (1.0, 0.0, 0.0));
            assert_eq!((part.squash(), part.ring()), ((1.0, 1.0), None));
            assert_eq!(store.plate(10).unwrap().now(), (floats(truths[2].at), 1.0));
            assert_eq!(store.light(), None);
            assert!(!store.step(FRAME));
        }
    }

    #[test]
    fn where_only_fills_fade_they_take_eighty_milliseconds_and_nothing_else_moves() {
        let mut store = Store::default();
        let row = |over, on| Truth {
            react: React::Model,
            icon: if on { 2 } else { 1 },
            over,
            on,
            ..button(2)
        };
        let switch = |on| Truth {
            react: React::Switch,
            on,
            ..button(3)
        };
        let quiet = |s: &mut Store, truths: &[Truth]| s.aim(truths, Some((120.0, 50.0)), LIT, Calm::Fades);
        let page = |on: bool| {
            let mut truths = segments(if on { 2 } else { 0 });
            let button = Truth {
                over: on,
                down: on,
                ..button(1)
            };
            truths.extend([button, row(on, on), switch(on)]);
            truths
        };
        quiet(&mut store, &page(false));
        assert!(!store.step(FRAME));
        for on in [true, false] {
            quiet(&mut store, &page(on));
            assert!(store.step(9.0));
            let (mut t, mut last) = (0.0, 0.0);
            loop {
                let moves = store.step(0.01);
                t += 0.01;
                let [one, two, three] = [1, 2, 3].map(|id| store.of(id).unwrap());
                let way = |x: f32| if on { x } else { 1.0 - x };
                let fills = [one.bright(), one.pressed(), two.chosen(), three.knob().on];
                assert_eq!(three.knob().on, two.chosen(), "it fades as well");
                assert!(fills[2..].iter().all(|x| way(*x) >= last || !moves));
                assert!(two.bright() >= 0.0 && two.bright() <= 1.0);
                assert_eq!((one.squash(), two.squash()), ((1.0, 1.0), (1.0, 1.0)));
                assert_eq!((one.ring(), one.glow(), two.lap), (None, 0.0, None));
                // The knob, the dot and the plate do not travel.
                assert_eq!(three.knob().left, if on { 100.0 + 200.0 - 21.0 } else { 103.0 });
                assert_eq!(two.dot(), if on { 3.0 } else { 0.0 });
                let plate = store.plate(10).unwrap();
                let (at, seen) = plate.now();
                assert_eq!(at, floats(segments(if on { 2 } else { 0 })[if on { 2 } else { 0 }].at));
                if let Some((from, left)) = plate.leaving() {
                    assert_eq!(from, floats(segments(0)[if on { 0 } else { 2 }].at));
                    assert!((seen + left - 1.0).abs() < 1e-6);
                }
                if let Some((was, old, new)) = two.swap() {
                    assert_eq!((was, old.scale, new.turn), (if on { 1 } else { 2 }, 1.0, 0.0));
                }
                assert_eq!(store.light(), None);
                last = way(two.chosen());
                if !moves {
                    break;
                }
            }
            assert!((0.075..=0.095).contains(&t), "{t}");
        }
    }

    #[test]
    fn the_first_step_after_sleep_moves_nothing() {
        let mut store = Store::default();
        aim(&mut store, &[button(1)]);
        assert!(!store.step(FRAME));
        let hovered = Truth {
            over: true,
            down: true,
            ..button(1)
        };
        store.aim(&[hovered], Some((150.0, 50.0)), LIT, Calm::Full);
        assert!(store.step(3600.0), "it has somewhere to go");
        let part = store.of(1).unwrap();
        assert_eq!((part.over.x, part.down.x, part.glow()), (0.0, 0.0, 0.0));
        assert_eq!((part.ring().unwrap().front, store.light()), (0.0, None));
        assert!(store.step(FRAME));
        assert!(store.of(1).unwrap().over.x > 0.0);
        // The same after it has rested once.
        rest(&mut store);
        aim(&mut store, &[button(1)]);
        assert!(store.step(3600.0));
        assert_eq!(store.of(1).unwrap().over.x, 1.0);
    }

    #[test]
    fn an_hour_asleep_leaves_only_numbers() {
        for calm in [Calm::Full, Calm::Fades, Calm::Still] {
            let mut store = Store::default();
            let mut truths = segments(0);
            truths.push(Truth {
                react: React::Pick,
                ..button(1)
            });
            store.aim(&truths, None, LIT, calm);
            for (n, dt) in [FRAME, 3600.0, 0.0, f32::NAN, f32::INFINITY, -5.0]
                .repeat(20)
                .into_iter()
                .enumerate()
            {
                for truth in &mut truths[..3] {
                    truth.on = truth.id == 10 + n as i32 % 3;
                }
                (truths[3].down, truths[3].over, truths[3].on) = (n % 2 == 0, n % 3 == 0, n % 5 == 0);
                truths[3].icon = 1 + n as u16 % 3;
                store.aim(&truths, Some((n as f32 * 50.0, f32::NAN)), LIT, calm);
                store.aim(&truths, Some((n as f32 * 50.0, 30.0)), LIT, calm);
                store.step(dt);
                assert!(sound(&store), "{store:?}");
                let part = store.of(1).unwrap();
                assert!(sound(&(
                    part.ring().map(|r| r.stops()),
                    part.squash(),
                    part.knob(),
                    part.swap()
                )));
                assert!(sound(&(store.light(), store.plate(10).unwrap().now())));
            }
            rest(&mut store);
        }
    }

    // A press.

    #[test]
    fn turning_round_in_the_middle_of_a_press_keeps_the_speed() {
        let mut store = Store::default();
        let pressed = |down| Truth { down, ..button(1) };
        aim(&mut store, &[pressed(false)]);
        for down in [true, false, true, false] {
            let before = store.of(1).unwrap().down;
            aim(&mut store, &[pressed(down)]);
            let after = store.of(1).unwrap().down;
            assert_eq!((before.x, before.v), (after.x, after.v));
            // The next thousandth goes on as the last one did.
            let mut on = store.clone();
            on.awake = true;
            on.step(0.0001);
            let next = on.of(1).unwrap().down;
            assert!((next.x - before.x).abs() < 0.002 && (next.v - before.v).abs() < 0.2);
            (0..3).for_each(|_| assert!(store.step(FRAME)));
        }
    }

    #[test]
    fn a_tap_is_a_small_dip_and_comes_back_a_little_too_far() {
        let mut store = Store::default();
        let pressed = |down| Truth { down, ..button(1) };
        let dip = |store: &mut Store, frames: usize| {
            aim(store, &[pressed(false)]);
            rest(store);
            aim(store, &[pressed(true)]);
            (0..frames).for_each(|_| _ = store.step(FRAME));
            aim(store, &[pressed(false)]);
            let (mut most, mut least) = (0.0_f32, 1.0_f32);
            while store.step(0.004) {
                let part = store.of(1).unwrap();
                (most, least) = (most.max(part.down.x), least.min(part.down.x));
                let (x, y) = part.squash();
                assert!((0.955..=1.02).contains(&x) && (0.975..=1.02).contains(&y));
            }
            (most, least)
        };
        let (tap, _) = dip(&mut store, 3);
        let (long, back) = dip(&mut store, 60);
        assert!((0.2..0.8).contains(&tap), "{tap}");
        assert!(long > 0.95 && (-0.131..=-0.12).contains(&back), "{long} {back}");
    }

    #[test]
    fn enter_presses_as_a_tap_does_from_the_middle() {
        let mut store = Store::default();
        aim(&mut store, &[button(1)]);
        rest(&mut store);
        store.tap(1);
        aim(&mut store, &[button(1)]);
        let ring = store.of(1).unwrap().ring().unwrap();
        let [x, y, w, h] = floats(button(1).at);
        assert_eq!(ring.from, (x + w / 2.0, y + h / 2.0));
        let (mut most, mut glow) = (0.0_f32, 0.0_f32);
        while store.step(0.004) {
            let part = store.of(1).unwrap();
            (most, glow) = (most.max(part.pressed()), glow.max(part.glow.value()));
        }
        assert!((0.3..0.7).contains(&most), "{most}");
        assert_eq!(glow, 1.0);
        assert_eq!(store.of(1).unwrap().ring(), None, "and it ends");

        // Not where all is still, not what cannot be used, not what is gone.
        store.tap(1);
        store.aim(&[button(1)], None, LIT, Calm::Still);
        assert!(!store.step(FRAME) && store.of(1).unwrap().ring().is_none());
        let off = Truth { off: true, ..button(1) };
        aim(&mut store, &[off]);
        rest(&mut store);
        store.tap(1);
        aim(&mut store, &[off]);
        assert!(!store.step(FRAME));
        store.tap(77);
    }

    #[test]
    fn words_are_bright_as_long_as_the_light_of_a_press_is_there() {
        let mut store = Store::default();
        aim(&mut store, &[button(1)]);
        rest(&mut store);
        // By the space bar: the pointer is somewhere else.
        aim(
            &mut store,
            &[Truth {
                down: true,
                ..button(1)
            }],
        );
        store.step(FRAME);
        aim(&mut store, &[button(1)]);
        while store.step(FRAME) {
            let part = store.of(1).unwrap();
            assert!(part.ring().is_none_or(|ring| part.words() >= ring.strength));
            assert!(part.words() >= part.bright());
        }
        assert_eq!(store.of(1).unwrap().words(), 0.0);
    }

    #[test]
    fn a_part_is_never_larger_than_its_place_by_more_than_two_units() {
        for (w, h) in [(24, 24), (90, 32), (200, 40), (620, 60), (1, 1)] {
            for over in [-0.2, 0.0, 0.5, 1.0, 1.1] {
                for down in [-0.3, -0.126, 0.0, 0.5, 1.0, 1.2] {
                    let (x, y) = squash([0, 0, w, h], over, down);
                    assert!((x - 1.0) * w as f32 <= 2.0 * ROOM + 0.001, "{w} {over} {down}");
                    assert!((y - 1.0) * h as f32 <= 2.0 * ROOM + 0.001, "{h} {over} {down}");
                    // Words are never smaller than this.
                    assert!(x >= 0.9549 && y >= 0.9549);
                }
            }
        }
        assert_eq!(squash([0, 0, 100, 40], 1.0, 0.0), (1.02, 1.02));
        let (x, y) = squash([0, 0, 100, 40], 1.0, 1.0);
        assert!((x - 0.975).abs() < 1e-6 && (y - 0.995).abs() < 1e-6);
    }

    #[test]
    fn the_light_of_a_press_runs_out_from_its_point_and_dies() {
        let mut store = Store::default();
        let pressed = |down, press| Truth {
            down,
            press,
            ..button(1)
        };
        aim(&mut store, &[pressed(false, None)]);
        aim(&mut store, &[pressed(true, Some((110.0, 50.0)))]);
        store.step(FRAME);
        let (mut t, mut last) = (0.0, 0.0);
        while let Some(ring) = store.of(1).unwrap().ring() {
            assert_eq!(ring.from, (110.0, 50.0));
            assert!(ring.front >= last && ring.band >= 18.0);
            assert!((0.0..=1.0).contains(&ring.strength));
            assert!(t > PRESS_FADES || ring.strength == 1.0);
            let stops = ring.stops();
            assert!(stops.windows(2).all(|s| s[1].0 >= s[0].0) && stops[4] == (1.0, 0.0));
            last = ring.front;
            store.step(0.01);
            t += 0.01;
        }
        assert!((0.51..=0.54).contains(&t), "{t}");
        assert!(last > farthest(button(1).at, (110.0, 50.0)));

        // By a key it comes from the middle; a new press begins anew.
        aim(&mut store, &[pressed(false, None)]);
        for _ in 0..2 {
            aim(&mut store, &[pressed(true, None)]);
            let ring = store.of(1).unwrap().ring().unwrap();
            assert_eq!((ring.from, ring.front), ((200.0, 58.0), 0.0));
            (0..4).for_each(|_| assert!(store.step(FRAME)));
            aim(&mut store, &[pressed(false, None)]);
        }
        // It is not left behind when its part moves or cannot be used any more.
        let moved = Truth {
            at: [100, 90, 200, 36],
            ..pressed(false, None)
        };
        let off = Truth {
            off: true,
            ..pressed(true, None)
        };
        for next in [moved, off] {
            let mut store = store.clone();
            assert!(store.of(1).unwrap().ring().is_some());
            aim(&mut store, &[next]);
            assert_eq!(store.of(1).unwrap().ring(), None);
        }
    }

    #[test]
    fn a_short_press_glows_as_long_as_a_long_one() {
        let glow = |frames: usize| {
            let mut store = Store::default();
            let state = |down| Truth {
                over: true,
                down,
                ..button(1)
            };
            aim(&mut store, &[state(false)]);
            aim(&mut store, &[state(true)]);
            let mut seen = Vec::new();
            for n in 0..80 {
                if n == frames {
                    aim(&mut store, &[state(false)]);
                }
                store.step(0.01);
                seen.push(store.of(1).unwrap().glow());
            }
            seen
        };
        let (tap, long) = (glow(1), glow(60));
        assert_eq!(tap, long);
        assert_eq!(tap.iter().copied().fold(0.0, f32::max), 2.2);
        assert_eq!((tap[0], tap[79]), (1.0, 1.0));
    }

    #[test]
    fn what_cannot_be_used_does_nothing_and_a_switch_has_no_light() {
        let mut store = Store::default();
        let off = Truth { off: true, ..button(1) };
        let switch = Truth {
            react: React::Switch,
            ..button(2)
        };
        aim(&mut store, &[off, switch]);
        let touched = [off, switch].map(|t| Truth {
            over: true,
            down: true,
            ..t
        });
        aim(&mut store, &touched);
        for _ in 0..20 {
            store.step(FRAME);
            let [off, switch] = [1, 2].map(|id| store.of(id).unwrap());
            assert_eq!((off.over.x, off.down.x, off.glow(), off.ring()), (0.0, 0.0, 0.0, None));
            assert_eq!((switch.ring(), switch.glow(), switch.squash()), (None, 0.0, (1.0, 1.0)));
        }
        assert!(store.of(2).unwrap().knob().width > 21.0);
    }

    // Rows, plates, knobs and icons.

    #[test]
    fn a_row_stays_lit_a_moment_and_does_not_grow() {
        let mut store = Store::default();
        let rows = |over: i32| {
            [1, 2, 3].map(|id| Truth {
                react: React::Row,
                over: id == over,
                focus: id == 2,
                ..button(id)
            })
        };
        aim(&mut store, &rows(0));
        for over in [1, 2, 3] {
            aim(&mut store, &rows(over));
            (0..8).for_each(|_| assert!(store.step(FRAME)));
            assert_eq!(store.of(over).unwrap().squash(), (1.0, 1.0));
        }
        let [first, second, third] = [1, 2, 3].map(|id| store.of(id).unwrap().bright());
        assert!(0.1 < first && first < second && second < third && third == 1.0);
        assert!(store.of(2).unwrap().focus() && !store.of(1).unwrap().focus());
        aim(&mut store, &rows(0));
        assert!((0.6..0.75).contains(&rest(&mut store)));
        assert_eq!(store.of(3).unwrap().line(), 1.0);
    }

    /// The ends of the plate as the springs have them, before the bar holds
    /// them back.
    fn ends(store: &Store) -> (f32, f32) {
        let plate = store.plate(10).unwrap();
        (plate.x.low.x, plate.x.high.x)
    }

    #[test]
    fn a_plate_stays_between_the_old_and_the_new_place() {
        for (from, to) in [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)] {
            let mut store = Store::default();
            aim(&mut store, &segments(from));
            aim(&mut store, &segments(to));
            let [a, b] = [from, to].map(|n| floats(segments(0)[n].at));
            let (low, high) = (a[0].min(b[0]), (a[0] + a[2]).max(b[0] + b[2]));
            let more = 0.02 * (high - low);
            let mut stretch = 0.0_f32;
            while store.step(0.004) {
                let (l, h) = ends(&store);
                assert!(l >= low - more && h <= high + more, "{from} to {to}: {l} {h}");
                assert!(h > l);
                // How much of its way each end has gone: the first leads.
                let ways = (
                    (l - a[0]) / (b[0] - a[0]),
                    (h - a[0] - a[2]) / (b[0] + b[2] - a[0] - a[2]),
                );
                let (first, last) = if to > from { (ways.1, ways.0) } else { ways };
                assert!(first >= last - 0.02, "{first} {last}");
                stretch = stretch.max(first - last);
                let ([x, y, w, high], seen) = store.plate(10).unwrap().now();
                assert!(x >= 12.0 && x + w <= 312.0, "it left its bar");
                assert_eq!((y, high, seen), (8.0, 32.0, 1.0));
            }
            assert!((0.15..0.4).contains(&stretch), "{from} to {to}: {stretch}");
            assert_eq!(store.plate(10).unwrap().now().0, b);
        }
    }

    #[test]
    fn a_plate_that_turns_round_keeps_its_speed_and_its_bar() {
        let mut store = Store::default();
        aim(&mut store, &segments(0));
        for n in 0..40 {
            let before = store.plate(10).unwrap().clone();
            aim(&mut store, &segments(if n % 2 == 0 { 2 } else { 0 }));
            let after = store.plate(10).unwrap();
            assert_eq!((before.x.low.v, before.x.high.v), (after.x.low.v, after.x.high.v));
            assert_eq!(before.now(), after.now());
            for _ in 0..1 + n % 7 {
                store.step(FRAME);
                let ([x, _, w, _], _) = store.plate(10).unwrap().now();
                assert!(x >= 12.0 && x + w <= 312.0 && w > 20.0, "{x} {w}");
            }
        }
        rest(&mut store);
    }

    #[test]
    fn a_plate_moves_with_its_group_at_once_and_goes_with_its_choice() {
        let mut store = Store::default();
        aim(&mut store, &segments(0));
        store.step(FRAME);
        let lower = |chosen| {
            segments(chosen).into_iter().map(|t| {
                let [x, y, w, h] = t.at;
                Truth {
                    at: [x, y + 50, w, h],
                    ..t
                }
            })
        };
        let first: Vec<Truth> = lower(0).collect();
        aim(&mut store, &first);
        assert!(!store.step(FRAME));
        assert_eq!(store.plate(10).unwrap().now().0, [12.0, 58.0, 100.0, 32.0]);
        // Both at once: from the new place of the old one.
        aim(&mut store, &segments(1));
        assert!(store.step(FRAME));
        assert_eq!(store.plate(10).unwrap().now().0, [12.0, 8.0, 100.0, 32.0]);
        assert!(store.step(FRAME));
        aim(&mut store, &segments(9));
        assert!(store.plate(10).is_none(), "nobody is chosen");
        aim(&mut store, &segments(2));
        store.step(FRAME);
        assert_eq!(store.plate(10).unwrap().now().0, [172.0, 8.0, 140.0, 32.0]);
    }

    #[test]
    fn the_bar_of_a_side_list_goes_with_its_plate() {
        let entries = |chosen: i32| {
            [1, 2, 3].map(|id| Truth {
                react: React::Member(1),
                on: id == chosen,
                ..button(id)
            })
        };
        let mut store = Store::default();
        aim(&mut store, &entries(1));
        assert_eq!(store.plate(1).unwrap().mark(), [105.0, 50.0, 3.0, 16.0]);
        aim(&mut store, &entries(3));
        let (mut last, mut longest) = (0.0_f32, 0.0_f32);
        while store.step(FRAME) {
            let ([x, y, _, h], [at, top, wide, long]) = {
                let plate = store.plate(1).unwrap();
                (plate.now().0, plate.mark())
            };
            assert!(at == x + 5.0 && wide == 3.0 && top >= y && top + long <= y + h);
            let middle = top + long / 2.0;
            assert!(middle >= last - 0.5);
            (last, longest) = (middle, longest.max(long));
        }
        assert!(longest > 20.0);
        assert_eq!(store.plate(1).unwrap().mark(), [105.0, 130.0, 3.0, 16.0]);
    }

    #[test]
    fn a_knob_never_leaves_its_track() {
        let track = [40, 10, 44, 24];
        assert_eq!(Knob::new(track, 0.0, 0.0, 0.0).left, 43.0);
        assert_eq!(Knob::new(track, 1.0, 0.0, 0.0).left, 40.0 + 44.0 - 21.0);
        for k in [-0.015, 0.0, 0.5, 1.0, 1.015] {
            for v in [-14.0, -1.0, 0.0, 3.0, 14.0] {
                for down in [-0.126, 0.0, 1.0] {
                    let knob = Knob::new(track, k, v, down);
                    assert!((18.0..=26.0).contains(&knob.width));
                    assert!(knob.left > 40.0 && knob.left + knob.width < 84.0, "{knob:?}");
                    assert!((0.0..=1.0).contains(&knob.on));
                }
            }
        }
        // It gets there by itself.
        let switch = |on| Truth {
            react: React::Switch,
            at: track,
            on,
            ..button(1)
        };
        let mut store = Store::default();
        aim(&mut store, &[switch(false)]);
        aim(&mut store, &[switch(true)]);
        let mut widest = 0.0_f32;
        while store.step(FRAME) {
            widest = widest.max(store.of(1).unwrap().knob().width);
        }
        assert!(widest > 21.0);
        let end = store.of(1).unwrap().knob();
        assert_eq!((end.left, end.width, end.on), (63.0, 18.0, 1.0));
        assert_eq!(store.of(1).unwrap().dot(), 3.0);
    }

    #[test]
    fn light_runs_once_round_a_part_just_chosen() {
        let mut store = Store::default();
        let pick = |on| Truth {
            react: React::Pick,
            on,
            ..button(1)
        };
        aim(&mut store, &[pick(true)]);
        assert_eq!(store.of(1).unwrap().lap, None, "it was chosen before");
        aim(&mut store, &[pick(false)]);
        rest(&mut store);
        aim(&mut store, &[pick(true)]);
        store.step(FRAME);
        let start = store.of(1).unwrap();
        assert_eq!((start.turned(), start.tick()), (0.0, 0.0));
        let mut last = (0.0, 0.0);
        let mut t = 0.0;
        while store.step(FRAME) {
            t += FRAME;
            let part = store.of(1).unwrap();
            assert!(part.turned() >= last.0 && part.tick() >= last.1);
            assert!(t < TICK + FRAME || part.tick() == 1.0);
            last = (part.turned(), part.tick());
        }
        assert!((LAP - 0.03..LAP + 0.03).contains(&t) && last.0 > 0.99);
        // Not chosen any more: no light left on it.
        aim(&mut store, &[pick(false)]);
        aim(&mut store, &[pick(true)]);
        aim(&mut store, &[pick(false)]);
        assert_eq!(store.of(1).unwrap().lap, None);
        // A button that is on has none.
        aim(&mut store, &[button(2)]);
        aim(&mut store, &[Truth { on: true, ..button(2) }]);
        assert_eq!(store.of(2).unwrap().lap, None);
    }

    #[test]
    fn a_row_of_another_company_is_not_one_just_chosen() {
        let row = |words, on| Truth {
            react: React::Model,
            what: what(words),
            on,
            ..button(1)
        };
        let mut store = Store::default();
        aim(&mut store, &[row("one", false)]);
        aim(&mut store, &[row("two", true)]);
        let part = store.of(1).unwrap();
        assert_eq!((part.lap, part.tick(), part.chosen()), (None, 1.0, 1.0));
        assert!(!store.step(FRAME));
        // The same row, chosen now, is.
        aim(&mut store, &[row("two", false)]);
        aim(&mut store, &[row("two", true)]);
        assert!(store.of(1).unwrap().lap.is_some());

        // A second yes with other words does not begin as the first one ended.
        let yes = |words, touched| Truth {
            what: what(words),
            over: touched,
            down: touched,
            ..button(2)
        };
        aim(&mut store, &[yes("first", false)]);
        aim(&mut store, &[yes("first", true)]);
        (0..5).for_each(|_| assert!(store.step(FRAME)));
        aim(&mut store, &[yes("second", false)]);
        assert!(!store.step(FRAME));
        let part = store.of(2).unwrap();
        assert_eq!((part.bright(), part.pressed(), part.ring()), (0.0, 0.0, None));

        // And the plate of a group on another page does not slide there.
        let group = |words, chosen| {
            segments(chosen)
                .into_iter()
                .map(move |t| Truth { what: what(words), ..t })
        };
        aim(&mut store, &group("one", 0).collect::<Vec<_>>());
        aim(&mut store, &group("two", 2).collect::<Vec<_>>());
        assert!(!store.step(FRAME));
        assert_eq!(store.plate(10).unwrap().now().0, [172.0, 8.0, 140.0, 32.0]);
    }

    #[test]
    fn a_number_for_words_is_the_same_each_time_and_another_for_others() {
        let words = ["", "a", "b", "ab", "ba", "Model 5", "Model 5.1", "model 5"];
        for (n, one) in words.iter().enumerate() {
            assert_eq!(what(one), what(&String::from(*one)));
            assert!(words[..n].iter().all(|other| what(other) != what(one)), "{one}");
            assert_ne!(what(one), 0, "that is no number");
        }
    }

    #[test]
    fn an_icon_turns_into_another_and_back_without_a_jump() {
        let mut store = Store::default();
        let with = |icon| Truth { icon, ..button(1) };
        aim(&mut store, &[with(1)]);
        aim(&mut store, &[with(2)]);
        assert!(store.step(FRAME));
        assert_eq!(store.of(1).unwrap().swap().unwrap().0, 1);
        (0..3).for_each(|_| assert!(store.step(FRAME)));
        let (_, old, new) = store.of(1).unwrap().swap().unwrap();
        let speed = store.of(1).unwrap().icon.v;
        aim(&mut store, &[with(1)]);
        assert!(speed > 0.0 && store.of(1).unwrap().icon.v == -speed);
        let (was, back, first) = store.of(1).unwrap().swap().unwrap();
        assert_eq!(was, 2);
        assert!((back.alpha - new.alpha).abs() < 1e-5 && (first.alpha - old.alpha).abs() < 1e-5);
        assert!((back.scale - new.scale).abs() < 1e-5);
        // A third one: what was seen best stays the old one.
        for frames in 1..12 {
            let mut store = store.clone();
            (0..frames).for_each(|_| assert!(store.step(FRAME)));
            let (one, a, b) = store.of(1).unwrap().swap().unwrap();
            aim(&mut store, &[with(3)]);
            let (was, now, third) = store.of(1).unwrap().swap().unwrap();
            let best = if b.alpha >= 0.5 { (1, b.alpha) } else { (one, a.alpha) };
            assert_eq!(was, best.0);
            assert!((now.alpha - best.1).abs() < 1e-5 && third.alpha <= 0.5 + 1e-5);
        }
        rest(&mut store);
        assert_eq!(store.of(1).unwrap().swap(), None);
        let [old, new] = swap(0.0);
        assert_eq!((old.scale, old.turn, old.alpha), (1.0, 0.0, 1.0));
        assert_eq!((new.scale, new.turn, new.alpha), (0.6, -30.0, 0.0));
        let [old, new] = swap(1.0);
        assert_eq!((old.scale, old.turn, old.alpha), (0.6, 30.0, 0.0));
        assert_eq!((new.scale, new.turn, new.alpha), (1.0, 0.0, 1.0));
    }

    // The light at the pointer.

    #[test]
    fn the_light_begins_at_the_pointer_follows_it_and_goes_out() {
        let mut store = Store::default();
        let point = |s: &mut Store, at| s.aim(&[], at, LIT, Calm::Full);
        point(&mut store, Some((50.0, 60.0)));
        assert!(store.step(FRAME) && store.step(FRAME));
        assert_eq!(store.light().unwrap().at, (50.0, 60.0));
        point(&mut store, Some((650.0, 60.0)));
        store.step(FRAME);
        let light = store.light().unwrap();
        assert!(light.at.0 > 50.0 && light.at.0 < 200.0 && light.speed > 0.5);
        assert!(light.wash() > 210.0 && light.edge() > 160.0);
        assert!(rest(&mut store) < 1.0);
        let light = store.light().unwrap();
        assert_eq!((light.at, light.strength, light.speed), ((650.0, 60.0), 1.0, 0.0));
        assert_eq!((light.wash(), light.edge()), (180.0, 140.0));
        assert!(light.reaches([600, 0, 200, 200]) && light.reaches([780, 60, 10, 10]));
        assert!(!light.reaches([800, 60, 10, 10]) && !light.reaches([600, 201, 200, 9]));
        point(&mut store, None);
        assert!((0.83..0.9).contains(&rest(&mut store)));
        assert_eq!(store.light(), None);
        // The next time it does not fly in from there.
        point(&mut store, Some((10.0, 10.0)));
        assert!(store.step(FRAME) && store.step(FRAME));
        assert_eq!(store.light().unwrap().at, (10.0, 10.0));
    }

    #[test]
    fn no_light_at_the_pointer_while_a_task_runs_or_when_it_is_not_wanted() {
        let busy = Flags { task: true, ..LIT };
        let unwanted = Flags {
            moving_light: false,
            ..LIT
        };
        let touched = Truth {
            react: React::Pick,
            over: true,
            down: true,
            on: true,
            ..button(1)
        };
        let pick = Truth {
            react: React::Pick,
            ..button(1)
        };
        for flags in [busy, unwanted] {
            let mut store = Store::default();
            store.aim(&[pick], Some((120.0, 50.0)), flags, Calm::Full);
            store.aim(&[touched], Some((120.0, 50.0)), flags, Calm::Full);
            // The answer to a press stays while a task runs, not without lights.
            assert_eq!(store.of(1).unwrap().ring().is_some(), flags.task);
            assert_eq!(store.of(1).unwrap().lap.is_some(), flags.task);
            for _ in 0..30 {
                store.step(FRAME);
                assert_eq!((store.light(), store.of(1).unwrap().glow()), (None, 0.0));
            }
            assert!(store.of(1).unwrap().bright() > 0.99, "it is still under the pointer");
            assert!(store.of(1).unwrap().squash().0 < 1.0);
        }
        // One that is there when it stops being allowed is out at once.
        for flags in [busy, unwanted] {
            let mut store = lit_store();
            store.aim(&[over(button(1))], Some((120.0, 50.0)), flags, Calm::Full);
            assert_eq!((store.light(), store.of(1).unwrap().glow()), (None, 0.0));
            assert!(!store.step(FRAME));
        }
    }

    fn over(truth: Truth) -> Truth {
        Truth { over: true, ..truth }
    }

    /// The pointer rests on a button, and all its lights are there.
    fn lit_store() -> Store {
        let mut store = Store::default();
        aim(&mut store, &[button(1)]);
        store.aim(&[over(button(1))], Some((120.0, 50.0)), LIT, Calm::Full);
        rest(&mut store);
        assert_eq!(store.light().unwrap().strength, 1.0);
        assert_eq!(store.of(1).unwrap().glow(), 1.0);
        store
    }

    #[test]
    fn no_light_follows_the_pointer_of_the_agent() {
        let busy = Flags { task: true, ..LIT };
        let mut store = lit_store();
        for n in 0..60 {
            // It goes away, over another button and back.
            let to = 120.0 + 10.0 * n as f32;
            let truths = [button(1), button(2)].map(|t| Truth {
                over: n % 3 == t.id,
                ..t
            });
            store.aim(&truths, Some((to, 400.0)), busy, Calm::Full);
            store.step(FRAME);
            assert_eq!(store.light(), None, "frame {n}");
            assert!([1, 2].iter().all(|id| store.of(*id).unwrap().glow() == 0.0));
        }
        // After the task it begins where the pointer is, not where it was.
        rest(&mut store);
        store.aim(&[button(1)], Some((300.0, 200.0)), LIT, Calm::Full);
        assert!(store.step(FRAME) && store.step(FRAME));
        assert_eq!(store.light().unwrap().at, (300.0, 200.0));
    }

    #[test]
    fn a_settled_store_has_no_light_however_far_it_had_come() {
        for frames in [2, 60] {
            let mut store = Store::default();
            aim(&mut store, &[button(1)]);
            store.aim(&[over(button(1))], Some((120.0, 50.0)), LIT, Calm::Full);
            (0..frames).for_each(|_| _ = store.step(FRAME));
            assert!(store.light().is_some() && store.of(1).unwrap().glow() > 0.0);
            store.settle();
            for _ in 0..2 {
                assert_eq!((store.light(), store.of(1).unwrap().glow()), (None, 0.0));
                assert!(!store.step(FRAME));
                // Painted once more without a clock: nothing begins.
                store.aim(&[button(1)], None, LIT, Calm::Still);
            }
            // With the clock again they come back.
            store.aim(&[over(button(1))], Some((120.0, 50.0)), LIT, Calm::Full);
            rest(&mut store);
            assert_eq!(store.light().unwrap().strength, 1.0);
            assert_eq!(store.of(1).unwrap().glow(), 1.0);
        }
    }

    // A page that comes in.

    fn page() -> Vec<Newcomer> {
        let tops = [20, 30, 60, 60, 100, 140, 180, 220, 260, 300];
        let one = |(n, top)| Newcomer {
            id: if n == 3 { 1 } else { PLAIN },
            at: [n as i32, top, 50, 20],
            steady: n == 4,
        };
        tops.into_iter().enumerate().map(one).collect()
    }

    #[test]
    fn a_page_comes_in_from_top_to_bottom_and_soon() {
        let parts = page();
        let groups: Vec<usize> = waits(&parts).iter().map(|w| (w / NEXT).round() as usize).collect();
        assert_eq!(groups, [0, 0, 1, 1, 2, 3, 4, 5, 5, 5]);
        let mut store = Store::default();
        aim(&mut store, &[button(1)]);
        store.enter(&parts);
        assert!(store.step(9.0));
        let first = store.enters(parts[0].at).unwrap();
        assert_eq!(
            (arrives(&first, false), arrives(&first, true)),
            ((0.0, 12.0), (0.0, 4.0))
        );
        assert_eq!(store.enters(parts[4].at), None, "what is steady is there");
        assert_eq!(store.enters([0, 0, 1, 1]), None);
        let known = store.of(1).unwrap().enter;
        assert_eq!(known, store.enters(parts[2].at));
        let mut t = 0.0;
        while store.step(0.01) {
            t += 0.01;
            let seen = |n: usize| store.enters(parts[n].at).map_or(1.0, |e| arrives(&e, false).0);
            assert!(seen(0) >= seen(2) && seen(2) >= seen(5) && seen(5) >= seen(9));
        }
        assert!((0.24..=0.27).contains(&t), "{t}");
        assert!(store.of(1).unwrap().enter.is_none() && store.enters.is_empty());
    }

    #[test]
    fn nothing_comes_in_where_it_may_not_or_after_the_page_has_gone() {
        let still = Flags {
            moving_light: false,
            ..LIT
        };
        for (flags, calm) in [(LIT, Calm::Fades), (LIT, Calm::Still), (still, Calm::Full)] {
            let mut store = Store::default();
            store.aim(&[button(1)], None, flags, calm);
            store.enter(&page());
            assert!(!store.step(FRAME));
            assert!(store.of(1).unwrap().enter.is_none() && store.enters.is_empty());
        }
        let mut store = Store::default();
        aim(&mut store, &[button(1)]);
        store.enter(&page());
        store.step(FRAME);
        aim(&mut store, &[button(1), button(2)]);
        assert!(store.of(1).unwrap().enter.is_none() && store.enters.is_empty());
        store.enter(&page());
        store.settle();
        assert!(store.of(1).unwrap().enter.is_none() && store.enters.is_empty());
        // Battery saver, or the switch, in the middle of it: all of it is there.
        for (flags, calm) in [(LIT, Calm::Fades), (LIT, Calm::Still), (still, Calm::Full)] {
            aim(&mut store, &[button(1)]);
            store.enter(&page());
            assert!(store.step(FRAME) && store.step(FRAME));
            store.aim(&[button(1)], None, flags, calm);
            assert!(store.of(1).unwrap().enter.is_none());
            assert_eq!(store.enters(page()[0].at), None);
            assert!(!store.step(FRAME));
        }
    }

    // The sums.

    #[test]
    fn the_numbers_of_the_lights_are_what_the_plan_says() {
        let shapes = [LIGHT, ROW, PRESS_GLOW, AURORA, AURORA_STOP];
        let known = [
            (0.12, 0.15, 0.70),
            (0.07, 0.08, 0.55),
            (0.08, 0.10, 0.45),
            (0.35, 0.25, 0.90),
            (0.35, 0.0, 0.20),
        ];
        assert_eq!(shapes.map(|s| (s.rise, s.hold, s.fall)), known);
        assert_eq!((FADE, LAP, TICK), (0.08, 2.0, 0.22));
        assert_eq!(GLOW, [(2.0, 4.0, 0.22), (5.0, 6.0, 0.10), (9.0, 8.0, 0.04)]);
        assert_eq!(WASH, [(0.0, 1.0), (0.45, 0.4), (1.0, 0.0)]);
        assert_eq!(EDGE, [(0.0, 1.0), (0.5, 0.3), (1.0, 0.0)]);
        assert_eq!(EDGE_PEAK, [0.70, 0.55]);
        // Quiet parts and the main button, each in the dark and the light look.
        assert_eq!((peaks(false, false), peaks(false, true)), ((0.12, 0.60), (0.18, 0.50)));
        assert_eq!((peaks(true, false), peaks(true, true)), ((0.22, 0.60), (0.08, 0.50)));
        // How wide a knob is: pressed, on its way, and fast on its way.
        let wide = |v, down| Knob::new([0, 0, 44, 24], 0.0, v, down).width;
        assert_eq!([wide(0.0, 0.0), wide(0.0, 1.0), wide(-9.0, 0.0)], [18.0, 22.0, 22.0]);
        assert!((wide(2.0, 0.0) - 19.8).abs() < 1e-5);
        // Half as fast as the fastest that counts.
        let mut store = lit_store();
        (store.pointer.x.v, store.pointer.y.v) = (540.0, -720.0);
        let light = store.light().unwrap();
        assert!((light.speed - 0.5).abs() < 1e-6);
        assert!((light.wash() - 210.0).abs() < 1e-3 && (light.edge() - 160.0).abs() < 1e-3);
    }

    #[test]
    fn the_light_of_a_press_is_the_one_of_the_plan() {
        // 500 to the farthest corner. After 0.11 s: 1 - 1 / e of the way.
        let ring = Ring::new([10, 20, 300, 400], (10.0, 20.0), 0.11);
        let front = 508.0 * (1.0 - (-1.0_f32).exp());
        assert!((ring.front - front).abs() < 1e-3 && (ring.band - 0.45 * front).abs() < 1e-3);
        assert_eq!((ring.strength, ring.reach()), (1.0, ring.front + 3.0));
        let known = [(1.0, 0.0), (0.6, 0.5), (0.3, 0.7), (0.0, 1.0), (-3.0 / ring.band, 0.0)];
        for ((place, strong), (behind, peak)) in ring.stops().into_iter().zip(known) {
            let units = place * ring.reach();
            assert!((units - (ring.front - behind * ring.band)).abs() < 1e-3, "{behind}");
            assert_eq!(strong, peak);
        }
        // In the middle of its end.
        let late = Ring::new([10, 20, 300, 400], (10.0, 20.0), 0.37);
        assert!((late.strength - 0.5).abs() < 1e-3);
        assert_eq!(late.stops()[3].1, late.strength);
    }

    #[test]
    fn colours_mix_as_light() {
        let (clear, white) = ([1.0, 0.0, 0.0, 0.0], [1.0, 1.0, 1.0, 0.4]);
        assert_eq!(mix(clear, white, 0.5), [1.0, 1.0, 1.0, 0.2]);
        assert_eq!(mix(clear, clear, 0.5)[3], 0.0);
        let (red, blue) = ([1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!((mix(red, blue, 0.0), mix(red, blue, 1.0)), (red, blue));
        assert_eq!(mix(red, blue, 0.25), [0.75, 0.0, 0.25, 1.0]);
    }

    #[test]
    fn the_colour_goes_from_blue_to_magenta_across_a_window() {
        assert_eq!(
            [0.0, 0.5, 1.0].map(hue),
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        );
        assert_eq!((hue(0.25), hue(0.75)), ([0.5, 0.5, 0.0], [0.0, 0.5, 0.5]));
        assert_eq!((hue(-3.0), hue(3.0)), (hue(0.0), hue(1.0)));
        for n in 0..=100 {
            assert!((hue(n as f32 / 100.0).iter().sum::<f32>() - 1.0).abs() < 1e-6);
        }
        assert_eq!(across([300, 0, 200, 40], 800), 0.5);
        assert!(across([0, 0, 0, 0], 0).is_finite());
    }

    #[test]
    fn lights_are_weak_under_words_and_never_come_back_brighter() {
        for main in [false, true] {
            for light in [false, true] {
                let (body, rim) = peaks(main, light);
                assert!(body <= 0.22 && rim <= 0.60 && body < rim);
            }
        }
        for stops in [WASH, EDGE] {
            assert!(stops.windows(2).all(|s| s[1].0 > s[0].0 && s[1].1 < s[0].1));
            assert_eq!(stops[2], (1.0, 0.0));
        }
        assert!(EDGE_PEAK.iter().all(|e| *e <= 0.70));
        assert!(GLOW.windows(2).all(|g| g[1].0 > g[0].0 && g[1].2 < g[0].2));
    }
}
