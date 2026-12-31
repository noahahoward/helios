//! Building with blocks in a world seen through somebody's eyes. Nobody tells where the body stands, so it finds out like a person
//! who feels their way: from above, all edges in the picture run along the blocks, which gives the direction, and in the corner of
//! a small ditch it stands where the corner is. From there it is known for every block where the head has to point.
use crate::steer::{Facing, Stroke, Walk};
use helios_platform::Picture;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

/// Blocks to the right, up and ahead of the one the body stands in. Up 0 is the first above the ground.
pub type Cell = (i32, i32, i32);

/// How high the eyes are above the feet, how far the hands reach, and half of how wide the body is.
const EYE: f64 = 1.62;
const REACH: f64 = 5.5;
const HALF: f64 = 0.3;
/// Pressed into the corner to the right and ahead, it stands so far from the middle of its block.
const ASIDE: f64 = 0.5 - HALF;

/// How far to the right the edges in this picture run from straight up, in degrees between -45 and 45. It has to be taken straight
/// from above. Every block is painted in small squares, so nearly every edge lies along the blocks.
pub fn lie(picture: &Picture) -> f64 {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let mut grey: Vec<f64> = picture.rgba.as_chunks::<4>().0.iter().map(|part| f64::from(part[0]) + f64::from(part[1]) + f64::from(part[2])).collect();
    // A slanting edge is a staircase of pixels, and each of its steps lies straight. So it is made soft first.
    for _ in 0..3 {
        for (long, wide, step) in [(height, width, 1), (width, height, width)] {
            for line in 0..long {
                let first = if step == 1 { line * width } else { line };
                let old: Vec<f64> = (0..wide).map(|at| grey[first + at * step]).collect();
                for at in SOFT..wide.saturating_sub(SOFT) {
                    grey[first + at * step] = old[at - SOFT..=at + SOFT].iter().sum::<f64>() / (2 * SOFT + 1) as f64;
                }
            }
        }
    }
    let (mut along, mut across) = (0.0, 0.0);
    for y in height / 6..height * 3 / 4 {
        for x in width / 5..width * 4 / 5 {
            let at = y * width + x;
            let (right, down) = (grey[at + 1] - grey[at - 1], grey[at + width] - grey[at - width]);
            // Four times the angle: a quarter turn makes no difference.
            let (angle, size) = (4.0 * down.atan2(right), right.hypot(down).min(60.0).powi(2));
            along += size * angle.cos();
            across += size * angle.sin();
        }
    }
    across.atan2(along).to_degrees() / 4.0
}
const SOFT: usize = 2;

type Spot = [f64; 3];
/// What is there already. Below the ground everything is full, but for the ditch.
struct Ground {
    built: HashSet<Cell>,
    ditch: HashSet<Cell>,
}
impl Ground {
    fn is_full(&self, cell: Cell) -> bool {
        if cell.1 < 0 { !self.ditch.contains(&cell) } else { self.built.contains(&cell) }
    }

    /// Which block somebody at `eye` looks at in this direction, and from which side.
    fn meets(&self, eye: Spot, way: Spot) -> Option<(Cell, Cell)> {
        let mut cell = eye.map(|part| part.floor() as i32);
        let step = way.map(|part| if part > 0.0 { 1 } else { -1 });
        let each = way.map(|part| if part == 0.0 { f64::INFINITY } else { 1.0 / part.abs() });
        let mut next: Spot = std::array::from_fn(|at| {
            let edge = if way[at] > 0.0 { f64::from(cell[at]) + 1.0 - eye[at] } else { eye[at] - f64::from(cell[at]) };
            if way[at] == 0.0 { f64::INFINITY } else { edge * each[at] }
        });
        loop {
            let at = (0..3).min_by(|one, other| next[*one].total_cmp(&next[*other]))?;
            if next[at] > REACH {
                return None;
            }
            let from = cell;
            cell[at] += step[at];
            next[at] += each[at];
            if self.is_full((cell[0], cell[1], cell[2])) {
                return Some(((cell[0], cell[1], cell[2]), (from[0], from[1], from[2])));
            }
        }
    }

    /// Where to look from feet at `up` so that a block goes into `cell`. The place with the most room around it on the side that is
    /// seen: the head is never quite where it should be.
    fn aim(&self, up: i32, cell: Cell) -> Option<Facing> {
        const FINE: usize = 11;
        let eye = [0.5 + ASIDE, f64::from(up) + EYE, 0.5 + ASIDE];
        let sides = [(0, -1, 0), (0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)];
        let mut best: Option<(f64, Facing)> = None;
        for side in sides {
            // It is put against a block beside it.
            let (block, free) = ((cell.0 + side.0, cell.1 + side.1, cell.2 + side.2), cell);
            if !self.is_full(block) || self.is_full(free) {
                continue;
            }
            // The side between the two, in small squares.
            let spot = |one: usize, other: usize| -> Spot {
                let (one, other) = ((one as f64 + 0.5) / FINE as f64, (other as f64 + 0.5) / FINE as f64);
                let edge = |block: i32, free: i32| f64::from(block.max(free));
                match () {
                    () if side.0 != 0 => [edge(block.0, free.0), f64::from(block.1) + one, f64::from(block.2) + other],
                    () if side.1 != 0 => [f64::from(block.0) + one, edge(block.1, free.1), f64::from(block.2) + other],
                    () => [f64::from(block.0) + one, f64::from(block.1) + other, edge(block.2, free.2)],
                }
            };
            let facing = |spot: Spot| {
                let way: Spot = std::array::from_fn(|at| spot[at] - eye[at]);
                Facing { right: way[0].atan2(way[2]).to_degrees(), down: (-way[1]).atan2(way[0].hypot(way[2])).to_degrees() }
            };
            let is_seen = |one: usize, other: usize| {
                let way: Spot = std::array::from_fn(|at| spot(one, other)[at] - eye[at]);
                let long = way.iter().map(|part| part * part).sum::<f64>().sqrt();
                long < REACH && self.meets(eye, way.map(|part| part / long)) == Some((block, free))
            };
            let seen: Vec<(usize, usize)> =
                (0..FINE).flat_map(|one| (0..FINE).map(move |other| (one, other))).filter(|(one, other)| is_seen(*one, *other)).collect();
            let is_open: HashSet<_> = seen.iter().copied().collect();
            // Degrees to the nearest place where it would be something else, also just beyond the edge of this side.
            let closed: Vec<Facing> = (0..FINE + 2)
                .flat_map(|one| (0..FINE + 2).map(move |other| (one, other)))
                .filter(|(one, other)| !(1..=FINE).contains(one) || !(1..=FINE).contains(other) || !is_open.contains(&(one - 1, other - 1)))
                .map(|(one, other)| {
                    let (first, last) = (spot(0, 0), spot(1, 1));
                    let middle = spot(one.clamp(1, FINE) - 1, other.clamp(1, FINE) - 1);
                    // One small square further out than the last one.
                    let out = |at: usize, wide: usize| {
                        if at == 0 {
                            -1.0
                        } else if at > wide {
                            1.0
                        } else {
                            0.0
                        }
                    };
                    let grows: Spot = std::array::from_fn(|part| last[part] - first[part]);
                    let axes: Vec<usize> = (0..3).filter(|part| grows[*part] != 0.0).collect();
                    let mut spot = middle;
                    spot[axes[0]] += out(one, FINE) * grows[axes[0]];
                    spot[axes[1]] += out(other, FINE) * grows[axes[1]];
                    facing(spot)
                })
                .collect();
            for (one, other) in seen {
                let here = facing(spot(one, other));
                let far = |there: &Facing| {
                    let right = (there.right - here.right + 540.0).rem_euclid(360.0) - 180.0;
                    (right * here.down.to_radians().cos()).hypot(there.down - here.down)
                };
                let room = closed.iter().map(far).fold(f64::INFINITY, f64::min);
                if best.is_none_or(|(most, _)| room > most) {
                    best = Some((room, here));
                }
            }
        }
        best.map(|(_, facing)| facing)
    }
}

/// How clearly the painted squares of the blocks can be seen around a place, if the ground lies `deep` below the eyes there: 1 if every edge
/// is where one has to be, near 0 if they lie anyhow, because it is not so deep. `lies` is how the blocks lie, `view` how many
/// pixels one block is wide that is one block away, and the place is so many blocks to the right and ahead.
fn fits(grey: &Grey, lies: f64, view: f64, deep: f64, place: (f64, f64)) -> f64 {
    const FINE: usize = 40;
    const WIDE: f64 = 0.75;
    let (sin, cos) = lies.to_radians().sin_cos();
    let scale = view / deep;
    let at = |one: usize, other: usize| {
        let (right, ahead) = (place.0 + (one as f64 / FINE as f64 - 0.5) * WIDE, place.1 + (other as f64 / FINE as f64 - 0.5) * WIDE);
        // Ahead is up in the picture, and the blocks lie a little to the right.
        let (x, y) = ((right * cos + ahead * sin) * scale, (right * sin - ahead * cos) * scale);
        (right, ahead, grey.at(x, y))
    };
    let (mut sums, mut all) = ([0.0f64; 4], [0.0f64; 2]);
    for one in 0..FINE - 1 {
        for other in 0..FINE - 1 {
            let (right, ahead, Some(here)) = at(one, other) else { return 0.0 };
            let (Some(next), Some(above)) = (at(one + 1, other).2, at(one, other + 1).2) else { return 0.0 };
            let half = WIDE / FINE as f64 / 2.0;
            for (axis, (place, edge)) in [(right + half, (next - here).abs()), (ahead + half, (above - here).abs())].into_iter().enumerate() {
                let turn = place * 16.0 * std::f64::consts::TAU;
                sums[axis * 2] += edge * turn.cos();
                sums[axis * 2 + 1] += edge * turn.sin();
                all[axis] += edge;
            }
        }
    }
    (sums[0].hypot(sums[1]) / all[0].max(1.0)).min(sums[2].hypot(sums[3]) / all[1].max(1.0))
}

/// The picture without its colours, counted from the middle.
struct Grey {
    parts: Vec<f64>,
    width: usize,
    height: usize,
}
impl Grey {
    fn new(picture: &Picture) -> Self {
        let parts = picture.rgba.as_chunks::<4>().0.iter().map(|part| f64::from(part[0]) + f64::from(part[1]) + f64::from(part[2])).collect();
        Self { parts, width: picture.width as usize, height: picture.height as usize }
    }
    fn at(&self, x: f64, y: f64) -> Option<f64> {
        let (x, y) = (x + self.width as f64 / 2.0, y + self.height as f64 / 2.0);
        // The game shows its things at the lower edge.
        (x >= 0.0 && y >= 0.0 && x < self.width as f64 && y < self.height as f64 * 0.88).then(|| self.parts[y as usize * self.width + x as usize])
    }
}

/// How high the ground is at places around the body, seen from the lookout. 0 is as high as where it stood. What it stands on hides
/// a part, and that is not in here.
pub struct Land {
    lies: f64,
    parts: HashMap<(i32, i32), i32>,
}
/// Blocks between two places.
const APART: f64 = 0.8;
/// One block at the distance of one block is so much of the height of the picture. Measured, and the same in every world.
const VIEW: f64 = 0.712;
/// From here on the squares are where they have to be. Anywhere else it is a third of that.
const CLEAR: f64 = 0.28;

/// Nobody knows how high.
const ODD: i32 = 99;

/// Where to go, or what to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Site {
    /// Here, with this direction ahead, counted from the middle of the picture.
    Here(f64),
    /// So many degrees to the right, so many blocks.
    There(f64, f64),
}

impl Land {
    pub fn seen(above: &Picture) -> Self {
        let grey = Grey::new(above);
        let view = VIEW * f64::from(above.height);
        let deep = EYE + f64::from(LOOKOUT);
        // From up here the squares are small, and at first the direction is known only roughly. Where it is right, most of them fit.
        let score = |lies: f64| -> f64 {
            let places =
                [(-4.0, 0.0), (-4.0, 2.4), (-3.2, -1.6), (4.0, 0.0), (4.0, 2.4), (3.2, -1.6), (-1.6, 2.8), (1.6, 2.8), (0.0, 3.2), (-5.0, 1.0), (5.0, 1.0)];
            let best = |place| (-2..=2).map(|high| fits(&grey, lies, view, deep - f64::from(high), place)).fold(0.0, f64::max);
            places.map(best).iter().sum()
        };
        let mut lies = lie(above);
        for (steps, step) in [(12, 1.0), (4, 0.25)] {
            let all = (-steps..=steps).map(|at| lies + f64::from(at) * step).map(|lies| (score(lies), lies));
            lies = all.max_by(|one, other| one.0.total_cmp(&other.0)).map_or(lies, |(_, lies)| lies);
        }
        let mut parts = HashMap::new();
        for x in -7..=7 {
            for z in -4..=5 {
                let place = (f64::from(x) * APART, f64::from(z) * APART);
                let all = (-3..=3).map(|high| (fits(&grey, lies, view, deep - f64::from(high), place), high));
                // Even ground is nearly always clear. Where it is not, there is an edge, or water, or a tree.
                match all.max_by(|one, other| one.0.total_cmp(&other.0)) {
                    Some((clear, high)) if clear > CLEAR => _ = parts.insert((x, z), high),
                    Some((clear, _)) if clear > 0.0 => _ = parts.insert((x, z), ODD),
                    _ => {} // outside of the picture
                }
            }
        }
        let mut land = Self { lies, parts };
        land.forget_the_lookout();
        land
    }

    /// The block it stands on hides a piece of the ground, and its own squares look like ground of another height. It is so near that
    /// it covers five places in both directions, somewhere around the middle.
    fn forget_the_lookout(&mut self) {
        const WIDE: i32 = 5;
        let corners = (1 - WIDE..=0).flat_map(|x| (1 - WIDE..=0).map(move |z| (x, z)));
        let inside = |(x, z): (i32, i32)| (x..x + WIDE).flat_map(move |x| (z..z + WIDE).map(move |z| (x, z)));
        let odd = |corner: &(i32, i32)| inside(*corner).filter(|place| self.parts.get(place) != Some(&0)).count();
        // Of two that are as good, the one more in the middle.
        let best = corners.max_by_key(|corner| (odd(corner), -(corner.0 + 2).abs() - (corner.1 + 2).abs()));
        for place in best.into_iter().flat_map(inside) {
            self.parts.remove(&place);
        }
    }

    /// How many places around this one are as high as `high`, and how many are not. The first corner and the last one in blocks,
    /// turned by a quarter so many times.
    fn count(&self, (from, to): ((f64, f64), (f64, f64)), quarters: usize, high: i32) -> (usize, usize) {
        let turned = |(mut x, mut z): (f64, f64)| {
            for _ in 0..quarters {
                (x, z) = (z, -x);
            }
            (x, z)
        };
        let (one, other) = (turned(from), turned(to));
        let is_in = |place: f64, one: f64, other: f64| (one.min(other)..=one.max(other)).contains(&(place * APART));
        let here = self.parts.iter().filter(|((x, z), _)| is_in(f64::from(*x), one.0, other.0) && is_in(f64::from(*z), one.1, other.1));
        let (same, not): (Vec<_>, Vec<_>) = here.map(|(_, there)| *there).partition(|there| *there == high);
        (same.len(), not.len())
    }

    /// Whether the body really stands on its lookout. If the climb has failed, nothing looks as deep as it should be.
    pub fn is_from_above(&self) -> bool {
        self.parts.values().filter(|high| **high == 0).count() >= 6
    }

    /// The first even place for a building, near before far.
    pub fn site(&self, building: Building) -> Site {
        // It is built around the end of a ditch that goes one block to the right, and nobody knows where in its block it stands.
        let room = match building {
            Building::House => ((-2.1, -3.1), (4.1, 3.1)),
            Building::Wall(long) => {
                let half = f64::from(long.clamp(2, LONGEST_WALL)) / 2.0;
                ((-0.1 - half, -2.1), (2.1 + half, 3.1))
            }
        };
        let here = (0..4).map(|quarters| (self.count(room, quarters, 0), quarters)).filter(|((same, not), _)| not * 12 < *same && *same >= ENOUGH);
        if let Some((_, quarters)) = here.max_by_key(|((same, _), _)| *same) {
            return Site::Here(self.lies + 90.0 * quarters as f64);
        }
        let mut best = (0, Site::There(70.0, 6.0));
        for x in -5i32..=5 {
            for z in -2i32..=3 {
                let (right, ahead) = (f64::from(x) * APART, f64::from(z) * APART);
                let far = right.hypot(ahead);
                let room = ((right - 2.1, ahead - 2.1), (right + 2.1, ahead + 2.1));
                for high in -2..=1 {
                    let (same, not) = self.count(room, 0, high);
                    let good = same as i32 * 2 - not as i32 * 5 - far as i32;
                    if far > 1.5 && good > best.0 {
                        best = (good, Site::There(self.lies + right.atan2(ahead).to_degrees(), far));
                    }
                }
            }
        }
        best.1
    }
}
/// Places that have to be seen, or nobody knows anything about the ground.
const ENOUGH: usize = 12;

/// Further to the sides the hands do not reach.
pub const LONGEST_WALL: u32 = 7;

/// What can be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Building {
    /// Around the body, five blocks wide, with a door, windows and a roof.
    House,
    /// Before the body, so many blocks long and three high.
    Wall(u32),
}

const AROUND: f64 = 230.0;
/// So many blocks it goes up to see whether the ground is even.
pub const LOOKOUT: i32 = 4;
/// Up, and down again, to where it was.
pub fn up() -> Vec<Stroke> {
    let mut strokes = vec![Stroke::Rise; LOOKOUT as usize];
    strokes.push(Stroke::EmptyHands);
    strokes.push(Stroke::Rest(Duration::from_millis(350)));
    strokes
}
pub fn down() -> Vec<Stroke> {
    [Stroke::HitBelow, Stroke::Rest(FALLS)].repeat(LOOKOUT as usize)
}
const FALLS: Duration = Duration::from_millis(450);

/// From an even piece of ground to the finished building, step by step. `ahead` is a direction along the blocks, see `lie`. The
/// second is how many blocks could not be reached, which is none as long as the numbers above are right.
pub fn plan(building: Building, ahead: f64) -> (Vec<Stroke>, usize) {
    let turned = |facing: Facing| Facing { right: ahead + facing.right, down: facing.down };
    let level = |right: f64| turned(Facing { right, down: 0.0 });
    let mut ground = Ground { built: HashSet::new(), ditch: [(0, -1, 0), (-1, -1, 0), (-2, -1, 0)].into() };
    // One step to the side is one block to the side, wherever in its block it stands.
    let beside = |right: f64| turned(Facing { right, down: EYE.atan2(1.0).to_degrees() });
    let mut strokes = vec![
        Stroke::Hit(beside(-90.0)),
        Stroke::Hit(beside(90.0)),
        Stroke::HitBelow,
        Stroke::Rest(FALLS),
        // It may still stand on the edge. On the way over the ditch it falls in, and then the other edge holds it.
        Stroke::Walk(level(0.0), Walk::Forward, Duration::from_millis(220)),
        Stroke::Walk(level(0.0), Walk::Back, Duration::from_millis(800)),
        Stroke::Walk(level(45.0), Walk::Forward, Duration::from_millis(1100)),
        Stroke::Rest(Duration::from_millis(250)),
        Stroke::Rise,
    ];
    ground.ditch.remove(&(0, -1, 0));
    let (mut up, mut missed) = (0, 0);
    // From the outside in, because what stands near hides what is behind it.
    let mut put = |ground: &mut Ground, up: i32, cells: Vec<Cell>, strokes: &mut Vec<Stroke>| {
        let mut left = cells;
        while !left.is_empty() {
            let far = |cell: &Cell| cell.0 * cell.0 + cell.2 * cell.2;
            // Of those that can be reached now, one of the furthest, and then the one next to where the head points already.
            let from = strokes.iter().rev().find_map(Stroke::facing).map_or(0.0, |facing| facing.right - ahead);
            let next = left
                .iter()
                .enumerate()
                .filter_map(|(at, cell)| ground.aim(up, *cell).map(|facing| (at, *cell, facing)))
                .max_by_key(|(_, cell, facing)| (far(cell), -(((facing.right - from + 540.0).rem_euclid(360.0) - 180.0).abs() as i64)));
            let Some((at, cell, facing)) = next else {
                missed += left.len();
                break;
            };
            left.swap_remove(at);
            match cell.1 {
                ..0 => _ = ground.ditch.remove(&cell),
                _ => _ = ground.built.insert(cell),
            }
            // The shorter way around, but never several times around: every turn is a little too short or too long.
            let ways = [facing.right - 360.0, facing.right, facing.right + 360.0].into_iter().filter(|way| way.abs() <= AROUND);
            let right = ways.min_by(|one, other| (one - from).abs().total_cmp(&(other - from).abs())).unwrap_or(facing.right);
            strokes.push(Stroke::Place(turned(Facing { right, ..facing })));
        }
    };
    let rise = |ground: &mut Ground, up: &mut i32, strokes: &mut Vec<Stroke>| {
        strokes.push(Stroke::Rise);
        ground.built.insert((0, *up, 0));
        *up += 1;
    };
    put(&mut ground, up, vec![(-1, -1, 0), (-2, -1, 0)], &mut strokes);
    let ring = |high: i32| (-2i32..=2).flat_map(move |x| (-2i32..=2).map(move |z| (x, high, z))).filter(|(x, _, z)| x.abs() == 2 || z.abs() == 2);
    match building {
        Building::House => {
            // The door is ahead and two blocks high, and to both sides and behind there is a window.
            let is_open = |(x, high, z): &Cell| *x == 0 && *z == 2 && *high < 2 || *high == 1 && (*z == 0 || *x == 0);
            for high in 0..3 {
                if high == 2 {
                    rise(&mut ground, &mut up, &mut strokes);
                }
                put(&mut ground, up, ring(high).filter(|cell| !is_open(cell)).collect(), &mut strokes);
            }
            rise(&mut ground, &mut up, &mut strokes);
            put(&mut ground, up, ring(3).collect(), &mut strokes);
            let inside = |cell: &Cell| cell.0.abs() < 2 && cell.2.abs() < 2 && (cell.0, cell.2) != (0, 0);
            put(&mut ground, up, (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, 3, z))).filter(inside).collect(), &mut strokes);
            // Down again on the inside, and the last hole is closed from below.
            for _ in 0..2 {
                up -= 1;
                ground.built.remove(&(0, up, 0));
                strokes.extend([Stroke::HitBelow, Stroke::Rest(FALLS)]);
            }
            put(&mut ground, up, vec![(0, 3, 0)], &mut strokes);
            // Out through the door, and a look back.
            strokes.extend([
                // It stands to the right of the middle, and the door is as wide as one block.
                Stroke::Walk(level(-7.0), Walk::Forward, Duration::from_millis(2300)),
                Stroke::Walk(turned(Facing { right: 180.0, down: 0.0 }), Walk::Back, Duration::from_millis(500)),
            ]);
        }
        Building::Wall(long) => {
            let long = long.clamp(2, LONGEST_WALL) as i32;
            for high in 0..3 {
                if high == 2 {
                    rise(&mut ground, &mut up, &mut strokes);
                }
                put(&mut ground, up, (0..long).map(|at| (at - long / 2, high, 2)).collect(), &mut strokes);
            }
            strokes.push(Stroke::Walk(level(0.0), Walk::Back, Duration::from_millis(1200)));
        }
    }
    strokes.push(Stroke::Rest(Duration::from_millis(400)));
    (strokes, missed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::Rect;

    /// Small squares in two colours, turned by so much.
    fn floor(turned: f64) -> Picture {
        let (width, height) = (600usize, 360usize);
        let (sin, cos) = turned.to_radians().sin_cos();
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let (x, y) = (x as f64 - 300.0, y as f64 - 180.0);
                let (across, along) = (((x * cos + y * sin) / 16.0).floor() as i64, ((y * cos - x * sin) / 16.0).floor() as i64);
                let grey = 90 + ((across * 7919 + along * 104_729).rem_euclid(97)) as u8;
                rgba.extend([grey, grey, 60, 255]);
            }
        }
        Picture { rgba, width: width as u32, height: height as u32, captured: Rect::default() }
    }

    #[test]
    fn sees_how_the_blocks_lie() {
        for turned in [0.0, 5.0, 17.5, 40.0, -8.0, -31.0] {
            let found = lie(&floor(turned));
            assert!((found - turned).abs() < 1.0, "{turned}: {found}");
        }
    }

    /// Plays the plan in a world of its own, with a head that is always a little beside where it should be.
    fn play(strokes: &[Stroke], ahead: f64, off: (f64, f64)) -> (HashSet<Cell>, Vec<Cell>) {
        let mut world = Ground { built: HashSet::new(), ditch: [(0, -1, 0), (-1, -1, 0), (-2, -1, 0)].into() };
        let (mut up, mut wrong) = (-1, vec![]);
        for stroke in &strokes[4..] {
            match stroke {
                Stroke::Rise => {
                    _ = if up < 0 { world.ditch.remove(&(0, up, 0)) } else { world.built.insert((0, up, 0)) };
                    up += 1;
                }
                Stroke::HitBelow => {
                    up -= 1;
                    assert!(world.built.remove(&(0, up, 0)), "nothing to break at {up}");
                }
                Stroke::Place(facing) => {
                    let (right, down) = ((facing.right - ahead + off.0).to_radians(), (facing.down + off.1).to_radians());
                    let eye = [0.5 + ASIDE, f64::from(up) + EYE, 0.5 + ASIDE];
                    match world.meets(eye, [right.sin() * down.cos(), -down.sin(), right.cos() * down.cos()]) {
                        Some((_, cell)) if cell == (0, up, 0) || cell == (0, up + 1, 0) => wrong.push(cell),
                        Some((_, cell)) if cell.1 < 0 => _ = world.ditch.remove(&cell),
                        Some((_, cell)) => _ = world.built.insert(cell),
                        None => wrong.push((99, 99, 99)),
                    }
                }
                _ => {}
            }
        }
        assert!(world.ditch.is_empty(), "{:?}", world.ditch);
        (world.built, wrong)
    }

    #[test]
    fn builds_a_house_with_a_door_windows_and_a_roof() {
        for off in [(0.0, 0.0), (0.8, 0.0), (-0.8, 0.5), (0.5, -0.8)] {
            let (strokes, missed) = plan(Building::House, 33.0);
            assert_eq!(missed, 0);
            let (built, wrong) = play(&strokes, 33.0, off);
            assert!(wrong.is_empty(), "{off:?}: {wrong:?}");
            for x in -2i32..=2 {
                for z in -2i32..=2 {
                    let is_wall = x.abs() == 2 || z.abs() == 2;
                    for high in 0..4 {
                        let is_door = (x, z) == (0, 2) && high < 2;
                        let is_window = is_wall && high == 1 && (x == 0 || z == 0);
                        let wanted = high == 3 || is_wall && !is_door && !is_window;
                        assert_eq!(built.contains(&(x, high, z)), wanted, "{off:?}: {:?}", (x, high, z));
                    }
                }
            }
            assert_eq!(built.len(), 43 + 25);
        }
    }

    #[test]
    fn builds_a_wall() {
        for long in [1, 3, 6, 7, 40] {
            let (strokes, missed) = plan(Building::Wall(long), -20.0);
            let (built, wrong) = play(&strokes, -20.0, (0.6, 0.4));
            assert_eq!((missed, wrong.len()), (0, 0));
            assert_eq!(built.iter().filter(|cell| cell.2 == 2).count(), 3 * long.clamp(2, LONGEST_WALL) as usize);
        }
    }

    #[test]
    fn the_head_does_not_wind_itself_up() {
        let (strokes, _) = plan(Building::House, 0.0);
        let turns: Vec<f64> = strokes.iter().filter_map(Stroke::facing).map(|facing| facing.right).collect();
        assert!(turns.iter().all(|turn| turn.abs() <= AROUND), "{turns:?}");
        let all: f64 = turns.windows(2).map(|pair| (pair[1] - pair[0]).abs()).sum();
        assert!(all < 8000.0, "{all} degrees for one house");
    }

    /// Heights as they were seen in the game, the furthest row first.
    fn land(rows: &[&str]) -> Land {
        let mut parts = HashMap::new();
        for (row, z) in rows.iter().zip((-4..=5).rev()) {
            for (part, x) in row.split_whitespace().zip(-7..) {
                // "." is outside of the picture, and "?" cannot be told.
                if part != "." {
                    parts.insert((x, z), part.parse().unwrap_or(ODD));
                }
            }
        }
        let mut land = Land { lies: 10.0, parts };
        land.forget_the_lookout();
        land
    }

    #[test]
    fn builds_on_even_ground_and_goes_there_first() {
        let even = land(&[
            ".  .  0  0  0  0  0  .  .  .  .  .  .  .  .",
            ".  0  0  0  0  0  0  0  0  .  .  .  .  .  .",
            ".  0  0  0  0  0  0  0  0  0  0  .  .  .  .",
            "0  0  0  0  0  0  0  0  0  0  0  0  0  .  .",
            "0  0  0  0  0  0  0  0  0  0  0  0  0  0  0",
            ".  0  0  0  0  0 -1  . -1 -1  0  0  0  0  0",
            ".  .  .  0  0  0 -1  .  1  .  0  0  0  0  0",
            ".  .  .  .  .  0  0 -1  0  1  0  0  0  0  0",
            ".  .  .  .  .  . -1  . -3  .  0  0  0  0  .",
            ".  .  .  .  .  .  .  .  0  0  0  0  0  0  .",
        ]);
        assert!(matches!(even.site(Building::House), Site::Here(_)), "{:?}", even.site(Building::House));
        let uneven = land(&[
            ".  .  .  .  .  .  .  .  .  .  .  .  .  .  .",
            ".  .  .  . -1  .  .  .  .  .  .  .  .  .  .",
            ".  .  . -1 -1  .  .  2  2  2  .  .  .  . -1",
            ".  .  .  . -1  . -1 -1 -1 -1  .  .  . -1 -1",
            ".  .  0  0  .  .  . -1  .  . -1 -1 -1 -1  .",
            "-1  .  0  0  0  0 -1  . -2  . -3  0  .  .  .",
            "0  0  0  0  0  0 -1 -1  .  .  0  .  .  .  .",
            "0  0  0  0  0 -1 -1 -1 -1  .  .  .  .  .  .",
            "0  0  0  0  0  0  0  0  0  .  .  .  .  .  .",
            ".  .  .  .  0  0  0  .  .  .  .  .  .  .  .",
        ]);
        assert!(even.is_from_above() && uneven.is_from_above() && !land(&[]).is_from_above());
        let Site::There(right, far) = uneven.site(Building::House) else { panic!("{:?}", uneven.site(Building::House)) };
        assert!((-120.0..-60.0).contains(&right) && (2.0..5.0).contains(&far), "to the left: {right} {far}");
        assert!(matches!(land(&[]).site(Building::House), Site::There(..)), "nobody builds where nothing can be seen");
    }
}
