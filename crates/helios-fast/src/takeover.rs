//! Notices when the user takes the mouse or the keyboard, and holds Helios at once.
use crate::Fingers;
use helios_core::{
    Arbiter, Hold, Point,
    log::{self, Value},
};
use helios_platform::{Input, UserEvents};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_millis(33);
/// A bumped desk moves the mouse a little. Only this far, in points, with this many movements in this time, is it a hand.
pub(crate) const FAR: f64 = 24.0;
const MOVES: u32 = 6;
const MOVES_WITHIN: Duration = Duration::from_millis(200);
/// A hand that has not moved for this long rests.
const RESTS: Duration = Duration::from_millis(150);
pub(crate) const SETTLES: Duration = Duration::from_millis(1500);

/// macOS tells of keys and clicks up to half a second late, several at once. What comes this soon after the beginning was done
/// before it: the Return that has sent the request, or the click on "Continue". Escape does not come this way and stops at once.
const LATE: Duration = Duration::from_millis(800);

/// Decides from what is counted. Knows nothing of threads and systems.
struct Watch {
    began: Instant,
    last: UserEvents,
    moves: VecDeque<(Instant, u32)>,
    /// Keys from the looks before, the oldest first. They count two looks later, so that a shortcut of Helios can say first that
    /// it was meant.
    waiting_keys: [u32; 2],
    /// Where the pointer belongs: where Helios has put it since this began, or where it was then.
    home: Point,
    put: Option<Point>,
    /// The hand may still be on its way from the button that let Helios go on. Until it rests, or until this long after.
    settles_until: Option<Instant>,
    moved: Instant,
}

impl Watch {
    fn new(seen: UserEvents, pointer: Point, put: Option<Point>, now: Instant) -> Self {
        Self { began: now, last: seen, moves: VecDeque::new(), waiting_keys: [0; 2], home: pointer, put, settles_until: Some(now + SETTLES), moved: now }
    }

    /// `claimed` is how many of the pressed keys belonged to shortcuts of Helios since the last look.
    fn look(&mut self, seen: UserEvents, claimed: u32, pointer: Point, put: Option<Point>, now: Instant) -> bool {
        let last = std::mem::replace(&mut self.last, seen);
        let since = |new: u32, old: u32| new.wrapping_sub(old);
        let keys = since(seen.keys, last.keys);
        // The claim may come in the same look as the key or in one of the next.
        let [mut oldest, mut older, mut new, mut left] = [self.waiting_keys[0], self.waiting_keys[1], keys, claimed];
        for waiting in [&mut oldest, &mut older, &mut new] {
            let taken = left.min(*waiting);
            (*waiting, left) = (*waiting - taken, left - taken);
        }
        self.waiting_keys = [older, new];
        if put != self.put {
            self.put = put;
            self.home = put.unwrap_or(pointer);
        }
        let moves = since(seen.moves, last.moves);
        if moves > 0 {
            self.moved = now;
        }
        if self.settles_until.is_some_and(|end| now < end && now.duration_since(self.moved) < RESTS) {
            self.home = pointer;
        } else {
            self.settles_until = None;
            self.moves.push_back((now, moves));
        }
        while self.moves.front().is_some_and(|(time, _)| now.duration_since(*time) > MOVES_WITHIN) {
            self.moves.pop_front();
        }
        let is_away = (pointer.x - self.home.x).hypot(pointer.y - self.home.y) > FAR;
        let is_moving = self.moves.iter().map(|(_, count)| count).sum::<u32>() >= MOVES;
        if now.duration_since(self.began) < LATE {
            self.waiting_keys = [0; 2];
            return is_away && is_moving;
        }
        oldest > 0 || seen.buttons != last.buttons || seen.wheel != last.wheel || is_away && is_moving
    }
}

/// Notices a hand while Helios itself moves the pointer. Every step puts the pointer back on its way, so `Watch` never sees it far
/// from where it belongs. This adds up what the hand did between the steps.
pub(crate) struct Pull {
    moves: u32,
    /// When, how many movements of the mouse, and how far they brought the pointer from the step before.
    pulls: VecDeque<(Instant, u32, f64, f64)>,
}

impl Pull {
    /// `moves` is what the mouse has done until the first step.
    pub(crate) fn new(moves: u32) -> Self {
        Self { moves, pulls: VecDeque::new() }
    }

    /// `put` is where the step before has left the pointer. True: a hand has it, so no further step may follow.
    pub(crate) fn is_hand(&mut self, moves: u32, pointer: Point, put: Point, now: Instant) -> bool {
        let new = moves.wrapping_sub(std::mem::replace(&mut self.moves, moves));
        // Without a movement of the mouse, it is only the system that is late with our own step.
        if new > 0 {
            self.pulls.push_back((now, new, pointer.x - put.x, pointer.y - put.y));
        }
        while self.pulls.front().is_some_and(|pull| now.duration_since(pull.0) > MOVES_WITHIN) {
            self.pulls.pop_front();
        }
        let (count, x, y) = self.pulls.iter().fold((0, 0.0, 0.0), |sum, pull| (sum.0 + pull.1, sum.1 + pull.2, sum.2 + pull.3));
        count >= MOVES && x.hypot(y) > FAR
    }
}

/// Runs while Helios acts, on a thread of its own.
pub struct Takeover {
    input: Arc<dyn Input>,
    fingers: Arc<Fingers>,
    arbiter: Arbiter,
    /// False while the user writes to Helios, answers it, or does not want this.
    is_wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    claims: Arc<AtomicU32>,
    running: Mutex<Option<Arc<AtomicBool>>>,
}

impl Takeover {
    pub fn new(input: Arc<dyn Input>, fingers: Arc<Fingers>, arbiter: Arbiter, is_wanted: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self { input, fingers, arbiter, is_wanted: Arc::new(is_wanted), claims: Arc::default(), running: Mutex::default() }
    }

    /// The key that was just pressed is a shortcut of Helios. From any thread.
    pub fn claim(&self) {
        self.claims.fetch_add(1, SeqCst);
    }

    pub fn is_running(&self) -> bool {
        self.running.lock().unwrap_or_else(|broken| broken.into_inner()).is_some()
    }

    pub fn start(&self) {
        let mut running = self.running.lock().unwrap_or_else(|broken| broken.into_inner());
        if running.is_some() {
            return;
        }
        let runs = Arc::new(AtomicBool::new(true));
        *running = Some(runs.clone());
        self.claims.store(0, SeqCst);
        let (input, fingers, arbiter) = (self.input.clone(), self.fingers.clone(), self.arbiter.clone());
        let (is_wanted, claims) = (self.is_wanted.clone(), self.claims.clone());
        let mut watch = Watch::new(input.user_events(), input.pointer(), fingers.put(), Instant::now());
        thread::spawn(move || {
            loop {
                thread::sleep(LOOK);
                if !runs.load(SeqCst) {
                    return; // also when it was switched off during the pause
                }
                // The claims first: a claim that is read here belongs to a key that is counted already.
                let claimed = claims.swap(0, SeqCst);
                let (seen, pointer, put, now) = (input.user_events(), input.pointer(), fingers.put(), Instant::now());
                if !is_wanted() || arbiter.current().is_some_and(|hold| hold != Hold::Voice) {
                    watch = Watch::new(seen, pointer, put, now); // what the user does now is no surprise
                    continue;
                }
                let before = watch.last;
                if watch.look(seen, claimed, pointer, put, now) {
                    // Only what kind of event it was. Nobody would know otherwise why Helios has let go.
                    let more = |new: u32, old: u32| Value::Int(i64::from(new.wrapping_sub(old)));
                    let far = put.map_or(0.0, |put| (pointer.x - put.x).hypot(pointer.y - put.y));
                    log::event(
                        "a hand",
                        &[
                            ("keys", more(seen.keys, before.keys)),
                            ("buttons", more(seen.buttons, before.buttons)),
                            ("wheel", more(seen.wheel, before.wheel)),
                            ("moves", more(seen.moves, before.moves)),
                            ("far", Value::Int(far as i64)),
                        ],
                    );
                    // First the hold, so that nothing new begins, then the keys and buttons.
                    arbiter.hold(Hold::User);
                    fingers.let_go();
                }
            }
        });
    }

    pub fn stop(&self) {
        if let Some(runs) = self.running.lock().unwrap_or_else(|broken| broken.into_inner()).take() {
            runs.store(false, SeqCst);
        }
    }
}

impl Drop for Takeover {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_test::FakeInput;

    const PUT: Point = Point { x: 100.0, y: 100.0 };

    /// Looks every 33 ms at what the user has done since. Says at which look Helios gave way.
    fn looks(steps: &[(UserEvents, u32, f64)]) -> Option<usize> {
        let (mut all, start) = (UserEvents::default(), Instant::now());
        let mut watch = Watch::new(all, PUT, Some(PUT), start);
        watch.began = start.checked_sub(LATE).unwrap(); // it has watched for a while
        steps.iter().enumerate().position(|(number, (new, claimed, away))| {
            all.keys += new.keys;
            all.buttons += new.buttons;
            all.wheel += new.wheel;
            all.moves += new.moves;
            watch.look(all, *claimed, Point { x: PUT.x + away, y: PUT.y }, Some(PUT), start + LOOK * number as u32)
        })
    }
    fn keys(keys: u32) -> UserEvents {
        UserEvents { keys, ..UserEvents::default() }
    }
    fn moves(moves: u32) -> UserEvents {
        UserEvents { moves, ..UserEvents::default() }
    }
    const NOTHING: (UserEvents, u32, f64) = (UserEvents { keys: 0, buttons: 0, wheel: 0, moves: 0 }, 0, 0.0);

    #[test]
    fn a_key_a_click_and_the_wheel_take_over() {
        assert_eq!(looks(&[NOTHING, (keys(1), 0, 0.0), NOTHING, NOTHING, NOTHING]), Some(3), "two looks later");
        assert_eq!(looks(&[NOTHING, (UserEvents { buttons: 1, ..keys(0) }, 0, 0.0)]), Some(1));
        assert_eq!(looks(&[NOTHING, (UserEvents { wheel: 1, ..keys(0) }, 0, 0.0)]), Some(1));
        assert_eq!(looks(&[NOTHING; 50]), None);
    }

    /// Seen by the owner: "You are in control" right after Return, although nobody touched anything.
    #[test]
    fn late_news_of_what_was_before_do_not_count() {
        let start = Instant::now();
        let mut watch = Watch::new(UserEvents::default(), PUT, Some(PUT), start);
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut look = |seen, ms| watch.look(seen, 0, PUT, Some(PUT), at(ms));
        assert!(!look(keys(1), 480) && !look(keys(1), 513) && !look(keys(1), 546) && !look(keys(1), 900), "the Return");
        let clicked = UserEvents { buttons: 1, wheel: 1, ..keys(1) };
        assert!(look(clicked, 1000), "that was done now");
    }

    #[test]
    fn a_shortcut_of_helios_does_not() {
        assert_eq!(looks(&[(keys(1), 1, 0.0), NOTHING, NOTHING]), None, "claimed at once");
        assert_eq!(looks(&[(keys(1), 0, 0.0), (keys(0), 1, 0.0), NOTHING]), None, "claimed a moment later");
        assert_eq!(looks(&[(keys(1), 0, 0.0), NOTHING, (keys(0), 1, 0.0), NOTHING, NOTHING]), None, "Helios was busy drawing");
        assert_eq!(looks(&[(keys(2), 1, 0.0), NOTHING, NOTHING]), Some(2), "another key was pressed as well");
    }

    #[test]
    fn a_bump_is_no_hand() {
        let rested = |steps: &[(UserEvents, u32, f64)]| looks(&[&[NOTHING; 6], steps].concat());
        assert_eq!(rested(&[(moves(5), 0, 40.0), NOTHING]), None, "a few movements");
        assert_eq!(rested(&[(moves(30), 0, 10.0), NOTHING]), None, "not far");
        assert_eq!(rested(&[(moves(3), 0, 30.0), (moves(3), 0, 60.0)]), Some(7));
        assert_eq!(rested(&[(moves(1), 0, 60.0); 5]), None, "five in 200 ms");
    }

    /// One step of a glide every 8 ms. Says at which step the hand was noticed.
    fn pulls(steps: &[(u32, f64)]) -> Option<usize> {
        let (mut moves, start) = (0, Instant::now());
        let mut pull = Pull::new(moves);
        steps.iter().enumerate().position(|(number, (new, away))| {
            moves += new;
            let put = Point { x: PUT.x + 20.0 * number as f64, y: PUT.y };
            pull.is_hand(moves, Point { x: put.x, y: put.y + away }, put, start + Duration::from_millis(8) * number as u32)
        })
    }

    #[test]
    fn a_hand_is_noticed_while_the_pointer_glides() {
        assert_eq!(pulls(&[(1, 5.0); 10]), Some(5), "never far from one step, but always the same way");
        assert_eq!(pulls(&[(0, 20.0); 60]), None, "its own steps, read late");
        assert_eq!(pulls(&[(1, 2.0); 10]), None, "not far");
        assert_eq!(pulls(&[(1, 9.0), (1, -9.0)].repeat(10)), None, "a shaking desk");
        assert_eq!(pulls(&[(1, 30.0); 5]), None, "a few movements");
    }

    #[test]
    fn a_hand_on_its_way_from_a_button_is_not_taking_over() {
        // The user has just pressed "Allow" and still moves away from it.
        let away = |number: usize| (moves(4), 0, 60.0 * number as f64);
        let mut steps: Vec<_> = (1..15).map(away).collect();
        assert_eq!(looks(&steps), None);
        steps.extend([NOTHING; 6]);
        steps.extend((15..18).map(away));
        assert_eq!(looks(&steps), Some(21), "it has rested, and now it comes back");
        assert_eq!(looks(&(1..200).map(away).collect::<Vec<_>>()), Some(47), "nobody moves away for that long");
        assert_eq!(looks(&[away(1), (UserEvents { buttons: 1, ..moves(4) }, 0, 120.0)]), Some(1), "a click counts at once");
    }

    #[test]
    fn what_was_put_there_long_ago_does_not_count() {
        let start = Instant::now();
        let (old, here) = (Some(Point { x: 900.0, y: 900.0 }), PUT);
        let mut watch = Watch::new(UserEvents::default(), here, old, start);
        let at = |number: u32| start + LOOK * (number + 60);
        assert!(!watch.look(UserEvents::default(), 0, here, old, at(0)));
        assert!(!watch.look(moves(20), 0, Point { x: here.x + 5.0, ..here }, old, at(1)), "a bump, and Helios has not moved it yet");
        assert!(watch.look(moves(40), 0, Point { x: here.x + 50.0, ..here }, old, at(2)));
    }

    /// The whole way: the user clicks in the middle of a drag.
    #[test]
    fn grabbing_during_a_drag_lets_go() {
        let (input, arbiter) = (Arc::new(FakeInput::at(PUT)), Arbiter::default());
        let fingers = Arc::new(Fingers::new(input.clone(), arbiter.clone()));
        let takeover = Takeover::new(input.clone(), fingers.clone(), arbiter.clone(), || true);
        takeover.start();
        thread::sleep(LATE);
        let (dragging, epoch) = (fingers.clone(), arbiter.epoch());
        let drag = thread::spawn(move || dragging.drag(PUT, Point { x: 900.0, y: 100.0 }, true, false, epoch, &|| true));
        thread::sleep(Duration::from_millis(250));
        assert_eq!((input.held().len(), arbiter.current()), (1, None), "its own movements are no reason to stop");
        input.user_does(UserEvents { buttons: 1, ..UserEvents::default() });
        let start = Instant::now();
        while !input.held().is_empty() {
            assert!(start.elapsed() < Duration::from_millis(100));
            thread::sleep(Duration::from_millis(1));
        }
        assert!(drag.join().unwrap().is_err());
        assert_eq!(arbiter.current(), Some(Hold::User));
    }

    #[test]
    fn does_not_watch_when_nobody_wants_it() {
        let (input, arbiter) = (Arc::new(FakeInput::at(PUT)), Arbiter::default());
        let fingers = Arc::new(Fingers::new(input.clone(), arbiter.clone()));
        let wanted = Arc::new(AtomicBool::new(false));
        let asks = wanted.clone();
        let takeover = Takeover::new(input.clone(), fingers, arbiter.clone(), move || asks.load(SeqCst));
        let press = || {
            input.user_does(UserEvents { buttons: 1, ..UserEvents::default() });
            thread::sleep(LOOK * 3);
            arbiter.current()
        };
        assert_eq!(press(), None, "it has not begun");
        takeover.start();
        assert_eq!(press(), None, "the user is writing to Helios");
        wanted.store(true, SeqCst);
        thread::sleep(LATE + LOOK * 2);
        assert_eq!(arbiter.current(), None, "what was before does not count");
        assert_eq!(press(), Some(Hold::User));
        arbiter.release(Hold::User);
        takeover.stop();
        assert_eq!(press(), None);
    }
}
