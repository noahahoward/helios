//! What a task has done, as kinds, counts and names of apps, and the one line that says it. There is no place here for a word
//! from the screen, from a file or of what was typed. Whoever works on a task says each step with `Progress::did`, and nothing
//! is ever guessed from a sentence.
use helios_actions::{Role, text::hidden};
use helios_core::Json;
use std::time::Duration;

/// So many kinds stand in a line before "and more".
const MOST_KINDS: usize = 3;
/// In letters. A longer name is cut.
const LONGEST_NAME: usize = 40;
/// So many are kept of a name.
const LONGEST_KEPT: usize = 60;
/// Reading a window of one of these is reading a page.
const BROWSERS: [&str; 8] = ["safari", "chrome", "brave", "firefox", "edge", "arc", "opera", "vivaldi"];

macro_rules! kinds {
    ($($kind:ident $word:literal,)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Kind { $($kind,)+ }

        impl Kind {
            /// For the file of the history.
            fn word(self) -> &'static str {
                match self { $(Self::$kind => $word,)+ }
            }
            fn read(word: &str) -> Option<Self> {
                match word { $($word => Some(Self::$kind),)+ _ => None }
            }
        }
    };
}

kinds! {
    Read "read", Click "click", Button "button", Link "link", Tab "tab", Write "write", Press "press", Scroll "scroll", Drag "drag", Choose "choose", Point "point",
    Open "open", Use "use", Page "page", Search "search", Calculate "calculate", Reminder "reminder", Note "note", Volume "volume",
    Window "window", Watch "watch", Play "play", Find "find", OpenFile "open-file", ShowFile "show-file", Trash "trash",
    Rename "rename", Move "move", NewFile "new-file", Undo "undo", Ask "ask", Plan "plan", Show "show",
}

impl Kind {
    /// What sort of thing a click was on, and never what stood on it.
    pub(crate) fn click_on(role: Option<Role>) -> Self {
        match role {
            Some(Role::Button) => Self::Button,
            Some(Role::Link) => Self::Link,
            Some(Role::Tab) => Self::Tab,
            _ => Self::Click,
        }
    }
}

/// How a step ended. A step whose result nobody knows did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum End {
    Worked,
    #[default]
    Failed,
    /// The user said no.
    Declined,
}

impl End {
    fn word(self) -> &'static str {
        match self {
            Self::Worked => "done",
            Self::Failed => "failed",
            Self::Declined => "no",
        }
    }
}

/// One thing that was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub kind: Kind,
    /// The app or the game, if it is one that really is there: resolved to an installed app, and the step worked.
    pub app: Option<String>,
    pub end: End,
    pub took: Duration,
}

/// A name as it is kept: without secrets, on one line and not long.
pub(crate) fn kept(name: &str) -> String {
    let name = hidden(name).split_whitespace().collect::<Vec<_>>().join(" ");
    name.chars().take(LONGEST_KEPT).collect()
}

impl Step {
    /// The same with its name as it is kept.
    pub(crate) fn kept(mut self) -> Self {
        self.app = self.app.map(|name| kept(&name)).filter(|name| !name.is_empty());
        self
    }

    pub(crate) fn write(&self) -> Json {
        let members = [
            ("kind", Json::text(self.kind.word())),
            ("app", Json::text(self.app.as_deref().unwrap_or_default())),
            ("end", Json::text(self.end.word())),
            ("tookMs", Json::Int(self.took.as_millis().try_into().unwrap_or(i64::MAX))),
        ];
        Json::Object(members.map(|(name, value)| (name.to_string(), value)).into())
    }

    /// None for a kind this version does not know.
    pub(crate) fn read(json: &Json) -> Option<Self> {
        let text = |name| json.get(name)?.as_str();
        Some(Self {
            kind: Kind::read(text("kind")?)?,
            app: text("app").filter(|name| !name.is_empty()).map(Into::into),
            end: [End::Worked, End::Declined].into_iter().find(|end| Some(end.word()) == text("end")).unwrap_or_default(),
            took: Duration::from_millis(json.get("tookMs")?.as_int()?.try_into().ok()?),
        })
    }
}

/// What a task is at, as far as it is more than work on a request. Both go on for long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Doing {
    #[default]
    Task,
    Film,
    Game,
}

/// Why a task began, if the user did not just type it. More ways to begin are added here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cause {
    Voice,
    Reminder,
    SavedAction,
    /// Another program asked for it.
    Program(String),
}

impl Cause {
    pub fn words(&self) -> String {
        match self {
            Self::Voice => "Started by your voice".into(),
            Self::Reminder => "Started by a reminder".into(),
            Self::SavedAction => "Started by a saved action".into(),
            Self::Program(name) => format!("Started by {}", short(&kept(name))),
        }
    }

    pub(crate) fn word(&self) -> String {
        match self {
            Self::Voice => "voice".into(),
            Self::Reminder => "reminder".into(),
            Self::SavedAction => "saved".into(),
            Self::Program(name) => format!("program:{name}"),
        }
    }

    pub(crate) fn read(word: &str) -> Option<Self> {
        match word {
            "voice" => Some(Self::Voice),
            "reminder" => Some(Self::Reminder),
            "saved" => Some(Self::SavedAction),
            _ => Some(Self::Program(word.strip_prefix("program:")?.into())),
        }
    }
}

fn short(name: &str) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match name.char_indices().nth(LONGEST_NAME) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tense {
    /// While it goes on.
    Present,
    Past,
}

fn is_browser(name: &str) -> bool {
    name.to_lowercase().split_whitespace().any(|word| BROWSERS.contains(&word))
}

/// "Clicked 2 things", "reading the page". Begins small.
fn phrase(kind: Kind, name: &str, count: usize, tense: Tense) -> String {
    let now = tense == Tense::Present;
    let verb = |past: &'static str, present: &'static str| if now { present } else { past };
    // One of it, and several.
    let things = |one: &str, many: &str| if count == 1 { one.to_string() } else { format!("{count} {many}") };
    let often = if count == 1 { String::new() } else { format!(" {count} times") };
    let app = if name.is_empty() { "an app" } else { name };
    match kind {
        Kind::Read if is_browser(name) => format!("{} {}", verb("read", "reading"), things(if now { "the page" } else { "a page" }, "pages")),
        Kind::Read => format!("{} {}", verb("read", "reading"), things(if now { "the window" } else { "a window" }, "windows")),
        Kind::Click => format!("{} {}", verb("clicked", "clicking"), things("a thing", "things")),
        Kind::Button => format!("{} {}", verb("clicked", "clicking"), things("a button", "buttons")),
        Kind::Link => format!("{} {}", verb("clicked", "clicking"), things("a link", "links")),
        Kind::Tab => format!("{} {}", verb("chose", "choosing"), things("a tab", "tabs")),
        Kind::Write => format!("{} {}", verb("wrote", "writing"), things("a text", "texts")),
        Kind::Press => format!("{} {}", verb("pressed", "pressing"), things("a key", "keys")),
        Kind::Scroll => format!("{}{often}", verb("scrolled", "scrolling")),
        Kind::Drag => format!("{} {}", verb("dragged", "dragging"), things("a thing", "things")),
        Kind::Choose => format!("{} {}", verb("chose", "choosing"), things("from a menu", "menu items")),
        Kind::Point => format!("{} the pointer", verb("moved", "moving")),
        Kind::Open => format!("{} {app}", verb("opened", "opening")),
        Kind::Use => format!("{} {app}", verb("used", "using")),
        Kind::Page => format!("{} {}", verb("opened", "opening"), things("a page", "pages")),
        Kind::Search => format!("{} the web{often}", verb("searched", "searching")),
        Kind::Calculate => format!("{}{often}", verb("calculated", "calculating")),
        Kind::Reminder => format!("{} {}", verb("set", "setting"), things("a reminder", "reminders")),
        Kind::Note => format!("{} {}", verb("took", "taking"), things("a note", "notes")),
        Kind::Volume => format!("{} the volume", verb("changed", "changing")),
        Kind::Window => format!("{} {}", verb("moved", "moving"), things("a window", "windows")),
        Kind::Watch => format!("{} {}{often}", verb("watched", "watching"), if name.is_empty() { "the screen" } else { name }),
        Kind::Play => format!("{} {}{often}", verb("played", "playing"), if name.is_empty() { "a game" } else { name }),
        Kind::Find => format!("{} for files", verb("looked", "looking")),
        Kind::OpenFile => format!("{} {}", verb("opened", "opening"), things("a file", "files")),
        Kind::ShowFile => format!("{} {}", verb("showed", "showing"), things("a file", "files")),
        Kind::Trash => format!("{} {} to the Trash", verb("moved", "moving"), things("a file", "files")),
        // One step may be many files, so no number of them is said.
        Kind::Rename => format!("{} files{often}", verb("renamed", "renaming")),
        Kind::Move => format!("{} files{often}", verb("moved", "moving")),
        Kind::NewFile => format!("{} {}", verb("wrote", "writing"), things("a file", "files")),
        Kind::Undo => format!("{} {}", verb("undid", "undoing"), things("a change", "changes")),
        Kind::Ask => format!("{} you{often}", verb("asked", "asking")),
        Kind::Plan => format!("{} for a plan", verb("asked", "asking")),
        // `name` is what was shown, and only if the user has said it: nothing from the screen stands here.
        Kind::Show if name.is_empty() => format!("{} you where", verb("showed", "showing")),
        Kind::Show => format!("{} you where: {name}", verb("showed", "showing")),
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The line of one step, for the list.
pub fn one(step: &Step) -> String {
    capital(&phrase(step.kind, &short(step.app.as_deref().unwrap_or_default()), 1, Tense::Past))
}

/// The line of a task, in two parts, so that the second is never cut off.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Summary {
    /// "Used Mail, wrote a text".
    pub did: String,
    /// "1 did not work".
    pub missed: String,
}

impl Summary {
    pub fn text(&self) -> String {
        [&self.did, &self.missed].into_iter().filter(|part| !part.is_empty()).map(String::as_str).collect::<Vec<_>>().join(", ")
    }
}

fn name_of(step: &Step) -> &str {
    step.app.as_deref().unwrap_or_default()
}

/// What worked, grouped and counted in the order in which it first came, and then how much did not.
pub fn summary(steps: &[Step], tense: Tense) -> Summary {
    let worked = || steps.iter().filter(|step| step.end == End::Worked);
    let in_app = |name: &str| worked().any(|step| matches!(step.kind, Kind::Open | Kind::Use) && name_of(step) == name);
    let mut kinds: Vec<(Kind, &str, usize)> = vec![];
    for step in worked() {
        let app = name_of(step);
        // "Used Mail, read a window" says the same thing twice.
        if step.kind == Kind::Read && !is_browser(app) && in_app(app) {
            continue;
        }
        // An app that was opened and then used is named once.
        let is_app = |kind| matches!(kind, Kind::Open | Kind::Use);
        let same = kinds.iter_mut().find(|(kind, name, _)| match step.kind {
            Kind::Open | Kind::Use => is_app(*kind) && *name == app,
            Kind::Play | Kind::Watch => *kind == step.kind && *name == app,
            // Pages of all browsers count together, and so do the other windows.
            Kind::Read => *kind == Kind::Read && is_browser(name) == is_browser(app),
            other => *kind == other,
        });
        match same {
            Some((.., count)) => *count += 1,
            None => kinds.push((step.kind, app, 1)),
        }
    }
    let mut did: Vec<String> = kinds.iter().take(MOST_KINDS).map(|(kind, name, count)| phrase(*kind, &short(name), *count, tense)).collect();
    if kinds.len() > MOST_KINDS {
        did.push("and more".into());
    }
    let ended = |end| steps.iter().filter(|step| step.end == end).count();
    let mut missed = vec![];
    let failed = ended(End::Failed);
    if failed > 0 {
        let what = if !did.is_empty() {
            ""
        } else if failed == 1 {
            " step"
        } else {
            " steps"
        };
        missed.push(format!("{failed}{what} did not work"));
    }
    match ended(End::Declined) {
        0 => {}
        1 => missed.push("you said no once".into()),
        times => missed.push(format!("you said no {times} times")),
    }
    let mut missed = missed.join(", ");
    if did.is_empty() {
        missed = capital(&missed);
    }
    Summary { did: capital(&did.join(", ")), missed }
}

#[cfg(test)]
#[path = "trace_tests.rs"]
mod tests;
