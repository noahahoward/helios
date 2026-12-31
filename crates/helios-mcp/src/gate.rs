//! Who may use Helios from outside, and who has the screen. Only states and the rules between them: nothing here waits, asks or
//! writes, so every rule can be tried in a test.
use helios_platform::caller::Program;
use std::collections::{BTreeMap, BTreeSet};

/// What the user answers to "may this program use Helios?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allow {
    No,
    UntilQuit,
    /// Only for a program that `can_be_always`, for others it is `UntilQuit`. The app keeps `Gate::always` in the settings.
    Always,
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
    /// The user said no, or ended it.
    Refused,
    /// A question about this program is open already.
    Asking,
    Busy,
}

impl Refusal {
    /// What the outside model reads.
    pub fn sentence(self) -> &'static str {
        match self {
            Refusal::Off => "The user has turned off the use of Helios by other agents; ask them to turn it on in the settings of Helios.",
            Refusal::Stopped => "The user pressed stop; ask them to allow other agents again in Helios.",
            Refusal::Refused => "The user does not allow this program to use Helios; ask them to allow it in Helios.",
            Refusal::Asking => "Helios is still asking the user whether this program may use it; try again after they have answered.",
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
    Refuse(Refusal),
}

/// Off until switched on. Choices are kept by the `key` of a program.
#[derive(Debug, Default)]
pub struct Gate {
    on: bool,
    stopped: bool,
    until_quit: BTreeSet<String>,
    always: BTreeMap<String, Program>,
    refused: BTreeSet<String>,
    /// Open questions by their number.
    asking: BTreeMap<u64, Program>,
    asked: u64,
    screen: Option<Holder>,
}

impl Gate {
    /// `always`: the programs the user has allowed for good.
    pub fn new(always: impl IntoIterator<Item = Program>) -> Self {
        let always = always.into_iter().filter(|program| program.can_be_always && !program.key.is_empty());
        Self { always: always.map(|program| (program.key.clone(), program)).collect(), ..Self::default() }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Turning it off forgets what was only allowed for this time. A stop stays, and whoever has the screen keeps it until it gives
    /// it back.
    pub fn switch(&mut self, on: bool) {
        if !on {
            self.until_quit.clear();
            self.refused.clear();
            self.asking.clear();
        }
        self.on = on;
    }

    /// May this program do something now? With `wants_screen` the screen is taken in the same step, so that nothing gets in between.
    pub fn admit(&mut self, program: &Program, wants_screen: Option<Holder>) -> Admit {
        let key = &program.key;
        let is_allowed = self.until_quit.contains(key) || program.can_be_always && self.always.contains_key(key);
        let refusal = match () {
            () if !self.on => Refusal::Off,
            () if self.stopped => Refusal::Stopped,
            () if self.refused.contains(key) => Refusal::Refused,
            () if is_allowed => match wants_screen {
                Some(holder) if !self.take_screen(holder) => Refusal::Busy,
                _ => return Admit::Run,
            },
            () if self.asking.values().any(|asked| asked.key == *key) => Refusal::Asking,
            () => {
                self.asked += 1;
                self.asking.insert(self.asked, program.clone());
                return Admit::Ask(self.asked);
            }
        };
        Admit::Refuse(refusal)
    }

    /// The answer to an open question. A question that a stop, the switch or `withdraw` has closed takes no answer any more.
    pub fn answer(&mut self, question: u64, allow: Allow) {
        let Some(program) = self.asking.remove(&question) else { return };
        match allow {
            Allow::No => {
                self.refused.insert(program.key);
            }
            Allow::Always if program.can_be_always => {
                self.always.insert(program.key.clone(), program);
            }
            Allow::Always | Allow::UntilQuit => {
                self.until_quit.insert(program.key);
            }
        }
    }

    /// The question is gone before the user answered it.
    pub fn withdraw(&mut self, question: u64) {
        self.asking.remove(&question);
    }

    /// The user allows a program without being asked, also one they refused or ended before. A stop stays.
    pub fn allow(&mut self, program: &Program, allow: Allow) {
        self.refused.remove(&program.key);
        self.asked += 1;
        self.asking.insert(self.asked, program.clone());
        self.answer(self.asked, allow);
    }

    /// The user ends the use by the program with this key, also one allowed for good.
    pub fn end(&mut self, key: &str) {
        self.until_quit.remove(key);
        self.always.remove(key);
        self.asking.retain(|_, asked| asked.key != key);
        self.refused.insert(key.into());
    }

    /// The stop key: nothing runs until `allow_again`, whatever was allowed.
    pub fn stop(&mut self) {
        self.stopped = true;
        self.asking.clear();
    }

    pub fn allow_again(&mut self) {
        self.stopped = false;
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    pub fn always(&self) -> Vec<Program> {
        self.always.values().cloned().collect()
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

    pub fn screen(&self) -> Option<Holder> {
        self.screen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(name: &str) -> Program {
        Program { name: name.into(), path: format!("/x/{name}").into(), key: name.into(), can_be_always: true }
    }

    fn unsigned(name: &str) -> Program {
        Program { can_be_always: false, ..signed(name) }
    }

    fn on() -> Gate {
        let mut gate = Gate::new([]);
        gate.switch(true);
        gate
    }

    fn question(gate: &mut Gate, program: &Program) -> u64 {
        match gate.admit(program, None) {
            Admit::Ask(question) => question,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn off_until_switched_on() {
        let claude = signed("claude");
        let mut gate = Gate::new([claude.clone()]);
        assert_eq!(gate.admit(&claude, None), Admit::Refuse(Refusal::Off));
        gate.switch(true);
        assert_eq!(gate.admit(&claude, None), Admit::Run, "allowed for good");
    }

    #[test]
    fn a_new_program_is_asked_about_once() {
        let (claude, codex, mut gate) = (signed("claude"), signed("codex"), on());
        let open = question(&mut gate, &claude);
        assert_eq!(gate.admit(&claude, None), Admit::Refuse(Refusal::Asking));
        gate.answer(open, Allow::UntilQuit);
        assert_eq!(gate.admit(&claude, None), Admit::Run);
        assert!(gate.always().is_empty());
        let other = question(&mut gate, &codex);
        gate.answer(other, Allow::No);
        assert_eq!(gate.admit(&codex, None), Admit::Refuse(Refusal::Refused));
        gate.switch(false);
        gate.switch(true);
        assert!(matches!(gate.admit(&claude, None), Admit::Ask(_)) && matches!(gate.admit(&codex, None), Admit::Ask(_)));
    }

    #[test]
    fn always_is_only_for_a_program_that_can_have_it() {
        let (claude, node, mut gate) = (signed("claude"), unsigned("node"), on());
        let open = question(&mut gate, &claude);
        gate.answer(open, Allow::Always);
        let open = question(&mut gate, &node);
        gate.answer(open, Allow::Always);
        assert_eq!(gate.always(), [claude]);
        assert_eq!(gate.admit(&node, None), Admit::Run, "until Helios quits");
        assert!(Gate::new([node]).always().is_empty());
        // The same key from a program that cannot have it does not count.
        assert!(matches!(gate.admit(&unsigned("claude"), None), Admit::Ask(_)));
    }

    #[test]
    fn the_user_can_end_it_and_allow_it_again() {
        let (claude, mut gate) = (signed("claude"), on());
        gate.allow(&claude, Allow::Always);
        gate.end("claude");
        assert_eq!(gate.admit(&claude, None), Admit::Refuse(Refusal::Refused));
        assert!(gate.always().is_empty());
        gate.allow(&claude, Allow::UntilQuit);
        assert_eq!(gate.admit(&claude, None), Admit::Run);
    }

    #[test]
    fn only_the_user_lifts_a_stop_and_open_questions_are_void() {
        let (claude, codex, mut gate) = (signed("claude"), signed("codex"), on());
        gate.allow(&claude, Allow::Always);
        let open = question(&mut gate, &codex);
        gate.stop();
        assert_eq!(gate.admit(&claude, None), Admit::Refuse(Refusal::Stopped));
        gate.answer(open, Allow::Always);
        gate.switch(false);
        gate.switch(true);
        gate.allow(&claude, Allow::UntilQuit);
        assert_eq!(gate.admit(&claude, None), Admit::Refuse(Refusal::Stopped), "neither the switch nor a choice lifts it");
        gate.allow_again();
        assert_eq!(gate.admit(&claude, None), Admit::Run);
        assert!(matches!(gate.admit(&codex, None), Admit::Ask(_)), "the late yes did nothing");
    }

    #[test]
    fn one_at_a_time_on_the_screen() {
        let mut gate = on();
        let claude = signed("claude");
        gate.allow(&claude, Allow::UntilQuit);
        assert!(gate.take_screen(Holder::Helios));
        assert_eq!(gate.admit(&claude, Some(Holder::Outside(1))), Admit::Refuse(Refusal::Busy));
        assert_eq!(gate.admit(&claude, None), Admit::Run, "what needs no screen still runs");
        gate.give_screen(Holder::Helios);
        assert_eq!(gate.admit(&claude, Some(Holder::Outside(1))), Admit::Run);
        assert!(!gate.take_screen(Holder::Helios) && !gate.take_screen(Holder::Outside(2)));
        gate.give_screen(Holder::Helios);
        assert_eq!(gate.screen(), Some(Holder::Outside(1)), "only the holder gives it back");
    }
}
