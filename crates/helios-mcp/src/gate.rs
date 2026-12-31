//! Who may use Helios from outside, and who has the screen. Only states and the rules between them: nothing here waits, asks or
//! writes, so every rule can be tried in a test.
use std::collections::{BTreeMap, BTreeSet};

/// The name of a program that cannot be told. It is never allowed for good.
pub const UNKNOWN: &str = "an unknown program";

/// What the user answers to "may this program use Helios?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allow {
    No,
    UntilQuit,
    /// For every program of that name. The app keeps `Gate::always` in the settings.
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

/// Off until switched on.
#[derive(Debug, Default)]
pub struct Gate {
    on: bool,
    stopped: bool,
    until_quit: BTreeSet<String>,
    always: BTreeSet<String>,
    refused: BTreeSet<String>,
    /// Open questions by their number.
    asking: BTreeMap<u64, String>,
    asked: u64,
    screen: Option<Holder>,
}

impl Gate {
    /// `always`: the programs the user has allowed for good.
    pub fn new(always: impl IntoIterator<Item = String>) -> Self {
        Self { always: always.into_iter().filter(|name| name != UNKNOWN).collect(), ..Self::default() }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Turning it off forgets what was only allowed for this time. Whoever has the screen keeps it until it gives it back.
    pub fn switch(&mut self, on: bool) {
        if !on {
            self.until_quit.clear();
            self.refused.clear();
            self.asking.clear();
        }
        if self.on != on {
            self.stopped = false;
        }
        self.on = on;
    }

    /// May this program do something now? With `wants_screen` the screen is taken in the same step, so that nothing gets in between.
    pub fn admit(&mut self, program: &str, wants_screen: Option<Holder>) -> Admit {
        let refusal = match () {
            () if !self.on => Refusal::Off,
            () if self.stopped => Refusal::Stopped,
            () if self.refused.contains(program) => Refusal::Refused,
            () if self.always.contains(program) || self.until_quit.contains(program) => match wants_screen {
                Some(holder) if !self.take_screen(holder) => Refusal::Busy,
                _ => return Admit::Run,
            },
            () if self.asking.values().any(|asked| asked == program) => Refusal::Asking,
            () => {
                self.asked += 1;
                self.asking.insert(self.asked, program.into());
                return Admit::Ask(self.asked);
            }
        };
        Admit::Refuse(refusal)
    }

    /// The answer to an open question. A question that a stop, the switch or `withdraw` has closed takes no answer any more.
    pub fn answer(&mut self, question: u64, allow: Allow) {
        let Some(program) = self.asking.remove(&question) else { return };
        match allow {
            Allow::No => self.refused.insert(program),
            Allow::Always if program != UNKNOWN => self.always.insert(program),
            Allow::Always | Allow::UntilQuit => self.until_quit.insert(program),
        };
    }

    /// The question is gone before the user answered it.
    pub fn withdraw(&mut self, question: u64) {
        self.asking.remove(&question);
    }

    /// The user allows a program without being asked, also one they refused or ended before.
    pub fn allow(&mut self, program: &str, allow: Allow) {
        self.refused.remove(program);
        self.asked += 1;
        self.asking.insert(self.asked, program.into());
        self.answer(self.asked, allow);
    }

    /// The user ends the use by this program, also one allowed for good.
    pub fn end(&mut self, program: &str) {
        self.until_quit.remove(program);
        self.always.remove(program);
        self.asking.retain(|_, asked| asked != program);
        self.refused.insert(program.into());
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

    pub fn always(&self) -> Vec<String> {
        self.always.iter().cloned().collect()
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

    fn on() -> Gate {
        let mut gate = Gate::new([]);
        gate.switch(true);
        gate
    }

    fn question(gate: &mut Gate, program: &str) -> u64 {
        match gate.admit(program, None) {
            Admit::Ask(question) => question,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn off_until_switched_on() {
        let mut gate = Gate::new(["claude".into()]);
        assert_eq!(gate.admit("claude", None), Admit::Refuse(Refusal::Off));
        gate.switch(true);
        assert_eq!(gate.admit("claude", None), Admit::Run, "allowed for good");
    }

    #[test]
    fn a_new_program_is_asked_about_once() {
        let mut gate = on();
        let open = question(&mut gate, "claude");
        assert_eq!(gate.admit("claude", None), Admit::Refuse(Refusal::Asking));
        gate.answer(open, Allow::UntilQuit);
        assert_eq!(gate.admit("claude", None), Admit::Run);
        assert!(gate.always().is_empty());
        let other = question(&mut gate, "codex");
        gate.answer(other, Allow::No);
        assert_eq!(gate.admit("codex", None), Admit::Refuse(Refusal::Refused));
        gate.switch(false);
        gate.switch(true);
        assert!(matches!(gate.admit("claude", None), Admit::Ask(_)) && matches!(gate.admit("codex", None), Admit::Ask(_)));
    }

    #[test]
    fn always_is_by_name_and_never_for_the_unknown() {
        let mut gate = on();
        let open = question(&mut gate, "claude");
        gate.answer(open, Allow::Always);
        let open = question(&mut gate, UNKNOWN);
        gate.answer(open, Allow::Always);
        assert_eq!(gate.always(), ["claude"]);
        assert_eq!(gate.admit(UNKNOWN, None), Admit::Run, "until Helios quits");
        assert!(Gate::new([UNKNOWN.into()]).always().is_empty());
    }

    #[test]
    fn the_user_can_end_it_and_allow_it_again() {
        let mut gate = on();
        gate.allow("claude", Allow::Always);
        gate.end("claude");
        assert_eq!(gate.admit("claude", None), Admit::Refuse(Refusal::Refused));
        assert!(gate.always().is_empty());
        gate.allow("claude", Allow::UntilQuit);
        assert_eq!(gate.admit("claude", None), Admit::Run);
    }

    #[test]
    fn stop_blocks_all_until_allowed_again_and_voids_open_questions() {
        let mut gate = on();
        gate.allow("claude", Allow::Always);
        let open = question(&mut gate, "codex");
        gate.stop();
        assert_eq!(gate.admit("claude", None), Admit::Refuse(Refusal::Stopped));
        gate.answer(open, Allow::Always);
        gate.allow_again();
        assert_eq!(gate.admit("claude", None), Admit::Run);
        assert!(matches!(gate.admit("codex", None), Admit::Ask(_)), "the late yes did nothing");
    }

    #[test]
    fn one_at_a_time_on_the_screen() {
        let mut gate = on();
        gate.allow("claude", Allow::UntilQuit);
        assert!(gate.take_screen(Holder::Helios));
        assert_eq!(gate.admit("claude", Some(Holder::Outside(1))), Admit::Refuse(Refusal::Busy));
        assert_eq!(gate.admit("claude", None), Admit::Run, "what needs no screen still runs");
        gate.give_screen(Holder::Helios);
        assert_eq!(gate.admit("claude", Some(Holder::Outside(1))), Admit::Run);
        assert!(!gate.take_screen(Holder::Helios) && !gate.take_screen(Holder::Outside(2)));
        gate.give_screen(Holder::Helios);
        assert_eq!(gate.screen(), Some(Holder::Outside(1)), "only the holder gives it back");
    }
}
