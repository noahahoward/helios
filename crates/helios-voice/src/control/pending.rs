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
}

pub(super) struct Pending {
    pub(super) words: String,
    /// The judgement that is awaited. None: the sentence is not finished, and more is waited for.
    judge: Option<u32>,
    since: Instant,
    /// What Helios was saying when somebody spoke. It goes on with it if the words were not for it.
    cut_off: Vec<String>,
}

impl VoiceControl {
    /// Whether there is somebody to judge. Without one all words count.
    pub fn set_can_judge(&mut self, can_judge: bool) {
        self.can_judge = can_judge;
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
            Judged::Go => return Some(self.go(pending.words)),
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

    /// Only a command makes Helios do less, so what was said before it must not begin afterwards.
    pub(super) fn obey(&mut self, command: Command) {
        if command == Command::Stop {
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
    pub(super) fn sort(&mut self, text: &str, cut_off: Vec<String>, now: Instant) -> Order {
        let (words, cut_off) = match self.pending.take() {
            Some(before) => (format!("{} {text}", before.words), if cut_off.is_empty() { before.cut_off } else { cut_off }),
            None => (text.into(), cut_off),
        };
        // An answer is never dropped.
        if self.scene == Scene::Question {
            return Order::Answer(words);
        }
        if !self.can_judge {
            return self.go(words);
        }
        self.judgements += 1;
        self.pending = Some(Pending { words: words.clone(), judge: Some(self.judgements), since: now, cut_off });
        Order::Judge { number: self.judgements, words }
    }

    /// The order carries what Helios does now, so nothing may begin before it is carried out.
    fn go(&mut self, words: String) -> Order {
        self.arbiter.hold(Hold::Voice);
        self.holds = true;
        if self.scene == Scene::Idle { Order::NewTask(words) } else { Order::AddToTask(words) }
    }

    /// The judgement is late, or nothing more came after an unfinished sentence. Then the words count.
    pub(super) fn overdue(&mut self, now: Instant) -> Option<Order> {
        let pending = self.pending.as_ref()?;
        let waited = now.saturating_duration_since(pending.since);
        match pending.judge {
            Some(number) if waited >= JUDGE_LIMIT => self.judged(number, Judged::Go, now),
            None if waited >= UNFINISHED_WAIT && self.utterances.is_empty() => {
                let words = self.pending.take()?.words;
                Some(self.go(words))
            }
            _ => None,
        }
    }
}
