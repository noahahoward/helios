//! Who may use Helios from outside, and who has the screen. Only states and the rules between them: nothing here waits, asks,
//! reads the clock or writes, so every rule can be tried in a test.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

/// At most this many questions in `QUESTION_TIME`, so that nobody can wear the user down.
const MOST_QUESTIONS: usize = 3;
const QUESTION_TIME: Duration = Duration::from_secs(600);

/// What the user answers to "may this program use Helios?". A yes is for this one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allow {
    No,
    Yes,
    /// A yes that the user has given before for this program: nobody was asked now, so it does not count as a question.
    Known,
}

/// Who has the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// A task of Helios.
    Helios,
    /// A call of the connection with this number.
    Outside(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Off,
    /// The stop key.
    Stopped,
    /// There have been too many questions.
    TooMany,
    /// The user said no, or ended it.
    Refused,
    /// A question has been open for too long.
    Asking,
    Busy,
}

impl Refusal {
    /// What the outside model reads.
    pub fn sentence(self) -> &'static str {
        match self {
            Refusal::Off => "The user has turned off the use of Helios by other agents; ask them to turn it on in the settings of Helios.",
            Refusal::Stopped => "The user pressed stop; ask them to allow other agents again in Helios.",
            Refusal::TooMany => "There were too many requests to use Helios; ask the user to allow other agents again in Helios.",
            Refusal::Refused => "The user does not allow this program to use Helios; ask them to allow other agents again in Helios.",
            Refusal::Asking => "Helios is still waiting for the user to answer another question; try again after they have.",
            Refusal::Busy => "Helios or another agent is using the screen right now; try again when that is done.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    /// And the screen is taken, if it was wanted.
    Run,
    /// Ask the user and bring the answer to `answer` with this number.
    Ask(u64),
    /// Another question is open. Try again in a moment.
    Wait,
    Refuse(Refusal),
}

struct Question {
    number: u64,
    connection: u64,
    key: String,
    /// A stop or the switch came while it was open: its answer counts for nothing.
    is_void: bool,
}

/// Off until switched on.
#[derive(Default)]
pub struct Gate {
    on: bool,
    stopped: bool,
    has_too_many: bool,
    /// Connections the user has said yes to, with their `Program::key`.
    allowed: BTreeMap<u64, String>,
    /// `Program::key` of those the user has said no to.
    refused: BTreeSet<String>,
    /// Open until its answer is here, so that there is never a second card.
    question: Option<Question>,
    asked: u64,
    lately: VecDeque<Instant>,
    screen: Option<Holder>,
    /// A task of Helios has the screen or waits for it. Then no other takes it and no card opens.
    is_claimed: bool,
}

impl Gate {
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Turning it off forgets every yes and no. A stop stays, and whoever has the screen keeps it until it gives it back.
    pub fn switch(&mut self, on: bool) {
        if !on {
            self.allowed.clear();
            self.forgive();
        }
        self.on = on;
    }

    /// May this connection do something now? With `wants_screen` the screen is taken in the same step, so that nothing gets in
    /// between.
    pub fn admit(&mut self, connection: u64, key: &str, wants_screen: Option<Holder>, now: Instant) -> Admit {
        let refusal = match () {
            () if !self.on => Refusal::Off,
            () if self.stopped => Refusal::Stopped,
            () if self.has_too_many => Refusal::TooMany,
            // The user's own task comes first: nothing of another program gets in its way, and no card stops it from acting.
            () if self.is_claimed && (wants_screen.is_some() || !self.allowed.contains_key(&connection)) => Refusal::Busy,
            () if self.allowed.contains_key(&connection) => match wants_screen {
                Some(holder) if !self.take_screen(holder) => Refusal::Busy,
                _ => return Admit::Run,
            },
            () if self.refused.contains(key) => Refusal::Refused,
            () if self.question.is_some() => return Admit::Wait,
            () => {
                self.lately.retain(|asked| now.saturating_duration_since(*asked) < QUESTION_TIME);
                if self.lately.len() < MOST_QUESTIONS {
                    self.lately.push_back(now);
                    self.asked += 1;
                    self.question = Some(Question { number: self.asked, connection, key: key.into(), is_void: false });
                    return Admit::Ask(self.asked);
                }
                self.has_too_many = true;
                Refusal::TooMany
            }
        };
        Admit::Refuse(refusal)
    }

    /// The answer to the open question, or None if there will be none. Either way the question is closed.
    pub fn answer(&mut self, number: u64, allow: Option<Allow>) {
        let Some(question) = self.question.take_if(|question| question.number == number) else { return };
        match allow.filter(|_| !question.is_void) {
            Some(Allow::Yes) => {
                self.allowed.insert(question.connection, question.key);
            }
            Some(Allow::Known) => {
                self.lately.pop_back();
                self.allowed.insert(question.connection, question.key);
            }
            Some(Allow::No) => self.refuse(question.key),
            None => {}
        }
    }

    /// The connection is gone, and its yes with it.
    pub fn close(&mut self, connection: u64) {
        self.allowed.remove(&connection);
        if let Some(question) = self.question.as_mut().filter(|question| question.connection == connection) {
            question.is_void = true;
        }
    }

    /// The user ends the use by this connection. It counts as a no.
    pub fn end(&mut self, connection: u64, key: &str) {
        self.close(connection);
        self.refuse(key.into());
    }

    /// A no also takes back every yes given to the same, so that lifting it later brings none of them back.
    fn refuse(&mut self, key: String) {
        self.allowed.retain(|_, allowed| *allowed != key);
        self.refused.insert(key);
    }

    /// The stop key: every yes is gone, and nothing runs until `allow_again`.
    pub fn stop(&mut self) {
        self.stopped = true;
        self.allowed.clear();
        self.void();
    }

    /// The user has acted in Helios: lifts a stop, every no and the limit of questions. It allows nobody.
    pub fn allow_again(&mut self) {
        self.stopped = false;
        self.forgive();
    }

    fn forgive(&mut self) {
        self.has_too_many = false;
        self.refused.clear();
        self.lately.clear();
        self.void();
    }

    fn void(&mut self) {
        if let Some(question) = &mut self.question {
            question.is_void = true;
        }
    }

    /// Whether there is something that `allow_again` would lift.
    pub fn is_blocked(&self) -> bool {
        self.stopped || self.has_too_many || !self.refused.is_empty()
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// False if somebody else has the screen.
    pub fn take_screen(&mut self, holder: Holder) -> bool {
        let is_free = self.screen.is_none_or(|has| has == holder);
        if is_free {
            self.screen = Some(holder);
        }
        is_free
    }

    pub fn give_screen(&mut self, holder: Holder) {
        if self.screen == Some(holder) {
            self.screen = None;
        }
    }

    /// A task of Helios wants the screen. True once it has it; until then whoever has it has to be ended.
    pub fn claim(&mut self) -> bool {
        self.is_claimed = true;
        self.take_screen(Holder::Helios)
    }

    /// The task of Helios is over.
    pub fn unclaim(&mut self) {
        self.is_claimed = false;
        self.give_screen(Holder::Helios);
    }

    /// The connection whose question is open.
    pub fn asking(&self) -> Option<u64> {
        self.question.as_ref().map(|question| question.connection)
    }

    pub fn screen(&self) -> Option<Holder> {
        self.screen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNSIGNED: &str = "";

    fn on() -> Gate {
        let mut gate = Gate::default();
        gate.switch(true);
        gate
    }

    fn ask(gate: &mut Gate, connection: u64, key: &str) -> u64 {
        match gate.admit(connection, key, None, Instant::now()) {
            Admit::Ask(number) => number,
            other => panic!("{other:?}"),
        }
    }

    fn now(gate: &mut Gate, connection: u64, key: &str) -> Admit {
        gate.admit(connection, key, None, Instant::now())
    }

    #[test]
    fn a_yes_is_for_one_connection_until_it_closes_or_all_is_ended() {
        let mut gate = Gate::default();
        assert_eq!(now(&mut gate, 1, "a"), Admit::Refuse(Refusal::Off));
        for ends in [|gate: &mut Gate| gate.close(1), |gate: &mut Gate| gate.switch(false), Gate::stop] {
            let mut gate = on();
            let question = ask(&mut gate, 1, "a");
            gate.answer(question, Some(Allow::Yes));
            assert_eq!(now(&mut gate, 1, "a"), Admit::Run);
            assert!(matches!(now(&mut gate, 2, "a"), Admit::Ask(_)), "the next one is asked about again");
            ends(&mut gate);
            gate.switch(true);
            gate.allow_again();
            assert_ne!(now(&mut gate, 1, "a"), Admit::Run);
        }
    }

    #[test]
    fn a_no_covers_a_signature_or_all_without_one_until_the_user_lifts_it() {
        for lifts in [Gate::allow_again, |gate: &mut Gate| [false, true].into_iter().for_each(|on| gate.switch(on))] {
            let mut gate = on();
            for (connection, key) in [(1, UNSIGNED), (2, "a")] {
                let question = ask(&mut gate, connection, key);
                gate.answer(question, Some(Allow::No));
            }
            assert_eq!(now(&mut gate, 3, UNSIGNED), Admit::Refuse(Refusal::Refused));
            assert_eq!(now(&mut gate, 4, "a"), Admit::Refuse(Refusal::Refused));
            assert!(gate.is_blocked());
            lifts(&mut gate);
            assert!(!gate.is_blocked() && matches!(now(&mut gate, 5, UNSIGNED), Admit::Ask(_)));
        }
    }

    #[test]
    fn ending_a_connection_counts_as_a_no() {
        let mut gate = on();
        let question = ask(&mut gate, 1, "a");
        gate.answer(question, Some(Allow::Yes));
        gate.end(1, "a");
        assert_eq!(now(&mut gate, 1, "a"), Admit::Refuse(Refusal::Refused));
    }

    #[test]
    fn a_no_takes_back_the_yes_of_the_others_of_that_kind() {
        for key in [UNSIGNED, "a"] {
            let mut gate = on();
            let question = ask(&mut gate, 1, key);
            gate.answer(question, Some(Allow::Yes));
            let question = ask(&mut gate, 2, key);
            gate.answer(question, Some(Allow::No));
            assert_eq!(now(&mut gate, 1, key), Admit::Refuse(Refusal::Refused));
            gate.allow_again();
            assert!(matches!(now(&mut gate, 1, key), Admit::Ask(_)), "lifting the no does not bring the yes back");
        }
    }

    #[test]
    fn one_question_at_a_time_also_while_a_void_one_is_still_open() {
        let mut gate = on();
        let question = ask(&mut gate, 1, "a");
        assert_eq!(now(&mut gate, 2, "b"), Admit::Wait);
        gate.stop();
        gate.allow_again();
        assert_eq!(now(&mut gate, 2, "b"), Admit::Wait, "the card is still there");
        gate.answer(question, Some(Allow::Yes));
        assert!(matches!(now(&mut gate, 1, "a"), Admit::Ask(_)), "the late yes did nothing");
    }

    #[test]
    fn three_questions_in_ten_minutes_then_nothing_until_the_user_acts() {
        let (mut gate, start) = (on(), Instant::now());
        let later = |seconds| start + Duration::from_secs(seconds);
        for connection in 1..=3 {
            let Admit::Ask(question) = gate.admit(connection, "a", None, later(connection)) else { panic!() };
            gate.answer(question, Some(Allow::Yes));
        }
        assert_eq!(gate.admit(4, "a", None, later(10)), Admit::Refuse(Refusal::TooMany));
        assert_eq!(gate.admit(1, "a", None, later(10)), Admit::Refuse(Refusal::TooMany), "everything");
        assert_eq!(gate.admit(4, "a", None, later(5000)), Admit::Refuse(Refusal::TooMany), "time does not lift it");
        gate.allow_again();
        assert!(matches!(gate.admit(4, "a", None, later(5001)), Admit::Ask(_)));
        let mut gate = on();
        for connection in 1..=10 {
            let Admit::Ask(question) = gate.admit(connection, "a", None, later(connection * 300)) else { panic!("{connection}") };
            gate.answer(question, None);
        }
    }

    /// A program that may always use Helios connects again and again, also after a pause, and wears nobody down by that.
    #[test]
    fn a_yes_given_before_is_no_question() {
        let mut gate = on();
        for connection in 1..=10 {
            let question = ask(&mut gate, connection, "a");
            gate.answer(question, Some(Allow::Known));
            assert_eq!(now(&mut gate, connection, "a"), Admit::Run);
        }
        assert!(!gate.is_blocked());
        let question = ask(&mut gate, 11, "b");
        gate.answer(question, Some(Allow::No));
        assert_eq!(now(&mut gate, 12, "b"), Admit::Refuse(Refusal::Refused), "a no still holds");
        gate.stop();
        assert_eq!(now(&mut gate, 1, "a"), Admit::Refuse(Refusal::Stopped), "and so does a stop");
    }

    #[test]
    fn a_task_of_helios_claims_the_screen_and_nothing_else_gets_in() {
        let mut gate = on();
        let question = ask(&mut gate, 1, "a");
        gate.answer(question, Some(Allow::Yes));
        assert_eq!(gate.admit(1, "a", Some(Holder::Outside(1)), Instant::now()), Admit::Run);
        assert!(!gate.claim(), "the outside call still has it");
        gate.give_screen(Holder::Outside(1));
        assert_eq!(gate.admit(1, "a", Some(Holder::Outside(1)), Instant::now()), Admit::Refuse(Refusal::Busy), "nor may it take it back");
        assert_eq!(now(&mut gate, 2, "b"), Admit::Refuse(Refusal::Busy), "and nobody is asked meanwhile");
        assert!(gate.claim());
        gate.unclaim();
        assert_eq!(gate.admit(1, "a", Some(Holder::Outside(1)), Instant::now()), Admit::Run);
    }

    #[test]
    fn one_at_a_time_on_the_screen() {
        let mut gate = on();
        let question = ask(&mut gate, 1, "a");
        gate.answer(question, Some(Allow::Yes));
        assert!(gate.take_screen(Holder::Helios));
        assert_eq!(gate.admit(1, "a", Some(Holder::Outside(1)), Instant::now()), Admit::Refuse(Refusal::Busy));
        assert_eq!(now(&mut gate, 1, "a"), Admit::Run, "what needs no screen still runs");
        gate.give_screen(Holder::Helios);
        assert_eq!(gate.admit(1, "a", Some(Holder::Outside(1)), Instant::now()), Admit::Run);
        assert!(!gate.take_screen(Holder::Helios) && !gate.take_screen(Holder::Outside(2)));
        gate.give_screen(Holder::Helios);
        assert_eq!(gate.screen(), Some(Holder::Outside(1)), "only the holder gives it back");
    }
}
