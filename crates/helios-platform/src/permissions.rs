//! Nothing of Helios may lie beside a question of the system, so whoever draws has to hear before one is asked for.
use crate::{Allowed, Answer, AppId, Permission, Permissions};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// How long after a request no mark comes up. It only bridges the gap until the window of the question is on the screen.
/// From then on `Surroundings::system_asks` sees it, however long it stays, so nothing here waits for the answer.
pub const QUIET: Duration = Duration::from_secs(5);

/// The permissions of a system, telling before it is made to ask anything. It is wrapped around them where they are made.
pub struct Announced {
    system: Arc<dyn Permissions>,
    quiet: Duration,
    heard: Mutex<Heard>,
}

#[derive(Default)]
struct Heard {
    asked: Option<Instant>,
    tell: Option<Box<dyn Fn() + Send + Sync>>,
}

impl Announced {
    pub fn new(system: Arc<dyn Permissions>, quiet: Duration) -> Self {
        Self { system, quiet, heard: Mutex::default() }
    }
    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

impl Permissions for Announced {
    fn state(&self, what: Permission) -> Allowed {
        self.system.state(what)
    }
    fn may_control(&self, app: &AppId) -> bool {
        self.system.may_control(app)
    }
    fn ask(&self, what: Permission, app: Option<&AppId>) {
        self.about_to_ask();
        self.system.ask(what, app);
    }
    fn open_settings(&self, what: Permission) {
        self.system.open_settings(what);
    }
    fn folder_of(&self, path: &std::path::Path) -> Option<Permission> {
        self.system.folder_of(path)
    }
    fn answer(&self, what: Permission) -> Option<Answer> {
        self.system.answer(what)
    }
    fn look_into(&self, what: Permission) {
        self.system.look_into(what);
    }
    fn is_looking(&self, what: Permission) -> bool {
        self.system.is_looking(what)
    }
    fn reset(&self, what: Permission) -> bool {
        self.system.reset(what)
    }
    fn about_to_ask(&self) {
        let mut heard = self.heard();
        heard.asked = Some(Instant::now());
        if let Some(tell) = &heard.tell {
            tell();
        }
    }
    fn has_just_asked(&self) -> bool {
        self.heard().asked.is_some_and(|asked| asked.elapsed() < self.quiet)
    }
    fn on_asking(&self, tell: Box<dyn Fn() + Send + Sync>) {
        self.heard().tell = Some(tell);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    };

    /// Writes down whether the one who draws had heard when the question was asked.
    struct System(Arc<AtomicBool>, Mutex<Vec<bool>>);
    impl Permissions for System {
        fn state(&self, _: Permission) -> Allowed {
            Allowed::No
        }
        fn may_control(&self, _: &AppId) -> bool {
            false
        }
        fn ask(&self, _: Permission, _: Option<&AppId>) {
            self.1.lock().unwrap().push(self.0.load(SeqCst));
        }
        fn open_settings(&self, _: Permission) {}
    }

    #[test]
    fn it_is_told_before_the_system_is_asked_and_counts_as_just_asked_for_a_moment() {
        let heard = Arc::new(AtomicBool::new(false));
        let system = Arc::new(System(heard.clone(), Mutex::default()));
        let permissions = Announced::new(system.clone(), Duration::from_millis(50));
        assert!(!permissions.has_just_asked());
        permissions.on_asking(Box::new(move || heard.store(true, SeqCst)));
        permissions.ask(Permission::Screen, None);
        assert_eq!(*system.1.lock().unwrap(), [true]);
        assert!(permissions.has_just_asked());
        std::thread::sleep(Duration::from_millis(80));
        assert!(!permissions.has_just_asked());
    }
}
