//! A click in a picture of the whole screen may land outside the window of the task. Helios finds out whose place it is, and
//! the rules for that app and that control judge it. A window of another app, or another window, goes the usual way once it is
//! the one that is read. The Dock, the menu bar and Control Center have their own way here, because nothing there is brought to
//! the front.
use super::{Answer, COMES_UP, Hand, HasDoubts, LOOKS, Outcome, Verdict, Work, closed, declined, is_the_same, never, point, refused};
use crate::{
    eyes::View,
    scene::{Scene, Spot},
};
use helios_actions::{Action, Assessment, Category, Group, Level, Role, Step};
use helios_core::{Epoch, ErrorCode, Point, Problem, Result, StopToken};
use helios_platform::{Action as Native, App, Cursor, Element, Tree, WindowRef};
use std::{
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// Where an action happens.
pub(super) enum Where {
    /// In the window of the task, in the usual way.
    Here(Box<Scene>),
    /// Somewhere else, and it is over.
    Done(Box<Outcome>),
}

/// The ids an action names.
pub(super) fn named(action: &Action) -> Vec<&str> {
    match action {
        Action::Click(on) | Action::DoubleClick(on) | Action::RightClick(on) | Action::Hover(on) | Action::Look(on) => vec![on],
        Action::Type { on, .. } | Action::Scroll { on, .. } => vec![on],
        Action::Drag { from, to } => vec![from, to],
        _ => vec![],
    }
}

/// A control, or a place, outside of any window that is read.
struct There {
    app: App,
    at: Point,
    hit: Option<Element>,
    window: WindowRef,
    /// The picture it was chosen in. None if it was chosen from a list.
    view: Option<Arc<View>>,
}

impl Hand {
    pub(super) fn elsewhere(&self, work: &mut Work, scene: Scene, step: &Step, (epoch, stop): (Epoch, StopToken), has_doubts: &HasDoubts) -> Result<Where> {
        let here = |scene| Ok(Where::Here(Box::new(scene)));
        let done = |outcome| Ok(Where::Done(Box::new(outcome)));
        if let Some((id, app, hit)) = named(&step.action).iter().find_map(|id| scene.other(id).map(|(app, hit)| (*id, app.clone(), hit.clone()))) {
            if !matches!(&step.action, Action::Click(on) | Action::RightClick(on) if on == id) {
                return done(refused(scene, "what is in the Dock and the menu bar can only be clicked."));
            }
            return done(self.press_listed(work, scene, app, hit, step, (epoch, stop), has_doubts)?);
        }
        let screen = || scene.view.clone().filter(|view| view.is_screen);
        if let Action::DragAt { from, to } = step.action {
            let Some(view) = screen().filter(|view| !view.is_old()) else { return here(scene) };
            let (at, end) = (view.place(from.0, from.1), view.place(to.0, to.1));
            let owner = |at: Point| self.around.owner_at(at).and_then(|pid| self.apps.running().into_iter().find(|app| app.pid == pid));
            let Some(taken) = owner(at) else { return done(refused(scene, "it cannot be found out what lies there.")) };
            if Group::of(&taken.id.0) == Some(Group::System) {
                return done(self.drag_there(work, scene, view, from, to, step, epoch, stop)?);
            }
            // Both ends have to lie in the window that was read. Where the end of a window that is moved lies makes no difference.
            let is_read = |at: Point| self.reader.window_at(&work.app, at).is_some_and(|there| Some(there.mark) == scene.window);
            if taken.pid == work.app.pid && is_read(at) {
                return here(scene);
            }
            let why = if owner(end).is_some_and(|other| other.pid == taken.pid) {
                "that is another window. Bring it to the front with open_app first, and look at it."
            } else {
                "both ends have to lie in one window. What lies in another one, in the Dock or in the menu bar cannot be dragged there."
            };
            return done(refused(scene, why));
        }
        let Action::ClickAt { x, y } = step.action else { return here(scene) };
        // An old one is refused further on.
        let Some(view) = screen().filter(|view| !view.is_old()) else { return here(scene) };
        let at = view.place(x, y);
        let owner = self.around.owner_at(at).and_then(|pid| self.apps.running().into_iter().find(|app| app.pid == pid));
        // It may be a question of the system.
        let Some(owner) = owner else { return done(refused(scene, "it cannot be found out what lies there.")) };
        if self.is_out_of_reach(&owner) || self.vault(&owner) != helios_platform::Vault::No {
            return done(refused(scene, "what lies there is not for Helios to see or touch. Ask the user to do it."));
        }
        let is_bar = Group::of(&owner.id.0) == Some(Group::System);
        let window = if is_bar { None } else { self.reader.window_at(&owner, at) };
        if owner.pid == work.app.pid {
            let is_in_menu = scene.tree.menu_is_open && scene.tree.elements.iter().any(|element| element.visible.is_some_and(|part| part.contains(at)));
            match &window {
                _ if is_in_menu => return here(scene),
                Some(there) if Some(there.mark) == scene.window => return here(scene),
                Some(_) => return done(self.bring_forward(work, scene, owner, at, epoch, stop)?),
                None => {}
            }
        } else if let Some(there) = &window {
            self.wake(&owner, stop)?;
            let mut theirs = self.read(&owner)?;
            if theirs.is_closed {
                return done(closed(scene));
            }
            if theirs.window != Some(there.mark) {
                theirs.view = Some(view);
                return done(self.bring_forward(work, theirs, owner, at, epoch, stop)?);
            }
            let frame = theirs.tree.window.as_ref().map(|window| window.frame).unwrap_or_default();
            theirs.view = Some(Arc::new(view.of_window(frame)));
            let home = std::mem::replace(&mut work.app, owner);
            let outcome = self.act_once(work, theirs, step, (epoch, stop), has_doubts);
            if !matches!(&outcome, Ok(outcome) if matches!(outcome.verdict, Verdict::Confirmed | Verdict::Unexpected | Verdict::NoEffect)) {
                work.app = home;
            }
            return done(outcome?);
        }
        // No window: the Dock, the menu bar, a menu, the desktop.
        let hit = self.reader.at_surely(&owner, at).ok().flatten();
        // Outside the system's own apps, only what stands in a menu is known without its window.
        let hit = hit.filter(|hit| is_bar || matches!(hit.role, Role::MenuItem | Role::Popup | Role::Symbol));
        if let Some(opens) = hit.as_ref().and_then(|hit| self.opens_from_dock(&owner, hit)) {
            return match opens {
                Ok(action) => done(self.act_once(work, scene, &Step { action, expect: step.expect.clone() }, (epoch, stop), has_doubts)?),
                Err(why) => done(refused(scene, why)),
            };
        }
        let window = self.window_of(&owner, at);
        done(self.press_there(work, scene, There { app: owner, at, hit, window, view: Some(view) }, step, (epoch, stop), has_doubts)?)
    }

    /// A control the model has chosen from the list of the Dock and the menu bar.
    #[allow(clippy::too_many_arguments)]
    fn press_listed(
        &self,
        work: &mut Work,
        scene: Scene,
        app: App,
        hit: Element,
        step: &Step,
        (epoch, stop): (Epoch, StopToken),
        has_doubts: &HasDoubts,
    ) -> Result<Outcome> {
        if let Some(opens) = self.opens_from_dock(&app, &hit) {
            return match opens {
                Ok(action) => self.act_once(work, scene, &Step { action, expect: step.expect.clone() }, (epoch, stop), has_doubts),
                Err(why) => Ok(refused(scene, why)),
            };
        }
        // Before the user is asked: a yes must not be for something that cannot be done.
        let wanted: &[Native] = if matches!(step.action, Action::RightClick(_)) { &[Native::ShowMenu] } else { &[Native::Press, Native::Pick] };
        if hit.role == Role::Slider || !wanted.iter().any(|native| hit.actions.contains(native)) {
            return Ok(refused(scene, "it cannot be pressed from the list. Click it in the picture."));
        }
        // Where it stands in the list of its own.
        let action = match step.action {
            Action::RightClick(_) => Action::RightClick("e1".into()),
            _ => Action::Click("e1".into()),
        };
        let at = hit.frame.center();
        let window = self.window_of(&app, at);
        let there = There { app, at, hit: Some(hit), window, view: None };
        self.press_there(work, scene, there, &Step { action, expect: step.expect.clone() }, (epoch, stop), has_doubts)
    }

    /// Only a slider of the system's own panels is dragged, and only along itself.
    #[allow(clippy::too_many_arguments)]
    fn drag_there(
        &self,
        work: &mut Work,
        home: Scene,
        view: Arc<View>,
        from: (u16, u16),
        to: (u16, u16),
        step: &Step,
        epoch: Epoch,
        stop: StopToken,
    ) -> Result<Outcome> {
        const ONLY: &str = "only a slider of the system's own panels can be dragged, from one place on it to another.";
        if view.is_old() {
            return Ok(refused(home, "the picture is too old. Look at the screen again."));
        }
        let (at, end) = (view.place(from.0, from.1), view.place(to.0, to.1));
        let owner = self.around.owner_at(at).and_then(|pid| self.apps.running().into_iter().find(|app| app.pid == pid));
        let Some(owner) = owner.filter(|app| Group::of(&app.id.0) == Some(Group::System) && !self.is_closed(app)) else {
            return Ok(refused(home, ONLY));
        };
        let slider = |at: Point| self.reader.at(&owner, at).ok().flatten().filter(|hit| hit.role == Role::Slider);
        let (Some(hit), Some(other)) = (slider(at), slider(end)) else { return Ok(refused(home, ONLY)) };
        if self.around.owner_at(end) != Some(owner.pid) || !is_the_same(&hit, &other) || !super::is_at(&hit, &other) {
            return Ok(refused(home, ONLY));
        }
        let window = self.window_of(&owner, at);
        let there = There { app: owner, at, hit: Some(hit), window, view: Some(view) };
        let mut scene = Self::there(&there);
        // The same slider at both ends, which is what makes this a press.
        scene.landing = scene.spot.as_ref().map(|spot| Spot { at: end, hit: Some(other), drawn: None, beside: vec![], ..*spot });
        scene.landing.iter_mut().for_each(|landing| landing.is_known = true);
        if let Err(why) = point::looks_the_same(&scene, Instant::now()) {
            return Ok(refused(home, why));
        }
        let assessment = self.judge(work, &scene, &step.action)?;
        let mut epoch = epoch;
        if assessment.level != Level::Low {
            if let Some(outcome) = self.not_agreed(work, &scene, &step.action, assessment, stop)? {
                return Ok(Outcome { scene: home, ..outcome });
            }
            epoch = self.arbiter.epoch();
        }
        if let Some(cursor) = &self.cursor {
            cursor.show(Cursor::Clicking);
        }
        let front = self.apps.front().map(|front| front.pid);
        if let Err(why) = self.is_still_there(&there, &scene, Instant::now()) {
            return Ok(refused(home, why));
        }
        self.signal.check(stop)?;
        let may_drop = || {
            let now = self.reader.at(&there.app, end).ok().flatten();
            self.around.owner_at(end) == Some(there.app.pid) && there.hit.as_ref().zip(now).is_some_and(|(one, two)| is_the_same(one, &two))
        };
        self.fingers.drag(at, end, self.puts_back(), false, epoch, &may_drop)?;
        work.used.insert(there.app.id.clone());
        self.after_there(work, &there, front, epoch, stop)
    }

    /// An icon in the Dock that stands for an app or a file opens it, by the rules for opening it. None if it only shows
    /// something, such as a folder.
    fn opens_from_dock(&self, owner: &App, hit: &Element) -> Option<std::result::Result<Action, String>> {
        let path = hit.file.as_ref().filter(|_| owner.id.0.eq_ignore_ascii_case("com.apple.dock") && hit.role == Role::Button)?;
        // A way round leads to the same place.
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
        let wanted = real(path);
        if wanted.extension().is_some_and(|ending| ending == "app") {
            let found = self.apps.installed().into_iter().find(|(_, _, installed)| real(installed) == wanted);
            let other = || format!("open \"{}\" with open_app.", helios_actions::text::clean(&hit.label));
            return Some(found.map(|(_, name, _)| Action::OpenApp(name)).ok_or_else(other));
        }
        // A folder with an ending may be a program or a package.
        let is_folder = wanted.is_dir() && wanted.extension().is_none() && !wanted.join("Contents").is_dir();
        (!is_folder).then(|| Ok(Action::OpenPath(wanted.to_string_lossy().into_owned())))
    }

    /// The window there, or one that stands for the display, for what lies on none.
    fn window_of(&self, app: &App, at: Point) -> WindowRef {
        let frame = self.around.display_at(at).unwrap_or_default();
        self.reader.window_at(app, at).map_or(WindowRef { number: 0, title: String::new(), frame, is_dialog: false }, |there| there.window)
    }

    /// Only the window that was read is judged, so another one is brought to the front and looked at first.
    fn bring_forward(&self, work: &mut Work, scene: Scene, app: App, at: Point, epoch: Epoch, stop: StopToken) -> Result<Outcome> {
        let mut epoch = epoch;
        if app.pid != work.app.pid {
            // As if it were asked for by its name.
            let action = Action::OpenApp(app.name.clone());
            let assessment = self.judge(work, &scene, &action)?;
            if assessment.level != Level::Low {
                if let Some(outcome) = self.not_agreed(work, &scene, &action, assessment, stop)? {
                    return Ok(Outcome { scene, ..outcome });
                }
                epoch = self.arbiter.epoch();
            }
        }
        // The user may have taken over meanwhile.
        if self.arbiter.epoch() != epoch || self.arbiter.current().is_some() {
            return Err(Problem::new(ErrorCode::Stopped));
        }
        if !self.reader.raise(&app, at) {
            return Ok(refused(scene, "that window cannot be brought forward. Use open_app."));
        }
        self.apps.activate(&app)?;
        thread::sleep(COMES_UP.min(Duration::from_millis(150)));
        work.app = app;
        let scene = self.read(&work.app)?;
        let line = format!("nothing was clicked yet. That window of {} is in front now. Look at it, and click there if you still want to", work.app.name);
        Ok(Outcome { verdict: Verdict::Unexpected, line, scene })
    }

    /// Asks the user if the rules want that. None if it may be done, otherwise what came of it, with no window.
    fn not_agreed(&self, work: &mut Work, scene: &Scene, action: &Action, assessment: Assessment, stop: StopToken) -> Result<Option<Outcome>> {
        let nothing = Scene::new(scene.tree.clone());
        if assessment.level == Level::Never {
            return Ok(Some(refused(nothing, never(&assessment))));
        }
        let no = (scene.tree.app.id.clone(), assessment.category, work.by_user.len());
        if work.refused.contains(&no) {
            return Ok(Some(declined(nothing, "the user has said no to this already. Do not try it again, and answer")));
        }
        let outcome = match self.approvals.ask(self.request(work, scene, action, assessment), stop) {
            Answer::Once | Answer::ForTask => {
                self.signal.check(stop)?;
                return Ok(None);
            }
            // Only a door can be answered so, and `ask` is never one.
            Answer::UntilQuit => declined(nothing, "the user said no to this"),
            Answer::No if self.signal.is_tripped(stop) => declined(nothing, "this was ended before the user had answered"),
            Answer::No if assessment.category == Category::Nothing => declined(nothing, "the user said no to this step. Try another way, or answer"),
            Answer::No => {
                work.refused.push(no);
                declined(nothing, "the user said no to this")
            }
            Answer::Instead(words) => {
                work.heard(&words);
                declined(nothing, "the user wants something else instead")
            }
            Answer::Expired => {
                self.arbiter.hold(helios_core::Hold::Button);
                declined(nothing, "the user did not answer")
            }
        };
        Ok(Some(outcome))
    }

    /// What lies there, in the form in which the rules judge a window.
    fn there(there: &There) -> Scene {
        let elements = there.hit.iter().cloned().collect();
        let tree = Tree {
            app: there.app.clone(),
            window: Some(there.window.clone()),
            menu: vec![],
            elements,
            default_button: None,
            menu_is_open: false,
            truncated: false,
            skipped: false,
            has_vault: false,
            is_unsure: false,
            beside: vec![],
        };
        let spot = there.view.as_ref().map(|_| Spot {
            at: there.at,
            hit: there.hit.clone(),
            is_known: false,
            is_ours: true,
            drawn: None,
            beside: vec![],
            was_read: false,
            is_unread: false,
        });
        Scene { view: there.view.clone(), spot, ..Scene::new(tree) }
    }

    /// Whether the same still lies there, and looks the same.
    fn is_still_there(&self, there: &There, scene: &Scene, since: Instant) -> std::result::Result<(), &'static str> {
        const CHANGED: &str = "the screen changed. Look at it again.";
        // Chosen from a list, it is asked itself. Its place may be out of sight, such as in a Dock that hides.
        let is_listed = there.view.is_none();
        let is_theirs = is_listed || self.around.owner_at(there.at) == Some(there.app.pid);
        let now = match &there.hit {
            Some(hit) if is_listed => self.reader.look_again(hit),
            _ => self.reader.at_surely(&there.app, there.at).ok().flatten(),
        };
        let is_same = match (&there.hit, &now) {
            (Some(one), Some(other)) => is_the_same(one, other) && super::is_at(one, other) && super::stands_as_before(one, other),
            (None, None) => true,
            // What was not taken for a control is none still.
            (None, Some(_)) => !matches!(Group::of(&there.app.id.0), Some(Group::System)),
            (Some(_), None) => false,
        };
        if !is_theirs || !is_same || !is_listed && self.window_of(&there.app, there.at).title != there.window.title {
            return Err(CHANGED);
        }
        point::looks_the_same(scene, since).map_err(|_| CHANGED)
    }

    fn press_there(
        &self,
        work: &mut Work,
        home: Scene,
        there: There,
        step: &Step,
        (epoch, stop): (Epoch, StopToken),
        has_doubts: &HasDoubts,
    ) -> Result<Outcome> {
        let action = &step.action;
        let scene = Self::there(&there);
        if let Err(why) = point::looks_the_same(&scene, Instant::now()) {
            return Ok(refused(home, why));
        }
        // An icon in the Dock only opens or shows something. What stands in its menus does more.
        let is_icon = there.app.id.0.eq_ignore_ascii_case("com.apple.dock") && there.hit.as_ref().is_some_and(|hit| hit.role != Role::MenuItem);
        let (assessment, _) = self.weigh(work, &scene, action, if is_icon { &|_, _, _| false } else { has_doubts })?;
        self.signal.check(stop)?;
        let mut epoch = epoch;
        if assessment.level != Level::Low {
            if let Some(outcome) = self.not_agreed(work, &scene, action, assessment, stop)? {
                return Ok(Outcome { scene: home, ..outcome });
            }
            epoch = self.arbiter.epoch(); // the user has just been here, and it is looked at once more below
        }
        if let Some(cursor) = &self.cursor {
            if let Some(spot) = &scene.spot {
                cursor.lead(spot.at, spot.around());
            }
            cursor.show(Cursor::Clicking);
        }
        let front = self.apps.front().map(|front| front.pid);
        if let Err(why) = self.is_still_there(&there, &scene, Instant::now()) {
            return Ok(refused(home, why));
        }
        if self.arbiter.epoch() != epoch || self.arbiter.current().is_some() {
            return Err(Problem::new(ErrorCode::Stopped));
        }
        self.signal.check(stop)?;
        // Without the pointer where that is possible: the Dock grows under it.
        let slider = there.hit.as_ref().is_some_and(|hit| hit.role == Role::Slider);
        let native = there.hit.as_ref().and_then(|hit| [Native::Press, Native::Pick].into_iter().find(|wanted| hit.actions.contains(wanted)));
        match (&there.hit, native.filter(|_| !slider)) {
            (Some(hit), Some(native)) if matches!(action, Action::ClickAt { .. } | Action::Click(_)) => self.reader.perform(hit, native)?,
            (Some(hit), _) if matches!(action, Action::RightClick(_)) => self.reader.perform(hit, Native::ShowMenu)?,
            // Without a picture nobody would see where the pointer lands.
            _ if there.view.is_none() => return Ok(refused(home, "it cannot be pressed from the list. Click it in the picture.")),
            _ => self.fingers.click(there.at, false, 1, self.puts_back(), epoch)?,
        }
        work.used.insert(there.app.id.clone());
        self.after_there(work, &there, front, epoch, stop)
    }

    /// The task stays where it is, unless what was pressed has brought another app to the front.
    fn after_there(&self, work: &mut Work, there: &There, front: Option<u32>, epoch: Epoch, stop: StopToken) -> Result<Outcome> {
        let start = Instant::now();
        let states = |element: &Option<Element>| element.as_ref().map(|one| (one.value.clone(), format!("{:?}", one.states), one.label.clone()));
        let mut news = None;
        for time in LOOKS.iter().map(|time| Duration::from_millis(*time)) {
            while start.elapsed() < time {
                self.signal.check(stop)?;
                thread::sleep(Duration::from_millis(10));
            }
            if self.arbiter.epoch() != epoch {
                return Err(Problem::new(ErrorCode::Stopped));
            }
            if let Some(app) = self.apps.front().filter(|app| Some(app.pid) != front && !self.is_out_of_reach(app)) {
                news = Some((Verdict::Confirmed, format!("confirmed: {} is in front", helios_actions::text::clean(&app.name))));
                work.app = app;
                break;
            }
            let now = there.hit.as_ref().and_then(|hit| self.reader.look_again(hit));
            if now.is_some() && states(&now) != states(&there.hit) {
                news = Some((Verdict::Confirmed, "confirmed: it has changed".into()));
                break;
            }
            if there.view.as_ref().is_some_and(|view| view.has_changed(there.at)) {
                news = Some((Verdict::Unexpected, "it was done, and the picture has changed. Look at it: is this what you wanted?".into()));
                break;
            }
        }
        if let Some(cursor) = &self.cursor {
            cursor.show(Cursor::Thinking);
        }
        let unseen = match there.view {
            Some(_) => (Verdict::NoEffect, "no change was seen"),
            None => (Verdict::Unexpected, "it was pressed. What has opened is not in the list of the window: look (at) \"screen\""),
        };
        let (verdict, line) = news.unwrap_or((unseen.0, unseen.1.into()));
        Ok(Outcome { verdict, line, scene: self.read(&work.app)? })
    }
}
