//! Words that have not become an order yet: whether they are finished and meant for Helios is being judged, or more is waited for.
//! Stop, pause and the other commands never come here.
use super::*;

/// What a model makes of what was heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judged {
    /// A request, a question or a useful remark.
    Go,
    /// The sentence is not finished.
    Wait,
    /// Mumbling, thinking aloud, talking to somebody else.
    Ignore,
    /// To be answered while the task goes on.
    Talk,
    /// The task is given up for this.
    Instead,
    /// To be done when the task is over.
    Afterwards,
    /// To be done at once, and then the task goes on.
    First,
    /// The task is given up, and nothing else is wanted.
    Drop,
}

pub(super) struct Pending {
    pub(super) words: String,
    /// The judgement that is awaited. None: the sentence is not finished, and more is waited for.
    judge: Option<u32>,
    since: Instant,
    /// What Helios was saying when somebody spoke. It goes on with it if the words were not for it.
    cut_off: Vec<String>,
    /// A card asked for a yes while these words were under way, so they are not acted on.
    saw_approval: bool,
    /// For Helios beyond doubt. Only what it is for the task is asked.
    is_meant: bool,
    /// Nothing more has come for a long while, so it counts as it is.
    has_waited: bool,
}

impl Pending {
    /// Somebody looks for a word, and the rest is waited for.
    pub(super) fn is_unfinished(&self) -> bool {
        self.judge.is_none()
    }
}

impl VoiceControl {
    /// Whether there is somebody to judge. Without one all words count.
    pub fn set_can_judge(&mut self, can_judge: bool) {
        self.can_judge = can_judge;
    }

    /// Helios asked something in words, so what comes next is its answer: it is neither judged nor taken for a filler.
    pub fn set_expects_answer(&mut self, expects_answer: bool) {
        self.expects_answer = expects_answer;
    }

    /// The number of the judgement that is still wanted.
    pub fn judging(&self) -> Option<u32> {
        self.pending.as_ref()?.judge
    }

    /// Drops what has not become an order.
    pub fn forget(&mut self) {
        self.pending = None;
    }

    /// What an `Order::Judge` came to. Nothing happens if that is not wanted any more.
    pub fn judged(&mut self, number: u32, judged: Judged, now: Instant) -> Option<Order> {
        if self.judging() != Some(number) {
            return None;
        }
        let mut pending = self.pending.take()?;
        match judged {
            // Whatever they were for: with a card open meanwhile, the answer is on the screen.
            Judged::Go | Judged::Talk | Judged::Instead | Judged::Afterwards | Judged::First if pending.saw_approval => return Some(self.go(&pending)),
            // The task is over by now, so there is nothing to put it before or behind.
            Judged::Afterwards | Judged::First if self.scene == Scene::Idle => return Some(self.go(&pending)),
            // The key was let go, or the name was said: that is a whole sentence, and for Helios.
            Judged::Ignore | Judged::Wait if pending.is_meant => return Some(self.go(&pending)),
            Judged::Wait if pending.has_waited => return Some(self.go(&pending)),
            Judged::Afterwards => {
                self.settle_hold();
                return Some(Order::Afterwards(pending.words));
            }
            Judged::First => {
                self.pause_task(); // until it is handed over
                return Some(Order::First(pending.words));
            }
            Judged::Drop => {
                self.pause_task();
                return Some(Order::Command(Command::Stop));
            }
            Judged::Go => return Some(self.go(&pending)),
            Judged::Instead => {
                self.pause_task();
                return Some(Order::Instead(pending.words));
            }
            Judged::Talk => {
                self.settle_hold();
                return Some(Order::Talk(pending.words));
            }
            Judged::Wait => {
                (pending.judge, pending.since) = (None, now);
                self.pending = Some(pending);
                self.settle_hold();
            }
            Judged::Ignore => {
                self.settle_hold();
                if !pending.cut_off.is_empty() && self.speech.is_none() && !self.somebody_speaks() {
                    self.speak(pending.cut_off, now);
                    self.speak_on(now);
                }
            }
        }
        None
    }

    /// A card asks for a yes now. No words that are still under way may be taken for one, or for anything else.
    pub(super) fn has_seen_approval(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.saw_approval = true;
        }
    }

    /// Who stops or pauses Helios does not want what was said just before to begin afterwards.
    pub(super) fn obey(&mut self, command: Command) {
        if matches!(command, Command::Stop | Command::Pause) {
            self.forget();
        }
    }

    /// "Uh": the sentence may still go on.
    pub(super) fn hesitates(&mut self, now: Instant) {
        if let Some(pending) = self.pending.as_mut().filter(|pending| pending.judge.is_none()) {
            pending.since = now;
        }
    }

    /// Words that are no command, joined to those that wait.
    /// `is_meant` for Helios beyond doubt, so nobody is asked.
    pub(super) fn sort(&mut self, text: &str, cut_off: Vec<String>, (is_meant, has_waited): (bool, bool), now: Instant) -> Order {
        let mut pending = Pending { words: text.into(), judge: None, since: now, cut_off, saw_approval: self.scene == Scene::Approval, is_meant, has_waited };
        if let Some(before) = self.pending.take() {
            pending.words = format!("{} {text}", before.words);
            pending.saw_approval |= before.saw_approval;
            pending.is_meant |= before.is_meant;
            if pending.cut_off.is_empty() {
                pending.cut_off = before.cut_off;
            }
        }
        // An answer is never dropped.
        if self.scene == Scene::Question && !pending.saw_approval {
            return Order::Answer(pending.words);
        }
        // While a task runs, it still has to be found out whether it belongs to it, comes after it or replaces it.
        if is_meant && self.scene != Scene::Working || !self.can_judge || self.expects_answer || pending.saw_approval {
            return self.go(&pending);
        }
        self.judgements += 1;
        pending.judge = Some(self.judgements);
        let words = pending.words.clone();
        self.pending = Some(pending);
        Order::Judge { number: self.judgements, words }
    }

    /// The order carries what Helios does now, so nothing may begin before it is carried out.
    fn go(&mut self, pending: &Pending) -> Order {
        self.arbiter.hold(Hold::Voice);
        self.holds = true;
        let words = pending.words.clone();
        match self.scene {
            _ if pending.saw_approval => Order::ConfirmOnScreen,
            Scene::Idle => Order::NewTask(words),
            _ => Order::AddToTask(words),
        }
    }

    /// The judgement is late, or nothing more came after an unfinished sentence. Then the words count.
    pub(super) fn overdue(&mut self, now: Instant) -> Option<Order> {
        let pending = self.pending.as_ref()?;
        let waited = now.saturating_duration_since(pending.since);
        match pending.judge {
            Some(number) if waited >= JUDGE_LIMIT => self.judged(number, Judged::Go, now),
            None if waited >= (if self.patience > UTTERANCE_PAUSE { UNFINISHED_WAIT_PATIENT } else { UNFINISHED_WAIT }) && self.utterances.is_empty() => {
                let pending = self.pending.take()?;
                Some(self.go(&pending))
            }
            _ => None,
        }
    }
}
