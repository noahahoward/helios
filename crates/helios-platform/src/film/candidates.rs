//! Where to look first. A packed frame that is much larger than those at the same place of the neighbouring groups holds
//! something new, and that is known without unpacking anything.
use super::Sample;
use std::ops::Range;

/// So many groups on each side are compared with.
const GROUPS: usize = 4;
/// With fewer of them, the frames around a frame have to do.
const ENOUGH: usize = 3;
const AROUND: usize = 30;
/// At its start an encoder has not settled yet, and the first frames are large for no reason in the film.
const FIRST_SECONDS: f64 = 0.5;
/// Places closer than this are one.
const APART: f64 = 0.25;
/// Less above its peers than this is nothing.
const LEAST: f64 = 1.3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub at: f64,
    /// How many times as large as usual.
    pub score: f64,
}

/// An encoder stores frames out of order, so what made the jump may be shown this long before or after it.
const REACH: f64 = 0.25;

impl Candidate {
    /// The stretch of the film to unpack and look at.
    pub fn around(&self) -> Range<f64> {
        (self.at - REACH).max(0.0)..self.at + REACH
    }
}

/// The `most` places with the largest jumps, the largest first. `index` is in the order of the file.
pub fn candidates(index: &[Sample], most: usize) -> Vec<Candidate> {
    let mut starts: Vec<usize> = (0..index.len()).filter(|place| index[*place].is_whole).collect();
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    let first = index.iter().map(|sample| sample.at).fold(f64::INFINITY, f64::min);
    let mut all = vec![];
    for (group, &start) in starts.iter().enumerate() {
        let end = starts.get(group + 1).copied().unwrap_or(index.len());
        for place in start..end {
            let sample = index[place];
            if sample.at - first < FIRST_SECONDS {
                continue;
            }
            let score = sample.bytes as f64 / usual(index, &starts, group, place);
            if score >= LEAST {
                all.push(Candidate { at: sample.at, score });
            }
        }
    }
    all.sort_by(|one, other| other.score.total_cmp(&one.score));
    let mut best: Vec<Candidate> = vec![];
    for candidate in all {
        if best.len() == most {
            break;
        }
        if best.iter().all(|taken| (taken.at - candidate.at).abs() >= APART) {
            best.push(candidate);
        }
    }
    best
}

/// The middle size of the frames to compare this one with.
fn usual(index: &[Sample], starts: &[usize], group: usize, place: usize) -> f64 {
    let offset = place - starts[group];
    let near = group.saturating_sub(GROUPS)..(group + GROUPS + 1).min(starts.len());
    let mut sizes: Vec<u64> = near
        .filter(|other| *other != group)
        .filter_map(|other| {
            let at = starts[other] + offset;
            (at < starts.get(other + 1).copied().unwrap_or(index.len())).then(|| index[at].bytes)
        })
        .collect();
    if sizes.len() < ENOUGH {
        let around = &index[place.saturating_sub(AROUND)..(place + AROUND + 1).min(index.len())];
        sizes = around.iter().filter(|other| other.is_whole == index[place].is_whole).map(|other| other.bytes).collect();
    }
    sizes.sort_unstable();
    sizes.get(sizes.len() / 2).map_or(1.0, |middle| (*middle).max(1) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Groups of 12 at 30 frames a second: a large whole frame, and every fourth of the rest larger than the others.
    fn film(count: usize) -> Vec<Sample> {
        let bytes = |place: usize| {
            if place.is_multiple_of(12) {
                9000
            } else if place.is_multiple_of(4) {
                900
            } else {
                100
            }
        };
        (0..count).map(|place| Sample { at: place as f64 / 30.0, bytes: bytes(place), is_whole: place.is_multiple_of(12) }).collect()
    }

    #[test]
    fn a_steady_pattern_is_no_jump() {
        assert_eq!(candidates(&film(600), 5), []);
    }

    #[test]
    fn finds_the_jumps_the_largest_first() {
        let mut index = film(600);
        index[301].bytes = 2000;
        index[450].bytes = 500;
        index[3].bytes = 50_000; // at the start
        let found = candidates(&index, 5);
        assert_eq!(found.iter().map(|one| (one.at * 30.0).round() as u32).collect::<Vec<_>>(), [301, 450]);
        assert_eq!(found[0].score, 20.0);
        assert_eq!(candidates(&index, 1).len(), 1);
    }

    #[test]
    fn one_place_counts_once_and_a_single_group_will_do() {
        let mut index: Vec<_> = (0..300).map(|place| Sample { at: f64::from(place) / 30.0, bytes: 100, is_whole: place == 0 }).collect();
        (index[200].bytes, index[201].bytes) = (1000, 900);
        let found = candidates(&index, 5);
        assert_eq!((found.len(), found[0].at), (1, 200.0 / 30.0));
        assert_eq!(candidates(&[], 5), []);
    }
}
