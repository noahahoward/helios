//! What is said while Helios listens: whether it is finished and meant for it, and while a task runs the answer beside it. The
//! model here is asked on a thread of its own; `voice.rs` hands over the words and takes what came back.
use super::*;
use helios_agent::aside::{Aside, Heard};
use helios_core::StopSignal;
use helios_voice::Judged;
use std::{sync::mpsc, thread};

/// What the model is asked to answer, and the number it got.
pub(super) struct Said {
    pub(super) number: u32,
    pub(super) words: String,
}

pub(super) enum Back {
    Judged(u32, Judged),
    /// Whether these words are whole, asked while somebody paused.
    Paused(String, bool),
    /// None: there is no answer that may be said.
    Answered(Said, Option<String>),
}

/// A judgement that runs or is there, for just these words.
struct Early {
    words: String,
    signal: StopSignal,
    verdict: mpsc::Receiver<Option<Heard>>,
}

/// Another comma or capital letter is no other sentence.
fn bare(words: &str) -> String {
    words.chars().filter(|sign| sign.is_alphanumeric() || *sign == ' ').collect::<String>().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) struct Beside {
    aside: Arc<Aside>,
    /// The judgement that runs, and how to break it off.
    asked: RefCell<Option<(u32, StopSignal)>>,
    /// The answer that is still wanted, and since when.
    answering: RefCell<Option<(u32, StopSignal, Instant)>>,
    answers: Cell<u32>,
    /// What was asked in a pause already, before anybody knew that it is the end.
    early: RefCell<Option<Early>>,
    send: mpsc::Sender<Back>,
    back: mpsc::Receiver<Back>,
}

fn tell(send: &mpsc::Sender<Back>, back: Back) {
    if send.send(back).is_ok() {
        later(|app| app.hear_news(Instant::now()));
    }
}

impl Beside {
    fn new(aside: Aside) -> Self {
        let (send, back) = mpsc::channel();
        Self { aside: Arc::new(aside), asked: RefCell::default(), answering: RefCell::default(), answers: Cell::new(0), early: RefCell::default(), send, back }
    }

    pub(super) fn is_ready(&self) -> bool {
        self.aside.is_ready()
    }

    /// Somebody pauses, with no task running. Perhaps this was all, so it is asked now, and nobody waits for it at the end.
    pub(super) fn judge_early(&self, words: &str) {
        let (asked, words) = (words.to_string(), bare(words));
        let mut early = self.early.borrow_mut();
        if words.is_empty() || early.as_ref().is_some_and(|early| early.words == words) {
            return;
        }
        let signal = StopSignal::default();
        let (token, aside) = (signal.token(), self.aside.clone());
        let (send, verdict) = mpsc::channel();
        if let Some(before) = early.replace(Early { words, signal: signal.clone(), verdict }) {
            before.signal.trip(StopReason::Voice);
        }
        let back = self.send.clone();
        thread::spawn(move || {
            let heard = aside.judge(&asked, None, (&signal, token));
            let _ = send.send(heard);
            if let Some(heard) = heard {
                tell(&back, Back::Paused(asked, heard != Heard::Wait));
            }
        });
    }

    /// `task` is what the user wants from the task that runs, if one does.
    pub(super) fn judge(&self, number: u32, words: String, task: Option<String>) {
        let signal = StopSignal::default();
        let token = signal.token();
        if let Some((_, before)) = self.asked.replace(Some((number, signal.clone()))) {
            before.trip(StopReason::Voice);
        }
        let (aside, send) = (self.aside.clone(), self.send.clone());
        let early = self.early.borrow_mut().take().filter(|early| task.is_none() && early.words == bare(&words));
        thread::spawn(move || {
            let heard = early.and_then(|early| early.verdict.recv().ok().flatten()).or_else(|| aside.judge(&words, task.as_deref(), (&signal, token)));
            // Without a verdict the words count.
            let judged = match heard {
                None | Some(Heard::Go) => Judged::Go,
                Some(Heard::Wait) => Judged::Wait,
                Some(Heard::Ignore) => Judged::Ignore,
                Some(Heard::Talk) => Judged::Talk,
                Some(Heard::Instead) => Judged::Instead,
                Some(Heard::Afterwards) => Judged::Afterwards,
                Some(Heard::First) => Judged::First,
                Some(Heard::Drop) => Judged::Drop,
            };
            tell(&send, Back::Judged(number, judged));
        });
    }

    /// One answer at a time: a newer question takes the place of the one before.
    pub(super) fn answer(&self, words: String, task: String, happened: Vec<String>) {
        self.drop_answer();
        let number = self.answers.get() + 1;
        self.answers.set(number);
        let signal = StopSignal::default();
        let token = signal.token();
        *self.answering.borrow_mut() = Some((number, signal.clone(), Instant::now()));
        let (aside, send) = (self.aside.clone(), self.send.clone());
        thread::spawn(move || {
            let answer = aside.answer(&words, &task, &happened, (&signal, token));
            tell(&send, Back::Answered(Said { number, words }, answer));
        });
    }

    /// Once: whether this answer is still wanted.
    pub(super) fn is_wanted(&self, number: u32) -> bool {
        self.answering.borrow_mut().take_if(|(wanted, ..)| *wanted == number).is_some()
    }

    /// After a stop nothing more is said about the task that was.
    pub(super) fn drop_answer(&self) {
        if let Some((_, signal, _)) = self.answering.borrow_mut().take() {
            signal.trip(StopReason::Voice);
        }
    }

    /// It comes back without an answer then.
    pub(super) fn break_off_late(&self, now: Instant) {
        if let Some((_, signal, since)) = &*self.answering.borrow()
            && now.saturating_duration_since(*since) >= tunables::ASIDE_ANSWER
        {
            signal.trip(StopReason::Voice);
        }
    }

    pub(super) fn take(&self) -> Option<Back> {
        self.back.try_recv().ok()
    }

    /// Frees the model of a judgement that voice does not wait for any more.
    pub(super) fn keep_only(&self, wanted: Option<u32>) {
        if let Some((_, signal)) = self.asked.borrow_mut().take_if(|(number, _)| Some(*number) != wanted) {
            signal.trip(StopReason::Voice);
        }
    }
}

impl App {
    /// From now on the model here says what of the things heard is meant for Helios.
    pub fn set_aside(&self, aside: Aside) {
        _ = self.beside.set(Beside::new(aside));
    }
}
