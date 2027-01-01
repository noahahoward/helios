//! Makes speech sound as through a bad microphone, by calculation. While the user reads aloud, Helios learns from copies like that as well,
//! so that it still knows them when the sound is bad. The copies exist in memory only.
use crate::{RATE, speaks};
use std::f64::consts::PI;

/// A bad microphone: what it lets through, whether it has a hump, and how much it hisses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Microphone {
    /// The lowest and the highest tone that get through, in hertz.
    pub from: f64,
    pub to: f64,
    /// So many decibels louder around 1800 hertz.
    pub hump: f64,
    /// So many decibels is the hiss below the speech.
    pub hiss: f32,
}

pub const MUFFLED: Microphone = Microphone { from: 150.0, to: 4000.0, hump: 0.0, hiss: 20.0 };
pub const CALL: Microphone = Microphone { from: 280.0, to: 3600.0, hump: 5.0, hiss: 15.0 };
const HUMP_AT: f64 = 1800.0;

/// One filter of the second order, as in the "Audio EQ Cookbook" of Robert Bristow-Johnson.
#[derive(Clone, Copy)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
}

impl Filter {
    fn of(hertz: f64, q: f64) -> (f64, f64) {
        let angle = 2.0 * PI * hertz / f64::from(RATE);
        (angle.cos(), angle.sin() / (2.0 * q))
    }
    fn norm(b: [f64; 3], a: [f64; 3]) -> Self {
        Self { b: b.map(|value| value / a[0]), a: [a[1] / a[0], a[2] / a[0]] }
    }
    fn low(hertz: f64, q: f64) -> Self {
        let (cos, alpha) = Self::of(hertz, q);
        Self::norm([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }
    fn high(hertz: f64, q: f64) -> Self {
        let (cos, alpha) = Self::of(hertz, q);
        Self::norm([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }
    fn peak(hertz: f64, q: f64, decibels: f64) -> Self {
        let (cos, alpha) = Self::of(hertz, q);
        let gain = 10f64.powf(decibels / 40.0);
        Self::norm([1.0 + alpha * gain, -2.0 * cos, 1.0 - alpha * gain], [1.0 + alpha / gain, -2.0 * cos, 1.0 - alpha / gain])
    }
    fn run(self, samples: &mut [f32]) {
        let (mut x, mut y) = ([0.0; 2], [0.0; 2]);
        for sample in samples {
            let now = f64::from(*sample);
            let out = self.b[0] * now + self.b[1] * x[0] + self.b[2] * x[1] - self.a[0] * y[0] - self.a[1] * y[1];
            (x, y) = ([now, x[0]], [out, y[0]]);
            *sample = out as f32;
        }
    }
}

fn through(samples: &mut [f32], microphone: &Microphone) {
    // Two of the second order make one of the fourth that is flat up to its edge.
    for q in [0.5412, 1.3066] {
        Filter::high(microphone.from, q).run(samples);
        Filter::low(microphone.to, q).run(samples);
    }
    if microphone.hump != 0.0 {
        Filter::peak(HUMP_AT, 1.0, microphone.hump).run(samples);
    }
}

/// The power of the pieces in which somebody speaks, so that pauses do not make the hiss quieter.
fn power(samples: &[f32]) -> f32 {
    let (powers, speaks) = speaks(samples);
    let (sum, many) = powers.iter().filter(|power| speaks(power)).fold((0.0, 0), |(sum, many), power| (sum + power, many + 1));
    sum / (many.max(1) * (RATE as usize / 50)) as f32
}

/// This speech, with `RATE` samples a second, as that microphone would give it. The same every time.
pub fn through_microphone(speech: &[f32], microphone: &Microphone) -> Vec<f32> {
    let mut out = speech.to_vec();
    through(&mut out, microphone);
    // Numbers that look random and are the same every time.
    let mut random = 0x2545_f491u32;
    let mut hiss: Vec<f32> = (0..out.len())
        .map(|_| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            (random as f32 / u32::MAX as f32) - 0.5
        })
        .collect();
    through(&mut hiss, microphone);
    let own = hiss.iter().map(|sample| sample * sample).sum::<f32>() / hiss.len().max(1) as f32;
    let wanted = power(&out) / 10f32.powf(microphone.hiss / 10.0);
    let scale = if own > 0.0 { (wanted / own).sqrt() } else { 0.0 };
    out.iter_mut().zip(&hiss).for_each(|(sample, hiss)| *sample += hiss * scale);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32) -> Vec<f32> {
        (0..RATE).map(|at| (2.0 * std::f32::consts::PI * hertz * at as f32 / RATE as f32).sin() * 0.3).collect()
    }
    fn rms(samples: &[f32]) -> f32 {
        (samples[1000..].iter().map(|sample| sample * sample).sum::<f32>() / (samples.len() - 1000) as f32).sqrt()
    }
    /// How many decibels louder this tone comes out, without the hiss.
    fn gain(hertz: f32, microphone: Microphone) -> f32 {
        let mut samples = tone(hertz);
        through(&mut samples, &microphone);
        20.0 * (rms(&samples) / rms(&tone(hertz))).log10()
    }

    #[test]
    fn lets_through_what_a_bad_microphone_would() {
        for microphone in [MUFFLED, CALL] {
            assert!(gain(60.0, microphone) < -20.0 && gain(7000.0, microphone) < -20.0, "{microphone:?}");
        }
        assert!(gain(1000.0, MUFFLED).abs() < 0.5);
        assert!((gain(1800.0, CALL) - 5.0).abs() < 0.5, "the hump: {}", gain(1800.0, CALL));
    }

    #[test]
    fn hisses_so_much_below_the_speech_and_always_the_same() {
        let speech = tone(1000.0);
        for microphone in [MUFFLED, CALL] {
            let mut clean = speech.clone();
            through(&mut clean, &microphone);
            let made = through_microphone(&speech, &microphone);
            let hiss: Vec<f32> = made.iter().zip(&clean).map(|(made, clean)| made - clean).collect();
            let below = 20.0 * (rms(&clean) / rms(&hiss)).log10();
            assert!((below - microphone.hiss).abs() < 0.5, "{below}");
            assert_eq!(through_microphone(&speech, &microphone), made);
        }
        assert!(through_microphone(&[0.0; 640], &MUFFLED).iter().all(|sample| *sample == 0.0), "silence stays silent");
    }
}
