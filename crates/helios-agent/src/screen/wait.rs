//! What a seat does around a wait for the user: it takes its hands off, and afterwards looks anew.
use super::*;
use crate::needs_user;

/// While this is there, whatever the user does with mouse and keyboard is no taking over.
pub(crate) struct HandsOff<'a>(Option<&'a Arc<Takeover>>);
impl Drop for HandsOff<'_> {
    fn drop(&mut self) {
        if let Some(takeover) = self.0 {
            takeover.start();
        }
    }
}

impl<'a> Seat<'a> {
    /// What the window it has just looked at needs the user for.
    pub(crate) fn needs_user(&self) -> Option<needs_user::Need> {
        needs_user::needed(&self.scene()?.tree.elements)
    }

    pub(crate) fn hands_off(&self) -> HandsOff<'a> {
        if let Some(takeover) = &self.screen.takeover {
            takeover.stop();
        }
        if let Some(cursor) = &self.screen.hand.cursor {
            cursor.show(helios_platform::Cursor::Hidden);
        }
        // A seat that only watches never looked out for that.
        HandsOff(self.screen.takeover.as_ref().filter(|_| !self.is_watching))
    }

    /// The user has done their part. What was seen and what has failed before says nothing now.
    pub(crate) fn waited(&mut self) {
        (self.now, self.last, self.last_wrong, self.pressed, self.failures) = (None, None, None, None, 0);
        self.tried.clear();
        self.in_vain.clear();
    }
}
