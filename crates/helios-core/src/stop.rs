//! Tells everything that runs for a while that the user said stop. Works from any thread at any time.
use crate::{ErrorCode, Problem, Result};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    Hotkey,
    Button,
    Voice,
    UiHang,
    Quit,
    SessionLocked,
}

impl StopReason {
    /// For the log.
    pub fn word(self) -> &'static str {
        match self {
            Self::Hotkey => "hotkey",
            Self::Button => "button",
            Self::Voice => "voice",
            Self::UiHang => "ui_hang",
            Self::Quit => "quit",
            Self::SessionLocked => "session_locked",
        }
    }
}

/// Held by work that runs for a while: a task, a hand-off, a request to an engine. An action on the screen holds an
/// `Epoch` instead. Two types, so that the compiler refuses a mix-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StopToken(u64);

type Handler = Arc<dyn Fn(StopReason) + Send + Sync>;

struct State {
    stops: u64,
    /// Whether a new stop has anybody to tell. Pressing stop twice must not run the handlers twice.
    armed: bool,
    handlers: Vec<(u64, Handler)>,
    last_id: u64,
}

#[derive(Clone)]
pub struct StopSignal(Arc<Mutex<State>>);

impl Default for StopSignal {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State { stops: 0, armed: true, handlers: vec![], last_id: 0 })))
    }
}

impl StopSignal {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// For new work. Changes nothing for older tokens.
    pub fn token(&self) -> StopToken {
        let mut state = self.state();
        state.armed = true;
        StopToken(state.stops)
    }

    /// Runs the handlers before it returns, once until the next token is given out.
    pub fn trip(&self, reason: StopReason) {
        let handlers: Vec<_> = {
            let mut state = self.state();
            if !state.armed {
                return;
            }
            state.armed = false;
            state.stops += 1;
            state.handlers.iter().map(|(_, run)| run.clone()).collect()
        };
        for run in handlers {
            run(reason);
        }
    }

    /// True only if a stop came after this token was given out.
    pub fn is_tripped(&self, since: StopToken) -> bool {
        self.state().stops > since.0
    }

    pub fn check(&self, since: StopToken) -> Result<()> {
        if self.is_tripped(since) { Err(Problem::new(ErrorCode::Stopped)) } else { Ok(()) }
    }

    /// The handler runs on whatever thread says stop, so it must be quick. It ends with the subscription.
    #[must_use = "the handler ends with the subscription"]
    pub fn on_trip(&self, run: impl Fn(StopReason) + Send + Sync + 'static) -> Subscription {
        let mut state = self.state();
        state.last_id += 1;
        let id = state.last_id;
        state.handlers.push((id, Arc::new(run)));
        Subscription { signal: Arc::downgrade(&self.0), id }
    }
}

/// Keep it as long as the handler should run.
pub struct Subscription {
    signal: Weak<Mutex<State>>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let Some(signal) = self.signal.upgrade() else { return };
        // Taken out inside the lock and let go outside: what a handler holds may itself hold a subscription.
        let gone = {
            let mut state = signal.lock().unwrap_or_else(|broken| broken.into_inner());
            state.handlers.iter().position(|(id, _)| *id == self.id).map(|at| state.handlers.remove(at))
        };
        drop(gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicU32, Ordering::SeqCst},
        thread,
    };

    #[test]
    fn stop_trips_once() {
        let (signal, reasons) = (StopSignal::default(), Arc::new(Mutex::new(vec![])));
        let seen = reasons.clone();
        let subscription = signal.on_trip(move |reason| seen.lock().unwrap().push(reason));
        signal.trip(StopReason::Hotkey);
        signal.trip(StopReason::Button);
        assert_eq!(*reasons.lock().unwrap(), [StopReason::Hotkey]);
        signal.token();
        signal.trip(StopReason::Voice);
        assert_eq!(*reasons.lock().unwrap(), [StopReason::Hotkey, StopReason::Voice]);
        drop(subscription);
        signal.token();
        signal.trip(StopReason::Quit);
        assert_eq!(reasons.lock().unwrap().len(), 2);
    }

    #[test]
    fn stop_is_per_token() {
        let signal = StopSignal::default();
        let (before, another) = (signal.token(), signal.token());
        assert!(!signal.is_tripped(before), "giving out a token stops nobody");
        signal.trip(StopReason::Button);
        assert!(signal.is_tripped(before) && signal.is_tripped(another));
        assert_eq!(signal.check(before), Err(Problem::new(ErrorCode::Stopped)));
        let after = signal.token();
        assert!(!signal.is_tripped(after) && signal.check(after).is_ok());
        assert!(signal.is_tripped(before), "what was stopped stays stopped");
    }

    #[test]
    fn stop_from_many_threads() {
        for _ in 0..200 {
            let (signal, runs) = (StopSignal::default(), Arc::new(AtomicU32::new(0)));
            let count = runs.clone();
            let _subscription = signal.on_trip(move |_| {
                count.fetch_add(1, SeqCst);
            });
            thread::scope(|scope| {
                for _ in 0..8 {
                    scope.spawn(|| signal.trip(StopReason::Hotkey));
                }
            });
            assert_eq!(runs.load(SeqCst), 1);
        }
    }

    /// Letting go of the inner one inside the lock would lock twice.
    #[test]
    fn a_subscription_inside_a_handler_ends_with_it() {
        let (signal, runs) = (StopSignal::default(), Arc::new(AtomicU32::new(0)));
        let count = runs.clone();
        let inner = signal.on_trip(move |_| {
            count.fetch_add(1, SeqCst);
        });
        let outer = signal.on_trip(move |_| {
            let _held = &inner;
        });
        drop(outer);
        signal.trip(StopReason::Button);
        assert_eq!(runs.load(SeqCst), 0);
    }
}
