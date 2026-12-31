//! Whether what was said is finished and meant for Helios. The model here is asked beside whatever else it does, on a thread of
//! its own; `voice.rs` hands over the words and takes what came back.
use super::*;
use helios_agent::aside::{Aside, Heard};
use helios_core::StopSignal;
use helios_voice::Judged;
use std::{sync::mpsc, thread};

/// The number of a judgement and what came of it.
type Verdict = (u32, Option<Heard>);

pub(super) struct Beside {
    aside: Arc<Aside>,
    /// The judgement that runs, and how to break it off.
    asked: RefCell<Option<(u32, StopSignal)>>,
    send: mpsc::Sender<Verdict>,
    verdicts: mpsc::Receiver<Verdict>,
}

impl Beside {
    fn new(aside: Aside) -> Self {
        let (send, verdicts) = mpsc::channel();
        Self { aside: Arc::new(aside), asked: RefCell::default(), send, verdicts }
    }

    pub(super) fn is_ready(&self) -> bool {
        self.aside.is_ready()
    }

    pub(super) fn judge(&self, number: u32, words: String) {
        let signal = StopSignal::default();
        let token = signal.token();
        if let Some((_, before)) = self.asked.replace(Some((number, signal.clone()))) {
            before.trip(StopReason::Voice);
        }
        let (aside, send) = (self.aside.clone(), self.send.clone());
        thread::spawn(move || {
            let heard = aside.judge(&words, (&signal, token));
            if send.send((number, heard)).is_ok() {
                later(|app| app.hear_news(Instant::now()));
            }
        });
    }

    /// Without a verdict the words count.
    pub(super) fn take(&self) -> Option<(u32, Judged)> {
        let (number, heard) = self.verdicts.try_recv().ok()?;
        let judged = match heard {
            None | Some(Heard::Go) => Judged::Go,
            Some(Heard::Wait) => Judged::Wait,
            Some(Heard::Ignore) => Judged::Ignore,
        };
        Some((number, judged))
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
