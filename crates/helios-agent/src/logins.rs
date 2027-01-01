//! Logins that the password manager of the user fills in, by its own shortcut. Off until the user switches it on. No model knows of it, asks for it or sees
//! what is filled in: Helios asks the user itself when a sign-in is there, and after a yes it presses one key combination, once.
use crate::{
    act::Hand,
    approval::{FILLS, Fact, Request},
    needs_user,
    scene::Scene,
};
use helios_actions::{Assessment, Category, Combo, Group, Level};
use helios_core::id::TaskId;
use helios_platform::{App, Apps, Vault};
use std::sync::Arc;

/// A password manager that fills in a login when a shortcut is pressed, whatever app is in front.
struct Manager {
    name: &'static str,
    app: &'static str,
    /// As long as the user has not changed it there.
    keys: &'static str,
}
const MANAGERS: [Manager; 1] = [Manager { name: "1Password", app: "com.1password.1password", keys: "cmd+backslash" }];

fn manager(apps: &dyn Apps) -> Option<&'static Manager> {
    let running = apps.running();
    MANAGERS.iter().find(|manager| running.iter().any(|app| app.id.0 == manager.app))
}

/// What the user has set about it. Asked each time, so that a change counts at once.
#[derive(Clone)]
pub struct Logins {
    is_on: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The shortcut the user has named. Empty: the usual one of the manager.
    named: Arc<dyn Fn() -> String + Send + Sync>,
}
impl Default for Logins {
    fn default() -> Self {
        Self::new(|| false, String::new)
    }
}

/// A login that could be filled in.
pub(crate) struct Login {
    manager: &'static str,
    keys: Combo,
}

impl Logins {
    pub fn new(is_on: impl Fn() -> bool + Send + Sync + 'static, named: impl Fn() -> String + Send + Sync + 'static) -> Self {
        Self { is_on: Arc::new(is_on), named: Arc::new(named) }
    }

    /// Whether this can be the shortcut of a manager, as somebody writes it: `cmd+shift+p`.
    pub fn is_shortcut(words: &str) -> bool {
        Combo::parse(words).is_some_and(|keys| !keys.is_bare())
    }

    /// The shortcut the user has named, if it is one. A single letter is none: pressed at a wrong moment it would only be typed.
    fn keys(named: &str, manager: &Manager) -> Option<Combo> {
        Combo::parse(named).filter(|keys| !keys.is_bare()).or_else(|| Combo::parse(manager.keys))
    }

    /// Whether these are the keys by which a manager that runs fills in a login, also while this is switched off: the manager takes them anyway.
    pub fn keeps(&self, apps: &dyn Apps, keys: &Combo) -> bool {
        // A bare key is never one, and asking which apps run takes a moment.
        !keys.is_bare() && manager(apps).is_some_and(|manager| Self::keys(&(self.named)(), manager).as_ref() == Some(keys))
    }

    /// What could be filled in here. None: switched off, no manager runs, or this is no sign-in with a password the user has already.
    pub(crate) fn here(&self, apps: &dyn Apps, scene: &Scene) -> Option<Login> {
        let is_open = !is_browser(&scene.tree.app) || host(scene).is_some();
        if !(self.is_on)() || !is_open || !needs_user::has_a_login(&scene.tree.elements) {
            return None;
        }
        let manager = manager(apps)?;
        Some(Login { manager: manager.name, keys: Self::keys(&(self.named)(), manager)? })
    }
}

fn is_browser(app: &App) -> bool {
    Group::of(&app.id.0) == Some(Group::Browser)
}

/// The site, from the address. Only one that nobody can listen in to.
fn host(scene: &Scene) -> Option<String> {
    let rest = scene.page_in_front().strip_prefix("https://")?;
    rest.split(['/', '?', '#']).next().filter(|host| !host.is_empty() && !host.contains(['@', ':'])).map(String::from)
}

impl Login {
    pub fn request(&self, task: &TaskId, scene: &Scene) -> Request {
        let app = &scene.tree.app;
        let fact = |name, value: &str| Fact { name, value: value.into() };
        Request {
            task: task.clone(),
            // Also with full autonomy, and by hand, but for a voice that is certainly the user's.
            assessment: Assessment {
                level: Level::Ask,
                category: Category::Credential,
                rule: "a login from the password manager",
                always_asks: true,
                takes_a_hand: true,
            },
            app: app.id.clone(),
            app_name: app.name.clone(),
            in_web_page: is_browser(app),
            host: host(scene),
            facts: vec![fact(FILLS, self.manager), fact("After that", "It may sign in by itself")],
            typed: None,
        }
    }

    /// Presses the shortcut, if everything is as it was when the user was asked. `is_same` says whether this is the same sign-in. Nothing else is done:
    /// whether it has worked shows only when the sign-in is gone.
    pub fn fill(&self, hand: &Hand, app: &App, is_same: impl Fn(&Scene) -> bool) -> bool {
        // The card was in front.
        if hand.apps.activate(app).is_err() {
            return false;
        }
        let epoch = hand.arbiter.epoch();
        let is_there = || hand.apps.front().is_some_and(|front| front.pid == app.pid) && matches!(hand.vault(app), Vault::No | Vault::NoPicture);
        let Ok(scene) = hand.read(app) else { return false };
        // Switched off meanwhile, another manager or another shortcut: then the yes was for something else.
        let is_as_agreed = hand.logins.here(&*hand.apps, &scene).is_some_and(|now| now.manager == self.manager && now.keys == self.keys);
        is_as_agreed && is_same(&scene) && is_there() && hand.fingers.press_kept(&self.keys, epoch).is_ok()
    }
}
