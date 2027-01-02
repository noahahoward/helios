//! Carries out one action in an app: looks again, judges again, asks if it has to, acts, and looks what has happened.
//!
//! Between reading a window and acting in it time passes, and pages can use that time. So right before every action the window is
//! read anew, the control is looked for in it, and the rules judge what is there now. Only if that is what was judged before does
//! anything happen.
use crate::{
    Answer, Approvals, Fact, Request,
    scene::{Moment, Scene, is_system_part},
    tools::{Private, Spot},
    typed_over,
};
use helios_actions::{Action, Assessment, Category, Combo, Group, Level, Pressed, Role, Step, text::Pieces};
use helios_core::{Arbiter, Epoch, ErrorCode, Point, Problem, Rect, Result, StopSignal, StopToken, id::TaskId};
use helios_fast::Fingers;
use helios_platform::{
    Action as Native, App, AppId, Apps, Cursor, Element, Limits, ScreenReader, Shown, State, Surroundings, Value, Vault, WindowMark,
    feed::Hides,
    vaults,
    window::{Area, is_own},
};
use std::{
    cell::Cell,
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

mod drag;
mod elsewhere;
pub(crate) mod follow;
mod player;
pub(crate) mod point;
pub use player::Stands;
pub(crate) use player::{runs_here, stands_here};

const LIMITS: Limits = Limits { visited: 1500, listed: 220, depth: 30, children: 80, total: Duration::from_millis(600) };
/// When Helios looks whether something has happened, in milliseconds after the action.
const LOOKS: [u64; 7] = [40, 100, 200, 350, 600, 1000, 1500];
/// How long a window may take to come up once its app is in front.
const COMES_UP: Duration = Duration::from_millis(600);
/// How long a browser may take to show its page after it was asked for it the first time. It was 2 seconds when measured.
const WAKES_UP: Duration = Duration::from_millis(3500);
/// So long a window takes to come up over the others of its app.
const RAISES: Duration = Duration::from_millis(150);
/// How long an app may take to show a text it has accepted.
const SHOWS_TEXT: Duration = Duration::from_millis(500);
const GETS_KEYBOARD: Duration = Duration::from_millis(300);
/// Letters that are typed before Helios checks that they still go where they should.
const PIECE: usize = 12;
const SAME_PLACE: f64 = 2.0;

/// What has happened, seen on the screen and not assumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Something has changed, or stands there as it should.
    Confirmed,
    /// Something has changed, but not what the model expected.
    Unexpected,
    NoEffect,
    /// Not done, for a reason the model gets to know.
    Refused,
    /// Not done, because the user did not want it.
    Declined,
}

pub struct Outcome {
    pub verdict: Verdict,
    /// One line for the model.
    pub line: String,
    pub scene: Scene,
}

/// A page that is still on its way is waited for this long.
const PAGE_LOADS: Duration = Duration::from_secs(8);
/// One that is there and does not stop moving, such as a film, this long.
const GETS_CALM: Duration = Duration::from_millis(2000);
/// So many controls more or less are another page.
const MANY_NEW: usize = 12;
/// So long a link may take until its page begins to come.
const LINK_LEADS: Duration = Duration::from_secs(4);
const BETWEEN_LOOKS: Duration = Duration::from_millis(150);
/// So often an app is asked before it counts as one that hangs.
const ASKS_AGAIN: usize = 4;
/// So long Helios waits for it.
const COMES_BACK: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 15 });
/// So long an app that has just started may take until it lists anything.
const LISTS_LATE: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 2500 });
/// So long a page may take to come up.
pub(crate) const PAGE_COMES: Duration = Duration::from_secs(4);
/// Small models type into the address of a browser, read "confirmed", and forget the rest.
/// For the history, if a step is asked about only because the user wants that of all of them.
pub(crate) const EVERY_STEP: &str = "asks before every step";
pub(crate) const DOUBTS: &str = "the model has doubts";
const TWO_WINDOWS: &str = "both have to be in one window. Dragging from one window into another is not possible yet";
const NO_SUCH_PATH: &str = "There is no file or folder at that path. Never make up a path.";
pub(crate) const ONLY_WRITTEN: &str = ". It is only written there. Nothing was opened or searched yet: press return now";

/// Of an app, the names of what would be pressed and what stands beside it: whether the user should rather be asked.
pub type HasDoubts<'a> = dyn Fn(&str, &str, &str) -> bool + 'a;

/// One task at work.
pub struct Work {
    pub task: TaskId,
    /// Everything the user has written in this task.
    pub by_user: String,
    /// Something from a page, a file or a window was read. From then on only what the user wrote is trusted.
    pub has_read_outside: bool,
    /// What was read in files, notes and windows.
    pub private: Private,
    pub app: App,
    used: HashSet<AppId>,
    typed: HashSet<(AppId, String)>,
    /// Everything it has typed or tried to type.
    written: Pieces,
    /// The app had to be brought to the front, and nothing was done yet.
    came_up: Cell<bool>,
    /// The window what is about to be done is in, and whether it is one beside the active one. None where no window has to lie there.
    in_window: Cell<Option<(WindowMark, bool)>>,
    /// The window that was raised for this action.
    raised: Cell<Option<WindowMark>>,
    /// What the user has said no to in this app, and how much they had said by then.
    refused: Vec<(AppId, Category, usize)>,
    /// The page a link that was just pressed leads away from.
    leaves: Option<(String, String)>,
    /// The user was asked about something in this task.
    pub has_asked: bool,
    /// Apps in which a drag has moved nothing. There the press lasts a while first, for what is picked up only then.
    pub(crate) wants_hold: HashSet<AppId>,
    /// What a yes on the next card allows beyond this one action, in words for the card.
    pub(crate) also: Option<String>,
    /// The user has said yes to a card on which `also` stood. Nothing else counts as that.
    pub(crate) agreed_to_also: bool,
    /// For another program: this very address may be gone to, because of a yes for its site.
    pub(crate) may_go: Option<String>,
    /// What is done now changes nothing anybody could see, such as "select all". It is not waited for.
    pub(crate) is_unseen: bool,
    /// The model thinks that the action it is about to do may be hard to take back. It can add a question by that, and never lift one.
    has_doubts: bool,
    /// For another program: what it types over is not the user's to take back.
    pub(crate) is_for_program: bool,
    /// Set while a text is put back: nothing is written unless the field still holds what Helios had written.
    pub(crate) restores: Option<typed_over::Step>,
    /// What is being typed over right now.
    typing: Option<typed_over::Typing>,
    /// The action that was just carried out: whether it sends or submits something.
    acted: Option<bool>,
}

impl Work {
    pub fn new(task: TaskId, by_user: &str, app: App) -> Self {
        Self {
            task,
            by_user: by_user.into(),
            has_read_outside: false,
            private: Private::default(),
            app,
            used: HashSet::new(),
            typed: HashSet::new(),
            written: Pieces::default(),
            came_up: Cell::new(false),
            in_window: Cell::new(None),
            raised: Cell::new(None),
            refused: vec![],
            leaves: None,
            has_asked: false,
            wants_hold: HashSet::new(),
            also: None,
            agreed_to_also: false,
            may_go: None,
            is_unseen: false,
            has_doubts: false,
            is_for_program: false,
            restores: None,
            typing: None,
            acted: None,
        }
    }
    /// The user has said no to something that matters, and nothing since then.
    pub(crate) fn was_told_no(&self) -> bool {
        self.refused.iter().any(|(_, _, said)| *said == self.by_user.len())
    }

    /// What the user has written on a card. It belongs to what they have said.
    pub(crate) fn heard(&mut self, words: &str) {
        if !self.by_user.is_empty() && !self.by_user.ends_with('\n') {
            self.by_user.push('\n');
        }
        self.by_user += &format!("{}\n", words.trim());
    }
    /// The user has asked from this app, so nobody is surprised if something happens in it.
    pub fn expects(&mut self, app: &App) {
        self.used.insert(app.id.clone());
    }
    /// No app counts as one the task has worked in.
    pub(crate) fn forget_used(&mut self) {
        self.used.clear();
    }
    fn window(&self, scene: &Scene) -> (AppId, String) {
        (scene.tree.app.id.clone(), scene.tree.window.as_ref().map(|window| window.title.clone()).unwrap_or_default())
    }
}

/// What shows the user where something is about to happen. It is only for looking at.
pub trait Leads: Send + Sync {
    /// Marks what is meant and sets off. Says at once how many seconds the way there takes, and does not wait for it.
    fn lead(&self, to: Point, around: Rect) -> f64;
    fn show(&self, what: Cursor);
}

/// What became of an app that hangs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Yes,
    /// The user did not want it, or it could not be done.
    No,
    CameBack,
}

#[derive(Clone)]
pub struct Hand {
    pub cursor: Option<Arc<dyn Leads>>,
    pub reader: Arc<dyn ScreenReader>,
    pub apps: Arc<dyn Apps>,
    pub around: Arc<dyn Surroundings>,
    pub fingers: Arc<Fingers>,
    pub approvals: Approvals,
    pub arbiter: Arbiter,
    pub signal: StopSignal,
    /// Whether the pointer of the user goes along to where Helios acts. If not, it is only borrowed for a click and goes back.
    /// Asked before every action, so that a change in the settings counts at once.
    pub goes_along: Arc<dyn Fn() -> bool + Send + Sync>,
    pub own_pid: u32,
    /// For a permission that is missing in the middle of a task.
    pub allowance: crate::Allowance,
    /// What was typed over last, so that it can be taken back.
    pub typed_over: crate::TypedOver,
    /// Where it has waited for the user to sign in.
    pub signed_in: crate::SignIns,
    /// Whether a password manager fills in logins, and by which shortcut.
    pub logins: crate::Logins,
}

/// For the symbols of all other apps together, and so many of them at most.
const SYMBOLS_TAKE: Duration = Duration::from_millis(150);
const MOST_SYMBOLS: usize = 20;

/// The user has said "don't send it" themselves. Then it is not done, and they are not asked about it either.
pub(crate) const NOT_WANTED: &str = "the user has said not to do that. Leave it, and answer if the rest is done.";
fn is_forbidden(work: &Work, scene: &Scene, action: &Action, first: &Assessment) -> bool {
    if !matches!(first.category, Category::Send | Category::Submit | Category::Purchase | Category::Share) || !crate::looks::forbids_sending(&work.by_user) {
        return false;
    }
    // "Save as a draft" hands in a form as well, and is just what they want instead. Of a key nobody knows more than what the rules say.
    let names = scene.targets(action).ok().and_then(|(element, _)| element.map(|one| one.label.clone()));
    match names.filter(|label| !matches!(action, Action::Press { .. }) && !label.trim().is_empty()) {
        Some(label) => crate::looks::sends_off(&label),
        None => true,
    }
}

/// How the fixed words begin by which a look before an action says that it was the one to refuse. Nothing from the screen is ever put into them.
const CHECK: &str = "check: ";
fn refuses(why: &'static str) -> Problem {
    Problem::new(ErrorCode::TargetChanged).because(why)
}
const OUT_OF_SIGHT: &str = "the name of that file or folder is out of sight, and only by its name it can be dragged or dropped on. Scroll to it first.";
/// Why something was not done, for the model.
fn closed(scene: Scene) -> Outcome {
    refused(scene, crate::sign_ins::CLOSED.trim_end())
}
fn refused(scene: Scene, why: impl Into<String>) -> Outcome {
    Outcome { verdict: Verdict::Refused, line: format!("not done: {}", why.into()), scene }
}
fn declined(scene: Scene, why: impl Into<String>) -> Outcome {
    Outcome { verdict: Verdict::Declined, ..refused(scene, why) }
}

impl Hand {
    /// Whether the system lets Helios read and use this app. For its own window nobody has to be asked, and there the rules allow next to nothing.
    pub(crate) fn may_control(&self, app: &App) -> bool {
        app.pid == self.own_pid || self.allowance.permissions.may_control(&app.id)
    }

    /// Not even looking is allowed there: a model would have the passwords in its text.
    pub(crate) fn is_closed(&self, app: &App) -> bool {
        // Its own window holds no passwords. No picture shows it, and the rules let a model turn its pages and nothing else.
        app.pid != self.own_pid && (self.never_shown())(app.pid, &app.id.0)
    }

    /// By its name, as it is installed.
    pub(crate) fn is_a_browser(&self, name: &str) -> bool {
        self.installed(name).is_some_and(|(id, ..)| Group::of(&id.0) == Some(Group::Browser))
    }
    /// How many windows this app has open. None if it does not run, or if nobody can say.
    pub(crate) fn windows_of(&self, name: &str) -> Option<usize> {
        let (id, ..) = self.installed(name)?;
        let app = self.apps.running().into_iter().find(|app| app.id == id).filter(|app| !self.is_out_of_reach(app) && self.may_control(app))?;
        self.reader.windows(&app)
    }

    /// Closed, or Helios itself: its cards and its bar come to the front while it works, and the work never goes there by itself.
    pub(crate) fn is_out_of_reach(&self, app: &App) -> bool {
        app.pid == self.own_pid || self.is_closed(app)
    }

    /// Whether a page with a password vault is open in one of its windows.
    pub(crate) fn vault(&self, app: &App) -> Vault {
        if vaults::shows_pages(&app.id.0) { self.reader.vault(app) } else { Vault::No }
    }

    /// The same, asked anew, for a picture that has been made.
    pub(crate) fn vault_now(&self, app: &App) -> Vault {
        if vaults::shows_pages(&app.id.0) { self.reader.vault_now(app) } else { Vault::No }
    }

    /// The icons of the Dock, the symbols at the right of the menu bar and the controls of their open panels, each with its app.
    /// After them the symbols of other apps, also those without a name.
    pub(crate) fn bars(&self) -> Vec<(App, helios_platform::Element)> {
        let (parts, others): (Vec<_>, Vec<_>) = self.apps.running().into_iter().filter(|app| !self.is_out_of_reach(app)).partition(is_system_part);
        let pids = |apps: &[App]| apps.iter().map(|app| app.pid).collect::<Vec<_>>();
        let owned = |apps: &[App], (pid, element): (u32, helios_platform::Element)| Some((apps.iter().find(|app| app.pid == pid)?.clone(), element));
        let listed = self.reader.bars(&pids(&parts)).into_iter().filter(|(_, element)| !element.label.trim().is_empty());
        let mut all: Vec<_> = listed.filter_map(|found| owned(&parts, found)).take(80).collect();
        let symbols = self.reader.symbols(&pids(&others), SYMBOLS_TAKE, MOST_SYMBOLS);
        for found in symbols.into_iter().filter_map(|found| owned(&others, found)).take(MOST_SYMBOLS) {
            // The program that draws the menu bar may show it already.
            if !all.iter().any(|(_, element)| element.frame == found.1.frame) {
                all.push(found);
            }
        }
        all
    }

    /// The other browsers that a picture of this display, made from now on, may show: those with a window there that are not
    /// left out for a vault.
    pub(crate) fn shown_browsers(&self, display: Rect, work: u32) -> Vec<App> {
        let (on, never) = (self.reader.shown_on(display), self.never_shown());
        let may_show = |app: &App| {
            app.pid != work
                && vaults::shows_pages(&app.id.0)
                && on.as_ref().is_none_or(|on| on.contains(&app.pid))
                && !never(app.pid, &app.id.0)
                && self.vault(app) == Vault::No
        };
        self.apps.running().into_iter().filter(may_show).collect()
    }

    /// What no picture of the whole screen may show: these apps, and a browser as long as one of its windows shows a vault.
    pub(crate) fn hides(&self) -> Hides {
        let (never, reader) = (self.never_shown(), self.reader.clone());
        Arc::new(move |pid, id| never(pid, id) || vaults::shows_pages(id) && reader.vault(&App { pid, id: AppId(id.into()), name: String::new() }) != Vault::No)
    }

    fn never_shown(&self) -> Hides {
        let (own, apps) = (self.own_pid, self.apps.clone());
        Arc::new(move |pid, id| {
            pid == own
                || match Group::of(id) {
                    Some(Group::Passwords | Group::SystemPrompt) => true,
                    // They keep passwords as well, but nobody could work with a browser that is not seen.
                    Some(Group::Browser) => false,
                    _ => apps.keeps_passwords(&App { pid, id: AppId(id.into()), name: String::new() }),
                }
        })
    }

    pub fn read(&self, app: &App) -> Result<Scene> {
        if self.is_closed(app) {
            return Err(Problem::new(ErrorCode::BlockedByRule));
        }
        let named = |tree| Scene { window: self.reader.window_read(app), ..Scene::new(tree) };
        // Every reading of a window comes this way, so a closed one is closed for whoever reads it.
        let judged = |tree| {
            let mut scene = named(tree);
            self.judge_window(app, &mut scene);
            // Nothing of the other windows of an app with an open sign-in is told through it.
            if scene.is_closed {
                scene.tree.beside.clear();
            } else {
                self.judge_beside(app, &mut scene);
            }
            scene
        };
        self.reader.read(app, LIMITS).map(judged).map_err(|problem| {
            // What macOS says about an app that has quit is of no use to anybody, and neither is what it says about one that hangs.
            if !self.apps.running().iter().any(|running| running.pid == app.pid) {
                Problem::about(ErrorCode::AppQuit, &app.name)
            } else if problem.code != ErrorCode::VaultInFront && self.hangs(app) {
                Problem::about(ErrorCode::AppFrozen, &app.name)
            } else {
                problem
            }
        })
    }

    /// Closes the window of `tree`, if a secret stands in it.
    fn judge_window(&self, app: &App, scene: &mut Scene) {
        // A field without a value is an empty one. Only a field that does not say what it holds counts as filled.
        let secrets = crate::needs_user::secrets(&scene.tree.elements);
        for (element, is_secret) in scene.tree.elements.iter_mut().zip(secrets) {
            if is_secret && element.value.is_none() && element.role != Role::SecureField {
                element.value = self.reader.whole_text(element);
            }
        }
        self.signed_in.judge(app, scene, |mark| self.reader.knows_window(mark));
    }

    /// The same for each window beside the active one, by itself. Of a closed one nothing is kept, not even its title.
    fn judge_beside(&self, app: &App, scene: &mut Scene) {
        let windows: Vec<_> = scene.tree.beside.iter().filter(|one| one.shown != Shown::Closed).map(|one| (one.mark, one.shown)).collect();
        for (window, shown) in windows {
            let is_closed = if shown != Shown::Read {
                // What was closed does not open by not being read.
                self.signed_in.remembers(app, window, |mark| self.reader.knows_window(mark))
            } else if scene.turn(window) {
                let menu = scene.tree.menu.clone();
                self.judge_window(app, scene);
                scene.tree.menu = menu; // the menu bar is that of the app
                let is_closed = std::mem::take(&mut scene.is_closed);
                scene.turn_home();
                is_closed
            } else {
                true // nobody can look at it by itself
            };
            if let Some(one) = scene.tree.beside.iter_mut().find(|one| is_closed && one.mark == window) {
                (one.shown, one.default_button) = (Shown::Closed, None);
                one.window.title.clear();
                one.elements.clear();
            }
        }
    }

    /// Whether the app gives no answer several times in a row. Once means nothing: it may be busy for a moment.
    fn hangs(&self, app: &App) -> bool {
        (0..ASKS_AGAIN).all(|number| {
            thread::sleep(if number == 0 { Duration::ZERO } else { BETWEEN_LOOKS });
            !self.reader.answers(app)
        })
    }

    /// Waits for an app that hangs. True if it has come back. Many do after a while.
    pub fn comes_back(&self, app: &App, stop: StopToken) -> Result<bool> {
        let end = Instant::now() + COMES_BACK;
        while Instant::now() < end {
            self.signal.check(stop)?;
            if self.reader.answers(app) {
                return Ok(true);
            }
            thread::sleep(BETWEEN_LOOKS);
        }
        Ok(false)
    }

    /// An app that hangs and does not come back: asks the user whether it is to be ended by force, and does that. Only a press on the red button counts,
    /// because what was not saved there is lost.
    pub fn ends_by_force(&self, app: &App, stop: StopToken) -> Result<Ended> {
        // The system itself, a password app or Helios is never ended.
        if self.is_out_of_reach(app) || Group::of(&app.id.0).is_some_and(|group| matches!(group, Group::System | Group::SystemPrompt | Group::Passwords)) {
            return Ok(Ended::No);
        }
        let request = Request {
            task: TaskId::new(),
            assessment: Assessment { level: Level::Ask, category: Category::Files, rule: "Force quit this app", always_asks: true, takes_a_hand: true },
            app: app.id.clone(),
            app_name: app.name.clone(),
            in_web_page: false,
            host: None,
            facts: vec![Fact { name: "Why", value: "It is not responding".into() }, Fact { name: "Lost", value: "Everything that was not saved there".into() }],
            typed: None,
        };
        let answer = self.approvals.ask(request, stop);
        self.signal.check(stop)?;
        // While the user was thinking it may have come back, or be another program by now.
        if self.reader.answers(app) {
            return Ok(Ended::CameBack);
        }
        if answer != Answer::Once {
            return Ok(Ended::No);
        }
        let is_there = || self.apps.running().iter().any(|other| other.pid == app.pid && other.id == app.id);
        if is_there() {
            self.apps.force_quit(app)?;
        }
        let end = Instant::now() + COMES_BACK;
        while is_there() {
            self.signal.check(stop)?;
            if Instant::now() > end {
                return Ok(Ended::No);
            }
            thread::sleep(BETWEEN_LOOKS);
        }
        Ok(Ended::Yes)
    }

    /// Leads the pointer of the user to a part of the display it is on.
    pub fn point(&self, to: Spot) -> Result<()> {
        let from = self.fingers.pointer();
        let display = self.around.display_at(from).ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        let at = to.on(display);
        let way: f64 = (at.x - from.x).hypot(at.y - from.y);
        let seconds = (0.15 + way / 3200.0).min(0.45);
        self.fingers.glide(at, seconds, self.arbiter.epoch())
    }

    /// Puts the window of this app there, or that of the one the user is in. In words for the user.
    pub fn arrange(&self, app: Option<&str>, here: Option<&App>, to: Area) -> Result<String> {
        let front = || self.apps.front().filter(|front| front.pid != self.own_pid && !is_own(front.pid)).or_else(|| here.cloned());
        let may = |app: App| if self.is_out_of_reach(&app) { Err(Problem::about(ErrorCode::BlockedByRule, &app.name)) } else { Ok(app) };
        let app = match app {
            None => may(front().ok_or_else(|| Problem::new(ErrorCode::TargetGone))?)?,
            Some(name) => {
                let (id, ..) = self.installed(name).ok_or_else(|| Problem::about(ErrorCode::AppNotFound, name))?;
                match self.apps.running().into_iter().find(|app| app.id == id) {
                    Some(there) => may(there)?,
                    // Asked before it is opened. A number that no program has stands for one that does not run.
                    None => {
                        may(App { pid: 0, id: id.clone(), name: name.into() })?;
                        may(self.apps.open(&id)?)?
                    }
                }
            }
        };
        self.apps.activate(&app)?;
        self.arbiter.wait_until_clear()?;
        let fits = self.apps.arrange(&app, to)?;
        let place = match to {
            Area::Fill => "fills the screen",
            Area::FullScreen => "is in full screen",
            Area::Middle => "is in the middle of the screen",
            Area::Left => "is on the left half of the screen",
            Area::Right => "is on the right half of the screen",
            Area::Top => "is on the top half of the screen",
            Area::Bottom => "is on the bottom half of the screen",
            Area::TopLeft => "is at the top left",
            Area::TopRight => "is at the top right",
            Area::BottomLeft => "is at the bottom left",
            Area::BottomRight => "is at the bottom right",
        };
        Ok(if fits { format!("{} {place}.", app.name) } else { format!("{} {place}, as far as its window can be resized.", app.name) })
    }

    /// The browser in front, once it shows a page with these words in its title. After a while whatever it shows is taken.
    pub fn wait_for_page(&self, title: &str, stop: StopToken) -> Result<Option<App>> {
        let end = Instant::now() + PAGE_COMES;
        loop {
            self.signal.check(stop)?;
            let browser = self.apps.front().filter(|app| Group::of(&app.id.0) == Some(Group::Browser));
            let is_there = |app: &App| {
                let window = self.reader.read(app, LIMITS).ok().and_then(|tree| tree.window);
                window.is_some_and(|window| window.title.to_lowercase().contains(title))
            };
            if browser.as_ref().is_some_and(is_there) || Instant::now() >= end {
                return Ok(browser);
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// The film file that is open in this player.
    pub fn film_in(&self, app: &App) -> Option<PathBuf> {
        let may_look = self.allowance.permissions.may_control(&app.id) && Group::of(&app.id.0) != Some(Group::Browser) && !self.is_closed(app);
        self.reader.document(app).filter(|_| may_look).filter(|path| path.is_file())
    }

    /// All that the page in front says. With the permission for this app, and never next to a password vault.
    /// A page that is still on its way, or that the browser has not listed yet, is waited for.
    pub fn page_text(&self, app: &App, stop: StopToken) -> Result<String> {
        if !self.may_control(app) {
            return Err(Problem::about(ErrorCode::ControlNotAllowed, &app.name));
        }
        if self.is_closed(app) || self.vault_now(app) == Vault::InFront {
            return Err(Problem::new(ErrorCode::VaultInFront));
        }
        self.wake(app, stop)?;
        let scene = self.read(app)?;
        let scene_closed = scene.is_closed;
        if (scene.is_loading() || scene.is_cut_off()) && self.calm(app, scene, stop)?.is_cut_off() {
            return Err(Problem::new(ErrorCode::TargetGone).because("the browser could not reach the page"));
        }
        if scene_closed {
            return Ok(crate::sign_ins::CLOSED.into());
        }
        // What came while it was waited for may be a vault.
        if self.vault_now(app) == Vault::InFront {
            return Err(Problem::new(ErrorCode::VaultInFront));
        }
        let text = self.reader.page_text(app)?.filter(|text| !text.trim().is_empty());
        let text = text.ok_or_else(|| Problem::new(ErrorCode::TargetGone).because("no text in the page"))?;
        // A code may have been typed while the page was read.
        Ok(if self.read(app)?.is_closed { crate::sign_ins::CLOSED.into() } else { text })
    }

    /// An app that has just started shows its window before it tells what is in it. Waits until it does, and until that stays the same for a moment.
    pub(crate) fn fills(&self, app: &App, mut scene: Scene, has_nothing: &dyn Fn(&Scene) -> bool, stop: StopToken) -> Result<Scene> {
        let start = Instant::now();
        while start.elapsed() < LISTS_LATE {
            self.signal.check(stop)?;
            thread::sleep(Duration::from_millis(60));
            let before = scene.tree.elements.len();
            scene = self.read(app)?;
            if !has_nothing(&scene) && scene.tree.elements.len() == before {
                break;
            }
        }
        Ok(scene)
    }

    /// The first change is not the end of it: a page comes up piece by piece. Whoever judges it too early takes it for empty, and
    /// loads it again. So a browser is looked at until its page is there and stays the same, or until that has taken too long.
    pub fn calm(&self, app: &App, scene: Scene, stop: StopToken) -> Result<Scene> {
        if Group::of(&scene.tree.app.id.0) != Some(Group::Browser) {
            return Ok(scene);
        }
        let start = Instant::now();
        let about = |scene: &Scene| (scene.whereabouts(), scene.tree.elements.iter().filter(|element| element.in_page).count());
        let (mut scene, mut quiet) = (scene, 0);
        // After a break in the connection the browser tries again by itself.
        let is_coming = |scene: &Scene| scene.is_loading() || scene.is_cut_off();
        // Another page: what the browser tells about it comes later than its title, and in pieces.
        let mut is_new = false;
        loop {
            let before = about(&scene);
            let next = Instant::now() + BETWEEN_LOOKS;
            while Instant::now() < next {
                self.signal.check(stop)?;
                thread::sleep(Duration::from_millis(10));
            }
            scene = match self.read(app) {
                Ok(now) => now,
                // What was read before must not go on: a picture of the vault would be taken for it.
                Err(problem) if problem.code == ErrorCode::VaultInFront => return Err(problem),
                Err(_) => return Ok(scene),
            };
            let after = about(&scene);
            is_new |= after.0 != before.0 || after.1.abs_diff(before.1) > MANY_NEW;
            quiet = if after.0 == before.0 && after.1.abs_diff(before.1) <= 3 && !is_coming(&scene) { quiet + 1 } else { 0 };
            let most = if is_coming(&scene) && !scene.is_only_drawn() { PAGE_LOADS } else { GETS_CALM };
            if quiet >= if is_new { 3 } else { 1 } || start.elapsed() > most {
                return Ok(scene);
            }
        }
    }

    /// Wakes it without waiting.
    pub(crate) fn stir(&self, app: &App) {
        if !self.is_closed(app) {
            self.reader.wake(app);
        }
    }

    /// Before the first look at an app. A browser shows what is in its page only after it was asked for it.
    pub fn wake(&self, app: &App, stop: StopToken) -> Result<()> {
        if self.is_closed(app) || !self.reader.wake(app) {
            return Ok(());
        }
        let end = Instant::now() + WAKES_UP;
        let is_there = || match self.reader.read(app, LIMITS) {
            Ok(tree) => tree.elements.iter().any(|element| element.in_page),
            Err(problem) => problem.code == ErrorCode::VaultInFront,
        };
        while Instant::now() < end && !is_there() {
            self.signal.check(stop)?;
            thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn moment(&self, work: &Work, scene: &Scene, action: &Action) -> Moment {
        let target = scene.targets(action).ok().and_then(|(element, _)| element);
        let address = match action {
            Action::Type { text, .. } => text.trim().to_string(),
            _ => target.and_then(|element| element.value.clone()).unwrap_or_default(),
        };
        let opens = if let Action::OpenApp(name) = action { self.installed(name) } else { None };
        let (id, name) = opens.as_ref().map_or((&scene.tree.app.id, &scene.tree.app.name), |(id, name, _)| (id, name));
        let clipboard = self.around.clipboard();
        let there = target.map(|target| scene.known_there(target)).unwrap_or_default();
        let mut known = format!("{}\n{there}", work.by_user);
        // "Tetris game" after "play Tetris": words that everybody searches with tell nobody anything about the user.
        let is_search = |text: &str| !helios_actions::words::is_address(text) && text.split_whitespace().count() <= 8;
        let (only_where, rest) = match action {
            Action::Type { text, .. } => {
                let part = crate::sites::only_where(text).unwrap_or_default();
                (part, if part.is_empty() { text.clone() } else { text.replace(part, "") })
            }
            _ => ("", String::new()),
        };
        known += &format!("\n{only_where}");
        if matches!(action, Action::Type { .. }) && is_search(&rest) && target.is_some_and(|field| leads_somewhere(&scene.tree.app, field)) {
            known += SEARCH_WORDS;
        }
        // Only in the line of the browser itself, and only in place of what stands there. In a field of a page the same text goes to that page.
        let is_line = target.is_some_and(|field| {
            field.role == Role::Field
                && !field.in_page
                && Group::of(&scene.tree.app.id.0) == Some(Group::Browser)
                && scene.tree.window.as_ref().is_some_and(|window| !window.is_dialog)
        });
        let is_whole = match action {
            Action::Type { replace, .. } => *replace || target.is_some_and(|field| field.value.as_deref().unwrap_or_default().is_empty()),
            _ => true,
        };
        let is_wanted = is_line && is_whole && crate::sites::is_wanted(&address, &work.by_user, scene.page_in_front(), &work.private, &work.written);
        if is_wanted && matches!(action, Action::Type { .. }) {
            known += &format!("\n{address}");
        }
        // The user's own text, back into the very field it came from: whoever reads it there has had it before. `write` looks at all of this once more.
        let goes_back = work.restores.as_ref().is_some_and(|old| {
            matches!(action, Action::Type { text, replace: true, .. } if text == old.before())
                && old.is_window(scene)
                && old.is_place(scene)
                && target.is_some_and(|field| old.is_field(field))
        });
        if let (true, Action::Type { text, .. }) = (goes_back, action) {
            known += &format!("\n{text}");
        }
        let carries_private = match action {
            // Together with what stands there already: a word in two halves is still the word.
            Action::Type { text, .. } if text.trim().chars().count() == 1 => !work.private.is_empty(),
            Action::Type { text, replace, .. } => {
                let old = target.and_then(|target| target.value.as_deref()).filter(|_| !replace).unwrap_or_default();
                {
                    let mut before = work.written.clone();
                    before.add(old); // the task may have put it there, and its end may be the beginning of a word
                    work.private.is_completed(text, &before, &known) || !work.private.words_in(&format!("{old}{text}"), &known).is_empty()
                }
            }
            // A letter alone says nothing about the word it belongs to.
            Action::Press { keys, .. } if keys.key.chars().count() == 1 && !keys.cmd && !keys.ctrl => !work.private.is_empty(),
            // Nobody knows where a copied text comes from.
            _ => clipboard.as_deref().is_some_and(|text| !Private::unknown().words_in(text, &known).is_empty()),
        };
        Moment {
            carries_private,
            clipboard,
            is_secret_typed: self.around.is_secret_typed(),
            is_english: self.around.is_english(),
            is_expected_app: work.used.contains(id)
                || crate::tools::is_named(name, &work.by_user)
                || crate::looks::apps_for(&work.by_user).contains(&name.as_str()),
            wants_look: crate::looks::wants_dark_or_light(&work.by_user),
            has_typed_here: work.typed.contains(&work.window(scene)),
            is_known_address: is_wanted
                || is_line && is_whole && work.may_go.as_deref() == Some(address.as_str())
                || is_line && crate::sites::is_own_list(&address)
                || crate::tools::may_open(&address, &work.by_user, work.has_read_outside)
                || crate::sites::is_named_home(&address, &work.by_user),
            opens: opens.map(|(id, _, path)| (id, path)),
            own_pid: self.own_pid,
        }
    }

    fn installed(&self, name: &str) -> Option<(AppId, String, PathBuf)> {
        self.apps.installed().into_iter().find(|(_, app, _)| app == name)
    }

    /// `scene` is what the model saw. `epoch` is from the moment it was read.
    pub fn act(&self, work: &mut Work, scene: Scene, step: &Step, epoch: Epoch, stop: StopToken) -> Result<Outcome> {
        self.act_unless(work, scene, step, (epoch, stop), &|_, _, _| false)
    }

    /// `has_doubts` says of an app, the names of what would be pressed there and what stands beside it whether the user should rather be
    /// asked. It hears only of what the rules know nothing bad of.
    pub fn act_unless(&self, work: &mut Work, scene: Scene, step: &Step, now: (Epoch, StopToken), has_doubts: &HasDoubts) -> Result<Outcome> {
        work.has_doubts = false;
        work.raised.set(None);
        let mut outcome = self.act_once(work, scene, step, now, has_doubts);
        work.has_doubts = false;
        work.in_window.set(None);
        let after = outcome.as_ref().ok().map(|outcome| &outcome.scene);
        self.remember(work, &step.action, after, outcome.is_ok() && self.arbiter.epoch() == now.0);
        // Whoever goes on reads the app as it is, with the active window first.
        if let Ok(outcome) = &mut outcome {
            outcome.scene.turn_home();
        }
        outcome
    }

    /// Keeps what may be taken back. `is_whole`: nothing has broken off, and nobody has come in between.
    fn remember(&self, work: &mut Work, action: &Action, now: Option<&Scene>, is_whole: bool) {
        let (typing, acted) = (work.typing.take(), work.acted.take());
        if work.is_for_program || work.restores.is_some() {
            return;
        }
        if let Some(typing) = typing {
            self.typed_over.settle(&*self.reader, typing, now, is_whole);
        }
        match acted {
            Some(true) => self.typed_over.sent(work.app.clone()),
            Some(false) if !matches!(action, Action::Type { .. } | Action::Hover(_) | Action::Scroll { .. } | Action::Look(_) | Action::Wait { .. }) => {
                self.typed_over.did_something_else()
            }
            _ => {}
        }
    }

    fn act_once(&self, work: &mut Work, mut scene: Scene, step: &Step, (epoch, stop): (Epoch, StopToken), has_doubts: &HasDoubts) -> Result<Outcome> {
        self.signal.check(stop)?;
        // A control in a window beside the active one is judged and reached there. Keys and the menu bar go to the active window.
        let windows: Vec<_> = elsewhere::named(&step.action).into_iter().map(|id| scene.window_of(id)).collect();
        if windows.windows(2).any(|pair| pair[0] != pair[1]) {
            return Ok(refused(scene, TWO_WINDOWS));
        }
        if let Some(Some(window)) = windows.first()
            && !scene.turn(*window)
        {
            return Ok(refused(scene, "that window cannot be read now. Look again."));
        }
        let lane = self.where_it_lands(work, &scene, step);
        let step = lane.as_ref().unwrap_or(step);
        let named = self.by_names(&scene, step);
        let step = named.as_ref().unwrap_or(step);
        let action = &step.action;
        if self.approvals.is_open() {
            return Err(Problem::new(ErrorCode::Stopped)); // nothing moves while the user is being asked
        }
        if scene.is_name_out_of_sight(action) {
            return Ok(refused(scene, OUT_OF_SIGHT));
        }
        if scene.is_closed && !matches!(action, Action::OpenApp(_)) {
            return Ok(closed(scene));
        }
        if let Action::OpenApp(name) = action
            && self.installed(name).is_none()
        {
            return Ok(refused(scene, Problem::about(ErrorCode::AppNotFound, name).message()));
        }
        // A model likes to invent the name a file ought to have. Nobody is asked about something that is not there.
        if let Action::OpenPath(path) = action
            && !crate::scene::home(path).exists()
        {
            return Ok(refused(scene, NO_SUCH_PATH));
        }
        // What lies there in a picture of the whole screen may belong to another app. Then that one's rules count.
        scene = match self.elsewhere(work, scene, step, (epoch, stop), has_doubts)? {
            elsewhere::Where::Done(outcome) => return Ok(*outcome),
            elsewhere::Where::Here(scene) => *scene,
        };
        if let Err(why) = self.aim(&mut scene, action) {
            return Ok(refused(scene, why));
        }
        let (first, looked_at) = self.weigh(work, &scene, action, has_doubts)?;
        #[cfg(debug_assertions)]
        if first.rule == "not sure" {
            tell_what_differs(&scene, &scene, action);
        }
        self.signal.check(stop)?;
        let mut epoch = epoch;
        // A yes for the whole task was not about what stands there in one moment.
        let mut is_for_task = false;
        match first.level {
            Level::Low => {}
            Level::Never => return Ok(refused(scene, never(&first))),
            Level::Ask if is_forbidden(work, &scene, action, &first) => return Ok(refused(scene, NOT_WANTED)),
            Level::Ask => {
                match self.agreed_to(work, self.request(work, &scene, action, first), stop) {
                    Ok(for_task) => is_for_task = for_task,
                    Err(why) => return Ok(declined(scene, why)),
                }
                self.signal.check(stop)?;
                epoch = self.arbiter.epoch(); // the user has just been here, and everything is read anew below
                if let Err(why) = point::looks_the_same(&scene, Instant::now()) {
                    return Ok(refused(scene, why));
                }
            }
        }
        self.show_where(&scene, action, epoch, stop)?;
        // Now what is there in this very moment. A second time if the app had to be brought to the front for it.
        let mut has_come_up = false;
        let (now, action, front) = loop {
            let mut now = if matches!(action, Action::OpenApp(_) | Action::OpenPath(_)) {
                self.read(&work.app).unwrap_or_else(|_| Scene::new(scene.tree.clone()))
            } else {
                self.again(work, &scene)?
            };
            // It may have been filled since, also while a card was open.
            if now.is_closed && !matches!(action, Action::OpenApp(_)) {
                return Ok(closed(now));
            }
            if let Err(why) = self.aim_again(&scene, &mut now) {
                return Ok(refused(now, why));
            }
            let Some(action) = moved(&scene, &now, action) else {
                #[cfg(debug_assertions)]
                tell_what_differs(&scene, &now, action);
                return Ok(refused(now, "the screen changed. Look at it again."));
            };
            if now.is_name_out_of_sight(&action) {
                return Ok(refused(now, OUT_OF_SIGHT)); // it was scrolled while a card was open
            }
            let second = self.judge(work, &now, &action)?;
            // The user has said yes to what stood on the screen then, and not to what stands there now.
            // One for the whole task was for this kind of thing, in this app and on this site. The page may be another one by now.
            let is_same_scope = || self.request(work, &scene, &step.action, first).covers(&self.request(work, &now, &action, second));
            let is_agreed = first.level != Level::Ask || is_for_task && is_same_scope() || now.agreed(&action) == scene.agreed(&step.action);
            if (second.level, second.category) != (first.level, first.category) || !is_agreed {
                let why = if is_agreed {
                    "what this does has changed meanwhile. Look at it again."
                } else {
                    "what the user agreed to looks different now. Look at it again."
                };
                return Ok(refused(now, why));
            }
            // A key presses whatever is marked for it or has the keyboard. By now that may be something else, also something without a
            // name, that nobody has looked at or said yes to.
            let names_none = matches!(action, Action::Press { .. } | Action::Keypad(_) | Action::Type { .. } | Action::Menu(_));
            // What has the keyboard may be the page itself, and in its title a clock may run. On everything else a time is part of the name.
            let is_page = now.targets(&action).is_ok_and(|(element, _)| element.is_some_and(|element| element.role == Role::Area));
            let called = |name: &String| if is_page { point::without_clock(name) } else { name.clone() };
            let all = |pressed: Vec<Pressed>| pressed.iter().map(|one| (one.names.iter().map(called).collect::<Vec<_>>(), one.does_much)).collect::<Vec<_>>();
            if names_none && all(self.pressed(work, &now, &action)?) != all(self.pressed(work, &scene, &step.action)?) {
                return Ok(refused(now, "the screen changed. Look at it again."));
            }
            if self
                .worth_a_look(work, &now, &action)?
                .is_some_and(|(names, _)| names.iter().any(|name| !looked_at.iter().any(|seen| called(seen) == called(name))))
            {
                return Ok(refused(now, "the screen changed. Look at it again."));
            }
            // Every tab has the same address field.
            if let Action::Type { on, .. } = &action
                && now.element(on).is_some_and(|field| !field.in_page && leads_somewhere(&work.app, field))
                && crate::screen::tab_place(&now) != crate::screen::tab_place(&scene)
            {
                return Ok(refused(now, "the screen changed. Look at it again."));
            }
            // A slow app may have taken the text of the first round only now.
            let value = |scene: &Scene, action: &Action| scene.targets(action).ok().and_then(|(element, _)| element?.value.clone());
            if has_come_up && matches!(action, Action::Type { .. }) && value(&now, &action) != value(&scene, &step.action) {
                return Ok(refused(now, "the screen changed. Look at it again."));
            }
            let front = self.apps.front().map(|front| front.pid);
            work.came_up.set(false);
            match self.carry_out(work, &now, &action, epoch, stop) {
                Ok(()) => {
                    work.acted = Some(matches!(first.category, Category::Send | Category::Submit));
                    break (now, action, front);
                }
                Err(_) if work.came_up.get() && !has_come_up => {
                    has_come_up = true;
                    self.show_where(&now, &action, epoch, stop)?; // it was covered before
                }
                Err(problem) if matches!(problem.code, ErrorCode::Stopped | ErrorCode::ControlNotAllowed | ErrorCode::SessionLocked) => return Err(problem),
                // Which look has refused is in words of our own, and belongs in the journal.
                Err(problem) if problem.detail.starts_with(CHECK) => return Ok(refused(now, format!("{} ({})", problem.message(), problem.detail))),
                Err(problem) => return Ok(refused(now, problem.message())),
            }
        };
        let dropped = match (&action, now.targets(&action)) {
            (Action::Drag { .. }, Ok((_, Some(end)))) => Scene::middle(end).map(|at| (at, end.visible.unwrap_or(end.frame))),
            (Action::DragAt { .. }, _) => now.landing.as_ref().map(|landing| (landing.at, landing.around())),
            _ => None,
        };
        if let (Some(cursor), Some((at, around))) = (&self.cursor, dropped) {
            let _ = cursor.lead(at, around); // the pointer is there already
        }
        let before = Seen::of(&now);
        let would_lie = now.would_lie(&action);
        work.used.insert(work.app.id.clone());
        let leaves_menu = now.tree.menu_is_open && now.targets(&action).is_ok_and(|(element, _)| element.is_some_and(|element| element.role == Role::MenuItem));
        let home = work.app.clone();
        let leads_away = |link: &Element| {
            link.role == Role::Link && link.in_page && link.leads_to.starts_with("http") && link.leads_to.split('#').next() != link.page.split('#').next()
        };
        let link = if let Action::Click(on) = &action { now.element(on) } else { None };
        work.leaves = link.filter(|link| leads_away(link)).map(|_| now.whereabouts());
        let mut outcome = self.look(work, &action, &step.expect, (&before, front, leaves_menu), stop);
        if let (Ok(outcome), Action::DragAt { .. } | Action::Drag { .. }) = (&mut outcome, &action) {
            // The disk knows better than any window whether a file has arrived.
            if self.have_arrived(&would_lie, stop)? {
                let folder = would_lie[0].parent().and_then(std::path::Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                (outcome.verdict, outcome.line) = (Verdict::Confirmed, format!("confirmed: it lies in \"{}\" now", helios_actions::text::clean(&folder)));
            } else if matches!(action, Action::DragAt { .. }) {
                self.weigh_drag(work, &now, outcome, stop)?;
            }
        }
        // What was pressed in one window may show in another one. Nothing is pressed twice by itself, and the model has to know that it may have worked.
        if let Ok(outcome) = &mut outcome
            && outcome.verdict == Verdict::NoEffect
            && matches!(action, Action::Click(_))
        {
            let moved_beside = Seen::of(&outcome.scene).others != before.others;
            outcome.line += if moved_beside {
                ". Something in another window has changed, though: look before you do it again"
            } else {
                ". It was pressed, and may have worked without showing it: press it again only if that could do no harm"
            };
        }
        if let (Ok(outcome), Action::Click(on)) = (&mut outcome, &action)
            && outcome.verdict == Verdict::Unexpected
            && outcome.scene.window == now.window
            && let Some(news) = now.element(on).and_then(|pressed| flipped(pressed, &outcome.scene))
        {
            (outcome.verdict, outcome.line) = (Verdict::Confirmed, format!("confirmed: {news}"));
        }
        if let (Ok(outcome), Action::Type { on, text, .. }) = (&mut outcome, &action)
            && matches!(outcome.verdict, Verdict::Confirmed | Verdict::Unexpected)
            && let Some(field) = now.element(on)
        {
            let holds_it = |element: &Element| {
                element.role == field.role && is_at(field, element) && element.value.as_deref().is_some_and(|value| value.contains(text.trim()))
            };
            if outcome.verdict == Verdict::Unexpected && outcome.scene.window == now.window && outcome.scene.tree.elements.iter().any(holds_it) {
                (outcome.verdict, outcome.line) = (Verdict::Confirmed, "confirmed: the text stands there now".into());
            }
            // Small models take what is written for sent.
            if matches!(Group::of(&work.app.id.0), Some(Group::Messaging | Group::Mail)) {
                outcome.line += ". It is only written and not sent yet";
            }
            if leads_somewhere(&work.app, field) {
                outcome.line += if text.ends_with('\n') { ". Helios has pressed return as well" } else { ONLY_WRITTEN };
            }
        }
        // Small models click a tab to close it, again and again.
        if let (Ok(outcome), Action::Click(on)) = (&mut outcome, &action)
            && now.element(on).is_some_and(|tab| tab.role == Role::Tab && !tab.in_page)
            && Group::of(&work.app.id.0) == Some(Group::Browser)
        {
            outcome.line += ONLY_SHOWN;
        }
        if self.arbiter.epoch() != epoch {
            // The user has taken over meanwhile. Whatever came to the front since then is theirs.
            work.app = home;
            outcome = outcome.and(Err(Problem::new(ErrorCode::Stopped)));
        }
        if let Some(cursor) = &self.cursor {
            cursor.show(Cursor::Thinking);
        }
        outcome
    }

    /// Before the last look at the window, so that nothing has time to change between that look and the press.
    /// A stop or the hand of the user ends the action on the way there.
    fn show_where(&self, scene: &Scene, action: &Action, epoch: Epoch, stop: StopToken) -> Result<()> {
        let Some(cursor) = &self.cursor else { return Ok(()) };
        // Keys and the menu bar have no place of their own.
        let element = if matches!(action, Action::Press { .. } | Action::Keypad(_) | Action::Menu(_)) {
            None
        } else {
            scene.targets(action).ok().and_then(|(element, _)| element)
        };
        let place = match &scene.spot {
            Some(spot) => Some((spot.at, spot.around())),
            None => element.and_then(|element| Some((Scene::middle(element)?, element.visible.unwrap_or(element.frame)))),
        };
        if let Some((at, around)) = place {
            // Behind another window it would point at something else.
            let is_under = || scene.is_turned() && self.reader.window_at(&scene.tree.app, at).is_none_or(|there| Some(there.mark) != scene.window);
            if self.around.owner_at(at) != Some(scene.tree.app.pid) || is_under() {
                return Ok(());
            }
            let seconds = cursor.lead(at, around);
            if (self.goes_along)() {
                // On its way through an open menu it would open others.
                self.fingers.glide(at, if scene.tree.menu_is_open { 0.0 } else { seconds }, epoch)?;
            } else {
                let end = Instant::now() + Duration::from_secs_f64(seconds);
                while Instant::now() < end && self.arbiter.epoch() == epoch {
                    self.signal.check(stop)?;
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        cursor.show(match action {
            Action::Type { .. } | Action::Keypad(_) | Action::Press { .. } => Cursor::Typing,
            Action::Wait { .. } => Cursor::Waiting,
            Action::Look(_) => Cursor::Observing,
            _ => Cursor::Clicking,
        });
        Ok(())
    }

    fn puts_back(&self) -> bool {
        !(self.goes_along)()
    }

    fn hit(&self, scene: &Scene, action: &Action) -> Result<Option<Element>> {
        if let Action::Menu(path) = action { self.reader.menu_item(&scene.tree.app, path) } else { Ok(None) }
    }

    /// The rules first, and then, for what they know nothing bad of, the second look. With the names of what would be pressed, except
    /// where everybody knows that it is harmless. Whatever was decided here, also by the user, was decided about these names only.
    fn weigh(&self, work: &mut Work, scene: &Scene, action: &Action, has_doubts: &HasDoubts) -> Result<(Assessment, Vec<String>)> {
        let first = self.judge(work, scene, action)?;
        let Some((names, around)) = self.worth_a_look(work, scene, action)? else { return Ok((first, vec![])) };
        if first.level != Level::Low || self.approvals.is_free() {
            return Ok((first, names));
        }
        work.has_doubts = has_doubts(&scene.tree.app.name, &names.join(" / "), &around);
        Ok((self.judge(work, scene, action)?, names))
    }

    fn pressed(&self, work: &Work, scene: &Scene, action: &Action) -> Result<Vec<Pressed>> {
        scene.pressed(action, self.hit(scene, action)?.as_ref(), &self.moment(work, scene, action))
    }

    fn worth_a_look(&self, work: &Work, scene: &Scene, action: &Action) -> Result<Option<(Vec<String>, String)>> {
        scene.worth_a_look(action, self.hit(scene, action)?.as_ref(), &self.moment(work, scene, action))
    }

    pub(crate) fn judge(&self, work: &Work, scene: &Scene, action: &Action) -> Result<Assessment> {
        let hit = self.hit(scene, action)?;
        let assessment = scene.assess(action, hit.as_ref(), &self.moment(work, scene, action))?;
        // Only looking around is never asked about.
        let acts = !matches!(action, Action::Look(_) | Action::Wait { .. } | Action::Hover(_) | Action::Scroll { .. });
        let is_asked = acts && self.approvals.asks_always();
        Ok(match assessment.level {
            Level::Low if is_asked => Assessment { level: Level::Ask, rule: EVERY_STEP, ..assessment },
            Level::Low if acts && work.has_doubts => Assessment { level: Level::Ask, category: Category::Unknown, rule: DOUBTS, ..assessment },
            _ => assessment,
        })
    }

    /// Asks the user, and remembers what they have said. Whether the yes is for the whole task, or why not.
    pub(crate) fn agreed_to(&self, work: &mut Work, request: Request, stop: StopToken) -> std::result::Result<bool, &'static str> {
        let category = request.category();
        let refusal = (work.app.id.clone(), category, work.by_user.len());
        if work.refused.contains(&refusal) {
            return Err("the user has said no to this already. Do not try it again, and answer");
        }
        work.has_asked = true;
        match self.approvals.ask(request, stop) {
            Answer::Once => {
                work.agreed_to_also |= work.also.is_some();
                Ok(false)
            }
            Answer::ForTask => Ok(true),
            // The card was taken away before anybody had answered it, such as by a program that waits no longer. That is no word of the user.
            Answer::No if self.signal.is_tripped(stop) => Err("this was ended before the user had answered"),
            // A no to one harmless step says nothing about the next one.
            Answer::No if category == Category::Nothing => Err("the user said no to this step. Try another way, or answer"),
            // Only a door can be answered so, and `ask` is never one.
            Answer::No | Answer::UntilQuit => {
                work.refused.push(refusal);
                Err("the user said no to this")
            }
            Answer::Instead(words) => {
                work.heard(&words);
                Err("the user wants something else instead")
            }
            Answer::Expired => {
                self.arbiter.hold(helios_core::Hold::Button);
                Err("the user did not answer")
            }
        }
    }

    /// The same window as before. A different one is a different screen.
    fn again(&self, work: &Work, before: &Scene) -> Result<Scene> {
        let mut now = self.read(&work.app)?;
        // One beside the active window is looked for by which one it is, never by what it is called. By now it may be the active one.
        let is_there = !before.is_turned() || before.window.is_some_and(|window| now.turn(window));
        if !is_there || !point::is_same_screen(before, &now) {
            let tree = helios_platform::Tree { elements: vec![], beside: vec![], ..now.tree };
            return Ok(Scene { window: now.window, is_closed: now.is_closed, ..Scene::new(tree) }); // nothing in it is what was meant
        }
        Ok(now)
    }

    pub(crate) fn request(&self, work: &Work, scene: &Scene, action: &Action, assessment: Assessment) -> Request {
        let (element, end) = scene.targets(action).unwrap_or((None, None));
        let mut facts = vec![];
        let mut add = |name, value: String| facts.extend(Some(value).filter(|value| !value.trim().is_empty()).map(|value| Fact { name, value }));
        add("Then also", work.also.clone().unwrap_or_default());
        match action {
            Action::Keypad(text) => add("Keys", text.clone()),
            Action::Press { keys, times } => add("Keys", if *times > 1 { format!("{keys}, {times} times") } else { keys.to_string() }),
            Action::Menu(path) => add("Menu", path.join(" > ")),
            Action::OpenPath(path) => add("Opens", path.clone()),
            Action::OpenApp(name) => add("Opens", name.clone()),
            Action::ClickAt { .. } => add("Place", scene.spot.as_ref().map(|spot| scene.place_in_words(spot)).unwrap_or_default()),
            Action::DragAt { .. } => {
                add("Does", if scene.moves_window { "moves the window" } else { "drags it to another place" }.into());
                let words = |spot: &Option<crate::scene::Spot>| spot.as_ref().map(|spot| scene.place_in_words(spot)).unwrap_or_default();
                add("From", words(&scene.spot));
                add("To", words(&scene.landing));
            }
            Action::Drag { .. } => add("Does", "drags it to another place".into()),
            Action::DoubleClick(_) => add("Does", "clicks it twice, which opens it".into()),
            Action::RightClick(_) => add("Does", "opens its menu".into()),
            _ => {}
        }
        if let Some(element) = element {
            let name = match element.role {
                Role::Button => "Button",
                Role::Link => "Link",
                Role::Field | Role::TextArea | Role::SecureField => "Field",
                _ => "Item",
            };
            add(name, element.label.clone());
            add("Also called", element.names.join(", "));
            add("Leads to", element.leads_to.clone());
        }
        if let Some(end) = end {
            let folder = scene.goes_to(action).map(|path| format!(" ({})", path.trim_end_matches('/'))).unwrap_or_default();
            add("Goes to", if end.label.trim().is_empty() && folder.is_empty() { "a place without a name".into() } else { format!("{}{folder}", end.label) });
        }
        if matches!(action, Action::Press { .. } | Action::Keypad(_))
            && let Some(button) = &scene.tree.default_button
        {
            add("Presses", button.clone());
        }
        if !matches!(action, Action::OpenApp(_)) {
            add("Window", scene.tree.window.as_ref().map(|window| window.title.clone()).unwrap_or_default());
        }
        let in_web_page = element.is_some_and(|element| element.in_page);
        let host = element.map(|element| element.page.as_str()).and_then(|page| page.strip_prefix("https://"));
        let host = host.and_then(|rest| rest.split(['/', '?', '#']).next()).filter(|host| !host.is_empty() && !host.contains(['@', ':']));
        // It is about the app that would be opened, and a yes for the task holds for that one. Not for the one that happens to be in front.
        let opens = if let Action::OpenApp(name) = action { self.installed(name).map(|(id, name, _)| (id, name)) } else { None };
        let (app, app_name) = opens.unwrap_or_else(|| (scene.tree.app.id.clone(), scene.tree.app.name.clone()));
        Request {
            task: work.task.clone(),
            assessment,
            app,
            app_name,
            in_web_page,
            host: host.map(String::from),
            facts,
            typed: if let Action::Type { text, .. } = action { Some(text.clone()) } else { None },
        }
    }

    // Doing

    fn carry_out(&self, work: &mut Work, scene: &Scene, action: &Action, epoch: Epoch, stop: StopToken) -> Result<()> {
        // A pause or the user's hand on the mouse counts for every way of acting, not only for the mouse of Helios.
        let check =
            || if self.arbiter.epoch() == epoch && self.arbiter.current().is_none() { self.signal.check(stop) } else { Err(Problem::new(ErrorCode::Stopped)) };
        check()?;
        let gone = || Problem::new(ErrorCode::TargetGone);
        let (element, end) = scene.targets(action)?;
        let can = |element: &Element, wanted: Native| element.actions.contains(&wanted);
        work.in_window.set(in_window(scene, action));
        // Its menu is listed with the active window, so a window has to be that one before a menu of it is opened.
        if scene.is_turned() && matches!(action, Action::RightClick(_)) {
            self.window_to_front(work, None)?;
        }
        match action {
            Action::Click(_) => {
                let element = element.ok_or_else(gone)?;
                if self.is_clicked_for_real(work, scene, action)
                    && let Some(at) = self.stands_free(work, element)?
                {
                    return self.fingers.click(at, false, 1, self.puts_back(), epoch);
                }
                check()?;
                // A mere word of a page listens to nothing itself: the click is for whatever lies there by now. Only if that is known to be this word.
                if element.in_page && matches!(element.role, Role::Text | Role::Heading) && !can(element, Native::Press) {
                    let at = self.place(work, element)?;
                    let found = self.reader.at_surely(&work.app, at)?;
                    if !found.as_ref().is_some_and(|found| is_this_word(element, found)) {
                        #[cfg(debug_assertions)]
                        if std::env::var_os("HELIOS_KEEP_TURNS").is_some() {
                            let show = |one: &Element| {
                                format!(
                                    "{:?} {:?} names {:?} leads {:?} page {:?} sure {} file {} {:?} visible {:?}",
                                    one.role,
                                    one.label,
                                    one.names,
                                    one.leads_to,
                                    one.page,
                                    one.is_sure,
                                    one.file.is_some(),
                                    one.frame,
                                    one.visible
                                )
                            };
                            eprintln!("not this word: {}\n  at {at:?} lies {:?}", show(element), found.as_ref().map(show));
                        }
                        return Err(Problem::new(ErrorCode::TargetChanged));
                    }
                }
                match [Native::Press, Native::Pick].into_iter().find(|wanted| can(element, *wanted)) {
                    Some(native) => self.reader.perform(element, native),
                    None if matches!(element.role, Role::Row | Role::Field | Role::TextArea | Role::SecureField) => {
                        self.reader.set(element, Value::Flag(true)).or_else(|_| self.click(work, element, false, 1, epoch))
                    }
                    None => self.click(work, element, false, 1, epoch),
                }
            }
            Action::DoubleClick(_) => {
                let element = element.ok_or_else(gone)?;
                if can(element, Native::Open) { self.reader.perform(element, Native::Open) } else { self.click(work, element, false, 2, epoch) }
            }
            Action::RightClick(_) => {
                let element = element.ok_or_else(gone)?;
                if can(element, Native::ShowMenu) {
                    self.reader.perform(element, Native::ShowMenu)?
                } else {
                    self.click(work, element, true, 1, epoch)?
                }
                thread::sleep(Duration::from_millis(80));
                self.reader.notice_menu(&work.app, Scene::middle(element).ok_or_else(gone)?);
                Ok(())
            }
            Action::Type { text, replace, .. } => {
                // Before it, because it may break off in the middle.
                work.written.add(text);
                work.typed.insert(work.window(scene));
                let element = element.ok_or_else(gone)?;
                // A second round, after the app had to be brought to the front, keeps what stood there before the first.
                if work.typing.is_none() && work.restores.is_none() && !work.is_for_program {
                    work.typing = Some(self.typed_over.begin(&*self.reader, scene, element, (text, *replace)));
                }
                self.write(work, element, text, *replace, epoch, stop)?;
                Ok(())
            }
            Action::Keypad(text) => {
                work.written.add(text);
                self.to_front(work, None)?;
                self.fingers.write(text, epoch)
            }
            Action::Press { keys, times } => {
                self.to_front(work, None)?;
                self.fingers.press(keys, *times, epoch)
            }
            Action::Scroll { to, pages, .. } => {
                let element = element.ok_or_else(gone)?;
                let page = match to {
                    helios_actions::Side::Down => Some(Native::ScrollPageDown),
                    helios_actions::Side::Up => Some(Native::ScrollPageUp),
                    _ => None,
                };
                // The system knows only whole pages, so less than one is turned with the wheel.
                if let Some(page) = page.filter(|page| *pages != crate::screen::A_BIT && can(element, *page)) {
                    return (0..*pages).try_for_each(|_| check().and_then(|()| self.reader.perform(element, page)));
                }
                let at = self.place(work, element)?;
                // A page is what can be seen. The list itself may be a hundred times as long.
                let seen = element.visible.unwrap_or(element.frame);
                let size = if matches!(to, helios_actions::Side::Up | helios_actions::Side::Down) { seen.height } else { seen.width };
                let pages = if *pages == crate::screen::A_BIT { 0.3125 } else { f64::from(*pages) };
                self.fingers.scroll(at, *to, size * 0.8 * pages, self.puts_back(), epoch)
            }
            Action::Drag { .. } => {
                let (element, end) = (element.ok_or_else(gone)?, end.ok_or_else(gone)?);
                // Never the rest of a row whose name cannot be seen: `is_name_out_of_sight` has refused that.
                let named = |one| scene.name_in_row(one).unwrap_or(one);
                let (from, mut to) = (self.place(work, named(element))?, self.place(work, named(end))?);
                // In a list that is put in order, something goes between two rows and not onto one. Onto a folder it goes inside.
                let puts_in_order = element.role == Role::Row && end.role == Role::Row && element.around == end.around && scene.file_of(end).is_none();
                if puts_in_order && let Some(row) = end.visible {
                    to.y = if from.y > to.y { row.y + 2.0 } else { row.y + row.height - 2.0 };
                }
                let may_drop = || self.lands_in(work, end, to).is_ok();
                if let Err(why) = self.lands_in(work, end, to) {
                    return Err(refuses(why));
                }
                self.fingers.drag(from, to, self.puts_back(), false, epoch, &may_drop)
            }
            Action::Hover(_) => {
                let at = self.place(work, element.ok_or_else(gone)?)?;
                self.fingers.hover(at, epoch)
            }
            Action::Menu(path) => {
                let item = self.reader.menu_item(&work.app, path)?.ok_or_else(gone)?;
                if item.states.contains(&State::Disabled) {
                    return Err(Problem::new(ErrorCode::TargetGone));
                }
                self.reader.perform(&item, Native::Press)
            }
            Action::OpenApp(name) => {
                let (id, ..) = self.installed(name).ok_or_else(|| Problem::about(ErrorCode::AppNotFound, name))?;
                work.app = self.apps.open(&id)?;
                Ok(())
            }
            Action::OpenPath(path) => {
                let path = path.strip_prefix("~/").and_then(|rest| Some(std::env::home_dir()?.join(rest))).unwrap_or_else(|| PathBuf::from(path));
                self.apps.open_file(&path)?;
                Ok(())
            }
            Action::Wait { .. } | Action::Look(_) => Ok(()),
            Action::ClickAt { .. } => self.click_spot(work, scene, epoch),
            Action::DragAt { to, .. } => self.drag_places(work, scene, *to, epoch),
            // `Seat::act` has found the places before it comes to this.
            Action::ClickSeen(_) | Action::KeepClicking { .. } | Action::DragSeen { .. } => Err(Problem::new(ErrorCode::Unsupported)),
        }
    }

    /// Nothing may be pressed in a window that has only just come up: what is in it is read and judged once more. `act` does that
    /// when it finds `came_up`.
    fn to_front(&self, work: &Work, at: Option<Point>) -> Result<()> {
        if self.apps.front().is_some_and(|front| front.pid == work.app.pid) {
            return self.window_to_front(work, at);
        }
        self.apps.activate(&work.app)?;
        // An app is in front a moment before its windows are.
        let end = Instant::now() + COMES_UP;
        while at.is_some_and(|at| self.around.owner_at(at) != Some(work.app.pid)) && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
        work.came_up.set(true);
        Err(refuses("check: the app had to be brought to the front first"))
    }

    /// Real clicks and keys go to whatever window lies or listens there. So a window beside the active one is raised before them, and no window of the
    /// app may lie over the place. A panel that floats does not become the active one: a click may reach it, and keys may not.
    fn window_to_front(&self, work: &Work, at: Option<Point>) -> Result<()> {
        let Some((window, is_beside)) = work.in_window.get() else { return Ok(()) };
        let there = at.and_then(|at| self.reader.window_at(&work.app, at)).map(|there| there.mark);
        let is_covered = at.is_some() && there.is_some_and(|there| there != window);
        if !is_beside && !is_covered {
            return Ok(());
        }
        if work.raised.get() == Some(window) {
            return match at {
                Some(_) if there == Some(window) => Ok(()),
                Some(_) => Err(refuses("check: another window of the app lies over the place")),
                None => Err(refuses("check: that window does not take the keys")),
            };
        }
        if !self.reader.raise_window(&work.app, window) {
            return Err(refuses("check: that window cannot be brought forward"));
        }
        work.raised.set(Some(window));
        thread::sleep(RAISES);
        work.came_up.set(true);
        Err(refuses("check: the window had to be brought to the front first"))
    }

    /// Where the pointer has to go. Refused if another app would get the click: a question of the system may have come up.
    fn place(&self, work: &Work, element: &Element) -> Result<Point> {
        let at = Scene::middle(element).ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        self.free(work, at).or_else(|why| if self.lies_in_its_picker(work, element, at) { Ok(at) } else { Err(why) })
    }
    /// The window in which files are chosen is listed by the app and drawn by the system, so the place belongs to another program. It counts as the app's if that
    /// is the very program of the system, and if what it has at this place is just what the app has listed and still lists there.
    fn lies_in_its_picker(&self, work: &Work, element: &Element, at: Point) -> bool {
        let is_in_front = self.apps.front().is_some_and(|front| front.pid == work.app.pid);
        let Some(owner) = self.around.owner_at(at).filter(|owner| is_in_front && self.around.draws_file_pickers(*owner)) else { return false };
        let drawn_by = App { pid: owner, id: AppId(String::new()), name: String::new() };
        let lies_there = self.reader.at_surely(&drawn_by, at).ok().flatten();
        // The app and the system do not always call it the same kind of thing.
        let is_it = |found: &Element| is_the_same(element, found) || is_part_of(element, found) || found.label == element.label && is_at(element, found);
        lies_there.is_some_and(|found| is_it(&found)) && self.fresh(element).is_some_and(|now| is_the_same(element, &now) && is_at(element, &now))
    }
    fn free(&self, work: &Work, at: Point) -> Result<Point> {
        self.to_front(work, Some(at))?;
        match self.around.owner_at(at) {
            Some(pid) if pid == work.app.pid => Ok(at),
            Some(pid) if pid == self.own_pid => Err(refuses("check: a window of Helios lies over the place")),
            Some(_) => Err(refuses("check: another app owns the place")),
            None => Err(refuses("check: nobody can say whose the place is")),
        }
    }

    /// A track has its name twice: on its head with all the knobs, and on the lane where things are put. If something else lies on the one that was named,
    /// the other one of the same name is meant, if there is just one where it would land. This comes before everything else, so that the rules, the card
    /// and the hand all mean the same one.
    fn where_it_lands(&self, work: &Work, scene: &Scene, step: &Step) -> Option<Step> {
        let Action::Drag { from, to } = &step.action else { return None };
        let end = scene.element(to)?;
        let lands = |one: &Element| Scene::middle(one).is_some_and(|at| self.lands_in(work, one, at).is_ok());
        if end.label.trim().is_empty() || lands(end) {
            return None;
        }
        let facts = |one: &Element| (one.label.clone(), one.names.clone(), one.file.clone(), one.leads_to.clone(), one.in_page, one.page.clone(), one.is_sure);
        let is_twin = |id: &String| {
            id != to && scene.window_of(id).is_none() && scene.element(id).is_some_and(|one| one.is_sure && facts(one) == facts(end) && lands(one))
        };
        let mut twins = scene.choices().any.into_iter().filter(is_twin);
        let twin = twins.next().filter(|_| twins.next().is_none())?;
        Some(Step { action: Action::Drag { from: from.clone(), to: twin }, expect: step.expect.clone() })
    }

    /// Whether what is dropped at `at` lands in this control: it still stands there, and what lies at that place is the control
    /// itself or a mere part of it, like the words in a row.
    fn lands_in(&self, work: &Work, end: &Element, at: Point) -> std::result::Result<(), &'static str> {
        // Some apps say nothing about a place. Then the control itself has to do.
        let is_free = self.reader.at_surely(&work.app, at).is_ok_and(|found| found.is_none_or(|found| is_the_same(end, &found) || is_part_of(end, &found)));
        let stands = self.fresh(end).is_some_and(|now| is_the_same(end, &now) && is_at(end, &now));
        if self.around.owner_at(at) != Some(work.app.pid) {
            Err("check: another app owns the place it goes to")
        } else if !is_free {
            Err("check: something else lies where it goes")
        } else if !stands {
            Err("check: what it goes to no longer stands there")
        } else {
            Ok(())
        }
    }

    /// A button of an app itself, in the window in front. Some apps, such as GarageBand, say yes to a press by name and do nothing, and nobody can tell that from a
    /// press that worked and shows nothing. So it is clicked like a person would do it, and once: a second try could put two things into the basket.
    /// By name are pressed: what is in a page, where that is a click; the buttons of a browser; and what is not in front, so that it stays where it is.
    fn is_clicked_for_real(&self, work: &Work, scene: &Scene, action: &Action) -> bool {
        let Action::Click(on) = action else { return false };
        let is_in_front = || self.apps.front().is_some_and(|front| front.pid == work.app.pid);
        scene.element(on).is_some_and(|element| {
            matches!(element.role, Role::Button | Role::Popup | Role::Image)
                && !element.in_page
                && element.visible.is_some()
                && element.actions.contains(&Native::Press)
                && !scene.is_turned()
                && Group::of(&work.app.id.0) != Some(Group::Browser)
                && is_in_front()
        })
    }

    /// Where a real click hits just this control, in this very moment. A click goes to a place and not to a name, so what was judged has to be what lies there.
    /// An error if the app had to be brought to the front for it: then everything is looked at and judged anew.
    fn stands_free(&self, work: &Work, element: &Element) -> Result<Option<Point>> {
        match self.place(work, element) {
            Ok(at) => Ok(Some(at).filter(|at| self.lands_in(work, element, *at).is_ok())),
            Err(problem) if work.came_up.get() || problem.code == ErrorCode::Stopped => Err(problem),
            Err(_) => Ok(None),
        }
    }

    fn click(&self, work: &Work, element: &Element, right: bool, times: u8, epoch: Epoch) -> Result<()> {
        let at = self.place(work, element)?;
        self.fingers.click(at, right, times, self.puts_back(), epoch)
    }

    /// Puts the text in as a whole if the app takes it that way, otherwise types it. Without `replace` it comes after what is there.
    fn write(&self, work: &Work, element: &Element, text: &str, replace: bool, epoch: Epoch, stop: StopToken) -> Result<()> {
        let is_area = element.role == Role::TextArea;
        // An editor in a page shows a text that is put into it as a value, and the page never hears of it: it would be missing in what is sent. Browsers
        // tell such an editor and a plain field of several lines in the same words, so both are written into by keys, which every page notices.
        let by_keys = is_area && element.in_page;
        // In a field a line break is the return key. It comes last, or the rules have asked before.
        let (words, sends) = match text.strip_suffix('\n') {
            Some(words) if !is_area => (words, true),
            _ => (text, false),
        };
        if sends {
            self.to_front(work, None)?; // before anything is written, because everything begins anew after it
        }
        let old = element.value.clone().unwrap_or_default();
        let whole = if replace { words.to_string() } else { format!("{old}{words}") };
        // The user may have written on, or gone to another conversation, while a card was open. Asked right before anything is written over.
        let is_as_left = || match &work.restores {
            Some(old)
                if !(self.read(&work.app).is_ok_and(|scene| old.is_window(&scene) && old.is_place(&scene))
                    && self.reader.whole_text(element).is_some_and(|holds| old.is_untouched(&holds))) =>
            {
                Err(Problem::new(ErrorCode::TargetChanged))
            }
            _ => Ok(()),
        };
        is_as_left()?;
        // A value is told as one cut line. What is put back is compared as a whole, or a long text would be typed all over again.
        let stands_there = || {
            self.fresh(element).is_some_and(|now| now.value.is_some_and(|value| same_text(&value, &whole)))
                || work.restores.is_some() && self.reader.whole_text(element).is_some_and(|holds| holds == whole)
        };
        // Only a short value is known as a whole, and only then can something be put after it.
        let is_known = replace || old.chars().count() < helios_platform::tree::LONGEST_TEXT.min(150);
        let is_put_in = !by_keys && is_known && !words.contains('\n') | is_area && self.reader.set(element, Value::Text(whole.clone())).is_ok();
        // Some apps make something else of a text. Put after another one, it must not come a second time.
        let has_changed = || !replace && self.fresh(element).is_some_and(|now| !same_text(&now.value.unwrap_or_default(), &old));
        let mut is_set = is_put_in && (stands_there() || has_changed());
        // A slow app shows it a little later.
        let end = Instant::now() + SHOWS_TEXT;
        while is_put_in && !is_set && Instant::now() < end {
            self.signal.check(stop)?;
            thread::sleep(Duration::from_millis(20));
            is_set = stands_there() || has_changed();
        }
        if is_put_in && !is_set && self.fresh(element).is_none() {
            return Err(Problem::new(ErrorCode::TargetChanged)); // nobody can say whether it is there, and typed as well it might be there twice
        }
        if !is_set {
            // Typed key by key, a line break may be the return key. What is put back never presses that.
            if !by_keys && work.restores.is_some() && words.contains(['\n', '\r']) {
                return Err(Problem::new(ErrorCode::Unsupported));
            }
            self.to_front(work, None)?;
            self.reader.set(element, Value::Flag(true)).or_else(|_| self.click(work, element, false, 1, epoch))?;
            self.gets_keyboard(work, element, stop)?;
            let select = Combo::parse(if replace { "cmd+a" } else { "cmd+down" }).ok_or_else(|| Problem::new(ErrorCode::Unsupported))?;
            is_as_left()?;
            self.fingers.press(&select, 1, epoch)?;
            // With nothing to write over it, what is selected stays.
            if replace && words.is_empty() {
                self.still_there(work, element)?;
                self.fingers.press(&Combo::parse("delete").ok_or_else(|| Problem::new(ErrorCode::Unsupported))?, 1, epoch)?;
            }
            let new_line = Combo::parse("shift+return").filter(|_| by_keys);
            // In a page shift+return begins a new line everywhere, and return alone sends in many places.
            let words = words.replace("\r\n", "\n");
            let lines: Vec<&str> = if new_line.is_some() { words.split(['\n', '\r']).collect() } else { vec![&words] };
            for (number, line) in lines.into_iter().enumerate() {
                if let Some(new_line) = new_line.as_ref().filter(|_| number > 0) {
                    self.still_there(work, element)?;
                    self.fingers.press(new_line, 1, epoch)?;
                }
                let letters: Vec<char> = line.chars().collect();
                for piece in letters.chunks(PIECE) {
                    self.signal.check(stop)?;
                    self.still_there(work, element)?;
                    self.fingers.write(&piece.iter().collect::<String>(), epoch)?;
                }
            }
        }
        if sends {
            self.reader.set(element, Value::Flag(true))?;
            self.gets_keyboard(work, element, stop)?;
            self.fingers.press(&Combo::parse("return").ok_or_else(|| Problem::new(ErrorCode::Unsupported))?, 1, epoch)?;
        }
        Ok(())
    }

    /// It takes an app a moment to give the keyboard to a control.
    fn gets_keyboard(&self, work: &Work, element: &Element, stop: StopToken) -> Result<()> {
        let end = Instant::now() + GETS_KEYBOARD;
        loop {
            self.signal.check(stop)?;
            match self.still_there(work, element) {
                Err(_) if Instant::now() < end => thread::sleep(Duration::from_millis(10)),
                result => return result,
            }
        }
    }

    /// Another window may have taken the keyboard in the middle of a word.
    fn still_there(&self, work: &Work, element: &Element) -> Result<()> {
        let is_front = self.apps.front().is_some_and(|front| front.pid == work.app.pid);
        let has_keyboard = self.fresh(element).is_some_and(|now| now.states.contains(&State::Focused));
        if is_front && has_keyboard && !self.around.is_secret_typed() { Ok(()) } else { Err(Problem::new(ErrorCode::TargetChanged)) }
    }

    fn fresh(&self, element: &Element) -> Option<Element> {
        let mut now = self.reader.look_again(element)?;
        // Found at a place, words and pictures are told as "seen text". Asked about again, they say what they are: the very same thing.
        if element.role == Role::SeenText && matches!(now.role, Role::Text | Role::Heading | Role::Image) {
            now.role = Role::SeenText;
        }
        Some(now)
    }

    // Looking what has happened

    fn look(
        &self,
        work: &mut Work,
        action: &Action,
        expect: &str,
        (before, front, leaves_menu): (&Seen, Option<u32>, bool),
        stop: StopToken,
    ) -> Result<Outcome> {
        let start = Instant::now();
        let (waits, wanted) = match action {
            Action::Wait { seconds, text } => (Duration::from_secs(u64::from(*seconds)), text.as_str()),
            Action::OpenApp(_) | Action::OpenPath(_) => (Duration::from_secs(8), ""),
            _ => (Duration::ZERO, ""),
        };
        // A link that has only changed its colour has not led anywhere yet.
        let from = work.leaves.take();
        let waits = if from.is_some() { LINK_LEADS } else { waits };
        let looks_for = if work.is_unseen { 2 } else { LOOKS.len() };
        let mut looks = LOOKS.iter().take(looks_for).map(|time| Duration::from_millis(*time));
        loop {
            let next = looks.next().or_else(|| (start.elapsed() < waits).then(|| start.elapsed() + Duration::from_millis(250)));
            let Some(next) = next else { break };
            while start.elapsed() < next {
                self.signal.check(stop)?;
                thread::sleep(Duration::from_millis(10).min(next.saturating_sub(start.elapsed())));
            }
            self.follow(work, action, front);
            // A file comes up in any app, wherever the user was when they asked for it, or was open before. Only a window that is called like it
            // leads there: the user may have gone to another app meanwhile.
            let shows = if let Action::OpenPath(path) = action { self.shows_file(std::path::Path::new(path)) } else { None };
            let is_shown = shows.is_some();
            work.app = shows.unwrap_or_else(|| work.app.clone());
            let mut scene = match self.read(&work.app) {
                Ok(scene) => scene,
                Err(problem) if matches!(problem.code, ErrorCode::VaultInFront | ErrorCode::ControlNotAllowed) => return Err(problem),
                Err(_) => continue,
            };
            if before.has_closed(&mut scene) {
                return Ok(Outcome { verdict: Verdict::Confirmed, line: format!("confirmed: {}", before.news(&Seen::of(&scene))), scene });
            }
            let now = Seen::of(&scene);
            let is_done = match action {
                Action::Wait { .. } if !wanted.is_empty() => now.has(wanted) || now.shows_most(wanted, before),
                Action::Wait { .. } => start.elapsed() >= waits,
                Action::OpenApp(_) => self.apps.front().is_some_and(|front| front.pid == work.app.pid),
                // An app closes its menu a good while after it has done what was chosen. The next press would only close it.
                _ if from.as_ref().is_some_and(|from| *from == scene.whereabouts()) && !scene.is_loading() && front == Some(work.app.pid) => false,
                _ => now != *before && !(leaves_menu && scene.tree.menu_is_open),
            };
            if is_shown && !is_done {
                let line = format!("confirmed: the window \"{}\" is in front", helios_actions::text::clean(&now.window));
                return Ok(Outcome { verdict: Verdict::Confirmed, line, scene });
            }
            if is_done {
                // A browser that was asked by nobody shows no page, which looks like one that never stops loading.
                let scene = if matches!(action, Action::OpenApp(_)) {
                    self.wake(&work.app, stop)?;
                    self.read(&work.app).unwrap_or(scene)
                } else {
                    scene
                };
                let mut scene = if matches!(action, Action::Wait { .. }) { scene } else { self.calm(&work.app, scene, stop)? };
                before.has_closed(&mut scene); // turns to the window again
                let now = Seen::of(&scene);
                return Ok(told(scene, before, &now, action, expect));
            }
        }
        let mut scene = self.read(&work.app)?;
        before.has_closed(&mut scene);
        let line = match action {
            Action::Wait { .. } if wanted.is_empty() => return Ok(Outcome { verdict: Verdict::Confirmed, line: "confirmed: the time is over".into(), scene }),
            Action::Wait { seconds, text } => format!("\"{text}\" did not appear within {seconds} s"),
            Action::Hover(_) | Action::Look(_) => return Ok(Outcome { verdict: Verdict::Confirmed, line: "confirmed".into(), scene }),
            Action::Scroll { .. } => "nothing moved. This is the end of it".into(),
            // A menu that stays open, or one that has opened another.
            _ if leaves_menu && Seen::of(&scene) != *before => {
                let now = Seen::of(&scene);
                return Ok(told(scene, before, &now, action, expect));
            }
            _ if is_so_already(&scene, action) => return Ok(Outcome { verdict: Verdict::Confirmed, line: "confirmed: it was so already".into(), scene }),
            _ => "no change was seen".into(),
        };
        Ok(Outcome { verdict: Verdict::NoEffect, line, scene })
    }

    /// The app in front, if its window is called like this file.
    fn shows_file(&self, path: &std::path::Path) -> Option<App> {
        let front = self.apps.front().filter(|front| !self.is_out_of_reach(front))?;
        let window = self.read(&front).ok()?.tree.window?;
        is_title_of(&window.title, path).then_some(front)
    }

    /// If the action has brought another app to the front, the task goes on there. Never into Helios itself, and not into the app
    /// that was in front all the time: the user may be working in it.
    fn follow(&self, work: &mut Work, action: &Action, before: Option<u32>) {
        let leads_on =
            matches!(action, Action::OpenPath(_) | Action::DoubleClick(_) | Action::Click(_) | Action::ClickAt { .. } | Action::Menu(_) | Action::Press { .. });
        // If another app was in front already, it was not the action that has changed that, but the user.
        let was_in_front = before == Some(work.app.pid);
        if leads_on
            && was_in_front
            && let Some(front) = self.apps.front().filter(|front| front.pid != work.app.pid && !self.is_out_of_reach(front))
        {
            work.app = front;
        }
    }
}

/// Whether what lies at the place of a word is surely the word itself, or a link that is called just that and stays on this very site. Anything else has
/// not been judged: a box or a row may listen to a click as well.
fn is_this_word(word: &Element, found: &Element) -> bool {
    let name = word.label.trim();
    let is_named_so = found.is_sure && found.label.trim() == name && found.names.iter().all(|one| one.trim() == name);
    let is_one = match found.role {
        // `SeenText` is how a Mac calls words of which it knows that nothing else lies there.
        Role::Text | Role::Heading | Role::SeenText => found.leads_to.is_empty() || crate::sites::is_same_host(&found.leads_to, &word.page),
        Role::Link => crate::sites::is_same_host(&found.leads_to, &word.page),
        _ => false,
    };
    is_named_so && is_one && found.file.is_none() && found.frame.contains(word.visible.unwrap_or(word.frame).center())
}

/// What people add to what they search for.
const SEARCH_WORDS: &str = "\ngame games play playing online free official website site page video videos watch youtube wikipedia google how what where when who \
which why best top new latest funny music song lyrics trailer review reviews guide help tutorial meaning definition history facts information info pictures images \
map weather news price prices recipe near open start browser search results article english full list";

/// The address of a browser, or the search field of a page. What is written there does nothing before the return key.
pub(crate) fn leads_somewhere(app: &App, field: &Element) -> bool {
    field.role == Role::Field && (field.in_page && field.is_search || !field.in_page && Group::of(&app.id.0) == Some(Group::Browser))
}

fn never(assessment: &Assessment) -> &'static str {
    match assessment.category {
        _ if assessment.rule == helios_actions::IS_A_PERSON => {
            "only the user may show that they are no robot. Do not press anything there. Use wait_for_user if you have it, or ask the user to do it"
        }
        Category::Credential => "Helios does not type passwords. Ask the user to do that part",
        Category::OwnWindow => "Helios does not touch its own windows",
        Category::Share => "Helios never gives away a private key",
        _ => "Helios may not do this. Ask the user to do it",
    }
}

fn same_text(one: &str, other: &str) -> bool {
    one.replace("\r\n", "\n").trim_end() == other.replace("\r\n", "\n").trim_end()
}

/// A mere part of a control, like the words in a row.
fn is_part_of(whole: &Element, found: &Element) -> bool {
    let (inner, outer) = (found.frame, whole.frame);
    let is_inside =
        inner.x >= outer.x && inner.y >= outer.y && inner.x + inner.width <= outer.x + outer.width && inner.y + inner.height <= outer.y + outer.height;
    is_inside
        && matches!(found.role, Role::Cell | Role::Text | Role::Image | Role::Heading | Role::SeenText)
        && found.leads_to.is_empty()
        && found.file.is_none()
}

/// Everything a control is called and where it belongs, except for its place and what stands in it.
pub(crate) fn is_the_same(one: &Element, other: &Element) -> bool {
    // "Pause (k)" and "Pause keyboard shortcut k" take turns as the name of one button. The name of a page is its title, and in that a clock may
    // run or a number of messages grow. On buttons and tabs a number says which one it is.
    let called = |element: &Element| {
        let names = std::iter::once(&element.label).chain(&element.names).map(|name| {
            let name = helios_actions::words::without_key(name);
            if element.role == Role::Area { point::without_clock(name) } else { name.to_string() }
        });
        names.collect::<std::collections::BTreeSet<_>>()
    };
    one.role == other.role
        && (one.label == other.label && one.names == other.names || called(one) == called(other))
        && one.identifier == other.identifier
        && one.around == other.around
        && (one.in_page, &one.page, &one.leads_to, &one.file) == (other.in_page, &other.page, &other.leads_to, &other.file)
        && one.is_sure == other.is_sure
}
/// "Pause" that has become "Play", or a box that is ticked now: the press has done what it is for.
fn flipped(pressed: &Element, after: &Scene) -> Option<String> {
    let now = after.tree.elements.iter().find(|element| element.role == pressed.role && is_at(pressed, element))?;
    let name = |element: &Element| helios_actions::text::clean(helios_actions::words::without_key(&element.label));
    let is_on = |element: &Element| element.states.contains(&State::On);
    if is_on(pressed) != is_on(now) {
        return Some(format!("\"{}\" is {} now", name(now), if is_on(now) { "on" } else { "off" }));
    }
    let is_button = matches!(now.role, Role::Button | Role::Checkbox);
    (is_button && !name(now).is_empty() && name(pressed) != name(now)).then(|| format!("the button \"{}\" has become \"{}\"", name(pressed), name(now)))
}

/// A box that was ticked meanwhile would be unticked by the same press.
fn stands_as_before(one: &Element, other: &Element) -> bool {
    let states = |element: &Element| {
        let mut states: Vec<_> =
            element.states.iter().filter(|state| !matches!(state, State::Focused | State::Selected)).map(|state| format!("{state:?}")).collect();
        states.sort();
        states
    };
    states(one) == states(other)
}
pub(crate) fn is_at(one: &Element, other: &Element) -> bool {
    let gaps = [one.frame.x - other.frame.x, one.frame.y - other.frame.y, one.frame.width - other.frame.width, one.frame.height - other.frame.height];
    gaps.iter().all(|gap| gap.abs() <= SAME_PLACE)
}

/// The window that has to be there when a real click or key is made for this. None for a menu, which lies over every window.
fn in_window(scene: &Scene, action: &Action) -> Option<(WindowMark, bool)> {
    let is_in_menu = scene.tree.menu_is_open || scene.targets(action).is_ok_and(|(element, _)| element.is_some_and(|element| element.role == Role::MenuItem));
    scene.window.filter(|_| !is_in_menu).map(|window| (window, scene.is_turned()))
}

/// "cmd+t" is for the app, whatever has the keyboard. What pastes, sends or deletes is not.
fn is_for_the_app(keys: &Combo) -> bool {
    keys.cmd && !matches!(keys.key.as_str(), "v" | "x" | "return" | "delete" | "forwarddelete")
}

/// The same action for the window as it is now. None if the control is no longer there, or if there are several that could be it
/// and none of them stands where it stood.
fn moved(before: &Scene, now: &Scene, action: &Action) -> Option<Action> {
    let find = |id: &String| {
        let old = before.element(id)?;
        let same: Vec<_> = now.tree.elements.iter().enumerate().filter(|(_, element)| is_the_same(old, element)).collect();
        let (number, _) = match same[..] {
            [one] => one,
            _ => *same.iter().find(|(_, element)| is_at(old, element))?,
        };
        stands_as_before(old, &now.tree.elements[number]).then(|| now.id_at(number))
    };
    Some(match action {
        Action::Click(on) => Action::Click(find(on)?),
        Action::DoubleClick(on) => Action::DoubleClick(find(on)?),
        Action::RightClick(on) => Action::RightClick(find(on)?),
        Action::Hover(on) => Action::Hover(find(on)?),
        Action::Type { on, text, replace } => Action::Type { on: find(on)?, text: text.clone(), replace: *replace },
        Action::Scroll { on, to, pages } => Action::Scroll { on: find(on)?, to: *to, pages: *pages },
        Action::Drag { from, to } => Action::Drag { from: find(from)?, to: find(to)? },
        // The keys go to whatever has the keyboard, so that has to be the same.
        Action::Press { keys, .. } if is_for_the_app(keys) => action.clone(),
        Action::Press { .. } | Action::Keypad(_) => {
            let (old, new) = (before.targets(action).ok()?.0, now.targets(action).ok()?.0);
            let is_same = match (old, new) {
                (Some(old), Some(new)) => is_the_same(old, new) && stands_as_before(old, new),
                (None, None) => true,
                _ => false,
            };
            return is_same.then(|| action.clone());
        }
        Action::ClickAt { .. } | Action::DragAt { .. } => return point::is_same_spot(before, now).then(|| action.clone()),
        _ => action.clone(),
    })
}

/// For finding out why something was not done. In debug builds only, because it shows what is on the screen.
#[cfg(debug_assertions)]
fn tell_what_differs(before: &Scene, now: &Scene, action: &Action) {
    if std::env::var_os("HELIOS_KEEP_TURNS").is_none() {
        return;
    }
    let show = |element: &Element| {
        format!(
            "{:?} {:?} {:?} {:?} around {:?} page {:?} leads {:?} sure {} states {:?} at {:?}",
            element.role,
            element.label,
            element.names,
            element.identifier,
            element.around,
            element.page,
            element.leads_to,
            element.is_sure,
            element.states,
            element.frame
        )
    };
    let old = before.targets(action).ok().and_then(|(element, _)| element);
    eprintln!("CHANGED {action:?}\n  was {}", old.map_or("nothing".into(), show));
    let like = |element: &&Element| old.is_none_or(|old| element.role == old.role && (element.label == old.label || is_at(old, element)));
    now.tree.elements.iter().filter(like).take(4).for_each(|element| eprintln!("  now {}", show(element)));
    eprintln!("  target now {}", now.targets(action).ok().and_then(|(element, _)| element).map_or("nothing".into(), show));
}

/// Nothing has changed, because there was nothing to change: the text stood there, or this one was chosen. The numbers of the
/// controls still hold, because the window is the same.
fn is_so_already(scene: &Scene, action: &Action) -> bool {
    let Ok((Some(element), _)) = scene.targets(action) else { return false };
    match action {
        Action::Type { text, replace: true, .. } => element.value.as_deref().is_some_and(|value| same_text(value, text)),
        Action::Click(_) => {
            matches!(element.role, Role::Tab | Role::Radio | Role::Row) && element.states.iter().any(|state| matches!(state, State::Selected | State::On))
        }
        _ => false,
    }
}

/// What can be seen of a window, in a form that can be compared.
#[derive(Debug, Clone)]
pub(crate) struct Seen {
    app: u32,
    window: String,
    /// Every window of the app there is, whichever is active.
    windows: Vec<Open>,
    /// The window this is about, if it is not the active one.
    beside: Option<WindowMark>,
    /// What stands in the other windows. It is no part of the comparison: one of them may play or count all the time.
    others: Vec<String>,
    /// What stands in the line of the browser. Empty in other apps.
    address: String,
    lines: Vec<String>,
}

/// A window of the app. The same one whatever it is called by now.
#[derive(Debug, Clone)]
struct Open {
    mark: WindowMark,
    title: String,
}
impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.mark == other.mark
    }
}
impl PartialEq for Seen {
    fn eq(&self, other: &Self) -> bool {
        (self.app, &self.window, &self.windows, &self.address, &self.lines) == (other.app, &other.window, &other.windows, &other.address, &other.lines)
    }
}

impl Seen {
    /// Turns the scene to the window this is about. True if that window is not there any more.
    fn has_closed(&self, scene: &mut Scene) -> bool {
        self.beside.is_some_and(|window| !scene.turn(window))
    }

    /// Which windows have opened and closed since, in words.
    pub(crate) fn news(&self, now: &Seen) -> String {
        let only = |one: &Seen, other: &Seen| one.windows.iter().filter(|window| !other.windows.contains(window)).cloned().collect::<Vec<_>>();
        let told = |windows: Vec<Open>, what: &str| {
            let name = |window: Open| match helios_actions::text::clean(&window.title).replace('"', "'") {
                title if title.trim().is_empty() => format!("a window has {what}"),
                title => format!("the window \"{title}\" has {what}"),
            };
            windows.into_iter().map(name).collect::<Vec<_>>()
        };
        if self.app != now.app {
            return String::new();
        }
        [told(only(now, self), "opened"), told(only(self, now), "closed")].concat().join(", and ")
    }

    pub(crate) fn of(scene: &Scene) -> Self {
        let line = |element: &Element| {
            // Which one has the keyboard changes by itself and says little, but for a field it is what a click is for.
            let states: Vec<_> = element.states.iter().map(|state| format!("{state:?}")).collect();
            let place = if element.role == Role::Row { (element.frame.y / SAME_PLACE).round() } else { 0.0 };
            format!("{:?} \"{}\" {} {} {place}", element.role, element.label, element.value.as_deref().unwrap_or_default(), states.join(","))
        };
        let window = scene.tree.window.as_ref().map(|window| window.title.clone()).unwrap_or_default();
        let address = if Group::of(&scene.tree.app.id.0) == Some(Group::Browser) { scene.whereabouts().1 } else { String::new() };
        let active = scene.window.map(|mark| Open { mark, title: window.clone() });
        let mut windows: Vec<_> = active
            .into_iter()
            .chain(scene.tree.beside.iter().filter(|one| one.mark != WindowMark::UNLISTED).map(|one| Open { mark: one.mark, title: one.window.title.clone() }))
            .collect();
        windows.sort_by_key(|window| window.mark.0);
        let mut others: Vec<_> = scene.tree.beside.iter().flat_map(|other| other.elements.iter().map(line)).collect();
        others.sort();
        let beside = scene.window.filter(|_| scene.is_turned());
        Self { app: scene.tree.app.pid, window, windows, beside, others, address, lines: scene.tree.elements.iter().map(line).collect() }
    }
    fn has(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.window.to_lowercase().contains(&text) || self.lines.iter().any(|line| line.to_lowercase().contains(&text))
    }
}

impl Seen {
    /// Small models write "field 'Name' = 'Ada'" and not only the words on the screen. All they put in quotes has to be there, and
    /// something with it has to be new, or it would prove nothing.
    fn shows_quoted(&self, expect: &str, before: &Seen) -> bool {
        let quoted: Vec<_> = expect.split(['\'', '"', '“', '”', '‘', '’']).skip(1).step_by(2).map(str::trim).filter(|part| !part.is_empty()).collect();
        let is_new = |part: &&str| self.lines.iter().any(|line| !before.lines.contains(line) && line.to_lowercase().contains(&part.to_lowercase()));
        !quoted.is_empty() && quoted.iter().all(|part| self.has(part)) && quoted.iter().any(is_new)
    }
}

/// Words that say nothing about what is on a screen.
const FILLING: [&str; 26] = [
    "the", "and", "that", "this", "with", "for", "from", "into", "should", "will", "must", "can", "has", "have", "been", "was", "are", "now", "page", "window",
    "screen", "app", "loaded", "open", "opens", "opened",
];
impl Seen {
    /// "A new tab should open in the browser": most of the words that say something are there, and one of them in what is new.
    fn shows_most(&self, expect: &str, before: &Seen) -> bool {
        let expect = expect.to_lowercase();
        let words: Vec<_> = expect.split(|sign: char| !sign.is_alphanumeric()).filter(|word| word.len() > 2 && !FILLING.contains(word)).collect();
        let new_window = (self.window != before.window).then_some(&self.window);
        let news = self.lines.iter().filter(|line| !before.lines.contains(line)).chain(new_window).map(|line| line.to_lowercase()).collect::<Vec<_>>();
        let has = |line: &str, word: &str| line.split(|sign: char| !sign.is_alphanumeric()).any(|one| one == word);
        let is_new = |word: &&&str| news.iter().any(|line| has(line, word));
        let is_there = |word: &&&str| is_new(word) || has(&self.window.to_lowercase(), word) || self.lines.iter().any(|line| has(&line.to_lowercase(), word));
        words.iter().any(|word| is_new(&word)) && words.iter().filter(is_there).count() * 3 >= words.len() * 2
    }
}

/// "214.6", "3:34" or "3 minutes 34 seconds".
fn seconds_in(value: &str) -> Option<f64> {
    let value = value.trim().to_lowercase();
    if let Ok(seconds) = value.parse() {
        return Some(seconds);
    }
    if value.contains(':') {
        return value.split(':').try_fold(0.0, |all, part| Some(all * 60.0 + part.trim().parse::<f64>().ok()?));
    }
    let mut words = value.split(|sign: char| sign.is_whitespace() || sign == ',').filter(|word| !word.is_empty());
    let (mut all, mut any) = (0.0, false);
    while let (Some(number), Some(unit)) = (words.next(), words.next()) {
        let each = match unit.trim_end_matches('s') {
            "hour" => 3600.0,
            "minute" => 60.0,
            "second" => 1.0,
            _ => return None,
        };
        (all, any) = (all + number.parse::<f64>().ok()? * each, true);
    }
    any.then_some(all)
}
/// How the line begins after a press that has led the browser to another page.
pub(crate) const ARRIVED: &str = "confirmed: the browser is at ";
/// After a click on a tab of a browser.
const ONLY_SHOWN: &str = ". A click on a tab only shows it. To close the tab in front, press cmd+w";
/// So many new things are named. If nearly everything is new, it is another page, and its title says more.
const MOST_NEWS: usize = 12;
/// So many words tell what should happen, and do not stand on a screen like that. Nobody can look them up, so nobody may say that they are missing: a
/// model believes it.
const A_DESCRIPTION: usize = 6;
/// What has changed, in one line for the model. The words come from the screen and are cleaned.
fn told(scene: Scene, before: &Seen, now: &Seen, action: &Action, expect: &str) -> Outcome {
    // A press on a page that leads somewhere has done what it is for, whatever the model thought would stand there.
    let has_gone_on = now.app == before.app && !now.address.is_empty() && !before.address.is_empty() && now.address != before.address;
    let name = |line: &String| line.split('"').nth(1).unwrap_or_default().to_string();
    let news = if now.app != before.app {
        format!("{} is in front", scene.tree.app.name)
    } else if has_gone_on {
        format!("the browser is at {} now, \"{}\"", now.address.chars().take(160).collect::<String>(), now.window)
    } else if now.window != before.window {
        format!("the window \"{}\" is in front", now.window)
    } else if let Some(line) = now.lines.iter().find(|line| !before.lines.contains(line)) {
        format!("\"{}\" is new or has changed", name(line))
    } else {
        "something has gone from the screen".into()
    };
    // Everything that has come, by its name: what was opened, and what can be chosen in it. The model looks for it in the list by these names.
    let is_mere_text = |line: &&String| ["Text ", "Area ", "Group ", "Image "].iter().any(|kind| line.starts_with(kind));
    let mut came: Vec<_> =
        now.lines.iter().filter(|line| !before.lines.contains(line) && !is_mere_text(line)).map(name).filter(|name| !name.trim().is_empty()).collect();
    came.dedup();
    let news = if now.app == before.app && now.window == before.window && !has_gone_on && (2..=MOST_NEWS * 4).contains(&came.len()) {
        let names = came.iter().take(MOST_NEWS).map(|name| format!("\"{}\"", name.chars().take(40).collect::<String>())).collect::<Vec<_>>().join(", ");
        format!("{news}. New on the screen: {names}{}", if came.len() > MOST_NEWS { " and more" } else { "" })
    } else {
        news
    };
    let news = match before.news(now) {
        windows if windows.is_empty() => news,
        windows if news == "something has gone from the screen" => windows,
        windows => format!("{news}, and {windows}"),
    };
    let news = helios_actions::text::clean(&news);
    let is_as_expected = expect.trim().is_empty()
        || has_gone_on && matches!(action, Action::Click(_) | Action::ClickAt { .. })
        || now.has(expect.trim())
        || now.shows_quoted(expect, before)
        || now.shows_most(expect, before)
        || matches!(action, Action::Wait { .. });
    let (verdict, line) = if is_as_expected {
        (Verdict::Confirmed, format!("confirmed: {news}"))
    } else if expect.split_whitespace().count() >= A_DESCRIPTION {
        (Verdict::Unexpected, format!("it was done, and {news}. Look in the list of the screen whether it is as the user wanted"))
    } else {
        (Verdict::Unexpected, format!("it was done, and {news}. \"{expect}\" is not on the screen. Look whether this is what the user wanted"))
    };
    Outcome { verdict, line, scene }
}

#[cfg(test)]
#[path = "act_tests.rs"]
mod tests;

/// True if a window with this title shows this file: "list.txt", "list", "● list.txt — Edited", but not "shopping list.txt" and not "list 2.txt".
/// What is in doubt is not this file. Then it only takes longer.
pub(crate) fn is_title_of(title: &str, path: &std::path::Path) -> bool {
    let lower = |name: Option<&std::ffi::OsStr>| name.unwrap_or_default().to_string_lossy().to_lowercase();
    let title = title.to_lowercase();
    // What editors put before a file that is not saved.
    let title = title.trim_start_matches(['●', '•', '*', ' ']).trim_end();
    let goes_on = |name: &str, with: &[&str]| {
        !name.is_empty() && title.strip_prefix(name).is_some_and(|rest| rest.is_empty() || with.iter().any(|with| rest.starts_with(with)))
    };
    // Without its ending a name may be the beginning of another one, such as "report - final".
    goes_on(&lower(path.file_name()), &[" — ", " – ", " - ", " ("]) || goes_on(&lower(path.file_stem()), &[" — "])
}
