//! Asks for one permission after the other, so that none of the system's questions comes up in the middle of a task. There is
//! never a second question while one is open, and asking only asks: no microphone and no camera is opened by it.
use helios_platform::{Allowed, Answer, Permission, Permissions};
use std::collections::VecDeque;

/// Everything Helios can ever ask for, in the order of asking. The last two lead to the System Settings and may need a new
/// start, which would cut off whatever came after them.
pub const EVERYTHING: [Permission; 8] = [
    Permission::Desktop,
    Permission::Documents,
    Permission::Downloads,
    Permission::Hearing,
    Permission::Speech,
    Permission::Camera,
    Permission::Control,
    Permission::Screen,
];

/// How often `tick` is called.
pub const EVERY: std::time::Duration = std::time::Duration::from_millis(500);
/// Ticks after which a system that has shown no question is taken to show none.
const NOTHING_SHOWN: u32 = 4;
/// Ticks after which the System Settings are not waited for any longer.
const LONGEST: u32 = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Allowed,
    NotAllowed,
    NotAsked,
}

/// Where one permission stands. `was_asked` is what Helios has noted itself, for those of which the system does not say it.
pub fn standing(system: &dyn Permissions, what: Permission, all_wanted: bool, was_asked: bool) -> Standing {
    match (system.state(what), system.answer(what)) {
        (Allowed::Some, _) if what == Permission::Control && !all_wanted => Standing::Allowed,
        (Allowed::All | Allowed::NotNeeded, _) => Standing::Allowed,
        (_, Some(Answer::NotAsked)) => Standing::NotAsked,
        (_, Some(_)) => Standing::NotAllowed,
        (_, None) if was_asked => Standing::NotAllowed,
        (_, None) => Standing::NotAsked,
    }
}

/// What the one who runs the sequence sees of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub question_is_open: bool,
    pub has_keyboard: bool,
}

struct Open {
    what: Permission,
    ticks: u32,
    /// The user was away from Helios: at a question, or in the System Settings.
    was_away: bool,
    /// The system tells nobody when this one is answered, or it can only be given in the System Settings.
    in_settings: bool,
    in_settings_already: bool,
}

/// Asks, or where macOS asks only once and has had its no, has it forget that first or opens the settings.
fn begin(system: &dyn Permissions, what: Permission, standing: Standing) -> Open {
    let answers = system.answer(what).is_some();
    let mut open = Open { what, ticks: 0, was_away: false, in_settings: !answers, in_settings_already: false };
    let may_ask = match standing {
        Standing::NotAsked => true,
        _ => answers && system.reset(what) && system.answer(what) != Some(Answer::No),
    };
    if may_ask {
        system.ask(what, None);
    }
    // For using apps macOS often shows no question, so its settings open as well.
    if !may_ask || what == Permission::Control {
        system.open_settings(what);
        (open.in_settings, open.in_settings_already) = (true, true);
    }
    open
}

fn is_done(open: &Open, system: &dyn Permissions, all_wanted: bool, seen: Seen) -> bool {
    // Where the system says when a question is answered, only that counts: going on by time would open a second one.
    if !open.in_settings {
        return system.answer(open.what) != Some(Answer::NotAsked) && !system.is_looking(open.what);
    }
    let is_given = standing(system, open.what, all_wanted, false) == Standing::Allowed;
    is_given || !seen.question_is_open && (open.was_away && seen.has_keyboard || open.ticks >= LONGEST)
}

pub struct Run {
    rest: VecDeque<Permission>,
    open: Option<Open>,
    /// What has been asked for, or sent to the System Settings for.
    asked: Vec<Permission>,
    all_wanted: bool,
}

impl Run {
    /// `wanted` are those the user has not left out. They are asked for in the order of `EVERYTHING`.
    pub fn new(wanted: &[Permission], all_wanted: bool) -> Self {
        let rest = EVERYTHING.into_iter().filter(|what| wanted.contains(what)).collect();
        Self { rest, open: None, asked: vec![], all_wanted }
    }

    pub fn current(&self) -> Option<Permission> {
        self.open.as_ref().map(|open| open.what)
    }

    /// Whether the open one is waited for in the System Settings and not at a question.
    pub fn is_in_settings(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.in_settings)
    }

    pub fn is_over(&self) -> bool {
        self.open.is_none() && self.rest.is_empty()
    }

    pub fn asked(&self) -> &[Permission] {
        &self.asked
    }

    /// Looks whether the open one is done with and asks for the next. True if something changed. `noted` are those Helios
    /// has asked for before, now or at an earlier start.
    pub fn tick(&mut self, system: &dyn Permissions, noted: &[Permission], seen: Seen) -> bool {
        let mut changed = false;
        if let Some(open) = &mut self.open {
            open.ticks += 1;
            open.was_away |= seen.question_is_open || !seen.has_keyboard;
            // Nothing was shown at all, so the settings are the way.
            if open.what == Permission::Screen && !open.in_settings_already && !open.was_away && open.ticks == NOTHING_SHOWN {
                system.open_settings(open.what);
                open.in_settings_already = true;
            }
            if !is_done(open, system, self.all_wanted, seen) {
                return false;
            }
            self.open = None;
            changed = true;
        }
        while let Some(what) = self.rest.pop_front() {
            let standing = standing(system, what, self.all_wanted, noted.contains(&what));
            if standing != Standing::Allowed {
                self.open = Some(begin(system, what, standing));
                self.asked.push(what);
                return true;
            }
        }
        changed
    }

    /// "Go on without it". Not while a question of the system is open: the next one would lie on top of it.
    pub fn go_on(&mut self, system: &dyn Permissions, seen: Seen) {
        if !seen.question_is_open && self.current().is_some_and(|what| !system.is_looking(what)) {
            self.open = None;
        }
    }

    /// Nothing more is asked.
    pub fn stop(&mut self) {
        self.rest.clear();
        self.open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Permission::*;
    use helios_test::FakePermissions;

    const HERE: Seen = Seen { question_is_open: false, has_keyboard: true };
    const ASKS: Seen = Seen { question_is_open: true, has_keyboard: false };
    const AWAY: Seen = Seen { question_is_open: false, has_keyboard: false };

    fn asked(system: &FakePermissions) -> Vec<String> {
        system.log().into_iter().filter(|line| !line.starts_with("look ")).collect()
    }

    #[test]
    fn one_question_after_the_other_and_never_two() {
        let system = FakePermissions::default();
        let mut run = Run::new(&EVERYTHING, true);
        let mut order = vec![];
        while !run.is_over() {
            run.tick(&system, &[], HERE);
            let what = run.current().expect("one is open");
            order.push(what);
            let before = asked(&system);
            for _ in 0..3 {
                run.tick(&system, &[], ASKS);
            }
            assert_eq!((run.current(), asked(&system)), (Some(what), before), "nothing else while the question of {what:?} is open");
            system.reply(what, true);
            run.tick(&system, &[], HERE);
        }
        assert_eq!(order, EVERYTHING);
        let asks: Vec<_> = asked(&system).into_iter().filter(|line| line.starts_with("ask ")).collect();
        assert_eq!(asks, EVERYTHING.map(|what| format!("ask {what:?}")), "each of them once");
        assert_eq!(run.asked(), EVERYTHING);
    }

    #[test]
    fn a_no_in_the_middle_does_not_end_it() {
        let system = FakePermissions::default();
        let mut run = Run::new(&[Documents, Hearing, Speech], true);
        run.tick(&system, &[], HERE);
        system.reply(Documents, false);
        run.tick(&system, &[], HERE);
        assert_eq!(run.current(), Some(Hearing));
        system.reply(Hearing, false);
        run.tick(&system, &[], HERE);
        assert_eq!(run.current(), Some(Speech));
        assert_eq!(standing(&system, Hearing, true, true), Standing::NotAllowed);
        system.reply(Speech, true);
        run.tick(&system, &[], HERE);
        assert!(run.is_over() && standing(&system, Speech, true, true) == Standing::Allowed);
    }

    #[test]
    fn what_is_left_out_or_allowed_is_not_asked_and_a_stop_ends_it() {
        let system = FakePermissions::default();
        system.reply(Desktop, true);
        let mut run = Run::new(&[Desktop, Downloads, Camera], true);
        run.tick(&system, &[], HERE);
        assert_eq!(run.current(), Some(Downloads), "what is allowed needs no question, and Documents was left out");
        run.stop();
        system.reply(Downloads, true);
        run.tick(&system, &[], HERE);
        assert!(run.is_over());
        assert_eq!(asked(&system), ["ask Downloads"]);
    }

    /// A system may show nothing at all, and then somebody has to be able to go on.
    #[test]
    fn one_can_be_gone_on_without_only_while_no_question_is_open() {
        let system = FakePermissions::default();
        let mut run = Run::new(&[Hearing, Camera], true);
        run.tick(&system, &[], HERE);
        run.go_on(&system, ASKS);
        assert_eq!(run.current(), Some(Hearing), "the next question would lie on top");
        for _ in 0..1000 {
            run.tick(&system, &[], HERE);
        }
        assert_eq!(run.current(), Some(Hearing), "a question with an answer is never given up by itself");
        run.go_on(&system, HERE);
        run.tick(&system, &[], HERE);
        assert_eq!(run.current(), Some(Camera));
    }

    /// macOS does not say "no" to these two. Coming back to Helios is what does.
    #[test]
    fn apps_and_screen_go_on_when_the_user_comes_back() {
        let system = FakePermissions::default();
        let mut run = Run::new(&[Control, Screen], true);
        run.tick(&system, &[], HERE);
        assert_eq!(asked(&system), ["ask Control", "settings Control"], "macOS often shows no question for apps");
        run.tick(&system, &[Control], AWAY);
        for _ in 0..20 {
            run.tick(&system, &[Control], AWAY);
        }
        assert_eq!(run.current(), Some(Control), "in the System Settings");
        run.tick(&system, &[Control], HERE);
        run.tick(&system, &[Control], HERE);
        assert_eq!(run.current(), Some(Screen));
        run.tick(&system, &[Control], ASKS);
        assert_eq!(run.current(), Some(Screen));
        run.tick(&system, &[Control], HERE);
        assert!(run.is_over(), "after a no it goes on by itself");
        assert!(!asked(&system).contains(&"settings Screen".to_string()), "its question was shown");
    }

    #[test]
    fn where_nothing_is_shown_the_settings_are_opened() {
        let system = FakePermissions::default();
        let mut run = Run::new(&[Screen], true);
        for _ in 0..=NOTHING_SHOWN + 1 {
            run.tick(&system, &[], HERE);
        }
        assert_eq!(asked(&system), ["ask Screen", "settings Screen"]);
        system.reply(Screen, true);
        run.tick(&system, &[], HERE);
        assert!(run.is_over());
    }

    #[test]
    fn asking_again_asks_only_for_what_is_missing_and_forgets_a_no_first() {
        let system = FakePermissions::default();
        for (what, yes) in [(Desktop, true), (Documents, false), (Hearing, true), (Speech, false), (Camera, true)] {
            system.reply(what, yes);
        }
        system.reply(Downloads, true);
        system.set(|granted| granted.all = true);
        let mut run = Run::new(&EVERYTHING, true);
        run.tick(&system, &[Screen], HERE);
        assert_eq!(asked(&system), ["reset Documents", "ask Documents"]);
        system.reply(Documents, true);
        run.tick(&system, &[Screen], HERE);
        assert_eq!(asked(&system)[2..], ["reset Speech", "ask Speech"]);
        system.reply(Speech, true);
        run.tick(&system, &[Screen], HERE);
        assert_eq!(asked(&system)[4..], ["settings Screen"], "a no that only Helios knows of");
    }

    #[test]
    fn a_no_that_the_system_does_not_forget_leads_to_the_settings_and_nothing_comes_over_them() {
        let system = FakePermissions::default();
        system.reply(Documents, false);
        system.set(|granted| granted.keeps_after_reset = true);
        let mut run = Run::new(&[Documents, Camera], true);
        run.tick(&system, &[], HERE);
        assert_eq!(asked(&system), ["reset Documents", "settings Documents"]);
        run.tick(&system, &[], HERE);
        assert_eq!(run.current(), Some(Documents), "the next question does not come over the settings");
        run.tick(&system, &[], AWAY);
        run.tick(&system, &[], HERE);
        run.tick(&system, &[], HERE);
        assert_eq!(run.current(), Some(Camera));
    }

    /// A program that is running may not see that the system has forgotten. Then the settings are the only way.
    #[test]
    fn a_no_that_stays_leads_to_the_settings() {
        let system = FakePermissions::default();
        system.reply(Camera, false);
        system.set(|granted| granted.keeps_after_reset = true);
        let mut run = Run::new(&[Camera], true);
        run.tick(&system, &[], HERE);
        assert_eq!(asked(&system), ["reset Camera", "settings Camera"]);
    }
}
