//! Notices when the user takes the mouse or the keyboard, and holds Helios at once.
use crate::Fingers;
use helios_core::{Arbiter, Hold, Point};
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
const FAR: f64 = 24.0;
const MOVES: u32 = 6;
const MOVES_WITHIN: Duration = Duration::from_millis(200);

/// Decides from what is counted. Knows nothing of threads and systems.
struct Watch {
    last: UserEvents,
    moves: VecDeque<(Instant, u32)>,
    /// Keys from the look before. They count one look later, so that a shortcut of Helios can say first that it was meant.
    waiting_keys: u32,
}

impl Watch {
    fn new(now: UserEvents) -> Self {
        Self { last: now, moves: VecDeque::new(), waiting_keys: 0 }
    }

    /// `claimed` is how many of the pressed keys belonged to shortcuts of Helios since the last look.
    fn look(&mut self, seen: UserEvents, claimed: u32, pointer: Point, put: Option<Point>, now: Instant) -> bool {
        let last = std::mem::replace(&mut self.last, seen);
        let since = |new: u32, old: u32| new.wrapping_sub(old);
        let keys = since(seen.keys, last.keys);
        // The claim may come in the same look as the key or in the next one.
        let old_keys = self.waiting_keys.saturating_sub(claimed);
        let left = claimed.saturating_sub(self.waiting_keys);
        self.waiting_keys = keys.saturating_sub(left);
        self.moves.push_back((now, since(seen.moves, last.moves)));
        while self.moves.front().is_some_and(|(time, _)| now.duration_since(*time) > MOVES_WITHIN) {
            self.moves.pop_front();
        }
        let is_away = put.is_none_or(|put| (pointer.x - put.x).hypot(pointer.y - put.y) > FAR);
        let is_moving = self.moves.iter().map(|(_, count)| count).sum::<u32>() >= MOVES;
        old_keys > 0 || seen.buttons != last.buttons || seen.wheel != last.wheel || is_away && is_moving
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
        let mut watch = Watch::new(input.user_events());
        thread::spawn(move || {
            loop {
                thread::sleep(LOOK);
                if !runs.load(SeqCst) {
                    return; // also when it was switched off during the pause
                }
                let seen = input.user_events();
                if !is_wanted() || arbiter.current().is_some_and(|hold| hold != Hold::Voice) {
                    watch = Watch::new(seen); // what the user does now is no surprise
                    claims.store(0, SeqCst);
                    continue;
                }
                if watch.look(seen, claims.swap(0, SeqCst), input.pointer(), fingers.put(), Instant::now()) {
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
        let mut watch = Watch::new(all);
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
        assert_eq!(looks(&[NOTHING, (keys(1), 0, 0.0), NOTHING, NOTHING]), Some(2), "one look later");
        assert_eq!(looks(&[NOTHING, (UserEvents { buttons: 1, ..keys(0) }, 0, 0.0)]), Some(1));
        assert_eq!(looks(&[NOTHING, (UserEvents { wheel: 1, ..keys(0) }, 0, 0.0)]), Some(1));
        assert_eq!(looks(&[NOTHING; 50]), None);
    }

    #[test]
    fn a_shortcut_of_helios_does_not() {
        assert_eq!(looks(&[(keys(1), 1, 0.0), NOTHING, NOTHING]), None, "claimed at once");
        assert_eq!(looks(&[(keys(1), 0, 0.0), (keys(0), 1, 0.0), NOTHING]), None, "claimed a moment later");
        assert_eq!(looks(&[(keys(2), 1, 0.0), NOTHING]), Some(1), "another key was pressed as well");
    }

    #[test]
    fn a_bump_is_no_hand() {
        assert_eq!(looks(&[(moves(5), 0, 40.0), NOTHING]), None, "a few movements");
        assert_eq!(looks(&[(moves(30), 0, 10.0), NOTHING]), None, "not far");
        assert_eq!(looks(&[(moves(3), 0, 30.0), (moves(3), 0, 60.0)]), Some(1));
        let slow = [(moves(1), 0, 60.0); 5];
        assert_eq!(looks(&slow), None, "five in 200 ms");
    }

    /// The whole way: the user clicks in the middle of a drag.
    #[test]
    fn grabbing_during_a_drag_lets_go() {
        let (input, arbiter) = (Arc::new(FakeInput::at(PUT)), Arbiter::default());
        let fingers = Arc::new(Fingers::new(input.clone(), arbiter.clone()));
        let takeover = Takeover::new(input.clone(), fingers.clone(), arbiter.clone(), || true);
        takeover.start();
        let (dragging, epoch) = (fingers.clone(), arbiter.epoch());
        let drag = thread::spawn(move || dragging.drag(PUT, Point { x: 900.0, y: 100.0 }, true, epoch, &|| true));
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
        thread::sleep(LOOK * 2);
        assert_eq!(arbiter.current(), None, "what was before does not count");
        assert_eq!(press(), Some(Hold::User));
        arbiter.release(Hold::User);
        takeover.stop();
        assert_eq!(press(), None);
    }
}
