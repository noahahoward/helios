//! Plays a falling-blocks game by looking at it: every frame is read, and nothing else is known about the game than its keys.
use crate::{
    Gate, Leave, OwnWindow,
    parts::key,
    tetris::{Board, HEIGHT, Piece, way},
    well::{Look, Well},
    window::{End, No},
};
use helios_actions::Combo;
use helios_core::Problem;
use helios_platform::Picture;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// What it needs to see. The time is when the frame may be from at the earliest.
pub trait Eyes {
    fn newest(&self, since: Instant) -> Result<Picture, Problem>;
}

/// The keys of the game, and where it shows what comes next, in squares from the top left of the field.
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    pub turn: &'static str,
    pub left: &'static str,
    pub right: &'static str,
    pub drop: &'static str,
    /// One square down. A new piece begins above the field, and this brings it to where it can be seen.
    pub down: &'static str,
    /// Left, top, right, bottom.
    pub next: Option<(f64, f64, f64, f64)>,
}

impl Rules {
    pub fn keys(&self) -> Vec<Combo> {
        [self.turn, self.left, self.right, self.drop, self.down].iter().filter_map(|name| key(name)).collect()
    }
}

/// How a game went.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub rows: u32,
    pub pieces: u32,
    /// Pieces that came to lie elsewhere than meant.
    pub missed: u32,
    pub is_lost: bool,
    /// Milliseconds spent waiting for the next piece, for the field to look as expected, and for a piece to be where it belongs.
    pub waits: [u32; 4],
    pub looks: u32,
}

impl Tally {
    /// Both together. The last one says whether it was lost.
    pub fn and(self, later: Self) -> Self {
        let waits = std::array::from_fn(|at| self.waits[at] + later.waits[at]);
        let (rows, pieces, missed) = (self.rows + later.rows, self.pieces + later.pieces, self.missed + later.missed);
        Self { rows, pieces, missed, is_lost: later.is_lost, waits, looks: self.looks + later.looks }
    }
}

/// Without a piece for this long the game is over, or it waits for something.
const NOTHING_FALLS: Duration = Duration::from_secs(6);
/// The board has to look as expected, unless it goes on looking otherwise for this long.
const SETTLES: Duration = Duration::from_millis(700);
/// How far apart keys are pressed.
const BEAT: Duration = Duration::from_millis(18);
const SLOWEST_BEAT: Duration = Duration::from_millis(60);
/// So often a piece that is not whole yet is pulled down.
const PULLS: Duration = Duration::from_millis(45);
/// How long a piece may take to move after its keys.
const MOVES: Duration = Duration::from_millis(250);

/// What the colours of the pieces are, learned from those that fell.
#[derive(Default)]
struct Colours(HashMap<Piece, [u8; 3]>);
impl Colours {
    fn learn(&mut self, piece: Piece, look: &Look, (top, left): (usize, usize)) {
        let colour = look.squares[top..(top + 4).min(HEIGHT)].iter().flat_map(|row| row[left..].iter().flatten()).next();
        if let Some(colour) = colour {
            self.0.insert(piece, *colour);
        }
    }

    /// The piece that is shown in this part of the picture, by its colour.
    fn shown(&self, picture: &Picture, well: &Well, (left, top, right, bottom): (f64, f64, f64, f64)) -> Option<Piece> {
        let place = |begin: f64, squares: f64| (begin + squares * well.square).max(0.0) as usize;
        let (mut sum, mut count) = ([0u32; 3], 0u32);
        for y in (place(well.top, top)..place(well.top, bottom).min(picture.height as usize)).step_by(2) {
            for x in (place(well.left, left)..place(well.left, right).min(picture.width as usize)).step_by(2) {
                let at = (y * picture.width as usize + x) * 4;
                let colour = &picture.rgba[at..at + 3];
                let (most, least) = (colour.iter().max()?, colour.iter().min()?);
                // Only what has a real colour. Shine and shadow have little.
                if *most > 90 && most - least > 70 {
                    sum.iter_mut().zip(colour).for_each(|(sum, value)| *sum += u32::from(*value));
                    count += 1;
                }
            }
        }
        if count < 12 {
            return None;
        }
        // The shine makes it brighter or darker, so only how the three stand to each other counts.
        let turned = |colour: [f64; 3]| {
            let length = colour.iter().map(|value| value * value).sum::<f64>().sqrt().max(1.0);
            colour.map(|value| value / length)
        };
        let seen = turned(sum.map(|sum| f64::from(sum) / f64::from(count)));
        let far = |known: &[u8; 3]| turned(known.map(f64::from)).iter().zip(seen).map(|(one, other)| (one - other).powi(2)).sum::<f64>();
        self.0
            .iter()
            .map(|(piece, colour)| (*piece, far(colour)))
            .min_by(|one, other| one.1.total_cmp(&other.1))
            .filter(|(_, far)| *far < 0.03)
            .map(|(piece, _)| piece)
    }
}

/// Whether to go on, asked after every piece.
/// None is the end, otherwise it waits so long before the next piece.
pub type GoesOn<'a> = dyn FnMut(&Tally) -> Option<Duration> + 'a;

/// Plays until the game is lost, `goes_on` says no, or something ends it. The field has to be on the picture, with a piece in it.
pub fn play(eyes: &dyn Eyes, well: &Well, gate: &mut Gate, rules: &Rules, goes_on: &mut GoesOn) -> Result<Tally, No> {
    let keys = |name: &str| key(name).ok_or(No::End(End::Gone));
    let (turn, left, right, drop, down) = (keys(rules.turn)?, keys(rules.left)?, keys(rules.right)?, keys(rules.drop)?, keys(rules.down)?);
    let blind = |_: Problem| No::End(End::Gone);
    let (mut tally, mut colours) = (Tally::default(), Colours::default());
    // How the field should look now, and since when it has been waited for.
    let (mut expected, mut waits, mut since) = (None::<Board>, Instant::now(), Instant::now());
    let mut pulled = Instant::now();
    let mut nothing = None::<Instant>;
    let mut beat = BEAT;
    loop {
        gate.check()?;
        let picture = eyes.newest(since).map_err(blind)?;
        since = Instant::now();
        let look = well.look(&picture);
        tally.looks += 1;
        let Some((piece, turns, top, at, board)) = look.piece() else {
            nothing = Some(Instant::now());
            if waits.elapsed() > NOTHING_FALLS {
                return Ok(Tally { is_lost: true, ..tally });
            }
            if pulled.elapsed() > PULLS {
                gate.press(&down)?;
                pulled = Instant::now();
            }
            continue;
        };
        // While rows disappear or a piece is still landing, the field looks like nothing in particular.
        if expected.is_some_and(|expected| expected != board) {
            if waits.elapsed() < SETTLES {
                continue;
            }
            tally.missed += 1;
        }
        let ms = |time: Duration| time.as_millis() as u32;
        let seen = nothing.take().unwrap_or(waits);
        tally.waits[0] += ms(seen.saturating_duration_since(waits));
        tally.waits[1] += ms(seen.elapsed());
        colours.learn(piece, &look, (top, at));
        let next = rules.next.and_then(|part| colours.shown(&picture, well, part));
        let Some(goal) = board.choose(piece, next) else { return Ok(Tally { is_lost: true, ..tally }) };
        let (spins, steps) = way(piece, turns, at, goal);
        let began = Instant::now();
        let ways = std::iter::repeat_n(&turn, spins).chain(std::iter::repeat_n(if steps < 0 { &left } else { &right }, steps.unsigned_abs() as usize));
        for key in ways {
            gate.press(key)?;
            gate.pause(beat)?;
        }
        // It is only let go where it was meant to be. If a key was lost, the rest of the way is found anew from where it is.
        let pressed = Instant::now();
        tally.waits[3] += ms(began.elapsed());
        let is_there = loop {
            if spins == 0 && steps == 0 {
                break true;
            }
            gate.check()?;
            let look = well.look(&eyes.newest(Instant::now()).map_err(blind)?);
            let shape = piece.ways()[goal.turns].0;
            if look.piece().is_some_and(|(now, turns, _, at, _)| now == piece && piece.ways()[turns].0 == shape && at == goal.left) {
                break true;
            }
            if pressed.elapsed() > MOVES {
                break false;
            }
        };
        tally.waits[2] += ms(pressed.elapsed());
        (since, waits) = (Instant::now(), Instant::now());
        if !is_there {
            // Most games take one key with each of their own pictures. This one takes longer for those.
            beat = (beat + BEAT / 4).min(SLOWEST_BEAT);
            expected = Some(board);
            continue;
        }
        gate.press(&drop)?;
        let (after, rows) = board.drop(piece, goal).unwrap_or((board, 0));
        (expected, waits, since) = (Some(after), Instant::now(), Instant::now());
        (tally.rows, tally.pieces) = (tally.rows + rows, tally.pieces + 1);
        let Some(rest) = goes_on(&tally) else { return Ok(tally) };
        gate.pause(rest)?;
    }
}

/// Waits until the game has begun: presses what begins it until a field with a falling piece is on the picture.
pub fn begin(eyes: &dyn Eyes, window: &mut OwnWindow, (frame, x, y): (&str, f64, f64), leave: &Leave, patience: Duration) -> Result<Well, No> {
    let (start, mut tapped) = (Instant::now(), None::<Instant>);
    loop {
        leave.check()?;
        if let Ok(picture) = eyes.newest(Instant::now())
            && let Some(well) = Well::find(&picture)
            && well.look(&picture).piece().is_some_and(|(.., board)| board.count() == 0)
        {
            return Ok(well);
        }
        if start.elapsed() > patience {
            return Err(No::Say("the game does not begin".into()));
        }
        // Not more often, or the second press ends what the first has begun.
        if tapped.is_none_or(|tapped| tapped.elapsed() > Duration::from_millis(2500))
            && let Some((left, top, width, height)) = window.place_of(frame, leave)
        {
            window.tap(left + width * x, top + height * y, leave)?;
            tapped = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
