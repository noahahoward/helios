//! Stand-ins for the operating system. Only tests use them.
#![forbid(unsafe_code)]
use helios_core::{ErrorCode, Problem, Result, settings::Keys};
use helios_platform::{Allowed, AppId, Permission, Permissions, Shortcut, Shortcuts};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{Arc, Mutex},
};

type Pressed = Arc<dyn Fn(bool) + Send + Sync>;

/// The system's list of shortcuts. Like the real one it gives a key only once.
#[derive(Clone, Default)]
pub struct FakeShortcuts {
    active: Rc<RefCell<HashMap<Shortcut, (Keys, Pressed)>>>,
    /// Keys that belong to other apps.
    pub taken: Rc<RefCell<HashSet<Keys>>>,
    /// Another app takes every key the moment Helios gives it back.
    pub grabs: Rc<RefCell<bool>>,
}

impl FakeShortcuts {
    pub fn has(&self, keys: Keys) -> bool {
        self.active.borrow().values().any(|(mine, _)| *mine == keys)
    }

    pub fn press(&self, keys: Keys) {
        let found: Vec<_> = self.active.borrow().values().filter(|(mine, _)| *mine == keys).map(|(_, pressed)| pressed.clone()).collect();
        for pressed in found {
            pressed(true);
            pressed(false);
        }
    }
}

impl Shortcuts for FakeShortcuts {
    fn take(&mut self, which: Shortcut, keys: Keys, pressed: Pressed) -> Result<()> {
        if self.taken.borrow().contains(&keys) || self.has(keys) {
            return Err(Problem::about(ErrorCode::ShortcutTaken, self.label(keys)));
        }
        self.active.borrow_mut().insert(which, (keys, pressed));
        Ok(())
    }

    fn give(&mut self, which: Shortcut) {
        let given = self.active.borrow_mut().remove(&which);
        if let Some((keys, _)) = given
            && *self.grabs.borrow()
        {
            self.taken.borrow_mut().insert(keys);
        }
    }

    fn label(&self, keys: Keys) -> String {
        format!("key {}", keys.code)
    }
}

#[derive(Default)]
pub struct Granted {
    pub all: bool,
    pub screen: bool,
    pub apps: Vec<String>,
    log: Vec<String>,
}

/// What the user has allowed in the system's settings, and what Helios asked for.
#[derive(Clone, Default)]
pub struct FakePermissions(Arc<Mutex<Granted>>);

impl FakePermissions {
    pub fn set(&self, change: impl FnOnce(&mut Granted)) {
        change(&mut self.0.lock().unwrap());
    }
    pub fn allow(&self, app: &str) {
        self.set(|granted| granted.apps.push(app.into()));
    }
    pub fn log(&self) -> Vec<String> {
        self.0.lock().unwrap().log.clone()
    }
}

impl Permissions for FakePermissions {
    fn state(&self, what: Permission) -> Allowed {
        let granted = self.0.lock().unwrap();
        match what {
            Permission::Control if granted.all => Allowed::All,
            Permission::Control if !granted.apps.is_empty() => Allowed::Some,
            Permission::Screen if granted.screen => Allowed::All,
            _ => Allowed::No,
        }
    }
    fn may_control(&self, app: &AppId) -> bool {
        let granted = self.0.lock().unwrap();
        granted.all || granted.apps.contains(&app.0)
    }
    fn ask(&self, what: Permission, app: Option<&AppId>) {
        let app = app.map(|app| format!(" {}", app.0)).unwrap_or_default();
        self.set(|granted| granted.log.push(format!("ask {what:?}{app}")));
    }
    fn open_settings(&self, what: Permission) {
        self.set(|granted| granted.log.push(format!("settings {what:?}")));
    }
}
