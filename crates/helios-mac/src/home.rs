//! Questions that Helios puts to its own windows. macOS answers those right on the thread that asks, and what draws the windows may only be
//! used on the main thread: asked on another one while a window was being drawn, Helios crashed.
use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering::SeqCst},
        mpsc,
    },
    time::Duration,
};

/// How long the main thread may take until it comes to a question.
const PATIENCE: Duration = Duration::from_secs(1);
const WAITS: u8 = 0;
const BEGUN: u8 = 1;
const GIVEN_UP: u8 = 2;

/// Something that is handed to the main thread and back as a whole.
struct Across<T>(T);
// SAFETY: it is used by one thread at a time. The one that asks waits until the main thread is done with it, or takes care that it is never used.
unsafe impl<T> Send for Across<T> {}
impl<T> Across<T> {
    fn open(self) -> T {
        self.0
    }
}

pub(crate) fn is_own(pid: i32) -> bool {
    u32::try_from(pid).is_ok_and(|pid| pid == std::process::id())
}

/// Asks on the main thread. None if that did not come to it in time, and then it is not asked later either: a press that comes late would be one
/// that nobody expects any more.
pub(crate) fn on_main<R: 'static>(ask: impl FnOnce() -> R + 'static) -> Option<R> {
    if MainThreadMarker::new().is_some() {
        return Some(ask());
    }
    let state = Arc::new(AtomicU8::new(WAITS));
    let (tell, told) = mpsc::channel();
    let (ask, begins) = (Across(ask), state.clone());
    DispatchQueue::main().exec_async(move || {
        let ask = ask.open();
        if begins.compare_exchange(WAITS, BEGUN, SeqCst, SeqCst).is_ok() {
            let _ = tell.send(Across(ask()));
        }
    });
    let answer = match told.recv_timeout(PATIENCE) {
        Ok(answer) => Some(answer),
        Err(_) if state.compare_exchange(WAITS, GIVEN_UP, SeqCst, SeqCst).is_ok() => None,
        Err(_) => told.recv().ok(), // it has just begun
    };
    answer.map(Across::open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// In the tests of Rust the main thread only waits, as one that hangs.
    #[test]
    fn a_main_thread_that_hangs_is_not_waited_for_and_does_nothing_later() {
        static IS_ASKED: AtomicBool = AtomicBool::new(false);
        let start = std::time::Instant::now();
        assert_eq!(on_main(|| IS_ASKED.store(true, SeqCst)), None);
        assert!(start.elapsed() < PATIENCE * 2 && !IS_ASKED.load(SeqCst));
    }
}
