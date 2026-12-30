//! Stand-ins for the operating system. Only tests use them.
#![forbid(unsafe_code)]
use helios_core::{ErrorCode, Problem, Result, settings::Keys};
use helios_platform::{Shortcut, Shortcuts};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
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
