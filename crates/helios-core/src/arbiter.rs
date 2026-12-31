//! Decides whether Helios may act. The model has no say in it. Works from any thread at any time.
use crate::{ErrorCode, Problem, Result};
use std::{
    collections::BTreeSet,
    sync::{Arc, Condvar, Mutex, MutexGuard},
};

/// Why Helios may not act right now, the strongest last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hold {
    Voice,
    Button,
    User,
    Locked,
    Stopped,
}

/// Held by one action on the screen. An action carries the epoch of the moment its screen was read, and ends when it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Epoch(u64);

type Observer = Arc<dyn Fn(Option<Hold>) + Send + Sync>;

#[derive(Default)]
struct State {
    holds: BTreeSet<Hold>,
    session_is_locked: bool,
    epoch: u64,
    stops: u64,
    observers: Vec<Observer>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// How many threads wait. For tests.
    sleeping: std::sync::atomic::AtomicU32,
}

#[derive(Clone, Default)]
pub struct Arbiter(Arc<Shared>);

impl Arbiter {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// The strongest reason to wait, None if Helios may act.
    pub fn current(&self) -> Option<Hold> {
        self.state().holds.last().copied()
    }

    /// Rises on every hold except voice.
    pub fn epoch(&self) -> Epoch {
        Epoch(self.state().epoch)
    }

    /// How often Helios was stopped. Whoever starts something looks here afterwards, so that no stop gets lost in between.
    pub fn stops(&self) -> u64 {
        self.state().stops
    }

    /// Ends the stop with this number. False if there was another one since; then nothing is ended.
    pub fn end_stop(&self, seen: u64) -> bool {
        let mut is_last = false;
        self.change(|state| {
            is_last = state.stops == seen;
            if is_last {
                state.holds.remove(&Hold::Stopped);
            }
        });
        is_last
    }

    /// Runs whenever `current` has become another one, on the thread that changed it. For showing it.
    pub fn on_change(&self, tell: impl Fn(Option<Hold>) + Send + Sync + 'static) {
        self.state().observers.push(Arc::new(tell));
    }

    pub fn hold(&self, reason: Hold) {
        self.change(|state| {
            state.holds.insert(reason);
            state.epoch += u64::from(reason != Hold::Voice);
            state.stops += u64::from(reason == Hold::Stopped);
        });
    }

    /// Whether the screen is locked, the computer asleep or somebody else logged in. Locking holds. Unlocking only makes it
    /// possible to go on; the hold ends with `release(Locked)`.
    pub fn session(&self, is_locked: bool) {
        self.state().session_is_locked = is_locked;
        if is_locked {
            self.hold(Hold::Locked);
        }
    }

    /// Nobody sits in front of the screen now. `Hold::Locked` stays longer, until somebody lets Helios go on.
    pub fn is_locked(&self) -> bool {
        self.state().session_is_locked
    }

    /// Ends this pause and every weaker one, never a stronger one. `release(Locked)` is therefore what Continue does, and it
    /// does nothing as long as the session is locked. `release(Stopped)` ends the stop and nothing else: whoever took the
    /// mouse and then stopped a task has not said that the next one may act.
    pub fn release(&self, reason: Hold) {
        self.change(|state| {
            if reason != Hold::Locked || !state.session_is_locked {
                state.holds.retain(|hold| if reason == Hold::Stopped { *hold != Hold::Stopped } else { *hold > reason });
            }
        });
    }

    /// Changes the holds, then tells everybody whom it concerns, outside the lock.
    fn change(&self, body: impl FnOnce(&mut State)) {
        let (now, observers) = {
            let mut state = self.state();
            let before = state.holds.last().copied();
            body(&mut state);
            let now = state.holds.last().copied();
            (now, if now == before { vec![] } else { state.observers.clone() })
        };
        self.0.changed.notify_all();
        for tell in observers {
            tell(now);
        }
    }

    /// Returns when Helios may act, or with a problem when it was stopped, even if that stop is over already.
    pub fn wait_until_clear(&self) -> Result<()> {
        let mut state = self.state();
        let stops = state.stops;
        self.0.sleeping.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        loop {
            match state.holds.last() {
                _ if state.stops > stops => return Err(Problem::new(ErrorCode::Stopped)),
                None => return Ok(()),
                Some(Hold::Stopped) => return Err(Problem::new(ErrorCode::Stopped)),
                Some(_) => state = self.0.changed.wait(state).unwrap_or_else(|broken| broken.into_inner()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread, time::Duration};

    #[test]
    fn stronger_hold_wins() {
        let arbiter = Arbiter::default();
        assert_eq!(arbiter.current(), None);
        arbiter.hold(Hold::User);
        arbiter.hold(Hold::Voice);
        assert_eq!(arbiter.current(), Some(Hold::User));
        arbiter.hold(Hold::Stopped);
        assert_eq!(arbiter.current(), Some(Hold::Stopped));
    }

    /// The end of a sentence must not end the pause the user made by grabbing the mouse.
    #[test]
    fn weak_release_does_nothing() {
        let arbiter = Arbiter::default();
        arbiter.hold(Hold::Voice);
        arbiter.hold(Hold::User);
        arbiter.release(Hold::Voice);
        arbiter.release(Hold::Button);
        assert_eq!(arbiter.current(), Some(Hold::User));
        arbiter.release(Hold::User);
        assert_eq!(arbiter.current(), None);
    }

    #[test]
    fn a_strong_release_clears_the_weaker_ones_too() {
        let arbiter = Arbiter::default();
        for hold in [Hold::Voice, Hold::Button, Hold::User] {
            arbiter.hold(hold);
        }
        arbiter.release(Hold::User);
        assert_eq!(arbiter.current(), None);
    }

    /// Whoever paused Helios or took the mouse and then stopped a task has not said that the next one may act.
    #[test]
    fn ending_a_stop_ends_nothing_else() {
        for pause in [Hold::Voice, Hold::Button, Hold::User] {
            let arbiter = Arbiter::default();
            arbiter.hold(pause);
            arbiter.hold(Hold::Stopped);
            arbiter.release(Hold::Stopped);
            assert_eq!(arbiter.current(), Some(pause));
        }
    }

    /// Continue ends every pause, but it cannot take a stop back.
    #[test]
    fn continue_does_not_end_a_stop() {
        let arbiter = Arbiter::default();
        for hold in [Hold::Button, Hold::User, Hold::Stopped] {
            arbiter.hold(hold);
        }
        arbiter.release(Hold::Locked);
        assert_eq!(arbiter.current(), Some(Hold::Stopped));
        arbiter.release(Hold::Stopped);
        assert_eq!(arbiter.current(), None);
    }

    /// A new task clears an old stop. It must not clear the lock: nobody is there to watch.
    #[test]
    fn only_unlocking_ends_the_lock() {
        let arbiter = Arbiter::default();
        arbiter.session(true);
        arbiter.hold(Hold::Stopped);
        arbiter.release(Hold::Stopped);
        assert_eq!(arbiter.current(), Some(Hold::Locked));
        arbiter.release(Hold::Locked);
        assert_eq!(arbiter.current(), Some(Hold::Locked), "still locked, so Continue does nothing");
        assert!(arbiter.is_locked());
        arbiter.session(false);
        assert!(!arbiter.is_locked());
        assert_eq!(arbiter.current(), Some(Hold::Locked), "unlocking alone does not go on either");
        arbiter.hold(Hold::User);
        arbiter.release(Hold::Locked);
        assert_eq!(arbiter.current(), None);
    }

    #[test]
    fn epoch_rises_on_hold() {
        let arbiter = Arbiter::default();
        for reason in [Hold::Button, Hold::User, Hold::Locked, Hold::Stopped] {
            let before = arbiter.epoch();
            arbiter.hold(reason);
            assert!(arbiter.epoch() > before, "{reason:?} ends the action in progress");
        }
        let before = arbiter.epoch();
        arbiter.hold(Hold::Voice);
        arbiter.release(Hold::Voice);
        assert_eq!(arbiter.epoch(), before, "speaking lets the action in progress finish");
    }

    /// Locking the screen or taking the mouse has to show, although nobody pressed a button of Helios.
    #[test]
    fn says_when_it_changes() {
        let (arbiter, news) = (Arbiter::default(), Arc::new(Mutex::new(vec![])));
        let seen = news.clone();
        arbiter.on_change(move |hold| seen.lock().unwrap().push(hold));
        arbiter.hold(Hold::User);
        arbiter.hold(Hold::Voice);
        arbiter.session(true);
        arbiter.release(Hold::Locked);
        arbiter.session(false);
        arbiter.release(Hold::Locked);
        assert_eq!(*news.lock().unwrap(), [Some(Hold::User), Some(Hold::Locked), None], "only when the answer is a new one");
    }

    fn waiting(arbiter: &Arbiter) -> mpsc::Receiver<Result<()>> {
        let (tell, told) = mpsc::channel();
        let arbiter = arbiter.clone();
        thread::spawn(move || tell.send(arbiter.wait_until_clear()));
        told
    }

    #[test]
    fn wait_until_clear_returns_after_release() {
        let arbiter = Arbiter::default();
        arbiter.wait_until_clear().unwrap(); // nothing holds
        arbiter.hold(Hold::User);
        let told = waiting(&arbiter);
        arbiter.release(Hold::Voice);
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err());
        arbiter.release(Hold::User);
        assert_eq!(told.recv_timeout(Duration::from_secs(5)), Ok(Ok(())));
    }

    #[test]
    fn waiting_ends_when_stopped() {
        let arbiter = Arbiter::default();
        arbiter.hold(Hold::User);
        let told = waiting(&arbiter);
        assert!(told.recv_timeout(Duration::from_millis(20)).is_err());
        arbiter.hold(Hold::Stopped);
        assert_eq!(told.recv_timeout(Duration::from_secs(5)), Ok(Err(Problem::new(ErrorCode::Stopped))));
        assert!(arbiter.wait_until_clear().is_err(), "and at once from now on");
    }

    /// The stop may be over before a waiting task has woken up. It has to end all the same.
    #[test]
    fn a_short_stop_is_not_missed() {
        for _ in 0..200 {
            let arbiter = Arbiter::default();
            arbiter.hold(Hold::User);
            let told = waiting(&arbiter);
            while Arc::strong_count(&arbiter.0) < 2 || arbiter.0.sleeping.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                thread::yield_now();
            }
            arbiter.hold(Hold::Stopped);
            arbiter.release(Hold::Stopped);
            arbiter.release(Hold::User);
            assert_eq!(told.recv_timeout(Duration::from_secs(5)), Ok(Err(Problem::new(ErrorCode::Stopped))));
        }
    }
}
