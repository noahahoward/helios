//! What happens in a film, worked out from its small frames and its sound. `Watch` boils each frame down to a `Look`, so that
//! a long film does not stay in memory, and everything else reads the looks.
use super::{SOUND_RATE, Small};
use std::{collections::BTreeMap, ops::Range};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    Red,
    Green,
    Blue,
    Yellow,
    White,
    Black,
    Orange,
    Purple,
    Pink,
}

impl Colour {
    pub const ALL: [Colour; 9] =
        [Colour::Red, Colour::Green, Colour::Blue, Colour::Yellow, Colour::White, Colour::Black, Colour::Orange, Colour::Purple, Colour::Pink];

    pub fn name(self) -> &'static str {
        ["red", "green", "blue", "yellow", "white", "black", "orange", "purple", "pink"][self as usize]
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|colour| colour.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The name of a pixel. None for greys, browns and what lies between.
    fn of(luma: u8, blue: u8, red: u8) -> Option<Self> {
        // BT.709, full range.
        let (y, cb, cr) = (f32::from(luma), f32::from(blue) - 128.0, f32::from(red) - 128.0);
        let rgb = [y + 1.5748 * cr, y - 0.1873 * cb - 0.4681 * cr, y + 1.8556 * cb].map(|part| (part / 255.0).clamp(0.0, 1.0));
        let [r, g, b] = rgb;
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let span = most - least;
        let strength = if most > 0.0 { span / most } else { 0.0 };
        if most < 0.17 {
            return Some(Self::Black);
        }
        if strength < 0.15 {
            return (most > 0.82).then_some(Self::White);
        }
        let hue = 60.0
            * if most == r {
                ((g - b) / span).rem_euclid(6.0)
            } else if most == g {
                (b - r) / span + 2.0
            } else {
                (r - g) / span + 4.0
            };
        if most > 0.7 && strength < 0.65 && !(20.0..300.0).contains(&hue) {
            return Some(Self::Pink);
        }
        if strength < 0.45 || most < 0.3 {
            return None;
        }
        match hue {
            h if !(14.0..335.0).contains(&h) => Some(Self::Red),
            h if h < 42.0 => Some(Self::Orange),
            h if h < 70.0 => Some(Self::Yellow),
            h if (80.0..170.0).contains(&h) => Some(Self::Green),
            h if (190.0..255.0).contains(&h) => Some(Self::Blue),
            h if (255.0..295.0).contains(&h) => Some(Self::Purple),
            h if h >= 295.0 => Some(Self::Pink),
            _ => None,
        }
    }
}

/// What is left of one frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    pub at: f64,
    /// The share of the picture in each colour, in the order of `Colour::ALL`.
    pub shares: [f32; 9],
    /// From 0, all black, to 1.
    pub brightness: f32,
    /// How much moved: the share of the picture that differs from the frame before.
    pub moved: f32,
    /// The same against the frame two before.
    pub moved_two: f32,
}

/// So many levels of 255 make a pixel another one. Less is noise of the encoder.
const CHANGED: u8 = 20;

fn difference(one: &Small, other: &Small) -> f32 {
    if (one.width, one.height) != (other.width, other.height) || one.luma.is_empty() {
        return 1.0;
    }
    let width = one.width;
    let changed = (0..one.luma.len())
        .filter(|&place| {
            let pair = place / width / 2 * width + place % width / 2 * 2;
            let far = |a: &[u8], b: &[u8], at: usize| a.get(at).zip(b.get(at)).is_some_and(|(a, b)| a.abs_diff(*b) > CHANGED);
            far(&one.luma, &other.luma, place) || far(&one.colour, &other.colour, pair) || far(&one.colour, &other.colour, pair + 1)
        })
        .count();
    changed as f32 / one.luma.len() as f32
}

fn look(frame: &Small) -> Look {
    let mut shares = [0u32; 9];
    let (across, down) = (frame.width / 2, frame.height / 2);
    for y in 0..down {
        for x in 0..across {
            let at = 2 * y * frame.width + 2 * x;
            let pair = 2 * (y * across + x);
            let sum: u32 = [at, at + 1, at + frame.width, at + frame.width + 1].iter().map(|&place| u32::from(frame.luma[place])).sum();
            if let Some(colour) = Colour::of((sum / 4) as u8, frame.colour[pair], frame.colour[pair + 1]) {
                shares[colour as usize] += 1;
            }
        }
    }
    let cells = (across * down).max(1) as f32;
    let light: u64 = frame.luma.iter().map(|&value| u64::from(value)).sum();
    let brightness = light as f32 / (255.0 * frame.luma.len().max(1) as f32);
    Look { at: frame.at, shares: shares.map(|count| count as f32 / cells), brightness, moved: 0.0, moved_two: 0.0 }
}

#[derive(Default)]
struct Part {
    looks: Vec<Look>,
    /// The first and the last two frames, to compare across the border to the parts beside.
    first: Vec<Small>,
    last: Vec<Small>,
}

/// Takes the frames of a scan, part by part and in order of time within each.
#[derive(Default)]
pub struct Watch(BTreeMap<usize, Part>);

impl Watch {
    pub fn add(&mut self, part: usize, frame: Small) {
        let part = self.0.entry(part).or_default();
        let mut look = look(&frame);
        if let Some(before) = part.last.last() {
            look.moved = difference(before, &frame);
        }
        if part.last.len() == 2 {
            look.moved_two = difference(&part.last[0], &frame);
        }
        part.looks.push(look);
        if part.first.len() < 2 {
            part.first.push(frame.clone());
        }
        part.last.push(frame);
        if part.last.len() > 2 {
            part.last.remove(0);
        }
    }

    /// All looks in order of time.
    pub fn finish(self) -> Vec<Look> {
        let mut parts: Vec<Part> = self.0.into_values().collect();
        parts.sort_by(|one, other| one.looks[0].at.total_cmp(&other.looks[0].at));
        let mut before: Vec<Small> = vec![];
        let mut all = vec![];
        for mut part in parts {
            if let Some(last) = before.last() {
                part.looks[0].moved = difference(last, &part.first[0]);
                if before.len() == 2 {
                    part.looks[0].moved_two = difference(&before[0], &part.first[0]);
                }
                if let Some(second) = part.first.get(1) {
                    part.looks[1].moved_two = difference(last, second);
                }
            }
            before.append(&mut part.last);
            before.drain(..before.len().saturating_sub(2));
            all.append(&mut part.looks);
        }
        all
    }
}

/// A stretch of the film: its first and last frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

/// The stretches of frames that are all like this, at least `least` seconds long.
fn stretches(looks: &[Look], least: f64, is: impl Fn(&Look) -> bool) -> Vec<Span> {
    let spans = looks.chunk_by(|one, other| is(one) == is(other)).filter(|run| is(&run[0]));
    spans.map(|run| Span { from: run[0].at, to: run[run.len() - 1].at }).filter(|span| span.to - span.from >= least).collect()
}

/// Where this colour fills at least `share` of the picture.
pub fn fills(looks: &[Look], colour: Colour, share: f32) -> Vec<Span> {
    stretches(looks, 0.0, |look| look.shares[colour as usize] >= share)
}

/// Where nothing moves for at least `least` seconds.
pub fn stills(looks: &[Look], least: f64) -> Vec<Span> {
    stretches(looks, least, |look| look.moved < 0.002)
}

/// Where the picture is black for at least `least` seconds.
pub fn black(looks: &[Look], least: f64) -> Vec<Span> {
    stretches(looks, least, |look| look.brightness < 0.06)
}

/// So much of the picture has to be new for a single odd frame.
const ODD: f32 = 0.08;
const CUT: f32 = 0.5;

/// Frames that differ from both neighbours, while those two are alike.
pub fn odd_frames(looks: &[Look]) -> Vec<f64> {
    let odd = |three: &&[Look]| {
        let least = three[1].moved.min(three[2].moved);
        least >= ODD && three[2].moved_two < least * 0.3
    };
    looks.windows(3).filter(odd).map(|three| three[1].at).collect()
}

/// The first frames after a cut.
pub fn cuts(looks: &[Look]) -> Vec<f64> {
    let is_cut = |place: usize| {
        let here = looks[place];
        // Not the way back from a single odd frame.
        let is_new = place < 2 || here.moved_two >= CUT;
        let stays = looks.get(place + 1).is_none_or(|next| next.moved < here.moved * 0.5 && next.moved_two >= CUT);
        here.moved >= CUT && is_new && stays
    };
    (1..looks.len()).filter(|&place| is_cut(place)).map(|place| looks[place].at).collect()
}

/// Movement that stops all of a sudden, as when something strikes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    /// The frame in which the movement ends.
    pub at: f64,
    /// How much more moved before than after.
    pub strength: f32,
}

/// Movement is looked at this long before and after.
const BEFORE: f64 = 0.1;
/// Less than this moving is a still picture.
const MOVING: f32 = 0.008;
/// Impacts closer than this are one.
const ONE_IMPACT: f64 = 0.14;

pub fn impacts(looks: &[Look]) -> Vec<Impact> {
    let (Some(first), Some(last)) = (looks.first(), looks.last()) else { return vec![] };
    let each = ((last.at - first.at) / (looks.len().max(2) - 1) as f64).max(1e-3);
    let wide = ((BEFORE / each).round() as usize).max(2);
    let mean = |part: &[Look]| part.iter().map(|look| look.moved).sum::<f32>() / part.len() as f32;
    let mut all: Vec<Impact> = vec![];
    for still in wide..(looks.len() + 1).saturating_sub(wide) {
        let (before, after) = (&looks[still - wide..still], &looks[still..still + wide]);
        let (moving, rest) = (mean(before), mean(after));
        let ends = &looks[still - 1];
        let is_sudden = ends.moved >= moving * 0.5 && looks[still].moved <= ends.moved * 0.35;
        // A cut to a still picture looks like a stop and is none.
        if moving < MOVING || rest > moving * 0.35 || !is_sudden || before.iter().any(|look| look.moved >= CUT) {
            continue;
        }
        let impact = Impact { at: ends.at, strength: moving - rest };
        match all.last_mut() {
            Some(other) if impact.at - other.at < ONE_IMPACT => {
                if impact.strength > other.strength {
                    *other = impact;
                }
            }
            _ => all.push(impact),
        }
    }
    all
}

/// Several impacts one soon after the other, as in clapping or hammering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repeated {
    pub span: Span,
    pub times: usize,
}

const SOONEST: f64 = 0.15;
const LATEST: f64 = 1.5;

pub fn repeated(impacts: &[Impact]) -> Vec<Repeated> {
    let runs = impacts.chunk_by(|one, other| (SOONEST..=LATEST).contains(&(other.at - one.at)));
    runs.filter(|run| run.len() > 1).map(|run| Repeated { span: Span { from: run[0].at, to: run[run.len() - 1].at }, times: run.len() }).collect()
}

/// A sound that begins all of a sudden.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Onset {
    pub at: f64,
    /// How loud it gets, from 0 to 1.
    pub loudness: f32,
}

/// Hundredths of a second.
const WINDOW: usize = SOUND_RATE as usize / 100;
/// So many windows before say how loud it has been.
const PAST: usize = 30;
const LOUD: f32 = 0.03;

/// `sound` is one channel at `SOUND_RATE` that starts at `from` seconds.
pub fn onsets(sound: &[f32], from: f64) -> Vec<Onset> {
    let levels: Vec<f32> = sound.chunks(WINDOW).map(|part| (part.iter().map(|value| value * value).sum::<f32>() / part.len() as f32).sqrt()).collect();
    let mut all: Vec<Onset> = vec![];
    for place in 1..levels.len() {
        let mut past = levels[place.saturating_sub(PAST)..place].to_vec();
        past.sort_by(f32::total_cmp);
        let usual = past[past.len() / 2];
        let level = levels[place];
        if level < LOUD || level < usual * 3.0 + 0.01 || level < levels[place - 1] * 1.5 {
            continue;
        }
        let at = from + (place * WINDOW) as f64 / f64::from(SOUND_RATE);
        if all.last().is_none_or(|last| at - last.at >= 0.1) {
            // It may still be rising.
            let loudness = levels[place..(place + 5).min(levels.len())].iter().copied().fold(0.0, f32::max);
            all.push(Onset { at, loudness });
        }
    }
    all
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Best {
    /// The frame to stop at.
    pub at: f64,
    /// When the sound of it begins, if it has one.
    pub sound: Option<f64>,
}

/// Sound and picture of one thing lie at most this far apart.
const TOGETHER: f64 = 0.25;

/// The frame within `window` that shows the moment best: where the strongest movement stops, one with a sound before one
/// without. Without any such stop the frame at the loudest onset, and without that the frame in which most moves.
pub fn best_frame(looks: &[Look], sounds: &[Onset], window: Range<f64>) -> Option<Best> {
    let inside = |at: f64| window.contains(&at);
    let near = |at: f64| {
        let close = sounds.iter().filter(|onset| (onset.at - at).abs() <= TOGETHER);
        close.min_by(|one, other| (one.at - at).abs().total_cmp(&(other.at - at).abs()))
    };
    let stops = impacts(looks);
    let stop = stops
        .iter()
        .filter(|stop| inside(stop.at))
        .max_by(|one, other| near(one.at).is_some().cmp(&near(other.at).is_some()).then(one.strength.total_cmp(&other.strength)));
    if let Some(stop) = stop {
        return Some(Best { at: stop.at, sound: near(stop.at).map(|onset| onset.at) });
    }
    let loudest = sounds.iter().filter(|onset| inside(onset.at)).max_by(|one, other| one.loudness.total_cmp(&other.loudness));
    if let Some(onset) = loudest {
        let shown = looks.iter().rev().find(|look| look.at <= onset.at && inside(look.at));
        if let Some(look) = shown {
            return Some(Best { at: look.at, sound: Some(onset.at) });
        }
    }
    let most = looks.iter().filter(|look| inside(look.at)).max_by(|one, other| one.moved.total_cmp(&other.moved))?;
    Some(Best { at: most.at, sound: None })
}

#[cfg(test)]
mod tests;
