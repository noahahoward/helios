//! What has come of the steps of the task that runs, for the answer beside it. Whoever works on the task writes it down here. It
//! is kept only as long as the task runs, and much of it was read from the screen.
use crate::trace::{self, End, Kind, Step};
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
    /// When the last step was over, or the task began.
    since: Option<Instant>,
    /// The last line was a step, so `ended` may say how that one went.
    was_step: bool,
}

impl Now {
    fn traced(&mut self, kind: Kind, name: String, end: End) {
        let took_ms = self.since.replace(Instant::now()).map_or(0, |since| since.elapsed().as_millis().try_into().unwrap_or(u64::MAX));
        if self.trace.len() < MOST_TRACED {
            self.trace.push(Step { kind, name, end, took_ms });
        }
    }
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
        (now.since, now.was_step) = (Some(Instant::now()), false);
    }
    /// A line about what has just been done, as whoever works on the task puts it.
    pub fn step(&self, line: &str) {
        let mut now = self.now();
        let heard = trace::heard(line);
        now.was_step = heard.is_some();
        if let Some((kind, name, end)) = heard {
            now.traced(kind, name, end);
        }
        if now.steps.len() == MOST_STEPS {
            now.steps.pop_front();
        }
        now.steps.push_back(clean(line).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_STEP).collect());
    }
    /// How the step of the last line really went. To be called right after that line.
    pub fn ended(&self, end: End) {
        let mut now = self.now();
        if now.was_step
            && let Some(step) = now.trace.last_mut()
        {
            step.end = end;
        }
    }
    /// A step the user said no to before anything was tried. `words` are those of the tool call.
    pub fn refused(&self, words: &str) {
        if let Some((kind, ..)) = trace::heard(&format!("{words}: ")) {
            self.now().traced(kind, String::new(), End::Declined);
        }
    }
    /// The window of this app is being read. Once for each app of a task.
    pub fn read(&self, app: &str) {
        let mut now = self.now();
        if !now.trace.iter().any(|step| step.kind == Kind::Read && step.name == app) {
            now.was_step = false;
            now.traced(Kind::Read, app.into(), End::Worked);
        }
    }
    /// A task of the user begins: what was traced before belongs to another one.
    pub fn start_trace(&self) {
        let mut now = self.now();
        (now.trace, now.since, now.was_step) = (vec![], Some(Instant::now()), false);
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
