//! Microphones give 44,100 or 48,000 samples a second, or 24,000 from headphones without a wire. The network knows only 16,000.
use crate::RATE;
use std::{borrow::Cow, f64::consts::PI};

/// How far a sample is looked for on both sides, in waves of the highest tone that stays.
const WAVES: f64 = 16.0;
/// A little below half the rate, so that nothing higher comes back as something lower.
const KEEPS: f64 = 0.94;

fn shared(one: u32, two: u32) -> u32 {
    if two == 0 { one } else { shared(two, one % two) }
}

/// The same sound with `RATE` samples a second. None if there are fewer to begin with: then the upper half of the voice is missing.
pub fn to_ours(samples: &[f32], rate: u32) -> Option<Cow<'_, [f32]>> {
    if rate == RATE {
        return Some(samples.into());
    }
    if !(RATE..=192_000).contains(&rate) {
        return None;
    }
    let (every, places) = ((rate / shared(rate, RATE)) as usize, (RATE / shared(rate, RATE)) as usize);
    let step = f64::from(rate) / f64::from(RATE);
    let reach = (WAVES * step).ceil() as isize;
    // Each new sample lies at one of a few places between two old ones, and for each place the weights are the same.
    let weights = |place: usize| -> Vec<f32> {
        let off = (place * every % places) as f64 / places as f64;
        let weight = |at: isize| {
            let away = (at as f64 - off) / step;
            let wave = if away.abs() < 1e-9 { KEEPS } else { (PI * KEEPS * away).sin() / (PI * away) };
            wave * (0.5 + 0.5 * (PI * away / (WAVES + 1.0)).cos()) / step
        };
        (-reach..=reach).map(|at| weight(at) as f32).collect()
    };
    let all: Vec<_> = (0..places).map(weights).collect();
    let many = samples.len() * places / every;
    let one = |at: usize| {
        let first = (at * every / places) as isize - reach;
        let value = |place: usize| usize::try_from(first + place as isize).ok().and_then(|place| samples.get(place)).copied().unwrap_or(0.0);
        all[at % places].iter().enumerate().map(|(place, weight)| weight * value(place)).sum()
    };
    Some((0..many).map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f64, rate: u32) -> Vec<f32> {
        (0..rate / 5).map(|at| (2.0 * PI * hertz * f64::from(at) / f64::from(rate)).sin() as f32 * 0.5).collect()
    }

    #[test]
    fn sounds_the_same_at_every_rate() {
        for rate in [22_050, 24_000, 44_100, 48_000, 96_000] {
            for hertz in [120.0, 1000.0, 4000.0, 6000.0] {
                let (made, wanted) = (tone(hertz, rate), tone(hertz, RATE));
                let made = to_ours(&made, rate).unwrap();
                assert!(made.len().abs_diff(wanted.len()) <= 1);
                let off = (100..wanted.len() - 100).map(|at| (made[at] - wanted[at]).abs()).fold(0.0, f32::max);
                assert!(off < 0.01, "{rate} {hertz}: {off}");
            }
            // What is too high for it is gone and not somewhere else.
            if rate > 22_050 {
                let high = tone(11_000.0, rate);
                let left = to_ours(&high, rate).unwrap()[100..3000].iter().fold(0f32, |most, value| most.max(value.abs()));
                assert!(left < 0.01, "{rate}: {left}");
            }
        }
        assert!(to_ours(&[0.0; 100], 8_000).is_none() && to_ours(&[0.0; 100], 0).is_none() && to_ours(&[], 48_000).unwrap().is_empty());
    }
}
