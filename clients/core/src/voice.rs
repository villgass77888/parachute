//! What the user said, on its way to the brain: PCM16, 24 kHz, mono, kept in
//! memory only. No file, no log and no error text ever holds it.

use std::fmt;
use std::time::Duration;

/// Samples a second, as the wire has them (`media::MediaKind::AudioIn`).
pub const RATE: u32 = 24_000;
/// Bytes of one sample.
const SAMPLE: usize = 2;
/// One audio frame: 40 ms.
pub const CHUNK: usize = RATE as usize / 25 * SAMPLE;
/// The brain drops everything above 120 s, so a recording ends before that.
pub const LONGEST: Duration = Duration::from_secs(110);
/// A shorter press is a slip.
pub const SHORTEST: Duration = Duration::from_millis(300);

/// One utterance. Its samples are overwritten when it goes.
#[derive(PartialEq, Eq)]
pub struct Recording {
    pcm: Vec<u8>,
}

impl Default for Recording {
    fn default() -> Self {
        Recording {
            // All of it at once: a buffer that grows leaves copies behind.
            pcm: Vec::with_capacity(LONGEST.as_secs() as usize * RATE as usize * SAMPLE),
        }
    }
}

impl Recording {
    /// Add samples; what goes past [`LONGEST`] is left out. False: it is full.
    pub fn push(&mut self, pcm: &[u8]) -> bool {
        let room = self.pcm.capacity().min(Self::most()) - self.pcm.len();
        let whole = pcm.len() / SAMPLE * SAMPLE;
        self.pcm.extend_from_slice(&pcm[..whole.min(room)]);
        self.pcm.len() < Self::most()
    }

    /// Add silence, for what the device says was silent.
    pub fn push_silence(&mut self, samples: usize) -> bool {
        let room = Self::most() - self.pcm.len();
        self.pcm.resize(self.pcm.len() + (samples * SAMPLE).min(room), 0);
        self.pcm.len() < Self::most()
    }

    const fn most() -> usize {
        LONGEST.as_secs() as usize * RATE as usize * SAMPLE
    }

    pub fn length(&self) -> Duration {
        Duration::from_millis((self.pcm.len() / SAMPLE) as u64 * 1000 / u64::from(RATE))
    }

    /// The payloads of its audio frames, in order.
    pub fn chunks(&self) -> impl Iterator<Item = &[u8]> {
        self.pcm.chunks(CHUNK)
    }

    /// Nothing but zeros: the microphone is muted, or gives nothing.
    pub fn is_dead(&self) -> bool {
        self.pcm.iter().all(|b| *b == 0)
    }

    fn wipe(&mut self) {
        self.pcm.fill(0);
        // So that the compiler does not leave the writes out.
        std::hint::black_box(self.pcm.as_ptr());
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Its length, never what is in it.
impl fmt::Debug for Recording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Recording({} ms)", self.length().as_millis())
    }
}

/// How loud these samples are, 0 to 1, for a level on screen: -60 dB of full
/// scale is 0.
pub fn level(pcm: &[u8]) -> f32 {
    let samples = pcm
        .chunks_exact(SAMPLE)
        .map(|s| f64::from(i16::from_le_bytes([s[0], s[1]])));
    let (n, sum) = samples.fold((0u32, 0.0), |(n, sum), s| (n + 1, sum + s * s));
    if n == 0 || sum == 0.0 {
        return 0.0;
    }
    let db = 20.0 * ((sum / f64::from(n)).sqrt() / 32768.0).log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: usize, height: f64) -> Vec<u8> {
        (0..RATE as usize * ms / 1000)
            .flat_map(|i| {
                let s = (i as f64 * 440.0 * std::f64::consts::TAU / f64::from(RATE)).sin() * height;
                (s as i16).to_le_bytes()
            })
            .collect()
    }

    #[test]
    fn frames_are_forty_milliseconds_and_whole_samples() {
        let mut r = Recording::default();
        // Packets of a device: any length, and once half a sample too many.
        for part in tone(1010, 8000.0).chunks(882) {
            assert!(r.push(part));
        }
        assert!(r.push(&[1]), "half a sample is left out");
        let sizes: Vec<usize> = r.chunks().map(<[u8]>::len).collect();
        assert_eq!(CHUNK, 1920);
        assert_eq!((sizes.len(), sizes[0], sizes[25]), (26, 1920, 480));
        assert_eq!(r.length(), Duration::from_millis(1010));
        assert_eq!(r.chunks().flatten().copied().collect::<Vec<u8>>(), tone(1010, 8000.0));
    }

    #[test]
    fn it_ends_before_the_brain_would_drop_it() {
        let mut r = Recording::default();
        let at = r.pcm.as_ptr();
        let second = tone(1000, 100.0);
        for n in 1..=130 {
            assert_eq!(r.push(&second), n < 110, "second {n}");
        }
        assert_eq!(r.length(), LONGEST);
        assert!(!r.push_silence(100));
        assert_eq!(r.length(), LONGEST);
        assert_eq!(r.pcm.as_ptr(), at, "it never moved, so no copy was left behind");
    }

    #[test]
    fn nothing_shows_what_was_said_and_it_is_wiped() {
        let mut r = Recording::default();
        r.push(&tone(500, 8000.0));
        assert_eq!(format!("{r:?}"), "Recording(500 ms)");
        assert!(!r.is_dead());
        r.wipe();
        assert!(r.is_dead(), "all zeros");
        let mut muted = Recording::default();
        muted.push_silence(RATE as usize);
        assert!(muted.is_dead());
        assert_eq!(muted.length(), Duration::from_secs(1));
    }

    #[test]
    fn the_level_goes_from_silence_to_loud() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&tone(40, 0.0)), 0.0);
        let (quiet, loud) = (level(&tone(40, 330.0)), level(&tone(40, 32000.0)));
        assert!((0.25..0.40).contains(&quiet), "{quiet}");
        assert!(loud > 0.9 && loud <= 1.0, "{loud}");
    }
}
