//! Clicks something again and again wherever it comes up, faster than a model can look. A model has shown once where it is. From then on only
//! the pictures of the window count: how it looked there is remembered, and every new frame is searched for that. Nothing is known about the
//! page or the program, and nothing is read from them.
use crate::blocks::Eyes;
use helios_core::{Point, Problem, Rect};
use helios_platform::Picture;
use std::time::{Duration, Instant};

/// Two colours this close, for each of red, green and blue, are one surface.
const SAME_SURFACE: i32 = 20;
/// It is compared at so many places across and down, a little beyond its edges, so that what is around it counts too.
const PLACES: usize = 10;
const BEYOND: f64 = 0.12;
/// The mean difference of one colour up to which it is the same thing, of 255. And of its middle alone, which decides most places at once.
const ALIKE: i32 = 16;
const ALIKE_MIDDLE: i32 = 36;
/// Inside it is compared dot by dot, at so many places across and down. So few of them may look otherwise, or something else is drawn on it, such as a
/// word: the mean of all of it would hardly change.
const DOTS: usize = 28;
const OTHER_DOT: i32 = 56;
const OTHER_DOTS: usize = 24;
/// Side of what has no surface of its own, such as a symbol, in points.
const SYMBOL: f64 = 28.0;
/// Something larger than this part of the picture is its ground.
const GROUND: f64 = 0.2;
const LEAST: f64 = 5.0;
/// If more than so many places look like it, it tells nothing.
const MOST_ALIKE: usize = 6;

/// How something looks: colours at places around its middle, in pixels.
#[derive(Debug, Clone)]
pub struct Look {
    places: Vec<(i32, i32, [u8; 3])>,
    /// Its middle comes first and decides quickly.
    middle: [usize; 4],
    wide: f64,
    high: f64,
    dots: Vec<(i32, i32, [u8; 3])>,
}

fn size(picture: &Picture) -> (i32, i32) {
    (picture.width as i32, picture.height as i32)
}
fn colour(picture: &Picture, x: i32, y: i32) -> Option<[u8; 3]> {
    let (width, height) = size(picture);
    if x < 0 || y < 0 || x >= width || y >= height {
        return None;
    }
    let at = (y as usize * width as usize + x as usize) * 4;
    picture.rgba.get(at..at + 3).and_then(|part| part.try_into().ok())
}
fn gap(one: [u8; 3], other: [u8; 3]) -> i32 {
    one.iter().zip(other).map(|(one, other)| i32::from(one.abs_diff(other))).max().unwrap_or(0)
}

/// The edges of the surface this place lies on: left, top, right, bottom. None if it is no surface, or the ground of everything.
fn surface(picture: &Picture, (x, y): (i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let ((width, height), seed) = (size(picture), colour(picture, x, y)?);
    let is_same = |x: i32, y: i32| colour(picture, x, y).is_some_and(|there| gap(seed, there) <= SAME_SURFACE);
    let most = (f64::from(width) * f64::from(height) * GROUND) as usize;
    let mut seen = vec![false; width as usize * height as usize];
    let (mut open, mut edges, mut count) = (vec![(x, y)], (x, y, x, y), 0);
    while let Some((x, y)) = open.pop() {
        if !is_same(x, y) || std::mem::replace(&mut seen[y as usize * width as usize + x as usize], true) {
            continue;
        }
        count += 1;
        if count > most {
            return None;
        }
        edges = (edges.0.min(x), edges.1.min(y), edges.2.max(x), edges.3.max(y));
        open.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
    }
    let (wide, high) = (f64::from(edges.2 - edges.0 + 1), f64::from(edges.3 - edges.1 + 1));
    (wide >= LEAST && high >= LEAST && count as f64 > wide * high * 0.3).then_some(edges)
}

impl Look {
    /// What lies at this place of the screen. None if it cannot be told from everything else in the picture.
    pub fn learn(picture: &Picture, at: Point) -> Option<(Self, Point)> {
        let scale = f64::from(picture.width) / picture.captured.width;
        let spot = (((at.x - picture.captured.x) * scale) as i32, ((at.y - picture.captured.y) * scale) as i32);
        colour(picture, spot.0, spot.1)?;
        let (left, top, right, bottom) = surface(picture, spot).unwrap_or_else(|| {
            let half = (SYMBOL * scale / 2.0) as i32;
            (spot.0 - half, spot.1 - half, spot.0 + half, spot.1 + half)
        });
        let (wide, high) = (f64::from(right - left + 1), f64::from(bottom - top + 1));
        let middle = (f64::from(left) + wide / 2.0, f64::from(top) + high / 2.0);
        let mut places = vec![];
        for row in 0..PLACES {
            for column in 0..PLACES {
                let part = |number: usize| (number as f64 / (PLACES - 1) as f64 - 0.5) * (1.0 + 2.0 * BEYOND);
                let (x, y) = ((part(column) * wide) as i32, (part(row) * high) as i32);
                if let Some(colour) = colour(picture, middle.0 as i32 + x, middle.1 as i32 + y) {
                    places.push((x, y, colour));
                }
            }
        }
        let mut nearest: Vec<usize> = (0..places.len()).collect();
        nearest.sort_by_key(|place| places[*place].0.pow(2) + places[*place].1.pow(2));
        let mut dots = vec![];
        for row in 0..DOTS {
            for column in 0..DOTS {
                // Not the edge itself, which falls between two pixels.
                let part = |number: usize| (number as f64 / (DOTS - 1) as f64 - 0.5) * 0.84;
                let (x, y) = ((part(column) * wide) as i32, (part(row) * high) as i32);
                dots.extend(colour(picture, middle.0 as i32 + x, middle.1 as i32 + y).map(|colour| (x, y, colour)));
            }
        }
        let look = Self { middle: nearest.get(..4)?.try_into().ok()?, places, wide, high, dots };
        let all = look.all(picture);
        let here = all.iter().find(|(x, y, _)| f64::from((x - middle.0 as i32).abs()) < wide && f64::from((y - middle.1 as i32).abs()) < high)?;
        (all.len() <= MOST_ALIKE).then(|| (look.clone(), on_screen(picture, here.0, here.1)))
    }

    /// How much this place differs from it. None if that is clearly something else.
    fn differs(&self, picture: &Picture, x: i32, y: i32) -> Option<i32> {
        for place in self.middle {
            let (right, down, known) = self.places[place];
            if gap(known, colour(picture, x + right, y + down)?) > ALIKE_MIDDLE {
                return None;
            }
        }
        // What is cut off by the edge of the picture is compared where it can be seen.
        let (mut sum, mut count) = (0, 0);
        for (right, down, known) in &self.places {
            if let Some(there) = colour(picture, x + right, y + down) {
                sum += known.iter().zip(there).map(|(one, other)| i32::from(one.abs_diff(other))).sum::<i32>();
                count += 3;
            }
        }
        Some(sum / count.max(1))
    }

    /// Whether nothing else is drawn on it, give or take one pixel.
    fn has_same_dots(&self, picture: &Picture, x: i32, y: i32) -> bool {
        let others = |(x, y): (i32, i32)| {
            let is_other =
                |(right, down, known): &&(i32, i32, [u8; 3])| colour(picture, x + right, y + down).is_none_or(|there| gap(*known, there) > OTHER_DOT);
            self.dots.iter().filter(is_other).count()
        };
        (-1..=1).flat_map(|right| (-1..=1).map(move |down| (x + right, y + down))).any(|place| others(place) <= OTHER_DOTS)
    }

    /// Every place that looks like it, in pixels, the most alike first.
    fn all(&self, picture: &Picture) -> Vec<(i32, i32, i32)> {
        let (width, height) = size(picture);
        let step = ((self.wide.min(self.high) / 7.0) as i32).max(1);
        let mut found: Vec<(i32, i32, i32)> = vec![];
        for y in (0..height).step_by(step as usize) {
            for x in (0..width).step_by(step as usize) {
                let Some(mut best) = self.differs(picture, x, y).map(|off| (x, y, off)) else { continue };
                // To its real middle, step by step.
                let mut pace = step;
                while pace > 0 {
                    let around = [(pace, 0), (-pace, 0), (0, pace), (0, -pace)];
                    let nearer = around.iter().filter_map(|(right, down)| {
                        let (x, y) = (best.0 + right, best.1 + down);
                        self.differs(picture, x, y).map(|off| (x, y, off))
                    });
                    match nearer.min_by_key(|near| near.2).filter(|near| near.2 < best.2) {
                        Some(near) => best = near,
                        None => pace /= 2,
                    }
                }
                // Only now: a little beside its middle nothing looks like it.
                if best.2 > ALIKE || !self.has_same_dots(picture, best.0, best.1) {
                    continue;
                }
                let is_same = |known: &(i32, i32, i32)| f64::from((known.0 - best.0).abs()) < self.wide && f64::from((known.1 - best.1).abs()) < self.high;
                match found.iter_mut().find(|known| is_same(known)) {
                    Some(known) if known.2 > best.2 => *known = best,
                    Some(_) => {}
                    None => found.push(best),
                }
            }
        }
        found.sort_by_key(|place| place.2);
        found
    }

    /// Where it is on the screen now, the most alike first.
    pub fn find(&self, picture: &Picture) -> Vec<Point> {
        self.all(picture).into_iter().map(|(x, y, _)| on_screen(picture, x, y)).collect()
    }
    /// Half of it, in points: nearer than this is the same place.
    fn reach(&self, picture: &Picture) -> f64 {
        self.wide.min(self.high) / 2.0 * picture.captured.width / f64::from(picture.width)
    }
}

fn on_screen(picture: &Picture, x: i32, y: i32) -> Point {
    let Rect { x: left, y: top, width, height } = picture.captured;
    let part = |place: i32, all: u32| (f64::from(place) + 0.5) / f64::from(all);
    Point { x: left + part(x, picture.width) * width, y: top + part(y, picture.height) * height }
}

/// If it is still at the place of the last click after this long, that click did nothing.
const STILL_THERE: Duration = Duration::from_millis(220);
/// And after so many at one place it is over: it does not go away.
const IN_VAIN: u32 = 4;

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chase {
    pub clicks: u32,
    /// Clicks after which it was still there.
    pub missed: u32,
    /// From the first frame it was seen on to the end of the click.
    pub reactions: Vec<Duration>,
    /// It was not seen any more, or did not go away.
    pub is_lost: bool,
    /// The latter.
    pub is_stuck: bool,
}

/// Clicks it wherever it is, until `goes_on` says no or it is gone for longer than `patience`. `click` may refuse, and then it is over. What was done until then
/// stands in `chase` whatever ends it.
pub fn chase(
    eyes: &dyn Eyes,
    look: &Look,
    patience: Duration,
    goes_on: &mut dyn FnMut(&Chase) -> bool,
    click: &mut dyn FnMut(Point) -> Result<(), Problem>,
    chase: &mut Chase,
) -> Result<(), Problem> {
    let (mut last, mut seen): (Option<(Point, Instant, u32)>, _) = (None, Instant::now());
    while goes_on(chase) {
        let picture = eyes.newest(Instant::now())?;
        let when = Instant::now();
        let near = look.reach(&picture);
        let is_last = |at: &Point| last.as_ref().is_some_and(|(before, ..)| (at.x - before.x).hypot(at.y - before.y) < near);
        let all = look.find(&picture);
        // Somewhere new goes before where it was: the window may need a moment to take the old one away.
        let Some(at) = all.iter().find(|at| !is_last(at)).or(all.first()).copied() else {
            if seen.elapsed() > patience {
                chase.is_lost = true;
                break;
            }
            continue;
        };
        seen = when;
        let again = match &last {
            Some((_, then, _)) if is_last(&at) && then.elapsed() < STILL_THERE => continue,
            Some((_, _, times)) if is_last(&at) => times + 1,
            _ => 0,
        };
        if again > 0 {
            chase.missed += 1;
        }
        if again >= IN_VAIN {
            (chase.is_lost, chase.is_stuck) = (true, true);
            break;
        }
        click(at)?;
        chase.clicks += 1;
        chase.reactions.push(when.elapsed());
        last = Some((at, Instant::now(), again));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::ErrorCode;
    use std::cell::{Cell, RefCell};

    const SEEN: Rect = Rect { x: 100.0, y: 50.0, width: 800.0, height: 800.0 };
    const CELL: f64 = 50.0;

    /// A grid of 16 by 16 as it is drawn at two pixels for a point, with one blue cell.
    fn grid(cell: Option<(u32, u32)>) -> Picture {
        let (side, mut rgba) = (1600u32, vec![]);
        for y in 0..side {
            for x in 0..side {
                let is_line = x % 100 < 3 || y % 100 < 3;
                let colour = match cell {
                    _ if is_line => [95, 112, 142],
                    Some(cell) if (x / 100, y / 100) == cell => [88, 158, 248],
                    _ => [26, 31, 44],
                };
                rgba.extend([colour[0], colour[1], colour[2], 255]);
            }
        }
        Picture { rgba, width: side, height: side, captured: SEEN }
    }
    fn middle((x, y): (u32, u32)) -> Point {
        Point { x: SEEN.x + (f64::from(x) + 0.5) * CELL, y: SEEN.y + (f64::from(y) + 0.5) * CELL }
    }
    fn run(
        window: &Window,
        look: &Look,
        patience: u64,
        goes_on: &mut dyn FnMut(&Chase) -> bool,
        click: &mut dyn FnMut(Point) -> Result<(), Problem>,
    ) -> (Chase, bool) {
        let mut done = Chase::default();
        let is_ok = chase(window, look, Duration::from_millis(patience), goes_on, click, &mut done).is_ok();
        (done, is_ok)
    }
    fn is_in(at: Point, cell: (u32, u32)) -> bool {
        let there = middle(cell);
        (at.x - there.x).abs() < CELL / 4.0 && (at.y - there.y).abs() < CELL / 4.0
    }

    #[test]
    fn knows_again_what_it_was_shown_once() {
        // Shown a little beside its middle, as a model would.
        let shown = middle((3, 4));
        let (look, at) = Look::learn(&grid(Some((3, 4))), Point { x: shown.x + 11.0, y: shown.y - 9.0 }).unwrap();
        assert!(is_in(at, (3, 4)));
        for cell in (0..16).map(|at| (at, (at * 7 + 3) % 16)) {
            let found = look.find(&grid(Some(cell)));
            assert!(found.len() == 1 && is_in(found[0], cell), "{cell:?}: {found:?}");
        }
        assert!(look.find(&grid(None)).is_empty());
    }

    /// Run it with `--release -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures"]
    fn how_long_one_look_takes() {
        let (look, _) = Look::learn(&grid(Some((3, 4))), middle((3, 4))).unwrap();
        let pictures: Vec<_> = (0..8).map(|at| grid(Some((at * 2, 15 - at)))).collect();
        let start = Instant::now();
        let found: usize = (0..200).map(|round| look.find(&pictures[round % 8]).len()).sum();
        println!("{found} found, {:?} for each look at 1600 x 1600", start.elapsed() / 200);
    }

    /// The colour stays, and a few thin strokes come on it.
    #[test]
    fn with_a_word_on_it_it_is_something_else() {
        let (look, _) = Look::learn(&grid(Some((3, 4))), middle((3, 4))).unwrap();
        let mut picture = grid(Some((7, 2)));
        // Three upright strokes and one across, as in a small "Buy" of white letters.
        let strokes = [(725, 235, 6, 30), (745, 235, 6, 30), (765, 235, 6, 30), (725, 247, 46, 5)];
        for (left, top, wide, high) in strokes {
            for y in top..top + high {
                for x in left..left + wide {
                    let at = (y * 1600 + x) * 4;
                    picture.rgba[at..at + 3].copy_from_slice(&[255, 255, 255]);
                }
            }
        }
        assert!(look.find(&picture).is_empty());
        assert_eq!(look.find(&grid(Some((7, 2)))).len(), 1);
    }

    #[test]
    fn what_looks_like_everything_else_is_not_learned() {
        assert!(Look::learn(&grid(Some((3, 4))), middle((9, 9))).is_none(), "one empty cell of many");
        assert!(Look::learn(&grid(None), Point { x: 0.0, y: 0.0 }).is_none(), "outside the picture");
    }

    /// A window in which another cell lights up after every hit, one frame late.
    struct Window {
        cells: RefCell<Vec<(u32, u32)>>,
        late: Cell<Option<(u32, u32)>>,
        pictures: Vec<((u32, u32), Picture)>,
    }
    impl Eyes for Window {
        fn newest(&self, _: Instant) -> Result<Picture, Problem> {
            let cell = self.late.take().or(self.cells.borrow().last().copied());
            let known = cell.and_then(|cell| self.pictures.iter().find(|(one, _)| *one == cell));
            Ok(known.map_or_else(|| grid(None), |(_, picture)| picture.clone()))
        }
    }
    fn window(cells: &[(u32, u32)]) -> Window {
        Window { cells: RefCell::new(cells.to_vec()), late: Cell::default(), pictures: cells.iter().map(|cell| (*cell, grid(Some(*cell)))).collect() }
    }

    #[test]
    fn hits_it_wherever_it_comes_up_and_each_only_once() {
        let cells = [(5, 5), (12, 1), (0, 15), (8, 8), (3, 4)];
        let window = window(&cells);
        let (look, _) = Look::learn(&window.pictures[4].1, middle((3, 4))).unwrap();
        let wrong = Cell::new(0);
        let mut click = |at: Point| {
            let cell = window.cells.borrow_mut().pop().unwrap();
            if !is_in(at, cell) {
                wrong.set(wrong.get() + 1);
            }
            window.late.set(Some(cell));
            Ok(())
        };
        let (chase, _) = run(&window, &look, 600, &mut |_| true, &mut click);
        assert_eq!((chase.clicks, chase.missed, wrong.get(), chase.is_lost), (5, 0, 0, true), "the old frame is not clicked again");
    }

    #[test]
    fn stops_when_it_does_not_go_away_or_a_click_is_refused() {
        let window = window(&[(3, 4)]);
        let (look, _) = Look::learn(&window.pictures[0].1, middle((3, 4))).unwrap();
        let (stuck, _) = run(&window, &look, 1000, &mut |_| true, &mut |_| Ok(()));
        assert!(stuck.is_lost && stuck.is_stuck && stuck.clicks == IN_VAIN, "{stuck:?}");
        let (refused, is_ok) = run(&window, &look, 1000, &mut |_| true, &mut |_| Err(Problem::new(ErrorCode::Stopped)));
        assert!(refused.clicks == 0 && !is_ok);
        let (over, _) = run(&window, &look, 1000, &mut |chase| chase.clicks < 1, &mut |_| Ok(()));
        assert_eq!((over.clicks, over.is_lost), (1, false));
    }
}
