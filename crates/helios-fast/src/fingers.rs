//! Moves the mouse and presses keys, the same way on every system. Whatever happens in between, nothing stays pressed.
use crate::{
    music::Stroke,
    takeover::{FAR, Pull, SETTLES},
};
use helios_actions::{Combo, Side};
use helios_core::{Arbiter, Epoch, ErrorCode, Glide, Hold, Point, Problem, Result};
use helios_platform::{Held, Input};
use std::{
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    thread,
    time::{Duration, Instant},
};

const fn ms(number: u64) -> Duration {
    Duration::from_millis(number)
}
/// Every pause looks this often whether Helios may still act.
const SLICE: Duration = ms(10);
const BEFORE_PRESS: Duration = ms(20);
const PRESSED: Duration = ms(35);
/// The same for a click that has to be as quick as it can be and is still noticed.
const BEFORE_STRIKE: Duration = ms(4);
const STRUCK: Duration = ms(12);
const BETWEEN_CLICKS: Duration = ms(70);
const KEY_PRESSED: Duration = ms(20);
const BETWEEN_LETTERS: Duration = ms(8);
/// Music that is later than this is no music any more.
const TOO_LATE: Duration = ms(90);
/// So often somebody is asked while it plays whether it may go on.
const ASKS: Duration = ms(150);
const BEFORE_DRAG: Duration = ms(80);
/// The place where something is dropped has to notice first that something is coming.
const BEFORE_DROP: Duration = ms(120);
/// For what is picked up only after a long press.
const LONG_PRESS: Duration = ms(700);
/// Some apps begin a drag only once the pointer has moved a little: so many small steps of so many points come first.
const NUDGES: u32 = 3;
const NUDGE: f64 = 3.0;
const BETWEEN_NUDGES: Duration = ms(16);
const DRAG_STEPS: u32 = 16;
/// Points per second, within these limits.
const DRAG_SPEED: f64 = 1600.0;
const DRAG_SHORTEST: f64 = 0.25;
const DRAG_LONGEST: f64 = 0.6;
const WHEEL_STEPS: i32 = 8;
const BETWEEN_WHEELS: Duration = ms(9);
/// One step of a glide. The eye sees no steps, and a fast display shows every one.
const GLIDE_STEP: Duration = ms(8);
/// So many movements of the mouse so early in a glide mean that the hand has not come to rest since its last click.
const STILL_MOVES: u32 = 4;
const EARLY: Duration = ms(50);
const RESTS: Duration = ms(60);
/// If the pointer is farther away than this from where Helios put it, the user has moved it.
const SAME_PLACE: f64 = 2.0;

type IsKept = Box<dyn Fn(&Combo) -> bool + Send + Sync>;

pub struct Fingers {
    input: Arc<dyn Input>,
    arbiter: Arbiter,
    /// What is pressed right now. Also the lock that puts every press before or after a stop, never into the middle of one.
    held: Mutex<Vec<Held>>,
    /// Where Helios last put the pointer.
    put: Mutex<Option<Point>>,
    /// Where the thing that hangs on the pointer was taken from.
    taken_from: Mutex<Option<Point>>,
    /// Which keys nobody may press but by `press_kept`.
    is_kept: OnceLock<IsKept>,
}

/// One action. When it ends, in whatever way, everything it holds is let go.
struct Grip<'a> {
    fingers: &'a Fingers,
    epoch: Epoch,
}
impl Drop for Grip<'_> {
    fn drop(&mut self) {
        self.fingers.let_go();
    }
}

impl Fingers {
    pub fn new(input: Arc<dyn Input>, arbiter: Arbiter) -> Self {
        Self { input, arbiter, held: Mutex::default(), put: Mutex::default(), taken_from: Mutex::default(), is_kept: OnceLock::new() }
    }

    fn held(&self) -> MutexGuard<'_, Vec<Held>> {
        self.held.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Where the pointer should be, if Helios has moved it.
    pub fn put(&self) -> Option<Point> {
        *self.put.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn pointer(&self) -> Point {
        self.input.pointer()
    }

    /// Lets go of everything, the last first. From any thread, at any time; a stop calls it. How many there were.
    pub fn let_go(&self) -> usize {
        let mut held = self.held();
        let count = held.len();
        let taken_from = self.taken_from.lock().unwrap_or_else(|broken| broken.into_inner()).take();
        if let Some(from) = taken_from.filter(|_| held.contains(&Held::Left)) {
            // Letting go drops it. Half way that could be any folder, so it goes back to where it was.
            *self.put.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(from);
            let _ = self.input.move_to(from);
        }
        while let Some(what) = held.pop() {
            // If the system refuses even this, there is nothing left to try.
            let _ = self.input.press(what, false);
        }
        count
    }

    /// `epoch` is from the moment the screen was read. Nothing begins while anything holds Helios.
    fn begin(&self, epoch: Epoch) -> Result<Grip<'_>> {
        let grip = Grip { fingers: self, epoch };
        if self.arbiter.current().is_some() { Err(Problem::new(ErrorCode::Stopped)) } else { grip.check().map(|()| grip) }
    }

    pub fn click(&self, at: Point, right: bool, times: u8, puts_back: bool, epoch: Epoch) -> Result<()> {
        let (grip, before) = (self.begin(epoch)?, self.input.pointer());
        let button = if right { Held::Right } else { Held::Left };
        grip.move_to(at)?;
        grip.wait(BEFORE_PRESS)?;
        for time in 0..times {
            if time > 0 {
                grip.wait(BETWEEN_CLICKS)?;
            }
            grip.down(button)?;
            grip.wait(PRESSED)?;
            grip.up(button)?;
        }
        grip.back(before, at, puts_back)
    }

    /// A click as quick as a window can still notice, for what is gone in a moment. The pointer stays there.
    pub fn strike(&self, at: Point, epoch: Epoch) -> Result<()> {
        let grip = self.begin(epoch)?;
        grip.move_to(at)?;
        grip.wait(BEFORE_STRIKE)?;
        grip.down(Held::Left)?;
        grip.wait(STRUCK)?;
        grip.up(Held::Left)
    }

    /// `may_drop` is asked right before letting go. If not, everything goes back to where it was. With `holds` the press lasts before it moves.
    pub fn drag(&self, from: Point, to: Point, puts_back: bool, holds: bool, epoch: Epoch, may_drop: &dyn Fn() -> bool) -> Result<()> {
        let (grip, before) = (self.begin(epoch)?, self.input.pointer());
        grip.move_to(from)?;
        grip.wait(BEFORE_PRESS)?;
        *self.taken_from.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(from);
        grip.down(Held::Left)?;
        grip.wait(if holds { LONG_PRESS } else { BEFORE_DRAG })?;
        let (x, y) = (to.x - from.x, to.y - from.y);
        let time = Duration::from_secs_f64((x.hypot(y) / DRAG_SPEED).clamp(DRAG_SHORTEST, DRAG_LONGEST));
        let (mut pull, mut last) = (Pull::new(self.input.user_events().moves), from);
        for nudge in 1..=NUDGES {
            grip.leaves_it_to_a_hand(&mut pull, last)?;
            let part = (f64::from(nudge) * NUDGE / x.hypot(y).max(NUDGE)).min(1.0);
            last = Point { x: from.x + x * part, y: from.y + y * part };
            grip.move_to(last)?;
            grip.wait(BETWEEN_NUDGES)?;
        }
        for step in 1..=DRAG_STEPS {
            grip.leaves_it_to_a_hand(&mut pull, last)?;
            let part = f64::from(step) / f64::from(DRAG_STEPS);
            // Exactly there at the end, and not a hair beside it.
            last = if step == DRAG_STEPS { to } else { Point { x: from.x + x * part, y: from.y + y * part } };
            grip.move_to(last)?;
            grip.wait(time / DRAG_STEPS)?;
        }
        grip.wait(BEFORE_DROP)?;
        grip.leaves_it_to_a_hand(&mut pull, last)?;
        if !grip.is_near(SAME_PLACE) {
            grip.move_to(to)?; // the desk was bumped
        }
        if !may_drop() {
            return Err(Problem::new(ErrorCode::TargetChanged));
        }
        // Looking may have taken a while, and the user may have taken the mouse meanwhile.
        grip.leaves_it_to_a_hand(&mut pull, to)?;
        if !grip.is_near(SAME_PLACE) {
            return grip.gives_way();
        }
        grip.up(Held::Left)?;
        grip.back(before, to, puts_back)
    }

    /// Leads the pointer there in so many seconds, the way a hand would. Nothing is pressed. If the user's hand still moves, for
    /// example away from the button it has just clicked, this waits for it. If it does not come to rest, it has taken over.
    pub fn glide(&self, to: Point, seconds: f64, epoch: Epoch) -> Result<()> {
        let (grip, end) = (self.begin(epoch)?, Instant::now() + SETTLES);
        while !grip.glides(to, seconds)? {
            let mut before = self.input.user_events().moves;
            loop {
                grip.wait(RESTS)?;
                if Instant::now() > end {
                    return grip.gives_way();
                }
                let now = self.input.user_events().moves;
                if now == before {
                    break;
                }
                before = now;
            }
        }
        Ok(())
    }

    pub fn hover(&self, at: Point, epoch: Epoch) -> Result<()> {
        self.begin(epoch)?.move_to(at)
    }

    /// `length` in points, over what lies at `at`.
    pub fn scroll(&self, at: Point, to: Side, length: f64, puts_back: bool, epoch: Epoch) -> Result<()> {
        let (grip, before) = (self.begin(epoch)?, self.input.pointer());
        grip.move_to(at)?;
        grip.wait(BEFORE_PRESS)?;
        let all = length.round().clamp(0.0, 100_000.0) as i32;
        for step in 0..WHEEL_STEPS {
            // Together exactly `all`, whatever the rounding does.
            let part = all * (step + 1) / WHEEL_STEPS - all * step / WHEEL_STEPS;
            let (x, y) = match to {
                Side::Up => (0, part),
                Side::Down => (0, -part),
                Side::Left => (part, 0),
                Side::Right => (-part, 0),
            };
            grip.check()?;
            if !grip.is_near(FAR) {
                return grip.gives_way(); // it would turn something else
            }
            self.input.wheel(x, y)?;
            grip.wait(BETWEEN_WHEELS)?;
        }
        grip.back(before, at, puts_back)
    }

    /// The shortcut by which a password manager fills in a login. Every key goes through here, whoever wants it: a model, a saved action,
    /// another program, a game. So it is held back here, and asked about each time. Only the first call counts.
    pub fn keep_back(&self, is_kept: impl Fn(&Combo) -> bool + Send + Sync + 'static) {
        let _ = self.is_kept.set(Box::new(is_kept));
    }

    pub fn press(&self, keys: &Combo, times: u8, epoch: Epoch) -> Result<()> {
        if self.is_kept.get().is_some_and(|is_kept| is_kept(keys)) {
            return Err(Problem::about(ErrorCode::BlockedByRule, "this shortcut fills in passwords, and only you can ask for that"));
        }
        self.press_all(keys, times, epoch)
    }

    /// Once, and only for the login that the user has just said yes to.
    pub fn press_kept(&self, keys: &Combo, epoch: Epoch) -> Result<()> {
        self.press_all(keys, 1, epoch)
    }

    fn press_all(&self, keys: &Combo, times: u8, epoch: Epoch) -> Result<()> {
        let code = |name: &str| self.input.key_code(name).map(Held::Key).ok_or_else(|| Problem::new(ErrorCode::Unsupported).because("no such key"));
        let modifiers = [(keys.cmd, "cmd"), (keys.shift, "shift"), (keys.opt, "opt"), (keys.ctrl, "ctrl")];
        let modifiers = modifiers.iter().filter(|(is_wanted, _)| *is_wanted).map(|(_, name)| code(name)).collect::<Result<Vec<_>>>()?;
        let key = code(&keys.key)?;
        let grip = self.begin(epoch)?;
        for _ in 0..times {
            for modifier in &modifiers {
                grip.down(*modifier)?;
            }
            grip.down(key)?;
            grip.wait(KEY_PRESSED)?;
            grip.up(key)?;
            for modifier in modifiers.iter().rev() {
                grip.up(*modifier)?;
            }
            grip.wait(BETWEEN_LETTERS)?;
        }
        Ok(())
    }

    /// Keys down and up, each at its time after `start`. All of them go by the same beginning, so a small delay never adds up. How late the latest one
    /// was: if that is too much, it has ended there, and does not hurry after the music. `goes_on` is asked again and again, and has to be quick.
    pub fn play(&self, strokes: &[Stroke], start: Instant, epoch: Epoch, goes_on: &dyn Fn() -> bool) -> Result<Duration> {
        let code = |stroke: &Stroke| self.input.key_code(stroke.key).map(|code| (stroke.at, stroke.is_down, Held::Key(code)));
        // Nothing sounds if a part of it cannot.
        let all = strokes.iter().map(code).collect::<Option<Vec<_>>>().ok_or_else(|| Problem::new(ErrorCode::Unsupported).because("no such key"))?;
        let grip = self.begin(epoch)?;
        let (mut latest, mut asked) = (Duration::ZERO, None::<Instant>);
        for (at, is_down, key) in all {
            loop {
                if asked.is_none_or(|asked| asked.elapsed() > ASKS) {
                    if !goes_on() {
                        return Err(Problem::new(ErrorCode::Stopped));
                    }
                    asked = Some(Instant::now());
                }
                let left = (start + at).saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                grip.wait(left.min(ASKS))?;
            }
            latest = latest.max(Instant::now().saturating_duration_since(start + at));
            if latest > TOO_LATE {
                return Ok(latest);
            }
            if is_down { grip.down(key)? } else { grip.up(key)? }
        }
        Ok(latest)
    }

    /// One letter after the other. A new line is the return key; whether that may be pressed has been decided before.
    pub fn write(&self, text: &str, epoch: Epoch) -> Result<()> {
        // A tab or another control sign is a key and no letter: it would lead the rest of the text somewhere else.
        if text.chars().any(|sign| sign.is_control() && !matches!(sign, '\n' | '\r')) {
            return Err(Problem::new(ErrorCode::BadReply).because("a control sign in the text"));
        }
        let grip = self.begin(epoch)?;
        for letter in text.replace("\r\n", "\n").chars() {
            if matches!(letter, '\n' | '\r') {
                let key = self.input.key_code("return").map(Held::Key).ok_or(Problem::new(ErrorCode::Unsupported))?;
                grip.down(key)?;
                grip.up(key)?;
            } else {
                grip.text(letter)?;
            }
            grip.wait(BETWEEN_LETTERS)?;
        }
        Ok(())
    }
}

impl Grip<'_> {
    fn check(&self) -> Result<()> {
        if self.fingers.arbiter.epoch() == self.epoch { Ok(()) } else { Err(Problem::new(ErrorCode::Stopped)) }
    }

    fn wait(&self, time: Duration) -> Result<()> {
        let end = Instant::now() + time;
        loop {
            self.check()?;
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            thread::sleep(left.min(SLICE));
        }
    }

    fn move_to(&self, at: Point) -> Result<()> {
        let _in_order = self.fingers.held();
        self.check()?;
        *self.fingers.put.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(at);
        self.fingers.input.move_to(at)
    }

    /// The look and the press happen under one lock. A stop raises the epoch first and then lets go, so either this press does
    /// not happen or the stop finds it in the list.
    fn down(&self, what: Held) -> Result<()> {
        let mut held = self.fingers.held();
        self.check()?;
        // What lies under the pointer was looked at before. If the user's hand has moved it since, something else lies there.
        if matches!(what, Held::Left | Held::Right) && !self.is_near(SAME_PLACE) {
            return Err(Problem::new(ErrorCode::Stopped));
        }
        held.push(what); // before the press: if that fails halfway, letting go once too often does no harm
        self.fingers.input.press(what, true)
    }

    fn up(&self, what: Held) -> Result<()> {
        let mut held = self.fingers.held();
        self.check()?; // if not, a stop has let go already
        self.fingers.input.press(what, false)?;
        held.retain(|other| *other != what); // only now: what could not be let go is tried once more in the end
        Ok(())
    }

    fn text(&self, letter: char) -> Result<()> {
        let _in_order = self.fingers.held();
        self.check()?;
        self.fingers.input.text(letter)
    }

    /// Whether the pointer is still where Helios has put it.
    fn is_near(&self, points: f64) -> bool {
        let pointer = self.fingers.input.pointer();
        self.fingers.put().is_some_and(|put| (pointer.x - put.x).hypot(pointer.y - put.y) <= points)
    }

    /// The user has the mouse now. Not under the lock, because whoever holds Helios also lets go.
    fn gives_way<T>(&self) -> Result<T> {
        self.fingers.arbiter.hold(Hold::User);
        Err(Problem::new(ErrorCode::Stopped))
    }

    /// `last` is where the step before has left the pointer.
    fn leaves_it_to_a_hand(&self, pull: &mut Pull, last: Point) -> Result<()> {
        let input = &self.fingers.input;
        if pull.is_hand(input.user_events().moves, input.pointer(), last, Instant::now()) { self.gives_way() } else { Ok(()) }
    }

    /// One glide from where the pointer is. False if the hand has not come to rest yet.
    fn glides(&self, to: Point, seconds: f64) -> Result<bool> {
        let input = &self.fingers.input;
        let (from, first, start) = (input.pointer(), input.user_events().moves, Instant::now());
        let glide = Glide { from, to, start: 0.0, seconds: if from == to { 0.0 } else { seconds } };
        let (mut pull, mut last) = (Pull::new(first), from);
        loop {
            let time = start.elapsed();
            if time < EARLY && input.user_events().moves.wrapping_sub(first) >= STILL_MOVES {
                return Ok(false);
            }
            self.leaves_it_to_a_hand(&mut pull, last)?;
            let at = (time + GLIDE_STEP).as_secs_f64();
            last = glide.position(at);
            self.move_to(last)?;
            if glide.is_over(at) {
                return Ok(true);
            }
            self.wait(GLIDE_STEP)?;
        }
    }

    /// The pointer goes back to where the user had it, unless they have taken it meanwhile.
    fn back(&self, before: Point, now: Point, is_wanted: bool) -> Result<()> {
        debug_assert_eq!(self.fingers.put(), Some(now));
        if is_wanted && self.is_near(SAME_PLACE) { self.move_to(before) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::Hold;
    use helios_test::FakeInput;

    const HOME: Point = Point { x: 7.0, y: 7.0 };
    const THERE: Point = Point { x: 300.0, y: 200.0 };

    fn fingers() -> (Arc<Fingers>, Arc<FakeInput>, Arbiter) {
        let (input, arbiter) = (Arc::new(FakeInput::at(HOME)), Arbiter::default());
        (Arc::new(Fingers::new(input.clone(), arbiter.clone())), input, arbiter)
    }
    /// What a stop does: first the hold, then letting go.
    fn stop(fingers: &Fingers, arbiter: &Arbiter) {
        arbiter.hold(Hold::Stopped);
        fingers.let_go();
    }

    #[test]
    fn clicks_and_goes_back() {
        let (fingers, input, arbiter) = fingers();
        fingers.click(THERE, false, 1, true, arbiter.epoch()).unwrap();
        assert_eq!(input.log(), ["move 300 200", "left down", "left up", "move 7 7"]);
        fingers.click(THERE, true, 2, false, arbiter.epoch()).unwrap();
        assert_eq!(input.log(), ["move 300 200", "right down", "right up", "right down", "right up"]);
    }

    #[test]
    fn what_was_dragged_half_way_goes_back() {
        let (fingers, input, arbiter) = fingers();
        assert_eq!(fingers.drag(HOME, THERE, true, false, arbiter.epoch(), &|| false).unwrap_err().code, ErrorCode::TargetChanged);
        assert_eq!(input.log()[19..], ["move 281.6875 187.9375", "move 300 200", "move 7 7", "left up"], "dropped where it came from");
        assert_eq!(fingers.put(), Some(HOME), "or it would look as if the user had moved it back");
        let (dragging, epoch) = (fingers.clone(), arbiter.epoch());
        let drag = thread::spawn(move || dragging.drag(HOME, THERE, true, false, epoch, &|| true));
        thread::sleep(Duration::from_millis(200));
        stop(&fingers, &arbiter);
        assert_eq!(drag.join().unwrap().unwrap_err().code, ErrorCode::Stopped);
        let log = input.log();
        assert_eq!(log[log.len() - 2..], ["move 7 7", "left up"], "{log:?}");
        arbiter.release(Hold::Stopped);
        // One that has ended leaves nothing behind for the next press.
        fingers.drag(HOME, THERE, false, false, arbiter.epoch(), &|| true).unwrap();
        assert_eq!(input.log().last().unwrap(), "left up");
        input.log();
        assert_eq!(fingers.let_go(), 0);
        assert_eq!(input.log(), Vec::<String>::new());
    }

    /// Added up in steps, a way can end a hair beside its end. What is let go has to be at the very place that was judged.
    #[test]
    fn a_drag_ends_exactly_where_it_is_to_end() {
        let from = |number: f64| Point { x: 0.1 + number * 13.37, y: 0.7 + number * 7.77 };
        let to = |number: f64| Point { x: 470.824 + number / 3.0, y: 308.328 - number / 7.0 };
        let all = (0..200).map(f64::from).map(|number| (from(number), to(number)));
        let hair = |one: f64, other: f64| one + (other - one) != other;
        let (start, end) = all.into_iter().find(|(one, other)| hair(one.x, other.x) || hair(one.y, other.y)).expect("one of them misses");
        let (fingers, input, arbiter) = fingers();
        fingers.drag(start, end, false, false, arbiter.epoch(), &|| fingers.put() == Some(end)).unwrap();
        assert_eq!((fingers.put(), input.pointer()), (Some(end), end));
    }

    /// A few small steps first, for what begins to drag only then, and for a long press nothing moves for a while.
    #[test]
    fn a_drag_begins_with_small_steps_and_can_hold_first() {
        for (holds, least) in [(false, BEFORE_DRAG), (true, LONG_PRESS)] {
            let (fingers, input, arbiter) = fingers();
            let moved = Arc::new(Mutex::new(None));
            let seen = moved.clone();
            input.on_drag(move |from, now, _| {
                if from != now {
                    seen.lock().unwrap().get_or_insert_with(Instant::now);
                }
            });
            let start = Instant::now();
            fingers.drag(HOME, THERE, false, holds, arbiter.epoch(), &|| true).unwrap();
            assert!(moved.lock().unwrap().unwrap() - start >= least);
            let log = input.log();
            let first: Vec<f64> = log[2].split(' ').skip(1).map(|number| number.parse().unwrap()).collect();
            assert!((first[0] - HOME.x).hypot(first[1] - HOME.y) <= NUDGE + 0.01, "{log:?}");
        }
    }

    #[test]
    fn does_not_take_the_pointer_from_the_user() {
        let (fingers, input, arbiter) = fingers();
        input.push_away_after(3); // the user's hand moves it right after the click
        fingers.click(THERE, false, 1, true, arbiter.epoch()).unwrap();
        assert_eq!(input.log().last().unwrap(), "left up");
    }

    /// Steps along the way, and at the end the pointer is exactly there.
    #[test]
    fn glides_to_the_very_point() {
        let (fingers, input, arbiter) = fingers();
        fingers.glide(THERE, 0.15, arbiter.epoch()).unwrap();
        let log = input.log();
        assert!((8..=25).contains(&log.len()) && log.last().unwrap() == "move 300 200", "{log:?}");
        assert_eq!((fingers.put(), fingers.pointer()), (Some(THERE), THERE));
        fingers.glide(HOME, 0.0, arbiter.epoch()).unwrap();
        assert_eq!(input.log(), ["move 7 7"], "without movement it is there at once");
        fingers.glide(HOME, 0.3, arbiter.epoch()).unwrap();
        assert!(input.log().len() <= 1, "it is there already");
    }

    #[test]
    fn a_glide_ends_with_a_stop() {
        let (fingers, input, arbiter) = fingers();
        let stopper = arbiter.clone();
        input.then_after(3, move || stopper.hold(Hold::Stopped));
        assert_eq!(fingers.glide(THERE, 0.15, arbiter.epoch()).unwrap_err().code, ErrorCode::Stopped);
        assert_eq!(input.log().len(), 3, "not one more step");
    }

    /// The hand pulls the other way while Helios moves the pointer. It wins at once.
    #[test]
    fn a_hand_wins_against_a_glide_and_a_drag() {
        let (one, input, arbiter) = fingers();
        input.pulls(12, 100, 9.0);
        assert_eq!(one.glide(THERE, 0.4, arbiter.epoch()).unwrap_err().code, ErrorCode::Stopped);
        assert_eq!((arbiter.current(), input.log().len() < 20), (Some(Hold::User), true));
        let (one, input, arbiter) = fingers();
        input.pulls(4, 100, 9.0);
        assert_eq!(one.drag(HOME, THERE, true, false, arbiter.epoch(), &|| true).unwrap_err().code, ErrorCode::Stopped);
        let log = input.log();
        assert_eq!((arbiter.current(), input.held().len(), &log[log.len() - 2..]), (Some(Hold::User), 0, &["move 7 7".to_string(), "left up".into()][..]));
        assert!(log.len() < 12, "{log:?}");
    }

    /// The hand that has just pressed "Allow" still moves. Helios waits for it.
    #[test]
    fn a_glide_waits_for_a_hand_that_comes_to_rest() {
        let (fingers, input, arbiter) = fingers();
        input.pulls(1, 4, 9.0);
        fingers.glide(THERE, 0.15, arbiter.epoch()).unwrap();
        assert_eq!((arbiter.current(), fingers.pointer()), (None, THERE));
    }

    /// The wheel turns whatever lies under the pointer.
    #[test]
    fn does_not_scroll_somewhere_else() {
        let (fingers, input, arbiter) = fingers();
        input.push_away_after(2); // after the move and the first turn
        assert_eq!(fingers.scroll(THERE, Side::Down, 400.0, true, arbiter.epoch()).unwrap_err().code, ErrorCode::Stopped);
        assert_eq!(input.log().len(), 2);
    }

    #[test]
    fn presses_only_where_it_was_looked_at() {
        let (fingers, input, arbiter) = fingers();
        input.push_away_after(1); // right after Helios has put the pointer there
        assert_eq!(fingers.click(THERE, false, 1, true, arbiter.epoch()).unwrap_err().code, ErrorCode::Stopped);
        assert_eq!(input.log(), ["move 300 200"], "no press, and the pointer stays with the user");
    }

    #[test]
    fn keys_go_down_and_up_in_order() {
        let (fingers, input, arbiter) = fingers();
        fingers.press(&Combo::parse("shift+cmd+s").unwrap(), 1, arbiter.epoch()).unwrap();
        assert_eq!(input.log(), ["cmd down", "shift down", "s down", "s up", "shift up", "cmd up"]);
        fingers.press(&Combo::parse("down").unwrap(), 3, arbiter.epoch()).unwrap();
        assert_eq!(input.log().len(), 6);
        assert_eq!(fingers.press(&Combo::parse("cmd+f20").unwrap(), 1, arbiter.epoch()).unwrap_err().code, ErrorCode::Unsupported);
        assert!(input.log().is_empty(), "not even the modifier");
    }

    fn stroke(at: u64, is_down: bool, key: &'static str) -> Stroke {
        Stroke { at: ms(at), is_down, key }
    }

    #[test]
    fn plays_every_key_at_its_time() {
        let (fingers, input, arbiter) = fingers();
        let music =
            [stroke(40, true, "a"), stroke(40, true, "t"), stroke(90, false, "a"), stroke(90, false, "t"), stroke(120, true, "a"), stroke(160, false, "a")];
        let start = Instant::now();
        let latest = fingers.play(&music, start, arbiter.epoch(), &|| true).unwrap();
        assert!(start.elapsed() >= ms(160) && latest < TOO_LATE, "{latest:?}");
        assert_eq!(input.log(), ["a down", "t down", "a up", "t up", "a down", "a up"]);
        assert_eq!(fingers.play(&[stroke(0, true, "a"), stroke(5, true, "f20")], start, arbiter.epoch(), &|| true).unwrap_err().code, ErrorCode::Unsupported);
        assert!(input.log().is_empty(), "not even the part that it could play");
    }

    /// In another app the same keys would be shortcuts.
    #[test]
    fn music_ends_at_once_with_a_stop_or_when_it_may_not_go_on() {
        let music = [stroke(0, true, "a"), stroke(2000, false, "a")];
        let (one, input, arbiter) = fingers();
        let asked = std::cell::Cell::new(0);
        let goes_on = || asked.replace(asked.get() + 1) == 0;
        let start = Instant::now();
        assert_eq!(one.play(&music, start, arbiter.epoch(), &goes_on).unwrap_err().code, ErrorCode::Stopped);
        assert_eq!((start.elapsed() < ms(800), input.log(), input.held().len()), (true, vec!["a down".to_string(), "a up".into()], 0));
        let (one, input, arbiter) = fingers();
        let stopper = arbiter.clone();
        input.then_after(1, move || stopper.hold(Hold::Stopped));
        assert_eq!(one.play(&music, Instant::now(), arbiter.epoch(), &|| true).unwrap_err().code, ErrorCode::Stopped);
        assert_eq!((input.log(), input.held().len()), (vec!["a down".to_string(), "a up".into()], 0));
    }

    #[test]
    fn music_that_is_late_does_not_hurry() {
        let (fingers, input, arbiter) = fingers();
        let Some(start) = Instant::now().checked_sub(ms(500)) else { return };
        assert!(fingers.play(&[stroke(0, true, "a"), stroke(20, false, "a")], start, arbiter.epoch(), &|| true).unwrap() > TOO_LATE);
        assert!(input.log().is_empty());
    }

    #[test]
    fn writes_every_letter() {
        let (fingers, input, arbiter) = fingers();
        fingers.write("né😀\r\nx", arbiter.epoch()).unwrap();
        assert_eq!(input.log(), ["text n", "text é", "text 😀", "return down", "return up", "text x"]);
        assert!(fingers.write("a\t ", arbiter.epoch()).is_err() && input.log().is_empty());
    }

    #[test]
    fn scrolls_the_whole_length() {
        let (fingers, input, arbiter) = fingers();
        fingers.scroll(THERE, Side::Down, 403.0, false, arbiter.epoch()).unwrap();
        let steps: Vec<i32> = input.log().iter().filter_map(|line| line.strip_prefix("wheel 0 ")?.parse().ok()).collect();
        assert_eq!((steps.len(), steps.iter().sum::<i32>()), (8, -403));
    }

    /// Stops at every single moment of a drag and of a shortcut. Whatever went down has to come up, and nothing may follow.
    #[test]
    fn always_lets_go() {
        type Act = fn(&Fingers, Epoch) -> Result<()>;
        let acts: [Act; 2] = [
            |fingers, epoch| fingers.drag(HOME, Point { x: 60.0, y: 7.0 }, true, false, epoch, &|| true),
            |fingers, epoch| fingers.press(&Combo::parse("cmd+shift+s").unwrap(), 2, epoch),
        ];
        for act in acts {
            let (one, input, arbiter) = fingers();
            act(&one, arbiter.epoch()).unwrap();
            let events = input.log().len();
            thread::scope(|scope| {
                for after in 0..events {
                    scope.spawn(move || {
                        let (fingers, input, arbiter) = fingers();
                        let (at_that_moment, stopper, stopped) = (fingers.clone(), arbiter.clone(), arbiter.clone());
                        input.then_after(after + 1, move || {
                            stopper.hold(Hold::Stopped);
                            // Letting go comes from another thread, because this one is inside a press.
                            thread::spawn(move || at_that_moment.let_go());
                        });
                        let result = act(&fingers, stopped.epoch());
                        thread::sleep(ms(30));
                        let log = input.log();
                        assert!(after + 1 == events || result.is_err_and(|problem| problem.code == ErrorCode::Stopped), "after {after}");
                        assert!(input.held().is_empty(), "after {after}: {log:?}");
                        // The only other thing that may still happen: what was dragged goes back to its place and is let go there.
                        let rest: Vec<_> = log[after + 1..].iter().map(String::as_str).collect();
                        let rest = rest.strip_prefix(&["move 7 7", "left up"]).unwrap_or(&rest);
                        assert!(rest.iter().all(|line| line.ends_with(" up")), "after {after}: {log:?}");
                    });
                }
            });
        }
    }

    #[test]
    fn stop_while_typing() {
        let (fingers, input, arbiter) = fingers();
        let (epoch, writer) = (arbiter.epoch(), fingers.clone());
        let typing = thread::spawn(move || writer.write(&"x".repeat(1000), epoch));
        thread::sleep(ms(50));
        stop(&fingers, &arbiter);
        let count = input.log().len();
        thread::sleep(ms(40));
        assert!(count > 0 && input.log().is_empty(), "nothing comes after the stop");
        assert_eq!(typing.join().unwrap().unwrap_err().code, ErrorCode::Stopped);
    }

    #[test]
    fn nothing_begins_while_helios_is_held() {
        let (fingers, input, arbiter) = fingers();
        for hold in [Hold::Voice, Hold::Button, Hold::User, Hold::Stopped] {
            arbiter.hold(hold);
            assert!(fingers.click(THERE, false, 1, true, arbiter.epoch()).is_err(), "{hold:?}");
            arbiter.release(hold);
        }
        let old = arbiter.epoch();
        arbiter.hold(Hold::User);
        arbiter.release(Hold::User);
        assert!(fingers.write("x", old).is_err(), "the screen was read before the user took over");
        assert!(input.log().is_empty());
    }

    /// Somebody begins to speak: what has begun goes on to its end.
    #[test]
    fn a_voice_lets_the_action_finish() {
        let (fingers, input, arbiter) = fingers();
        let speaker = arbiter.clone();
        input.then_after(2, move || speaker.hold(Hold::Voice));
        fingers.click(THERE, false, 1, false, arbiter.epoch()).unwrap();
        assert_eq!(input.log().len(), 3);
    }

    #[test]
    fn letting_go_twice_does_nothing() {
        let (fingers, input, arbiter) = fingers();
        let grip = fingers.begin(arbiter.epoch()).unwrap();
        grip.move_to(THERE).unwrap();
        for what in [Held::Key(1), Held::Key(2), Held::Left] {
            grip.down(what).unwrap();
        }
        input.log();
        assert_eq!((fingers.let_go(), fingers.let_go()), (3, 0));
        assert_eq!(input.log().len(), 3);
    }
}
