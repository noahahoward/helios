//! Works in the user's apps for a model that talks: shows it a window, carries out the one action it chooses, tells it what has
//! happened, and begins anew. No window is read before the model has asked for an app. What is judged, asked and really done is
//! decided in `act`.
use crate::{
    NewTask, Phase, Question, Reply,
    act::{Hand, Verdict, Work, point},
    eyes::{Eyes, Sight},
    scene::Scene,
};
use helios_actions::{Action, Choices, Group, Step, text::clean};
use helios_core::{Epoch, ErrorCode, Hold, Problem, Result, StopToken, id::TaskId};
use helios_fast::Takeover;
use helios_platform::{App, Element, State, Tree};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    time::Instant,
};

/// Actions before the user is asked whether it should go on.
const MANY_STEPS: usize = 40;
/// So often in a row nothing may come of it.
const MOST_FAILURES: usize = 6;
/// Doing the same thing again counts for more than something new that fails.
const SAME_AGAIN: usize = 3;
/// Small models see that something has worked and still do not stop.
const DONE_YET: &str = "\nIf that was all the user wanted, answer now. Otherwise do the next thing.";
/// "Play" that has become "Pause", or a box that is on now.
const UNDOES: &str = "not done: you have just pressed this and it has worked. Pressing it once more would undo it or change nothing. If the user has what \
they wanted, answer now.";
const AGAIN: &str = "not done: you have tried exactly this on exactly this screen. Do something else, or ask the user.";

/// What it takes to work in apps.
pub struct Screen {
    pub hand: Hand,
    /// Notices when the user takes the mouse or the keyboard. Runs only while Helios works in an app.
    pub takeover: Option<Takeover>,
    /// For models that see. Without them every model works from the list of controls alone.
    pub eyes: Option<Eyes>,
}

/// One task that works in an app. While it exists, the user's hands are watched.
pub(crate) struct Seat<'a> {
    screen: &'a Screen,
    pub work: Work,
    now: Option<(Scene, String, Epoch)>,
    steps: usize,
    limit: usize,
    failures: usize,
    last: Option<Verdict>,
    /// How often an action was tried on the same screen, and whether something came of it.
    tried: HashMap<u64, (usize, bool)>,
    is_challenged: bool,
    /// None if the model cannot see.
    sight: Option<Sight<'a>>,
    /// What the model is told about the picture, or about why there is none. Empty if it cannot see.
    about_picture: &'static str,
    /// The control it has just pressed with success, as it was before, and how much the user had said by then.
    pressed: Option<(Element, usize)>,
    /// The model has not asked for this app.
    pub sat_by_itself: bool,
    /// The app it has looked at last.
    looked_at: Option<u32>,
    /// What the model has asked to see next: the lists of the Dock and the menu bar, or the window alone.
    closer: Option<String>,
    /// The last thing it did was to ask for that.
    has_looked: bool,
}
impl Drop for Seat<'_> {
    fn drop(&mut self) {
        if let Some(takeover) = &self.screen.takeover {
            takeover.stop();
        }
    }
}

/// The actions there are, for the instructions. They are the same for the whole talk, so the engine has to read them only once.
pub(crate) fn lines(sees: bool) -> Vec<&'static str> {
    let one = || vec!["e1".to_string()];
    let any = vec!["e1".to_string(), "e2".to_string()];
    Choices { pressable: one(), editable: one(), scrollable: one(), any, has_menu: true, can_look: true, can_point: sees, can_drag_at: sees }.lines()
}

impl Screen {
    /// Begins to work in the app with this name. The app from which the user asked needs nothing opened. `find` knows the real
    /// names of all others. Without a seat it was not to be, and the line says why. The verdict is about opening the app, if that was
    /// tried. A model that `sees` gets the picture as well.
    pub(crate) fn sit(
        &self,
        name: &str,
        find: &dyn Fn(&str) -> Option<String>,
        task: &NewTask,
        by_user: &str,
        sees: bool,
        stop: StopToken,
    ) -> Result<(Option<Seat<'_>>, String, Option<Verdict>)> {
        let front = || self.hand.apps.front().filter(|app| app.pid != self.hand.own_pid);
        let start = task.starting_app.clone().or_else(front);
        let is_meant = |app: &App| app.name.to_lowercase() == name.trim().to_lowercase();
        let is_here = start.as_ref().is_some_and(is_meant);
        // Right after a stop nobody may know. Then it begins anywhere and goes to the app that is meant.
        let anywhere = || self.hand.apps.running().into_iter().find(|app| app.pid != self.hand.own_pid);
        let app = start.clone().or_else(anywhere).ok_or_else(|| Problem::about(ErrorCode::AppNotFound, name))?;
        let mut work = Work::new(TaskId::new(), by_user, app);
        // From the first look on, everything is something from outside.
        work.has_read_outside = true;
        if let Some(app) = &task.starting_app {
            work.expects(app); // the user has asked from there
        }
        let mut seat = Seat {
            screen: self,
            work,
            now: None,
            steps: 0,
            limit: MANY_STEPS,
            failures: 0,
            last: None,
            tried: HashMap::new(),
            is_challenged: false,
            sight: self.eyes.as_ref().filter(|_| sees).map(Eyes::open),
            about_picture: "",
            pressed: None,
            sat_by_itself: false,
            looked_at: None,
            closer: None,
            has_looked: false,
        };
        if let Some(takeover) = &self.takeover {
            takeover.start();
        }
        if is_here {
            return Ok((Some(seat), format!("You work in {} now.", seat_name(&start)), None));
        }
        let (line, verdict) = match seat.go_to(name, find, stop) {
            // Often a field or a button is meant, and not an app.
            Err(problem) if problem.code == ErrorCode::AppNotFound && start.is_some() => {
                let here = seat_name(&start);
                return Ok((
                    None,
                    format!("{} If \"{name}\" is something in {here}, the app in front, call use_app with the name {here}.", problem.message()),
                    None,
                ));
            }
            line => line?,
        };
        let has_come = verdict == Some(Verdict::Confirmed);
        seat.last = None;
        Ok((has_come.then_some(seat), line, verdict))
    }
}

/// What a small model does not think of by itself, for the kind of app it works in.
pub(crate) fn hint(app: &App) -> &'static str {
    match Group::of(&app.id.0) {
        Some(Group::Browser) => {
            "In a browser press these keys: cmd+t opens a new tab, cmd+w closes the tab, ctrl+tab goes to the next one, cmd+left goes back, and \
             cmd+l goes to the address, where you write a page or words to search for and press return.\n"
        }
        Some(Group::Messaging) if app.id.0 == "com.apple.MobileSMS" => {
            "In Messages: choose the talk with that person if it is in the list and not selected. First write the text into the field Message, and only then press return to send it. If there is no such talk, \
             press cmd+n, write the name into To, press return, and then write the message.\n"
        }
        Some(Group::Mail) if app.id.0 == "com.apple.mail" => {
            "In Mail: cmd+n begins a new mail. Write into To, press tab, write the subject, press tab until you are in the text, and write it. \
             cmd+shift+d sends it.\n"
        }
        _ => "",
    }
}

fn seat_name(app: &Option<App>) -> String {
    app.as_ref().map(|app| app.name.clone()).unwrap_or_default()
}

impl Seat<'_> {
    /// To another app, by the same way and the same rules as every action. With what came of it, if it was tried.
    pub fn go_to(&mut self, name: &str, find: &dyn Fn(&str) -> Option<String>, stop: StopToken) -> Result<(String, Option<Verdict>)> {
        let is_front = self.screen.hand.apps.front().is_some_and(|front| front.pid == self.work.app.pid);
        // If something else lies over it, it has to be opened once more to be seen.
        if is_front && self.work.app.name.to_lowercase() == name.trim().to_lowercase() {
            // It costs a step and counts as a failure, or a model could go on like this for ever. But if Helios has sat down here by
            // itself, asking for it once is only polite.
            let is_polite = std::mem::take(&mut self.sat_by_itself);
            (self.steps, self.failures) = (self.steps + 1, self.failures + if is_polite { 0 } else { SAME_AGAIN });
            let line =
                format!("You work in {} already, and see its window. Choose an action there. If the user has what they wanted, answer.", self.work.app.name);
            return Ok((line, None));
        }
        let real = find(name).ok_or_else(|| Problem::about(ErrorCode::AppNotFound, name))?;
        self.wait(&|_| ())?;
        let app = self.work.app.clone();
        let empty = Tree { app, window: None, menu: vec![], elements: vec![], default_button: None, menu_is_open: false, truncated: false, is_unsure: false };
        self.now = Some((Scene::new(empty), String::new(), self.screen.hand.arbiter.epoch()));
        let line = self.act(&Step { action: Action::OpenApp(real), expect: String::new() }, stop)?;
        Ok((line, self.last.clone()))
    }

    /// Until nothing holds Helios any more.
    fn wait(&self, report: &dyn Fn(Phase)) -> Result<()> {
        let arbiter = &self.screen.hand.arbiter;
        if arbiter.current().is_some_and(|hold| hold != Hold::Voice) {
            report(Phase::Paused);
        }
        arbiter.wait_until_clear()
    }

    /// The window as it is now, in words for the model. All of it comes from the screen.
    pub fn look(&mut self, report: &dyn Fn(Phase), stop: StopToken) -> Result<String> {
        self.now = None;
        self.wait(report)?;
        // Before reading: whatever happens from here on makes the picture old.
        let epoch = self.screen.hand.arbiter.epoch();
        if self.steps == 0 {
            report(Phase::Reading(self.work.app.name.clone()));
        }
        if let Some(cursor) = &self.screen.hand.cursor {
            cursor.show(helios_platform::Cursor::Observing);
        }
        if self.looked_at.replace(self.work.app.pid) != Some(self.work.app.pid) {
            self.screen.hand.wake(&self.work.app, stop)?;
        }
        let since = Instant::now();
        let mut scene = self.screen.hand.read(&self.work.app)?;
        let closer = self.closer.take();
        if closer.as_deref() == Some("screen") {
            scene.others = self.screen.hand.bars();
        }
        if let Some(sight) = &mut self.sight {
            let hand = &self.screen.hand;
            // The display the window is on, or else the one with the pointer.
            let at = scene.tree.window.as_ref().map_or_else(|| hand.fingers.pointer(), |window| window.frame.center());
            let display = hand.around.display_at(at).filter(|_| closer.as_deref() != Some("window"));
            (scene.view, self.about_picture) = match display {
                Some(display) => sight.see_screen(&scene, (display, hand.hides()), since, &hand.arbiter),
                None => sight.see(&scene, since, &hand.arbiter),
            };
        }
        let window = scene.tree.window.as_ref().map(|window| format!("window \"{}\"\n", clean(&window.title))).unwrap_or_default();
        let mut words = window + &scene.outline();
        if closer.as_deref() == Some("screen") && scene.others.is_empty() {
            words += "The Dock and the menu bar could not be read.\n";
        }
        self.now = Some((scene, words.clone(), epoch));
        Ok(words)
    }

    /// The picture that belongs to it, as a JPEG, and a line about it. Both are empty if the model cannot see.
    pub fn picture(&self) -> (Option<Vec<u8>>, &'static str) {
        (self.now.as_ref().and_then(|(scene, ..)| scene.view.as_ref()).map(|view| view.jpeg.clone()), self.about_picture)
    }

    pub fn choices(&self) -> Option<Choices> {
        self.now.as_ref().map(|(scene, ..)| scene.choices())
    }

    /// Which app it looks at, and how many controls it sees there.
    pub fn app_and_size(&self) -> Option<(String, usize)> {
        self.now.as_ref().map(|(scene, ..)| (scene.tree.app.name.clone(), scene.tree.elements.len()))
    }

    /// The action in words that still mean something when the window is gone.
    pub fn describe(&self, action: &Action) -> String {
        let name = |id: &String| {
            let label = self.now.as_ref().and_then(|(scene, ..)| scene.element(id)).map(|element| clean(&element.label)).unwrap_or_default();
            format!("\"{}\"", label.chars().take(80).collect::<String>())
        };
        match action {
            Action::Click(on) => format!("clicked {}", name(on)),
            Action::DoubleClick(on) => format!("clicked {} twice", name(on)),
            Action::RightClick(on) => format!("clicked {} with the right button", name(on)),
            Action::Hover(on) => format!("moved the pointer to {}", name(on)),
            Action::Type { on, text, .. } => format!("wrote \"{text}\" into {}", name(on)),
            Action::Press { keys, times } => format!("pressed {keys} {times} times"),
            Action::Scroll { on, .. } => format!("scrolled {}", name(on)),
            Action::Drag { from, to } => format!("dragged {} to {}", name(from), name(to)),
            Action::Menu(path) => format!("chose {} from the menu", path.join(" > ")),
            Action::OpenApp(what) | Action::OpenPath(what) => format!("opened {what}"),
            Action::ClickAt { .. } => "clicked a place in the picture".into(),
            Action::Look(_) | Action::Wait { .. } | Action::DragAt { .. } => "looked and waited".into(),
        }
    }

    /// One action on the window the model has just seen. The line is for the model.
    pub fn act(&mut self, step: &Step, stop: StopToken) -> Result<String> {
        let (scene, words, epoch) = self.now.take().ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        self.steps += 1;
        // The numbers of the controls mean something only together with the screen they stand on.
        let mut hasher = DefaultHasher::new();
        (&words, format!("{:?}", step.action)).hash(&mut hasher);
        let key = hasher.finish();
        if let Action::Look(at) = &step.action {
            // Changes nothing. What came of the last action stays open, and looking for ever counts as failing.
            if self.has_looked {
                self.failures += SAME_AGAIN;
            }
            (self.has_looked, self.closer) = (true, Some(at.clone()));
            return Ok("you see it now.".into());
        }
        self.has_looked = false;
        let is_wait = matches!(step.action, Action::Wait { .. });
        if !is_wait && self.tried.get(&key).is_some_and(|(times, has_worked)| *times > 2 || !has_worked) {
            self.failures += SAME_AGAIN;
            self.last = Some(Verdict::Refused);
            return Ok(AGAIN.into());
        }
        let pointed = if let Action::ClickAt { x, y } = step.action { scene.view.clone().map(|view| (view.place(x, y), view)) } else { None };
        let presses = match &step.action {
            Action::Click(on) => scene.element(on).cloned(),
            // In the picture of the screen something of another app may lie over the window.
            _ => pointed
                .as_ref()
                .filter(|(at, view)| !view.is_screen || self.screen.hand.around.owner_at(*at) == Some(scene.tree.app.pid))
                .and_then(|(at, _)| scene.pressable_at(*at))
                .cloned(),
        };
        // Unless the user has said something meanwhile: "and now pause it".
        let has_flipped = |now: &Element| {
            self.pressed.as_ref().is_some_and(|(then, said)| {
                let is_on = |element: &Element| element.states.contains(&State::On);
                let is_same_place = then.role == now.role && then.frame == now.frame;
                let leads_there_again = !now.leads_to.is_empty() && now.leads_to == then.leads_to;
                is_same_place && *said == self.work.by_user.len() && (then.label != now.label || is_on(then) != is_on(now) || leads_there_again)
            })
        };
        if presses.as_ref().is_some_and(has_flipped) {
            self.failures += SAME_AGAIN;
            return Ok(UNDOES.into()); // whether the first press has worked is known already
        }
        self.pressed = None;
        let hand = &self.screen.hand;
        match hand.act(&mut self.work, scene, step, epoch, stop) {
            Ok(mut outcome) => {
                if let Some((at, view)) = pointed {
                    point::weigh(&mut outcome, &view, at);
                }
                let has_worked = matches!(outcome.verdict, Verdict::Confirmed | Verdict::Unexpected);
                self.failures = if has_worked { 0 } else { self.failures + 1 };
                self.pressed = presses.filter(|_| has_worked).map(|element| (element, self.work.by_user.len()));
                // The list may be the same although the picture is another one. Whoever is told to look again may point there again.
                if !(outcome.verdict == Verdict::Refused && matches!(step.action, Action::ClickAt { .. })) {
                    let tried = self.tried.entry(key).or_insert((0, has_worked));
                    *tried = (tried.0 + 1, has_worked);
                }
                let more = if outcome.verdict == Verdict::Confirmed { DONE_YET } else { "" };
                self.last = Some(outcome.verdict);
                Ok(outcome.line + more)
            }
            // A pause also ends an action. Only a stop ends the task.
            Err(problem) if problem.code == ErrorCode::Stopped => {
                hand.signal.check(stop)?;
                self.last = Some(Verdict::NoEffect);
                Ok("The user has taken over for a while. Your last action may not be finished. Look at the screen as it is now.".into())
            }
            Err(problem) if matches!(problem.code, ErrorCode::ControlNotAllowed | ErrorCode::SessionLocked | ErrorCode::InputBlocked) => Err(problem),
            Err(problem) => {
                self.failures += 1;
                self.last = Some(Verdict::Refused);
                Ok(format!("not done: {}", problem.message()))
            }
        }
    }

    /// Whether it may go on. After many steps the user decides.
    pub fn may_go_on(&mut self, stop: StopToken) -> bool {
        if self.failures >= MOST_FAILURES {
            return false;
        }
        if self.steps < self.limit {
            return true;
        }
        let question = Question { text: "This is taking long. Should Helios go on?".into(), options: vec!["Go on".into(), "End it here".into()] };
        let goes_on = self.screen.hand.approvals.question(question, stop) == Reply::Option(0);
        if goes_on {
            self.limit += MANY_STEPS;
        } else {
            self.failures = MOST_FAILURES;
        }
        goes_on
    }

    /// What came of the last thing it did.
    pub fn verdict(&self) -> Option<&Verdict> {
        self.last.as_ref()
    }
    /// The last thing it did has shown as expected, or the user did not want it. If not, nobody may simply say that it is done.
    pub fn is_settled(&self) -> bool {
        matches!(self.last, None | Some(Verdict::Confirmed | Verdict::Declined))
    }
    /// True once: the model has to look again before its answer counts. If something else has happened, it has seen that already.
    pub fn challenge(&mut self) -> bool {
        !self.is_settled() && self.last != Some(Verdict::Unexpected) && !std::mem::replace(&mut self.is_challenged, true)
    }
}
