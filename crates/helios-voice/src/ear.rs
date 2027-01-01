//! How loud it is, and whether somebody speaks. Speech is what stands out from the quietest moments of the last seconds: between
//! two words it is always quiet for a moment, while a fan never pauses.
use helios_core::tunables::UTTERANCE_PAUSE;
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
/// So much quieter than the user usually is, somebody is far away: in the next room, or on a television. To begin a sentence it takes more than
/// to go on with one, because people get quieter towards its end.
pub(crate) const FAR_TO_BEGIN: f32 = 12.0;
pub(crate) const FAR_TO_GO_ON: f32 = 20.0;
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
    /// The oldest of `recent` is still the room that was assumed before anything was heard.
    assumes: bool,
    /// How loud the user usually is, while whoever is much quieter does not count.
    usual: Option<f32>,
    /// How loud every piece of speech was since this was asked for.
    levels: Vec<f32>,
}

impl Default for Ear {
    fn default() -> Self {
        Self {
            recent: [(ROOM, MEMORY)].into(),
            remembered: MEMORY,
            shown: 0.0,
            voiced: Duration::ZERO,
            silent: Duration::ZERO,
            usual: None,
            levels: vec![],
            assumes: true,
        }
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
        let far = if self.silent < UTTERANCE_PAUSE && !self.levels.is_empty() { FAR_TO_GO_ON } else { FAR_TO_BEGIN };
        if level >= quietest + STANDS_OUT && self.usual.is_none_or(|usual| level >= usual - far) {
            self.levels.push(level);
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
            self.assumes = false;
        }
        let height = ((level - SHOWN.0) / (SHOWN.1 - SHOWN.0)).clamp(0.0, 1.0);
        self.shown = height.max(self.shown - FALLS);
    }

    /// While the user's usual loudness is given here, what is much quieter than that is not speech.
    pub fn set_usual(&mut self, usual: Option<f32>) {
        self.usual = usual;
    }
    /// How loud the speech was since the last `take_level`, in decibels. None if there was none.
    pub fn level(&self) -> Option<f32> {
        let mut levels = self.levels.clone();
        levels.sort_by(f32::total_cmp);
        // The loud parts. How many quiet ones there are depends on the words.
        levels.get(levels.len() * 3 / 4).copied()
    }
    pub fn take_level(&mut self) -> Option<f32> {
        let level = self.level();
        self.levels.clear();
        level
    }
    /// So many decibels is this above the quietest moment of late.
    pub fn above_noise(&self, level: f32) -> f32 {
        level - self.recent.iter().skip(usize::from(self.assumes)).map(|(level, _)| *level).fold(0.0, f32::min)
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

    /// People who yell in the next room while the user says nothing, and while the user speaks.
    #[test]
    fn whoever_is_far_away_is_not_heard() {
        let mut ear = Ear::default();
        ear.hear(&tone(-55.0, 3_000));
        let yelling = |ear: &mut Ear| {
            for _ in 0..5 {
                ear.hear(&tone(-42.0, 300));
                ear.hear(&tone(-55.0, 100));
            }
        };
        yelling(&mut ear);
        assert!(ear.voiced() > Duration::ZERO, "nobody knows yet how loud the user is");
        ear.hear(&tone(-55.0, 800));
        ear.set_usual(Some(-24.0));
        ear.take_level();
        yelling(&mut ear);
        assert_eq!((ear.voiced(), ear.take_level()), (Duration::ZERO, None));
        // A sentence that gets quieter towards its end, and then only the others.
        ear.hear(&tone(-24.0, 600));
        ear.hear(&tone(-40.0, 200));
        assert_eq!(ear.voiced(), Duration::from_millis(800));
        yelling(&mut ear);
        ear.hear(&tone(-55.0, 800));
        assert!(ear.silent() >= GAP, "the sentence is over although they go on");
        let level = ear.take_level().unwrap();
        assert!((level + 24.0).abs() < 0.5 && (ear.above_noise(level) - 31.0).abs() < 0.5, "{level}");
    }

    /// Syllables of different loudness with gaps between them, in tones that a telephone lets through.
    fn speech_like() -> Vec<f32> {
        let loudness = [-20.0f32, -26.0, -17.0, -30.0, -22.0, -24.0, -19.0, -28.0];
        let syllable = |(number, decibels): (usize, &f32)| {
            let height = 10f32.powf(decibels / 20.0);
            (0..3_200).map(move |at| {
                let time = at as f32 / 16_000.0;
                let tones: f32 = [310.0, 730.0, 1450.0, 2600.0].iter().map(|hertz| (std::f32::consts::TAU * hertz * time).sin()).sum();
                let shape = (std::f32::consts::PI * at as f32 / 3_200.0).sin();
                if number % 4 == 3 && at > 1_600 { 0.0 } else { tones * height * shape * 0.7 }
            })
        };
        let pause = || std::iter::repeat_n(0.0, 16_000);
        pause().chain(loudness.iter().enumerate().flat_map(syllable)).chain(pause()).collect()
    }

    /// What the ear finds through a microphone that hisses so many decibels below the speech: how far the speech is above the noise.
    fn above_noise_with_hiss(hiss: f32) -> f32 {
        use helios_voiceprint::worse::{MUFFLED, Microphone, through_microphone};
        let samples = through_microphone(&speech_like(), &Microphone { hiss, ..MUFFLED });
        let mut ear = Ear::default();
        // The room before anybody speaks, so that the ear knows its noise, then the sentence and a short rest.
        ear.hear(&Clip { rate: 16_000, samples: samples[..16_000].to_vec() });
        ear.hear(&Clip { rate: 16_000, samples: samples[..16_000].to_vec() });
        ear.hear(&Clip { rate: 16_000, samples: samples[..16_000].to_vec() });
        ear.take_level();
        ear.hear(&Clip { rate: 16_000, samples: samples[16_000..samples.len() - 4_800].to_vec() });
        let level = ear.take_level().expect("speech");
        ear.above_noise(level)
    }

    /// Where voices can no longer be told apart, and where they still can, as it was measured (docs/findings/voiceprint.md).
    #[test]
    fn the_line_for_a_poor_microphone_lies_between_the_measured_ones() {
        let (awful, fair) = (above_noise_with_hiss(9.0), above_noise_with_hiss(18.0));
        println!("hiss 9 dB below: {awful:.1}, hiss 18 dB below: {fair:.1}");
        assert!(awful < crate::control::CLEAR - 1.0 && fair > crate::control::CLEAR + 1.0, "{awful:.1} {fair:.1}");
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
