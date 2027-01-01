//! Puts back what was typed over, into the very field and only if it still holds exactly what Helios has written.
use super::*;
use crate::typed_over;

/// What came of it.
pub(crate) enum Back {
    Done,
    /// The user has said no on the card.
    Declined,
    /// It holds something else by now.
    Changed,
    /// Nobody can tell which field it was, or what it holds.
    Gone,
    /// The window does not say that it is the same page, document or conversation.
    Elsewhere,
    Failed,
}

impl Seat<'_> {
    pub(crate) fn take_back(&mut self, old: &typed_over::Step, stop: StopToken) -> Result<Back> {
        self.look(&|_| (), stop)?;
        let Some((scene, _, epoch)) = self.now.take() else { return Ok(Back::Gone) };
        if !old.is_window(&scene) {
            return Ok(Back::Gone);
        }
        if !old.is_place(&scene) {
            return Ok(Back::Elsewhere);
        }
        let mut fits = (0..scene.tree.elements.len()).filter(|place| old.is_field(&scene.tree.elements[*place]));
        let (Some(place), None) = (fits.next(), fits.next()) else { return Ok(Back::Gone) };
        let field = scene.tree.elements[place].clone();
        if !field.is_sure {
            return Ok(Back::Elsewhere);
        }
        let hand = &self.screen.hand;
        match hand.reader.whole_text(&field) {
            None => return Ok(Back::Gone),
            Some(holds) if !old.is_untouched(&holds) => return Ok(Back::Changed),
            Some(_) => {}
        }
        let action = Action::Type { on: scene.id_at(place), text: old.before().into(), replace: true };
        // By the hand and not by `act`, which may add the return key, and saves what it does.
        self.work.restores = Some(old.clone());
        let outcome = hand.act(&mut self.work, scene, &Step { action, expect: String::new() }, epoch, stop);
        self.work.restores = None;
        let verdict = match outcome {
            Ok(outcome) => Some(outcome.verdict),
            Err(problem) if problem.code == ErrorCode::Stopped => {
                hand.signal.check(stop)?;
                None
            }
            Err(problem) => return Err(problem),
        };
        // What stands in the field says what has happened, and nothing else does.
        let end = Instant::now() + SHOWS;
        loop {
            match hand.reader.whole_text(&field) {
                Some(holds) if holds == old.before() => return Ok(Back::Done),
                Some(holds) if Instant::now() >= end && !old.is_untouched(&holds) => return Ok(Back::Changed),
                _ if Instant::now() >= end => break,
                _ => {}
            }
            hand.signal.check(stop)?;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(if verdict == Some(Verdict::Declined) { Back::Declined } else { Back::Failed })
    }
}

const SHOWS: std::time::Duration = std::time::Duration::from_millis(500);
