//! Other programs, such as Claude Code or Codex, that use Helios' tools. Each connection has its own seat on the same screen as
//! the tasks, without a model: what to do comes from outside, and whether it is done is decided by the same rules and cards.
//!
//! **Nothing that comes from outside is a word of the user.** Such a seat begins every action with no words of the user, and
//! with everything counted as read from outside. Its cards say who asks, are never answered by doing everything by itself, and a
//! yes on one is for that one action.
use crate::scene::Scene;
use crate::{
    Approvals, Fact, Question, Reply, Request,
    act::{Hand, Verdict, Work},
    approval::{Answer, Entry},
    changes, files,
    screen::{DONE_YET, Kept, Screen, Seat},
    sites,
    tools::Private,
    trace::{End, Kind, Step as Traced},
};
use helios_actions::{
    Assessment, Category, Choices, Combo, Group, Level,
    text::{Pieces, clean},
    vaults::is_vault,
};
use helios_core::{ErrorCode, Hold, Json, Problem, StopSignal, StopToken, id::TaskId};
use helios_platform::{
    Allowed, App, AppId, Permission, Role, Vault,
    files::{Files, Place, Sort},
    window::is_own,
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError},
    thread,
    time::{Duration, Instant, SystemTime},
};

mod lines;
mod more;

/// What is done at a place in the picture of the last look.
const POINTED: [&str; 2] = ["click_at", "drag_at"];
/// The player whose open film can be searched without naming a file.
const PLAYER: &str = "com.apple.QuickTimePlayerX";
/// Letters of a name that a program or an app has chosen, where Helios shows it.
const LONGEST_NAME: usize = 30;
/// So many letters of addresses go to a host after one yes, and then the user is asked again.
const MOST_SENT: usize = 2000;
/// A search is a few words. Anything longer is a text, and about that the user is asked.
const MOST_SEARCHED: usize = 80;
/// To so many hosts pages are opened without a card, for all programs together, as long as Helios runs.
const MOST_FREE: usize = 5;
const ENDED: &str = "The user ended this call.";
const LOCKED: &str = "The screen is locked, so nothing runs.";
const NOT_ALLOWED: &str = "The user did not allow this.";
const NEVER_SHOWN: &str = "Helios never shows or uses this app: passwords may be in it.";
const THE_SYSTEMS: &str = "Other programs cannot see or use this: it belongs to macOS itself, or opens anything on it.";
const ITSELF: &str = "Helios does not look at or use itself for other programs.";
const LOOK_FIRST: &str = "Look at the app first: there is no look to act on.";

/// How a refusal begins when the window was not as it had been seen, and nothing was done.
const CHANGED: [&str; 2] = ["not done: the screen changed", "not done: The screen changed"];
const OLD_ID: &str = "That id is not from your last look. Look again.";
const NO_FIELD: &str = "There is no field for text in this window. Click its buttons, or use press with one key after the other.";

type Told = Result<Vec<Out>, String>;

/// What a call gives back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    Text(String),
    Jpeg(Vec<u8>),
}

/// What the user sees of it.
pub trait Shows: Send + Sync {
    /// What another program is doing right now, in words for the user. None when it has done it.
    fn acting(&self, connection: u64, line: Option<String>);
    /// A connection has ended in which something was done.
    fn visited(&self, visit: Visit);
    /// This connection is over, and so is its last call.
    fn left(&self, _connection: u64) {}
}

/// Finding a moment in a film needs the model that sees, which lives with the tasks.
pub trait Moments: Send + Sync {
    /// In words for the program that asked. The film is not moved and no talk is touched.
    fn find(&self, film: &Path, what: &str, stop: (&StopSignal, StopToken)) -> Result<String, String>;
}

/// The programs the user has let in for every time, each by what macOS knows of it and never by its name.
pub trait Remembers: Send + Sync {
    fn holds(&self, program: &str) -> bool;
    /// With what is shown about it in the settings, where it can be taken back.
    fn keep(&self, program: &str, shown: &str);
}

/// Whether a program got in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admitted {
    No,
    /// The user has said yes just now.
    Asked,
    /// The user had said "until Helios quits" before, so nobody was asked.
    Known,
}

/// One connection, for the history. It holds no word of what the program sent.
#[derive(Debug, Clone)]
pub struct Visit {
    /// What the program calls itself, cleaned and cut.
    pub name: String,
    pub began: SystemTime,
    pub took: Duration,
    pub steps: Vec<Traced>,
}

pub struct Parts {
    pub screen: Screen,
    pub files: Option<Arc<dyn Files>>,
    pub moments: Option<Arc<dyn Moments>>,
    /// What is no work in a window: the volume, reminders.
    pub hands: Option<Arc<dyn crate::Hands>>,
    pub shows: Arc<dyn Shows>,
    pub remembers: Arc<dyn Remembers>,
    /// Whether this is one of Helios' own shortcuts, which no other program may press.
    pub is_ours: Arc<dyn Fn(&Combo) -> bool + Send + Sync>,
    /// The second look at a control of which the rules know nothing bad. Without one the user is asked. Ends with the call it is for.
    pub doubts: Option<Arc<SecondLook>>,
}
/// Of an app, the names on a control and what stands beside it: whether the user should rather be asked.
pub type SecondLook = dyn Fn(&crate::doubt::Control, (&StopSignal, StopToken)) -> bool + Send + Sync;

struct Inner {
    kept: Kept,
    /// The apps for which the user has said yes to a look, and what they have said no to.
    may_look: HashSet<AppId>,
    declined: HashSet<String>,
    shelf: files::Shelf,
    steps: Vec<Traced>,
    /// What this program has changed last. What the user or another program has changed is not for it to take back.
    changed: Option<changes::Done>,
    /// The window of the last look, as the program was told of it. What it is told later is only what differs from that.
    listed: String,
    /// The hosts for which the user has said yes in this connection, each with the letters that have gone to it since.
    hosts: HashMap<String, usize>,
    /// The field it has just written into without sending it off, and the text.
    wrote: Option<(String, String)>,
    /// The lines that were refused last, and how often in a row.
    refused_last: (String, usize),
}

/// A program that the user has let in.
struct Seated {
    connection: u64,
    /// What every card says about it.
    from: String,
    name: String,
    /// Ends its calls, and nothing else.
    signal: StopSignal,
    inner: Mutex<Inner>,
    began: (SystemTime, Instant),
    shows: Arc<dyn Shows>,
}

impl Drop for Seated {
    /// Runs when the connection is gone and its last call has ended, whichever is later.
    fn drop(&mut self) {
        let steps = std::mem::take(&mut self.inner.get_mut().unwrap_or_else(PoisonError::into_inner).steps);
        if !steps.is_empty() {
            self.shows.visited(Visit { name: self.name.clone(), began: self.began.0, took: self.began.1.elapsed(), steps });
        }
        self.shows.left(self.connection);
    }
}

type Seats = Mutex<HashMap<u64, Arc<Seated>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Guests {
    parts: Parts,
    seats: Arc<Seats>,
    /// One at a time uses the screen or opens a card. The server keeps two such calls apart already, but not the question whether
    /// one more program may come in, and a card that takes the keyboard would get what another one is typing.
    screen: Mutex<()>,
    /// What Helios has shown to any program, and what has gone out in addresses, over all connections: a new connection
    /// forgets neither.
    read: Mutex<Read>,
}

#[derive(Default)]
struct Read {
    private: Private,
    gone: Pieces,
    /// The hosts of which a page was opened without a card.
    free_hosts: HashSet<String>,
    /// The sites the user has said no to, for every program and every connection as long as Helios runs.
    refused: HashSet<String>,
}

/// The same site with and without "www.".
fn site(host: &str) -> String {
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

impl Guests {
    pub fn new(parts: Parts) -> Arc<Self> {
        let seats = Arc::new(Seats::default());
        let ends = Arc::downgrade(&seats);
        parts.screen.hand.arbiter.on_change(move |hold| {
            if hold == Some(Hold::Locked)
                && let Some(seats) = ends.upgrade()
            {
                lock(&seats).values().for_each(|seated| seated.signal.trip(helios_core::StopReason::SessionLocked));
            }
        });
        Arc::new(Self { parts, seats, screen: Mutex::default(), read: Mutex::default() })
    }

    /// Waits for its turn. None if it was stopped before that came.
    fn turn(&self, signal: &StopSignal, stop: StopToken) -> Option<MutexGuard<'_, ()>> {
        while !signal.is_tripped(stop) {
            match self.screen.try_lock() {
                Ok(turn) => return Some(turn),
                Err(TryLockError::Poisoned(broken)) => return Some(broken.into_inner()),
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(20)),
            }
        }
        None
    }

    /// What goes out to a program counts from then on as private wherever it might carry it. Every answer of every tool goes
    /// through here, so that no tool can forget it. Of a picture nobody here knows the words, so any word may be in it.
    fn note(&self, told: &Told) {
        let mut read = lock(&self.read);
        match told {
            Ok(all) => all.iter().for_each(|one| match one {
                Out::Text(text) => read.private.note(text),
                Out::Jpeg(_) => read.private.join(Private::unknown()),
            }),
            Err(why) => read.private.note(why),
        }
    }

    /// Whether every word of this text counts as shown to a program.
    pub fn has_shown(&self, text: &str) -> bool {
        lock(&self.read).private.holds_all(text)
    }

    /// Asks the user whether this program may use Helios, unless the user has let it in until Helios quits. `from` is what the
    /// card says about it, `name` what it calls itself, `lasting` what macOS knows of it (`Program::lasting`).
    pub fn admit(&self, connection: u64, from: &str, name: &str, lasting: Option<&str>, (ends, stop): (&StopSignal, StopToken)) -> Admitted {
        if self.parts.screen.hand.arbiter.is_locked() {
            return Admitted::No;
        }
        let name = short(name);
        if lasting.is_some_and(|program| self.parts.remembers.holds(program)) {
            self.seat(connection, from, name);
            return Admitted::Known;
        }
        let signal = StopSignal::default();
        let token = signal.token();
        let forward = signal.clone();
        let _forward = ends.on_trip(move |reason| forward.trip(reason));
        let Some(_turn) = self.turn(ends, stop) else { return Admitted::No };
        if ends.is_tripped(stop) {
            return Admitted::No;
        }
        let shown = Shown { shows: &*self.parts.shows, connection };
        shown.says(format!("{name} asks to use Helios"));
        let approvals = self.parts.screen.hand.approvals.for_guest(from.into(), signal.clone());
        let entry = approvals.door(lasting.is_some(), token);
        drop(shown);
        if entry == Entry::No || ends.is_tripped(stop) {
            self.parts.shows.left(connection);
            return Admitted::No;
        }
        if let (Entry::UntilQuit, Some(program)) = (entry, lasting) {
            self.parts.remembers.keep(program, from);
        }
        self.seat(connection, from, name);
        Admitted::Asked
    }

    /// A program that the user has let in is there again, and will want to see something in a moment. A browser begins to list what is in its page only when it
    /// is asked for it, and needs two or three seconds for that, so the one in front is asked now.
    pub fn expects(&self, program: &str) {
        let hand = &self.parts.screen.hand;
        if hand.arbiter.is_locked() || !self.parts.remembers.holds(program) {
            return;
        }
        if let Some(front) =
            hand.apps.front().filter(|front| Group::of(&front.id.0) == Some(Group::Browser) && hand.allowance.permissions.may_control(&front.id))
        {
            hand.stir(&front);
        }
    }

    fn seat(&self, connection: u64, from: &str, name: String) {
        let nowhere = App { pid: 0, id: AppId(String::new()), name: String::new() };
        let inner = Inner {
            may_look: HashSet::new(),
            declined: HashSet::new(),
            // The first id of every connection is another one, so that the id of one never names a control in another.
            kept: Kept::new(outside(nowhere), usize::try_from(connection % 1000 + 1).unwrap_or(1) * 1000),
            shelf: files::Shelf::default(),
            steps: vec![],
            changed: None,
            listed: String::new(),
            hosts: HashMap::new(),
            wrote: None,
            refused_last: (String::new(), 0),
        };
        let seated = Seated {
            connection,
            from: from.into(),
            name,
            signal: StopSignal::default(),
            inner: Mutex::new(inner),
            began: (SystemTime::now(), Instant::now()),
            shows: self.parts.shows.clone(),
        };
        lock(&self.seats).insert(connection, Arc::new(seated));
    }

    /// The connection is over. Its yes goes with it.
    pub fn gone(&self, connection: u64) {
        let gone = lock(&self.seats).remove(&connection);
        if let Some(seated) = &gone {
            seated.signal.trip(helios_core::StopReason::Button);
        }
    }

    /// One call. Every argument is checked here, and a refusal is one plain sentence.
    pub fn call(&self, connection: u64, tool: &str, arguments: &Json, (ends, stop): (&StopSignal, StopToken)) -> Told {
        let seated = lock(&self.seats).get(&connection).cloned().ok_or("The user has not let this program use Helios.")?;
        let arbiter = &self.parts.screen.hand.arbiter;
        if arbiter.is_locked() {
            return Err(LOCKED.into());
        }
        let mut inner = lock(&seated.inner);
        let token = seated.signal.token();
        let forward = seated.signal.clone();
        let _forward = ends.on_trip(move |reason| forward.trip(reason));
        if ends.is_tripped(stop) {
            return Err(ENDED.into());
        }
        let args = Args { tool, arguments };
        // Only the search for files neither touches the screen nor asks anything.
        let _turn = if tool == "find_files" { None } else { Some(self.turn(&seated.signal, token).ok_or(ENDED)?) };
        let shown = Shown { shows: &*self.parts.shows, connection };
        let mut call = Call { guests: self, shown: &shown, seated: &seated, inner: &mut inner, token };
        let told = match tool {
            "look" => call.look(&args),
            "act" => call.act_and_look(&args),
            "do" => call.lines(&args),
            "search_web" => call.search_web(&args),
            "steps" => call.steps(&args),
            "read_page" => call.read_page(&args),
            "set_volume" => call.set_volume(&args),
            "move_window" => call.move_window(&args),
            "move_pointer" => call.move_pointer(&args),
            "set_reminder" => call.set_reminder(&args),
            "use_file" => call.use_file(&args),
            "rename_files" | "move_files" | "write_file" | "undo_changes" => call.change_files(&args),
            "open_app" => call.open_app(&args),
            "open_page" => call.open_page(&args),
            "find_files" => call.find_files(&args),
            "find_moment" => call.find_moment(&args),
            "wait_for" => call.wait_for(&args),
            "ask_user" => call.ask_user(&args),
            _ => Err("There is no such tool.".into()),
        };
        // Whatever was written on a card belongs to that card alone.
        inner.kept.work.by_user.clear();
        self.note(&told);
        drop(shown);
        if seated.signal.is_tripped(token) {
            return Err(if arbiter.is_locked() { LOCKED } else { ENDED }.into());
        }
        told
    }
}

/// True also when something was pressed before the app stopped answering, which nobody can tell from here. A program that was told
/// "nothing was done" would do it again.
fn frozen(app: &str) -> String {
    format!("{} is not responding, so look at it again before you repeat anything.", short(app))
}

/// A problem in words for the program that asked.
fn said(problem: Problem) -> String {
    match (problem.code, &problem.subject) {
        (ErrorCode::AppFrozen, Some(app)) => frozen(app),
        _ => problem.message(),
    }
}

/// Whether another program may see or use an app of this kind.
enum Sight {
    Free,
    /// With a card the first time in a connection.
    Asks,
    Never(&'static str),
}

/// A `match` over every kind, so that a new one is decided before this compiles.
fn sight(group: Option<Group>) -> Sight {
    match group {
        Some(Group::Passwords | Group::SystemPrompt) => Sight::Never(NEVER_SHOWN),
        Some(Group::System | Group::Launcher) => Sight::Never(THE_SYSTEMS),
        // None is an ordinary app. What is done there is judged by the rules, like for Helios' own model.
        Some(Group::Browser) | None => Sight::Free,
        Some(Group::Mail | Group::Messaging | Group::Settings | Group::RunsCommands | Group::Remote | Group::Installer) => Sight::Asks,
    }
}

/// One connection while one call of it, or its door, is shown to the user.
struct Shown<'a> {
    shows: &'a dyn Shows,
    connection: u64,
}

impl Shown<'_> {
    fn says(&self, line: String) {
        self.shows.acting(self.connection, Some(line));
    }
}

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        self.shows.acting(self.connection, None);
    }
}

/// A name that another program or an app has chosen, as one short line.
fn short(name: &str) -> String {
    let name: String = clean(name).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_NAME).collect();
    if name.is_empty() { "Another program".into() } else { name }
}

/// Work for a program: no words of the user, and nothing it says or sees is trusted.
fn outside(app: App) -> Work {
    let mut work = Work::new(TaskId::new(), "", app);
    work.has_read_outside = true;
    work.private = Private::unknown();
    work.is_for_program = true;
    work
}

/// The arguments of one call. They were written by another program.
struct Args<'a> {
    tool: &'a str,
    arguments: &'a Json,
}

impl<'a> Args<'a> {
    fn misfit(&self) -> String {
        format!("These arguments do not fit {}.", self.tool)
    }

    /// No other member than these.
    fn only(&self, names: &[&str]) -> Result<(), String> {
        match self.arguments {
            Json::Object(members) if members.iter().all(|(name, _)| names.contains(&name.as_str())) => Ok(()),
            _ => Err(self.misfit()),
        }
    }

    /// A text of at most this many letters, without control signs, and not empty.
    fn text(&self, name: &str, most: usize) -> Result<Option<&'a str>, String> {
        let Some(value) = self.arguments.get(name) else { return Ok(None) };
        let fits = |text: &&str| !text.trim().is_empty() && text.chars().count() <= most && !text.chars().any(|sign| sign.is_control() && sign != '\n');
        value.as_str().filter(fits).map(Some).ok_or_else(|| self.misfit())
    }

    fn needed(&self, name: &str, most: usize) -> Result<&'a str, String> {
        self.text(name, most)?.ok_or_else(|| self.misfit())
    }
}

/// What every action takes, in the order in which it is explained.
const TAKES: [(&str, &[&str]); 12] = [
    ("click", &["on", "label"]),
    ("double_click", &["on", "label"]),
    ("right_click", &["on", "label"]),
    ("type", &["on", "text", "replace"]),
    ("press", &["keys", "times"]),
    ("scroll", &["on", "to", "pages"]),
    ("drag", &["on", "onto"]),
    ("hover", &["on"]),
    ("menu", &["path"]),
    ("click_at", &["x", "y"]),
    ("drag_at", &["x", "y", "x2", "y2"]),
    (BY_SIGHT, &["text"]),
];
/// A click on what has no words in the list, by what it looks like. Only a line of `do` comes to this, when nothing is called so.
const BY_SIGHT: &str = "click_by_sight";

impl<'a> Args<'a> {
    /// The action and what it takes. Whoever is told only that something does not fit tries the same again, so each refusal names what is wrong.
    fn action(&self) -> Result<(&'static str, &'static [&'static str]), String> {
        let all = || TAKES.iter().map(|(name, _)| *name).filter(|name| *name != BY_SIGHT).collect::<Vec<_>>().join(", ");
        let Some(given) = self.text("action", 20)? else { return Err(format!("{} needs action, one of: {}.", self.tool, all())) };
        let (action, takes) =
            TAKES.into_iter().find(|(name, _)| *name == given).ok_or_else(|| format!("There is no action {}. There are: {}.", short(given), all()))?;
        let Json::Object(members) = self.arguments else { return Err(self.misfit()) };
        if let Some((wrong, _)) = members.iter().find(|(name, _)| !["app", "action"].contains(&name.as_str()) && !takes.contains(&name.as_str())) {
            return Err(format!("{action} does not take {}. It takes: {}.", short(wrong), takes.join(", ")));
        }
        Ok((action, takes))
    }

    fn flag(&self, name: &str) -> Result<bool, String> {
        self.arguments.get(name).map_or(Ok(false), |value| value.as_bool().ok_or_else(|| format!("{name} is true or false.")))
    }
}

/// Said when the form is right but not what is in it.
fn not_possible(action: &str) -> String {
    match action {
        "type" => "That is not possible here: text has at most 1900 letters, and replace is true or false.",
        "press" => "These keys are not known. keys is one key or a shortcut, such as return, tab, down, space or cmd+f, and times is from 1 to 20.",
        "scroll" => "scroll needs on, the id of a list or an area, and to: up, down, left or right. pages is from 1 to 5.",
        "menu" => "menu needs path, the words from the menu bar on, such as [\"View\",\"Zoom In\"].",
        "drag" => "drag needs on and onto, both ids from your last look.",
        "click_at" | "drag_at" => "The places go from 0 to 1000, x from the left and y from the top.",
        _ => "This control cannot be pressed now. Choose another one from your last look.",
    }
    .into()
}

/// What of the window is not as it was, line by line. All of it if most of it is new.
fn what_is_new(before: &str, now: &str) -> String {
    let old: HashSet<&str> = before.lines().map(str::trim).collect();
    let fresh: Vec<&str> = now.lines().filter(|line| !old.contains(line.trim())).collect();
    if before.is_empty() || fresh.len() * 2 > now.lines().count() {
        format!("\nThe window now:\n{now}")
    } else if fresh.is_empty() {
        "\nNothing else in the window has changed.".into()
    } else {
        format!("\nNew or changed in the window:\n{}", fresh.join("\n"))
    }
}

/// A field that says by its name alone that it is for searching. Nothing longer: "Search or comment" is for both.
fn says_search(label: &str) -> bool {
    let label = label.trim().to_lowercase();
    matches!(label.as_str(), "search" | "find" | "filter") || label.starts_with("search the ")
}

/// A few controls, each with its id and its words.
fn names_of(ids: &[String], scene: &Scene) -> String {
    let name = |id: &String| format!("{id} \"{}\"", scene.element(id).map_or_else(String::new, |one| short(&one.label)));
    ids.iter().take(6).map(name).collect::<Vec<_>>().join(", ")
}

/// Whether a button says that something is ended, thrown away or written over. The rules ask about what deletes, sends, pays and the like by themselves.
fn ends_something(names: &str) -> bool {
    const WORDS: [&str; 24] = [
        "quit",
        "exit",
        "close",
        "end",
        "stop",
        "eject",
        "unmount",
        "restart",
        "reboot",
        "shut",
        "reset",
        "restore",
        "revert",
        "discard",
        "clear",
        "replace",
        "overwrite",
        "merge",
        "apply",
        "format",
        "disconnect",
        "leave",
        "kill",
        "abort",
    ];
    names.to_lowercase().split(|sign: char| !sign.is_alphabetic()).any(|word| WORDS.contains(&word))
}

/// Menus of pages are often made of plain words that say nothing of being pressed. Whoever sees them clicks them, so they can be chosen here as well. What is
/// pressed by that is judged by the word, like a button that is called so.
fn with_words(choices: Choices, scene: &Scene) -> Choices {
    let is_word = |id: &&String| {
        let word = scene.element(id);
        word.is_some_and(|one| one.in_page && matches!(one.role, Role::Text | Role::Heading) && one.visible.is_some() && !one.label.trim().is_empty())
    };
    let words: Vec<String> = choices.any.iter().filter(|id| !choices.pressable.contains(id)).filter(is_word).cloned().collect();
    Choices { pressable: [choices.pressable, words].concat(), ..choices }
}

struct Call<'a> {
    guests: &'a Guests,
    shown: &'a Shown<'a>,
    seated: &'a Seated,
    inner: &'a mut Inner,
    token: StopToken,
}

impl Call<'_> {
    fn parts(&self) -> &Parts {
        &self.guests.parts
    }

    /// Whether this control can be written into, where that is what is wanted.
    fn takes_it(&self, id: &str, action: &str) -> Result<Option<Json>, String> {
        let scene = self.inner.kept.scene().ok_or(LOOK_FIRST)?;
        let editable = scene.choices().editable;
        if action == "type" && !editable.iter().any(|one| one == id) {
            let fields = if editable.is_empty() { NO_FIELD.into() } else { format!("The fields are: {}.", names_of(&editable, scene)) };
            return Err(format!("{id} takes no text. {fields}"));
        }
        Ok(Some(Json::text(id)))
    }

    /// The control an action is about: by its id, or else the only one with these words, or for a text the field that can be meant.
    fn meant_by(&self, args: &Args, action: &str, label: Option<&str>) -> Result<Option<Json>, String> {
        let scene = self.inner.kept.scene().ok_or(LOOK_FIRST)?;
        let choices = with_words(scene.choices(), scene);
        let several = |ids: &[String]| names_of(ids, scene);
        let only = |ids: Vec<String>, none: String, many: &str| match &ids[..] {
            [id] => Ok(Some(Json::text(id.as_str()))),
            [] => Err(none),
            _ => Err(format!("{many} {}.", several(&ids))),
        };
        match (action, label) {
            ("click" | "double_click" | "right_click", Some(label)) => {
                let wanted = label.trim().to_lowercase();
                let ids = choices.pressable.into_iter().filter(|id| scene.element(id).is_some_and(|one| one.label.trim().to_lowercase() == wanted)).collect();
                only(
                    ids,
                    format!("Nothing that can be pressed in your last look is called {}.", short(label)),
                    "Several are called that, so say which with on:",
                )
            }
            // A calculator has no field and takes keys. Only what stands on its keys: a letter could be a shortcut of the app.
            ("type", _)
                if choices.editable.is_empty()
                    && Group::of(&scene.tree.app.id.0).is_none()
                    && !scene.tree.elements.iter().any(|one| one.in_page)
                    && args.text("text", 60)?.is_some_and(helios_actions::is_keypad) =>
            {
                Ok(None)
            }
            ("type", _) => {
                let focused = choices.editable.iter().find(|id| scene.element(id).is_some_and(|one| one.states.contains(&helios_platform::State::Focused)));
                match focused {
                    Some(id) => Ok(Some(Json::text(id.as_str()))),
                    None => only(choices.editable, NO_FIELD.into(), "type needs on, the id of the field. The fields are:"),
                }
            }
            ("click" | "double_click" | "right_click" | "hover" | "scroll" | "drag", _) => {
                Err(format!("{action} needs on, an id from your last look, such as e12."))
            }
            _ => Ok(None),
        }
    }

    /// For words typed into the search field of a page: the host they go to, how many letters, and whether they hold something the program was shown that
    /// is nobody else's business. None for everything else.
    fn search_of(&self, seat: &Seat, action: &helios_actions::Action) -> Option<(String, usize, bool)> {
        let helios_actions::Action::Type { on, text, .. } = action else { return None };
        if let Some(line) = seat.scene()?.element(on).filter(|field| !field.in_page) {
            // An address in the line of the browser goes to its site like one that is opened, so it is the same yes, and for plain pages only.
            let address = crate::act::leads_somewhere(&seat.scene()?.tree.app, line).then(|| full_address(text))??;
            let host = host_of(&address)?;
            let rest = &address["https://".len() + host.len()..];
            if !sites::is_plain(&address) || is_vault(&address) || lock(&self.guests.read).refused.contains(&site(&host)) {
                return None;
            }
            let read = lock(&self.guests.read);
            let shown = sites::in_address(rest).to_lowercase();
            let joined: String = shown.chars().filter(|sign| sign.is_alphanumeric()).collect();
            let carries = read.private.holds_known(&shown, &read.gone, "") || read.private.is_hidden_in(&joined, &read.gone);
            return Some((host, rest.len().max(1), carries));
        }
        let field = seat.scene()?.element(on).filter(|field| field.in_page && (field.is_search || says_search(&field.label)))?;
        let (host, words) = (host_of(&field.page)?, text.trim());
        if words.chars().count() > MOST_SEARCHED || words.contains('\n') || lock(&self.guests.read).refused.contains(&site(&host)) {
            return None;
        }
        let read = lock(&self.guests.read);
        let (shown, joined) = (words.to_lowercase(), words.to_lowercase().chars().filter(|sign| sign.is_alphanumeric()).collect::<String>());
        let carries = read.private.holds_known(&shown, &read.gone, "") || read.private.is_hidden_in(&joined, &read.gone);
        Some((host, words.len().max(1), carries))
    }

    /// The same screen as for the tasks, with this connection's stop and its cards.
    fn screen(&self) -> Screen {
        let mut screen = self.parts().screen.clone();
        screen.hand.approvals = self.approvals();
        screen.hand.signal = self.seated.signal.clone();
        screen
    }

    fn approvals(&self) -> Approvals {
        self.parts().screen.hand.approvals.for_guest(self.seated.from.clone(), self.seated.signal.clone())
    }

    fn hand(&self) -> &Hand {
        &self.parts().screen.hand
    }

    fn says(&self, what: &str) {
        self.shown.says(format!("{} is using Helios: {what}", self.seated.name));
    }

    fn stopped(&self) -> Result<(), String> {
        if self.seated.signal.is_tripped(self.token) { Err(ENDED.into()) } else { Ok(()) }
    }

    /// Until nothing holds Helios any more.
    fn wait_clear(&self) -> Result<(), String> {
        while self.hand().arbiter.current().is_some_and(|hold| hold != Hold::Stopped) {
            self.stopped()?;
            thread::sleep(Duration::from_millis(20));
        }
        self.hand().arbiter.wait_until_clear().map_err(|problem| problem.message())
    }

    fn did(&mut self, kind: Kind, app: Option<String>, end: End, began: Instant) {
        self.inner.steps.push(Traced { kind, app, end, took: began.elapsed() });
    }

    fn is_itself(&self, app: &App) -> bool {
        app.pid == self.hand().own_pid || is_own(app.pid)
    }

    /// An app that is open and may be looked at. Without a name, the one in front.
    fn running(&self, name: Option<&str>) -> Result<App, String> {
        let hand = self.hand();
        let app = match name {
            None => {
                let front = hand.apps.front().ok_or("Say which app to look at.")?;
                if self.is_itself(&front) {
                    return Err(ITSELF.into());
                }
                front
            }
            Some(name) => {
                let is_meant = |app: &App| app.name.eq_ignore_ascii_case(name.trim());
                let mut meant = hand.apps.running().into_iter().filter(is_meant);
                let app = meant.next().ok_or_else(|| {
                    if name.trim().eq_ignore_ascii_case("helios") {
                        ITSELF.to_string()
                    } else {
                        format!("{} is not open. Open it with open_app first.", short(name))
                    }
                })?;
                if self.is_itself(&app) {
                    return Err(ITSELF.into());
                }
                app
            }
        };
        if hand.is_closed(&app) {
            return Err(NEVER_SHOWN.into());
        }
        if let Sight::Never(why) = sight(Group::of(&app.id.0)) {
            return Err(why.into());
        }
        // Nothing that comes from outside may make macOS ask the user for a permission.
        if !hand.allowance.permissions.may_control(&app.id) {
            return Err(format!("Helios has no permission to use {}. The user can give it in Helios.", short(&app.name)));
        }
        Ok(app)
    }

    /// Helios' own model asks before it turns to mail, messages, the settings, a terminal and the like when the user has not
    /// mentioned it, and here the user mentions nothing. So those are asked about before they are read, once in a connection.
    /// Acting there is asked about by the rules.
    fn may_see(&mut self, app: &App) -> Result<(), String> {
        match sight(Group::of(&app.id.0)) {
            Sight::Free => return Ok(()),
            Sight::Never(why) => return Err(why.into()),
            Sight::Asks if self.inner.may_look.contains(&app.id) => return Ok(()),
            Sight::Asks => {}
        }
        self.says(&format!("asking to look at {}", short(&app.name)));
        let card = Request {
            task: self.inner.kept.work.task.clone(),
            assessment: Assessment { level: Level::Ask, category: Category::NewApp, rule: "a new app", always_asks: true, takes_a_hand: false },
            app: app.id.clone(),
            app_name: app.name.clone(),
            in_web_page: false,
            host: None,
            facts: vec![],
            typed: None,
        };
        self.asks(format!("look {}", app.id.0), card)?;
        self.inner.may_look.insert(app.id.clone());
        Ok(())
    }

    /// A card for what no rule of an action decides. A no is kept: asking again and again does not wear the user down.
    fn asks(&mut self, about: String, card: Request) -> Result<(), String> {
        if self.inner.declined.contains(&about) {
            return Err(NOT_ALLOWED.into());
        }
        if self.approvals().ask(card, self.token) == Answer::Once {
            return Ok(());
        }
        self.stopped()?;
        self.inner.declined.insert(about);
        Err(NOT_ALLOWED.into())
    }

    fn look(&mut self, args: &Args) -> Told {
        args.only(&["app", "picture"])?;
        let wants_picture = args.flag("picture")?;
        let app = self.running(args.text("app", 100)?)?;
        self.look_at(app, wants_picture)
    }

    /// The list of a window, and a picture if it is wanted or if the list says little. A picture costs a model more time than all the rest.
    fn look_at(&mut self, app: App, wants_picture: bool) -> Told {
        self.may_see(&app)?;
        self.wait_clear()?;
        let name = short(&app.name);
        self.says(&format!("looking at {name}"));
        let began = Instant::now();
        self.inner.kept.turn_to(app.clone());
        let screen = self.screen();
        let mut seat = Seat::new(&screen, outside(app.clone()));
        seat.swap(&mut self.inner.kept);
        // A picture only if the permission is there already.
        let may_picture = screen.hand.allowance.permissions.state(Permission::Screen) == Allowed::All;
        seat.see_from_now(may_picture && wants_picture);
        seat.watch_window();
        let mut looked = seat.look(&|_| (), self.token);
        if looked.is_ok() && may_picture && !wants_picture && seat.names_little() {
            seat.see_from_now(true);
            seat.watch_window();
            looked = seat.look(&|_| (), self.token);
        }
        let offers = if looked.is_ok() { seat.offers(true) } else { String::new() };
        let (jpeg, about) = seat.picture();
        seat.see_from_now(false);
        seat.swap(&mut self.inner.kept);
        drop(seat);
        self.did(Kind::Read, Some(name), if looked.is_ok() { End::Worked } else { End::Failed }, began);
        let words = looked.map_err(said)?;
        let words = if jpeg.is_some() { words } else { words.replace(" and click_at.", ".") };
        let words = lines::without_empty(&words);
        self.inner.listed.clone_from(&words);
        let about = match &jpeg {
            Some(_) => "",
            None if may_picture => "\nIf this list does not say enough, look again with picture: true.",
            None => about,
        };
        let words = lines::with_few_numbers(&words, &words);
        let mut told = vec![Out::Text(format!("app: {}\n{words}{offers}{about}", clean(&app.name)))];
        told.extend(jpeg.map(Out::Jpeg));
        Ok(told)
    }

    /// One action, and what has changed by it, so that the next one needs no look before it.
    fn act_and_look(&mut self, args: &Args) -> Told {
        let app = args.needed("app", 100)?;
        let mut told = match self.act(args).0 {
            Ok(told) => told,
            // Refused before anything was looked at anew: the last look still counts.
            Err(why) if self.inner.kept.scene().is_some() || self.seated.signal.is_tripped(self.token) => return Err(why),
            // What keeps it from being looked at anew is the same as what kept it from being done.
            Err(why) => return Err(why + &self.news(app).unwrap_or_default()),
        };
        // An app that is gone by now, or that cannot be read, has no news. What was done is told all the same.
        let news = self.news(app).unwrap_or_default();
        if let Some(Out::Text(line)) = told.first_mut() {
            *line += &news;
        }
        Ok(told)
    }

    /// What is different in the window since the program was last told of it, with the ids. Those of the rest still count.
    fn news(&mut self, app: &str) -> Option<String> {
        let before = std::mem::take(&mut self.inner.listed);
        let words = lines::without_empty(&self.look_again(app).ok()?.replace(" and click_at.", "."));
        let news = lines::with_few_numbers(&what_is_new(&before, &words), &words);
        self.inner.listed = words;
        Some(news)
    }

    /// And whether it shows that it is done, so that another step may follow.
    fn act(&mut self, args: &Args) -> (Told, bool) {
        let mut goes_on = false;
        let mut told = self.act_once(args, &mut goes_on);
        // A page goes on building itself after it was looked at. Nothing was done, so it is tried once more on what is there now: the ids are the same.
        if told.as_ref().is_err_and(|why| CHANGED.iter().any(|start| why.starts_with(start)))
            && let Ok(app) = args.needed("app", 100)
            && self.look_again(app).is_ok()
        {
            told = self.act_once(args, &mut goes_on);
        }
        (told, goes_on)
    }

    fn act_once(&mut self, args: &Args, goes_on: &mut bool) -> Told {
        let name = args.needed("app", 100)?;
        let (action, takes) = args.action()?;
        let label = args.text("label", 60)?;
        let app = self.running(Some(name))?;
        if self.inner.kept.work.app.pid != app.pid {
            return Err(LOOK_FIRST.into());
        }
        // The list gives a number only where words are not enough, so words may stand here as well.
        let (mut given_on, mut given_onto) = (None, None);
        for (name, place) in [("on", &mut given_on), ("onto", &mut given_onto)] {
            let Some(what) = args.text(name, 100)? else { continue };
            let is_id = what.len() > 1 && what.starts_with('e') && what[1..].bytes().all(|sign| sign.is_ascii_digit());
            let scene = self.inner.kept.scene().ok_or(LOOK_FIRST)?;
            *place = Some(Json::text(&if is_id {
                if scene.element(what).is_none() {
                    return Err(OLD_ID.into());
                }
                what.to_string()
            } else {
                let choices = with_words(scene.choices(), scene);
                lines::find(what, if action == "type" { &choices.editable } else { &choices.any }, scene)?
            }));
        }
        let on = match given_on.as_ref().and_then(Json::as_str) {
            Some(id) => self.takes_it(id, action)?,
            None => self.meant_by(args, action, label)?,
        };
        // The same form in which Helios' own model answers, so that the same check reads it.
        let mut members = vec![("do".to_string(), Json::text(if action == BY_SIGHT { "click_at" } else { action })), ("expect".into(), Json::text(""))];
        let mut add = |name: &str, value: Option<&Json>, otherwise: Option<Json>| {
            members.extend(value.cloned().or(otherwise).map(|value| (name.to_string(), value)));
        };
        let given = |name: &str| match name {
            "on" => on.as_ref(),
            "onto" => given_onto.as_ref(),
            _ => args.arguments.get(name),
        };
        match action {
            "drag" => {
                add("from", given("on"), None);
                add("to", given("onto"), None);
            }
            BY_SIGHT => add("what", given("text"), None),
            _ => {
                for name in takes.iter().filter(|name| **name != "label") {
                    let otherwise = match *name {
                        "replace" => Some(Json::Bool(false)),
                        "times" | "pages" => Some(Json::Int(1)),
                        _ => None,
                    };
                    add(name, given(name), otherwise);
                }
            }
        }
        let screen = self.screen();
        let mut seat = Seat::new(&screen, outside(app.clone()));
        seat.swap(&mut self.inner.kept);
        // Whoever points has seen the picture itself and says where, so no model of ours looks for it.
        let choices = seat.choices().map(|choices| Choices { names_places: action == BY_SIGHT, can_open_path: false, ..choices });
        let choices = choices.map(|choices| match seat.scene() {
            Some(scene) => with_words(choices, scene),
            None => choices,
        });
        if (POINTED.contains(&action) || action == BY_SIGHT) && !(choices.as_ref().is_some_and(|choices| choices.can_point) && seat.sees_it_again()) {
            seat.see_from_now(false);
            seat.swap(&mut self.inner.kept);
            return Err("There is no picture from your last look, so there is no place in it. Look again.".into());
        }
        let step = choices.and_then(|choices| choices.read(&Json::Object(members)));
        let told = match step {
            None => Err(LOOK_FIRST.to_string()),
            Some(Err(_)) => Err(not_possible(action)),
            Some(Ok(step)) => {
                if let helios_actions::Action::Press { keys, .. } = &step.action
                    && (self.guests.parts.is_ours)(keys)
                {
                    Err("That shortcut belongs to Helios itself.".into())
                } else {
                    Ok(step)
                }
            }
        };
        let done = told.map(|step| {
            self.shown.says(format!("{} is using Helios: {}", self.seated.name, seat.describe(&step.action)));
            // Nothing is expected because of what was done before: the rules about a new app count each time.
            seat.work.forget_used();
            // A search goes to the site like an address of it, so the same yes covers both, for so many letters.
            let search = self.search_of(&seat, &step.action);
            if let Some((host, letters, carries)) = &search {
                let has_room = self.inner.hosts.get(host).is_some_and(|sent| sent + letters <= MOST_SENT);
                if has_room && !carries && !self.approvals().asks_always() {
                    // For this one action only.
                    seat.work.private = Private::default();
                    if let helios_actions::Action::Type { text, .. } = &step.action {
                        seat.work.may_go = Some(text.trim().into());
                    }
                } else if !carries {
                    seat.work.also = Some(format!("more searches and pages of {host} without asking, while it is connected. They can carry what it has seen"));
                }
            }
            seat.meant = label.map(String::from);
            seat.work.is_unseen = matches!(&step.action, helios_actions::Action::Press { keys, .. } if lines::is_unseen(&keys.to_string()));
            if let Some(takeover) = &screen.takeover {
                takeover.start();
            }
            let began = Instant::now();
            // What the rules know nothing bad of: in an ordinary app a word on a button is what everybody goes by. Where others are reached or a page chooses
            // its words, somebody looks at it a second time, and without anybody who could the user is asked.
            // Only for a button that is clicked. A menu or a shortcut can end the whole app, and some buttons end or replace something as well.
            // The word has to be the whole story: not where a page chooses it, not in a dialog whose question says what the button means, and not in a
            // language whose words nobody here knows.
            let is_ordinary = Group::of(&app.id.0).is_none()
                && screen.hand.around.is_english()
                && matches!((&step.action, seat.scene()), (helios_actions::Action::Click(on), Some(scene)) if scene.element(on).is_some_and(|one| {
                    // In this very window, and called what the program believes. Otherwise something else may be pressed in the end.
                    scene.other(on).is_none()
                        && scene.window_of(on).is_none()
                        && label.is_none_or(|label| label.trim().eq_ignore_ascii_case(one.label.trim()))
                        && !one.in_page && one.is_sure && !scene.tree.window.as_ref().is_some_and(|window| window.is_dialog) && scene.question(Some(one)).is_empty()
                }));
            // And a command that everybody knows, such as File > New: the word says all of it there as well.
            let is_known_command = Group::of(&app.id.0).is_none()
                && screen.hand.around.is_english()
                && matches!(&step.action, helios_actions::Action::Menu(path) if path.last().is_some_and(|last| helios_actions::is_known_command(last)));
            // Where and as what it is saved the rules have looked at, and if there is such a file already, another window asks.
            let is_saving = seat.scene().is_some_and(crate::scene::Scene::asks_where_to_save);
            // There nothing can be lost but a sum, and its key says "All Clear".
            let is_calculator = app.id.0.eq_ignore_ascii_case("com.apple.calculator");
            let (doubts, signal) = (&self.guests.parts.doubts, &self.seated.signal);
            let has_doubts = |app: &str, label: &str, around: &str| {
                !(is_known_command || is_saving && label.trim() == "Save" || is_ordinary && (is_calculator || !ends_something(label)))
                    && doubts.as_ref().is_none_or(|doubts| doubts(&crate::doubt::Control { app, label, around }, (signal, self.token)))
            };
            let line = seat.act(&step, self.token, &has_doubts).map_err(said);
            let has_agreed = std::mem::take(&mut seat.work.agreed_to_also);
            (seat.work.also, seat.work.private, seat.work.may_go, seat.work.is_unseen) = (None, Private::unknown(), None, false);
            if let (Some((host, letters, _)), helios_actions::Action::Type { text, .. }) = (search, &step.action)
                && seat.verdict() != Some(&Verdict::Declined)
            {
                // Also when it went wrong, because some of it may have been typed. What goes out in two halves is known as a whole only if both are noted.
                lock(&self.guests.read).gone.add(text);
                // Only a yes on the card that said so opens the site. Without a card nothing was agreed to.
                if has_agreed {
                    *self.inner.hosts.entry(host).or_default() += letters;
                } else if let Some(sent) = self.inner.hosts.get_mut(&host) {
                    *sent += letters;
                }
            }
            (step.action, line, seat.verdict().cloned(), began)
        });
        seat.see_from_now(false);
        seat.swap(&mut self.inner.kept);
        drop(seat);
        let (action, line, verdict, began) = done?;
        let kind = match action {
            helios_actions::Action::Click(_)
            | helios_actions::Action::ClickAt { .. }
            | helios_actions::Action::DoubleClick(_)
            | helios_actions::Action::RightClick(_) => Kind::Click,
            helios_actions::Action::Type { .. } => Kind::Write,
            helios_actions::Action::Press { .. } | helios_actions::Action::Keypad(_) => Kind::Press,
            helios_actions::Action::Scroll { .. } => Kind::Scroll,
            helios_actions::Action::Drag { .. } | helios_actions::Action::DragAt { .. } => Kind::Drag,
            helios_actions::Action::Hover(_) => Kind::Point,
            _ => Kind::Choose,
        };
        self.did(kind, Some(short(&app.name)), end_of(verdict.as_ref()), began);
        // The check of what came of it says it in the words for the user.
        let hangs = Problem::about(ErrorCode::AppFrozen, &app.name).message();
        if line.as_ref().is_ok_and(|line| line.contains(&hangs)) {
            return Err(frozen(&app.name));
        }
        let line = line?.replace(DONE_YET, "");
        *goes_on = verdict == Some(Verdict::Confirmed);
        match verdict {
            Some(Verdict::Refused | Verdict::Declined) => Err(line),
            _ => Ok(vec![Out::Text(line)]),
        }
    }

    fn open_app(&mut self, args: &Args) -> Told {
        args.only(&["name"])?;
        let name = args.needed("name", 100)?.trim();
        if name.eq_ignore_ascii_case("helios") {
            return Err(ITSELF.into());
        }
        let hand = self.hand();
        let running = hand.apps.running();
        let installed = hand.apps.installed().into_iter().find(|(_, app, _)| app.eq_ignore_ascii_case(name));
        let (id, real) = installed
            .map(|(id, real, _)| (id, real))
            .or_else(|| running.iter().find(|app| app.name.eq_ignore_ascii_case(name)).map(|app| (app.id.clone(), app.name.clone())))
            .ok_or("There is no app of that name.")?;
        let there = running.iter().find(|app| app.id == id);
        if there.is_some_and(|app| self.is_itself(app)) {
            return Err(ITSELF.into());
        }
        if hand.is_closed(&there.cloned().unwrap_or_else(|| App { pid: 0, id: id.clone(), name: real.clone() })) {
            return Err(NEVER_SHOWN.into());
        }
        if let Sight::Never(why) = sight(Group::of(&id.0)) {
            return Err(why.into());
        }
        let start = hand.apps.front().filter(|app| !self.is_itself(app)).or_else(|| running.iter().find(|app| !self.is_itself(app)).cloned());
        let start = start.ok_or("No app is open to begin from.")?;
        let shown = short(&real);
        self.says(&format!("opening {shown}"));
        let began = Instant::now();
        self.inner.kept.turn_to(start.clone());
        let screen = self.screen();
        let mut seat = Seat::new(&screen, outside(start));
        seat.swap(&mut self.inner.kept);
        seat.work.forget_used();
        let went = seat.go_to(&real, &|_| Some(real.clone()), self.token);
        seat.swap(&mut self.inner.kept);
        drop(seat);
        self.inner.kept.forget_look();
        let (line, verdict) = went.map_err(said)?;
        // Without a verdict nothing had to be done: it was in front.
        let is_there = matches!(verdict, None | Some(Verdict::Confirmed));
        let end = if verdict.is_none() { End::Worked } else { end_of(verdict.as_ref()) };
        self.did(Kind::Open, Some(shown.clone()), end, began);
        if !is_there {
            return Err(line.replace(DONE_YET, ""));
        }
        // It was opened to be used, so what is in it comes along, where no card is needed for that.
        let app = self.running(Some(&real)).ok().filter(|app| matches!(sight(Group::of(&app.id.0)), Sight::Free) || self.inner.may_look.contains(&app.id));
        match app.map(|app| self.look_at(app, false)) {
            Some(Ok(mut told)) => {
                if let Some(Out::Text(text)) = told.first_mut() {
                    *text = format!("{shown} is in front.\n{text}");
                }
                Ok(told)
            }
            _ => Ok(vec![Out::Text(format!("{shown} is in front. Use look to see it."))]),
        }
    }

    fn open_page(&mut self, args: &Args) -> Told {
        args.only(&["url"])?;
        let given = args.needed("url", 1000)?;
        let host = host_of(given).ok_or("Only a plain address that begins with https:// can be opened.")?;
        // From here on the host is written in one way only: in the lists, on the card and in what is opened.
        let after = &given["https://".len()..];
        let rest = &after[after.find(['/', '?', '#']).unwrap_or(after.len())..];
        let address = &format!("https://{host}{rest}");
        // A no for a host holds for all of it, also where no card would come.
        if lock(&self.guests.read).refused.contains(&site(&host)) {
            return Err(NOT_ALLOWED.into());
        }
        if is_vault(address) {
            return Err(NEVER_SHOWN.into());
        }
        let began = Instant::now();
        // A user who wants to be asked about everything gets a card for every page.
        let always = self.approvals().asks_always();
        let is_plain = sites::is_plain(address);
        let letters = rest.len().max(1);
        // A yes for a host covers only what carries nothing of what the program was shown.
        let (is_free, carries) = {
            let read = lock(&self.guests.read);
            let shown = sites::in_address(rest).to_lowercase();
            // Also with whatever stands between the letters taken out. Other ways to disguise a word get past this.
            let joined: String = shown.chars().filter(|sign| sign.is_alphanumeric()).collect();
            // After a picture everything would count as read. Here only what is known to have been shown does.
            let carries = read.private.holds_known(&shown, &read.gone, "") || read.private.is_hidden_in(&joined, &read.gone);
            let has_room = read.free_hosts.contains(&host) || read.free_hosts.len() < MOST_FREE;
            (has_room && (!carries || matches!(rest, "" | "/")) && sites::is_free(address, &read.private, &read.gone), carries)
        };
        let sent = self.inner.hosts.get_mut(&host).filter(|sent| is_plain && !carries && **sent + letters <= MOST_SENT);
        match sent {
            _ if always => self.ask_page(address, &host, false).inspect_err(|_| self.did(Kind::Page, None, End::Declined, began))?,
            _ if is_free => _ = lock(&self.guests.read).free_hosts.insert(host),
            Some(sent) => *sent += letters,
            None => {
                // Also after a picture, in which any word may have stood: the user was asked about this very host, and every program has its own way to the
                // internet, as the card at the door says.
                let opens_the_host = is_plain;
                self.ask_page(address, &host, opens_the_host).inspect_err(|_| self.did(Kind::Page, None, End::Declined, began))?;
                if opens_the_host {
                    self.inner.hosts.insert(host, letters);
                }
            }
        }
        lock(&self.guests.read).gone.add(&sites::in_address(address));
        self.wait_clear()?;
        self.stopped()?;
        let opened = crate::tools::open_page(&*self.hand().apps, address).map_err(|problem| problem.message());
        self.did(Kind::Page, None, if opened.is_ok() { End::Worked } else { End::Failed }, began);
        opened?;
        self.inner.kept.forget_look();
        Ok(vec![Out::Text("The page is opened in the user's browser. Use look to see it.".into())])
    }

    /// The card for a page. `opens_the_host`: a yes lets this connection open further plain pages of that host.
    fn ask_page(&mut self, address: &str, host: &str, opens_the_host: bool) -> Result<(), String> {
        self.says("asking to open a page");
        let mut facts = vec![Fact { name: "Address", value: address.into() }];
        if opens_the_host {
            facts.push(Fact {
                name: "Then also",
                value: format!("more pages of {host} may open without asking, while it is connected. Their addresses can carry what it has seen"),
            });
        }
        let card = Request {
            task: self.inner.kept.work.task.clone(),
            assessment: Assessment { level: Level::Ask, category: Category::Files, rule: "Open this page", always_asks: true, takes_a_hand: false },
            app: AppId(String::new()),
            app_name: "your browser".into(),
            in_web_page: false,
            host: Some(host.into()),
            facts,
            typed: None,
        };
        // A no is a no to the host, so that a program cannot bring up card after card with other addresses there.
        self.asks(format!("page {host}"), card).inspect_err(|_| {
            if self.stopped().is_ok() {
                lock(&self.guests.read).refused.insert(site(host));
            }
        })
    }

    fn find_files(&mut self, args: &Args) -> Told {
        args.only(&["kind", "place", "name"])?;
        let kind = args.needed("kind", 40)?;
        let sort = Sort::ALL.into_iter().find(|sort| sort.word() == kind).ok_or_else(|| args.misfit())?;
        let place = match args.text("place", 40)? {
            Some(word) => Place::ALL.into_iter().find(|place| place.word() == word).ok_or_else(|| args.misfit())?,
            None => Place::Anywhere,
        };
        let name = args.text("name", 100)?.unwrap_or_default();
        let files = self.parts().files.clone().ok_or("Finding files is not possible here.")?;
        self.says("looking for files");
        let began = Instant::now();
        let (screen, token) = (self.screen(), self.token);
        // It has no turn on the screen, so it waits for nothing the user would have to answer.
        let closed = std::cell::Cell::new(None);
        let search = |wanted: &helios_platform::files::Wanted, most| {
            let found = screen.search_open_files(&files, wanted, most, token)?;
            closed.set(found.as_ref().err().copied());
            Ok(found)
        };
        let found = files::find(files.as_ref(), (&files::wanted(sort, place, name), None), &mut self.inner.shelf, &search);
        self.did(Kind::Find, None, if found.is_ok() { End::Worked } else { End::Failed }, began);
        let (lines, _) = found.map_err(|problem| problem.message())?;
        if let Some(folder) = closed.get() {
            return Err(crate::screen::folders::not_decided(folder));
        }
        // What Helios' own model is told to do next is nothing this program can do.
        let lines: Vec<_> = lines.lines().filter(|line| !line.starts_with("If the user has said to open")).collect();
        Ok(vec![Out::Text(lines.join("\n"))])
    }

    fn find_moment(&mut self, args: &Args) -> Told {
        args.only(&["file", "what"])?;
        let what = args.needed("what", 200)?;
        let film = match args.text("file", 8)? {
            // Only a number that Helios has given: a path that a program writes is never used.
            Some(file) => {
                let number = file.strip_prefix('f').and_then(|number| number.parse().ok()).ok_or_else(|| args.misfit())?;
                self.inner.shelf.get(number).ok_or("There is no file with that number. Use find_files first.")?.path.clone()
            }
            None => {
                let hand = self.hand();
                let player = hand.apps.running().into_iter().find(|app| app.id.0 == PLAYER);
                if let Some(app) = &player {
                    self.running(Some(&app.name))?;
                }
                player.and_then(|app| hand.film_in(&app)).ok_or("No film is open in QuickTime Player. Find one with find_files and give its number.")?
            }
        };
        // Reading it would bring up a question of the system, and this program has no turn to wait for the answer.
        let permissions = &self.hand().allowance.permissions;
        if let Some(folder) = permissions.folder_of(&film).filter(|&folder| permissions.answer(folder) == Some(helios_platform::Answer::NotAsked)) {
            return Err(crate::screen::folders::not_decided(folder));
        }
        let moments = self.parts().moments.clone().ok_or("Finding a moment in a film is not possible here.")?;
        // What is in a film is as private as what is in a window.
        self.says("asking to look through a film");
        let card = Request {
            task: self.inner.kept.work.task.clone(),
            assessment: Assessment { level: Level::Ask, category: Category::Files, rule: "Look through this film", always_asks: true, takes_a_hand: false },
            app: AppId(String::new()),
            app_name: "Helios".into(),
            in_web_page: false,
            host: None,
            facts: vec![Fact { name: "Film", value: film.display().to_string() }, Fact { name: "Looks for", value: what.into() }],
            typed: None,
        };
        let began = Instant::now();
        if self.approvals().ask(card, self.token) != Answer::Once {
            self.did(Kind::Watch, None, End::Declined, began);
            return Err(NOT_ALLOWED.into());
        }
        self.stopped()?;
        self.says("looking through a film");
        let found = moments.find(&film, what, (&self.seated.signal, self.token));
        self.did(Kind::Watch, None, if found.is_ok() { End::Worked } else { End::Failed }, began);
        Ok(vec![Out::Text(found?)])
    }

    fn wait_for(&mut self, args: &Args) -> Told {
        args.only(&["app", "text", "seconds"])?;
        let text = args.needed("text", 200)?.trim().to_lowercase();
        let seconds = args.arguments.get("seconds").and_then(Json::as_int).filter(|seconds| (1..=30).contains(seconds));
        let seconds = u64::try_from(seconds.ok_or_else(|| args.misfit())?).map_err(|_| args.misfit())?;
        let app = self.running(args.text("app", 100)?)?;
        self.may_see(&app)?;
        let name = short(&app.name);
        self.says(&format!("waiting for a text in {name}"));
        let began = Instant::now();
        let end = began + Duration::from_secs(seconds);
        let found = loop {
            self.stopped()?;
            let hand = self.hand();
            if hand.arbiter.is_locked() {
                return Err(LOCKED.into());
            }
            // While the user is busy nothing is read.
            if hand.arbiter.current().is_none_or(|hold| hold == Hold::Voice) {
                if hand.vault(&app) == Vault::InFront {
                    return Err(NEVER_SHOWN.into());
                }
                let scene = hand.read(&app).map_err(said)?;
                if scene.tree.has_vault {
                    return Err(NEVER_SHOWN.into());
                }
                let has = |words: &str| clean(words).to_lowercase().contains(&text);
                let in_title = scene.tree.window.as_ref().is_some_and(|window| has(&window.title));
                if in_title || scene.tree.elements.iter().any(|element| has(&element.label) || element.value.as_deref().is_some_and(has)) {
                    break true;
                }
            }
            if Instant::now() >= end {
                break false;
            }
            thread::sleep(Duration::from_millis(100));
        };
        self.did(Kind::Watch, Some(name), if found { End::Worked } else { End::Failed }, began);
        let line = if found { "The text is there.".into() } else { format!("The text did not appear within {seconds} seconds.") };
        Ok(vec![Out::Text(line)])
    }

    fn ask_user(&mut self, args: &Args) -> Told {
        args.only(&["question"])?;
        let question = args.needed("question", 500)?;
        self.says("asking you something");
        let began = Instant::now();
        let reply = self.approvals().question(Question { text: question.into(), options: vec![] }, self.token);
        let Reply::Words(words) = reply else {
            self.did(Kind::Ask, None, End::Failed, began);
            return Err("The user did not answer.".into());
        };
        self.did(Kind::Ask, None, End::Worked, began);
        Ok(vec![Out::Text(format!("The user answered: {words}"))])
    }
}

fn end_of(verdict: Option<&Verdict>) -> End {
    match verdict {
        Some(Verdict::Confirmed | Verdict::Unexpected) => End::Worked,
        Some(Verdict::Declined) => End::Declined,
        _ => End::Failed,
    }
}

/// The host of an address that can be shown on a card as it is and opened as it is shown, in the one form in which it is kept
/// and shown: small letters and no dot at its end. None for every other, also with a port.
/// What is typed into the line of a browser, as an address in full. None if it is a search or anything else.
fn full_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.contains(char::is_whitespace) || !helios_actions::words::is_address(typed) {
        return None;
    }
    let rest = typed.strip_prefix("https://").unwrap_or(typed);
    // The host in one way only, as in the lists.
    let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = host_of(&format!("https://{}", &rest[..at]))?;
    Some(format!("https://{host}{}", &rest[at..]))
}

fn host_of(address: &str) -> Option<String> {
    // Letters of other alphabets can look like these. In an address they can be written with %.
    if !address.chars().all(|sign| sign.is_ascii_graphic()) || clean(address) != address {
        return None;
    }
    let rest = address.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?.trim_end_matches('.').to_ascii_lowercase();
    let is_plain = !host.is_empty() && host.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"-.".contains(&sign));
    is_plain.then_some(host)
}

#[cfg(test)]
#[path = "guests_tests.rs"]
mod tests;
