//! A game that is seen through somebody's eyes: one thinks, slowly, about what is on the picture, and meanwhile the body goes on.
use crate::{
    Leave, OwnWindow, Reading, Window, WindowTarget,
    blocks::Eyes,
    steer::{Body, Controls, Facing, Order, Reins, Stroke, drive},
    window::{End, No},
};
use helios_core::{Problem, Rect};
use helios_platform::Picture;
use std::{
    collections::VecDeque,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc,
    },
    time::{Duration, Instant},
};

/// What the coach gets to see: only the game, with the cross-hairs in the middle.
pub struct Glance {
    pub picture: Picture,
    /// Everything looks as it did a while ago, whatever was done. Who hops on the spot comes by the same view again and again.
    pub is_same: bool,
    /// Where the head points in the picture.
    pub facing: Facing,
    /// So often since the last glance something under the cross-hairs has become something else at once.
    pub changes: usize,
    /// The picture in its full size, if it is taken from straight above: see `build`.
    pub above: Option<Picture>,
    /// How many strokes are done since the game began, and how many are still to come.
    pub strokes: (usize, usize),
}

/// What comes next.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    Do(Order),
    /// These from now on, one after the other. Nobody is needed for them, so whoever is asked meanwhile may just wait.
    Strokes(Vec<Stroke>),
    /// Whatever was ordered goes on.
    Wait,
    /// The wish is fulfilled, or nothing more can be done for it. In words for the user.
    Over {
        words: String,
        is_done: bool,
    },
}

/// Who gives the orders. It gets what is seen now and may take its time.
pub trait Coach {
    fn next(&mut self, glance: &Glance) -> Result<Next, Problem>;
}

/// The game in the picture of its window. It lies at the lower edge, below the bar of the window.
pub fn crop(picture: &Picture, (width, height): (f64, f64)) -> Picture {
    let scale = f64::from(picture.width) / picture.captured.width.max(1.0);
    let wide = ((width * scale) as u32).clamp(1, picture.width);
    let high = ((height * scale) as u32).clamp(1, picture.height);
    let (left, top) = ((picture.width - wide) / 2, picture.height - high);
    let row = |y: u32| {
        let from = ((y * picture.width + left) * 4) as usize;
        &picture.rgba[from..from + wide as usize * 4]
    };
    let captured = picture.captured;
    Picture {
        rgba: (top..picture.height).flat_map(row).copied().collect(),
        width: wide,
        height: high,
        captured: Rect::new(captured.x + f64::from(left) / scale, captured.y + f64::from(top) / scale, f64::from(wide) / scale, f64::from(high) / scale),
    }
}

/// Smaller, because the model needs time for every pixel.
fn shrink(picture: Picture, widest: u32) -> Picture {
    let by = picture.width.div_ceil(widest).max(1);
    if by == 1 {
        return picture;
    }
    let (width, height) = (picture.width / by, picture.height / by);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            for part in 0..4 {
                let sum: u32 =
                    (0..by * by).map(|at| u32::from(picture.rgba[(((y * by + at / by) * picture.width + x * by + at % by) * 4 + part) as usize])).sum();
                rgba.push((sum / (by * by)) as u8);
            }
        }
    }
    Picture { rgba, width, height, captured: picture.captured }
}
const WIDEST: u32 = 900;

/// The body of a window that must stay at its page. It looks now and then whether it still is, before anything is pressed there.
struct AtHome<'a> {
    window: &'a mut OwnWindow,
    home: &'a WindowTarget,
    seen: Option<Instant>,
}
const LOOKS_AGAIN: Duration = Duration::from_millis(700);
impl AtHome<'_> {
    fn check(&mut self, leave: &Leave) -> Result<(), No> {
        if self.seen.is_none_or(|seen| seen.elapsed() > LOOKS_AGAIN) {
            let (here, _) = Window::look(self.window, &Reading::Keyboard, leave)?;
            if !self.window.is(self.home, &here) {
                return Err(No::End(End::Left(here.address)));
            }
            self.seen = Some(Instant::now());
        }
        Ok(())
    }
}
impl Body for AtHome<'_> {
    fn key(&mut self, name: &str, is_down: bool, leave: &Leave) -> Result<(), No> {
        // Letting go is always right.
        if is_down {
            self.check(leave)?;
        }
        self.window.key(name, is_down, leave)
    }
    fn look(&mut self, right: f64, down: f64, leave: &Leave) -> Result<(), No> {
        Body::look(self.window, right, down, leave)
    }
    fn button(&mut self, is_right: bool, is_down: bool, leave: &Leave) -> Result<(), No> {
        if is_down {
            self.check(leave)?;
        }
        self.window.button(is_right, is_down, leave)
    }
}

const WIDE: usize = 64;
const HIGH: usize = 36;
/// A small grey picture, to compare views with.
fn thumb(picture: &Picture) -> Vec<f64> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    // Without the edges, where games put what never moves. The middle has the cross-hairs, but those are small.
    let (top, bottom) = (height / 5, height * 3 / 4);
    let grey = |x: usize, y: usize| picture.rgba[(y * width + x) * 4..][..3].iter().map(|part| f64::from(*part)).sum::<f64>() / 3.0;
    let cell = |column: usize, row: usize| {
        let (x, y) = (column * width / WIDE, top + row * (bottom - top) / HIGH);
        let (right, down) = ((width / WIDE).max(1), ((bottom - top) / HIGH).max(1));
        let places = (0..down).step_by(3).flat_map(|dy| (0..right).step_by(3).map(move |dx| (dx, dy)));
        let all: Vec<_> = places.map(|(dx, dy)| grey((x + dx).min(width - 1), (y + dy).min(height - 1))).collect();
        all.iter().sum::<f64>() / all.len() as f64
    };
    (0..HIGH).flat_map(|row| (0..WIDE).map(move |column| (column, row))).map(|(column, row)| cell(column, row)).collect()
}
fn differs(one: &[f64], other: &[f64]) -> f64 {
    one.iter().zip(other).map(|(one, other)| (one - other).abs()).sum::<f64>() / one.len().max(1) as f64
}

/// The colour around the cross-hairs, without them.
fn middle(picture: &Picture) -> [f64; 3] {
    let (x, y, by) = (picture.width / 2, picture.height / 2, (picture.height / 30).max(2));
    let ring = (y.saturating_sub(by)..(y + by).min(picture.height))
        .flat_map(|row| (x.saturating_sub(by)..(x + by).min(picture.width)).map(move |column| (column, row)));
    let (mut sum, mut count) = ([0.0; 3], 0.0);
    for (column, row) in ring.filter(|(column, row)| column.abs_diff(x) > by / 3 && row.abs_diff(y) > by / 3) {
        let at = ((row * picture.width + column) * 4) as usize;
        (0..3).for_each(|part| sum[part] += f64::from(picture.rgba[at + part]));
        count += 1.0;
    }
    sum.map(|sum| sum / f64::max(count, 1.0))
}

/// What was seen lately.
#[derive(Default)]
struct Memory {
    views: VecDeque<Seen>,
    changes: usize,
}
struct Seen {
    at: Instant,
    facing: Facing,
    view: Vec<f64>,
    middle: [f64; 3],
}
/// So much more another colour, at once, is something else.
const CHANGED: f64 = 14.0;
impl Memory {
    fn note(&mut self, picture: &Picture, facing: Facing, at: Instant) {
        let now = Seen { at, facing, view: thumb(picture), middle: middle(picture) };
        // While the head turns everything changes, and while one walks a little of everything does.
        if let Some(last) = self.views.back().filter(|last| last.facing == now.facing && differs(&last.view, &now.view) < CHANGED / 2.0)
            && last.middle.iter().zip(now.middle).any(|(last, now)| (last - now).abs() > CHANGED)
        {
            self.changes += 1;
        }
        self.views.push_back(now);
        while self.views.front().is_some_and(|seen| at - seen.at > REMEMBERS) {
            self.views.pop_front();
        }
    }
    /// Whether it looked just like this a while ago with the head turned the same way. Whoever gets on sees something else by then, and
    /// whoever hops in a pit and turns to and fro comes by the same views again and again.
    fn has_seen(&self, view: &[f64], facing: Facing, now: Instant) -> bool {
        let is_there = |seen: &Seen| (seen.facing.right - facing.right).abs() < SAME_WAY && (seen.facing.down - facing.down).abs() < SAME_WAY;
        self.views.iter().filter(|seen| now - seen.at > GETS_ON && is_there(seen)).any(|seen| differs(&seen.view, view) < STILL)
    }
}

/// Degrees in one step of the search, if the game turns as fast as it should.
const STEP: f64 = 4.0;
/// It is looked for until the view must have gone around one and a half times.
const MOST_STEPS: usize = 135;
/// If the view is not more different than this after a few steps, it does not turn: the game has not begun.
const TURNED: f64 = 8.0;
/// Two views closer than this are the same. Clouds and water move.
const STILL: f64 = 3.0;

/// How many pixels of the mouse turn the view by one degree: it turns until the first view is there again, which is once around.
/// None if nothing turns or it never comes back.
pub fn pixels_for_a_degree(body: &mut dyn Body, eyes: &dyn Eyes, around: f64, leave: &Leave) -> Result<Option<f64>, No> {
    let look = || {
        // The game shows a movement with its next picture, not at once.
        std::thread::sleep(DRAWS);
        eyes.newest(Instant::now()).map(|picture| thumb(&picture)).map_err(|_| No::End(End::Gone))
    };
    let pixels = around / 360.0 * STEP;
    let first = look()?;
    let mut seen: Vec<f64> = vec![];
    for step in 1..=MOST_STEPS {
        body.look(pixels, 0.0, leave)?;
        seen.push(differs(&first, &look()?));
        let most = seen.iter().copied().fold(0.0, f64::max);
        if step == 12 && most < TURNED {
            return Ok(None);
        }
        // Far away from the first view, back at it, and leaving it again.
        if let [.., before, at, after] = seen[..]
            && step > 45
            && at < most * 0.4
            && at <= before
            && at < after
        {
            // Between two steps, by where the two sides of the valley meet.
            let shift = (before - after) / (2.0 * (before.max(after) - at)).max(1e-6);
            body.look(-pixels, 0.0, leave)?;
            return Ok(Some(((step - 1) as f64 + shift.clamp(-0.5, 0.5)) * pixels / 360.0));
        }
    }
    Ok(None)
}
const DRAWS: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 18 });

/// What it takes to play.
pub(crate) struct Stage<'a> {
    pub eyes: &'a (dyn Eyes + Sync),
    pub controls: &'a Controls,
    /// The size of the game in its window.
    pub size: (f64, f64),
    /// Where the game is, and it has to stay there.
    pub home: &'a WindowTarget,
    /// Pixels of the mouse for one degree.
    pub pixels: f64,
    /// Knows where the head points, also after a break.
    pub reins: &'a Reins,
}

/// Plays until the coach has nothing more to say, or something ends it. The coach thinks on this thread, the body moves on another.
pub(crate) fn explore(
    window: &mut OwnWindow,
    stage: &Stage,
    coach: &mut dyn Coach,
    leave: &Leave,
    goes_on: &(dyn Fn() -> bool + Sync),
) -> Result<(String, bool), No> {
    let reins = stage.reins;
    reins.begin();
    let mut body = AtHome { window, home: stage.home, seen: None };
    std::thread::scope(|scope| {
        let (tell, told) = mpsc::channel();
        let (at, own, controls, pixels) = (reins, leave.clone(), stage.controls, stage.pixels);
        scope.spawn(move || _ = tell.send(drive(&mut body, at, controls, pixels, &own, goes_on)));
        // What was seen while the coach thought. It is looked at all the time, or hopping on the spot would look like getting on.
        let memory = Mutex::new(Memory::default());
        let is_over = AtomicBool::new(false);
        let (memory, over, at) = (&memory, &is_over, reins);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                while !over.load(SeqCst) {
                    let facing = at.facing();
                    let Ok(picture) = stage.eyes.newest(Instant::now()) else { break };
                    let picture = crop(&picture, stage.size);
                    memory.lock().unwrap_or_else(PoisonError::into_inner).note(&picture, facing, Instant::now());
                    std::thread::sleep(Duration::from_millis(40));
                }
            });
            let mut result = loop {
                if let Err(end) = leave.check() {
                    break Err(end.into());
                }
                if reins.is_over() {
                    break Err(No::End(End::Gone)); // why, the body tells
                }
                let facing = reins.facing();
                let Ok(picture) = stage.eyes.newest(Instant::now()) else { break Err(No::End(End::Gone)) };
                let picture = crop(&picture, stage.size);
                // From the same size as all the others: fine grass looks different when it is smaller.
                let view = thumb(&picture);
                let above = (facing.down > 80.0).then(|| picture.clone());
                let picture = shrink(picture, WIDEST);
                let (is_same, changes) = {
                    let mut memory = memory.lock().unwrap_or_else(PoisonError::into_inner);
                    (memory.has_seen(&view, facing, Instant::now()), std::mem::take(&mut memory.changes))
                };
                match coach.next(&Glance { picture, is_same, facing, changes, above, strokes: reins.strokes() }) {
                    Ok(Next::Do(order)) => {
                        reins.give(order, facing);
                    }
                    Ok(Next::Strokes(strokes)) => reins.give_strokes(strokes),
                    Ok(Next::Wait) => {}
                    Ok(Next::Over { words, is_done }) => break Ok((words, is_done)),
                    Err(problem) => break Err(No::Say(format!("{:?} {}", problem.code, problem.detail))),
                }
            };
            reins.end();
            // The body lets go of everything before this ends, whoever ended it.
            if let Ok(Err(why)) = told.recv_timeout(Duration::from_secs(1)) {
                result = Err(why);
            }
            over.store(true, SeqCst);
            result
        })
    })
}
const REMEMBERS: Duration = Duration::from_secs(6);
/// By then somebody who walks has come four steps further.
const GETS_ON: Duration = Duration::from_millis(1300);
/// Degrees between two directions that are the same.
const SAME_WAY: f64 = 2.0;

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::{Arbiter, Rect, StopSignal};
    use std::{cell::Cell, rc::Rc};

    /// A room with something else in every direction. The view is a part of its wall.
    struct Room {
        at: Rc<Cell<f64>>,
        around: f64,
    }
    impl Eyes for Room {
        fn newest(&self, _: Instant) -> Result<Picture, Problem> {
            let (width, height) = (320usize, 200usize);
            let mut rgba = Vec::with_capacity(width * height * 4);
            for y in 0..height {
                for x in 0..width {
                    let turn = (self.at.get() / self.around + (x as f64 / width as f64) * 0.2).rem_euclid(1.0) * std::f64::consts::TAU;
                    let wall = 120.0 + 50.0 * turn.sin() + 40.0 * (3.0 * turn + 1.0).sin() + 25.0 * (7.0 * turn + y as f64 / 40.0).sin();
                    rgba.extend([wall as u8, wall as u8, wall as u8, 255]);
                }
            }
            Ok(Picture { rgba, width: width as u32, height: height as u32, captured: Rect::default() })
        }
    }
    struct Neck(Rc<Cell<f64>>);
    impl Body for Neck {
        fn key(&mut self, _: &str, _: bool, _: &Leave) -> Result<(), No> {
            Ok(())
        }
        fn look(&mut self, right: f64, _: f64, _: &Leave) -> Result<(), No> {
            self.0.set(self.0.get() + right);
            Ok(())
        }
        fn button(&mut self, _: bool, _: bool, _: &Leave) -> Result<(), No> {
            Ok(())
        }
    }

    #[test]
    fn finds_out_how_far_once_around_is() {
        for around in [1500.0, 2000.0, 2800.0] {
            let at = Rc::new(Cell::new(0.0));
            let (stop, arbiter) = (StopSignal::default(), Arbiter::default());
            let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
            let found = pixels_for_a_degree(&mut Neck(at.clone()), &Room { at, around }, 2000.0, &leave).unwrap().unwrap() * 360.0;
            assert!((found - around).abs() < around * 0.01, "{around}: {found}");
        }
    }

    #[test]
    fn sees_that_nothing_turns() {
        let (stop, arbiter) = (StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let elsewhere = Rc::new(Cell::new(0.0));
        let found = pixels_for_a_degree(&mut Neck(elsewhere), &Room { at: Rc::default(), around: 2000.0 }, 2000.0, &leave);
        assert_eq!(found.unwrap(), None);
    }

    #[test]
    fn notices_when_something_breaks_and_when_nothing_moves() {
        let shows = |middle: u8, all: u8| {
            let is_middle = |at: usize| (at % 200).abs_diff(100) < 12 && (at / 200).abs_diff(60) < 12;
            let rgba = (0..200 * 120).flat_map(|at| if is_middle(at) { [middle, middle, middle, 255] } else { [all, 90, 60, 255] }).collect();
            Picture { rgba, width: 200, height: 120, captured: Rect::default() }
        };
        let (mut memory, start, ahead) = (Memory::default(), Instant::now() - Duration::from_secs(1), Facing::default());
        let mut at = start;
        let mut note = |memory: &mut Memory, middle, all, facing| {
            at += Duration::from_millis(50);
            memory.note(&shows(middle, all), facing, at);
            std::mem::take(&mut memory.changes)
        };
        assert_eq!((note(&mut memory, 100, 100, ahead), note(&mut memory, 104, 100, ahead)), (0, 0), "a little nearer");
        assert_eq!(note(&mut memory, 160, 100, ahead), 1);
        assert_eq!(note(&mut memory, 100, 100, Facing { right: 3.0, down: 0.0 }), 0, "the head has turned");
        assert_eq!(note(&mut memory, 160, 200, Facing { right: 3.0, down: 0.0 }), 0, "all of it is something else");
        let (later, away) = (start + Duration::from_secs(2), Facing { right: -20.0, down: 0.0 });
        assert!(memory.has_seen(&thumb(&shows(160, 100)), ahead, later));
        assert!(!memory.has_seen(&thumb(&shows(160, 100)), away, later), "seen, but with the head turned another way");
        assert!(!memory.has_seen(&thumb(&shows(160, 100)), ahead, start + Duration::from_millis(800)), "only just now");
        assert!(!memory.has_seen(&thumb(&shows(160, 140)), ahead, later));
    }

    #[test]
    fn the_coach_sees_only_the_game() {
        // A bar of 20 points over a game of 100 × 60, two pixels for a point.
        let rgba = (0..160 * 200).flat_map(|at| if at / 200 < 40 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
        let window = Picture { rgba, width: 200, height: 160, captured: Rect::new(10.0, 10.0, 100.0, 80.0) };
        let game = crop(&window, (100.0, 60.0));
        assert_eq!((game.width, game.height, game.captured), (200, 120, Rect::new(10.0, 30.0, 100.0, 60.0)));
        assert!(game.rgba.chunks(4).all(|pixel| pixel == [0, 0, 255, 255]));
        let small = shrink(game, 100);
        assert_eq!((small.width, small.height, small.rgba.len()), (100, 60, 24_000));
    }
}
