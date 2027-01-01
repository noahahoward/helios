//! Taking hold at one place of the picture and letting go at another. Both ends are looked up and judged before anything is pressed, and looked up once
//! more before letting go. A title bar is the one place from which a drag only moves a window.
use super::{Hand, Outcome, Verdict, Work, is_at, is_the_same, point, refuses};
use crate::{
    eyes::is_same as is_same_frame,
    scene::{Scene, Spot, as_target},
};
use helios_actions::{Action, Role, Step, is_known_control};
use helios_core::{Epoch, ErrorCode, Point, Problem, Rect, Result, StopToken};
use helios_platform::{Element, State};
use std::{
    cell::Cell,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

/// So far apart the two ends are at least. Less is a click, which is judged otherwise.
const LEAST_WAY: f64 = 5.0;
/// So far down a window its title bar surely reaches.
const TITLE_BAR: f64 = 28.0;
const SAME_PLACE: f64 = 2.0;
/// So long an app may take to show what a drag has done, and a file to arrive.
const SHOWS_A_DRAG: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 1500 });
const ARRIVES: Duration = Duration::from_millis(if cfg!(test) { 900 } else { 3000 });

/// A thing that only holds others. Asked what lies there, a Mac does not name it.
fn is_box(element: &Element) -> bool {
    matches!(element.role, Role::Group | Role::Area | Role::List | Role::Table)
}
fn covers(element: &Element, at: Point) -> bool {
    element.visible.is_some_and(|part| part.contains(at))
}
fn lies_in_window(scene: &Scene, window: &Rect, at: Point) -> bool {
    window.contains(at) || scene.tree.elements.iter().any(|element| covers(element, at))
}

impl Hand {
    /// The same drag, with each end that lies in the row of a file moved to the name in it. None if nothing has to be moved. An end that lies under another
    /// window stays as it was given, so that it is refused.
    pub(super) fn by_names(&self, scene: &Scene, step: &Step) -> Option<Step> {
        let (Action::DragAt { from, to }, Some(view)) = (&step.action, &scene.view) else { return None };
        let on_name = |place: (u16, u16)| {
            let at = view.place(place.0, place.1);
            let app = &scene.tree.app;
            if self.around.owner_at(at) != Some(app.pid) || self.reader.window_at(app, at).is_none_or(|there| Some(there.mark) != scene.window) {
                return None;
            }
            let row = scene.tree.elements.iter().find(|one| covers(one, at) && scene.name_in_row(one).is_some())?;
            let name = scene.name_in_row(row)?.visible?;
            if name.contains(at) { None } else { view.thousandths(name.center()) }
        };
        let (taken, onto) = (on_name(*from), on_name(*to));
        if taken.is_none() && onto.is_none() {
            return None;
        }
        Some(Step { action: Action::DragAt { from: taken.unwrap_or(*from), to: onto.unwrap_or(*to) }, expect: step.expect.clone() })
    }

    pub(super) fn aim_drag(&self, scene: &mut Scene, from: (u16, u16), to: (u16, u16)) -> std::result::Result<(), String> {
        let view = scene.view.clone().ok_or("there is no picture to point at. Use drag with two things from the list.")?;
        if view.is_old() {
            return Err("the picture is too old. Look at it again.".into());
        }
        let (at, end) = (view.place(from.0, from.1), view.place(to.0, to.1));
        if (at.x - end.x).hypot(at.y - end.y) < LEAST_WAY {
            return Err("both ends are the same place. That would be a click.".into());
        }
        if !lies_in_window(scene, &view.window, at) {
            return Err("nothing of this window lies where it should be taken.".into());
        }
        let mut spot = self.spot(scene, at)?;
        if !spot.is_ours {
            return Err("nobody knows whose place it is where it should be taken.".into());
        }
        // As for a click: only a real control says itself what it is. A page may give a picture or a drawing any harmless name and draw on it what it
        // likes, so everything else is known by what is drawn there too, at both ends alike.
        let read_unless_control = |spot: &mut Spot| {
            if !spot.hit.as_ref().is_some_and(|hit| is_known_control(&as_target(hit))) {
                let read = view.words_at(spot.at);
                spot.was_read = read.is_some();
                (spot.drawn, spot.beside) = read.unwrap_or_default();
            }
        };
        scene.moves_window = self.is_title_bar(scene, at);
        if !scene.moves_window {
            if !lies_in_window(scene, &view.window, end) {
                return Err("the place it should go to is not in this window.".into());
            }
            let mut landing = self.landing(scene, end)?;
            let is_button = |hit: &Element| {
                matches!(
                    hit.role,
                    Role::Button | Role::Link | Role::Checkbox | Role::Radio | Role::Popup | Role::Tab | Role::MenuItem | Role::Disclosure | Role::Symbol
                )
            };
            if spot.hit.as_ref().zip(landing.hit.as_ref()).is_some_and(|(one, two)| is_button(one) && is_the_same(one, two) && is_at(one, two)) {
                return Err("both ends lie on one button. That would be a click.".into());
            }
            read_unless_control(&mut spot);
            read_unless_control(&mut landing);
            scene.landing = Some(landing);
        }
        scene.spot = Some(Spot { is_known: spot.is_known && !view.is_unlisted, ..spot });
        point::looks_the_same(scene, Instant::now())
    }

    /// What lies where something would be let go. Where the app names nothing, the smallest listed box around the place is meant, such as an empty list or
    /// column. Where it cannot be read, nobody knows.
    pub(super) fn landing(&self, scene: &Scene, at: Point) -> std::result::Result<Spot, String> {
        let spot = self.spot(scene, at)?;
        if !spot.is_ours {
            return Err("nobody knows whose place it is where it should go to.".into());
        }
        if spot.hit.is_some() || !matches!(self.reader.at_surely(&scene.tree.app, at), Ok(None)) {
            return Ok(spot);
        }
        let area = |element: &&Element| element.visible.map_or(f64::MAX, |part| part.width * part.height);
        let around = scene.tree.elements.iter().filter(|element| is_box(element) && covers(element, at));
        Ok(Spot { hit: around.min_by(|one, other| area(one).total_cmp(&area(other))).cloned(), is_known: false, ..spot })
    }

    /// Only a strip at the top of a window where nothing is but perhaps its name. In any doubt it is a drag like every other.
    pub(super) fn is_title_bar(&self, scene: &Scene, at: Point) -> bool {
        let Some(window) = &scene.tree.window else { return false };
        let frame = window.frame;
        let is_name = |element: &Element| {
            matches!(element.role, Role::Text | Role::Heading | Role::SeenText) && !element.in_page && element.file.is_none() && element.label == window.title
        };
        !scene.tree.menu_is_open
            && frame.contains(at)
            && at.y < frame.y + TITLE_BAR
            && scene.tree.elements.iter().filter(|element| covers(element, at)).all(is_name)
            && self.reader.at_surely(&scene.tree.app, at).is_ok_and(|hit| hit.is_none_or(|hit| is_name(&hit)))
    }

    /// Where the window can be taken by its title bar. None if no part of it is free.
    pub(crate) fn title_bar_of(&self, scene: &Scene) -> Option<Point> {
        let frame = scene.tree.window.as_ref()?.frame;
        let places = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8].map(|part| Point { x: frame.x + frame.width * part, y: frame.y + TITLE_BAR / 2.0 });
        places.into_iter().find(|at| self.is_title_bar(scene, *at) && self.around.owner_at(*at) == Some(scene.tree.app.pid))
    }

    /// Takes hold where `scene` was judged for it and lets go at `to`. Whatever stops it says which look that was.
    pub(super) fn drag_places(&self, work: &Work, scene: &Scene, to: (u16, u16), epoch: Epoch) -> Result<()> {
        let (spot, view) = scene.spot.as_ref().zip(scene.view.as_ref()).ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        let end = view.place(to.0, to.1);
        self.to_front(work, Some(spot.at))?;
        point::looks_the_same(scene, Instant::now()).map_err(|_| refuses("check: an end looks different"))?;
        let now = self.spot(scene, spot.at).map_err(|_| refuses("check: the place it is taken from cannot be looked up again"))?;
        if !point::is_same_hit(spot, &now) {
            return Err(refuses("check: something else lies where it is taken"));
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("HELIOS_KEEP_TURNS").is_some() {
            let hit = |spot: &Spot| spot.hit.as_ref().map(|hit| (hit.role, hit.label.clone(), hit.frame));
            eprintln!("DRAG from {:?} {:?} to {end:?} {:?}", spot.at, hit(spot), scene.landing.as_ref().and_then(hit));
        }
        let from = self.free(work, spot.at)?;
        // Why letting go was not allowed, which the fingers do not pass on.
        let why = Cell::new(None);
        let keeps = |looked: std::result::Result<(), &'static str>| {
            why.set(looked.err());
            looked.is_ok()
        };
        let told = |problem: Problem| why.get().map_or(problem, refuses);
        if scene.moves_window {
            // Never held: a title that is held can be picked up as the file it names. And if it was no title bar after all, the window stays where it is,
            // and everything goes back.
            let may_drop = || keeps(self.has_moved_window(work, scene, end).then_some(()).ok_or("check: the window has not moved with the pointer"));
            return self.fingers.drag(from, end, self.puts_back(), false, epoch, &may_drop).map_err(told);
        }
        // What was read at either end counts only as long as it still stands there.
        let mut read = [Some(spot), scene.landing.as_ref()].into_iter().flatten().filter(|spot| spot.was_read);
        if !read.all(|spot| view.still_says(spot.at, (&spot.drawn, &spot.beside), Instant::now())) {
            return Err(refuses("check: other words are drawn at an end"));
        }
        let holds = work.wants_hold.contains(&work.app.id);
        let end = self.free(work, end)?;
        let may_drop = || keeps(self.still_takes(work, scene, end));
        if !may_drop() {
            return Err(told(refuses("check: nobody knows where it goes")));
        }
        self.fingers.drag(from, end, self.puts_back(), holds, epoch, &may_drop).map_err(told)
    }

    /// Whether the window that was read now stands somewhere else, as large as before, under the pointer.
    fn has_moved_window(&self, work: &Work, scene: &Scene, at: Point) -> bool {
        let Some(old) = scene.tree.window.as_ref().map(|window| window.frame) else { return false };
        self.reader.window_at(&work.app, at).is_some_and(|there| {
            let now = there.window.frame;
            Some(there.mark) == scene.window
                && (now.width - old.width).abs() <= SAME_PLACE
                && (now.height - old.height).abs() <= SAME_PLACE
                && (now.x - old.x).hypot(now.y - old.y) > SAME_PLACE
        })
    }

    /// Whether what is let go at `at` still goes where it was judged to go: the same window of the same app, and the same thing there.
    fn still_takes(&self, work: &Work, scene: &Scene, at: Point) -> std::result::Result<(), &'static str> {
        let holds = |is_so: bool, otherwise: &'static str| is_so.then_some(()).ok_or(otherwise);
        let landing = scene.landing.as_ref().ok_or("check: nobody knows where it goes")?;
        let read = scene.tree.window.as_ref().map(|window| window.frame);
        let window = self.reader.window_at(&work.app, at);
        let is_same_window = window.zip(read).is_some_and(|(there, read)| Some(there.mark) == scene.window && is_same_frame(&there.window.frame, &read));
        holds(is_same_window, "check: the window is not the one that was read")?;
        holds(self.around.owner_at(at) == Some(work.app.pid), "check: another app owns the place it goes to")?;
        let found = self.reader.at_surely(&work.app, at);
        // Where nothing was, nothing may be now. Only a place nobody could read when it was judged may still say nothing.
        let Some(judged) = &landing.hit else {
            return holds(found.map_or(landing.is_unread, |found| found.is_none()), "check: something has come to the empty place it goes to");
        };
        let stands = |one: &Element| {
            holds(self.fresh(one).is_some_and(|now| is_the_same(one, &now) && is_at(one, &now)), "check: what it goes to no longer stands there")
        };
        // A thing of a page may follow the pointer and lie over the place. Then the place has to stand where it did.
        let carried = scene.spot.as_ref().and_then(|spot| spot.hit.as_ref()).filter(|one| one.in_page && one.file.is_none());
        if found.as_ref().is_ok_and(|found| found.as_ref().zip(carried).is_some_and(|(found, carried)| is_the_same(carried, found))) {
            return stands(judged);
        }
        if is_box(judged) {
            holds(found.is_ok_and(|found| found.is_none_or(|found| is_the_same(judged, &found))), "check: something else lies where it goes")?;
            stands(judged)
        } else {
            self.lands_in(work, judged, at)
        }
    }

    /// A drag counts only if something has moved: the window, the thing that was taken, something in the list, or the picture at both ends. That a thing is
    /// chosen now says nothing, because the press alone does that.
    pub(super) fn weigh_drag(&self, work: &mut Work, before: &Scene, outcome: &mut Outcome, stop: StopToken) -> Result<()> {
        let frame = |scene: &Scene| scene.tree.window.as_ref().map(|window| window.frame);
        if before.moves_window {
            let has_moved = frame(before).zip(frame(&outcome.scene)).is_some_and(|(old, now)| (now.x - old.x).hypot(now.y - old.y) > SAME_PLACE);
            (outcome.verdict, outcome.line) = if has_moved {
                (Verdict::Confirmed, "confirmed: the window has moved".into())
            } else {
                (Verdict::NoEffect, "nothing has moved: the window is where it was".into())
            };
            return Ok(());
        }
        let (Some(spot), Some(view)) = (&before.spot, &before.view) else { return Ok(()) };
        let taken = spot.hit.as_ref().filter(|hit| !is_box(hit));
        // Only what touches an end or lies between the two counts: a clock that runs elsewhere in the window says nothing.
        let end = before.landing.as_ref().map_or(spot.at, |landing| landing.at);
        let way = Rect::new(spot.at.x.min(end.x) - 2.0, spot.at.y.min(end.y) - 2.0, (spot.at.x - end.x).abs() + 4.0, (spot.at.y - end.y).abs() + 4.0);
        let shape = |scene: &Scene| {
            let line = |element: &Element| {
                let counts = |state: &&State| !matches!(state, State::Focused) && !(taken.is_some() && matches!(state, State::Selected));
                let states: Vec<_> = element.states.iter().filter(counts).collect();
                format!("{:?} {:?} {:?} {:?} {states:?}", element.role, element.label, element.value, element.frame)
            };
            scene.tree.elements.iter().filter(|element| element.frame.overlap(&way).is_some()).map(line).collect::<Vec<_>>()
        };
        let has_left = || taken.and_then(|taken| Some((taken, self.fresh(taken)?))).is_some_and(|(old, now)| !is_at(old, &now));
        // Some apps show a good while later what has become of it.
        let (was, until) = (shape(before), Instant::now() + SHOWS_A_DRAG);
        while !has_left() && shape(&outcome.scene) == was && Instant::now() < until {
            self.signal.check(stop)?;
            thread::sleep(Duration::from_millis(50));
            if let Ok(now) = self.read(&work.app) {
                outcome.scene = now;
            }
        }
        let is_pictured = || view.shows_another(spot.at) && before.landing.as_ref().is_some_and(|landing| view.shows_another(landing.at));
        if has_left() || was != shape(&outcome.scene) {
            if outcome.verdict == Verdict::NoEffect {
                (outcome.verdict, outcome.line) = (Verdict::Unexpected, "something has moved. Look at it: is this what you wanted?".into());
            }
        } else if is_pictured() {
            (outcome.verdict, outcome.line) =
                (Verdict::Unexpected, "the list shows no change, but the picture has changed at both ends. Look at it: is this what you wanted?".into());
        } else {
            work.wants_hold.insert(work.app.id.clone());
            (outcome.verdict, outcome.line) = (Verdict::NoEffect, "nothing has moved. Do not say that it is done".into());
        }
        Ok(())
    }

    /// Whether all of these files are there, given a moment for it. None at all is no.
    pub(super) fn have_arrived(&self, files: &[PathBuf], stop: StopToken) -> Result<bool> {
        let until = Instant::now() + ARRIVES;
        loop {
            self.signal.check(stop)?;
            if files.is_empty() || files.iter().all(|file| file.exists()) {
                return Ok(!files.is_empty());
            }
            if Instant::now() >= until {
                return Ok(false);
            }
            thread::sleep(Duration::from_millis(30));
        }
    }
}
