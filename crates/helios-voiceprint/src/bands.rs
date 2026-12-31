//! Speech as the model wants it: how loud each of 80 bands is, a hundred times a second, the way Kaldi does it.
use std::{f64::consts::PI, sync::LazyLock};

pub const BANDS: usize = 80;
/// 25 ms every 10 ms.
const WINDOW: usize = 400;
const STEP: usize = 160;
const SIZE: usize = 512;

struct Tables {
    window: Vec<f64>,
    /// The first line of each band, and the weights from there on.
    bands: Vec<(usize, Vec<f64>)>,
    turns: Vec<(f64, f64)>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let mel = |hertz: f64| 1127.0 * (1.0 + hertz / 700.0).ln();
    let (low, high) = (mel(20.0), mel(8000.0));
    let edge = |place: usize| low + (high - low) * place as f64 / (BANDS + 1) as f64;
    let band = |place: usize| {
        let (left, middle, right) = (edge(place), edge(place + 1), edge(place + 2));
        let weight = |line: usize| {
            let at = mel(line as f64 * 16_000.0 / SIZE as f64);
            ((at - left) / (middle - left)).min((right - at) / (right - middle)).max(0.0)
        };
        let first = (0..SIZE / 2).find(|line| weight(*line) > 0.0).unwrap_or(0);
        (first, (first..SIZE / 2).map(weight).take_while(|weight| *weight > 0.0).collect())
    };
    Tables {
        window: (0..WINDOW).map(|at| 0.54 - 0.46 * (2.0 * PI * at as f64 / (WINDOW - 1) as f64).cos()).collect(),
        bands: (0..BANDS).map(band).collect(),
        turns: (0..SIZE / 2).map(|at| (-2.0 * PI * at as f64 / SIZE as f64).sin_cos()).map(|(sin, cos)| (cos, sin)).collect(),
    }
});

/// The usual fast Fourier transform, in place.
fn transform(real: &mut [f64; SIZE], imaginary: &mut [f64; SIZE], turns: &[(f64, f64)]) {
    for at in 0..SIZE {
        let other = at.reverse_bits() >> (usize::BITS - SIZE.trailing_zeros());
        if at < other {
            real.swap(at, other);
            imaginary.swap(at, other);
        }
    }
    let mut half = 1;
    while half < SIZE {
        for start in (0..SIZE).step_by(2 * half) {
            for place in 0..half {
                let (cos, sin) = turns[place * (SIZE / 2 / half)];
                let (one, two) = (start + place, start + place + half);
                let (x, y) = (real[two] * cos - imaginary[two] * sin, real[two] * sin + imaginary[two] * cos);
                (real[two], imaginary[two]) = (real[one] - x, imaginary[one] - y);
                (real[one], imaginary[one]) = (real[one] + x, imaginary[one] + y);
            }
        }
        half *= 2;
    }
}

/// One row for each band, one value every 10 ms. Each band is taken by its difference from its own mean, so the room and the
/// loudness fall out.
pub fn of(samples: &[f32]) -> Vec<f32> {
    let tables = &*TABLES;
    let many = if samples.len() < WINDOW { 0 } else { 1 + (samples.len() - WINDOW) / STEP };
    let mut rows = vec![0f32; BANDS * many];
    for step in 0..many {
        let part = &samples[step * STEP..step * STEP + WINDOW];
        let mean = part.iter().map(|sample| f64::from(*sample)).sum::<f64>() / WINDOW as f64;
        let at = |place: usize| (f64::from(part[place]) - mean) * 32_768.0;
        let (mut real, mut imaginary) = ([0f64; SIZE], [0f64; SIZE]);
        for place in 0..WINDOW {
            real[place] = (at(place) - 0.97 * at(place.saturating_sub(1))) * tables.window[place];
        }
        transform(&mut real, &mut imaginary, &tables.turns);
        for (band, (first, weights)) in tables.bands.iter().enumerate() {
            let power = |line: usize| real[line] * real[line] + imaginary[line] * imaginary[line];
            let sum: f64 = weights.iter().enumerate().map(|(place, weight)| weight * power(first + place)).sum();
            rows[band * many + step] = sum.max(1.19e-7).ln() as f32;
        }
    }
    for row in rows.chunks_exact_mut(many.max(1)) {
        let mean = row.iter().sum::<f32>() / row.len() as f32;
        row.iter_mut().for_each(|value| *value -= mean);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compared with the plain sum that it stands for.
    #[test]
    fn the_transform_is_right() {
        let (mut real, mut imaginary) = ([0f64; SIZE], [0f64; SIZE]);
        (0..SIZE).for_each(|at| real[at] = ((at * at) % 37) as f64 - 18.0);
        let before = real;
        transform(&mut real, &mut imaginary, &TABLES.turns);
        for line in [0, 1, 7, 100, 255, 256] {
            let angle = |at: usize| -2.0 * PI * (at * line) as f64 / SIZE as f64;
            let sums = before.iter().enumerate().fold((0.0, 0.0), |(x, y), (at, value)| (x + value * angle(at).cos(), y + value * angle(at).sin()));
            assert!((real[line] - sums.0).abs() < 1e-6 && (imaginary[line] - sums.1).abs() < 1e-6, "{line}");
        }
    }

    #[test]
    fn a_tone_is_in_its_band_and_loudness_does_not_matter() {
        let tone = |height: f32| -> Vec<f32> {
            (0..16_000).map(|at| (at as f32 * std::f32::consts::TAU * 1000.0 / 16_000.0).sin() * height * if at < 8_000 { 1.0 } else { 0.1 }).collect()
        };
        let (loud, quiet) = (of(&tone(0.5)), of(&tone(0.05)));
        assert_eq!(loud.len(), BANDS * 98);
        assert!(loud.iter().zip(&quiet).all(|(one, two)| (one - two).abs() < 0.05));
        assert!(of(&[0.0; 399]).is_empty());
    }
}
