//! What the system allows Helios to do, as the user sees it, and the apps to choose from. Before acting, ask the system itself.
use helios_platform::{Allowed, AppId, Permission, Permissions};
use std::sync::Arc;

/// Seconds to wait for the user after asking.
const PATIENCE: u32 = 120;
/// Seconds for which a question of the system counts as open if nothing shows that it was answered, as after a no. Long,
/// because the system does not say when its question goes.
const UNANSWERED: u32 = 600;
const KNOWN_APPS: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownApp {
    pub id: AppId,
    pub name: String,
    pub is_allowed: bool,
}

enum Awaited {
    App(AppId),
    /// The system asks two questions here, and the first yes is not the end.
    Voice,
    Anything,
}

/// A question the system was made to ask.
enum Question {
    /// For a permission, and what it was before.
    Setting(Permission, Allowed),
    App(AppId),
}

pub struct Access {
    system: Arc<dyn Permissions>,
    pub control: Allowed,
    pub screen: Allowed,
    /// Microphone and dictation, and one of the two is not enough. Only the microphone if Helios writes down speech itself.
    pub voice: Allowed,
    pub camera: Allowed,
    writes_itself: bool,
    apps: Vec<KnownApp>,
    waits: Option<(Awaited, u32)>,
    /// Questions of the system that may be open, each with the seconds it is still believed to be.
    open: Vec<(Question, u32)>,
    asked: Vec<Permission>,
}

impl Access {
    /// `always` are apps to offer from the start: the one that shows files runs everywhere, and most tasks need it.
    pub fn new(system: Arc<dyn Permissions>, always: Option<(AppId, String)>) -> Self {
        let (control, screen, voice, camera) = (Allowed::No, Allowed::No, Allowed::No, Allowed::No);
        let mut access = Self { system, control, screen, voice, camera, writes_itself: false, apps: vec![], waits: None, open: vec![], asked: vec![] };
        if let Some((id, name)) = always {
            access.remember(id, name);
        }
        access.refresh();
        access
    }

    /// What the system says right now.
    pub fn state(&self, what: Permission) -> Allowed {
        self.system.state(what)
    }

    /// The last one used first.
    pub fn apps(&self) -> &[KnownApp] {
        &self.apps
    }

    /// The user worked with this app, or chose it.
    pub fn remember(&mut self, id: AppId, name: String) {
        self.apps.retain(|app| app.id != id);
        let is_allowed = self.system.may_control(&id);
        self.apps.insert(0, KnownApp { id, name, is_allowed });
        self.apps.truncate(KNOWN_APPS);
    }

    /// Looks without ever asking the user anything. True if something changed.
    pub fn refresh(&mut self) -> bool {
        let now = [Permission::Control, Permission::Screen, self.voice_permission(), Permission::Camera].map(|what| self.system.state(what));
        let mut changed = now != [self.control, self.screen, self.voice, self.camera];
        [self.control, self.screen, self.voice, self.camera] = now;
        for app in &mut self.apps {
            let is_allowed = self.system.may_control(&app.id);
            changed |= is_allowed != app.is_allowed;
            app.is_allowed = is_allowed;
        }
        changed
    }

    /// What voice needs, which the model of better listening changes.
    pub fn voice_permission(&self) -> Permission {
        if self.writes_itself { Permission::Hearing } else { Permission::Microphone }
    }

    /// True if something changed.
    pub fn set_writes_itself(&mut self, writes_itself: bool) -> bool {
        let is_new = std::mem::replace(&mut self.writes_itself, writes_itself) != writes_itself;
        self.refresh() || is_new
    }

    /// The button of a permission. The first time the system may ask with a dialog of its own. For using apps macOS often shows
    /// none, so its settings open as well.
    pub fn ask(&mut self, what: Permission) {
        let first = !self.asked.contains(&what);
        if first {
            self.asked.push(what);
            self.open.push((Question::Setting(what, self.system.state(what)), UNANSWERED));
            self.system.ask(what, None);
        }
        if !first || what == Permission::Control {
            self.system.open_settings(what);
        }
        let is_voice = matches!(what, Permission::Microphone | Permission::Hearing);
        self.waits = Some((if is_voice { Awaited::Voice } else { Awaited::Anything }, PATIENCE));
    }

    /// Help is for those who have tried.
    pub fn was_asked(&self, what: Permission) -> bool {
        self.asked.contains(&what)
    }

    pub fn open_settings(&self, what: Permission) {
        self.system.open_settings(what);
    }

    /// Asks for one app, unless it is allowed already.
    pub fn allow(&mut self, id: &AppId) {
        if !self.system.may_control(id) {
            self.open.push((Question::App(id.clone()), UNANSWERED));
            self.system.ask(Permission::Control, Some(id));
            self.system.open_settings(Permission::Control);
            self.waits = Some((Awaited::App(id.clone()), PATIENCE));
        }
        self.refresh();
    }

    pub fn waits_for(&self, id: &AppId) -> bool {
        self.waits.as_ref().is_some_and(|(what, _)| matches!(what, Awaited::App(app) if app == id))
    }

    /// Whether a question of the system may still be on the screen. Longer than the waiting for one answer: a later request
    /// does not take an earlier question away.
    pub fn may_be_asking(&self) -> bool {
        !self.open.is_empty()
    }

    pub fn is_waiting(&self) -> bool {
        self.waits.is_some()
    }

    /// Once a second while waiting. True if something changed.
    pub fn tick(&mut self) -> bool {
        let system = &self.system;
        self.open.retain_mut(|(question, left)| {
            *left -= 1;
            let is_answered = match question {
                Question::App(id) => system.may_control(id),
                // For using apps any change is the answer. Elsewhere only the whole: voice is two questions in a row.
                Question::Setting(what, before) => {
                    let now = system.state(*what);
                    now == Allowed::All || *what == Permission::Control && now != *before
                }
            };
            *left > 0 && !is_answered
        });
        let Some((what, left)) = self.waits.take() else { return false };
        let changed = self.refresh();
        let arrived = match &what {
            Awaited::App(id) => self.system.may_control(id),
            Awaited::Voice => self.voice == Allowed::All,
            Awaited::Anything => changed,
        };
        if !arrived && left > 1 {
            self.waits = Some((what, left - 1));
        }
        changed || self.waits.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_test::FakePermissions;

    fn id(name: &str) -> AppId {
        AppId(name.into())
    }
    fn access(system: &FakePermissions) -> Access {
        Access::new(Arc::new(system.clone()), Some((id("finder"), "Finder".into())))
    }

    #[test]
    fn some_apps_are_not_all() {
        let system = FakePermissions::default();
        let mut access = access(&system);
        assert_eq!(access.control, Allowed::No);
        system.allow("finder");
        assert!(access.refresh() && access.control == Allowed::Some && access.apps()[0].is_allowed);
        assert!(!access.refresh(), "nothing new");
        system.set(|s| s.all = true);
        assert!(access.refresh() && access.control == Allowed::All);
        assert_eq!(system.log(), Vec::<String>::new(), "looking must not ask");
    }

    /// Looking at the permissions shows no dialog, and every look asks the system anew.
    #[test]
    fn looking_never_asks_and_no_answer_is_kept() {
        let system = FakePermissions::default();
        let mut access = access(&system);
        for given in [true, false, true] {
            system.set(|s| (s.screen, s.microphone, s.dictation, s.all) = (given, given, given, given));
            access.refresh();
            let wanted = if given { Allowed::All } else { Allowed::No };
            assert_eq!((access.screen, access.voice, access.control), (wanted, wanted, wanted));
            access.remember(id("mail"), "Mail".into());
            assert!(access.apps().iter().all(|app| app.name == "Finder" || app.is_allowed == given));
        }
        access.set_writes_itself(true);
        access.tick();
        assert_eq!(system.log(), Vec::<String>::new());
    }

    #[test]
    fn knows_which_apps_are_allowed() {
        let system = FakePermissions::default();
        system.allow("mail");
        let mut access = access(&system);
        for (app, name) in [("safari", "Safari"), ("mail", "Mail"), ("safari", "Safari")] {
            access.remember(id(app), name.into());
        }
        let seen = |access: &Access| access.apps().iter().map(|a| (a.name.clone(), a.is_allowed)).collect::<Vec<_>>();
        assert_eq!(seen(&access), [("Safari".into(), false), ("Mail".into(), true), ("Finder".into(), false)], "the last one used first, each once");
        system.set(|s| s.apps = vec!["safari".into()]);
        access.refresh();
        assert_eq!(seen(&access), [("Safari".into(), true), ("Mail".into(), false), ("Finder".into(), false)], "given and taken back in the settings");
        for number in 0..30 {
            access.remember(id(&number.to_string()), String::new());
        }
        assert_eq!(access.apps().len(), 10);
    }

    #[test]
    fn asks_for_an_app_once_and_waits() {
        let system = FakePermissions::default();
        let mut access = access(&system);
        access.remember(id("mail"), "Mail".into());
        access.allow(&id("mail"));
        assert!(access.waits_for(&id("mail")) && !access.waits_for(&id("finder")));
        assert!(!access.tick() && !access.tick());
        system.allow("mail");
        assert!(access.tick() && !access.is_waiting() && access.apps()[0].is_allowed);
        assert_eq!(system.log(), ["ask Control mail", "settings Control"], "not every second");
        access.allow(&id("mail"));
        assert!(system.log().len() == 2 && !access.is_waiting(), "it is allowed already");
    }

    #[test]
    fn gives_up_waiting() {
        let system = FakePermissions::default();
        let mut access = access(&system);
        access.allow(&id("finder"));
        let seconds = (1..1000).find(|_| access.tick());
        assert_eq!((seconds, access.is_waiting()), (Some(120), false));
    }

    /// Trying again must lead somewhere, even though macOS shows its dialog only once, or never.
    #[test]
    fn there_is_always_a_way_to_the_settings() {
        let system = FakePermissions::default();
        let mut access = access(&system);
        access.ask(Permission::Screen);
        access.ask(Permission::Screen);
        access.ask(Permission::Control);
        assert_eq!(system.log(), ["ask Screen", "settings Screen", "ask Control", "settings Control"]);
        system.allow("anything the user chose there");
        assert!(access.tick() && access.control == Allowed::Some && !access.is_waiting());
    }
}
