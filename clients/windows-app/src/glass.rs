//! The glass look: which of its forms a computer gets, and the parts of it
//! that are only numbers (docs/windows-ui-design.md, sections 4.2 and 8.5).
//! `win/` finds out the facts and paints.

use crate::motion::Calm;
use crate::theme::{Glass, Paint, Rgb, Theme};

/// How a card is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// High contrast: the user's own colours, and nothing for show.
    Plain,
    /// Frost that Casper paints itself.
    Painted {
        /// With the light and the shadow around the card.
        halo: bool,
        /// Lights may move on and on.
        loops: bool,
    },
    /// With a blurred picture of what is behind the card.
    Live { loops: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Hardware,
    /// Windows draws without a graphics card.
    Software,
    None,
}

/// What Windows says about this computer and the user's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    pub high_contrast: bool,
    pub device: Device,
    pub remote: bool,
    pub battery_saver: bool,
    pub transparency: bool,
    pub animations: bool,
    pub build: u32,
    /// This Casper can blur what is behind a card.
    pub live_built: bool,
}

/// Lights may run by themselves: the wave, and what shows that a task works. It
/// costs too much without a graphics card, and over a network.
pub fn lively(f: &Facts) -> bool {
    f.animations && !f.battery_saver && !f.remote && f.device == Device::Hardware
}

/// How much may move in a window: nothing where Windows or the user says so, or
/// where nothing draws it fast enough.
pub fn calm(f: &Facts) -> Calm {
    match f {
        _ if f.high_contrast || !f.animations || f.remote || f.device != Device::Hardware => Calm::Still,
        _ if f.battery_saver => Calm::Fades,
        _ => Calm::Full,
    }
}

/// The first Windows that gives a program a picture of what is behind it.
const LIVE_BUILD: u32 = 22000;

/// None: nothing can be drawn, so the window is not shown.
pub fn look(f: &Facts) -> Option<Look> {
    let loops = f.animations && !f.battery_saver;
    match f {
        Facts {
            high_contrast: true, ..
        } => Some(Look::Plain),
        Facts {
            device: Device::None, ..
        } => None,
        Facts { remote: true, .. } => Some(Look::Painted {
            halo: false,
            loops: false,
        }),
        Facts {
            device: Device::Software,
            ..
        } => Some(Look::Painted { halo: false, loops }),
        f if f.battery_saver || !f.transparency || f.build < LIVE_BUILD || !f.live_built => {
            Some(Look::Painted { halo: true, loops })
        }
        _ => Some(Look::Live { loops }),
    }
}

/// How much of the card's own colour is over the blurred picture, of 1000. A
/// page that asks for a yes has more: what it says has to be read at once.
pub fn clear(theme: Theme, guarded: bool) -> u16 {
    match theme {
        _ if guarded => 930,
        Theme::Dark => 660,
        Theme::Light => 620,
    }
}

/// The side of the tile of noise that is repeated over a card.
pub const GRAIN: usize = 128;
const STRONGEST: u32 = 230;

/// How strong each point of the noise is, the same for the same seed.
pub fn grain(seed: u32) -> Vec<u8> {
    let mut state = seed | 1;
    let mut next = || {
        // xorshift32
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        ((state >> 8) % (STRONGEST + 1)) as u8
    };
    (0..GRAIN * GRAIN).map(|_| next()).collect()
}

/// A soft spot of colour in a card. Its place and size are shares of the
/// card's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pool {
    pub paint: Paint,
    pub centre: (f32, f32),
    pub radii: (f32, f32),
}

/// How strong a pool is at a share of its radius; straight lines between.
pub const FALL: [(f32, f32); 5] = [(0.0, 1.0), (0.25, 0.84), (0.5, 0.5), (0.75, 0.16), (1.0, 0.0)];

pub fn fall(d: f32) -> f32 {
    let step = |w: &[(f32, f32)]| {
        let ((from, a), (to, b)) = (w[0], w[1]);
        (from..=to).contains(&d).then(|| a + (b - a) * (d - from) / (to - from))
    };
    FALL.windows(2).find_map(step).unwrap_or(0.0)
}

/// The colours in a card, in the order they are laid over it: emerald, blue,
/// violet, magenta, gold.
pub fn pools(theme: Theme) -> [Pool; 5] {
    const PLACES: [[(f32, f32); 2]; 5] = [
        // Near Casper's mark.
        [(0.06, 0.04), (0.34, 0.42)],
        [(0.72, 0.10), (0.50, 0.55)],
        [(1.00, 0.62), (0.46, 0.60)],
        [(0.40, 1.05), (0.48, 0.45)],
        [(0.04, 0.98), (0.22, 0.26)],
    ];
    let paints = Glass::get(theme).pools;
    std::array::from_fn(|n| Pool {
        paint: paints[n],
        centre: PLACES[n][0],
        radii: PLACES[n][1],
    })
}

/// The colour of a card at a place in it, both to 1, before sheen and grain.
pub fn card_at(theme: Theme, x: f32, y: f32) -> Rgb {
    pools(theme).into_iter().fold(Glass::get(theme).tint, |under, p| {
        let d = ((x - p.centre.0) / p.radii.0).hypot((y - p.centre.1) / p.radii.1);
        let alpha = (f32::from(p.paint.alpha) * fall(d)).round() as u16;
        Paint { alpha, ..p.paint }.over(under)
    })
}

/// How far the light reaches around a card, at 96 DPI.
pub const AROUND: i32 = 72;

/// A soft shape of the light around a card. Places and sizes are shares of
/// the box: the card and [`AROUND`] on every side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Light {
    /// Strongest in the middle, gone at the share `gone` of its radii.
    Ellipse {
        of: Glow,
        percent: u16,
        centre: (f32, f32),
        radii: (f32, f32),
        gone: f32,
    },
    /// A bar from the left edge, turned up to the right.
    Beam {
        top: f32,
        width: f32,
        /// At 96 DPI.
        height: f32,
        degrees: f32,
        /// Where along it it turns.
        around: f32,
        /// Where, which colour, and how strong.
        stops: [(f32, Glow, u16); 4],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Five kinds of blue; the names are those of the places they had in the first
/// palette.
pub enum Glow {
    Emerald,
    Blue,
    Violet,
    Magenta,
    Mist,
    /// Only while something is live.
    Gold,
}

/// The light behind a card. All of it is blurred afterwards.
pub fn halo() -> Vec<Light> {
    let ellipse = |of, percent, centre, radii, gone| Light::Ellipse {
        of,
        percent,
        centre,
        radii,
        gone,
    };
    vec![
        ellipse(Glow::Emerald, 80, (0.14, 0.12), (0.30, 0.26), 0.72),
        ellipse(Glow::Blue, 70, (0.62, 0.06), (0.36, 0.20), 1.0),
        ellipse(Glow::Violet, 65, (0.94, 0.55), (0.20, 0.34), 1.0),
        ellipse(Glow::Magenta, 45, (0.50, 0.96), (0.34, 0.16), 1.0),
        Light::Beam {
            top: 0.24,
            width: 0.64,
            height: 72.0,
            degrees: -32.0,
            around: 0.18,
            stops: [
                (0.0, Glow::Mist, 0),
                (0.30, Glow::Mist, 90),
                (0.58, Glow::Mist, 75),
                (1.0, Glow::Mist, 0),
            ],
        },
    ]
}

/// What comes on top of that while something is live: a quarter more of each,
/// and gold near the corner at the bottom right.
pub fn halo_live() -> Vec<Light> {
    let more = |light| match light {
        Light::Ellipse {
            of,
            percent,
            centre,
            radii,
            gone,
        } => Light::Ellipse {
            of,
            percent: percent / 4,
            centre,
            radii,
            gone,
        },
        Light::Beam {
            top,
            width,
            height,
            degrees,
            around,
            stops,
        } => Light::Beam {
            top,
            width,
            height,
            degrees,
            around,
            stops: stops.map(|(at, of, percent)| (at, of, percent / 4)),
        },
    };
    let gold = Light::Ellipse {
        of: Glow::Gold,
        percent: 60,
        centre: (0.76, 0.77),
        radii: (0.18, 0.15),
        gone: 1.0,
    };
    halo().into_iter().map(more).chain([gold]).collect()
}

impl Glow {
    pub fn rgb(self) -> Rgb {
        // The dark look's, in both.
        let aurora = |n: usize| Glass::get(Theme::Dark).aurora[n].rgb;
        match self {
            Glow::Emerald => aurora(0),
            Glow::Blue => aurora(1),
            Glow::Violet => aurora(2),
            Glow::Magenta => aurora(3),
            Glow::Mist => Rgb(0xD6, 0xEC, 0xFF),
            Glow::Gold => aurora(4),
        }
    }
}

/// How far out of focus the light is.
pub const HALO_SIGMA: f32 = 32.0;
/// The light round a card stays this close: it is gone after about 12 units.
pub const RIM_SIGMA: f32 = 4.5;

/// The card's own shape, moved down and out of focus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub paint: Paint,
    pub down: f32,
    pub sigma: f32,
    /// So much smaller than the card on each side.
    pub inside: f32,
}

/// The far one, then the near one.
pub fn shadows(theme: Theme) -> [Shadow; 2] {
    let g = Glass::get(theme);
    let (far, near) = match theme {
        Theme::Dark => (12.0, 6.0),
        Theme::Light => (14.0, 8.0),
    };
    let shadow = |paint, down, sigma, inside| Shadow {
        paint,
        down,
        sigma,
        inside,
    };
    [
        shadow(g.shadow_far, 30.0, 35.0, far),
        shadow(g.shadow_near, 10.0, 12.0, near),
    ]
}

/// A picture from Windows' own icon font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Look,
    Window,
    Hand,
    Mouse,
    Lock,
    Globe,
    Shield,
    Key,
    Robot,
    Bulb,
    Lightning,
    List,
    Warning,
    Close,
    Gear,
    Microphone,
    Muted,
    Send,
    Next,
    Opens,
    Stop,
    Copy,
    Delete,
    Edit,
    Pin,
    Pinned,
    Person,
    Tick,
    Less,
    More,
}

impl Icon {
    pub const ALL: [Icon; 30] = [
        Icon::Look,
        Icon::Window,
        Icon::Hand,
        Icon::Mouse,
        Icon::Lock,
        Icon::Globe,
        Icon::Shield,
        Icon::Key,
        Icon::Robot,
        Icon::Bulb,
        Icon::Lightning,
        Icon::List,
        Icon::Warning,
        Icon::Close,
        Icon::Gear,
        Icon::Microphone,
        Icon::Muted,
        Icon::Send,
        Icon::Next,
        Icon::Opens,
        Icon::Stop,
        Icon::Copy,
        Icon::Delete,
        Icon::Edit,
        Icon::Pin,
        Icon::Pinned,
        Icon::Person,
        Icon::Tick,
        Icon::Less,
        Icon::More,
    ];

    /// The same in "Segoe Fluent Icons" and "Segoe MDL2 Assets".
    pub fn code(self) -> u16 {
        match self {
            Icon::Look => 0xE890,
            Icon::Window => 0xE737,
            Icon::Hand => 0xE7C9,
            Icon::Mouse => 0xE962,
            Icon::Lock => 0xE72E,
            Icon::Globe => 0xE774,
            Icon::Shield => 0xEA18,
            Icon::Key => 0xE8D7,
            Icon::Robot => 0xE99A,
            Icon::Bulb => 0xEA80,
            Icon::Lightning => 0xE945,
            Icon::List => 0xE71D,
            Icon::Warning => 0xE7BA,
            Icon::Close => 0xE8BB,
            Icon::Gear => 0xE713,
            Icon::Microphone => 0xE720,
            Icon::Muted => 0xE74F,
            Icon::Send => 0xE74A,
            Icon::Next => 0xE72A,
            Icon::Opens => 0xE76C,
            Icon::Stop => 0xE71A,
            Icon::Copy => 0xE8C8,
            Icon::Delete => 0xE74D,
            Icon::Edit => 0xE70F,
            Icon::Pin => 0xE718,
            Icon::Pinned => 0xE840,
            Icon::Person => 0xE77B,
            Icon::Tick => 0xE73E,
            Icon::Less => 0xE738,
            Icon::More => 0xE710,
        }
    }
}

/// Whether a surface that is `normal` high needs its small measures on a
/// screen with `work` without the taskbar. Both at 96 DPI.
pub fn compact(normal: i32, work: i32) -> bool {
    normal + 24 > work
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_light_runs_by_itself_where_less_is_wanted() {
        let all = Facts {
            high_contrast: false,
            device: Device::Hardware,
            remote: false,
            battery_saver: false,
            transparency: true,
            animations: true,
            build: 26100,
            live_built: false,
        };
        assert!(lively(&all));
        let less: [fn(&mut Facts); 4] = [
            |f| f.animations = false,
            |f| f.battery_saver = true,
            |f| f.remote = true,
            |f| f.device = Device::Software,
        ];
        for change in less {
            let mut f = all;
            change(&mut f);
            assert!(!lively(&f), "{f:?}");
        }
    }

    #[test]
    fn it_is_still_where_less_is_wanted() {
        let all = Facts {
            high_contrast: false,
            device: Device::Hardware,
            remote: false,
            battery_saver: false,
            transparency: true,
            animations: true,
            build: 26100,
            live_built: false,
        };
        let less = |change: fn(&mut Facts)| {
            let mut f = all;
            change(&mut f);
            calm(&f)
        };
        assert_eq!(calm(&all), Calm::Full);
        assert_eq!(less(|f| f.battery_saver = true), Calm::Fades);
        assert_eq!(less(|f| f.transparency = false), Calm::Full);
        for change in [
            (|f| f.high_contrast = true) as fn(&mut Facts),
            |f| f.animations = false,
            |f| f.remote = true,
            |f| f.device = Device::Software,
            |f| f.device = Device::None,
        ] {
            assert_eq!(less(change), Calm::Still);
        }
    }

    const BEST: Facts = Facts {
        high_contrast: false,
        device: Device::Hardware,
        remote: false,
        battery_saver: false,
        transparency: true,
        animations: true,
        build: 26300,
        live_built: true,
    };

    #[test]
    fn a_computer_gets_the_look_it_can_show() {
        let painted = |halo, loops| Some(Look::Painted { halo, loops });
        let is = |change: fn(&mut Facts), want: Option<Look>| {
            let mut f = BEST;
            change(&mut f);
            assert_eq!(look(&f), want, "{f:?}");
        };
        is(|_| (), Some(Look::Live { loops: true }));
        is(|f| f.animations = false, Some(Look::Live { loops: false }));
        is(|f| f.live_built = false, painted(true, true));
        is(|f| f.build = 19045, painted(true, true));
        is(|f| f.transparency = false, painted(true, true));
        is(|f| f.battery_saver = true, painted(true, false));
        is(|f| f.device = Device::Software, painted(false, true));
        is(|f| f.remote = true, painted(false, false));
        is(|f| f.device = Device::None, None);
        // The user's own colours come before everything else.
        is(
            |f| {
                f.high_contrast = true;
                f.device = Device::None;
            },
            Some(Look::Plain),
        );
    }

    #[test]
    fn the_noise_is_the_same_each_time_and_even() {
        let one = grain(7);
        assert_eq!((one.len(), &one), (GRAIN * GRAIN, &grain(7)));
        assert_ne!(one, grain(8));
        assert!(one.iter().all(|v| u32::from(*v) <= STRONGEST));
        let mean = one.iter().map(|v| f64::from(*v)).sum::<f64>() / one.len() as f64;
        assert!((mean - 115.0).abs() < 4.0, "{mean}");
        assert!(one.iter().any(|v| *v < 10) && one.iter().any(|v| *v > 220));
    }

    #[test]
    fn gold_is_only_in_a_live_light_and_that_is_not_much_more() {
        let gold = |all: Vec<Light>| {
            let is = |l: &&Light| matches!(l, Light::Ellipse { of: Glow::Gold, .. });
            all.iter().filter(is).count()
        };
        assert_eq!((gold(halo()), gold(halo_live())), (0, 1));
        let percent = |l: &Light| match l {
            Light::Ellipse { percent, .. } => *percent,
            Light::Beam { stops, .. } => stops.iter().map(|s| s.2).max().unwrap(),
        };
        for (rest, more) in halo().iter().zip(&halo_live()) {
            assert!(percent(more) > 0 && percent(more) * 4 <= percent(rest), "{more:?}");
        }
    }

    #[test]
    fn a_pool_is_as_strong_as_the_brush_that_paints_it() {
        for (at, strong) in FALL {
            assert!((fall(at) - strong).abs() < 1e-6, "{at}");
        }
        assert!((fall(0.375) - 0.67).abs() < 1e-6);
        assert_eq!((fall(1.5), fall(9.0)), (0.0, 0.0));
        for theme in [Theme::Dark, Theme::Light] {
            // Only violet reaches the middle of the right edge that far down.
            let violet = pools(theme)[2];
            let at = card_at(theme, 1.0, 0.72);
            assert_ne!(at, Glass::get(theme).tint);
            let strong = fall((0.72 - violet.centre.1) / violet.radii.1);
            assert!(strong > 0.8, "{strong}");
        }
    }

    #[test]
    fn small_screens_get_small_measures() {
        // 1024 x 768 at 100 %, 1920 x 1080 at 150 %, 1024 x 768 at 150 %.
        for (work, fits) in [(720, true), (672, true), (464, false)] {
            assert_eq!(!compact(560, work), fits, "{work}");
        }
        assert!(!compact(440, 464));
        assert!(compact(441, 464));
    }
}
