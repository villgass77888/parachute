//! The glass look: which of its forms a computer gets, and the parts of it
//! that are only numbers (docs/windows-ui-design.md, sections 4.2 and 8.5).
//! `win/` finds out the facts and paints.

/// How a card is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// High contrast: the user's own colours, and nothing for show.
    Plain,
    /// Frost that Parachute paints itself.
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
    /// This Parachute can blur what is behind a card.
    pub live_built: bool,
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
pub enum Glow {
    /// #34D399
    Emerald,
    /// #6EE7B7
    Bright,
    /// #D1FAE5
    Mist,
    /// Only while something is live.
    Ember,
}

/// The light behind a card. All of it is blurred afterwards.
pub fn halo(live: bool) -> Vec<Light> {
    let ellipse = |of, percent, centre, radii, gone| Light::Ellipse {
        of,
        percent,
        centre,
        radii,
        gone,
    };
    let mut all = vec![
        ellipse(Glow::Emerald, 95, (0.18, 0.14), (0.40, 0.30), 0.72),
        ellipse(Glow::Mist, 45, (0.08, 0.36), (0.26, 0.24), 1.0),
        ellipse(Glow::Emerald, 45, (0.46, 0.08), (0.30, 0.16), 1.0),
        Light::Beam {
            top: 0.24,
            width: 0.64,
            height: 72.0,
            degrees: -32.0,
            around: 0.18,
            stops: [
                (0.0, Glow::Bright, 0),
                (0.30, Glow::Bright, 90),
                (0.58, Glow::Mist, 75),
                (1.0, Glow::Mist, 0),
            ],
        },
    ];
    if live {
        // 6 % from the right and 8 % from the bottom.
        all.push(ellipse(Glow::Ember, 70, (0.76, 0.77), (0.18, 0.15), 1.0));
    }
    all
}

/// Whether a surface that is `normal` high needs its small measures on a
/// screen with `work` without the taskbar. Both at 96 DPI.
pub fn compact(normal: i32, work: i32) -> bool {
    normal + 24 > work
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn ember_is_only_in_a_live_light() {
        let ember = |live| {
            let is = |l: &Light| matches!(l, Light::Ellipse { of: Glow::Ember, .. });
            halo(live).iter().filter(|l| is(l)).count()
        };
        assert_eq!((ember(false), ember(true)), (0, 1));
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
