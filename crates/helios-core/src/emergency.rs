//! Stops everything, without asking a model and without needing the main thread. Works from any thread.
use crate::{Arbiter, Hold, StopReason, StopSignal, log, tunables};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Condvar, Mutex, MutexGuard, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Everything that has to end when the user says stop, in the order in which it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StopPart {
    Input,
    Cursor,
    Task,
    Engines,
    Handoffs,
    Audio,
    Camera,
    Prompts,
}

type Action = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State {
    parts: Vec<(StopPart, Action)>,
    busy: HashMap<StopPart, u32>,
    /// Parts whose last run broke. Nobody knows whether they let go.
    broken: HashSet<StopPart>,
    runs: u32,
}

#[derive(Clone)]
pub struct EmergencyStop {
    signal: StopSignal,
    arbiter: Arbiter,
    shared: Arc<(Mutex<State>, Condvar)>,
}

fn locked(shared: &(Mutex<State>, Condvar)) -> MutexGuard<'_, State> {
    shared.0.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl EmergencyStop {
    pub fn new(signal: StopSignal, arbiter: Arbiter) -> Self {
        Self { signal, arbiter, shared: Arc::default() }
    }

    /// The action returns when its part is really idle.
    pub fn register(&self, part: StopPart, action: impl Fn() + Send + Sync + 'static) {
        let mut state = locked(&self.shared);
        state.parts.push((part, Arc::new(action)));
        state.parts.sort_by_key(|(part, _)| *part);
    }

    /// When this returns, no action can start any more and the one in progress is ending. The parts follow at once, on a
    /// thread of their own. Doing it again runs every part again.
    pub fn trigger(&self, reason: StopReason) {
        self.arbiter.hold(Hold::Stopped);
        self.signal.trip(reason);
        let parts = {
            let mut state = locked(&self.shared);
            state.runs += 1;
            let parts = state.parts.clone();
            for (part, _) in &parts {
                *state.busy.entry(*part).or_default() += 1;
            }
            parts
        };
        let shared = self.shared.clone();
        thread::spawn(move || {
            for (part, action) in parts {
                let (done, finished) = mpsc::channel::<()>();
                let shared = shared.clone();
                // Each on a thread of its own, so one that hangs only costs the others a moment.
                thread::spawn(move || {
                    let _done = done;
                    let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| action())).is_ok();
                    let mut state = locked(&shared);
                    if let Some(count) = state.busy.get_mut(&part) {
                        *count -= 1;
                    }
                    if worked {
                        state.broken.remove(&part)
                    } else {
                        state.broken.insert(part)
                    };
                    drop(state);
                    shared.1.notify_all();
                });
                let _ = finished.recv_timeout(tunables::STOP_PART);
            }
        });
        log::event("stop", &[("reason", log::Value::Word(reason.word()))]); // last, because writing to a file can take its time
    }

    /// Whether every part has reported that it is idle. Only then may Helios say "Stopped".
    pub fn confirmed(&self, within: Duration) -> bool {
        let end = Instant::now() + within;
        let mut state = locked(&self.shared);
        loop {
            if state.runs > 0 && state.broken.is_empty() && state.busy.values().all(|count| *count == 0) {
                return true;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            state = self.shared.1.wait_timeout(state, left).unwrap_or_else(|broken| broken.into_inner()).0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

    const ALL: [StopPart; 8] =
        [StopPart::Input, StopPart::Cursor, StopPart::Task, StopPart::Engines, StopPart::Handoffs, StopPart::Audio, StopPart::Camera, StopPart::Prompts];

    fn stop() -> EmergencyStop {
        EmergencyStop::new(StopSignal::default(), Arbiter::default())
    }

    #[test]
    fn parts_run_in_order() {
        let (stop, seen) = (stop(), Arc::new(Mutex::new(vec![])));
        for part in ALL.into_iter().rev() {
            let seen = seen.clone();
            stop.register(part, move || seen.lock().unwrap().push(part));
        }
        stop.trigger(StopReason::Hotkey);
        assert!(stop.confirmed(Duration::from_secs(2)));
        assert_eq!(*seen.lock().unwrap(), ALL);
    }

    /// Nothing new may start between the key press and the first part.
    #[test]
    fn hold_comes_first() {
        let (stop, first) = (stop(), Arc::new(Mutex::new(None)));
        let (token, arbiter, signal, seen) = (stop.signal.token(), stop.arbiter.clone(), stop.signal.clone(), first.clone());
        stop.register(StopPart::Input, move || *seen.lock().unwrap() = Some((arbiter.current(), signal.is_tripped(token))));
        stop.trigger(StopReason::Button);
        assert!(stop.arbiter.current() == Some(Hold::Stopped) && stop.signal.is_tripped(token), "already when trigger returns");
        assert!(stop.confirmed(Duration::from_secs(2)));
        assert_eq!(*first.lock().unwrap(), Some((Some(Hold::Stopped), true)));
    }

    #[test]
    fn a_hanging_part_does_not_block() {
        let (stop, ran, free) = (stop(), Arc::new(Mutex::new(None)), Arc::new(Mutex::new(())));
        let (guard, wait, seen) = (free.lock().unwrap(), free.clone(), ran.clone());
        stop.register(StopPart::Engines, move || drop(wait.lock()));
        stop.register(StopPart::Handoffs, move || *seen.lock().unwrap() = Some(Instant::now()));
        let start = Instant::now();
        stop.trigger(StopReason::Hotkey);
        assert!(!stop.confirmed(Duration::from_millis(400)), "not everything is idle, so Helios may not claim to have stopped");
        let ran = ran.lock().unwrap().expect("the next part ran");
        assert!(ran - start < Duration::from_millis(400), "it waits 100 ms for the hanging part, not for ever");
        drop(guard);
        assert!(stop.confirmed(Duration::from_secs(2)));
    }

    /// A part that breaks must not stop the others. But nobody knows whether it let go, so Helios may not say "Stopped" until
    /// the part has worked.
    #[test]
    fn a_part_that_breaks_is_not_idle() {
        let (stop, runs, breaks) = (stop(), Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(1)));
        let (count, broken) = (runs.clone(), breaks.clone());
        stop.register(StopPart::Input, move || assert!(broken.load(SeqCst) == 0, "a mistake in a part"));
        stop.register(StopPart::Prompts, move || {
            count.fetch_add(1, SeqCst);
        });
        stop.trigger(StopReason::Hotkey);
        assert!(!stop.confirmed(Duration::from_millis(300)));
        assert_eq!(runs.load(SeqCst), 1);
        breaks.store(0, SeqCst);
        stop.trigger(StopReason::Hotkey);
        assert!(stop.confirmed(Duration::from_secs(2)));
    }

    /// If something did not let go the first time, pressing again has to help.
    #[test]
    fn second_press_runs_again() {
        let (stop, runs) = (stop(), Arc::new(AtomicU32::new(0)));
        let count = runs.clone();
        stop.register(StopPart::Prompts, move || {
            count.fetch_add(1, SeqCst);
        });
        for wanted in [1, 2] {
            stop.trigger(StopReason::Hotkey);
            assert!(stop.confirmed(Duration::from_secs(2)));
            assert_eq!(runs.load(SeqCst), wanted);
        }
    }
}
