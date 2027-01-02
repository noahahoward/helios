//! Clicks on a place in the picture. The model has seen something there and does not know what it is. So first the app is asked
//! what lies there, and the rules judge that. If the app does not know either, the user is asked, and the place has to look as
//! it did in the picture the model has seen.
use super::{Hand, Outcome, Verdict, Work, is_at, is_the_same, refuses, stands_as_before};
use crate::{
    eyes::{View, is_same as is_same_frame},
    scene::{Scene, Spot, as_target},
};
use helios_actions::{Action, Group, Role, is_known_control};
use helios_core::{Epoch, ErrorCode, Point, Problem, Result};
use helios_platform::Element;
use std::time::Instant;

const LOOK_AGAIN: &str = "Look at it again.";

/// Whether nothing has changed that could make the same place mean something else: the window, whether it asks something, the
/// button that return presses, and whether a menu is open. In the title of a page a clock may run, or messages be counted: "playing 0:47",
/// "(3) Inbox". Those do not count as long as it is the same window of a browser with the same address, and nothing asks there.
pub(super) fn is_same_screen(one: &Scene, other: &Scene) -> bool {
    let is_dialog = |scene: &Scene| scene.tree.window.as_ref().is_some_and(|window| window.is_dialog);
    let is_same_page = Group::of(&one.tree.app.id.0) == Some(Group::Browser)
        && one.window.is_some()
        && one.window == other.window
        && !one.whereabouts().1.is_empty()
        && one.whereabouts().1 == other.whereabouts().1
        && !is_dialog(one)
        && !is_dialog(other);
    let called = |title: &str| if is_same_page { without_clock(title) } else { title.to_string() };
    let facts = |scene: &Scene| scene.tree.window.as_ref().map(|window| (called(&window.title), window.is_dialog));
    facts(one) == facts(other) && one.tree.default_button == other.tree.default_button && one.tree.menu_is_open == other.tree.menu_is_open
}

/// A title without what changes in it by itself: a clock such as "0:47" or "1:02:33", and a number in brackets at its beginning. Every other number
/// may say what this is about, such as an amount.
pub(crate) fn without_clock(title: &str) -> String {
    let counted = title.strip_prefix('(').and_then(|rest| rest.split_once(')'));
    let title = counted
        .filter(|(count, _)| (1..=5).contains(&count.len()) && count.bytes().all(|sign| sign.is_ascii_digit() || sign == b'+'))
        .map_or(title, |(_, rest)| rest);
    let is_clock = |word: &str| {
        let parts: Vec<_> = word.split(':').collect();
        let is_number = |part: &&str| !part.is_empty() && part.len() <= 2 && part.bytes().all(|sign| sign.is_ascii_digit());
        (2..=3).contains(&parts.len()) && parts.iter().all(is_number) && parts[1..].iter().all(|part| part.len() == 2)
    };
    title.split(' ').filter(|word| !is_clock(word)).collect::<Vec<_>>().join(" ").trim().to_string()
}

/// Whether the same lies under the place as before. Two unknown things are the same here; whether they look the same is
/// another question, see `looks_the_same`.
pub(super) fn is_same_spot(before: &Scene, now: &Scene) -> bool {
    let is_same_end = match (&before.landing, &now.landing) {
        (Some(before), Some(now)) => is_same_hit(before, now),
        (None, None) => true,
        _ => false,
    };
    before.spot.as_ref().zip(now.spot.as_ref()).is_some_and(|(before, now)| is_same_hit(before, now)) && is_same_end && before.moves_window == now.moves_window
}
pub(super) fn is_same_hit(before: &Spot, now: &Spot) -> bool {
    before.at == now.at
        && before.is_ours == now.is_ours
        && before.is_unread == now.is_unread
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
        let (x, y) = match action {
            Action::ClickAt { x, y } => (x, y),
            Action::DragAt { from, to } => return self.aim_drag(scene, *from, *to),
            _ => return Ok(()),
        };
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
        let spot = self.spot(scene, at)?;
        // Games draw their buttons, and so do some apps, or they give them names that only programmers know. What stands there is read on this computer, from the
        // picture the model has seen.
        let is_app = Group::of(&scene.tree.app.id.0) != Some(Group::Browser);
        let says_nothing = |hit: &Element| !is_known_control(&as_target(hit)) || is_app && !crate::screen::is_for_people(&hit.label);
        let is_drawn = match &spot.hit {
            Some(hit) if hit.in_page => !spot.is_known && !is_known_control(&as_target(hit)),
            Some(hit) => is_app && says_nothing(hit),
            None => is_app && spot.is_ours && !spot.is_unread,
        };
        let read = is_drawn.then(|| view.words_at(at)).flatten();
        let was_read = read.is_some();
        let (drawn, beside) = read.unwrap_or_default();
        scene.spot = Some(Spot { is_known: spot.is_known && !view.is_unlisted, drawn, beside, was_read, ..spot });
        looks_the_same(scene, Instant::now())
    }

    /// The same place in the window as it is now.
    pub(super) fn aim_again(&self, before: &Scene, now: &mut Scene) -> std::result::Result<(), String> {
        let (Some(spot), Some(view)) = (&before.spot, &before.view) else { return Ok(()) };
        if !now.tree.window.as_ref().is_some_and(|window| view.is_at(&window.frame)) {
            return Err(format!("the window has moved. {LOOK_AGAIN}"));
        }
        if now.window != before.window {
            return Err(format!("another window lies there. {LOOK_AGAIN}"));
        }
        if !is_same_screen(before, now) {
            return Err(format!("the screen changed. {LOOK_AGAIN}"));
        }
        // What is in the list only now, the model has never seen there.
        let found = self.spot(now, spot.at)?;
        // What was read there only counts as long as all of it looks as it did, also what stands beside the button.
        if spot.was_read && !view.still_says(spot.at, (&spot.drawn, &spot.beside), Instant::now()) {
            return Err(format!("what is there looks different now. {LOOK_AGAIN}"));
        }
        now.spot =
            Some(Spot { is_known: found.is_known && spot.is_known, drawn: spot.drawn.clone(), beside: spot.beside.clone(), was_read: spot.was_read, ..found });
        now.view = Some(view.clone());
        if let Some(landing) = &before.landing {
            let found = self.landing(now, landing.at)?;
            if landing.was_read && !view.still_says(landing.at, (&landing.drawn, &landing.beside), Instant::now()) {
                return Err(format!("what is there looks different now. {LOOK_AGAIN}"));
            }
            let (is_known, drawn, beside) = (found.is_known && landing.is_known, landing.drawn.clone(), landing.beside.clone());
            now.landing = Some(Spot { is_known, drawn, beside, was_read: landing.was_read, ..found });
        }
        now.moves_window = before.moves_window && self.is_title_bar(now, spot.at);
        if now.moves_window != before.moves_window {
            return Err(format!("the screen changed. {LOOK_AGAIN}"));
        }
        looks_the_same(now, Instant::now())
    }

    /// If it cannot be found out what lies there, nobody knows it. That is no harmless answer: see `Facts::target`. The rules judge
    /// the window that was read, so nothing in another one may be hit.
    pub(super) fn spot(&self, scene: &Scene, at: Point) -> std::result::Result<Spot, String> {
        let app = &scene.tree.app;
        let found = self.reader.at_surely(app, at);
        let is_unread = found.is_err();
        let hit = found.ok().flatten();
        let is_same = |element: &Element, hit: &Element| is_the_same(element, hit) && is_at(element, hit) && stands_as_before(element, hit);
        let listed = hit.as_ref().is_some_and(|hit| scene.tree.elements.iter().any(|element| is_same(element, hit)));
        // An open menu lies above all windows and belongs to none.
        let is_in_menu = listed && scene.tree.menu_is_open && hit.as_ref().is_some_and(|hit| hit.role == Role::MenuItem);
        let is_ours = match (self.reader.window_at(app, at), scene.window, &scene.tree.window) {
            _ if is_in_menu => true,
            (Some(there), Some(mark), Some(read)) if there.mark == mark => {
                if there.is_unsure {
                    return Err(format!("it cannot be found out whether this window asks something. {LOOK_AGAIN}"));
                }
                if there.window.is_dialog != read.is_dialog {
                    return Err(format!("the screen changed. {LOOK_AGAIN}"));
                }
                if !is_same_frame(&there.window.frame, &read.frame) {
                    return Err(format!("the window has moved. {LOOK_AGAIN}"));
                }
                true
            }
            // The name and the place say nothing: two letters without a name may lie one over the other.
            (Some(_), ..) => return Err(format!("another window lies there. {LOOK_AGAIN}")),
            (None, ..) => false,
        };
        let hit = hit.filter(|_| is_ours);
        let is_known = listed && hit.as_ref().is_some_and(|hit| is_known_control(&as_target(hit)));
        Ok(Spot { at, hit, is_known, is_ours, drawn: None, beside: vec![], was_read: false, is_unread })
    }

    /// The slow comparison comes first, because it waits for the newest frame. Whose window lies there, what is in it and whose app it
    /// is are asked after it, and then the newest frame that has come meanwhile is looked at once more, without waiting. Between
    /// this and the click some milliseconds remain in which something may still come up. No system offers a click that is bound to
    /// what lies there, so this cannot be closed.
    pub(super) fn click_spot(&self, work: &Work, scene: &Scene, epoch: Epoch) -> Result<()> {
        let spot = scene.spot.as_ref().ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        self.to_front(work, Some(spot.at))?;
        let start = Instant::now();
        let looks_different = |_| refuses("check: what is clicked looks different");
        looks_the_same(scene, start).map_err(looks_different)?;
        let now = self.spot(scene, spot.at).map_err(|_| refuses("check: the place cannot be looked up again"))?;
        if !is_same_hit(spot, &now) {
            return Err(refuses("check: something else lies where it is clicked"));
        }
        let at = self.free(work, spot.at)?;
        looks_the_same(scene, start).map_err(looks_different)?;
        self.fingers.click(at, false, 1, self.puts_back(), epoch)
    }
}

/// A known control is the same whatever is drawn behind it. Everything else has to look as it did in the picture the model has
/// seen: the page may have been scrolled meanwhile, and the same place may be another button. Asked again on every step of the
/// way, the last time right before the click. The frame is from `since` or later.
pub(super) fn looks_the_same(scene: &Scene, since: Instant) -> std::result::Result<(), String> {
    let Some(view) = &scene.view else { return Ok(()) };
    let mut ends = [&scene.spot, &scene.landing].into_iter().flatten();
    if ends.all(|spot| spot.is_known || view.still_shows(spot.at, since)) { Ok(()) } else { Err(format!("what is there looks different now. {LOOK_AGAIN}")) }
}

/// The list may know nothing about what was clicked. If only the picture has changed, that is something, but no proof: a film
/// changes all the time.
pub(crate) fn weigh(outcome: &mut Outcome, view: &View, at: Point) {
    if outcome.verdict == Verdict::NoEffect && view.has_changed(at) {
        outcome.verdict = Verdict::Unexpected;
        outcome.line = "the list shows no change, but the picture has changed. Look at it: is this what you wanted?".into();
    }
}
