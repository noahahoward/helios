//! Moves the mouse and presses keys, the same way on every system. Whatever happens in between, nothing stays pressed.
use helios_actions::{Combo, Side};
use helios_core::{Arbiter, Epoch, ErrorCode, Point, Problem, Result};
use helios_platform::{Held, Input};
use std::{
    sync::{Arc, Mutex, MutexGuard},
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
const BETWEEN_CLICKS: Duration = ms(70);
const KEY_PRESSED: Duration = ms(20);
const BETWEEN_LETTERS: Duration = ms(8);
const BEFORE_DRAG: Duration = ms(80);
/// The place where something is dropped has to notice first that something is coming.
const BEFORE_DROP: Duration = ms(120);
const DRAG_STEPS: u32 = 16;
/// Points per second, within these limits.
const DRAG_SPEED: f64 = 1600.0;
const DRAG_SHORTEST: f64 = 0.25;
const DRAG_LONGEST: f64 = 0.6;
const WHEEL_STEPS: i32 = 8;
const BETWEEN_WHEELS: Duration = ms(9);
/// If the pointer is farther away than this from where Helios put it, the user has moved it.
const SAME_PLACE: f64 = 2.0;

pub struct Fingers {
    input: Arc<dyn Input>,
    arbiter: Arbiter,
    /// What is pressed right now. Also the lock that puts every press before or after a stop, never into the middle of one.
    held: Mutex<Vec<Held>>,
    /// Where Helios last put the pointer.
    put: Mutex<Option<Point>>,
    /// Where the thing that hangs on the pointer was taken from.
    taken_from: Mutex<Option<Point>>,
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
        Self { input, arbiter, held: Mutex::default(), put: Mutex::default(), taken_from: Mutex::default() }
    }

    fn held(&self) -> MutexGuard<'_, Vec<Held>> {
        self.held.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Where the pointer should be, if Helios has moved it.
    pub fn put(&self) -> Option<Point> {
        *self.put.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Lets go of everything, the last first. From any thread, at any time; a stop calls it. How many there were.
    pub fn let_go(&self) -> usize {
        let mut held = self.held();
        let count = held.len();
        let taken_from = self.taken_from.lock().unwrap_or_else(|broken| broken.into_inner()).take();
        if let Some(from) = taken_from.filter(|_| held.contains(&Held::Left)) {
            // Letting go drops it. Half way that could be any folder, so it goes back to where it was.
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

    /// `may_drop` is asked right before letting go. If not, everything goes back to where it was.
    pub fn drag(&self, from: Point, to: Point, puts_back: bool, epoch: Epoch, may_drop: &dyn Fn() -> bool) -> Result<()> {
        let (grip, before) = (self.begin(epoch)?, self.input.pointer());
        grip.move_to(from)?;
        grip.wait(BEFORE_PRESS)?;
        *self.taken_from.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(from);
        grip.down(Held::Left)?;
        grip.wait(BEFORE_DRAG)?;
        let (x, y) = (to.x - from.x, to.y - from.y);
        let time = Duration::from_secs_f64((x.hypot(y) / DRAG_SPEED).clamp(DRAG_SHORTEST, DRAG_LONGEST));
        for step in 1..=DRAG_STEPS {
            let part = f64::from(step) / f64::from(DRAG_STEPS);
            grip.move_to(Point { x: from.x + x * part, y: from.y + y * part })?;
            grip.wait(time / DRAG_STEPS)?;
        }
        grip.wait(BEFORE_DROP)?;
        if !may_drop() {
            return Err(Problem::new(ErrorCode::TargetChanged));
        }
        grip.up(Held::Left)?;
        grip.back(before, to, puts_back)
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
            self.input.wheel(x, y)?;
            grip.wait(BETWEEN_WHEELS)?;
        }
        grip.back(before, at, puts_back)
    }

    pub fn press(&self, keys: &Combo, times: u8, epoch: Epoch) -> Result<()> {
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
        if matches!(what, Held::Left | Held::Right) && !self.is_where_it_was_put() {
            return Err(Problem::new(ErrorCode::Stopped));
        }
        held.push(what); // before the press: if that fails halfway, letting go once too often does no harm
        self.fingers.input.press(what, true)
    }

    fn up(&self, what: Held) -> Result<()> {
        let mut held = self.fingers.held();
        self.check()?; // if not, a stop has let go already
        held.retain(|other| *other != what);
        self.fingers.input.press(what, false)
    }

    fn text(&self, letter: char) -> Result<()> {
        let _in_order = self.fingers.held();
        self.check()?;
        self.fingers.input.text(letter)
    }

    fn is_where_it_was_put(&self) -> bool {
        let pointer = self.fingers.input.pointer();
        self.fingers.put().is_some_and(|put| (pointer.x - put.x).hypot(pointer.y - put.y) <= SAME_PLACE)
    }

    /// The pointer goes back to where the user had it, unless they have taken it meanwhile.
    fn back(&self, before: Point, now: Point, is_wanted: bool) -> Result<()> {
        debug_assert_eq!(self.fingers.put(), Some(now));
        if is_wanted && self.is_where_it_was_put() { self.move_to(before) } else { Ok(()) }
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
        assert_eq!(fingers.drag(HOME, THERE, true, arbiter.epoch(), &|| false).unwrap_err().code, ErrorCode::TargetChanged);
        assert_eq!(input.log()[16..], ["move 281.6875 187.9375", "move 300 200", "move 7 7", "left up"], "dropped where it came from");
        let (dragging, epoch) = (fingers.clone(), arbiter.epoch());
        let drag = thread::spawn(move || dragging.drag(HOME, THERE, true, epoch, &|| true));
        thread::sleep(Duration::from_millis(200));
        stop(&fingers, &arbiter);
        assert_eq!(drag.join().unwrap().unwrap_err().code, ErrorCode::Stopped);
        let log = input.log();
        assert_eq!(log[log.len() - 2..], ["move 7 7", "left up"], "{log:?}");
        arbiter.release(Hold::Stopped);
        // One that has ended leaves nothing behind for the next press.
        fingers.drag(HOME, THERE, false, arbiter.epoch(), &|| true).unwrap();
        assert_eq!(input.log().last().unwrap(), "left up");
        input.log();
        assert_eq!(fingers.let_go(), 0);
        assert_eq!(input.log(), Vec::<String>::new());
    }

    #[test]
    fn does_not_take_the_pointer_from_the_user() {
        let (fingers, input, arbiter) = fingers();
        input.push_away_after(3); // the user's hand moves it right after the click
        fingers.click(THERE, false, 1, true, arbiter.epoch()).unwrap();
        assert_eq!(input.log().last().unwrap(), "left up");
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
            |fingers, epoch| fingers.drag(HOME, Point { x: 60.0, y: 7.0 }, true, epoch, &|| true),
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
