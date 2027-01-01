//! What has come of the steps of the task that runs, for the answer beside it. Whoever works on the task writes it down here. It
//! is kept only as long as the task runs, and much of it was read from the screen.
use crate::trace::{Doing, Step};
use helios_actions::text::clean;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// So many of the last steps, each with so many letters. That answer is short of time.
const MOST_STEPS: usize = 6;
const LONGEST_STEP: usize = 200;
/// So long what is said may still be about the last answer.
const GOES_ON: Duration = Duration::from_secs(90);
const LONGEST_TALK: usize = 300;
/// So many steps of one task are remembered for the line about it.
const MOST_TRACED: usize = 200;

#[derive(Debug, Default)]
struct Now {
    /// Which task it is, counted from the first.
    task: u64,
    steps: VecDeque<String>,
    /// When the last answer came, what the user had said, and what it was.
    talked: Option<(Instant, String, String)>,
    /// Every step of the task, for the line that says what was done. Unlike `steps` it lasts over all parts of a task and holds
    /// none of its words.
    trace: Vec<Step>,
    doing: Doing,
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
    /// A step of the task, typed, with how it really ended. This alone is where the lines about a task come from.
    pub fn did(&self, step: Step) {
        let mut now = self.now();
        if now.trace.len() < MOST_TRACED {
            now.trace.push(step.kept());
        }
    }
    /// The task watches a film or plays a game, or is an ordinary one again.
    pub fn goes(&self, doing: Doing) {
        self.now().doing = doing;
    }
    pub fn doing(&self) -> Doing {
        self.now().doing
    }
    /// A task of the user begins: what was traced before belongs to another one.
    pub fn start_trace(&self) {
        let mut now = self.now();
        (now.trace, now.doing) = (vec![], Doing::Task);
    }
    /// The steps of the task so far.
    pub fn trace(&self) -> Vec<Step> {
        self.now().trace.clone()
    }
    /// The same when the task is over. They are gone here afterwards.
    pub fn take_trace(&self) -> Vec<Step> {
        std::mem::take(&mut self.now().trace)
    }
    /// Something was asked and answered. Kept for a moment, because the next words are often about it.
    pub fn talked(&self, asked: &str, answered: &str) {
        let short = |text: &str| clean(text).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_TALK).collect();
        self.now().talked = Some((Instant::now(), short(asked), short(answered)));
    }
    /// What was said and answered just now, if that is not long ago.
    pub(crate) fn last_talk(&self) -> Option<(String, String)> {
        let mut now = self.now();
        now.talked.take_if(|(when, ..)| when.elapsed() > GOES_ON);
        now.talked.as_ref().map(|(_, asked, answered)| (asked.clone(), answered.clone()))
    }
    /// It is over, and nothing of its steps is kept.
    pub(crate) fn end(&self) {
        self.now().steps.clear();
    }
    /// The number of the task, and its last steps.
    pub(crate) fn steps(&self) -> (u64, Vec<String>) {
        let now = self.now();
        (now.task, now.steps.iter().cloned().collect())
    }
}
