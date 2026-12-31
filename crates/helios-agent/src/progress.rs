//! What has come of the steps of the task that runs, for the answer beside it. Whoever works on the task writes it down here. It
//! is kept only as long as the task runs, and much of it was read from the screen.
use helios_actions::text::clean;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
};

/// So many of the last steps, each with so many letters. That answer is short of time.
const MOST_STEPS: usize = 6;
const LONGEST_STEP: usize = 200;

#[derive(Debug, Default)]
struct Now {
    /// Which task it is, counted from the first.
    task: u64,
    steps: VecDeque<String>,
}

/// All clones are the same.
#[derive(Debug, Clone, Default)]
pub struct Progress(Arc<Mutex<Now>>);

impl Progress {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    /// A task begins.
    pub(crate) fn begin(&self) {
        let mut now = self.now();
        (now.task, now.steps) = (now.task + 1, VecDeque::new());
    }
    pub(crate) fn step(&self, line: &str) {
        let mut now = self.now();
        if now.steps.len() == MOST_STEPS {
            now.steps.pop_front();
        }
        now.steps.push_back(clean(line).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_STEP).collect());
    }
    /// It is over, and nothing of it is kept.
    pub(crate) fn end(&self) {
        self.now().steps.clear();
    }
    /// The number of the task, and its last steps.
    pub(crate) fn steps(&self) -> (u64, Vec<String>) {
        let now = self.now();
        (now.task, now.steps.iter().cloned().collect())
    }
}
