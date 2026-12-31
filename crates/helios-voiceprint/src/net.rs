//! The network: pictures of sound go through 34 layers that each look at three by three neighbours, and what is left is how the voice
//! sounds on average and how much that changes.
use crate::{
    bands::BANDS,
    file::{self, Block},
};
use std::thread;

/// How many numbers a voiceprint has.
pub const PRINT: usize = 256;
/// How many blocks of layers follow each other, and how many pictures each of them makes.
const STAGES: [(usize, usize); 4] = [(3, 32), (4, 64), (6, 128), (3, 256)];
/// More does not get faster, and the model that answers wants to run as well.
const THREADS: usize = 6;

/// Many pictures of the same size, one after the other.
#[derive(Clone)]
struct Pictures {
    many: usize,
    height: usize,
    width: usize,
    values: Vec<f32>,
}

struct Layer {
    /// How many pictures come out, how many go in, and how many neighbours are looked at.
    to: usize,
    from: usize,
    reach: usize,
    step: usize,
    weights: Vec<f32>,
    shift: Vec<f32>,
}

struct Pair {
    first: Layer,
    second: Layer,
    /// Where the size changes, what goes past the two has to change as well.
    past: Option<Layer>,
}

pub struct Net {
    entry: Layer,
    pairs: Vec<Pair>,
    end: Vec<f32>,
    end_shift: Vec<f32>,
}

impl Layer {
    fn run(&self, input: &Pictures) -> Pictures {
        let (height, width) = (input.height.div_ceil(self.step), input.width.div_ceil(self.step));
        let mut out = Pictures { many: self.to, height, width, values: vec![0.0; self.to * height * width] };
        let each = self.to.div_ceil(THREADS.min(thread::available_parallelism().map_or(1, usize::from)));
        if height * width > 0 {
            thread::scope(|scope| {
                for (part, pictures) in out.values.chunks_mut(each * height * width).enumerate() {
                    scope.spawn(move || {
                        let mut row = vec![0f32; input.width];
                        for (place, picture) in pictures.chunks_exact_mut(height * width).enumerate() {
                            self.picture(input, part * each + place, picture, width, &mut row);
                        }
                    });
                }
            });
        }
        out
    }

    /// One picture that comes out. `row` is room for a whole row before only every second value of it is kept.
    fn picture(&self, input: &Pictures, place: usize, picture: &mut [f32], width: usize, row: &mut [f32]) {
        let (reach, side) = (self.reach, input.width);
        let kernels = &self.weights[place * self.from * reach * reach..][..self.from * reach * reach];
        for (at, out) in picture.chunks_exact_mut(width).enumerate() {
            let middle = at * self.step;
            row.fill(self.shift[place]);
            for (kernel, lines) in kernels.chunks_exact(reach * reach).zip(input.values.chunks_exact(input.height * side)) {
                if reach == 1 {
                    let line = &lines[middle * side..][..side];
                    row.iter_mut().zip(line).for_each(|(sum, value)| *sum += kernel[0] * value);
                    continue;
                }
                for (above, three) in kernel.as_chunks().0.iter().enumerate() {
                    // The rows outside of the picture are empty.
                    let Some(line) = (middle + above).checked_sub(1).filter(|line| *line < input.height) else { continue };
                    add(row, &lines[line * side..][..side], three);
                }
            }
            for (to, from) in out.iter_mut().zip(row.iter().step_by(self.step)) {
                *to = *from;
            }
        }
    }
}

/// Each value and its two neighbours, weighed and added. In a form that the compiler makes fast.
fn add(sums: &mut [f32], line: &[f32], three: &[f32; 3]) {
    let (many, [left, middle, right]) = (line.len(), *three);
    if many == 1 {
        sums[0] += middle * line[0];
        return;
    }
    sums[0] += middle * line[0] + right * line[1];
    sums[many - 1] += left * line[many - 2] + middle * line[many - 1];
    let inner = &mut sums[1..many - 1];
    for (((sum, a), b), c) in inner.iter_mut().zip(line).zip(&line[1..]).zip(&line[2..]) {
        *sum += left * a + middle * b + right * c;
    }
}

fn no_less_than_nothing(mut pictures: Pictures) -> Pictures {
    pictures.values.iter_mut().for_each(|value| *value = value.max(0.0));
    pictures
}

impl Net {
    /// None if these are not the numbers of this network.
    pub fn read(file: &[u8]) -> Option<Self> {
        let mut blocks = file::blocks(file);
        let mut take = |name: &str, shape: &[usize]| blocks.remove(name).filter(|block| block.shape == shape).map(|block| block.values);
        let end = take("model.seg_1.weight", &[PRINT, 2 * STAGES[3].1 * BANDS / 8])?;
        let mut end_shift = take("model.seg_1.bias", &[PRINT])?;
        let mean = take("mean_vec", &[PRINT])?;
        end_shift.iter_mut().zip(mean).for_each(|(shift, mean)| *shift -= mean);
        // All others have only numbers for names, which rise in the order in which they are used.
        let mut rest: Vec<(u32, Block)> = blocks.into_iter().map(|(name, block)| Some((name.parse().ok()?, block))).collect::<Option<_>>()?;
        rest.sort_by_key(|(number, _)| *number);
        let mut rest = rest.into_iter().map(|(_, block)| block);
        let mut layer = |to, from, reach, step| {
            let (weights, shift) = (rest.next()?, rest.next()?);
            (weights.shape == [to, from, reach, reach] && shift.shape == [to]).then_some(Layer {
                to,
                from,
                reach,
                step,
                weights: weights.values,
                shift: shift.values,
            })
        };
        let entry = layer(STAGES[0].1, 1, 3, 1)?;
        let (mut pairs, mut from) = (vec![], STAGES[0].1);
        for (many, to) in STAGES {
            for _ in 0..many {
                let step = if from == to { 1 } else { 2 };
                let (first, second) = (layer(to, from, 3, step)?, layer(to, to, 3, 1)?);
                pairs.push(Pair { first, second, past: if from == to { None } else { Some(layer(to, from, 1, step)?) } });
                from = to;
            }
        }
        rest.next().is_none().then_some(Self { entry, pairs, end, end_shift })
    }

    /// `bands` as `bands::of` makes them.
    pub fn run(&self, bands: &[f32]) -> Vec<f32> {
        let input = Pictures { many: 1, height: BANDS, width: bands.len() / BANDS, values: bands.into() };
        let mut now = no_less_than_nothing(self.entry.run(&input));
        for pair in &self.pairs {
            let mut next = pair.second.run(&no_less_than_nothing(pair.first.run(&now)));
            let past = pair.past.as_ref().map(|past| past.run(&now)).unwrap_or(now);
            next.values.iter_mut().zip(&past.values).for_each(|(value, past)| *value += past);
            now = no_less_than_nothing(next);
        }
        // For each row the mean, and then for each row how far it strays from that.
        let count = now.width as f32;
        let rows = || now.values.chunks_exact(now.width.max(1)).take(now.many * now.height);
        let mean = |row: &[f32]| row.iter().sum::<f32>() / count;
        let strays = |row: &[f32]| {
            let mean = mean(row);
            (row.iter().map(|value| (value - mean) * (value - mean)).sum::<f32>() / (count - 1.0).max(1.0) + 1e-7).sqrt()
        };
        let all: Vec<f32> = rows().map(mean).chain(rows().map(strays)).collect();
        let sum = |weights: &[f32]| weights.iter().zip(&all).map(|(weight, value)| weight * value).sum::<f32>();
        self.end.chunks_exact(self.end.len() / PRINT).zip(&self.end_shift).map(|(weights, shift)| sum(weights) + shift).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the plain way to write it down.
    #[test]
    fn a_layer_looks_at_its_neighbours() {
        let noise = |many: usize, seed: usize| (0..many).map(|at| ((at * 7919 + seed) % 101) as f32 / 50.0 - 1.0).collect::<Vec<_>>();
        for (reach, step, height, width) in [(3, 1, 5, 7), (3, 2, 6, 7), (3, 2, 5, 8), (1, 2, 5, 7), (1, 1, 4, 4), (3, 1, 3, 1), (3, 1, 3, 2)] {
            let (from, to) = (3, 9);
            let layer = Layer { to, from, reach, step, weights: noise(to * from * reach * reach, 5), shift: noise(to, 9) };
            let input = Pictures { many: from, height, width, values: noise(from * height * width, 1) };
            let out = layer.run(&input);
            assert_eq!((out.height, out.width), (height.div_ceil(step), width.div_ceil(step)));
            for (at, got) in out.values.iter().enumerate() {
                let (picture, y, x) = (at / (out.height * out.width), at / out.width % out.height * step, at % out.width * step);
                let mut wanted = layer.shift[picture];
                for one in 0..from {
                    for down in 0..reach {
                        for right in 0..reach {
                            let (y, x) = ((y + down).wrapping_sub(reach / 2), (x + right).wrapping_sub(reach / 2));
                            if y < height && x < width {
                                wanted += layer.weights[((picture * from + one) * reach + down) * reach + right] * input.values[(one * height + y) * width + x];
                            }
                        }
                    }
                }
                assert!((got - wanted).abs() < 1e-4, "{reach} {step} {height} {width}: {got} {wanted}");
            }
        }
    }

    #[test]
    fn another_file_is_no_network() {
        assert!(Net::read(b"").is_none() && Net::read(&[0x3a; 1000]).is_none());
    }
}
