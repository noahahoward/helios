//! What a task has done, as kinds, counts and names of apps, and the one line that says it. There is no place here for a word
//! from the screen, from a file or of what was typed.
use helios_core::Json;

/// So many kinds stand in a line before "and more".
const MOST_KINDS: usize = 3;
/// In letters. A longer name is cut.
const LONGEST_NAME: usize = 40;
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
    Read "read", Click "click", Write "write", Press "press", Scroll "scroll", Drag "drag", Choose "choose", Point "point",
    Open "open", Use "use", Page "page", Search "search", Calculate "calculate", Reminder "reminder", Note "note", Volume "volume",
    Window "window", Play "play", Find "find", OpenFile "open-file", ShowFile "show-file", Trash "trash", Ask "ask", Plan "plan",
}

/// How a step ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum End {
    #[default]
    Worked,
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
    /// The app or the game. Empty for everything else.
    pub name: String,
    pub end: End,
    pub took_ms: u64,
}

impl Step {
    pub(crate) fn write(&self) -> Json {
        let members = [
            ("kind", Json::text(self.kind.word())),
            ("name", Json::text(&self.name)),
            ("end", Json::text(self.end.word())),
            ("tookMs", Json::Int(self.took_ms.try_into().unwrap_or(i64::MAX))),
        ];
        Json::Object(members.map(|(name, value)| (name.to_string(), value)).into())
    }

    /// None for a kind this version does not know.
    pub(crate) fn read(json: &Json) -> Option<Self> {
        let text = |name| json.get(name)?.as_str();
        Some(Self {
            kind: Kind::read(text("kind")?)?,
            name: text("name")?.into(),
            end: [End::Worked, End::Failed, End::Declined].into_iter().find(|end| Some(end.word()) == text("end"))?,
            took_ms: json.get("tookMs")?.as_int()?.try_into().ok()?,
        })
    }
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
            Self::Program(name) => format!("Started by {}", short(name)),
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

/// What a line about a step says, which whoever works on a task writes down for itself. Only the kind, how it ended and the name
/// of an app or a game are taken from it. Lines of other forms give nothing. The marks are those the tools and the screen use, so
/// how it ended is a good guess and no more. `Progress::ended` says it for sure.
pub(crate) fn heard(line: &str) -> Option<(Kind, String, End)> {
    let line = line.lines().next()?.trim();
    let small = line.to_ascii_lowercase(); // letter for letter as long as the line
    if small.contains(": you have done exactly this") {
        return None;
    }
    let after = |start: &str| line.strip_prefix(start);
    let screen = after("You ").filter(|_| after("You worked in ").is_none() && after("You asked the user ").is_none());
    let kind = match screen {
        Some(what) => {
            [
                ("clicked ", Kind::Click),
                ("wrote ", Kind::Write),
                ("pressed ", Kind::Press),
                ("scrolled ", Kind::Scroll),
                ("dragged ", Kind::Drag),
                ("chose ", Kind::Choose),
                ("moved the pointer", Kind::Point),
                ("opened ", Kind::Open),
            ]
            .into_iter()
            .find(|(start, _)| what.starts_with(start))?
            .1
        }
        None => {
            [
                ("You worked in ", Kind::Use),
                ("You asked the user ", Kind::Ask),
                ("open_app ", Kind::Open),
                ("open_url ", Kind::Page),
                ("set_reminder ", Kind::Reminder),
                ("remember ", Kind::Note),
                ("search ", Kind::Search),
                ("calculate ", Kind::Calculate),
                ("move_pointer ", Kind::Point),
                ("set_volume ", Kind::Volume),
                ("move_window ", Kind::Window),
                ("play ", Kind::Play),
                ("played ", Kind::Play),
                ("find_files ", Kind::Find),
                ("open_file ", Kind::OpenFile),
                ("show_file ", Kind::ShowFile),
                ("move_to_trash ", Kind::Trash),
                ("A plan was asked for", Kind::Plan),
            ]
            .into_iter()
            .find(|(start, _)| line.starts_with(start))?
            .1
        }
    };
    let has = |mark: &str| small.contains(mark);
    let end = if has(": not done: the user") {
        End::Declined
    } else if screen.is_some() {
        if has(": confirmed") || has(": it was done") || has(": it is opened") { End::Worked } else { End::Failed }
    } else if has(": not done") || has(": it did not work") || has(": you have tried exactly this") {
        End::Failed
    } else {
        End::Worked
    };
    // A name is only taken from a step that worked: otherwise it is whatever a model has made up.
    let named = |start: &str| after(start)?.split_once(": ").map(|(name, _)| name);
    let name = match kind {
        _ if screen.is_some() || end != End::Worked => None,
        Kind::Use => named("You worked in "),
        Kind::Open => named("open_app "),
        Kind::Play => named("play ").or_else(|| named("played ")),
        _ => None,
    };
    Some((kind, name.filter(|name| is_name(name)).map(short).unwrap_or_default(), end))
}

/// Not an address and not a path.
fn is_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(['/', '\\']) && name.chars().count() <= 80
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
        Kind::Play => format!("{} {}{often}", verb("played", "playing"), if name.is_empty() { "a game" } else { name }),
        Kind::Find => format!("{} for files", verb("looked", "looking")),
        Kind::OpenFile => format!("{} {}", verb("opened", "opening"), things("a file", "files")),
        Kind::ShowFile => format!("{} {}", verb("showed", "showing"), things("a file", "files")),
        Kind::Trash => format!("{} {} to the Trash", verb("moved", "moving"), things("a file", "files")),
        Kind::Ask => format!("{} you{often}", verb("asked", "asking")),
        Kind::Plan => format!("{} for a plan", verb("asked", "asking")),
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The line of one step, for the list.
pub fn one(step: &Step) -> String {
    capital(&phrase(step.kind, &step.name, 1, Tense::Past))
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

/// What worked, grouped and counted in the order in which it first came, and then how much did not.
pub fn summary(steps: &[Step], tense: Tense) -> Summary {
    let worked = || steps.iter().filter(|step| step.end == End::Worked);
    let in_app = |name: &str| worked().any(|step| matches!(step.kind, Kind::Open | Kind::Use) && step.name == name);
    let mut kinds: Vec<(Kind, &str, usize)> = vec![];
    for step in worked() {
        // "Used Mail, read a window" says the same thing twice.
        if step.kind == Kind::Read && !is_browser(&step.name) && in_app(&step.name) {
            continue;
        }
        // An app that was opened and then used is named once.
        let is_app = |kind| matches!(kind, Kind::Open | Kind::Use);
        let same = kinds.iter_mut().find(|(kind, name, _)| match step.kind {
            Kind::Open | Kind::Use => is_app(*kind) && *name == step.name,
            Kind::Play => *kind == Kind::Play && *name == step.name,
            // Pages of all browsers count together, and so do the other windows.
            Kind::Read => *kind == Kind::Read && is_browser(name) == is_browser(&step.name),
            other => *kind == other,
        });
        match same {
            Some((.., count)) => *count += 1,
            None => kinds.push((step.kind, &step.name, 1)),
        }
    }
    let mut did: Vec<String> = kinds.iter().take(MOST_KINDS).map(|(kind, name, count)| phrase(*kind, name, *count, tense)).collect();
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
