//! How loud it is, and whether somebody speaks. Speech is what stands out from the quietest moments of the last seconds: between
//! two words it is always quiet for a moment, while a fan never pauses.
use helios_platform::Clip;
use std::{collections::VecDeque, time::Duration};

/// Everything here is in decibels. 0 is as loud as it gets.
const SILENCE: f32 = -60.0;
/// What a room sounds like before anything was heard.
const ROOM: f32 = -50.0;
/// So much louder than the room is speech.
const STANDS_OUT: f32 = 10.0;
const MEMORY: Duration = Duration::from_secs(3);
/// So short a gap does not interrupt somebody.
const GAP: Duration = Duration::from_millis(150);
/// The orb: nothing below, full above.
const SHOWN: (f32, f32) = (-50.0, -12.0);
/// How much of its height the orb loses in 20 ms.
const FALLS: f32 = 0.08;

pub struct Ear {
    recent: VecDeque<(f32, Duration)>,
    remembered: Duration,
    shown: f32,
    voiced: Duration,
    silent: Duration,
}

impl Default for Ear {
    fn default() -> Self {
        Self { recent: [(ROOM, MEMORY)].into(), remembered: MEMORY, shown: 0.0, voiced: Duration::ZERO, silent: Duration::ZERO }
    }
}

impl Ear {
    pub fn hear(&mut self, clip: &Clip) {
        // The system hands over up to a tenth of a second at once, which is too coarse.
        let size = (clip.rate as usize / 50).max(1);
        for piece in clip.samples.chunks(size) {
            self.piece(piece, Duration::from_secs_f64(piece.len() as f64 / f64::from(clip.rate.max(1))));
        }
    }

    fn piece(&mut self, samples: &[f32], lasts: Duration) {
        let power = samples.iter().map(|sample| f64::from(*sample).powi(2)).sum::<f64>() / samples.len().max(1) as f64;
        // Broken samples count as silence.
        let level = if power.is_finite() { (10.0 * power.log10()) as f32 } else { SILENCE }.clamp(SILENCE, 0.0);
        let quietest = self.recent.iter().map(|(level, _)| *level).fold(0.0, f32::min);
        if level >= quietest + STANDS_OUT {
            self.voiced += lasts;
            self.silent = Duration::ZERO;
        } else {
            self.silent += lasts;
            if self.silent > GAP {
                self.voiced = Duration::ZERO;
            }
        }
        self.recent.push_back((level, lasts));
        self.remembered += lasts;
        while let Some((_, oldest)) = self.recent.front()
            && self.remembered - *oldest >= MEMORY
        {
            self.remembered -= *oldest;
            self.recent.pop_front();
        }
        let height = ((level - SHOWN.0) / (SHOWN.1 - SHOWN.0)).clamp(0.0, 1.0);
        self.shown = height.max(self.shown - FALLS);
    }

    /// For the orb, from 0 to 1. Rises at once and sinks slowly.
    pub fn loudness(&self) -> f32 {
        self.shown.max(0.0)
    }
    /// How long somebody has been speaking without a real gap.
    pub fn voiced(&self) -> Duration {
        self.voiced
    }
    /// How long nobody has.
    pub fn silent(&self) -> Duration {
        self.silent
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tone of this loudness in decibels.
    pub fn tone(level: f32, ms: u32) -> Clip {
        let height = 10f32.powf(level / 20.0) * 2f32.sqrt();
        let wave = |i| (i as f32 * std::f32::consts::TAU / 80.0).sin() * height;
        Clip { rate: 16_000, samples: (0..16 * ms).map(wave).collect() }
    }

    #[test]
    fn loudness_is_between_0_and_1() {
        let loudness = |level| {
            let mut ear = Ear::default();
            ear.hear(&tone(level, 20));
            ear.loudness()
        };
        assert_eq!((loudness(-80.0), loudness(-3.0)), (0.0, 1.0));
        assert!((loudness(-31.0) - 0.5).abs() < 0.02, "{}", loudness(-31.0));
        let mut ear = Ear::default();
        ear.hear(&Clip { rate: 16_000, samples: vec![f32::NAN; 320] });
        ear.hear(&Clip::default());
        assert_eq!(ear.loudness(), 0.0);
    }

    #[test]
    fn the_orb_sinks_slowly() {
        let mut ear = Ear::default();
        ear.hear(&tone(-3.0, 20));
        ear.hear(&tone(-80.0, 100));
        assert!(ear.loudness() > 0.4 && ear.loudness() < 0.8, "{}", ear.loudness());
        ear.hear(&tone(-80.0, 300));
        assert_eq!(ear.loudness(), 0.0);
    }

    #[test]
    fn hears_when_somebody_speaks() {
        let mut ear = Ear::default();
        ear.hear(&tone(-55.0, 500));
        assert_eq!(ear.voiced(), Duration::ZERO);
        ear.hear(&tone(-25.0, 300));
        ear.hear(&tone(-55.0, 100));
        ear.hear(&tone(-25.0, 300));
        assert_eq!((ear.voiced(), ear.silent()), (Duration::from_millis(600), Duration::ZERO), "a gap between words");
        ear.hear(&tone(-55.0, 700));
        assert_eq!((ear.voiced(), ear.silent()), (Duration::ZERO, Duration::from_millis(700)));
    }

    /// A fan that starts must not keep Helios listening for a minute.
    #[test]
    fn steady_noise_is_not_speech() {
        let mut ear = Ear::default();
        ear.hear(&tone(-35.0, 2_000));
        assert!(ear.voiced() > Duration::ZERO, "nobody can know it yet");
        ear.hear(&tone(-35.0, 2_000));
        assert_eq!(ear.voiced(), Duration::ZERO);
        ear.hear(&tone(-20.0, 200));
        assert_eq!(ear.voiced(), Duration::from_millis(200), "louder than the fan");
    }

    /// Echo removal of the system hands over pure zeros. A whisper of noise after them is not speech.
    #[test]
    fn silence_has_a_bottom() {
        let mut ear = Ear::default();
        ear.hear(&Clip { rate: 16_000, samples: vec![0.0; 16_000 * 4] });
        ear.hear(&tone(-52.0, 200));
        assert_eq!(ear.voiced(), Duration::ZERO);
    }
}
