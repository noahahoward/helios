//! Whether anybody is there: the screen is not locked, the computer is awake, no other user is at it. The system crates
//! report what they hear; this decides what it means.
use crate::Arbiter;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Away {
    ScreenLocked,
    Asleep,
    OtherUser,
}

/// Helios stays held after unlocking until somebody presses Continue: another person may sit there now.
pub struct Session {
    causes: HashSet<Away>,
    arbiter: Arbiter,
}

impl Session {
    pub fn new(arbiter: Arbiter) -> Self {
        Self { causes: HashSet::new(), arbiter }
    }

    pub fn is_locked(&self) -> bool {
        !self.causes.is_empty()
    }

    pub fn changed(&mut self, cause: Away, active: bool) {
        let before = self.is_locked();
        if active {
            self.causes.insert(cause)
        } else {
            self.causes.remove(&cause)
        };
        if before || self.is_locked() {
            self.arbiter.session(self.is_locked());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Hold;

    #[test]
    fn lock_holds() {
        let arbiter = Arbiter::default();
        let mut session = Session::new(arbiter.clone());
        session.changed(Away::ScreenLocked, true);
        assert!(arbiter.current() == Some(Hold::Locked) && session.is_locked());
        session.changed(Away::ScreenLocked, false);
        assert!(arbiter.current() == Some(Hold::Locked) && !session.is_locked());
        arbiter.release(Hold::Locked);
        assert_eq!(arbiter.current(), None);
    }

    /// The computer wakes up with its screen still locked.
    #[test]
    fn waking_is_not_unlocking() {
        let arbiter = Arbiter::default();
        let mut session = Session::new(arbiter.clone());
        session.changed(Away::ScreenLocked, true);
        session.changed(Away::Asleep, true);
        session.changed(Away::Asleep, false);
        arbiter.release(Hold::Locked);
        assert!(session.is_locked() && arbiter.current() == Some(Hold::Locked));
        session.changed(Away::ScreenLocked, false);
        assert!(!session.is_locked());
    }
}
