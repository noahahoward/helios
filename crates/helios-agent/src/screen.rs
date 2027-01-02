//! Works in the user's apps for a model that talks: shows it a window, carries out the one action it chooses, tells it what has
//! happened, and begins anew. No window is read before the model has asked for an app. What is judged, asked and really done is
//! decided in `act`.
use crate::{
    NewTask, Phase, Question, Reply,
    act::{
        Hand, Seen, Verdict, Work,
        follow::{self, Followed},
        point,
    },
    allowance::how_to_give,
    eyes::{Eyes, Sight},
    finder::Finder,
    habits::{Done, Trail},
    lookup::Looked,
    offers,
    scene::Scene,
    shortcuts::Searched,
};
use crate::{needs_user, sign_ins::CLOSED};
use helios_actions::{Action, Choices, Group, Step, text::clean};
use helios_core::{Epoch, ErrorCode, Hold, Problem, Rect, Result, StopToken, id::TaskId};
use helios_fast::Takeover;
use helios_platform::{Allowed, App, Element, MenuCommand, Permission, Permissions, Role, State, Tree, Vault, WindowMark, window::is_own};
use std::{
    collections::{HashMap, HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::Arc,
    time::Instant,
};

pub(crate) mod folders;
pub(crate) mod memory;
pub(crate) mod pointing;
mod quoted;
pub(crate) mod submit;
pub(crate) mod take_back;
mod wait;

/// As the pages of a scroll: less than one. No model can ask for it, whose pages begin at one.
pub(crate) const A_BIT: u8 = 0;
/// Actions before the user is asked whether it should go on.
const MANY_STEPS: usize = 40;
/// So often in a row nothing may come of it.
const MOST_FAILURES: usize = 6;
/// Doing the same thing again counts for more than something new that fails.
/// The same step so often in a row, each time with something else than was expected.
const MOST_IN_A_ROW: usize = 3;
const SAME_AGAIN: usize = 3;
/// Small models see that something has worked and still do not stop.
pub(crate) const DONE_YET: &str = "\nIf that was all the user wanted, answer now. Otherwise do the next thing.";
/// "Play" that has become "Pause", or a box that is on now.
const UNDOES: &str = "not done: you have just pressed this and it has worked. Pressing it once more would undo it or change nothing. If the user has what \
they wanted, answer now.";
/// A message that says "packing list contents".
pub(crate) const STANDS_FOR: &str =
    "not done: these are not the real words, they only stand for something. Open the place where it stands, read it there, and then write what it says.";
/// A video begins by itself as soon as it is opened, and the key that was to start it would stop it.
const PLAYS_ALREADY: &str = "not done: it plays already, and this would pause it. If the user has what they wanted, answer now.";
/// "More actions", four times in a row, to play the video beside it.
const WRONG_ONE: &str = "not done: you have pressed this twice, and it did not do what you expected, or the user does not want it. It is the wrong control. Choose \
another one. The title of a thing opens it.";
/// The answer to a quiz went into the address field, and the game was gone.
pub(crate) const WRITES_OVER: &str = "not done: this is the address of the browser, and going somewhere else would take away the page that is open. If you meant a field \
of the page, choose that one. To look something up, press cmd+t first and write into the address of the new tab.";
const TAB_IS_THERE: &str = "not done: this is a new tab already. Write where to go, or what to search for, into its address field, and press return.";
const VAULT_OPEN: &str = "There is no picture: a password vault is open in this browser, or may be. You have only the list. If something is not in it, say that \
you cannot see it and why.\n";
const WINDOW_CLOSED: &str = "There is no picture: it could show a window of this app that is closed to you or was not read. You have only the list.\n";
const NOT_ALLOWED_THEN: &str = "not done, or not all of it: the permission to use this app was missing for a moment. Look at the screen as it is now.";
const SENT_ALREADY: &str = "done already: Helios has pressed return with the text, so the search is on its way. Nothing was pressed.";
const AGAIN: &str = "not done: you have tried exactly this on exactly this screen. Do something else, or ask the user.";

/// What it takes to work in apps.
#[derive(Clone)]
pub struct Screen {
    pub hand: Hand,
    /// Notices when the user takes the mouse or the keyboard. Runs only while Helios works in an app.
    pub takeover: Option<Arc<Takeover>>,
    /// For models that see. Without them every model works from the list of controls alone.
    pub eyes: Option<Arc<Eyes>>,
    /// Finds in the picture what the model means. Without one the model says itself where it is.
    pub finder: Option<Arc<dyn Finder>>,
    /// Looks at a picture of the user before it is used for something.
    pub looker: Option<crate::lookup::Looker>,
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
    /// What kind of control the last click was for.
    pressed_role: Option<Role>,
    /// How often a control was pressed without what was expected, by its name, and how much the user had said by then.
    in_vain: HashMap<String, (usize, usize)>,
    /// The tab in front is one that this task has opened, so nothing of the user's is lost when it goes elsewhere.
    pub is_own_tab: bool,
    /// Where that tab is, from the first look at it on. In any other place it is not known whose tab is in front.
    own_place: Option<TabPlace>,
    /// So that no number ever means something else than before.
    numbers: Numbers,
    /// What it was told when it last gave a number that was not that of the name.
    last_wrong: Option<String>,
    /// What the model calls the control it has just chosen.
    pub meant: Option<String>,
    /// The model has not asked for this app.
    pub sat_by_itself: bool,
    /// The user only wants to be shown something.
    only_shows: bool,
    memory: memory::Memory,
    /// Where it has done something last. What comes to the front afterwards may be another app.
    acted_in: Option<App>,
    /// It was told once that no file is chosen in a picker.
    was_told_no_file: bool,
    /// Files that may be used in this task: the user has said so, or has offered them and they are what is wanted.
    may_use: Vec<std::path::PathBuf>,
    /// The last page of a list was looked at.
    has_seen_the_end: bool,
    /// The pages on which a choice was sent back because their list goes on.
    sent_back: HashSet<u64>,
    /// The app that lists nothing one could press, and was waited for.
    lists_nothing: Option<u32>,
    /// The app it has looked at last.
    looked_at: Option<u32>,
    /// The windows there were at the last look.
    windows: Option<Seen>,
    /// What it has done, for saving it.
    pub trail: Trail,
    /// What was typed into the search field of a page, for learning how that site is searched.
    pub searched: Option<Searched>,
    /// What was typed into a search field and may still have to be sent off.
    typed: Option<submit::Typed>,
    /// What the model has asked to see next: the lists of the Dock and the menu bar, or the window alone.
    closer: Option<String>,
    /// The last thing it did was to ask for that.
    has_looked: bool,
    /// It only watches, so nobody takes anything over by using the mouse, and no cursor is shown.
    is_watching: bool,
    /// The model has planned the next step already and is not asked before it.
    is_brief: bool,
    /// The address of a page of which nothing is ever listed, because it is only a drawing.
    drawn: Option<String>,
    /// The last action, and how often in a row it has done something else than was expected.
    in_a_row: (String, usize),
    /// What it has really done last, in words. The model may have given the number of something else.
    did: Option<String>,
    /// What was looked for in vain while this order was planned ahead.
    missed: Vec<String>,
    /// What the menus of an app offered when they were last read, with its process.
    commands: (u32, Vec<MenuCommand>),
    /// Something held Helios before the last action was done: the hand of the user or their voice. Its verdict says nothing then.
    pub was_broken_off: bool,
}
/// What came of the wish to work in an app.
pub(crate) struct Sits<'a> {
    pub seat: Option<Seat<'a>>,
    /// For the model.
    pub line: String,
    /// About opening the app, if that was tried.
    pub verdict: Option<Verdict>,
    /// What the user has written on the card.
    pub instead: Option<String>,
}
impl Drop for Seat<'_> {
    fn drop(&mut self) {
        if let Some(takeover) = &self.screen.takeover {
            takeover.stop();
        }
    }
}

/// The actions there are, for the instructions. They are the same for the whole talk, so the engine has to read them only once.
pub(crate) fn lines(sees: bool, names_places: bool) -> Vec<&'static str> {
    let one = || vec!["e1".to_string()];
    let any = vec!["e1".to_string(), "e2".to_string()];
    Choices {
        pressable: one(),
        editable: one(),
        scrollable: one(),
        any,
        has_menu: true,
        can_look: true,
        can_point: sees,
        names_places,
        can_drag_at: sees,
        can_open_path: false,
        only_looks: false,
    }
    .lines()
}

impl Screen {
    /// Whether another model finds the places in the picture.
    pub(crate) fn finds_places(&self) -> bool {
        self.finder.as_ref().is_some_and(|finder| finder.is_there())
    }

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
    ) -> Result<Sits<'_>> {
        let front = || self.hand.apps.front().filter(|app| app.pid != self.hand.own_pid && !is_own(app.pid));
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
        let mut seat = Seat::new(self, work);
        seat.sight = self.eyes.as_deref().filter(|_| sees).map(Eyes::open);
        if let Some(takeover) = &self.takeover {
            takeover.start();
        }
        if is_here {
            return Ok(Sits { seat: Some(seat), line: format!("You work in {} now.", seat_name(&start)), verdict: None, instead: None });
        }
        let (line, verdict) = match seat.go_to(name, find, stop) {
            // Often a field or a button is meant, and not an app.
            Err(problem) if problem.code == ErrorCode::AppNotFound && start.is_some() => {
                let here = seat_name(&start);
                let line = format!("{} If \"{name}\" is something in {here}, the app in front, call open_app with the name {here}.", problem.message());
                return Ok(Sits { seat: None, line, verdict: None, instead: None });
            }
            line => line?,
        };
        let has_come = verdict == Some(Verdict::Confirmed);
        seat.last = None;
        let instead = seat.instead(by_user);
        Ok(Sits { seat: has_come.then_some(seat), line, verdict, instead })
    }
}

impl Screen {
    /// Opens a file that Helios has found itself, by the same rules as every other way to open one.
    pub(crate) fn open_file(&self, path: &std::path::Path, from: Option<App>, (by_user, is_for_program): (&str, bool), stop: StopToken) -> Result<Sits<'_>> {
        let hand = &self.hand;
        let front = || hand.apps.front().filter(|app| app.pid != hand.own_pid && !is_own(app.pid));
        let anywhere = || hand.apps.running().into_iter().find(|app| app.pid != hand.own_pid);
        let app = from.or_else(front).or_else(anywhere).ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        let mut work = Work::new(TaskId::new(), by_user, app.clone());
        work.has_read_outside = true;
        work.is_for_program = is_for_program;
        work.expects(&app); // it is not about the app that happens to be in front
        let empty = Tree {
            app,
            window: None,
            menu: vec![],
            elements: vec![],
            default_button: None,
            menu_is_open: false,
            truncated: false,
            skipped: false,
            is_unsure: false,
            has_vault: false,
            beside: vec![],
        };
        let step = Step { action: Action::OpenPath(path.to_string_lossy().into_owned()), expect: String::new() };
        let outcome = hand.act(&mut work, Scene::new(empty), &step, hand.arbiter.epoch(), stop)?;
        let instead = work.by_user.get(by_user.len()..).map(str::trim).filter(|more| !more.is_empty()).map(String::from);
        let line = match (&outcome.verdict, front()) {
            (Verdict::Refused | Verdict::Declined, _) | (_, None) => outcome.line,
            (_, Some(front)) => {
                format!("It is opened. {} is in front now. To read it or to work in it, call open_app with the name {}.", front.name, front.name)
            }
        };
        Ok(Sits { seat: None, line, verdict: Some(outcome.verdict), instead })
    }
}

/// What a small model does not think of by itself, for the kind of app it works in.
pub(crate) fn hint(app: &App) -> &'static str {
    match Group::of(&app.id.0) {
        Some(Group::Browser) => {
            "In a browser press these keys: cmd+t opens a new tab, cmd+w closes the tab, ctrl+tab goes to the next one, cmd+left goes back, cmd+shift+j shows the \
             downloads, cmd+y the history, and cmd+l goes to the address, where you write a page or words to search for and press return. If the user names a site and you know the \
             address of the page they want, use open_url, once for each page: it opens in a new tab. Many sites take \
             what is wanted in the address, such as https://translate.google.com/?sl=auto&tl=es&text=good%20morning for a translation. For a game or anything else on the web, search for it \
             and click a result. Videos on every page: space pauses and plays, right and left skip 5 or 10 seconds, home goes to the start, m mutes, f fills the screen. Games: up or w goes \
             forward, down or s back, left and right or a and d to the sides, space jumps. Press them many times to go far.\n"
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

/// Of several controls that go by the same words, the one that must be meant. None if nobody can tell: pressing just one of them may be wrong.
fn the_one(scene: &Scene, ids: &[&String]) -> Option<String> {
    let all: Vec<_> = ids.iter().filter_map(|id| Some((*id, scene.element(id)?))).collect();
    let [(first, one), rest @ ..] = all.as_slice() else { return None };
    if rest.is_empty() {
        return Some((*first).clone());
    }
    // A page can call something what the app itself calls its own.
    if rest.iter().any(|(_, other)| other.in_page != one.in_page) {
        return None;
    }
    let seen: Vec<_> = all.iter().filter(|(_, element)| element.visible.is_some()).collect();
    let is_same_place = !one.leads_to.is_empty() && rest.iter().all(|(_, other)| other.leads_to == one.leads_to);
    match seen.as_slice() {
        [(id, _)] => Some((*id).clone()),
        _ if is_same_place => Some(seen.first().map_or(*first, |(id, _)| *id).clone()),
        _ => None,
    }
}

/// The window and what is in it, as the model reads it.
fn in_words(scene: &Scene) -> String {
    scene.tree.window.as_ref().map(|window| format!("window \"{}\"\n", clean(&window.title))).unwrap_or_default() + &scene.outline()
}

/// Not those of a browser: they say nothing about the page, and list where the user has been.
fn in_menus(app: &App, commands: &[MenuCommand], with_keys: bool) -> String {
    if Group::of(&app.id.0) == Some(Group::Browser) { String::new() } else { offers::in_words(commands, with_keys) }
}

/// Whether this key or this button would stop a film or a song that the user wants to run.
pub(crate) fn would_pause(elements: &[Element], action: &Action, by_user: &str) -> bool {
    let types = || elements.iter().any(|element| element.states.contains(&State::Focused) && matches!(element.role, Role::Field | Role::TextArea));
    let is_for_it = match action {
        Action::Press { keys, .. } => matches!(keys.to_string().as_str(), "space" | "k") && !types(),
        _ => false,
    };
    is_for_it && plays_as_wanted(elements, by_user)
}

/// Something plays here, and the user wants to hear or see something. So nothing may pause it.
pub(crate) fn plays_as_wanted(elements: &[Element], by_user: &str) -> bool {
    crate::act::runs_here(elements) && wants_to_hear(by_user, true)
}

/// "Play some jazz", and never "pause it". `also_finds`: as in "find me a video", where a page is wanted that plays by itself. Whoever says it in another language is not understood here,
/// and then nothing is kept from being pressed.
fn wants_to_hear(by_user: &str, also_finds: bool) -> bool {
    const HEARS: [&str; 9] = ["play", "plays", "playing", "watch", "listen", "hear", "start", "resume", "unpause"];
    const FINDS: [&str; 7] = ["find", "show", "get", "open", "put", "search", "look"];
    const STILL: [&str; 7] = ["paus", "stop", "halt", "freez", "hold", "still", "anhalt"];
    const OTHER: [&str; 9] = ["space", "spacebar", "key", "k", "toggle", "not", "don", "dont", "never"];
    let by_user = by_user.to_lowercase();
    let words: Vec<&str> = by_user.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let has = |all: &[&str]| words.iter().any(|word| all.contains(word));
    (has(&HEARS) || also_finds && has(&FINDS)) && !has(&OTHER) && !words.iter().any(|word| STILL.iter().any(|start| word.starts_with(start)))
}

/// "Pause", "Pause (k)", "Pause video": the button of a player, and not "Pause the download".
pub(crate) fn is_button(label: &str, name: &str) -> bool {
    let mut words = without_key(label).split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty());
    words.next().is_some_and(|first| first.eq_ignore_ascii_case(name)) && !words.any(|word| word.chars().count() > 1 && !word.eq_ignore_ascii_case("video"))
}

/// "Pause keyboard shortcut k" is the button Pause. Some pages tell those who listen to them the key that way, and only while the button has the keyboard.
pub(crate) fn without_key(name: &str) -> &str {
    name.rsplit_once(" keyboard shortcut ").filter(|(_, key)| key.trim().chars().count() <= 2).map_or(name, |(name, _)| name)
}

/// The apps that are open besides this one, by name.
pub(crate) fn others(hand: &Hand, pid: u32) -> Vec<String> {
    let mut names: Vec<String> = hand.apps.running().into_iter().filter(|app| app.pid != pid).map(|app| clean(&app.name)).collect();
    names.sort();
    names.dedup();
    names
}

impl Screen {
    /// Everything the menus of this app offer. Nothing if it may not be looked at.
    fn commands(&self, app: &App) -> Vec<MenuCommand> {
        let hand = &self.hand;
        if app.pid == hand.own_pid || !hand.may_control(app) || hand.vault(app) != Vault::No {
            return vec![];
        }
        hand.reader.menu_list(app).unwrap_or_default()
    }

    /// The same in words for the model, without the keys.
    pub(crate) fn offers(&self, app: &App) -> String {
        in_menus(app, &self.commands(app), false)
    }

    /// One quiet look at an app, for reading ahead: nothing is asked for, nothing is shown and nothing is waited for. None if it may not be looked at.
    pub(crate) fn glance(&self, app: &App) -> Option<(Scene, String)> {
        let hand = &self.hand;
        if !hand.may_control(app) || hand.vault(app) != Vault::No {
            return None;
        }
        // A browser tells what is in its page only after it was asked to, and takes two seconds for it the first time. Nobody waits for that here: a
        // later glance finds the page.
        hand.stir(app);
        let mut scene = hand.read(app).ok().filter(|scene| !scene.tree.has_vault && !scene.is_closed && !scene.is_loading())?;
        scene.ids = Numbers::default().of(&scene);
        let words = in_words(&scene);
        Some((scene, words))
    }
}

/// Numbers for controls that hold for a whole task. The model sees its own earlier replies, and what was "e27" there must not
/// be something else now.
#[derive(Default)]
pub(crate) struct Numbers {
    known: HashMap<String, usize>,
    last: usize,
}
impl Numbers {
    pub(crate) fn of(&mut self, scene: &Scene) -> Vec<usize> {
        // With the window, or "OK" of one would be "OK" of another one once the first has closed.
        let name = |pid: u32, window: Option<WindowMark>, element: &Element| {
            let window = window.map_or(0, |mark| mark.0);
            format!("{pid} {window} {:?} {} {} {}", element.role, element.in_page, element.label, element.identifier.as_deref().unwrap_or_default())
        };
        let pid = scene.tree.app.pid;
        let own = scene.tree.elements.iter().map(|element| (name(pid, scene.window, element), element));
        let bars = scene.others.iter().map(|(app, element)| (name(app.pid, None, element), element));
        let beside = scene.tree.beside.iter().flat_map(|other| other.elements.iter().map(move |element| (name(pid, Some(other.mark), element), element)));
        let all: Vec<_> = own.chain(bars).chain(beside).collect();
        let mut count: HashMap<&str, usize> = HashMap::new();
        for (name, _) in &all {
            *count.entry(name).or_default() += 1;
        }
        let mut given = HashSet::new();
        let mut number = |(name, element): &(String, &Element)| {
            // One of many, or one without a name, is only the same as long as it stands at the same place.
            let is_one_of_many = count[name.as_str()] > 1 || element.label.trim().is_empty();
            let key = if is_one_of_many { format!("{name} at {:.0} {:.0}", element.frame.x, element.frame.y) } else { name.clone() };
            let known = *self.known.entry(key).or_insert_with(|| {
                self.last += 1;
                self.last
            });
            // Two that nobody can tell apart.
            if given.insert(known) {
                return known;
            }
            self.last += 1;
            given.insert(self.last);
            self.last
        };
        all.iter().map(&mut number).collect()
    }
}

/// Of a card, when a model types a number into a form that nobody has said and that stands nowhere.
pub const UNSEEN_NUMBER: &str = "a number nobody has seen";

const NOWHERE: &str = "stands nowhere";
/// Whether a step was sent back because of what it would have typed. Nothing was done, and a new plan may know better.
pub(crate) fn is_about_a_text(line: &str) -> bool {
    line.starts_with("not done: ")
        && (line.contains(NOWHERE) || line.contains(OFF) || line.contains(GOES_ON) || line.starts_with("not done: the user speaks of "))
}

pub(crate) const WHOLE_FOLDER: &str = "opens a whole folder";
/// The title of the card, as a question.
pub(crate) const OWN_FILE: &str = "Use this file of yours";

/// The line for the model about a button of just this name that is there and off, while none of that name can be pressed.
fn is_off(scene: &Scene, label: &str) -> Option<String> {
    let bare = |name: &str| clean(name).trim().to_lowercase();
    let is_it = |one: &&Element| matches!(one.role, Role::Button | Role::Popup) && !bare(label).is_empty() && bare(&one.label) == bare(label);
    let all: Vec<_> = scene.tree.elements.iter().filter(is_it).collect();
    let is_so = !all.is_empty() && all.iter().all(|one| one.states.contains(&State::Disabled));
    let more = if is_file_picker(scene) {
        " Click the file itself in the list. If it is not there, write its name into \"Search\" and click it then."
    } else {
        " Mostly something has to be chosen or filled in first."
    };
    is_so.then(|| format!("not done: \"{}\" is there, but it {OFF}.{more}", clean(label)))
}
pub(crate) const OFF: &str = "cannot be pressed now";

/// The buttons of a file picker that take what is chosen there.
fn opens_what_is_chosen(label: &str) -> bool {
    matches!(label.trim().trim_end_matches(['…', '.']).to_lowercase().as_str(), "open" | "choose" | "select" | "add" | "import" | "attach" | "upload")
}
/// A picker of the system: files with their paths or places at its side, where they are, and a way out. A window to save in has a field for the name, and no "Open".
fn is_file_picker(scene: &Scene) -> bool {
    let has = |is_it: &dyn Fn(&Element) -> bool| scene.tree.elements.iter().any(|one| !one.in_page && is_it(one));
    let named = |one: &Element, name: &str| clean(&one.label).trim().trim_end_matches(':').eq_ignore_ascii_case(name);
    has(&|one| one.role == Role::Button && named(one, "cancel"))
        && (has(&|one| one.role == Role::List && named(one, "sidebar")) || has(&|one| one.role == Role::Popup && named(one, "where")))
        && !scene.asks_where_to_save()
}
/// The system says of a folder how many items it has. A file without an ending is rare, and then the user is asked.
fn is_folder(path: &std::path::Path, label: &str) -> bool {
    let counts = |text: &str| text.trim().split_once(' ').is_some_and(|(number, what)| number.parse::<u32>().is_ok() && what.starts_with("item"));
    path.extension().is_none() || label.rsplit_once(',').is_some_and(|(_, count)| counts(count))
}
/// "Open the folder", "open my project in there".
fn wants_a_folder(wish: &str) -> bool {
    let wish = wish.to_lowercase();
    crate::looks::words(&wish).any(|word| matches!(word, "folder" | "folders" | "directory" | "project" | "projects" | "workspace" | "repository" | "repo"))
}
const GOES_ON: &str = "this list goes on";
/// What leads on through a list, without the signs around it.
const MORE: [&str; 9] = ["next page", "next", "show more", "load more", "more results", "view more", "see more", "show all", "view all"];

/// A button or link that leads further in a list.
fn is_more(element: &Element) -> bool {
    let plain = clean(&element.label).trim().to_lowercase();
    matches!(element.role, Role::Button | Role::Link) && MORE.contains(&plain.trim_end_matches(['›', '»', '→', '>', ' ', '.', '…']))
}
fn part_shown(scene: &Scene) -> Option<String> {
    let is_open =
        |element: &&Element| !element.states.contains(&State::Disabled) && element.visible.is_some() && (element.in_page || element.role == Role::Text);
    let mut open = scene.tree.elements.iter().filter(is_open);
    open.find(|element| is_more(element) || is_page_of_more(&clean(&element.label).trim().to_lowercase())).map(|element| clean(&element.label))
}
/// "Page 4 of 4", or a button for the next page that cannot be pressed.
fn list_ends(scene: &Scene) -> bool {
    let is_last =
        |element: &Element| is_more(element) && element.states.contains(&State::Disabled) || is_last_page(&clean(&element.label).trim().to_lowercase());
    scene.tree.elements.iter().any(is_last)
}
/// What is pressed to see another part of a list or to put it into another order.
fn goes_through_a_list(label: &str) -> bool {
    let plain = label.trim().to_lowercase();
    let mut words = plain.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty());
    words.any(|word| matches!(word, "next" | "previous" | "page" | "pages" | "more" | "all" | "sort" | "sorted" | "order" | "first" | "last" | "filter"))
        || plain.chars().all(|sign| !sign.is_alphabetic())
}

/// What a menu of choices shows before anything was chosen: "Choose", "Please select…", "--".
fn is_no_choice(value: &str) -> bool {
    let words = value.to_lowercase();
    let mut words = words.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty() && *word != "please");
    match words.next() {
        None => !value.trim().is_empty(),
        Some(first) => matches!(first, "choose" | "select" | "pick"),
    }
}

fn is_browser(scene: &Scene) -> bool {
    Group::of(&scene.tree.app.id.0) == Some(Group::Browser)
}

/// "Page 1 of 4", "1–20 of 312": more than what stands here.
fn is_page_of_more(words: &str) -> bool {
    page_of(words).is_some_and(|(here, all)| here < all)
}
fn is_last_page(words: &str) -> bool {
    page_of(words).is_some_and(|(here, all)| here >= all)
}
/// "Page 2 of 4", "1–20 of 96".
fn page_of(words: &str) -> Option<(u64, u64)> {
    let (before, after) = words.split_once(" of ")?;
    let number = |text: &str| text.split(|sign: char| !sign.is_ascii_digit()).rfind(|part| !part.is_empty()).and_then(|part| part.parse::<u64>().ok());
    let is_short = words.chars().count() <= 30;
    let counts = before.starts_with("page ") || before.contains(['-', '–']) || before.starts_with("showing ");
    number(before).zip(number(after.split_whitespace().next().unwrap_or_default())).filter(|_| is_short && counts)
}

pub(crate) enum Aim {
    Right,
    /// It has named one control and numbered another. The name counts.
    At(Action),
    Wrong(String),
}

/// Whether the control with this number is the one the model speaks of.
fn aim(scene: &Scene, action: &Action, meant: Option<&str>) -> Aim {
    aim_among(scene, action, meant, &scene.choices().pressable)
}

/// `list` are the ids of everything that may be meant.
pub(crate) fn aim_among(scene: &Scene, action: &Action, meant: Option<&str>, list: &[String]) -> Aim {
    let (Some(meant), Action::Click(on) | Action::DoubleClick(on) | Action::RightClick(on)) = (meant, action) else { return Aim::Right };
    let Some(element) = scene.element(on) else { return Aim::Right };
    let with = |on: &str| match action {
        Action::DoubleClick(_) => Action::DoubleClick(on.into()),
        Action::RightClick(_) => Action::RightClick(on.into()),
        _ => Action::Click(on.into()),
    };
    // Two numbers and no name: nobody can know which of the two it means.
    if meant.strip_prefix('e').is_some_and(|number| !number.is_empty() && number.chars().all(|sign| sign.is_ascii_digit())) {
        let Some(other) = scene.element(meant).filter(|_| meant != on) else { return Aim::Right };
        let name = |element: &Element| clean(&element.label).chars().take(60).collect::<String>();
        return Aim::Wrong(format!(
            "not done: {on} is \"{}\", and {meant} is \"{}\". Which one do you mean? Write its id as on, and as label the words that stand on it.",
            name(element),
            name(other)
        ));
    }
    let wanted = telling(meant);
    // "||" is what it has seen drawn somewhere, and no name. With the number of something else it would press just anything.
    if !meant.chars().any(char::is_alphanumeric) && !scene.element(on).is_some_and(|element| element.label.trim() == meant.trim()) {
        return Aim::Wrong(format!(
            "not done: \"{}\" is no name in the list, and {on} is \"{}\". What is only drawn in the page is clicked with click_at, or done with a key.",
            clean(meant),
            clean(&element.label).chars().take(60).collect::<String>()
        ));
    }
    // "The button" names none.
    if wanted.is_empty() {
        return Aim::Right;
    }
    // "symbol of Slack" names a symbol by its app, and nothing but such a symbol.
    let whole = meant.to_ascii_lowercase();
    let of_app = whole.find("symbol of ").map(|at| meant[at + "symbol of ".len()..].trim_end_matches(')'));
    let wanted = of_app.map_or(wanted, telling);
    let meant = of_app.unwrap_or(meant);
    let called = |id: &str, element: &Element| {
        let app = scene.symbol_of(id);
        if of_app.is_some() && app.is_none() {
            return 0;
        }
        let value = element.value.iter().filter(|_| element.role != Role::Field);
        let shown: Vec<_> = std::iter::once(&element.label).chain(&element.names).chain(value).chain(&app).flat_map(|name| telling(name)).collect();
        // Apps write several words as one: "toggleBold:". What stands on a control is words, and "Spotlight" is no "Light".
        let inner: Vec<_> = element.identifier.iter().flat_map(|name| telling(name)).collect();
        let is_it = |word: &String| {
            let is_long = word.len() > 3;
            shown.iter().any(|known| known == word || is_long && known.starts_with(word.as_str()))
                || inner.iter().any(|known| known == word || is_long && known.contains(word.as_str()))
        };
        wanted.iter().filter(|word| is_it(word)).count()
    };
    // What the model writes as the name it has read in the list. If this control only has the words in some other name of its, or in part, and
    // another one is called just that, the number was the mistake.
    let is_named = |name: &str| name.trim().eq_ignore_ascii_case(meant.trim());
    let shown: Vec<_> = telling(&element.label);
    let says_it = wanted.iter().all(|word| shown.contains(word));
    let is_just_that = |id: &&String| scene.element(id).is_some_and(|other| is_named(&other.label));
    let is_elsewhere = !says_it && of_app.is_none() && (list.iter().any(|id| is_just_that(&id)) || word_on_page(scene, meant.trim()).is_some());
    // "Mark Silva as called", and this is "Mark Young as called" among others like it: then the word that is missing is the one that counts. Where nothing
    // else has these words it is only another word for the same thing.
    let has = |name: &[String], word: &String| name.iter().any(|known| known == word || word.len() > 3 && known.starts_with(word.as_str()));
    let (common, missing): (Vec<_>, Vec<_>) = wanted.iter().partition(|word| has(&shown, word));
    let is_like_it = |id: &String| {
        let other = scene.element(id).filter(|_| id != on).map(|other| telling(&other.label)).unwrap_or_default();
        other != shown && common.iter().all(|word| has(&other, word))
    };
    let is_another = !common.is_empty() && !missing.is_empty() && called(on, element) < wanted.len() && list.iter().any(is_like_it);
    if !is_elsewhere && !is_another && called(on, element) * 2 >= wanted.len() {
        return Aim::Right;
    }
    let fits: Vec<_> = list.iter().filter_map(|id| Some((id, scene.element(id)?))).filter(|(id, other)| called(id, other) == wanted.len()).collect();
    // The one with that number only has the words somewhere in its other names, and something else says just them.
    let fits: Vec<_> = fits.into_iter().filter(|(id, _)| !is_elsewhere || id.as_str() != on).collect();
    // "Play" is the button that says just that, before "Play" anything else.
    let exact: Vec<_> = fits.iter().filter(|(id, other)| is_named(&other.label) || scene.symbol_of(id).is_some_and(|app| is_named(&app))).copied().collect();
    let fits = if exact.is_empty() { fits } else { exact };
    if let [(on, first), rest @ ..] = &fits[..]
        && rest.iter().all(|(_, other)| !first.leads_to.is_empty() && other.leads_to == first.leads_to)
    {
        return Aim::At(with(on));
    }
    // It may be a mere word on the page. "EASY" in a game that is drawn is known to be harmless only as a place in the picture that was read.
    if (fits.is_empty() || is_elsewhere)
        && matches!(action, Action::Click(_))
        && let Some(word) = word_on_page(scene, meant.trim())
    {
        let place = if helios_actions::words::is_of_a_game(meant.trim()) { in_picture(scene, &word) } else { None };
        return Aim::At(place.unwrap_or_else(|| with(&on_top(scene, word))));
    }
    let label = clean(&element.label);
    let is_called = match scene.symbol_of(on) {
        _ if !label.trim().is_empty() => format!("is called \"{}\"", label.chars().take(60).collect::<String>()),
        Some(app) => format!("is the symbol of {app}"),
        None if matches!(element.role, Role::Field | Role::TextArea) => "is a text field without a name, and type writes into it".to_string(),
        None => "has no name".to_string(),
    };
    let name = |(id, other): &(&String, &Element)| {
        let whose = scene.symbol_of(id).map_or_else(String::new, |app| format!(" (symbol of {app})"));
        format!("{id} \"{}\"{whose}", clean(&other.label).chars().take(60).collect::<String>())
    };
    let more = if fits.is_empty() {
        "Nothing in the list is called what you wrote.".to_string()
    } else {
        format!("These are called what you wrote: {}.", fits.iter().take(5).map(name).collect::<Vec<_>>().join(", "))
    };
    let point = if scene.view.is_some() { " If you see it in the picture only, use click_at." } else { "" };
    Aim::Wrong(format!("not done: {on} {is_called}. {more}{point} Look at the list again, and write what stands on the control you choose."))
}

/// The text on a page that says just this. Of two, such as one among the suggested and one among all, the first. With more of them nobody knows which is
/// meant. It is clicked as itself and not as a place, so that it is looked up once more right before the click: a list that slides open moves.
fn word_on_page(scene: &Scene, word: &str) -> Option<String> {
    let is_word = |element: &Element| element.in_page && matches!(element.role, Role::Text | Role::Heading) && element.visible.is_some();
    let all: Vec<_> = scene
        .choices()
        .any
        .into_iter()
        .filter(|id| scene.element(id).is_some_and(|one| is_word(one) && one.label.trim().eq_ignore_ascii_case(word)))
        .take(3)
        .collect();
    if all.len() < 3 { all.into_iter().next() } else { None }
}

/// What a click on this word would hit, if the list can say: the smallest control over its middle that is called this as well. The rules judge that, and
/// not the word. A control of another name may just as well lie behind a list that has opened over it, and the list cannot tell which. Then it is the
/// word itself, which is only clicked if the app says at that moment that the word lies there.
fn on_top(scene: &Scene, word: String) -> String {
    let Some((at, wanted)) = scene.element(&word).and_then(|one| Some((Scene::middle(one)?, telling(&one.label)))) else { return word };
    let area = |element: &Element| element.visible.map_or(f64::MAX, |part| part.width * part.height);
    let is_called = |one: &Element| {
        let known: Vec<_> = std::iter::once(&one.label).chain(&one.names).flat_map(|name| telling(name)).collect();
        wanted.iter().all(|word| known.contains(word))
    };
    // Only in the window of the word: at the same place another window may have anything.
    let covers = |id: &&String| {
        scene.window_of(id) == scene.window_of(&word)
            && scene.element(id).is_some_and(|one| !one.role.is_content() && one.visible.is_some_and(|part| part.contains(at)) && is_called(one))
    };
    let pressable = scene.choices().pressable;
    let least = pressable.iter().filter(covers).min_by(|one, other| {
        let of = |id: &String| scene.element(id).map_or(f64::MAX, area);
        of(one).total_cmp(&of(other))
    });
    least.cloned().unwrap_or(word)
}

/// What is meant if nothing is named: the largest in the active window.
pub(crate) fn largest_to_scroll(scene: &Scene) -> Option<String> {
    let size = |id: &String| scene.element(id).map_or(0.0, |element| element.frame.width * element.frame.height);
    let front = scene.choices().scrollable.into_iter().filter(|id| scene.window_of(id).is_none());
    front.max_by(|one, other| size(one).total_cmp(&size(other)))
}

/// The middle of this control as a place in the picture.
fn in_picture(scene: &Scene, id: &str) -> Option<Action> {
    let (seen, at) = (scene.view.as_ref()?.picture.captured, scene.element(id)?.visible?);
    let (x, y) = ((at.x + at.width / 2.0 - seen.x) / seen.width * 1000.0, (at.y + at.height / 2.0 - seen.y) / seen.height * 1000.0);
    let is_inside = |place: &f64| (0.0..=1000.0).contains(place);
    (is_inside(&x) && is_inside(&y)).then(|| Action::ClickAt { x: x.round() as u16, y: y.round() as u16 })
}

/// An action as something that was done.
fn in_past(scene: Option<&Scene>, action: &Action) -> String {
    let name = |id: &String| {
        if let Some(app) = scene.and_then(|scene| scene.symbol_of(id)) {
            return format!("the symbol of {app}");
        }
        let label = scene.and_then(|scene| scene.element(id)).map(|element| clean(&element.label)).unwrap_or_default();
        format!("\"{}\"", label.chars().take(80).collect::<String>())
    };
    match action {
        Action::Click(on) => format!("clicked {}", name(on)),
        Action::DoubleClick(on) => format!("clicked {} twice", name(on)),
        Action::RightClick(on) => format!("clicked {} with the right button", name(on)),
        Action::Hover(on) => format!("moved the pointer to {}", name(on)),
        Action::Type { on, text, .. } => format!("wrote \"{text}\" into {}", name(on)),
        Action::Press { keys, times } => format!("pressed {keys} {times} times"),
        Action::Keypad(text) => format!("typed \"{text}\""),
        Action::Scroll { on, .. } => format!("scrolled {}", name(on)),
        Action::Drag { from, to } => format!("dragged {} to {}", name(from), name(to)),
        Action::Menu(path) => format!("chose {} from the menu", path.join(" > ")),
        Action::OpenApp(what) | Action::OpenPath(what) => format!("opened {what}"),
        Action::ClickAt { .. } => "clicked a place in the picture".into(),
        Action::KeepClicking { what, .. } => format!("clicked \"{}\" in the picture again and again", clean(what)),
        Action::ClickSeen(what) => format!("clicked \"{}\" in the picture", clean(what)),
        Action::DragAt { .. } => "dragged something in the picture to another place".into(),
        Action::DragSeen { what, to } => format!("dragged \"{}\" to \"{}\" in the picture", clean(what), clean(to)),
        Action::Look(_) | Action::Wait { .. } => "looked and waited".into(),
    }
}

/// The words of a name that tell it from others.
fn telling(name: &str) -> Vec<String> {
    const EMPTY: [&str; 19] =
        ["the", "a", "an", "button", "link", "field", "tab", "icon", "item", "box", "on", "in", "of", "to", "for", "text", "menu", "e", "and"];
    let words = name
        .to_lowercase()
        .split(|sign: char| !sign.is_alphanumeric())
        .filter(|word| !word.is_empty() && !EMPTY.contains(word))
        .map(String::from)
        .collect::<Vec<_>>();
    // "New Tab" is more than "new".
    if words.len() < 2 {
        name.to_lowercase()
            .split(|sign: char| !sign.is_alphanumeric())
            .filter(|word| !word.is_empty() && !["the", "a", "an", "button", "link", "icon"].contains(word))
            .map(String::from)
            .collect()
    } else {
        words
    }
}

/// The app, its window, and where the chosen tab stands in it, in whole points.
pub(crate) type TabPlace = (u32, Option<helios_platform::WindowMark>, Option<(i64, i64)>);
pub(crate) fn tab_place(scene: &Scene) -> TabPlace {
    let is_on = |element: &Element| element.states.iter().any(|state| matches!(state, State::Selected | State::On));
    let tab = scene.tree.elements.iter().find(|element| element.role == Role::Tab && !element.in_page && is_on(element));
    (scene.tree.app.pid, scene.window, tab.map(|tab| (tab.frame.x.round() as i64, tab.frame.y.round() as i64)))
}
/// Shortcuts of a browser that surely stay in the tab.
const STAYS: &str = "cmd+l cmd+a cmd+c cmd+v cmd+x cmd+z cmd+f cmd+g cmd+r cmd+left cmd+right cmd+up cmd+down cmd+equal cmd+minus cmd+0";

/// Whether the user wants the page in front to go: "go to example.com in this tab".
fn may_replace(by_user: &str) -> bool {
    let last = by_user.trim().lines().last().unwrap_or_default().to_lowercase();
    ["this tab", "same tab", "current tab", "in here"].iter().any(|words| last.contains(words))
}

/// Whether these words name the control: at least half of what is written on it, and every word of a short one.
pub(crate) fn speaks_of(words: &str, label: &str) -> bool {
    let bare =
        |text: &str| text.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect::<Vec<_>>();
    let (said, name) = (bare(words), bare(label));
    let known = name.iter().filter(|word| said.contains(word)).count();
    known > 0 && if name.len() < 3 { known == name.len() } else { known * 2 >= name.len() }
}

/// Whether the user has written a path. A model may only repeat one: whatever it writes by itself is made up.
pub(crate) fn names_a_path(by_user: &str) -> bool {
    let is_path = |word: &str| word.len() > 2 && (word.starts_with("~/") || word.starts_with('/'));
    by_user.split_whitespace().any(|word| is_path(word.trim_matches(['"', '\'', '`', '(', ')'])))
}

/// Whether what is written into an address is to be opened. Not if writing it is all that was asked for.
fn goes_there(by_user: &str) -> bool {
    let last = by_user.trim().lines().last().unwrap_or_default().to_lowercase();
    !last.split(|sign: char| !sign.is_alphanumeric()).any(|word| matches!(word, "type" | "write" | "enter" | "without" | "don" | "dont" | "not"))
}

/// Keys of a calculator, and "Next" on the way to page five: they are pressed again and again.
pub(crate) fn goes_step_by_step(label: &str) -> bool {
    let first = label.split_whitespace().next().unwrap_or_default().to_lowercase();
    const STEPS: [&str; 10] = ["next", "previous", "back", "forward", "skip", "increase", "decrease", "increment", "decrement", "delete"];
    (1..3).contains(&label.chars().count()) || STEPS.contains(&first.as_str())
}

fn seat_name(app: &Option<App>) -> String {
    app.as_ref().map(|app| app.name.clone()).unwrap_or_default()
}

/// What a seat knows between two actions, for whoever cannot keep the seat itself: another program calls again whenever it likes,
/// and nothing that borrows the screen may wait for that.
pub(crate) struct Kept {
    pub work: Work,
    now: Option<(Scene, String, Epoch)>,
    steps: usize,
    failures: usize,
    tried: HashMap<u64, (usize, bool)>,
    pressed: Option<(Element, usize)>,
    in_vain: HashMap<String, (usize, usize)>,
    is_own_tab: bool,
    own_place: Option<TabPlace>,
    numbers: Numbers,
    last_wrong: Option<String>,
    lists_nothing: Option<u32>,
    looked_at: Option<u32>,
    windows: Option<Seen>,
    drawn: Option<String>,
    has_looked: bool,
    in_a_row: (String, usize),
}

impl Kept {
    /// `first` is the number before that of the first control.
    pub fn new(work: Work, first: usize) -> Self {
        Self {
            work,
            now: None,
            steps: 0,
            failures: 0,
            tried: HashMap::new(),
            pressed: None,
            in_vain: HashMap::new(),
            is_own_tab: false,
            own_place: None,
            numbers: Numbers { last: first, ..Numbers::default() },
            last_wrong: None,
            lists_nothing: None,
            looked_at: None,
            windows: None,
            drawn: None,
            has_looked: false,
            in_a_row: (String::new(), 0),
        }
    }

    /// The window as it was last seen, if nothing was done there since.
    pub(crate) fn scene(&self) -> Option<&Scene> {
        self.now.as_ref().map(|(scene, ..)| scene)
    }

    /// To this app. What was seen or pressed in another one says nothing about it.
    pub fn turn_to(&mut self, app: App) {
        if self.work.app.pid != app.pid {
            (self.now, self.pressed, self.is_own_tab) = (None, None, false);
            self.in_vain.clear();
        }
        self.work.app = app;
    }

    /// What was seen no longer counts.
    pub fn forget_look(&mut self) {
        self.now = None;
    }
}

impl<'a> Seat<'a> {
    /// One that has not looked at anything yet.
    pub fn new(screen: &'a Screen, work: Work) -> Self {
        Self {
            screen,
            work,
            now: None,
            steps: 0,
            limit: MANY_STEPS,
            failures: 0,
            last: None,
            tried: HashMap::new(),
            is_challenged: false,
            sight: None,
            about_picture: "",
            pressed: None,
            pressed_role: None,
            numbers: Numbers::default(),
            meant: None,
            last_wrong: None,
            in_vain: HashMap::new(),
            is_own_tab: false,
            own_place: None,
            sat_by_itself: false,
            only_shows: false,
            memory: Default::default(),
            acted_in: None,
            was_told_no_file: false,
            may_use: vec![],
            has_seen_the_end: false,
            sent_back: HashSet::new(),
            lists_nothing: None,
            looked_at: None,
            windows: None,
            trail: Trail::default(),
            searched: None,
            typed: None,
            closer: None,
            has_looked: false,
            is_watching: false,
            is_brief: false,
            drawn: None,
            in_a_row: (String::new(), 0),
            did: None,
            missed: vec![],
            commands: (0, vec![]),
            was_broken_off: false,
        }
    }

    /// Takes up what was kept, and a second time puts it away again.
    pub fn swap(&mut self, kept: &mut Kept) {
        use std::mem::swap;
        swap(&mut self.work, &mut kept.work);
        swap(&mut self.now, &mut kept.now);
        swap(&mut self.steps, &mut kept.steps);
        swap(&mut self.failures, &mut kept.failures);
        swap(&mut self.tried, &mut kept.tried);
        swap(&mut self.pressed, &mut kept.pressed);
        swap(&mut self.in_vain, &mut kept.in_vain);
        swap(&mut self.is_own_tab, &mut kept.is_own_tab);
        swap(&mut self.own_place, &mut kept.own_place);
        swap(&mut self.numbers, &mut kept.numbers);
        swap(&mut self.last_wrong, &mut kept.last_wrong);
        swap(&mut self.looked_at, &mut kept.looked_at);
        swap(&mut self.lists_nothing, &mut kept.lists_nothing);
        swap(&mut self.windows, &mut kept.windows);
        swap(&mut self.drawn, &mut kept.drawn);
        swap(&mut self.has_looked, &mut kept.has_looked);
        swap(&mut self.in_a_row, &mut kept.in_a_row);
    }
}

impl Seat<'_> {
    pub(crate) fn hand(&self) -> &Hand {
        &self.screen.hand
    }

    /// The control that is called this, for somebody who has the words and not the number. None if there is none, or nobody can say which.
    pub(crate) fn named(&self, label: &str) -> Option<String> {
        // Several that are called exactly this are no reason to take another one that is only called something like it.
        if self.is_named_exactly(label) {
            return self.named_exactly(label);
        }
        self.now.as_ref().and_then(|(scene, ..)| {
            let wanted = telling(label);
            let pressable = scene.choices().pressable;
            let all: Vec<_> = pressable.iter().filter_map(|id| Some((id, telling(&scene.element(id)?.label)))).collect();
            // First whoever has all the words, and of these the one with the fewest others. "Pause" is "Pause (k)" before "Pause all downloads".
            let fits = all.iter().filter(|(_, words)| !wanted.is_empty() && wanted.iter().all(|word| words.contains(word)));
            let fewest = fits.clone().map(|(_, words)| words.len()).min();
            if let Some(fewest) = fewest {
                // The page and the app itself both have something like it.
                let in_page = |(id, _): &(&String, Vec<String>)| scene.element(id).is_some_and(|element| element.in_page);
                if fits.clone().any(in_page) && !fits.clone().all(in_page) {
                    return None;
                }
                return the_one(scene, &fits.filter(|(_, words)| words.len() == fewest).map(|(id, _)| *id).collect::<Vec<_>>());
            }
            // Long names, such as those of tabs and videos, are often cut or written a little differently.
            let shared = |words: &Vec<String>| wanted.iter().filter(|word| words.contains(word)).count();
            let most = all.iter().map(|(_, words)| shared(words)).max().filter(|most| wanted.len() >= 3 && most * 3 >= wanted.len() * 2)?;
            the_one(scene, &all.iter().filter(|(_, words)| shared(words) == most).map(|(id, _)| *id).collect::<Vec<_>>())
        })
    }

    /// The control with just these words on it, without the key in brackets that some pages write behind them.
    pub(crate) fn named_exactly(&self, label: &str) -> Option<String> {
        let (scene, ..) = self.now.as_ref()?;
        let fits = self.all_named_exactly(label);
        the_one(scene, &fits.iter().collect::<Vec<_>>())
    }

    /// The one word in the page that says just this, where nothing that can be pressed does. Some pages make lists of mere words that listen to a click all
    /// the same, such as the languages of Wikipedia. What the word says is judged like the name of a button.
    pub(crate) fn word(&self, label: &str) -> Option<String> {
        let (scene, ..) = self.now.as_ref()?;
        let wanted = clean(label).trim().to_lowercase();
        let is_it = |element: &&Element| {
            element.in_page && element.role == Role::Text && element.visible.is_some() && clean(&element.label).trim().to_lowercase() == wanted
        };
        let all = scene.choices().any;
        let mut fits = all.iter().filter(|id| !wanted.is_empty() && scene.element(id).as_ref().is_some_and(is_it));
        // A list of languages has the usual ones once more at its top. Both mean the same, as with nothing else.
        let word = fits.next().filter(|_| fits.next().is_none() || helios_actions::words::is_a_language(label)).cloned()?;
        Some(on_top(scene, word))
    }

    /// The control beside the one with this label that is called like the part the user has named. On a page with many things each has its own, and the one
    /// that belongs to it stands close by. None if there is none, or two as close.
    pub(crate) fn part_beside(&self, label: &str, part: &str) -> Option<String> {
        const CLOSE: f64 = 90.0;
        let (scene, ..) = self.now.as_ref()?;
        let named = self.named(label)?;
        let of = scene.element(&named).filter(|one| one.in_page)?.visible?.center();
        let far = |element: &Element| element.visible.map(|part| (part.center().y - of.y).abs());
        let mut all: Vec<_> = scene
            .choices()
            .pressable
            .iter()
            .filter(|id| scene.window_of(id) == scene.window_of(&named))
            .filter_map(|id| scene.element(id))
            .filter(|one| one.in_page && one.label.chars().count() <= 40 && crate::looks::names_part(&one.label, part))
            .filter_map(|one| Some((far(one)?, one.label.clone())))
            .filter(|(far, _)| *far <= CLOSE)
            .collect();
        all.sort_by(|one, other| one.0.total_cmp(&other.0));
        match &all[..] {
            [(_, label)] => Some(label.clone()),
            [(near, label), (next, _), ..] if near + 4.0 < *next => Some(label.clone()),
            _ => None,
        }
    }

    /// Whether the tab that is called this is in front.
    pub(crate) fn is_the_front_tab(&self, label: &str) -> bool {
        let Some(tab) = self.named(label).and_then(|id| self.scene()?.element(&id).cloned()) else { return false };
        tab.role == Role::Tab && !tab.in_page && tab.states.iter().any(|state| matches!(state, State::Selected | State::On))
    }

    /// Where the tab stands that is in front. Its title may change with every second of a film.
    pub(crate) fn front_tab(&self) -> Option<(i64, i64)> {
        self.scene().and_then(|scene| tab_place(scene).2)
    }
    /// Where the tab of this name stands, if it is one.
    pub(crate) fn tab_called(&self, label: &str) -> Option<(i64, i64)> {
        let tab = self.named(label).and_then(|id| self.scene()?.element(&id)).filter(|one| one.role == Role::Tab && !one.in_page)?;
        Some((tab.frame.x.round() as i64, tab.frame.y.round() as i64))
    }

    /// Whether the tab in front is called this.
    pub(crate) fn is_tab_in_front(&self, label: &str) -> bool {
        let Some((scene, ..)) = &self.now else { return false };
        let wanted = telling(label);
        let in_front = |element: &&Element| !element.in_page && element.role == Role::Tab && element.states.contains(&State::Selected);
        !wanted.is_empty() && scene.tree.elements.iter().find(in_front).is_some_and(|tab| telling(&tab.label) == wanted)
    }

    /// Whether anything at all is called this. There may be several.
    pub(crate) fn is_named_exactly(&self, label: &str) -> bool {
        !self.all_named_exactly(label).is_empty()
    }

    fn all_named_exactly(&self, label: &str) -> Vec<String> {
        let Some((scene, ..)) = &self.now else { return vec![] };
        let bare = |name: &str| {
            let name = without_key(name);
            clean(name).trim().trim_end_matches(')').rsplit_once(" (").map_or(clean(name).trim().to_lowercase(), |(name, key)| {
                if key.chars().count() <= 2 { name.trim().to_lowercase() } else { clean(name).trim().trim_end_matches(')').to_lowercase() }
            })
        };
        let wanted = bare(label);
        let pressable = scene.choices().pressable;
        pressable.into_iter().filter(|id| scene.element(id).is_some_and(|element| !wanted.is_empty() && bare(&element.label) == wanted)).collect()
    }

    /// The field that is called this, or the one that has the keyboard, or the only one there is.
    pub(crate) fn field(&self, into: &str) -> Option<String> {
        // "Field Name" is the field that is called "Name", unless one is called just that.
        let bare = into.trim().trim_start_matches("the ").trim_start_matches("The ");
        let kinds = ["field", "Field", "input", "Input", "box"];
        let without =
            |kind: &&str| bare.strip_prefix(*kind).filter(|rest| rest.starts_with(' ')).or_else(|| bare.strip_suffix(*kind).filter(|rest| rest.ends_with(' ')));
        let kind = kinds.iter().find_map(without).filter(|rest| !rest.trim().is_empty());
        let other = kind.map(|rest| rest.trim_matches([' ', '"', '\'']));
        self.field_called(into).or_else(|| self.field_called(other?))
    }

    fn field_called(&self, into: &str) -> Option<String> {
        let (scene, ..) = self.now.as_ref()?;
        let editable = scene.choices().editable;
        let wanted = telling(into);
        if !wanted.is_empty() {
            // "Search" is the field of the page. The line with the address is often called "Address and search bar", and what is typed there takes the page away.
            let is_address = |id: &str| {
                scene.element(id).is_some_and(|field| {
                    !field.in_page
                        && field.role == Role::Field
                        && crate::act::leads_somewhere(&self.work.app, field)
                        && field.value.as_deref().is_some_and(|value| !value.trim().is_empty())
                })
            };
            let all: Vec<_> = editable.iter().filter_map(|id| Some((id, telling(&scene.element(id)?.label)))).collect();
            let is_meant =
                |id: &str, words: &[String]| words.len() == wanted.len() || wanted.iter().any(|word| word == "address" || word == "url") || !is_address(id);
            let fits = all.iter().filter(|(id, words)| wanted.iter().all(|word| words.contains(word)) && is_meant(id, words));
            let fewest = fits.clone().map(|(_, words)| words.len()).min()?;
            return the_one(scene, &fits.filter(|(_, words)| words.len() == fewest).map(|(id, _)| *id).collect::<Vec<_>>());
        }
        let has_keyboard = |id: &&String| scene.window_of(id).is_none() && scene.element(id).is_some_and(|element| element.states.contains(&State::Focused));
        editable.iter().find(has_keyboard).or(editable.first().filter(|_| editable.len() == 1)).cloned()
    }

    /// What it has looked at, as it was read.
    pub(crate) fn scene(&self) -> Option<&Scene> {
        self.now.as_ref().map(|(scene, ..)| scene)
    }

    /// Whether it works in that app now.
    pub(crate) fn is_in(&self, name: &str, find: &dyn Fn(&str) -> Option<String>) -> bool {
        find(name).is_some_and(|name| name.eq_ignore_ascii_case(&self.work.app.name))
    }

    /// What sort of thing the last click was on.
    pub(crate) fn pressed_role(&self) -> Option<Role> {
        self.pressed_role
    }

    /// Whether the last thing it pressed was a control that opens a menu of choices.
    pub(crate) fn pressed_a_choice(&self) -> bool {
        self.pressed_role == Some(Role::Popup)
    }

    /// What the control of this name shows as chosen.
    pub(crate) fn shown_choice(&self, name: &str) -> Option<String> {
        let (scene, ..) = self.now.as_ref()?;
        let wanted = telling(name);
        scene.tree.elements.iter().find(|element| element.role == Role::Popup && telling(&element.label) == wanted).and_then(|popup| popup.value.clone())
    }

    /// The other apps that are open, by name.
    pub(crate) fn others(&self) -> Vec<String> {
        others(&self.screen.hand, self.work.app.pid)
    }

    /// What can be scrolled: the largest of them.
    pub(crate) fn scrollable(&self) -> Option<String> {
        largest_to_scroll(&self.now.as_ref()?.0)
    }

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
        self.wait(&|_| (), stop)?;
        let app = self.work.app.clone();
        let empty = Tree {
            app,
            window: None,
            menu: vec![],
            elements: vec![],
            default_button: None,
            menu_is_open: false,
            truncated: false,
            skipped: false,
            is_unsure: false,
            has_vault: false,
            beside: vec![],
        };
        self.now = Some((Scene::new(empty), String::new(), self.screen.hand.arbiter.epoch()));
        let line = self.act(&Step { action: Action::OpenApp(real), expect: String::new() }, stop, &|_, _, _| false)?;
        Ok((line, self.last.clone()))
    }

    /// Until nothing holds Helios any more, or this work was stopped meanwhile: a stop of it alone is nothing the arbiter knows of.
    fn wait(&self, report: &dyn Fn(Phase), stop: StopToken) -> Result<()> {
        let arbiter = &self.screen.hand.arbiter;
        if arbiter.current().is_some_and(|hold| hold != Hold::Voice) {
            report(Phase::Paused);
        }
        while arbiter.current().is_some_and(|hold| hold != Hold::Stopped) {
            self.screen.hand.signal.check(stop)?;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        arbiter.wait_until_clear()
    }

    /// Says what is missing and waits for it. False if it has not come.
    fn wait_for(&self, what: Permission, report: &dyn Fn(Phase), stop: StopToken) -> Result<bool> {
        let (hand, app) = (&self.screen.hand, &self.work.app);
        // Whoever gives it uses the mouse and the keyboard, and takes nothing over by that.
        if let Some(takeover) = &self.screen.takeover {
            takeover.stop();
        }
        hand.allowance.permissions.ask(what, (what == Permission::Control).then_some(&app.id));
        report(Phase::Helper(how_to_give(what, &app.name)));
        let is_there = |permissions: &dyn Permissions| match what {
            Permission::Screen => permissions.state(what) == Allowed::All,
            _ => permissions.may_control(&app.id),
        };
        let has_come = hand.allowance.wait(is_there, &hand.signal, stop);
        if let Some(takeover) = &self.screen.takeover {
            takeover.start();
        }
        has_come
    }

    /// The window as it is now, in words for the model. All of it comes from the screen.
    pub fn look(&mut self, report: &dyn Fn(Phase), stop: StopToken) -> Result<String> {
        self.now = None;
        if self.screen.hand.arbiter.current().is_some_and(|hold| hold != Hold::Voice) {
            self.trail.take_over();
            (self.searched, self.typed) = (None, None);
        }
        self.wait(report, stop)?;
        // Before reading: whatever happens from here on makes the picture old.
        let epoch = self.screen.hand.arbiter.epoch();
        if self.steps == 0 {
            report(Phase::Reading(self.work.app.name.clone()));
        }
        if let Some(cursor) = self.screen.hand.cursor.as_ref().filter(|_| !self.is_watching) {
            cursor.show(helios_platform::Cursor::Observing);
        }
        let may_control = self.screen.hand.may_control(&self.work.app);
        if !may_control && !self.wait_for(Permission::Control, report, stop)? {
            return Err(Problem::about(ErrorCode::ControlNotAllowed, &self.work.app.name));
        }
        if self.looked_at.replace(self.work.app.pid) != Some(self.work.app.pid) {
            self.screen.hand.wake(&self.work.app, stop)?;
        }
        let since = Instant::now();
        let mut scene = self.screen.hand.read(&self.work.app)?;
        // Nobody has waited for this page yet, or it was not done when that was given up.
        // Whoever only watches takes everything as it is.
        let is_known_drawing = |scene: &Scene, drawn: &Option<String>| scene.is_only_drawn() && drawn.as_ref() == Some(&scene.whereabouts().1);
        if !self.is_watching && (self.steps == 0 && !self.is_brief || scene.is_loading() && !is_known_drawing(&scene, &self.drawn)) {
            scene = self.screen.hand.calm(&self.work.app, scene, stop)?;
            self.drawn = scene.is_only_drawn().then(|| scene.whereabouts().1);
        }
        let has_nothing = |scene: &Scene| !scene.is_closed && !scene.is_loading() && scene.choices().pressable.is_empty();
        let pid = Some(self.work.app.pid);
        if !self.is_watching && self.lists_nothing != pid && has_nothing(&scene) {
            scene = self.screen.hand.fills(&self.work.app, scene, &has_nothing, stop)?;
            self.lists_nothing = pid.filter(|_| has_nothing(&scene));
        }
        let since = if self.steps == 0 && !self.is_watching { Instant::now() } else { since };
        let closer = self.closer.take();
        if closer.as_deref() == Some("screen") {
            scene.others = self.screen.hand.bars();
        }
        scene.ids = self.numbers.of(&scene);
        if self.sight.as_mut().is_some_and(Sight::is_waiting_for_permission) {
            self.wait_for(Permission::Screen, report, stop)?; // without it, it goes on with the list
        }
        let hand = &self.screen.hand;
        // The other browsers in a picture of the whole screen.
        let mut beside = vec![];
        if let Some(sight) = self.sight.as_mut().filter(|_| !self.is_brief && !scene.is_closed)
            && hand.vault(&self.work.app) == Vault::No
            && !scene.tree.has_vault
        {
            // The display the window is on, or else the one with the pointer.
            let at = scene.tree.window.as_ref().map_or_else(|| hand.fingers.pointer(), |window| window.frame.center());
            // A picture of the display would show every window there. If one of this app may not be seen, the active one is pictured alone.
            let display = hand
                .around
                .display_at(at)
                .filter(|display| closer.as_deref() != Some("window") && !scene.hides_a_window(*display) && !hand.signed_in.is_narrow(&hand.apps.running()));
            (scene.view, self.about_picture) = match display {
                Some(display) => {
                    beside = hand.shown_browsers(display, self.work.app.pid);
                    sight.see_screen(&scene, (display, hand.hides()), since, &hand.arbiter)
                }
                None => sight.see(&scene, since, &hand.arbiter),
            };
        }
        // A code may have been typed while the picture was made, into any window that was read. Then what the window is now counts, and nothing is kept
        // of what was read before.
        let has_secret_field = |tree: &Tree| needs_user::lingers(&tree.elements) || tree.beside.iter().any(|window| needs_user::lingers(&window.elements));
        if let Some(covered) = scene.view.as_ref().map(|view| view.picture.captured).filter(|_| has_secret_field(&scene.tree)) {
            let mut now = hand.read(&self.work.app)?;
            if now.is_closed || now.tree.has_vault || now.hides_a_window(covered) {
                if !now.is_closed {
                    now.others = std::mem::take(&mut scene.others);
                }
                now.ids = self.numbers.of(&now);
                now.view = scene.view.take();
                (scene, self.about_picture) = (now, "");
            }
        }
        if scene.is_closed {
            if let Some(sight) = &mut self.sight {
                sight.close();
            }
            (scene.view, self.about_picture) = (None, "");
        }
        if scene.view.as_ref().is_some_and(|view| scene.hides_a_window(view.picture.captured)) {
            if let Some(sight) = &mut self.sight {
                sight.close();
            }
            (scene.view, self.about_picture) = (None, WINDOW_CLOSED);
        }
        // Also after the picture: a tab may have been changed while it was made.
        let vault = if scene.view.is_some() { hand.vault_now(&self.work.app) } else { hand.vault(&self.work.app) };
        if vault == Vault::InFront {
            return Err(Problem::new(ErrorCode::VaultInFront));
        }
        // Each of them asked anew, now that the picture is made. The window alone does not show them.
        let is_beside = scene.view.as_ref().is_some_and(|view| view.is_screen) && beside.iter().any(|app| hand.vault_now(app) != Vault::No);
        if (vault != Vault::No || scene.tree.has_vault || is_beside)
            && let Some(sight) = &mut self.sight
        {
            sight.close();
            (scene.view, self.about_picture) = (None, VAULT_OPEN);
        }
        let mut words = if scene.is_closed { CLOSED.into() } else { in_words(&scene) };
        if closer.as_deref() == Some("screen") && scene.others.is_empty() {
            words += "The Dock and the menu bar could not be read.\n";
        }
        words += &self.windows_since(&scene);
        if is_known_drawing(&scene, &self.drawn) {
            words += "This page is one drawing, so nothing of it is in the list. Use the picture, keys and click_at.\n";
        } else if scene.is_loading() {
            words += "This page is still loading. Wait for it before you judge it.\n";
        } else if scene.is_cut_off() {
            words += "The browser could not reach this page, so nothing of it is here. Press cmd+r once to load it again. If it still does not come, tell the user that the page cannot be reached.\n";
        }
        self.trail.seen(&scene.tree);
        self.memory.see(&scene, &words);
        self.has_seen_the_end |= list_ends(&scene);
        self.notice(&scene);
        self.now = Some((scene, words.clone(), epoch));
        Ok(words)
    }

    /// The name of the app it has worked in, if that is no longer there and nobody wanted that. What was done there may be gone with it.
    pub(crate) fn has_quit(&self) -> Option<String> {
        const CLOSES: [&str; 8] = ["quit", "close", "exit", "end", "kill", "restart", "leave", "uninstall"];
        let app = self.acted_in.as_ref().filter(|app| app.pid != self.screen.hand.own_pid)?;
        let is_wanted = crate::looks::words(&self.work.by_user.to_lowercase()).any(|word| CLOSES.contains(&word));
        (!is_wanted && !self.screen.hand.apps.runs(app)).then(|| clean(&app.name))
    }

    /// What stood on pages and windows it has looked at for this, and is not among these words.
    pub(crate) fn seen_before(&self, shown: &str) -> String {
        self.memory.beside(shown)
    }

    /// Where something of this name stood, if that is not in front now.
    pub(crate) fn where_stood(&self, label: &str) -> Option<memory::Stood> {
        self.memory.where_stood(label)
    }

    /// Whether the window says itself that it shows only a part of a list: another page, or more to load.
    pub(crate) fn shows_a_part(&self) -> Option<String> {
        part_shown(self.scene()?)
    }

    /// Why this cannot be pressed, if it is there and off.
    pub(crate) fn is_off(&self, label: &str) -> Option<String> {
        is_off(self.scene()?, label)
    }

    /// The button that turns this list back by a page, if it can be pressed.
    pub(crate) fn turns_back(&self) -> Option<String> {
        let is_it = |element: &&Element| {
            let plain = clean(&element.label).trim().to_lowercase();
            let plain = plain.trim_matches(['‹', '«', '←', '<', ' ']);
            let is_open = element.in_page && element.visible.is_some() && !element.states.contains(&State::Disabled);
            is_open && matches!(element.role, Role::Button | Role::Link) && matches!(plain, "previous page" | "previous" | "prev")
        };
        self.scene()?.tree.elements.iter().find(is_it).map(|element| element.label.clone())
    }

    /// Somebody is chosen in a list that goes on, and what was asked for can only be told from all of it. Sent back once for each page: whoever does the same
    /// again has a reason, such as a list that is sorted.
    fn sends_back_a_choice(&mut self, scene: &Scene, action: &Action) -> Option<String> {
        let Action::Click(on) = action else { return None };
        let weighs = self.work.by_user.lines().last().is_some_and(crate::looks::weighs);
        if self.work.is_for_program || !weighs || self.has_seen_the_end || list_ends(scene) {
            return None;
        }
        let chosen = scene.element(on).filter(|one| one.in_page || !is_browser(scene)).map(|one| clean(&one.label))?;
        let part = part_shown(scene).filter(|_| !goes_through_a_list(&chosen))?;
        let mut page = DefaultHasher::new();
        scene.tree.elements.iter().for_each(|one| one.label.hash(&mut page));
        self.sent_back.insert(page.finish()).then(|| {
            format!(
                "not done: {GOES_ON} (\"{part}\"), and you have not seen the end of it. Look at the other pages first, and compare them all. Only if the list is sorted so that nothing better can \
                 come, press \"{chosen}\" again."
            )
        })
    }

    /// "Open" in a file picker while no file is chosen there, only a place or a folder. Some apps then open the whole folder, and put it in place of what the
    /// user has open. Sent back once, and then they are asked. Not if it is a folder they want.
    fn sends_back_a_folder(&mut self, scene: &Scene, action: &Action, stop: StopToken) -> Option<(String, Verdict)> {
        let pressed = match action {
            Action::Click(on) => scene.element(on).filter(|one| one.role == Role::Button).map(|one| clean(&one.label)),
            Action::Press { keys, .. } if keys.is("return") => Some(scene.tree.default_button.clone().unwrap_or_else(|| "Open".into())),
            _ => None,
        }?;
        if !opens_what_is_chosen(&pressed) || !is_file_picker(scene) || wants_a_folder(self.work.by_user.lines().last().unwrap_or_default()) {
            return None;
        }
        let is_file = |one: &&Element| one.file.as_deref().is_some_and(|path| !is_folder(path, &one.label));
        let is_chosen = |one: &&Element| one.states.contains(&State::Selected);
        if scene.tree.elements.iter().filter(is_chosen).any(|one| is_file(&one)) {
            return None;
        }
        if !std::mem::replace(&mut self.was_told_no_file, true) {
            return Some((
                format!(
                    "not done: no file is chosen here, only a folder or a place. \"{pressed}\" would open the whole folder, and that can take the place of what the user has open. Click the \
                     file itself in the list first, and look whether it is selected. If it is not there, press \"Cancel\"."
                ),
                Verdict::Refused,
            ));
        }
        let assessment = helios_actions::Assessment {
            level: helios_actions::Level::Ask,
            category: helios_actions::Category::Unknown,
            rule: WHOLE_FOLDER,
            always_asks: true,
            takes_a_hand: false,
        };
        let hand = self.screen.hand.clone();
        let request = hand.request(&self.work, scene, action, assessment);
        hand.agreed_to(&mut self.work, request, stop).err().map(|why| (format!("not done: {why}."), Verdict::Declined))
    }

    /// A file of the user that is about to be taken in a file picker. Two things have to be so: it is what is wanted, which is looked at and not guessed from its name,
    /// and the user has offered it. Whoever says "make me a car edit" has offered none of their own pictures.
    fn sends_back_a_file(&mut self, scene: &Scene, action: &Action, stop: StopToken) -> Result<Option<(String, Verdict)>> {
        if !is_file_picker(scene) {
            return Ok(None);
        }
        let file = |one: &Element| one.file.clone().filter(|path| !is_folder(path, &one.label));
        let takes = match action {
            Action::DoubleClick(on) => scene.element(on).and_then(file).into_iter().collect(),
            Action::Click(_) | Action::Press { .. } => {
                let pressed = match action {
                    Action::Click(on) => scene.element(on).filter(|one| one.role == Role::Button).map(|one| clean(&one.label)),
                    Action::Press { keys, .. } if keys.is("return") => Some(scene.tree.default_button.clone().unwrap_or_else(|| "Open".into())),
                    _ => None,
                };
                let is_chosen = |one: &&Element| one.states.contains(&State::Selected);
                if pressed.is_some_and(|name| opens_what_is_chosen(&name)) {
                    scene.tree.elements.iter().filter(is_chosen).filter_map(file).collect::<Vec<_>>()
                } else {
                    vec![]
                }
            }
            _ => vec![],
        };
        for path in takes {
            let name = clean(&path.file_name().unwrap_or_default().to_string_lossy());
            // Called by its name, it is the one they want, whatever is in it.
            if self.may_use.contains(&path) || crate::looks::names_the_file(&self.work.by_user, &name) {
                continue;
            }
            let wish = self.work.by_user.lines().last().unwrap_or_default().to_string();
            let looked = self.screen.looker.as_ref().and_then(|looker| looker.look(&path, &wish, stop));
            self.screen.hand.signal.check(stop)?;
            if let Some(Looked { shows, fits: Some(false) }) = &looked {
                let line = format!(
                    "not done: Helios has looked into \"{name}\". It shows: {}. That is not what the user wants. Take another one only if it is, or press \"Cancel\" and say that there is none.",
                    clean(shows)
                );
                return Ok(Some((line, Verdict::Refused)));
            }
            let is_sure = looked.as_ref().is_none_or(|looked| looked.fits == Some(true));
            if is_sure && crate::looks::offers_own_files(&self.work.by_user) {
                self.may_use.push(path);
                continue;
            }
            let assessment = helios_actions::Assessment {
                level: helios_actions::Level::Ask,
                category: helios_actions::Category::Files,
                rule: OWN_FILE,
                always_asks: true,
                takes_a_hand: false,
            };
            let hand = self.screen.hand.clone();
            let mut request = hand.request(&self.work, scene, action, assessment);
            request.facts.insert(0, crate::approval::Fact { name: "File", value: name });
            if let Some(looked) = &looked {
                request.facts.insert(1, crate::approval::Fact { name: "It shows", value: clean(&looked.shows) });
            }
            if let Err(why) = hand.agreed_to(&mut self.work, request, stop) {
                return Ok(Some((format!("not done: {why}."), Verdict::Declined)));
            }
            self.may_use.push(path);
        }
        Ok(None)
    }

    /// "Change the street", and the text would go over what stands in the field "Name". Sent back once: the right one may be on another page.
    fn sends_back_a_field(&mut self, scene: &Scene, action: &Action) -> Option<String> {
        let Action::Type { on, text, replace: true } = action else { return None };
        let field = scene.element(on).filter(|field| field.role == Role::Field && !field.is_search && (field.in_page || !is_browser(scene)))?;
        let holds = field.value.as_deref().is_some_and(|value| !value.trim().is_empty() && value.trim() != text.trim());
        let what = crate::looks::to_change(self.work.by_user.lines().last()?)?;
        let names: Vec<String> = std::iter::once(&field.label).chain(&field.names).chain(&field.identifier).flat_map(|name| telling(name)).collect();
        let is_it = telling(&what).iter().any(|word| names.iter().any(|name| name.contains(word.as_str()) || word.contains(name.as_str())));
        if self.work.is_for_program || !holds || is_it || self.memory.is_misplaced_again(text) {
            return None;
        }
        Some(format!(
            "not done: the user speaks of \"{}\", and this field is called \"{}\" and holds something already. Look for the right field. It may be on a page that comes later: then \
             leave this one as it is and go on. Only if this really is the one, do the same again.",
            clean(&what),
            clean(&field.label)
        ))
    }

    /// The fields of the form in front that hold nothing, by their names, if this would press a button there. Said once in a task: whoever wants them empty
    /// presses it again.
    pub(crate) fn leaves_empty(&mut self, button: &str) -> Option<String> {
        let scene = self.scene()?;
        let pressed = scene.element(&self.named(button)?).filter(|one| one.role == Role::Button)?;
        let is_empty = |element: &&Element| {
            let value = element.value.as_deref().unwrap_or_default();
            let holds_nothing = match element.role {
                Role::Field => value.trim().is_empty(),
                Role::Popup => is_no_choice(value),
                _ => false,
            };
            holds_nothing
                && !element.is_search
                && element.in_page == pressed.in_page
                && element.visible.is_some()
                && !element.states.contains(&State::Disabled)
                && !element.label.trim().is_empty()
        };
        let cut = |field: &Element| clean(&field.label).chars().take(memory::LONGEST_NAME).collect::<String>();
        let names: Vec<String> = scene.tree.elements.iter().filter(is_empty).map(cut).take(8).collect();
        (!names.is_empty() && !std::mem::replace(&mut self.memory.has_told_empty, true)).then(|| names.join(", "))
    }

    /// What the calculator has found may be typed.
    pub(crate) fn knows_sum(&mut self, result: &str) {
        self.memory.sum(result);
    }

    /// "youtube.com/watch?v=red_sports_car_driving" was typed into the page of a downloader, and "added the video" was said. Nobody can make up the address of one certain
    /// thing, so this is never typed, and the user is not asked about it either.
    fn sends_back_an_address(&self, scene: &Scene, action: &Action) -> Option<String> {
        let Action::Type { on, text, .. } = action else { return None };
        let field = scene.element(on).filter(|_| !self.work.is_for_program)?;
        // In the line of a browser everybody sees what comes of it.
        if Group::of(&self.work.app.id.0) == Some(Group::Browser) && !field.in_page {
            return None;
        }
        let address = self.memory.unseen_address(text, &self.work.by_user)?;
        Some(format!(
            "not done: the address \"{}\" {NOWHERE} in what you have seen, and the user has not said it. Never make up an address. Search for the thing first, in a new tab and on the site where \
             it is, open it, and take the address that stands in the line of the browser then.",
            clean(&address)
        ))
    }

    /// A number for a form that stands nowhere is not typed: a model that has not found it makes one up. The line for the model, if it is sent back. The second
    /// time the user is asked, who may know better.
    fn sends_back_a_number(&mut self, scene: &Scene, action: &Action, stop: StopToken) -> Option<(String, Verdict)> {
        let Action::Type { on, text, .. } = action else { return None };
        let field = scene.element(on).filter(|field| field.role == Role::Field && !field.is_search)?;
        // What another program sends is not made up by a model of ours, and its cards show the text.
        if self.work.is_for_program {
            return None;
        }
        // What is written into the line of a browser is an address or a search.
        if Group::of(&self.work.app.id.0) == Some(Group::Browser) && !field.in_page {
            return None;
        }
        let figure = self.memory.unseen(text, &self.work.by_user)?;
        if !self.memory.is_tried_again(text) {
            return Some((
                format!(
                    "not done: {figure} {NOWHERE} in what you have seen, and the user has not said it. Never make up a number. Look where it stands, go back to that page if need \
                 be, and type it then. If it is nowhere, ask the user."
                ),
                Verdict::Refused,
            ));
        }
        let assessment = helios_actions::Assessment {
            level: helios_actions::Level::Ask,
            category: helios_actions::Category::Unknown,
            rule: UNSEEN_NUMBER,
            always_asks: true,
            takes_a_hand: false,
        };
        // Like every other card: a no holds, and so does no answer at all.
        let hand = self.screen.hand.clone();
        let request = hand.request(&self.work, scene, action, assessment);
        hand.agreed_to(&mut self.work, request, stop).err().map(|why| (format!("not done: {why}."), Verdict::Declined))
    }

    /// Which windows have opened or closed since the last look.
    fn windows_since(&mut self, scene: &Scene) -> String {
        // Of a closed app its other windows are not told, so nobody knows which there are.
        if scene.is_closed {
            return String::new();
        }
        let now = Seen::of(scene);
        let news = self.windows.replace(now.clone()).map(|before| before.news(&now)).unwrap_or_default();
        if news.is_empty() { news } else { format!("Since the last look: {news}.\n") }
    }

    /// The page that has come up after a search, if one was typed.
    pub(crate) fn notice(&mut self, scene: &Scene) {
        if let Some(typed) = &mut self.typed {
            typed.see(scene);
        }
        if self.searched.as_mut().is_some_and(|searched| !searched.see(scene)) {
            self.searched = None;
        }
    }

    /// What the app can do by its menus, in words for the model. All of it comes from the app.
    pub(crate) fn offers(&mut self, with_keys: bool) -> String {
        if self.is_closed() {
            return String::new(); // the menus can name its window
        }
        self.commands = (self.work.app.pid, self.screen.commands(&self.work.app));
        in_menus(&self.work.app, &self.commands.1, with_keys)
    }

    /// Where the command stands that the model means with this. They are read anew if it is not among those that are known.
    pub(crate) fn command(&mut self, path: &str) -> Option<Vec<String>> {
        let find = |all: &[MenuCommand]| offers::meant(all, path).map(|one| one.path.clone());
        let known = if self.commands.0 == self.work.app.pid { find(&self.commands.1) } else { None };
        known.or_else(|| {
            self.commands = (self.work.app.pid, self.screen.commands(&self.work.app));
            find(&self.commands.1)
        })
    }

    /// The command of the menus that is called exactly this and can be chosen now.
    pub(crate) fn command_called(&mut self, label: &str) -> Option<Vec<String>> {
        let plain = |text: &str| clean(text).trim().trim_end_matches(['…', '.']).to_lowercase();
        let wanted = plain(label);
        self.commands = (self.work.app.pid, self.screen.commands(&self.work.app));
        let mut fits = self.commands.1.iter().filter(|one| one.is_enabled && one.path.len() > 1 && one.path.last().is_some_and(|last| plain(last) == wanted));
        fits.next().filter(|_| !wanted.is_empty() && fits.next().is_none()).map(|one| one.path.clone())
    }

    pub(crate) fn is_in_a_browser(&self) -> bool {
        Group::of(&self.work.app.id.0) == Some(Group::Browser)
    }

    /// The window once more, with its picture, and everything that is written in it. Apps that draw themselves give their buttons no name, or only one for
    /// themselves, and a person reads what stands there.
    pub(crate) fn read_picture(&mut self, report: &dyn Fn(Phase), stop: StopToken) -> Result<Vec<(String, Rect)>> {
        let was_brief = std::mem::replace(&mut self.is_brief, false);
        let looked = self.look(report, stop);
        self.is_brief = was_brief;
        looked?;
        let Some((scene, ..)) = self.now.as_ref() else { return Ok(vec![]) };
        let (Some(view), Some(window)) = (&scene.view, &scene.tree.window) else { return Ok(vec![]) };
        // What somebody has written into a field or a text is no button.
        let is_written = |at: &Rect| {
            let lies_there = |element: &Element| element.visible.is_some_and(|frame| frame.contains(at.center()));
            scene.tree.elements.iter().any(|element| matches!(element.role, Role::Field | Role::TextArea | Role::SecureField) && lies_there(element))
        };
        Ok(view.words_on(&window.frame).into_iter().filter(|(_, at)| !is_written(at)).collect())
    }

    /// Where these words stand in the picture, as a click on them. None if they do not stand there, or more than once.
    pub(crate) fn drawn(&mut self, label: &str, report: &dyn Fn(Phase), stop: StopToken) -> Result<Option<Action>> {
        let plain =
            |text: &str| clean(text).split(|sign: char| !sign.is_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase();
        let (wanted, words) = (plain(label), self.read_picture(report, stop)?);
        let mut fits = words.iter().filter(|(text, _)| !wanted.is_empty() && plain(text) == wanted);
        let Some((_, at)) = fits.next().filter(|_| fits.next().is_none()) else { return Ok(None) };
        let place = self.now.as_ref().and_then(|(scene, ..)| scene.view.as_ref()?.thousandths(at.center()));
        Ok(place.map(|(x, y)| Action::ClickAt { x, y }))
    }

    /// The same for what has no words, such as a symbol: the model for pointing looks for it in the picture that was made last.
    pub(crate) fn pointed(&mut self, label: &str, stop: StopToken) -> Result<Option<Action>> {
        let Some((scene, ..)) = self.now.as_ref().filter(|_| self.screen.finds_places()) else { return Ok(None) };
        Ok(self.find_in_picture(scene, label, stop)?.ok())
    }

    /// Whether this app tells so little about its buttons that what is written in its window has to be read: it is no browser, and hardly anything in it has
    /// a name for people.
    pub(crate) fn names_little(&self) -> bool {
        const ENOUGH: usize = 6;
        let Some((scene, ..)) = self.now.as_ref().filter(|_| !self.is_in_a_browser()) else { return false };
        let named = scene.choices().pressable.iter().filter_map(|id| scene.element(id)).filter(|element| is_for_people(&element.label)).count();
        named < ENOUGH && !scene.is_closed
    }

    /// Whether the control with this name has a tick or is pressed in.
    pub(crate) fn is_on(&self, label: &str) -> bool {
        self.named(label).and_then(|id| self.scene()?.element(&id)).is_some_and(|element| element.states.contains(&State::On))
    }

    /// The same for what the menus offer, as it is now.
    pub(crate) fn is_on_in_menus(&mut self, path: &str) -> bool {
        self.commands = (self.work.app.pid, self.screen.commands(&self.work.app));
        offers::meant(&self.commands.1, path).is_some_and(|one| one.is_on)
    }

    /// What the control at this place of the list is called by, counted from one.
    pub fn id_at(&self, place: usize) -> String {
        self.now.as_ref().map_or_else(|| format!("e{place}"), |(scene, ..)| scene.id_at(place.saturating_sub(1)))
    }

    /// Where this is, for what the model has planned ahead: the app, the page, and whether something asks. If any of it changes, the plan was made
    /// for something else.
    pub fn whereabouts(&self) -> Option<(u32, String, bool, bool)> {
        let (scene, ..) = self.now.as_ref()?;
        let page =
            scene.tree.elements.iter().find(|element| element.in_page).map(|element| element.page.split(['?', '#']).next().unwrap_or_default().to_string());
        let is_dialog = scene.tree.window.as_ref().is_some_and(|window| window.is_dialog);
        Some((scene.tree.app.pid, page.unwrap_or_default(), is_dialog, scene.tree.menu_is_open))
    }
    /// The address of the page it has just looked at.
    pub fn page_in_front(&self) -> Option<String> {
        self.now.as_ref().map(|(scene, ..)| scene.page_in_front().to_string())
    }
    /// The last action has done something, and nobody was against it.
    pub fn went_well(&self) -> bool {
        matches!(self.last, Some(Verdict::Confirmed | Verdict::Unexpected))
    }
    /// The next looks need no picture and no waiting: what comes next is known already.
    pub fn look_briefly(&mut self, is_brief: bool) {
        self.is_brief = is_brief;
    }

    /// The window it has just looked at.
    pub fn tree(&self) -> Option<&helios_platform::Tree> {
        self.now.as_ref().map(|(scene, ..)| &scene.tree)
    }

    /// From now on it presses nothing, and the user may use mouse and keyboard.
    pub fn only_watches(&mut self) {
        self.is_watching = true;
        if let Some(takeover) = &self.screen.takeover {
            takeover.stop();
        }
    }
    /// The next look is at the window alone, also if others lie over it.
    pub fn watch_window(&mut self) {
        self.closer = Some("window".into());
    }
    /// What it has just looked at, with its picture.
    pub fn watched(&self) -> Option<(&Scene, &crate::eyes::View)> {
        self.now.as_ref().and_then(|(scene, ..)| Some((scene, scene.view.as_deref()?)))
    }

    /// From the next look on with pictures, for a model that sees.
    pub fn see_from_now(&mut self, sees: bool) {
        self.sight = self.screen.eyes.as_deref().filter(|_| sees).map(Eyes::open);
    }

    /// Pictures of the window it has looked at run again, for a click into the picture of that look: right before the click the place has to look as it did.
    /// False if there are none.
    pub(crate) fn sees_it_again(&mut self) -> bool {
        self.see_from_now(true);
        let arbiter = self.screen.hand.arbiter.clone();
        let (Some(sight), Some((scene, ..))) = (self.sight.as_mut(), self.now.as_ref()) else { return false };
        !scene.is_closed && scene.view.is_some() && sight.see(scene, Instant::now(), &arbiter).0.is_some()
    }

    /// The picture that belongs to it, as a JPEG, and a line about it. Both are empty if the model cannot see.
    pub fn picture(&self) -> (Option<Vec<u8>>, &'static str) {
        (self.now.as_ref().and_then(|(scene, ..)| scene.view.as_ref()).map(|view| view.jpeg.clone()), self.about_picture)
    }

    /// What kind of picture the model has got, for the journal.
    pub fn shows(&self) -> &'static str {
        match self.now.as_ref().and_then(|(scene, ..)| scene.view.as_ref()) {
            Some(view) if view.is_screen => "picture of the screen",
            Some(_) => "picture of the window",
            None => "no picture",
        }
    }

    /// Whether the window it has just looked at is closed to the model. See `sign_ins`.
    pub(crate) fn is_closed(&self) -> bool {
        self.scene().is_some_and(|scene| scene.is_closed)
    }

    pub fn choices(&self) -> Option<Choices> {
        let own = |scene: &Scene| Choices {
            can_open_path: names_a_path(&self.work.by_user),
            only_looks: self.only_shows,
            names_places: self.screen.finds_places(),
            ..scene.choices()
        };
        self.now.as_ref().filter(|(scene, ..)| !scene.is_closed).map(|(scene, ..)| own(scene))
    }

    /// Which app it looks at, and how many controls it sees there.
    pub fn app_and_size(&self) -> Option<(String, usize)> {
        self.now.as_ref().map(|(scene, ..)| (scene.tree.app.name.clone(), scene.tree.elements.len()))
    }

    /// From now on nothing is pressed or typed, if the user only wants to be shown. See `choices`.
    pub fn only_show(&mut self, is_only: bool) {
        self.only_shows = is_only;
    }

    /// The action in words that still mean something when the window is gone.
    pub fn describe(&self, action: &Action) -> String {
        in_past(self.now.as_ref().map(|(scene, ..)| scene), action)
    }

    /// What was seen no longer counts.
    pub(crate) fn forget_look(&mut self) {
        self.now = None;
    }

    /// This was looked for and was not there.
    pub(crate) fn missed(&mut self, what: String) {
        self.missed.push(what);
    }
    pub(crate) fn was_missed(&self, what: &str) -> bool {
        self.missed.iter().any(|one| one == what)
    }
    pub(crate) fn forget_missed(&mut self) {
        self.missed.clear();
    }

    /// What the last action really was, once.
    pub fn did(&mut self) -> Option<String> {
        self.did.take()
    }

    /// Where that is in the picture the model has seen, as a click. Otherwise why not, for the model.
    fn find_in_picture(&self, scene: &Scene, what: &str, stop: StopToken) -> Result<std::result::Result<Action, String>> {
        let (Some(finder), Some(view)) = (&self.screen.finder, &scene.view) else {
            return Ok(Err("not done: there is no picture to look at. Choose from the list.".into()));
        };
        let what = clean(what);
        let found = match finder.find(&view.jpeg, &what, (&self.screen.hand.signal, stop)) {
            Err(problem) if problem.code == ErrorCode::Stopped => return Err(problem),
            // Such as too little memory for a second model right now.
            Err(_) => return Ok(Err("not done: nothing can be looked up in the picture right now. Choose from the list.".into())),
            Ok(found) => found,
        };
        let Some((x, y)) = found else {
            return Ok(Err(format!(
                "not done: \"{what}\" is not in the picture. Choose from the list, or say in other words what it looks like and where it is."
            )));
        };
        // It may have taken something else for it. A control that has a name says so itself.
        let at = view.place(x, y);
        let is_ours = !view.is_screen || self.screen.hand.around.owner_at(at) == Some(scene.tree.app.pid);
        let hit = scene.pressable_at(at).filter(|hit| is_ours && helios_actions::is_known_control(&crate::scene::as_target(hit)));
        let meant = telling(&what);
        let fits = |hit: &Element| {
            let known: Vec<_> = std::iter::once(&hit.label).chain(&hit.names).chain(&hit.identifier).flat_map(|name| telling(name)).collect();
            meant.iter().any(|word| known.iter().any(|known| known == word || word.len() > 3 && known.contains(word.as_str())))
        };
        if let Some(other) = hit.filter(|hit| is_for_people(&hit.label) && !fits(hit)) {
            let id = scene.choices().pressable.into_iter().find(|id| scene.element(id).is_some_and(|one| std::ptr::eq(one, other))).unwrap_or_default();
            let label: String = clean(&other.label).chars().take(60).collect();
            return Ok(Err(format!(
                "not done: what lies there is {id} \"{label}\". If you mean that, click it by its id. Otherwise say in other words what \"{what}\" looks like and where it is."
            )));
        }
        Ok(Ok(Action::ClickAt { x, y }))
    }

    /// Both ends of a drag in the picture. What is taken is looked up like what is clicked. The place it goes to may be told by what stands beside it, such
    /// as "right of the clip", so nothing that lies there has to be called that. What does lie there is judged all the same.
    fn find_drag(&self, scene: &Scene, (what, to): (&str, &str), stop: StopToken) -> Result<std::result::Result<Action, String>> {
        // What is taken has a name in the list more often than not, and then nobody has to look for it in the picture.
        let named = scene.view.as_ref().and_then(|view| match quoted::is_title_bar(what) {
            true => view.thousandths(self.screen.hand.title_bar_of(scene)?),
            false => quoted::place(scene, view, what),
        });
        let from = match named {
            Some(place) => place,
            None => match self.find_in_picture(scene, what, stop)? {
                Ok(Action::ClickAt { x, y }) => (x, y),
                Ok(other) => return Ok(Ok(other)),
                Err(why) => return Ok(Err(why)),
            },
        };
        let (Some(finder), Some(view)) = (&self.screen.finder, &scene.view) else { return Ok(Err("not done: there is no picture to look at.".into())) };
        let to = clean(to);
        // A distance is counted and not pointed at.
        if let Some((x, y)) = quoted::distance(&to) {
            let start = view.place(from.0, from.1);
            return Ok(match view.thousandths(helios_core::Point { x: start.x + x, y: start.y + y }) {
                Some(to) => Ok(Action::DragAt { from, to }),
                None => Err(format!("not done: \"{to}\" ends outside the picture. Say a shorter way, or look at the whole screen first.")),
            });
        }
        // A folder that is named takes it in by its name. Everything else may be meant with the room around it, so somebody has to look.
        let folder = quoted::place(scene, view, &to).filter(|place| scene.is_file_at(view.place(place.0, place.1)));
        if let Some(to) = folder {
            return Ok(Ok(Action::DragAt { from, to }));
        }
        Ok(match finder.find(&view.jpeg, &to, (&self.screen.hand.signal, stop)) {
            Err(problem) if problem.code == ErrorCode::Stopped => return Err(problem),
            Ok(Some(to)) => Ok(Action::DragAt { from, to }),
            _ => Err(format!("not done: \"{to}\" was not found in the picture. Say in other words what it looks like and where it is.")),
        })
    }

    /// See `act::follow`.
    fn keep_clicking(&mut self, scene: Scene, (what, seconds): (&str, u8), stop: StopToken, has_doubts: &crate::act::HasDoubts) -> Result<String> {
        let first = self.find_in_picture(&scene, what, stop)?;
        let (Ok(first), Some(sight)) = (&first, self.sight.as_mut()) else {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            return Ok(first.err().unwrap_or_else(|| "not done: there is no picture to look at.".into()));
        };
        let mut follow = |app: &App, window: &helios_platform::WindowRef| sight.follow(app, window);
        let came = self.screen.hand.keep_clicking(&mut self.work, scene, (first, seconds), stop, &mut follow, has_doubts);
        // What is saved as a way to do something again has no place for this.
        self.trail.is_spoiled = true;
        match came {
            Ok(Followed::Done { chase, time, is_other }) => {
                self.failures = if chase.clicks > 0 { 0 } else { self.failures + 1 };
                self.last = Some(if chase.clicks > 0 { Verdict::Confirmed } else { Verdict::NoEffect });
                Ok(follow::told(&chase, time, is_other))
            }
            Ok(Followed::Not { why, is_no }) => {
                self.failures += usize::from(!is_no);
                self.last = Some(if is_no { Verdict::Declined } else { Verdict::Refused });
                Ok(format!("not done: {why}"))
            }
            Err(problem) if problem.code == ErrorCode::Stopped => {
                self.screen.hand.signal.check(stop)?;
                self.trail.take_over();
                self.was_broken_off = true;
                self.last = Some(Verdict::NoEffect);
                Ok("The user has taken over, so the clicking has ended. Look at the screen as it is now.".into())
            }
            Err(problem)
                if matches!(problem.code, ErrorCode::ControlNotAllowed | ErrorCode::SessionLocked | ErrorCode::InputBlocked | ErrorCode::VaultInFront) =>
            {
                Err(problem)
            }
            Err(problem) => {
                self.failures += 1;
                self.last = Some(Verdict::Refused);
                Ok(format!("not done: {}", problem.message()))
            }
        }
    }

    /// The model has named something that the list does not have. Right after a page has changed, the picture shows the new one while the list is still that of
    /// the old, so it is looked for a few times more: in the same window, by its very name, and only if there is one of it.
    fn named_anew(&mut self, scene: &Scene, action: &Action, name: &str, stop: StopToken) -> Option<(Scene, Action)> {
        const TRIES: u32 = 3;
        let named = |scene: &Scene| {
            let is_it = |id: &&String| scene.element(id).is_some_and(|element| element.label.trim().eq_ignore_ascii_case(name.trim()));
            scene.choices().pressable.iter().filter(is_it).cloned().collect::<Vec<_>>()
        };
        if !matches!(action, Action::Click(_) | Action::DoubleClick(_) | Action::RightClick(_))
            || !name.chars().any(char::is_alphanumeric)
            || !named(scene).is_empty()
        {
            return None;
        }
        let hand = self.screen.hand.clone();
        for _ in 0..TRIES {
            hand.signal.check(stop).ok()?;
            let mut now = hand.read(&self.work.app).ok()?;
            if now.is_closed || now.tree.has_vault || now.window != scene.window || hand.vault(&self.work.app) != Vault::No {
                return None;
            }
            now.ids = self.numbers.of(&now);
            if let [on] = &named(&now)[..] {
                let action = match action {
                    Action::DoubleClick(_) => Action::DoubleClick(on.clone()),
                    Action::RightClick(_) => Action::RightClick(on.clone()),
                    _ => Action::Click(on.clone()),
                };
                now.view = scene.view.clone();
                return Some((now, action));
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        None
    }

    /// One action on the window the model has just seen. The line is for the model.
    /// `has_doubts` says of the app, the names on a control and what stands beside it whether the user should rather be asked.
    pub fn act(&mut self, step: &Step, stop: StopToken, has_doubts: &crate::act::HasDoubts) -> Result<String> {
        // "Search" right after typing into a search field, where nothing or more than one thing is called that.
        let mut sends = None;
        if let Action::Click(on) = &step.action {
            let pressed = self.scene().and_then(|scene| scene.element(on));
            let label = self.meant.clone().or_else(|| pressed.map(|element| element.label.clone())).unwrap_or_default();
            // A button of that very name that was chosen is pressed.
            let is_button = pressed.is_some_and(|element| element.role != Role::Field && element.label.eq_ignore_ascii_case(label.trim()));
            match self.sends_off(&label) {
                Some(submit::SendsOff::Done) => {
                    self.meant = None;
                    self.sent_already();
                    return Ok(SENT_ALREADY.into());
                }
                Some(submit::SendsOff::Press(id)) if !is_button => sends = Some(Action::Click(id)),
                Some(submit::SendsOff::Return(action)) if !is_button => sends = Some(action),
                _ => {}
            }
        }
        let sent_off = sends.map(|action| {
            self.meant = None;
            Step { action, expect: step.expect.clone() }
        });
        let step = sent_off.as_ref().unwrap_or(step);
        let (mut scene, words, epoch) = self.now.take().ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        self.steps += 1;
        self.was_broken_off = false;
        if self.only_shows && !matches!(step.action, Action::Scroll { .. } | Action::Look(_) | Action::Wait { .. }) {
            self.last = Some(Verdict::Refused);
            return Ok("not done: the user only wants to be shown. Mark it with draw.".into());
        }
        if let Action::KeepClicking { what, seconds } = &step.action {
            return self.keep_clicking(scene, (what, *seconds), stop, has_doubts);
        }
        let found = match &step.action {
            Action::ClickSeen(what) => match self.find_in_picture(&scene, what, stop)? {
                Ok(action) => Some(Step { action, expect: step.expect.clone() }),
                Err(why) => {
                    self.failures += if self.last_wrong.as_ref() == Some(&why) { SAME_AGAIN } else { 1 };
                    self.last_wrong = Some(why.clone());
                    self.last = Some(Verdict::Refused);
                    return Ok(why);
                }
            },
            Action::DragSeen { what, to } => match self.find_drag(&scene, (what, to), stop)? {
                Ok(action) => Some(Step { action, expect: step.expect.clone() }),
                Err(why) => {
                    self.failures += if self.last_wrong.as_ref() == Some(&why) { SAME_AGAIN } else { 1 };
                    self.last_wrong = Some(why.clone());
                    self.last = Some(Verdict::Refused);
                    return Ok(why);
                }
            },
            _ => None,
        };
        let step = found.as_ref().unwrap_or(step);
        // Nobody writes into the address of a browser to leave it there, and small models forget the return key. With a line break at
        // its end the text is judged, written and sent as one action.
        // The number has to be that of what the model has named. Otherwise it presses "Products" and says "Play".
        let meant = self.meant.take();
        let named = match aim(&scene, &step.action, meant.as_deref()) {
            Aim::Right => None,
            Aim::At(action) => Some(Step { action, expect: step.expect.clone() }),
            Aim::Wrong(_) if let Some((now, action)) = meant.as_deref().and_then(|name| self.named_anew(&scene, &step.action, name, stop)) => {
                scene = now;
                Some(Step { action, expect: step.expect.clone() })
            }
            // It is there, and off. What is called so elsewhere is something else.
            Aim::Wrong(_) if let Some(why) = meant.as_deref().and_then(|name| is_off(&scene, name)) => {
                self.failures += 1;
                self.last = Some(Verdict::Refused);
                self.now = Some((scene, words, epoch));
                return Ok(why);
            }
            // Nothing in the window is called that, but one command of the app is. Not in a browser: its menus are about itself, and the name was one on
            // the page. The rules judge it like every other command.
            Aim::Wrong(_)
                if matches!(step.action, Action::Click(_))
                    && Group::of(&self.work.app.id.0) != Some(Group::Browser)
                    && let Some(path) = meant.as_deref().and_then(|name| self.command(name)) =>
            {
                Some(Step { action: Action::Menu(path), expect: step.expect.clone() })
            }
            Aim::Wrong(why) => {
                self.failures += if self.last_wrong.as_ref() == Some(&why) { SAME_AGAIN } else { 1 };
                self.last_wrong = Some(why.clone());
                self.last = Some(Verdict::Refused);
                return Ok(why);
            }
        };
        let step = named.as_ref().unwrap_or(step);
        if let Some(why) = self.sends_back_a_field(&scene, &step.action) {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            return Ok(why);
        }
        if let Some((why, verdict)) = self.sends_back_a_folder(&scene, &step.action, stop) {
            self.failures += 1;
            self.last = Some(verdict);
            self.now = Some((scene, words, epoch));
            return Ok(why);
        }
        if let Some((why, verdict)) = self.sends_back_a_file(&scene, &step.action, stop)? {
            self.failures += 1;
            self.last = Some(verdict);
            self.now = Some((scene, words, epoch));
            return Ok(why);
        }
        if let Some(why) = self.sends_back_a_choice(&scene, &step.action) {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            self.now = Some((scene, words, epoch));
            return Ok(why);
        }
        if let Some(why) = self.sends_back_an_address(&scene, &step.action) {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            return Ok(why);
        }
        if let Some((why, verdict)) = self.sends_back_a_number(&scene, &step.action, stop) {
            self.failures += 1;
            self.last = Some(verdict);
            return Ok(why);
        }
        // By the name that stands in the menu, not by what the model has made of it.
        let chosen = if let Action::Menu(path) = &step.action { self.command(&path.join(" > ")) } else { None };
        let chosen = chosen.map(|path| Step { action: Action::Menu(path), expect: step.expect.clone() });
        let step = chosen.as_ref().unwrap_or(step);
        self.pressed_role = if let Action::Click(on) = &step.action { scene.element(on).map(|element| element.role) } else { None };
        self.did = Some(in_past(Some(&scene), &step.action));
        // The search field on the page of a new tab is only a picture of the one above.
        let is_new_tab = scene.tree.window.as_ref().is_some_and(|window| window.title.starts_with("New Tab"));
        let bar = || {
            (0..scene.tree.elements.len())
                .find(|place| crate::act::leads_somewhere(&self.work.app, &scene.tree.elements[*place]) && !scene.tree.elements[*place].in_page)
        };
        let above = match &step.action {
            Action::Type { on, text, replace } if is_new_tab && scene.element(on).is_some_and(|field| field.in_page) => {
                bar().map(|place| Step { action: Action::Type { on: scene.id_at(place), text: text.clone(), replace: *replace }, expect: step.expect.clone() })
            }
            _ => None,
        };
        let step = above.as_ref().unwrap_or(step);
        let sent = match &step.action {
            Action::Type { on, text, replace } if !text.contains('\n') && goes_there(&self.work.by_user) => scene
                .element(on)
                .filter(|field| crate::act::leads_somewhere(&self.work.app, field))
                .map(|_| Step { action: Action::Type { on: on.clone(), text: format!("{text}\n"), replace: *replace }, expect: step.expect.clone() }),
            _ => None,
        };
        let step = sent.as_ref().unwrap_or(step);
        // The numbers of the controls mean something only together with the screen they stand on.
        let mut hasher = DefaultHasher::new();
        // A path leads to the same place from every screen.
        let from = if matches!(step.action, Action::OpenPath(_)) { "" } else { &words };
        (from, format!("{:?}", step.action)).hash(&mut hasher);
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
        // A window that changes with every step looks new each time, and the same step would be taken for ever: "jump twice", ten times over.
        let same = format!("{:?}", step.action);
        if !is_wait && !matches!(step.action, Action::Scroll { .. }) && self.in_a_row.0 == same && self.in_a_row.1 >= MOST_IN_A_ROW {
            self.failures += SAME_AGAIN;
            self.last = Some(Verdict::Refused);
            return Ok(format!(
                "not done: you have done exactly this {MOST_IN_A_ROW} times in a row, and it did something each time. Look at what is there now. If that is what the user wanted, \
                 answer. Otherwise do something else."
            ));
        }
        // One that has moved nothing is tried once more, with a press that lasts.
        let has_held = self.work.wants_hold.contains(&self.work.app.id);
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
        if matches!(&step.action, Action::Type { text, .. } if crate::looks::is_placeholder(text, &self.work.by_user)) {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            return Ok(STANDS_FOR.into());
        }
        let is_pause = matches!(&step.action, Action::Click(on) if scene.element(on).is_some_and(|button| is_button(&button.label, "pause")));
        if would_pause(&scene.tree.elements, &step.action, &self.work.by_user) || is_pause && plays_as_wanted(&scene.tree.elements, &self.work.by_user) {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            return Ok(PLAYS_ALREADY.into());
        }
        let said = self.work.by_user.len();
        let name = presses.as_ref().filter(|element| !goes_step_by_step(&element.label)).map(|element| format!("{:?} {}", element.role, element.label));
        if name.as_ref().and_then(|name| self.in_vain.get(name)).is_some_and(|(times, then)| *times >= 2 && *then == said) {
            self.failures += SAME_AGAIN;
            self.last = Some(Verdict::Refused);
            return Ok(WRONG_ONE.into());
        }
        let is_browser = Group::of(&self.work.app.id.0) == Some(Group::Browser);
        // The user may have gone to another tab meanwhile.
        if self.is_own_tab {
            let place = tab_place(&scene);
            self.is_own_tab = is_browser && *self.own_place.get_or_insert(place) == place;
        }
        let opens_tab = is_browser
            && match &step.action {
                Action::Press { keys, .. } => keys.is("cmd+t"),
                _ => presses.as_ref().is_some_and(|element| !element.in_page && element.label.eq_ignore_ascii_case("new tab")),
            };
        let is_empty_tab = scene.tree.window.as_ref().is_some_and(|window| window.title.starts_with("New Tab"));
        if opens_tab && is_empty_tab && self.is_own_tab && !self.work.by_user.to_lowercase().contains("tabs") {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            return Ok(TAB_IS_THERE.into());
        }
        // The page in front is the user's: a half-written form, a game. Nothing goes over it unless they say so.
        let writes_over = match &step.action {
            Action::Type { on, .. } if is_browser && !is_empty_tab && !self.is_own_tab => scene.element(on).is_some_and(|field| {
                let is_address = !field.in_page && field.role == Role::Field && crate::act::leads_somewhere(&self.work.app, field);
                is_address && field.value.as_deref().is_some_and(|value| !value.trim().is_empty())
            }),
            _ => false,
        };
        if writes_over && !may_replace(&self.work.by_user) {
            self.failures += 1;
            self.last = Some(Verdict::Refused);
            return Ok(WRITES_OVER.into());
        }
        let changes_tab = is_browser
            && match &step.action {
                Action::Press { keys, .. } => (keys.cmd || keys.ctrl) && !STAYS.split(' ').any(|combo| keys.is(combo)),
                Action::Menu(_) => true,
                Action::ClickAt { .. } => presses.as_ref().is_none_or(|element| !element.in_page),
                _ => presses.as_ref().is_some_and(|element| !element.in_page && element.role == Role::Tab),
            };
        let place_before = tab_place(&scene);
        let at_before = scene.whereabouts();
        // What is opened is what counts then, and not the app that was in front before.
        let app_before = (!matches!(step.action, Action::OpenApp(_) | Action::OpenPath(_))).then(|| self.work.app.clone());
        let label = presses.as_ref().map(|element| element.label.clone()).unwrap_or_default();
        self.pressed = None;
        let target = presses.as_ref().or_else(|| scene.targets(&step.action).ok().and_then(|(element, _)| element));
        let done = Done::before(&scene.tree, &step.action, target);
        let searched = match &step.action {
            Action::Type { text, .. } => target.and_then(|field| Searched::begin(&scene, field, text)),
            _ => None,
        };
        // What lies in the Dock, the menu bar or another window is no step in this app, so such a way is not saved.
        let is_elsewhere = match &step.action {
            Action::Click(on) => scene.other(on).is_some(),
            // Places in a picture are no way that could be gone again.
            Action::DragAt { .. } => true,
            _ => pointed.is_some() && presses.is_none(),
        };
        let typed = match &step.action {
            Action::Type { text, .. } => target.and_then(|field| submit::Typed::begin(&scene, field, text)),
            _ => None,
        };
        let chosen = if let Action::Click(on) = &step.action { scene.element(on).cloned() } else { None };
        let hand = &self.screen.hand;
        let done_by_hand = hand.act_unless(&mut self.work, scene, step, (epoch, stop), has_doubts);
        match done_by_hand {
            Ok(mut outcome) => {
                // The step has brought up a window of which nothing is told, also not by what came of it.
                if outcome.scene.is_closed {
                    let is_done = matches!(outcome.verdict, Verdict::Confirmed | Verdict::Unexpected);
                    outcome.line = format!("{}: {}", if is_done { "done" } else { "not done" }, CLOSED.trim_end());
                }
                if let Some((at, view)) = pointed {
                    point::weigh(&mut outcome, &view, at);
                }
                let has_worked = matches!(outcome.verdict, Verdict::Confirmed | Verdict::Unexpected);
                if has_worked {
                    self.acted_in = Some(app_before.unwrap_or_else(|| self.work.app.clone()));
                }
                self.failures = if has_worked { 0 } else { self.failures + 1 };
                // Also if nobody could see that it has worked: whose tab is in front is not known then.
                if opens_tab {
                    // The look that shows the new tab. If the same one is chosen as before, it is the user's.
                    let place = tab_place(&outcome.scene);
                    let is_another = place.2.is_none() || place != place_before;
                    (self.is_own_tab, self.own_place) = (has_worked && is_another, Some(place));
                } else if changes_tab {
                    self.is_own_tab = false;
                }
                if let Some(name) = name {
                    let now = self.work.by_user.len();
                    let was = self.in_vain.get(&name).filter(|(_, then)| *then == said).map_or(0, |(times, _)| *times);
                    match outcome.verdict {
                        // "Continue" brings up another page each time, whatever the model has expected of it.
                        Verdict::Unexpected if outcome.scene.whereabouts() != at_before => {}
                        Verdict::Unexpected | Verdict::NoEffect => _ = self.in_vain.insert(name, (was + 1, now)),
                        // "Don't go into more actions". A remark about something else forbids nothing.
                        Verdict::Declined if self.work.by_user.get(said..).is_some_and(|more| speaks_of(more, &label)) => {
                            _ = self.in_vain.insert(name, (2, now))
                        }
                        _ => {}
                    }
                }
                self.pressed = presses.filter(|_| has_worked).map(|element| (element, self.work.by_user.len()));
                // The list may be the same although the picture is another one. Whoever is told to look again may point there again.
                let is_dragged = matches!(step.action, Action::DragAt { .. });
                let is_refused = outcome.verdict == Verdict::Refused && (is_dragged || matches!(step.action, Action::ClickAt { .. }));
                // Ended before anybody had answered the card: it was not tried at all.
                let was_ended = outcome.verdict == Verdict::Declined && hand.signal.is_tripped(stop);
                if !(is_refused || was_ended || is_dragged && !has_held && outcome.verdict == Verdict::NoEffect) {
                    let tried = self.tried.entry(key).or_insert((0, has_worked));
                    *tried = (tried.0 + 1, has_worked);
                }
                self.trail.is_spoiled |= is_elsewhere;
                self.trail.after(done, &outcome.verdict, &outcome.line);
                if searched.is_some() && !matches!(outcome.verdict, Verdict::Refused | Verdict::Declined) {
                    self.searched = searched;
                }
                let is_done = !matches!(outcome.verdict, Verdict::Refused | Verdict::Declined);
                if typed.is_some() && is_done {
                    self.typed = typed;
                } else if let Some(known) = &mut self.typed
                    && !known.then(chosen.as_ref(), &step.action, &outcome.verdict)
                {
                    self.typed = None;
                }
                self.notice(&outcome.scene);
                let more = if outcome.verdict == Verdict::Confirmed && !outcome.line.ends_with(crate::act::ONLY_WRITTEN) { DONE_YET } else { "" };
                let goes_on = self.in_a_row.0 == same && outcome.verdict == Verdict::Unexpected;
                self.in_a_row = (same, if goes_on { self.in_a_row.1 + 1 } else { usize::from(outcome.verdict == Verdict::Unexpected) });
                self.last = Some(outcome.verdict);
                Ok(outcome.line + more)
            }
            // A pause also ends an action. Only a stop ends the task.
            Err(problem) if problem.code == ErrorCode::Stopped => {
                hand.signal.check(stop)?;
                self.trail.take_over();
                (self.searched, self.typed) = (None, None);
                self.is_own_tab = false;
                self.was_broken_off = true;
                self.last = Some(Verdict::NoEffect);
                Ok("The user has taken over for a while. Your last action may not be finished. Look at the screen as it is now.".into())
            }
            // It is never done again by itself. The next look waits for the permission.
            Err(problem) if problem.code == ErrorCode::ControlNotAllowed && !hand.allowance.permissions.may_control(&self.work.app.id) => {
                self.is_own_tab = false;
                self.last = Some(if matches!(step.action, Action::OpenApp(_)) { Verdict::Confirmed } else { Verdict::NoEffect });
                Ok(NOT_ALLOWED_THEN.into())
            }
            Err(problem)
                if matches!(problem.code, ErrorCode::ControlNotAllowed | ErrorCode::SessionLocked | ErrorCode::InputBlocked | ErrorCode::VaultInFront) =>
            {
                Err(problem)
            }
            Err(problem) => {
                self.failures += 1;
                self.last = Some(Verdict::Refused);
                Ok(format!("not done: {}", problem.message()))
            }
        }
    }

    /// The user has asked once more for what was done before, so it is not done in circles.
    pub fn forget_tries(&mut self) {
        self.tried.clear();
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
        let goes_on = match self.screen.hand.approvals.question(question, stop) {
            Reply::Option(0) => true,
            // A new order gets as many steps as a new task.
            Reply::Words(words) if !crate::approval::is_a_no(&words) => {
                self.work.heard(&words);
                true
            }
            _ => false,
        };
        if goes_on {
            self.limit += MANY_STEPS;
        } else {
            self.failures = MOST_FAILURES;
        }
        goes_on
    }

    /// What the user has written on a card since they had said this.
    pub fn instead(&self, by_user: &str) -> Option<String> {
        self.work.by_user.get(by_user.len()..).map(str::trim).filter(|more| !more.is_empty()).map(String::from)
    }
    /// The user wants something else from here on. What has failed for the old wish does not count for the new one.
    pub fn begin_anew(&mut self) {
        (self.failures, self.limit, self.is_challenged) = (0, self.steps + MANY_STEPS, false);
        (self.last, self.last_wrong, self.pressed, self.typed) = (None, None, None, None);
        self.trail.is_spoiled = true;
    }

    /// Half of what may go wrong has gone wrong.
    pub fn is_struggling(&self) -> bool {
        self.failures >= MOST_FAILURES / 2
    }

    /// What came of the last thing it did.
    pub fn verdict(&self) -> Option<&Verdict> {
        self.last.as_ref()
    }
    /// The user wants to hear or see something, and the player here offers to play it: so it does not. None can be told without a player.
    pub(crate) fn stands_still(&self) -> bool {
        let Some(scene) = self.scene() else { return false };
        crate::act::stands_here(&scene.tree.elements) && wants_to_hear(&self.work.by_user, false)
    }
    /// It sits at the window of Helios itself, and the user wants something else.
    pub(crate) fn is_beside_the_point(&self) -> bool {
        self.work.app.pid == self.hand().own_pid && !crate::looks::is_about_helios(&self.work.by_user)
    }
    /// Something plays here as the user wants it.
    pub(crate) fn plays_as_wanted(&self) -> bool {
        self.scene().is_some_and(|scene| plays_as_wanted(&scene.tree.elements, &self.work.by_user))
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

/// "Save" and "New folder" are. "automationconfirmBtn", "HomePageStartProjectName" and "icon_close_24" are what programmers call it, and the three buttons that
/// every window has say nothing about the app.
pub(crate) fn is_for_people(label: &str) -> bool {
    let label = label.trim();
    let turns_large = label.chars().zip(label.chars().skip(1)).any(|(one, next)| one.is_lowercase() && next.is_uppercase());
    let is_of_every_window = matches!(label, "Close window" | "Minimize window" | "Full screen" | "Zoom window");
    !label.is_empty() && !is_of_every_window && (label.contains(' ') || !(turns_large || label.contains('_')))
}

#[cfg(test)]
mod names {
    #[test]
    fn knows_names_that_are_not_for_people() {
        for name in ["Save", "New folder", "OK", "Import…", "macOS Sonoma", "7"] {
            assert!(super::is_for_people(name), "{name}");
        }
        for name in ["", "automationconfirmBtn", "HomePageStartProjectName", "icon_close_24", "Close window"] {
            assert!(!super::is_for_people(name), "{name}");
        }
    }
}
