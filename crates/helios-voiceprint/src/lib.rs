//! Tells whether somebody who speaks is a person it has heard before. It turns speech into a voiceprint, a list of 256 numbers that says
//! how a voice sounds and nothing of what was said, and compares two of them. The model is WeSpeaker ResNet34-LM
//! (<https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM>, CC-BY-4.0), run here without any library.
#![forbid(unsafe_code)]
mod bands;
mod file;
mod net;
mod rate;
pub mod worse;

pub use net::Net;

/// Samples per second that the network knows.
pub const RATE: u32 = 16_000;
/// With less speech than this, strangers sound like the user too often to say anything.
pub const LEAST: f32 = 1.5;
/// The speech is looked for in pieces of 20 ms.
const PIECE: usize = RATE as usize / 50;
/// More of it changes nothing but the time it takes.
const MOST: usize = 8 * RATE as usize;

/// How somebody sounds. Its length is one, so that two can be compared at once.
#[derive(Debug, Clone, PartialEq)]
pub struct Voiceprint(Vec<f32>);

impl Voiceprint {
    /// None if it is no voiceprint, for one that was read from a file.
    pub fn new(values: Vec<f32>) -> Option<Self> {
        let length = values.iter().map(|value| value * value).sum::<f32>().sqrt();
        (values.len() == net::PRINT && length.is_finite() && length > 1e-6).then(|| Self(values.into_iter().map(|value| value / length).collect()))
    }

    pub fn values(&self) -> &[f32] {
        &self.0
    }

    /// From -1 to 1. Different people are around 0.1, the same person mostly above 0.5.
    pub fn likeness(&self, other: &Self) -> f32 {
        self.0.iter().zip(&other.0).map(|(one, two)| one * two).sum()
    }

    /// What several of the same person have in common.
    pub fn of_all(prints: &[Self]) -> Option<Self> {
        Self::new((0..net::PRINT).map(|place| prints.iter().map(|print| print.0[place]).sum()).collect())
    }
}

/// How somebody sounds, well and through a bad microphone. One voiceprint for each, and the most alike counts. An old profile has only one.
#[derive(Debug, Clone, PartialEq)]
pub struct Known(Vec<Voiceprint>);

impl Known {
    /// None if there is nothing to compare with.
    pub fn new(prints: Vec<Voiceprint>) -> Option<Self> {
        (!prints.is_empty()).then_some(Self(prints))
    }

    pub fn prints(&self) -> &[Voiceprint] {
        &self.0
    }

    pub fn likeness(&self, other: &Voiceprint) -> f32 {
        self.0.iter().map(|print| print.likeness(other)).fold(-1.0, f32::max)
    }
}

/// The power of every 20 ms, and which of them are speech: what is much quieter than the loudest is a pause.
fn speaks(samples: &[f32]) -> (Vec<f32>, impl Fn(&f32) -> bool) {
    /// 30 dB below the loudest.
    const QUIET: f32 = 1e-3;
    let powers: Vec<f32> = samples.as_chunks::<PIECE>().0.iter().map(|piece| piece.iter().map(|sample| sample * sample).sum::<f32>()).collect();
    // The loudest twentieth, so that a click is not taken for the voice.
    let mut sorted = powers.clone();
    sorted.sort_by(f32::total_cmp);
    let loud = sorted.get((sorted.len() * 19 / 20).min(sorted.len().saturating_sub(1))).copied().unwrap_or(f32::INFINITY);
    (powers, move |power: &f32| *power > loud * QUIET && *power > 1e-6)
}

/// The part in which somebody speaks, and for how many seconds.
fn speech(samples: &[f32]) -> (&[f32], f32) {
    let (powers, speaks) = speaks(samples);
    let (Some(first), Some(last)) = (powers.iter().position(&speaks), powers.iter().rposition(&speaks)) else { return (&[], 0.0) };
    let seconds = powers.iter().filter(|power| speaks(power)).count() as f32 / 50.0;
    (&samples[first * PIECE..(last + 1) * PIECE], seconds)
}

/// The middle of the speech in these samples, with `RATE` samples a second. None if that is too little to tell.
fn middle(samples: &[f32], rate: u32) -> Option<Vec<f32>> {
    let samples = rate::to_ours(samples, rate)?;
    let (speech, seconds) = speech(&samples);
    if seconds < LEAST {
        return None;
    }
    // The middle of a long one. People get quieter towards the end.
    let from = speech.len().saturating_sub(MOST) / 2;
    Some(speech[from..speech.len().min(from + MOST)].to_vec())
}

fn of(net: &Net, speech: &[f32]) -> Option<Voiceprint> {
    Voiceprint::new(net.run(&bands::of(speech)))
}

/// The voiceprint of what is said in these samples, of which there are `rate` in a second. None if that is too little to tell.
pub fn print(net: &Net, samples: &[f32], rate: u32) -> Option<Voiceprint> {
    of(net, &middle(samples, rate)?)
}

/// The same as it is, through a muffled microphone and as in a telephone call, for learning. Where the speech is, is found on the good
/// sound, so that the hiss that is added does not count as speech.
pub fn prints(net: &Net, samples: &[f32], rate: u32) -> Option<[Voiceprint; 3]> {
    let speech = middle(samples, rate)?;
    let worse = |microphone| of(net, &worse::through_microphone(&speech, &microphone));
    Some([of(net, &speech)?, worse(worse::MUFFLED)?, worse(worse::CALL)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn print_of(place: usize) -> Voiceprint {
        Voiceprint::new((0..net::PRINT).map(|at| if at == place { 2.0 } else { 0.0 }).collect()).unwrap()
    }

    #[test]
    fn compares() {
        assert_eq!(print_of(1).likeness(&print_of(1)), 1.0);
        assert_eq!(print_of(1).likeness(&print_of(2)), 0.0);
        let both = Voiceprint::of_all(&[print_of(1), print_of(2)]).unwrap();
        assert!((both.likeness(&print_of(1)) - 0.5f32.sqrt()).abs() < 1e-6);
        for broken in [vec![], vec![0.0; net::PRINT], vec![f32::NAN; net::PRINT], vec![1.0; 3]] {
            assert!(Voiceprint::new(broken).is_none());
        }
        assert!(Voiceprint::of_all(&[]).is_none());
    }

    #[test]
    fn of_several_prints_the_most_alike_counts() {
        let known = Known::new(vec![print_of(1), print_of(2), print_of(3)]).unwrap();
        for place in 1..=3 {
            assert_eq!(known.likeness(&print_of(place)), 1.0);
        }
        assert_eq!(known.likeness(&print_of(4)), 0.0);
        assert!(Known::new(vec![]).is_none());
    }

    #[test]
    fn pauses_are_no_speech() {
        let rate = RATE as usize;
        let tone = |seconds: f32| (0..(rate as f32 * seconds) as usize).map(|at| (at as f32 * 0.1).sin() * 0.2);
        let hush = |seconds: f32| (0..(rate as f32 * seconds) as usize).map(|at| (at as f32 * 0.1).sin() * 0.001);
        let said: Vec<f32> = hush(1.0).chain(tone(1.0)).chain(hush(0.5)).chain(tone(1.0)).chain(hush(2.0)).collect();
        let (part, seconds) = speech(&said);
        assert!((seconds - 2.0).abs() < 0.05 && (part.len() as f32 / rate as f32 - 2.5).abs() < 0.05, "{seconds} {}", part.len());
        assert_eq!(speech(&vec![0.0; rate]).1, 0.0);
        assert_eq!(speech(&[]).1, 0.0);
    }
}
