//! The three shortcuts as the user sees them. Tries a key before it is stored, and knows which one does not work.
use helios_core::{
    ErrorCode, Problem, Result, Settings,
    settings::{Key, Keys},
};
use helios_platform::{Shortcut, Shortcuts};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const COMMAND: u8 = 1;
const ALT: u8 = 4;
const CONTROL: u8 = 8;
/// Escape, Space and P on this system's keyboards.
pub const ESCAPE: u16 = CODES[0];
const CODES: [u16; 3] = if cfg!(windows) { [0x1B, 0x20, 0x50] } else { [53, 49, 35] };

pub const SUMMON: Key<Keys> = Key { name: "shortcut.summon", fallback: || Keys { code: CODES[1], modifiers: CONTROL } };
pub const PAUSE: Key<Keys> = Key { name: "shortcut.pause", fallback: || Keys { code: CODES[2], modifiers: CONTROL | ALT } };
pub const STOP: Key<Keys> = Key { name: "shortcut.stop", fallback: || Keys { code: CODES[0], modifiers: 0 } };

fn setting(which: Shortcut) -> &'static Key<Keys> {
    match which {
        Shortcut::Summon => &SUMMON,
        Shortcut::Pause => &PAUSE,
        Shortcut::Stop => &STOP,
    }
}

/// A shortcut works in every app, so a plain letter would swallow it everywhere. Escape alone is fine for stop, because
/// Helios only takes it while it acts.
pub fn is_allowed(which: Shortcut, keys: Keys) -> bool {
    keys.modifiers & (COMMAND | ALT | CONTROL) != 0 || (which == Shortcut::Stop && keys.code == CODES[0])
}

/// Which key, and whether it went down or came up.
type Pressed = Arc<dyn Fn(Shortcut, bool) + Send + Sync>;

pub struct ShortcutKeys {
    system: Box<dyn Shortcuts>,
    settings: Settings,
    /// Runs on whatever thread the system uses.
    pressed: Pressed,
    keys: BTreeMap<u8, Keys>,
    /// Without a working key, because another app was faster.
    problems: BTreeMap<u8, Problem>,
    /// What the system has really given us right now.
    registered: BTreeSet<u8>,
    /// The last change holds only until Helios quits, because the file could not be written.
    pub is_unsaved: bool,
}

impl ShortcutKeys {
    pub fn new(system: Box<dyn Shortcuts>, settings: Settings, pressed: impl Fn(Shortcut, bool) + Send + Sync + 'static) -> Self {
        let keys = Shortcut::ALL.iter().map(|which| (*which as u8, settings.get(setting(*which)))).collect();
        Self { system, settings, pressed: Arc::new(pressed), keys, problems: BTreeMap::new(), registered: BTreeSet::new(), is_unsaved: false }
    }

    pub fn keys(&self, which: Shortcut) -> Keys {
        self.keys[&(which as u8)]
    }

    pub fn label(&self, which: Shortcut) -> String {
        self.system.label(self.keys(which))
    }

    pub fn problem(&self, which: Shortcut) -> Option<&Problem> {
        self.problems.get(&(which as u8))
    }

    /// The one to tell first. Without a stop key Helios does not work at all.
    pub fn worst(&self) -> Option<&Problem> {
        self.problems.values().next_back()
    }

    pub fn start(&mut self) {
        for which in Shortcut::ALL {
            match self.take(which, self.keys(which)) {
                Ok(()) => self.problems.remove(&(which as u8)),
                Err(problem) => self.problems.insert(which as u8, problem),
            };
        }
        self.disarm_stop();
    }

    /// If another app has the new key, the one from before stays, in use and in the settings. Should that one be lost in the
    /// same moment, `problem` says so. During a task use `Model::change_key`, which then ends the task.
    pub fn change(&mut self, which: Shortcut, new: Keys) -> Result<()> {
        let old = self.keys(which);
        let was_registered = self.is_registered(which);
        if new != old || !was_registered {
            self.give(which);
            if let Err(problem) = self.take(which, new) {
                if was_registered && let Err(lost) = self.take(which, old) {
                    self.problems.insert(which as u8, lost);
                }
                return Err(problem);
            }
            if which == Shortcut::Stop && !was_registered {
                self.give(which); // only tried
            }
        }
        self.problems.remove(&(which as u8));
        self.keys.insert(which as u8, new);
        self.is_unsaved = self.settings.set(setting(which), &new).is_err();
        Ok(())
    }

    /// While a new shortcut is recorded, the present ones do nothing, so that they can be pressed as well.
    pub fn rest(&mut self) {
        self.give(Shortcut::Summon);
        self.give(Shortcut::Pause);
    }

    pub fn wake(&mut self) {
        for which in [Shortcut::Summon, Shortcut::Pause] {
            if !self.is_registered(which) {
                match self.take(which, self.keys(which)) {
                    Ok(()) => self.problems.remove(&(which as u8)),
                    Err(problem) => self.problems.insert(which as u8, problem),
                };
            }
        }
    }

    /// Whether Helios itself uses these keys for something else.
    pub fn is_own(&self, which: Shortcut, keys: Keys) -> bool {
        Shortcut::ALL.iter().any(|other| *other != which && self.keys(*other) == keys)
    }

    /// From now on the stop key belongs to Helios, in whatever app it is pressed. If this is Ok, it really does.
    pub fn arm_stop(&mut self) -> Result<()> {
        if !self.holds_stop() {
            self.take(Shortcut::Stop, self.keys(Shortcut::Stop))?;
            self.problems.remove(&(Shortcut::Stop as u8));
        }
        Ok(())
    }

    pub fn disarm_stop(&mut self) {
        self.give(Shortcut::Stop);
    }

    pub fn holds_stop(&self) -> bool {
        self.is_registered(Shortcut::Stop)
    }

    fn is_registered(&self, which: Shortcut) -> bool {
        self.registered.contains(&(which as u8))
    }

    fn give(&mut self, which: Shortcut) {
        self.system.give(which);
        self.registered.remove(&(which as u8));
    }

    fn take(&mut self, which: Shortcut, keys: Keys) -> Result<()> {
        if self.is_own(which, keys) {
            return Err(Problem::about(ErrorCode::ShortcutTaken, self.system.label(keys)));
        }
        let pressed = self.pressed.clone();
        let tell = move |down| pressed(which, down);
        self.system.take(which, keys, Arc::new(tell))?;
        self.registered.insert(which as u8);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_test::FakeShortcuts;
    use std::sync::Mutex;

    const FREE: Keys = Keys { code: 1, modifiers: ALT };
    const TAKEN: Keys = Keys { code: 2, modifiers: ALT };

    fn settings() -> Settings {
        Settings::open(&std::env::temp_dir().join(helios_core::id::TaskId::new().0))
    }
    fn stop() -> Keys {
        (STOP.fallback)()
    }
    fn center(system: &FakeShortcuts, settings: &Settings) -> ShortcutKeys {
        ShortcutKeys::new(Box::new(system.clone()), settings.clone(), |_, _| {})
    }

    #[test]
    fn refuses_bare_letters() {
        let (bare, shifted) = (Keys { code: 7, modifiers: 0 }, Keys { code: 7, modifiers: 2 });
        for which in Shortcut::ALL {
            assert!(!is_allowed(which, bare) && !is_allowed(which, shifted) && is_allowed(which, FREE));
        }
        assert!(is_allowed(Shortcut::Stop, stop()) && !is_allowed(Shortcut::Summon, stop()));
    }

    #[test]
    fn defaults_are_these() {
        use crate::shelf::{ANYWAY, DICTATION, MAIN, NO_SUGGESTION, THINKING};
        let settings = settings();
        let [escape, space, p] = CODES;
        let keys = [(&SUMMON, space, CONTROL), (&PAUSE, p, CONTROL | ALT), (&STOP, escape, 0)];
        for (key, code, modifiers) in keys {
            assert_eq!(settings.get(key), Keys { code, modifiers }, "{}", key.name);
        }
        for key in [&MAIN, &ANYWAY, &THINKING, &DICTATION] {
            assert_eq!(settings.get(key), "", "{}", key.name);
        }
        assert!(!settings.get(&NO_SUGGESTION));
    }

    /// Escape belongs to the app in front, except while Helios acts.
    #[test]
    fn arm_and_disarm() {
        let (system, seen) = (FakeShortcuts::default(), Arc::new(Mutex::new(vec![])));
        let heard = seen.clone();
        let mut keys = ShortcutKeys::new(Box::new(system.clone()), settings(), move |which, down| heard.lock().unwrap().push((which, down)));
        keys.start();
        assert!(!system.has(stop()) && system.has(keys.keys(Shortcut::Summon)));
        keys.arm_stop().unwrap();
        keys.arm_stop().unwrap();
        system.press(stop());
        keys.disarm_stop();
        system.press(stop());
        assert_eq!(*seen.lock().unwrap(), [(Shortcut::Stop, true), (Shortcut::Stop, false)]);
    }

    /// Without a stop key Helios must not work. So arming may only succeed if there really is one.
    #[test]
    fn a_stop_key_that_was_refused_is_tried_again() {
        let system = FakeShortcuts::default();
        system.taken.borrow_mut().insert(stop());
        let mut keys = center(&system, &settings());
        keys.start();
        assert!(keys.problem(Shortcut::Stop).is_some() && keys.arm_stop().is_err());
        system.taken.borrow_mut().clear(); // the other app has quit
        keys.arm_stop().unwrap();
        assert!(system.has(stop()));
    }

    /// The key was refused at the start and worked later. Then choosing a bad one must still leave the working one.
    #[test]
    fn an_old_problem_does_not_cost_the_stop_key() {
        let system = FakeShortcuts::default();
        system.taken.borrow_mut().insert(stop());
        let mut keys = center(&system, &settings());
        keys.start();
        system.taken.borrow_mut().remove(&stop());
        keys.arm_stop().unwrap();
        assert!(keys.problem(Shortcut::Stop).is_none(), "it works now");
        system.taken.borrow_mut().insert(TAKEN);
        assert!(keys.change(Shortcut::Stop, TAKEN).is_err());
        assert!(system.has(stop()) && keys.holds_stop());
    }

    /// Worst case: the new key is refused, and another app takes the old one in the same moment. Helios must know it.
    #[test]
    fn a_lost_stop_key_is_known() {
        let system = FakeShortcuts::default();
        system.taken.borrow_mut().insert(TAKEN);
        let mut keys = center(&system, &settings());
        keys.start();
        keys.arm_stop().unwrap();
        *system.grabs.borrow_mut() = true;
        assert!(keys.change(Shortcut::Stop, TAKEN).is_err());
        assert!(!system.has(stop()) && !keys.holds_stop() && keys.problem(Shortcut::Stop).is_some() && keys.arm_stop().is_err());
    }

    /// A key that another app has must not be stored: at the next start Helios would be without one.
    #[test]
    fn a_key_is_stored_only_if_it_works() {
        let (system, settings) = (FakeShortcuts::default(), settings());
        system.taken.borrow_mut().insert(TAKEN);
        for armed in [false, true] {
            let mut keys = center(&system, &settings);
            keys.start();
            if armed {
                keys.arm_stop().unwrap();
            }
            for which in Shortcut::ALL {
                let before = keys.keys(which);
                assert!(keys.change(which, TAKEN).is_err());
                assert!(keys.keys(which) == before && settings.get(setting(which)) == before);
                assert_eq!(system.has(before), which != Shortcut::Stop || armed, "{which:?}, armed: {armed}");
            }
            assert!(keys.worst().is_none(), "the keys from before still work");
            keys.disarm_stop();
            keys.give(Shortcut::Summon);
            keys.give(Shortcut::Pause);
        }
        let mut keys = center(&system, &settings);
        keys.start();
        keys.change(Shortcut::Summon, FREE).unwrap();
        keys.change(Shortcut::Summon, FREE).unwrap(); // choosing the same again works
        assert!(system.has(FREE) && settings.get(&SUMMON) == FREE);
        assert!(keys.change(Shortcut::Pause, FREE).is_err(), "Helios itself uses it already");
        assert!(keys.change(Shortcut::Pause, stop()).is_err(), "also the stop key, although nobody holds it right now");
    }

    #[test]
    fn a_key_that_is_taken_at_the_start_is_a_problem_until_there_is_another() {
        let (system, settings) = (FakeShortcuts::default(), settings());
        system.taken.borrow_mut().extend([(SUMMON.fallback)(), stop()]);
        let mut keys = center(&system, &settings);
        keys.start();
        assert_eq!(keys.worst(), keys.problem(Shortcut::Stop), "without a stop key Helios does not work at all, so that comes first");
        keys.change(Shortcut::Stop, FREE).unwrap();
        assert!(keys.worst().is_some() && keys.worst() == keys.problem(Shortcut::Summon));
    }
}
