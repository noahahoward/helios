//! Clicks on a place in the picture. The model has seen something there and does not know what it is. So first the app is asked
//! what lies there, and the rules judge that. If the app does not know either, the user is asked, and the place has to look as
//! it did in the picture the model has seen.
use super::{Hand, Outcome, Verdict, Work, is_at, is_the_same, stands_as_before};
use crate::{
    eyes::View,
    scene::{Scene, Spot},
};
use helios_actions::Action;
use helios_core::{Epoch, ErrorCode, Point, Problem, Result};

const LOOK_AGAIN: &str = "Look at it again.";

/// Whether nothing has changed that could make the same place mean something else: the window, whether it asks something, the
/// button that return presses, and whether a menu is open.
pub(super) fn is_same_screen(one: &Scene, other: &Scene) -> bool {
    let facts = |scene: &Scene| scene.tree.window.as_ref().map(|window| (window.title.clone(), window.is_dialog));
    facts(one) == facts(other) && one.tree.default_button == other.tree.default_button && one.tree.menu_is_open == other.tree.menu_is_open
}

/// Whether the same lies under the place as before. Two unknown things are the same here; whether they look the same is
/// another question, see `looks_the_same`.
pub(super) fn is_same_spot(before: &Scene, now: &Scene) -> bool {
    let (Some(before), Some(now)) = (&before.spot, &now.spot) else { return false };
    before.at == now.at
        && match (&before.hit, &now.hit) {
            (Some(one), Some(other)) => is_the_same(one, other) && is_at(one, other) && stands_as_before(one, other),
            (None, None) => true,
            _ => false,
        }
}

impl Hand {
    /// Finds out what lies at the place the model has chosen, and puts it into `scene`, which is what the model saw. Does nothing
    /// for every other action. The problem is for the model.
    pub(super) fn aim(&self, scene: &mut Scene, action: &Action) -> std::result::Result<(), String> {
        let Action::ClickAt { x, y } = action else { return Ok(()) };
        let view = scene.view.clone().ok_or("there is no picture to point at. Choose from the list.")?;
        if view.is_old() {
            return Err(format!("the picture is too old. {LOOK_AGAIN}"));
        }
        let at = view.place(*x, *y);
        // Beside the window the picture is empty: there lies something else, or a menu that hangs out of it.
        let is_inside = view.window.contains(at) || scene.tree.elements.iter().any(|element| element.visible.is_some_and(|visible| visible.contains(at)));
        if !is_inside {
            return Err("nothing of this window lies there.".into());
        }
        scene.spot = Some(self.spot(scene, at));
        self.looks_the_same(scene)
    }

    /// The same place in the window as it is now.
    pub(super) fn aim_again(&self, before: &Scene, now: &mut Scene) -> std::result::Result<(), String> {
        let (Some(spot), Some(view)) = (&before.spot, &before.view) else { return Ok(()) };
        if !now.tree.window.as_ref().is_some_and(|window| view.is_at(&window.frame)) {
            return Err(format!("the window has moved. {LOOK_AGAIN}"));
        }
        if !is_same_screen(before, now) {
            return Err(format!("the screen changed. {LOOK_AGAIN}"));
        }
        now.view = Some(view.clone());
        now.spot = Some(self.spot(now, spot.at));
        Ok(())
    }

    /// If it cannot be found out what lies there, nobody knows it. That is no harmless answer: see `Facts::target`.
    fn spot(&self, scene: &Scene, at: Point) -> Spot {
        Spot { at, hit: self.reader.at(&scene.tree.app, at).ok().flatten() }
    }

    /// A control that was in the list the model has seen, at the same place, is known. Everything else has to look as it did then:
    /// the page may have been scrolled meanwhile, and the same place may be another button.
    pub(super) fn looks_the_same(&self, scene: &Scene) -> std::result::Result<(), String> {
        let (Some(spot), Some(view)) = (&scene.spot, &scene.view) else { return Ok(()) };
        let is_listed = spot
            .hit
            .as_ref()
            .is_some_and(|hit| scene.tree.elements.iter().any(|element| is_the_same(element, hit) && is_at(element, hit) && stands_as_before(element, hit)));
        if is_listed || view.still_shows(spot.at) { Ok(()) } else { Err(format!("what is there looks different now. {LOOK_AGAIN}")) }
    }

    pub(super) fn click_spot(&self, work: &Work, scene: &Scene, epoch: Epoch) -> Result<()> {
        let at = scene.spot.as_ref().ok_or_else(|| Problem::new(ErrorCode::TargetGone))?.at;
        self.fingers.click(self.free(work, at)?, false, 1, self.puts_back(), epoch)
    }
}

/// The list may know nothing about what was clicked. If only the picture has changed, that is something, but no proof: a film
/// changes all the time.
pub(crate) fn weigh(outcome: &mut Outcome, view: &View, at: Point) {
    if outcome.verdict == Verdict::NoEffect && view.has_changed(at) {
        outcome.verdict = Verdict::Unexpected;
        outcome.line = "the list shows no change, but the picture has changed. Look at it: is this what you wanted?".into();
    }
}
