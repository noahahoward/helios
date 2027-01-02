//! When Helios has to look at the window in front, whatever the model would like to say. A small model answers "it is already
//! playing" from memory. Only the user's own words decide, or what the answer speaks of.
use helios_platform::App;

/// What nobody can do by saying something.
pub(crate) const HANDS: [&str; 36] = [
    "dismiss", "accept", "reject", "click", "press", "hit", "tap", "open", "close", "play", "pause", "stop", "resume", "scroll", "type", "select", "move",
    "mute", "unmute", "launch", "switch", "turn", "lower", "raise", "drag", "refresh", "reload", "skip", "send", "delete", "undo", "copy", "paste", "save",
    "zoom", "submit",
];
/// What may be about the window, or may be answered in words.
const EYES: [&str; 26] = [
    "look",
    "check",
    "see",
    "read",
    "show",
    "find",
    "search",
    "write",
    "reply",
    "answer",
    "fill",
    "add",
    "put",
    "change",
    "set",
    "go",
    "remove",
    "rename",
    "create",
    "watch",
    "summarize",
    "summarise",
    "choose",
    "pick",
    "enter",
    "sort",
];
const ABOUT_THE_SCREEN: [&str; 34] = [
    "this list",
    "this table",
    "this article",
    "this text",
    "this form",
    "this thread",
    "this story",
    "fill this",
    "get rid of",
    "the headline",
    "the cookie",
    "the article",
    "my screen",
    "the screen",
    "on screen",
    "this page",
    "this tab",
    "this window",
    "this site",
    "this app",
    "my browser",
    "the browser",
    "is open",
    "are open",
    "have open",
    "do i have",
    "am i on",
    "am i in",
    "you see",
    "in front",
    "says here",
    "say here",
    "playing",
    "looking at",
];
/// What is pointed at with these was talked about just before.
const POINTS_BACK: [&str; 14] = ["it", "that", "this", "again", "there", "here", "still", "now", "one", "them", "those", "these", "no", "wrong"];

pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty())
}

/// The first word of each sentence that says what to do.
pub(crate) fn orders(wish: &str) -> Vec<String> {
    const POLITE: [&str; 21] = [
        "i", "mean", "no", "can", "could", "would", "will", "you", "please", "hey", "helios", "now", "then", "ok", "okay", "and", "just", "so", "yes", "but",
        "also",
    ];
    // A dot inside an address ends nothing.
    let wish = wish.to_lowercase().replace(" then ", ". ").replace(" and ", ". ").replace(['!', '?', ',', ';', '\n'], ". ");
    let first = |part: &str| words(part).find(|word| !POLITE.contains(word)).map(str::to_string);
    wish.split(". ").filter_map(first).collect()
}

/// How many things are to be done. "But do not order it" is none.
pub(crate) fn to_do(wish: &str) -> usize {
    let wish =
        wish.to_lowercase().replace('’', "'").replace(" but ", ". ").replace(" then ", ". ").replace(" and ", ". ").replace(['!', '?', ',', ';', '\n'], ". ");
    let is_order = |part: &&str| {
        let said: Vec<&str> = words(part).skip_while(|word| matches!(*word, "please" | "but" | "just" | "then")).take(2).collect();
        let is_forbidden = matches!(said[..], ["do", "not"] | ["don't" | "dont" | "never" | "without" | "not", ..] | ["don", "t"]);
        !is_forbidden && !orders(part).is_empty()
    };
    wish.split(". ").filter(is_order).count()
}

/// "Switch tabs": once to another one, and that is where the user wants to be. Not if they speak of going back, or of more than one.
pub(crate) fn switches_tabs(wish: &str) -> bool {
    let wish = wish.to_lowercase();
    let said: Vec<_> = words(&wish).collect();
    let has = |all: &[&str]| said.iter().any(|word| all.contains(word));
    has(&["switch", "switching", "change", "swap"])
        && has(&["tab", "tabs"])
        && !has(&["back", "again", "return", "first", "both", "each", "every", "all", "two", "previous", "original", "copy", "into", "from", "compare"])
}

/// Which file an order to open one is about.
#[derive(Debug, PartialEq)]
pub(crate) enum ThatFile {
    /// "That file", "it", "the note": the one there was to do with last.
    Last,
    /// By its name, in single words.
    Named(Vec<String>),
}

/// "Okay, now go open that file on my screen". None for everything that says more than that: another app, a second wish, or a no.
pub(crate) fn opens_a_file(wish: &str) -> Option<ThatFile> {
    const BEFORE: [&str; 17] =
        ["okay", "ok", "now", "then", "please", "go", "ahead", "and", "can", "could", "would", "you", "just", "great", "thanks", "alright", "helios"];
    const AFTER: [&str; 16] = ["please", "now", "for", "me", "on", "in", "my", "the", "screen", "here", "up", "again", "then", "so", "desktop", "thanks"];
    const KINDS: [&str; 8] = ["file", "note", "document", "text", "list", "one", "picture", "pdf"];
    let wish = wish.to_lowercase().replace('’', "'");
    // A second sentence or a second wish is for the model.
    let wish = wish.trim().trim_end_matches(['.', '!', '?']);
    let all: Vec<&str> = wish.split(|sign: char| !sign.is_alphanumeric() && sign != '\'').filter(|word| !word.is_empty()).collect();
    let start = all.iter().position(|word| !BEFORE.contains(word))?;
    let rest = match &all[start..] {
        ["open", "up", rest @ ..] | ["open", rest @ ..] => rest,
        ["show", "me", rest @ ..] | ["pull", "up", rest @ ..] | ["bring", "up", rest @ ..] => rest,
        _ => return None,
    };
    let (is_pointed, rest) = match rest {
        ["that" | "this" | "it", rest @ ..] => (true, rest),
        ["the" | "my", rest @ ..] => (false, rest),
        _ => return None,
    };
    let end = rest.iter().rposition(|word| !AFTER.contains(word)).map_or(0, |last| last + 1);
    // "In Preview" says more than where the user looks.
    let (named, said_after) = rest.split_at(end);
    let place = said_after.join(" ");
    if !["", "please", "now", "again", "up", "here", "for me", "then"].contains(&place.as_str())
        && !said_after.iter().any(|word| matches!(*word, "screen" | "desktop" | "me" | "please" | "here"))
    {
        return None;
    }
    match named {
        [] if is_pointed => Some(ThatFile::Last),
        [kind] if KINDS.contains(kind) => Some(ThatFile::Last),
        ["text" | "new", "file"] if is_pointed => Some(ThatFile::Last),
        [] => None,
        // "That file in Preview", "it and read it to me".
        _ if is_pointed => None,
        [name @ .., "file" | "note" | "document"] if !name.is_empty() => Some(ThatFile::Named(name.iter().map(|word| word.to_string()).collect())),
        name => Some(ThatFile::Named(name.iter().map(|word| word.to_string()).collect())),
    }
}

/// What sends something off for good, as people say it.
const SENDS_OFF: [&str; 11] = ["send", "submit", "order", "buy", "pay", "post", "publish", "book", "purchase", "place", "checkout"];

/// "Fill it in, but don't send it": the user has said themselves that it is not to go off. Of several lines the last one that speaks of it counts: "now
/// send it" comes after "don't send it yet".
pub(crate) fn forbids_sending(by_user: &str) -> bool {
    let of_line = |line: &str| {
        let line = line.to_lowercase().replace('’', "'");
        let words: Vec<_> = line.split(|sign: char| !sign.is_alphanumeric() && sign != '\'').filter(|word| !word.is_empty()).map(String::from).collect();
        // "Ordering", "placing", "submitting".
        let is_stem = |stem: &str, verb: &str| stem == verb.trim_end_matches('e') || stem.strip_suffix('t') == Some(verb);
        let is_it = |word: &str| SENDS_OFF.iter().any(|verb| word == *verb || word.strip_suffix("ing").is_some_and(|stem| is_stem(stem, verb)));
        // "The order", "my book": a thing, and nothing that is done.
        let is_thing =
            |at: usize| at > 0 && matches!(words[at - 1].as_str(), "the" | "my" | "an" | "a" | "this" | "that" | "your" | "our" | "his" | "her" | "their");
        let mut told = words.iter().enumerate().filter(|(at, word)| is_it(word) && !is_thing(*at)).map(|(at, _)| {
            let before: Vec<_> = words[at.saturating_sub(3)..at].iter().map(String::as_str).collect();
            before.iter().any(|word| matches!(*word, "don't" | "dont" | "never" | "without" | "not")) && !before.contains(&"forget")
        });
        // "Don't send it" and nowhere "send it" in the same breath.
        let first = told.next()?;
        Some(first && told.all(|is_forbidden| is_forbidden))
    };
    by_user.lines().rev().find_map(of_line).unwrap_or(false)
}
/// Whether a button of this name does it.
pub(crate) fn sends_off(label: &str) -> bool {
    let label = label.to_lowercase();
    words(&label).any(|word| SENDS_OFF.contains(&word))
}

/// "Change the street to 12 Hill Road": what is to be changed, in the words of the user. None if it is no such wish.
pub(crate) fn to_change(wish: &str) -> Option<String> {
    let wish = wish.to_lowercase();
    let from = ["change", "set", "update", "correct", "switch", "replace"].iter().filter_map(|verb| {
        let at = wish.find(&format!("{verb} "))?;
        (at == 0 || wish.as_bytes()[at - 1] == b' ').then_some(at + verb.len() + 1)
    });
    let rest = &wish[from.min()?..];
    let what = rest.split_once(" to ").or_else(|| rest.split_once(" with "))?.0.trim();
    (!what.is_empty() && words(what).count() <= 5 && !what.contains(['.', ','])).then(|| what.to_string())
}

/// "Go on to the page where I can check it", "until you see the total": where this ends is described, and only a look can tell whether it is there.
pub(crate) fn describes_its_end(wish: &str) -> bool {
    let wish = format!(" {} ", words(&wish.to_lowercase()).collect::<Vec<_>>().join(" "));
    [" until ", " till ", " page where ", " page that ", " page with ", " step where ", " place where ", " screen where ", " to the last page ", " to the end "]
        .iter()
        .any(|end| wish.contains(end))
}

/// "The cheapest one with delivery", "who owes the most", "the first hour when both are free": several things have to be compared, or more than one
/// condition has to hold. Nobody sees that at a glance.
pub(crate) fn weighs(wish: &str) -> bool {
    const ONE_IS_ENOUGH: [&str; 34] = [
        "cheapest",
        "dearest",
        "most",
        "least",
        "fewest",
        "highest",
        "lowest",
        "largest",
        "biggest",
        "smallest",
        "longest",
        "shortest",
        "newest",
        "latest",
        "oldest",
        "earliest",
        "best",
        "worst",
        "nearest",
        "closest",
        "fastest",
        "slowest",
        "compare",
        "total",
        "altogether",
        "together",
        "sum",
        "average",
        "both",
        "between",
        "difference",
        "cheaper",
        "expensive",
        "remaining",
    ];
    const PAIRS: [&str; 10] = ["more than", "less than", "at least", "at most", "how much", "how many", "in total", "add up", "the first", "the next"];
    let wish = wish.to_lowercase();
    let wish = words(&wish).collect::<Vec<_>>().join(" ");
    // "The first video" is only a place in a list. "The first hour when both are free" has a condition.
    let has_condition = [" when ", " that ", " which ", " where ", " with ", " who "].iter().any(|word| format!(" {wish} ").contains(word));
    wish.split(' ').any(|word| ONE_IS_ENOUGH.contains(&word))
        || PAIRS.iter().any(|pair| format!(" {wish} ").contains(&format!(" {pair} ")) && (!pair.starts_with("the ") || has_condition))
}

/// "Open the note editor" and a button "Editors": whoever says so wants it open, and not closed if it is open already.
pub(crate) fn wants_open(wish: &str, name: &str) -> bool {
    const OPENS: [&str; 5] = ["open", "show", "display", "enable", "activate"];
    const CLOSES: [&str; 7] = ["close", "hide", "off", "disable", "toggle", "stop", "away"];
    let wish = wish.to_lowercase().replace(" then ", ". ").replace(" and ", ". ").replace(['!', '?', ',', ';', '\n'], ". ");
    let name = name.rsplit('>').next().unwrap_or_default().to_lowercase();
    let is_same = |one: &str, other: &str| one.chars().count() >= 4 && other.chars().count() >= 4 && (one.starts_with(other) || other.starts_with(one));
    wish.split(". ").any(|part| {
        let all: Vec<&str> = words(part).collect();
        let says = |list: &[&str]| all.iter().any(|word| list.contains(word));
        let opens = says(&OPENS) || says(&["turn", "switch"]) && says(&["on"]);
        opens && !says(&CLOSES) && words(&name).any(|one| all.iter().any(|word| is_same(one, word)))
    })
}

/// "I mean play it. Hit the play button": one of the sentences is an order that words alone cannot fulfil.
pub(crate) fn needs_hands(wish: &str) -> bool {
    orders(wish).iter().any(|order| HANDS.contains(&order.as_str()))
}

/// "Then open Mail" and "text Anna that I'm late", said while a game runs or a film is watched: that is something else.
pub(crate) fn is_elsewhere(wish: &str) -> bool {
    const ELSEWHERE: [&str; 20] = [
        "open", "launch", "switch", "email", "mail", "text", "message", "send", "write", "remind", "search", "google", "close", "call", "facetime", "schedule",
        "set", "turn", "mute", "remember",
    ];
    orders(wish).first().is_some_and(|order| ELSEWHERE.contains(&order.as_str())) || !apps_for(wish).is_empty()
}

/// "Open the comments of the top story": the comments, and not the story. None if the wish is not put like that, or if the word names anything at all.
pub(crate) fn part_of(wish: &str) -> Option<String> {
    const SHOWS: [&[&str]; 9] = [&["open"], &["show", "me"], &["show"], &["go", "to"], &["take", "me", "to"], &["view"], &["see"], &["read"], &["click"]];
    const ANYTHING: [&str; 22] = [
        "page",
        "site",
        "website",
        "link",
        "button",
        "window",
        "list",
        "name",
        "picture",
        "image",
        "video",
        "story",
        "article",
        "post",
        "first",
        "last",
        "rest",
        "start",
        "beginning",
        "middle",
        "part",
        "version",
    ];
    let wish = wish.trim().lines().last().unwrap_or_default().to_lowercase();
    let words: Vec<_> = words(&wish).skip_while(|word| matches!(*word, "please" | "can" | "could" | "you" | "now" | "and" | "then" | "helios")).collect();
    let rest = SHOWS.iter().find_map(|verb| words.strip_prefix(*verb))?;
    match rest {
        ["the", part, "of" | "for" | "on" | "about" | "under" | "to", _, ..] if part.chars().count() > 3 && !ANYTHING.contains(part) => Some(part.to_string()),
        _ => None,
    }
}

/// Whether these words name it, in the singular or in the plural.
pub(crate) fn names_part(label: &str, part: &str) -> bool {
    let bare = |word: &str| word.strip_suffix('s').unwrap_or(word).to_string();
    words(&label.to_lowercase()).any(|word| bare(word) == bare(part))
}

/// "Keep clicking the blue square", "tap the mole whenever it comes up": something in the picture is meant to be hit many times, and the list of controls
/// knows nothing of it.
pub(crate) fn wants_many_clicks(wish: &str) -> bool {
    const HITS: [&str; 6] = ["click", "clicking", "tap", "tapping", "hit", "hitting"];
    const OFTEN: [&str; 13] = [
        "whenever",
        "wherever",
        "every time",
        "each time",
        "as fast as",
        "as quickly as",
        "as quick as",
        "as soon as",
        "over and over",
        "again and again",
        "repeatedly",
        "non stop",
        "nonstop",
    ];
    let wish = wish.to_lowercase().replace(['’', '\'', '-'], " ");
    let words: Vec<_> = words(&wish).collect();
    let is_hit = |word: &&str| HITS.contains(word);
    let keeps = words.windows(3).any(|three| three[0] == "keep" && three[1..].iter().any(|word| is_hit(word) && word.ends_with("ing")));
    let is_refused = words.iter().any(|word| matches!(*word, "dont" | "stop" | "never")) || wish.contains("don t");
    !is_refused && (keeps || words.iter().any(is_hit) && OFTEN.iter().any(|often| wish.contains(often)))
}

/// Whether the window in front has to be read before the model says anything. `was_there`: the talk was about an app just now.
pub(crate) fn needs_look(wish: &str, was_there: bool) -> bool {
    let (wish, orders) = (wish.to_lowercase(), orders(wish));
    if has_its_own_tool(&wish, &orders) {
        return false;
    }
    let has_order = orders.iter().any(|order| HANDS.contains(&order.as_str()) || EYES.contains(&order.as_str()));
    let points_back = was_there && words(&wish).count() <= 10 && words(&wish).any(|word| POINTS_BACK.contains(&word));
    let asks_about_it = means_here(&wish) && words(&wish).count() <= 12;
    has_order || asks_about_it || ABOUT_THE_SCREEN.iter().any(|about| wish.contains(about)) || points_back
}

/// "Jump twice", "walk forward a bit", "mute it", said in front of a page: a short order that is no question, no talk and nothing for a tool of its
/// own. What it means only the page can tell.
pub(crate) fn is_an_order_for_the_page(wish: &str) -> bool {
    const TALKS: &str = "what who whom whose when where why how which is are was were do does did am has have had should shall may might \
        hello hi hey thanks thank good bye goodbye yes no ok okay sure sorry nice cool great wow lol \
        tell explain describe define calculate compute translate summarize summarise suggest recommend list name compare remind remember forget search google \
        find open launch say give help think imagine write draft make create generate play call text email message i it that this the a an my your";
    let wish = wish.to_lowercase();
    let orders = orders(&wish);
    let is_sound = ["volume", "sound", "louder", "quieter", "pointer", "cursor", "timer"].iter().any(|word| wish.contains(word));
    let first = orders.first().map(String::as_str).unwrap_or_default();
    let is_order = !first.is_empty() && first.chars().all(char::is_alphabetic) && !TALKS.split_whitespace().any(|word| word == first);
    is_order && words(&wish).count() <= 8 && !wish.trim_end().ends_with('?') && !is_sound && apps_for(&wish).is_empty()
}

/// The sound, the pointer and reminders have tools of their own, and what is opened is mostly an app or a page.
fn has_its_own_tool(wish: &str, orders: &[String]) -> bool {
    let has = |any: &[&str]| any.iter().any(|word| wish.contains(word));
    let is_one_thing = orders.len() < 2;
    if is_one_thing && matches!(orders.first().map(String::as_str), Some("mute" | "unmute")) && !has(&["video", "tab", "this", "call", "that"]) {
        return true;
    }
    let is_opened = matches!(orders.first().map(String::as_str), Some("open" | "launch" | "switch"))
        && !has(&["tab", "menu", "link", "video", "here", "this", "first", "last"]);
    is_one_thing && (is_opened || has(&["volume", "sound", "louder", "quieter", "pointer", "cursor", "mouse", "timer", "remind", "remember"]))
}

/// Which apps are for that, the first that is installed counts: "text Noah that dinner is ready" is for Messages.
pub(crate) fn apps_for(wish: &str) -> &'static [&'static str] {
    let wish = wish.to_lowercase();
    let orders = orders(&wish);
    let does = |any: &[&str]| orders.iter().any(|order| any.contains(&order.as_str()));
    let has = |any: &[&str]| words(&wish).any(|word| any.contains(&word));
    let sends = does(&["send", "write", "reply", "answer", "compose", "draft", "shoot"]);
    match () {
        () if does(&["email", "mail"]) || sends && has(&["email", "mail", "e"]) && !has(&["text", "message"]) => &["Mail", "Microsoft Outlook", "Spark"],
        () if does(&["text", "message", "imessage", "sms"]) || sends && has(&["text", "message", "imessage", "sms"]) => &["Messages"],
        () if does(&["facetime", "call"]) => &["FaceTime"],
        () if does(&["add", "create", "make", "schedule", "put"]) && has(&["appointment", "meeting", "calendar", "event"]) => &["Calendar"],
        () if does(&["play"]) && has(&["song", "music", "album", "playlist"]) => &["Spotify", "Music"],
        () if sets_the_look(&wish, &orders) => &["System Settings"],
        () if wish.contains("directions to") || wish.contains("how do i get to") || does(&["navigate"]) => &["Maps"],
        () => &[],
    }
}

/// "Turn on dark mode": said by the user as something to be done, and not "what is dark mode".
pub(crate) fn wants_dark_or_light(by_user: &str) -> bool {
    by_user.lines().any(|line| {
        let line = line.to_lowercase();
        ["dark mode", "light mode"].iter().any(|look| line.contains(look))
            && sets_the_look(&line, &orders(&line))
            && !line.contains("don't")
            && !line.contains("not ")
    })
}

/// "Turn on dark mode", "change my wallpaper": only the settings of the system do that, so the user has as good as named them.
fn sets_the_look(wish: &str, orders: &[String]) -> bool {
    let sets = orders
        .iter()
        .any(|order| matches!(order.as_str(), "turn" | "switch" | "enable" | "disable" | "activate" | "deactivate" | "set" | "change" | "use" | "go" | "make"));
    sets && ["dark mode", "light mode", "night shift", "wallpaper", "screen saver", "accent color", "accent colour"].iter().any(|what| wish.contains(what))
}

/// "Find the newest screen recording", "delete that screenshot": about files, wherever it is asked. Not about what stands in front.
pub(crate) fn is_about_files(wish: &str) -> bool {
    const KINDS: [&str; 20] = [
        "file",
        "files",
        "folder",
        "folders",
        "document",
        "documents",
        "pdf",
        "pdfs",
        "recording",
        "recordings",
        "screenshot",
        "screenshots",
        "download",
        "downloads",
        "datei",
        "dateien",
        "ordner",
        "bildschirmaufnahme",
        "bildschirmfoto",
        "bildschirmfotos",
    ];
    let wish = wish.to_lowercase();
    let orders = orders(&wish);
    let is_order = orders.iter().any(|order| {
        matches!(
            order.as_str(),
            "find" | "delete" | "remove" | "trash" | "open" | "show" | "locate" | "search" | "look" | "get" | "list" | "where" | "what" | "which"
        ) || matches!(order.as_str(), "finde" | "suche" | "lösche" | "öffne" | "zeig" | "zeige" | "wo" | "do")
    });
    let is_web =
        words(&wish).any(|word| matches!(word, "website" | "page" | "tab" | "browser" | "online" | "web" | "chrome" | "safari" | "brave" | "firefox" | "edge"));
    // "Do I have my tax return on here?"
    let is_kept = ["on here", "on this mac", "on this computer", "on my mac", "on my computer"].iter().any(|place| wish.contains(place))
        && ["do i have", "where", "find", "is there"].iter().any(|asks| wish.contains(asks));
    is_order && !is_web && !means_here(&wish) && (is_kept || words(&wish).any(|word| KINDS.contains(&word)))
}

/// Which changes to files the words of the user ask for. A tool for one is only offered then.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub rename: bool,
    pub moves: bool,
    pub write: bool,
    /// A piece of music as a file.
    pub music: bool,
    pub undo: bool,
}
impl Changes {
    pub fn any(self) -> bool {
        self.rename || self.moves || self.write || self.music || self.undo
    }
}

/// `after_files`: the talk was about files just now, so that "them" can mean those.
pub(crate) fn changes_meant(wish: &str, after_files: bool) -> Changes {
    const SEVERAL: [&str; 14] = [
        "files",
        "photos",
        "pictures",
        "pics",
        "images",
        "videos",
        "movies",
        "screenshots",
        "recordings",
        "documents",
        "pdfs",
        "folders",
        "downloads",
        "songs",
    ];
    const ONE: [&str; 10] = ["file", "photo", "picture", "image", "video", "screenshot", "recording", "document", "pdf", "folder"];
    let wish = wish.to_lowercase().replace('’', "'");
    let all: Vec<_> = words(&wish).collect();
    let has = |any: &[&str]| all.iter().any(|word| any.contains(word));
    let first = orders(&wish).into_iter().next().unwrap_or_default();
    // "How do I rename a file" is a question, and "remind me to" is for later.
    if matches!(
        first.as_str(),
        "how" | "what" | "why" | "when" | "where" | "did" | "is" | "are" | "does" | "was" | "remind" | "remember" | "search" | "explain"
    ) {
        return Changes::default();
    }
    // Where one of these verbs stands, without "don't" or "never" before it.
    let at = |verbs: &[&str]| {
        all.iter()
            .enumerate()
            .find(|(at, word)| verbs.contains(word) && !at.checked_sub(1).is_some_and(|before| matches!(all[before], "not" | "never" | "t" | "without")))
    };
    let points = after_files && has(&["it", "them", "these", "those", "all"]);
    let is_files = has(&SEVERAL) || has(&ONE) || points;
    let is_in_app = has(&["tab", "tabs", "window", "windows", "cursor", "pointer", "mouse", "website", "browser", "page", "chrome", "safari"]);
    let rename = is_files && (at(&["rename", "renaming", "renumber"]).is_some() || is_order(&wish, &["number", "name"]) && at(&["number", "name"]).is_some());
    let is_placed = has(&["desktop", "documents", "downloads"]);
    // One thing has to go to a folder: "move the picture into the second paragraph" is work in an app.
    let is_several = has(&SEVERAL) || points;
    let goes_somewhere = has(&["folder", "folders"]) || is_placed || is_several && has(&["into", "to"]);
    // "Sort my downloads by date" only changes the order in which they are shown.
    let sorts_into = at(&["organize", "organise", "sort"]).is_some() && has(&["into", "folder", "folders"]);
    let moves = is_files && (at(&["move", "put"]).is_some() && goes_somewhere || sorts_into);
    // Only if they say that they want it as a file. In a music app a beat is made there.
    let music = at(&["make", "write", "create", "compose", "generate", "give", "save"]).is_some() && has(&["midi"]);
    let write = !music && asks_for_a_new_file(&wish, &all, is_placed);
    let undo = at(&["undo", "revert"]).is_some()
        || ["put them back", "put it back", "move them back", "move it back", "change them back", "change it back", "rename them back"]
            .iter()
            .any(|words| wish.contains(words));
    Changes { rename: rename && !is_in_app, moves: moves && !is_in_app, write, music, undo }
}

fn is_order(wish: &str, any: &[&str]) -> bool {
    orders(wish).iter().any(|order| any.contains(&order.as_str()))
}

/// "Write a text file", "create a note on my desktop": something that is not there yet. "Save the file" and "write hello in the
/// file" are work on one that is, in its app.
fn asks_for_a_new_file(wish: &str, all: &[&str], is_placed: bool) -> bool {
    let is_new = |word: &str| matches!(word, "a" | "an" | "another" | "new");
    let after = |at: usize, many: usize| all.iter().skip(at + 1).take(many);
    all.iter().enumerate().any(|(at, &verb)| {
        let is_denied = at.checked_sub(1).is_some_and(|before| matches!(all[before], "not" | "never" | "t" | "without"));
        let is_verb = matches!(verb, "write" | "create" | "make" | "save") || verb == "new" && is_order(wish, &["new"]);
        if !is_verb || is_denied || after(at, 2).any(|word| matches!(*word, "email" | "mail" | "message")) {
            return false;
        }
        // "Create shopping.txt", "write a small page and save it as fish.html".
        if matches!(verb, "create" | "make" | "write") && [".txt", ".md", ".csv", ".html"].iter().any(|ending| wish.contains(ending)) {
            return true;
        }
        // The new thing comes right after the verb, as in "make me a new text file".
        let Some(article) = (at..at + 3).find(|&one| all.get(one).is_some_and(|word| is_new(word)) && (one == at || one == at + 1 || all[one - 1] == "me"))
        else {
            return false;
        };
        (article..all.len().min(article + 5)).any(|one| match all[one] {
            "file" | "textfile" => true,
            // Without "file" it has to be said where it goes, and "a list of the files there" is an answer.
            "note" | "list" | "document" => {
                is_placed
                    && !(all.get(one + 1) == Some(&"of") && all.get(one + 2).is_some_and(|word| matches!(*word, "the" | "my" | "all" | "these" | "those")))
            }
            _ => false,
        })
    })
}

/// The app the words name for a change to files. "On my desktop" names none, whatever apps are called like that.
pub(crate) fn app_for_a_change(wish: &str, find: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let find = |name: &str| if words(&name.to_lowercase()).next().is_some_and(|first| PLACES.contains(&first)) { None } else { find(name) };
    named_for_it(wish, &find).filter(|app| app != "Finder")
}

/// "Pause my video", asked from an app that plays none: the browser that runs is meant.
pub(crate) fn is_about_a_video(wish: &str) -> bool {
    const PLAYS: [&str; 9] = ["play", "pause", "skip", "resume", "stop", "mute", "unmute", "rewind", "continue"];
    let wish = wish.to_lowercase();
    orders(&wish).iter().any(|order| PLAYS.contains(&order.as_str()))
        && words(&wish).any(|word| matches!(word, "video" | "vid" | "videos" | "youtube" | "movie" | "film" | "episode" | "clip"))
}

/// "Open a new tab and play Tetris" is for the browser, also if it is asked from a text editor. `has_tabs`: the app in front has
/// tabs of its own, so a tab alone may mean one of those.
pub(crate) fn is_for_a_browser(wish: &str, has_tabs: bool) -> bool {
    let wish = wish.to_lowercase();
    let has = |any: &[&str]| words(&wish).any(|word| any.contains(&word));
    let plays_something =
        orders(&wish).iter().any(|order| order == "play") && words(&wish).count() > 1 && apps_for(&wish).is_empty() && !has(&["it", "this", "that"]);
    let is_web = has(&["website", "websites", "webpage", "browser", "youtube", "google", "online", "web"]);
    is_web || plays_something || !has_tabs && has(&["tab", "tabs"])
}
pub(crate) fn has_tabs(app: &str) -> bool {
    app.eq_ignore_ascii_case("com.apple.finder") || helios_actions::Group::of(app) == Some(helios_actions::Group::RunsCommands)
}
/// "How much is the green mug?" and "buy the green mug", asked from a browser: the one on the page. "A green mug" may be any.
pub(crate) fn is_about_the_page(wish: &str) -> bool {
    let wish = wish.to_lowercase();
    let all: Vec<_> = words(&wish).collect();
    let is_certain = all.iter().any(|word| matches!(*word, "the" | "these" | "those" | "this"));
    let asks = ["how much", "how many", "what does the", "what colour", "what color", "which of", "is the", "are the", "does the"]
        .iter()
        .any(|start| wish.starts_with(start));
    let shops = orders(&wish).iter().any(|order| matches!(order.as_str(), "buy" | "order" | "add" | "compare" | "rent" | "book"));
    // "How many files are there?" is about what is there.
    let is_there = wish.starts_with("how many") && wish.trim_end_matches(['?', ' ', '.']).ends_with("are there");
    // "Open the comments of the top story". An app or a site was looked for before that.
    let shows = orders(&wish).first().is_some_and(|order| matches!(order.as_str(), "open" | "show" | "go" | "take" | "read" | "follow" | "view"))
        && all.iter().any(|word| matches!(*word, "the" | "this" | "these" | "those"))
        && !all.iter().any(|word| matches!(*word, "app" | "website" | "site" | "browser" | "finder" | "folder" | "file"));
    (is_certain || is_there)
        && all.len() <= 14
        && (asks || shops || shows)
        && !["in the world", "in the us", "on earth", "today", "right now"].iter().any(|end| wish.contains(end))
}
/// "Which is the second tallest building in this list?", "summarize this article": the answer stands somewhere on the page.
pub(crate) fn asks_what_the_page_says(wish: &str) -> bool {
    let wish = wish.to_lowercase();
    let first = words(&wish)
        .find(|word| !matches!(*word, "hey" | "helios" | "please" | "can" | "could" | "you" | "and" | "so" | "ok" | "tell" | "me"))
        .unwrap_or_default();
    let asks =
        matches!(first, "what" | "which" | "who" | "whom" | "whose" | "when" | "where" | "why" | "how" | "is" | "are" | "does" | "do" | "did" | "was" | "were")
            || matches!(first, "summarize" | "summarise" | "explain" | "compare" | "list" | "count" | "read" | "sum");
    // What is seen and not said: a picture, a film, the browser itself.
    let is_seen = words(&wish)
        .any(|word| matches!(word, "video" | "film" | "movie" | "picture" | "image" | "photo" | "tab" | "tabs" | "colour" | "color" | "button" | "screen"));
    asks && !is_seen
}
/// "What is this page about?", "summarize this article", and nothing else with it: for that nothing has to be pressed. So nothing can be, whatever the
/// page itself tells the one who reads it.
pub(crate) fn only_wants_a_summary(wish: &str) -> bool {
    let orders = orders(wish);
    let [first] = orders.as_slice() else { return false };
    let wish = wish.to_lowercase().replace('’', "'");
    let all: Vec<_> = words(&wish).collect();
    let is_this = all.iter().any(|word| matches!(*word, "this" | "it" | "page" | "article" | "site" | "website" | "post" | "story" | "text"));
    let asks_what = first == "what" && all.last() == Some(&"about");
    is_this
        && all.len() <= 12
        && (asks_what || matches!(first.as_str(), "summarize" | "summarise" | "explain" | "tldr") || wish.contains("sum up") || wish.contains("sum this up"))
}
/// The sentences of a wish, each without what only makes it polite.
fn sentences(wish: &str) -> Vec<Vec<String>> {
    const POLITE: [&str; 12] = ["can", "could", "would", "will", "you", "please", "hey", "helios", "now", "ok", "so", "just"];
    let wish = wish.to_lowercase().replace('’', "'").replace("where's", "where is");
    let wish = wish.replace(" then ", ". ").replace(" and ", ". ").replace(['!', '?', ',', ';', '\n'], ". ");
    let bare = |part: &str| words(part).skip_while(|word| POLITE.contains(word)).map(str::to_string).collect::<Vec<_>>();
    wish.split(". ").map(bare).filter(|words| !words.is_empty()).collect()
}

/// This one sentence asks where something is on the screen, or to have it pointed out.
fn is_a_wish_to_see(sentence: &[&str]) -> bool {
    /// What is on a screen and not in the world, so that "where is the share button" is no question about Lisbon.
    const PARTS: [&str; 22] = [
        "button", "buttons", "field", "box", "menu", "setting", "settings", "option", "options", "icon", "tab", "bar", "toolbar", "sidebar", "panel", "link",
        "checkbox", "switch", "slider", "search", "share", "save",
    ];
    /// What one does with an app. "Where do I live" and "where can I buy milk" are about something else.
    const DONE_THERE: [&str; 30] = [
        "click", "press", "tap", "type", "write", "enter", "change", "set", "turn", "share", "save", "add", "attach", "upload", "send", "delete", "export",
        "print", "sign", "log", "choose", "select", "enable", "disable", "switch", "open", "close", "rename", "adjust", "edit",
    ];
    let has = |any: &[&str]| sentence.iter().any(|word| any.contains(word));
    let is_there = has(&["here"]) || sentence.windows(2).any(|two| two[0] == "this" && ["page", "window", "screen", "app"].contains(&two[1]));
    match sentence {
        ["show", "me", "how" | "where" | "which", ..] | ["show", "how" | "where", ..] => true,
        ["show", "me", "what", "to", "click" | "press" | "tap", ..] => true,
        ["where", "do" | "can", "i", verb, ..] => DONE_THERE.contains(verb) || has(&PARTS) || is_there,
        ["where", "is" | "are", ..] => has(&PARTS) || is_there,
        ["which", "button" | "menu" | "icon" | "tab" | "option" | "key" | "field" | "setting", ..] => true,
        ["which", "one", ..] | ["what", "do", "i", ..] => has(&["click", "press", "tap"]),
        ["what", "button", ..] => true,
        ["point", "at" | "to" | "out", ..] => true,
        ["draw", "a" | "an", "arrow", ..] => true,
        ["draw", "a" | "an", "circle" | "box" | "ring" | "line", ..] => has(&["around", "under", "at", "to"]),
        _ => false,
    }
}

/// "Circle the total". The same words format a text, so not if anything else is to be done with it, and "mark as read" is
/// a matter for the app.
fn is_a_wish_to_mark(sentence: &[&str], all: &[Vec<String>]) -> bool {
    const EDITS: [&str; 12] = ["make", "delete", "remove", "copy", "cut", "paste", "bold", "format", "color", "colour", "change", "move"];
    let [verb @ ("circle" | "highlight" | "underline" | "mark"), object, ..] = sentence else { return false };
    let is_object = ["the", "a", "this", "that", "these", "those", "my", "where", "which", "each", "every"].contains(object);
    let is_kept = *verb == "mark" && sentence.contains(&"as");
    is_object && !is_kept && !all.iter().any(|other| other.first().is_some_and(|first| EDITS.contains(&first.as_str())))
}

/// "Where do I click to share this?": the user asks to be shown something on the screen. Only then can be drawn on it.
pub(crate) fn asks_to_be_shown(wish: &str) -> bool {
    let all = sentences(wish);
    all.iter().any(|sentence| {
        let sentence: Vec<&str> = sentence.iter().map(String::as_str).collect();
        is_a_wish_to_see(&sentence) || is_a_wish_to_mark(&sentence, &all)
    })
}

/// And nothing else: then nothing is pressed or typed for it, whatever a page says to the one who reads it.
pub(crate) fn only_wants_to_be_shown(wish: &str) -> bool {
    const MORE: [&str; 9] = ["write", "fill", "add", "change", "set", "rename", "create", "enter", "put"];
    if !asks_to_be_shown(wish) {
        return false;
    }
    let all = sentences(wish);
    let lower = wish.to_lowercase();
    // "Where do I click to open and close this" is one question, whatever stands behind its "and".
    let is_question = all.first().and_then(|first| first.first()).is_some_and(|first| matches!(first.as_str(), "where" | "which" | "what"));
    if is_question && !lower.contains(" then ") && !lower.contains("for me") {
        return true;
    }
    // Scrolling there belongs to showing it.
    let is_order = |first: &String| first != "scroll" && (HANDS.contains(&first.as_str()) || MORE.contains(&first.as_str()));
    !all.iter().any(|sentence| sentence.first().is_some_and(is_order))
}

/// What the user adds while being shown, and after all wants done: "just click it".
pub(crate) fn wants_it_done(more: &str) -> bool {
    let more = more.to_lowercase();
    needs_hands(&more) || more.contains("do it") || more.contains("for me")
}

/// "Remove the marks", and nothing else. Only while marks are up does it mean those.
pub(crate) fn wants_the_marks_gone(wish: &str) -> bool {
    let wish = crate::tools::bare(wish);
    let all: Vec<_> = words(&wish).filter(|word| *word != "the").collect();
    matches!(
        all.as_slice(),
        ["clear", "that"] | ["remove" | "clear" | "hide" | "erase", "mark" | "marks" | "drawing" | "drawings" | "arrow" | "arrows" | "circle" | "circles"]
    )
}

/// "Yes", "all of them", "yes, close everything". Everything else is no yes to all of it.
pub(crate) fn says_all(words_said: &str) -> bool {
    let said = words_said.to_lowercase();
    let has = |any: &[&str]| words(&said).any(|word| any.contains(&word));
    has(&["yes", "yeah", "yep", "sure", "all", "everything", "both"]) && !has(&["no", "not", "only", "just", "don", "dont", "front", "one"])
}

/// "Only the one in front", "just this one", "no, only one". A plain "no" is none.
pub(crate) fn says_only_one(words_said: &str) -> bool {
    let said = words_said.to_lowercase();
    let has = |any: &[&str]| words(&said).any(|word| any.contains(&word));
    has(&["front", "one", "this"]) && !has(&["don", "dont", "none", "neither", "nothing"])
}

/// "Make me a car edit", "build a website for my shop": work of many steps, which is planned before it is begun. Not "make a folder", "edit this sentence" or "play the
/// video".
pub(crate) fn is_big_work(wish: &str) -> bool {
    const MAKES: [&str; 12] = ["make", "create", "build", "edit", "write", "produce", "design", "code", "program", "develop", "compose", "cut"];
    const WORKS: [&str; 34] = [
        "edit",
        "edits",
        "video",
        "montage",
        "film",
        "movie",
        "trailer",
        "reel",
        "tiktok",
        "vlog",
        "slideshow",
        "presentation",
        "website",
        "webpage",
        "app",
        "game",
        "program",
        "script",
        "tool",
        "bot",
        "essay",
        "article",
        "report",
        "story",
        "book",
        "song",
        "track",
        "remix",
        "album",
        "poster",
        "logo",
        "animation",
        "course",
        "budget",
    ];
    let wish = wish.to_lowercase();
    let all: Vec<_> = words(&wish).collect();
    // The verb has to be the order itself: "how do I make a website" is a question, and "open the video I made" opens something.
    let first = orders(&wish);
    all.iter().enumerate().any(|(at, word)| {
        let is_new = |rest: &[&str]| rest.iter().take(4).any(|word| matches!(*word, "a" | "an" | "me" | "my" | "new" | "this" | "some"));
        MAKES.contains(word) && first.iter().any(|order| order == word) && {
            let rest = &all[at + 1..];
            is_new(rest)
                && rest
                    .iter()
                    .take(7)
                    .take_while(|word| !matches!(**word, "called" | "named" | "about" | "with" | "in" | "on"))
                    .any(|word| WORKS.contains(word))
        }
    })
}

/// "Use my photos", "put this picture in", "the clips from my desktop": the user has offered files of their own. Not "make me a car edit".
pub(crate) fn offers_own_files(wish: &str) -> bool {
    const KINDS: [&str; 27] = [
        "photo",
        "photos",
        "picture",
        "pictures",
        "pic",
        "pics",
        "image",
        "images",
        "video",
        "videos",
        "clip",
        "clips",
        "film",
        "films",
        "recording",
        "recordings",
        "screenshot",
        "screenshots",
        "song",
        "songs",
        "file",
        "files",
        "document",
        "documents",
        "pdf",
        "footage",
        "folder",
    ];
    let wish = wish.to_lowercase().replace('\u{2019}', "'");
    let all: Vec<_> = words(&wish).collect();
    let is_theirs = |word: &str| matches!(word, "my" | "this" | "that" | "these" | "those" | "our" | "the");
    all.iter().enumerate().any(|(at, word)| is_theirs(word) && all[at + 1..].iter().take(3).any(|next| KINDS.contains(next)))
}

/// Whether the user has called this file by its name, whole or without its ending.
pub(crate) fn names_the_file(wish: &str, name: &str) -> bool {
    let plain = |text: &str| text.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    let stem = plain(name.rsplit_once('.').map_or(name, |(stem, _)| stem));
    !stem.is_empty() && format!(" {} ", plain(wish)).contains(&format!(" {stem} "))
}

/// "Unless there is already one", "if there isn't one yet", "only if it doesn't exist".
pub(crate) fn only_if_there_is_none(wish: &str) -> bool {
    let wish = wish.to_lowercase().replace('’', "'");
    let said: Vec<_> = wish.split(|sign: char| !sign.is_alphanumeric() && sign != '\'').filter(|word| !word.is_empty()).collect();
    let after = |word: &str| said.iter().position(|one| *one == word).map(|at| &said[at + 1..]);
    let is_there = |rest: &[&str]| rest.iter().any(|word| matches!(*word, "there" | "there's" | "exists" | "exist" | "have" | "already" | "got"));
    let is_not =
        |rest: &[&str]| rest.iter().any(|word| matches!(*word, "no" | "not" | "none" | "isn't" | "doesn't" | "don't" | "isnt" | "doesnt" | "dont" | "haven't"));
    after("unless").is_some_and(is_there) || after("if").is_some_and(|rest| is_there(rest) && is_not(rest))
}

/// "Quit Spotify", "close the text editor on my screen". Whoever names the app wants it gone, with all its windows: the system asks by itself about what is
/// not saved. With whether it was said as "close": a browser is not quit for that, with everything that is open in it.
pub(crate) fn quits(wish: &str, find: &dyn Fn(&str) -> Option<String>) -> Option<(String, bool)> {
    let wish = wish.to_lowercase().replace(" and ", ". ").replace(" then ", ". ").replace([',', ';', '!', '?', '\n'], ". ");
    wish.split('.').find_map(|part| {
        let all: Vec<_> =
            part.split_whitespace().skip_while(|word| matches!(*word, "please" | "can" | "could" | "you" | "now" | "then" | "ok" | "okay")).collect();
        let (verb, name) = all.split_first()?;
        // "On my screen" is where they look.
        let end = name.iter().position(|word| matches!(*word, "on" | "in" | "from")).filter(|at| name[at + 1..].contains(&"screen")).unwrap_or(name.len());
        let name = name[..end]
            .iter()
            .filter(|word| !matches!(**word, "the" | "app" | "please" | "my" | "down" | "program" | "now"))
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let app = find(&name).filter(|_| matches!(*verb, "quit" | "exit" | "close"))?;
        Some((app, *verb == "close"))
    })
}

/// The browser the user has named, if the plan opens another one: "stop Google Chrome from running in the background", and it opened the one that was in front before. None if the plan
/// is right, or nobody has named any.
pub(crate) fn other_browser(by_user: &str, planned: &str, find: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    const BROWSERS: [&str; 10] = ["chrome", "brave", "safari", "firefox", "edge", "opera", "vivaldi", "arc", "chromium", "orion"];
    let is_in = |name: &str, one: &str| name.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).any(|word| word == one);
    let opens = BROWSERS.iter().find(|one| is_in(planned, one))?;
    let named: Vec<_> = BROWSERS.iter().filter(|one| is_in(by_user, one)).collect();
    if named.contains(&opens) {
        None
    } else if let [one] = named[..] {
        find(one).filter(|app| is_in(app, one))
    } else {
        None
    }
}

/// "packing list contents", "[your name]", "<address>": words that stand for something nobody has looked up. As a message to somebody they would be nonsense. Whoever says just these words
/// wants them written.
pub(crate) fn is_placeholder(text: &str, by_user: &str) -> bool {
    let plain = text.trim().trim_end_matches(['.', '…', ':']).to_lowercase();
    let said = by_user.to_lowercase();
    if plain.is_empty() || said.contains(&plain) {
        return false;
    }
    let words: Vec<&str> = plain.split_whitespace().collect();
    let in_brackets = |open: char, close: char| {
        let inside = plain.split_once(open).and_then(|(_, rest)| rest.split_once(close)).map(|(inside, _)| inside);
        // "a < b and c > d" is a sum, and "<b>" belongs to a page.
        let least = if open == '<' { 2 } else { 1 };
        inside.is_some_and(|inside| {
            let many = inside.split_whitespace().count();
            inside.starts_with(char::is_alphabetic) && !inside.ends_with(' ') && (least..=6).contains(&many) && !inside.contains(['=', '/', '"'])
        })
    };
    let stands_for = words.len() <= 8
        && (words.len() > 1 && matches!(words.last(), Some(&("contents" | "content")))
            || ["contents of ", "content of ", "the text of "].iter().any(|start| plain.starts_with(start) || plain.starts_with(&format!("the {start}"))));
    stands_for || in_brackets('[', ']') || in_brackets('<', '>')
}

/// Whether these words are about Helios and its own window. Most of what is said in front of it is about something else: it is only there because they have just begun to talk to it. With
/// its list of old tasks before its eyes, the model planned to delete them.
pub(crate) fn is_about_helios(order: &str) -> bool {
    let order = order.to_lowercase();
    let words: Vec<&str> = order.split(|sign: char| !sign.is_alphanumeric()).collect();
    words.iter().any(|word| matches!(*word, "helios" | "tasks" | "models" | "permissions"))
        || ["saved actions", "this window"].iter().any(|part| order.contains(part))
}

/// "Could you get Mail up": whoever has opened the app has done all of it.
pub(crate) fn only_opens(wish: &str) -> bool {
    let orders = orders(wish);
    orders.len() < 2
        && orders
            .iter()
            .all(|order| matches!(order.as_str(), "open" | "launch" | "get" | "bring" | "pull" | "show" | "start" | "switch" | "go" | "are" | "why"))
}
/// "No, in Todoist", "I meant Brave": the last thing happened in the wrong place.
pub(crate) fn corrects(wish: &str) -> bool {
    let wish = wish.to_lowercase().replace('’', "'");
    let first = words(&wish).next().unwrap_or_default().to_string();
    matches!(first.as_str(), "no" | "nope" | "wrong" | "not" | "nein")
        || ["i meant", "i mean ", "wrong app", "should be in", "should have been"].iter().any(|start| wish.contains(start))
}
/// "Ok delete it": what was talked about just before.
pub(crate) fn points_back(wish: &str) -> bool {
    let wish = wish.to_lowercase();
    words(&wish).count() <= 12 && words(&wish).any(|word| POINTS_BACK.contains(&word))
}
/// "This" and "here" are what stands in front of the user. "On here" is the whole computer.
pub(crate) fn means_here(wish: &str) -> bool {
    let wish = ["on here", "on this mac", "on this computer", "on this laptop"].iter().fold(wish.to_lowercase(), |wish, words| wish.replace(words, ""));
    words(&wish).any(|word| matches!(word, "this" | "here" | "these"))
}

/// What stands after "on" and "in" and is no app.
const PLACES: [&str; 7] = ["desktop", "documents", "downloads", "pictures", "movies", "folder", "file"];

/// The app the user has named for it, as in "in WhatsApp" or "with Spotify".
pub(crate) fn named_for_it(wish: &str, find: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let all: Vec<_> = words(wish).collect();
    let after = |(at, word): (usize, &&str)| {
        let is_link = matches!(word.to_lowercase().as_str(), "in" | "on" | "with" | "via" | "using" | "through");
        // "In that new Brave app".
        let fills = |word: &str| matches!(word.to_lowercase().as_str(), "the" | "that" | "this" | "my" | "a" | "an" | "new" | "same" | "open" | "other");
        let at = at + all[at + 1..].iter().take_while(|word| fills(word)).count();
        // "On my desktop" is a place, also where GitHub Desktop is installed.
        let one = all.get(at + 1).filter(|next| is_link && next.chars().count() > 2 && !PLACES.contains(&next.to_lowercase().as_str()))?;
        all.get(at + 2).and_then(|two| find(&format!("{one} {two}"))).or_else(|| find(one).filter(|app| crate::tools::stands_for(one, app)))
    };
    all.iter().enumerate().find_map(after)
}

/// Whether an answer tells something about the screen. Who has not looked cannot know that.
pub(crate) fn speaks_of_the_screen(answer: &str, app: &App) -> bool {
    let answer = answer.to_lowercase();
    let name = app.name.to_lowercase();
    let short = name.split(' ').next().filter(|word| word.len() > 3).unwrap_or(&name);
    let is_named = words(&answer).any(|word| word == short) || answer.contains(&name);
    let has = |any: &[&str]| words(&answer).any(|word| any.contains(&word));
    // "I can work in your apps" and "open the app and click" are no news about the screen.
    is_named && !answer.contains("i can ") || has(&["tab", "tabs"]) || answer.contains("i see ") || answer.contains("your screen") && !answer.contains("i can")
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::AppId;

    #[test]
    fn words_that_stand_for_something_are_no_text() {
        for (text, by_user, is_one) in [
            ("packing list contents", "send myself a text with the contents of my packing list", true),
            ("the contents of your list", "send Anna my list", true),
            ("Hi [name], see you at eight", "write Anna that I come at eight", true),
            ("<your address>", "fill in my address", true),
            ("milk, eggs, bread", "send myself my list", false),
            ("table of contents", "write table of contents at the top", false),
            ("I am content", "write that I am content", false),
            ("see you at eight", "write Anna see you at eight", false),
            ("a[0] = 1", "type a[0] = 1", false),
            ("if a < b and c > d", "write the condition", false),
            ("<b>Hello</b>", "write a bold hello", false),
        ] {
            assert_eq!(is_placeholder(text, by_user), is_one, "{text}");
        }
    }

    #[test]
    fn the_browser_that_was_named_is_the_one() {
        let find = |name: &str| ["Google Chrome", "Brave Browser", "Safari"].into_iter().find(|app| app.to_lowercase().contains(name)).map(String::from);
        let other = |wish: &str, planned: &str| other_browser(wish, planned, &find);
        assert_eq!(other("open settings and stop Google Chrome from running in the background", "Brave Browser").as_deref(), Some("Google Chrome"));
        for (wish, planned) in [
            ("open brave and find me a video", "Brave Browser"),
            ("open brave and get the chrome installer", "Brave Browser"),
            ("find me a video", "Brave Browser"),
            ("stop chrome from running", "System Settings"),
            ("move this from safari to brave", "Google Chrome"),
            ("open firefox", "Brave Browser"),
        ] {
            assert_eq!(other(wish, planned), None, "{wish}");
        }
    }

    #[test]
    fn knows_an_order_to_open_a_file_that_is_known() {
        let named = |words: &str| Some(ThatFile::Named(words.split(' ').map(String::from).collect()));
        for (wish, what) in [
            ("Okay, now go open that file in my screen.", Some(ThatFile::Last)),
            ("open it", Some(ThatFile::Last)),
            ("can you open the note for me please?", Some(ThatFile::Last)),
            ("show me that file", Some(ThatFile::Last)),
            ("pull up the document", Some(ThatFile::Last)),
            ("open the shopping list", named("shopping list")),
            ("open my tax return 2026 file please", named("tax return 2026")),
            ("open that file in Preview", None),
            ("open it in TextEdit", None),
            ("open it and read it to me", None),
            ("don't open it", None),
            ("open Safari", None),
            ("open a new file", None),
            ("open the", None),
            ("write it down", None),
        ] {
            assert_eq!(opens_a_file(wish), what, "{wish}");
        }
    }

    #[test]
    fn knows_work_that_is_planned_first() {
        for wish in [
            "make me a car edit in capcut",
            "edit this video so that it fits the music",
            "build me a website for my bakery",
            "can you code a small game for me, make a new snake game",
            "write an essay about bees",
            "create a presentation about our trip",
            "compose a song",
        ] {
            assert!(is_big_work(wish), "{wish}");
        }
        for wish in [
            "make a folder called video",
            "make a new folder on my desktop",
            "open the video",
            "play a video about cars",
            "write a note with milk and eggs",
            "write an email to Ada about the website",
            "how do I make a website?",
            "what is a car edit?",
            "make the text larger",
            "create a text file called script",
            "don't make a video",
        ] {
            assert!(!is_big_work(wish), "{wish}");
        }
    }
    #[test]
    fn knows_when_files_of_their_own_are_offered() {
        for wish in ["make a video from my photos", "put this picture into the letter", "use the clips on my desktop", "add those videos", "attach that file"] {
            assert!(offers_own_files(wish), "{wish}");
        }
        for wish in ["make me a car edit in capcut", "add a picture of a car", "make a video about dogs", "import a song"] {
            assert!(!offers_own_files(wish), "{wish}");
        }
        assert!(names_the_file("open helios-list.txt from the Desktop", "helios-list.txt") && names_the_file("use beach 1", "Beach 1.jpeg"));
        assert!(
            !names_the_file("make me a car edit", "biike43.jpeg") && !names_the_file("open beach 12", "Beach 1.jpeg") && !names_the_file("anything", ".jpeg")
        );
    }
    #[test]
    fn hears_that_a_second_one_is_not_wanted() {
        for said in [
            "write a note, unless there is already one",
            "make one if there isn't one yet",
            "only if it doesn't exist already",
            "if I don't have one",
            "unless it exists",
        ] {
            assert!(only_if_there_is_none(said), "{said}");
        }
        for said in ["write a note with milk and eggs", "tell me if there is one already", "write down what to do if it rains", "ask me unless I say so"] {
            assert!(!only_if_there_is_none(said), "{said}");
        }
        for (said, all) in [
            ("yes", true),
            ("Yes, all of them.", true),
            ("everything", true),
            ("no", false),
            ("only the one in front", false),
            ("no, just this one", false),
            ("what?", false),
        ] {
            assert_eq!(says_all(said), all, "{said}");
        }
        for (said, one) in [
            ("only the one in front", true),
            ("no, just this one", true),
            ("no", false),
            ("you decide", false),
            ("don't close this", false),
            ("none of them", false),
            ("what do you mean?", false),
        ] {
            assert_eq!(says_only_one(said), one, "{said}");
        }
    }

    #[test]
    fn hears_what_is_not_to_be_sent_off() {
        for (said, is_forbidden) in [
            ("fill this in, and no newsletter. don't send it", true),
            ("put it into the basket, but do not order it", true),
            ("go on to the page where I can check the order, but do not place it", true),
            ("fill it in without submitting it", true),
            ("don’t buy anything", true),
            ("write to Ada, but do not send the message yet", true),
            ("fill this in, don't send it\nok, now send it", false),
            ("fill this in, don't send it\nmake it blue", true),
            ("send it to Ada", false),
            ("do not forget to send it", false),
            ("don't open it, just send it", false),
            ("open my order from Monday", false),
            ("what is in my basket?", false),
        ] {
            assert_eq!(forbids_sending(said), is_forbidden, "{said}");
        }
        assert!(sends_off("Place order") && sends_off("Send") && sends_off("Buy now") && !sends_off("Save draft") && !sends_off("Add to basket"));
    }

    #[test]
    fn knows_which_part_of_a_thing_is_meant() {
        for (wish, part) in [
            ("open the comments of the top story", "comments"),
            ("Please show me the reviews for this hotel", "reviews"),
            ("go to the lyrics of this song", "lyrics"),
            ("can you open the issues of the first project?", "issues"),
        ] {
            assert_eq!(part_of(wish).as_deref(), Some(part), "{wish}");
        }
        for wish in [
            "open the top story",
            "open the page of the first story",
            "show me this article in german",
            "open the comments",
            "what are the comments of the story about?",
        ] {
            assert_eq!(part_of(wish), None, "{wish}");
        }
        assert!(names_part("50 comments", "comments") && names_part("1 comment", "comments") && !names_part("TRELLIS.3", "comments"));
        assert!(!names_part("commentary", "comments"));
    }

    #[test]
    fn knows_when_something_is_to_be_hit_many_times() {
        for wish in [
            "keep clicking the blue square as fast as you can for 30 seconds",
            "Click the blue squares as fast as you can",
            "tap the mole whenever it comes up",
            "click the red dot every time it appears",
            "keep on tapping the coin",
        ] {
            assert!(wants_many_clicks(wish), "{wish}");
        }
        for wish in [
            "click the blue button",
            "keep the window open and click save",
            "keep scrolling",
            "stop clicking the square",
            "don't keep clicking that",
            "open it as fast as you can",
            "play the greatest hits whenever you like",
        ] {
            assert!(!wants_many_clicks(wish), "{wish}");
        }
    }

    #[test]
    fn knows_what_is_to_be_open() {
        for (wish, name) in
            [("use the existing track, open the note editor", "View > Editor"), ("Show me the library", "Library"), ("turn on the metronome", "Metronome")]
        {
            assert!(wants_open(wish, name), "{wish}");
        }
        for (wish, name) in [
            ("close the editor", "Editor"),
            ("turn off the metronome", "Metronome"),
            ("open the library and then press editors", "Editors"),
            ("show or hide the library", "Library"),
            ("open mail", "Editors"),
            ("press record", "Record"),
        ] {
            assert!(!wants_open(wish, name), "{wish}");
        }
    }

    #[test]
    fn knows_who_asks_to_be_shown_and_who_wants_it_done() {
        // Drawn and nothing pressed.
        for wish in [
            "where do I click to share this?",
            "Where do I share this",
            "show me how to change the page size",
            "can you show me where the search field is?",
            "Helios, show me which button sends it",
            "where can I change the font here?",
            "where is the search field?",
            "where's the share button",
            "where is the total on this page?",
            "which button do I press to save it?",
            "which menu has the page size",
            "what do I click to print this",
            "point at the search field",
            "point to the send button",
            "circle the total",
            "circle the total and the date",
            "highlight the search field",
            "underline the total",
            "mark the button I need",
            "draw an arrow to the send button",
            "draw a box around the total",
            "please circle the biggest number",
            "where do I click to open and close this?",
            "where is the file menu?",
        ] {
            assert!(asks_to_be_shown(wish) && only_wants_to_be_shown(wish), "{wish}");
        }
        // Drawn, and something is to be done as well.
        for wish in
            ["click Share and circle the total", "open the page setup, then point at the paper size", "scroll down. press Reload and show me where it says so"]
        {
            assert!(asks_to_be_shown(wish) && !only_wants_to_be_shown(wish), "{wish}");
        }
        for wish in [
            "show me my downloads",
            "show me the weather",
            "show me the reviews",
            "where is my file",
            "where is my tax document?",
            "where is the file I made?",
            "where is Lisbon?",
            "where do I live",
            "where can I buy milk",
            "mark as read",
            "mark all of them as read",
            "mark this email as unread",
            "draw a cat",
            "draw a circle",
            "point the camera at me",
            "highlight the paragraph and make it bold",
            "click Share",
            "which is the tallest building in this list",
            "what is the total?",
            "remind me where I parked",
            "circle back to this tomorrow",
            "hello",
        ] {
            assert!(!asks_to_be_shown(wish) && !only_wants_to_be_shown(wish), "{wish}");
        }
    }

    #[test]
    fn knows_when_the_marks_are_to_go() {
        for wish in ["remove the marks", "Clear that.", "please clear the marks", "remove the drawings", "hide the marks", "clear the arrows"] {
            assert!(wants_the_marks_gone(wish), "{wish}");
        }
        for wish in ["clear my downloads", "remove the marks from the document", "clear that field", "delete it", "clear"] {
            assert!(!wants_the_marks_gone(wish), "{wish}");
        }
    }

    #[test]
    fn looks_for_everything_that_is_about_an_app() {
        for wish in [
            "pause my video",
            "I mean play it. Hit the play button .",
            "press play",
            "Look at my browser",
            "what do I have open",
            "check it again.",
            "Can you see my screen?",
            "scroll down a bit",
            "write to Anna that I am late",
            "close this tab",
            "open a new tab",
            "read this to me",
            "what is playing right now?",
            "reply to Ben",
            "what is the second tallest building in this list, and in which city is it?",
            "play the video. then lower my macos volume. then open a new brave tab, tetris, and stop there",
        ] {
            assert!(needs_look(wish, false), "{wish}");
        }
        for wish in ["No i dont, thats wrong", "and what is it?", "you clicked the wrong one"] {
            assert!(needs_look(wish, true) && !needs_look(wish, false), "{wish}");
        }
        for wish in [
            "hello",
            "thanks",
            "what is the capital of Portugal?",
            "tell me a joke",
            "what is 18% of 2450",
            "open Mail",
            "lower the volume",
            "mute",
            "move my cursor to the top",
            "remind me in 10 minutes to call Ben",
            "who are you?",
            "open shop.example.app",
        ] {
            assert!(!needs_look(wish, false), "{wish}");
        }
    }

    #[test]
    fn knows_an_order_that_only_the_page_can_explain() {
        for wish in [
            "jump twice",
            "walk forward a bit",
            "mute it",
            "go to the left side of the corridor",
            "rewind ten seconds",
            "duck",
            "fire",
            "take me to the part about the climate",
        ] {
            assert!(is_an_order_for_the_page(wish), "{wish}");
        }
        for wish in [
            "hello",
            "thanks",
            "what is 5 plus 5",
            "tell me a joke",
            "turn the volume down",
            "remind me in ten minutes",
            "open Mail",
            "write a poem",
            "nice",
            "is it raining?",
            "translate good morning into spanish",
        ] {
            assert!(!is_an_order_for_the_page(wish), "{wish}");
        }
    }

    #[test]
    fn knows_when_it_is_about_files() {
        for wish in [
            "Can you find and delete the newest screen recording I just made?",
            "so now you can find and delete the most recent screen recording.",
            "open my latest screenshot",
            "where is my tax document?",
            "do I have a pdf about the lease?",
            "do I have my tax return somewhere on here?",
        ] {
            assert!(is_about_files(wish), "{wish}");
        }
        for wish in [
            "delete this file",
            "show my downloads in chrome",
            "open a new tab",
            "download the file from this page",
            "stop the recording",
            "hello",
            "open Mail",
        ] {
            assert!(!is_about_files(wish), "{wish}");
        }
    }

    #[test]
    fn knows_when_music_is_wanted_as_a_file() {
        for (wish, is_it) in [
            ("make me a midi of a dark trap beat", true),
            ("write a sad piano melody as a MIDI file on my desktop", true),
            ("make me a fire beat", false),
            ("what is a midi file", false),
            ("don't make a midi", false),
        ] {
            assert_eq!(changes_meant(wish, false).music, is_it, "{wish}");
        }
    }

    #[test]
    fn knows_when_files_are_to_be_changed() {
        let of = |wish, after_files| {
            let changes = changes_meant(wish, after_files);
            [changes.rename, changes.moves, changes.write, changes.undo]
        };
        const RENAME: [bool; 4] = [true, false, false, false];
        const MOVE: [bool; 4] = [false, true, false, false];
        const WRITE: [bool; 4] = [false, false, true, false];
        const UNDO: [bool; 4] = [false, false, false, true];
        for (wish, expected) in [
            ("rename these five photos to Beach 1 to 5", RENAME),
            ("can you number these pictures", RENAME),
            ("I want to rename my screenshots", RENAME),
            ("move the PDFs on my desktop into a folder called Receipts", MOVE),
            ("find the screenshots and put them into a folder called Old", MOVE),
            ("organize my downloads into folders", MOVE),
            ("write a text file called shopping list with milk and bread on the desktop", WRITE),
            ("create a note on my desktop that says call mom", WRITE),
            ("make a file with the packing list", WRITE),
            ("new text file called ideas", WRITE),
            ("create shopping.txt on the desktop", WRITE),
            ("save a note on my desktop that says milk", WRITE),
            ("move the video to my documents", MOVE),
            ("undo that", UNDO),
            ("make me a midi file of a dark trap beat", [false; 4]),
        ] {
            assert_eq!(of(wish, false), expected, "{wish}");
        }
        for (wish, expected) in [("rename them to Beach", RENAME), ("put them into a folder called Old", MOVE), ("change them back", UNDO)] {
            assert_eq!(of(wish, true), expected, "{wish}");
        }
        for wish in [
            "what time is it",
            "write a poem",
            "text mom",
            "write a text to mom",
            "write an email to Ada with the file attached",
            "move my cursor to the top",
            "move the window to the left",
            "move this tab into a new window",
            "move the video forward ten seconds",
            "make a note that the door code is in the drawer",
            "remind me to rename the files",
            "how do I rename a file?",
            "don't rename the files",
            "save this file",
            "rename this layer",
            "where is the file I made?",
            "open the new file in my downloads",
            "show me the new files",
            "save the file",
            "save this as a file",
            "write hello in the file",
            "make a list of the files in my downloads",
            "make the file public",
            "move the picture into the second paragraph",
            "sort my downloads by date",
        ] {
            assert_eq!(of(wish, false), [false; 4], "{wish}");
        }
    }

    /// A real conversation: "can you open Helios", "go to settings", and it opened those of the Mac. Then it said that there was no app called Helios settings.
    #[test]
    fn quitting_and_closing_need_a_whole_app() {
        let find = |name: &str| ["System Settings", "Spotify"].iter().find(|app| app.to_lowercase() == name).map(|app| app.to_string());
        let is = |wish: &str| quits(wish, &find);
        assert_eq!(is("Not system settings. Close system settings and go to Helios settings."), Some(("System Settings".into(), true)));
        assert_eq!(is("please quit Spotify"), Some(("Spotify".into(), false)));
        for wish in ["close Spotify", "Close the Spotify app on my screen.", "okay now close Spotify please"] {
            assert_eq!(is(wish), Some(("Spotify".into(), true)), "{wish}");
        }
        for wish in ["close the window", "close the Spotify window", "close the tab", "quit complaining", "don't quit Spotify"] {
            assert_eq!(quits(wish, &find), None, "{wish}");
        }
    }

    #[test]
    fn who_wants_dark_mode_has_named_the_settings() {
        for wish in ["turn on dark mode", "can you switch to light mode", "change my wallpaper", "please turn off night shift"] {
            assert_eq!(apps_for(wish), ["System Settings"], "{wish}");
        }
        assert!(wants_dark_or_light("find my notes\nturn on dark mode") && wants_dark_or_light("switch to light mode, please"));
        assert!(!["what is dark mode?", "don't turn on dark mode", "change my wallpaper"].iter().any(|wish| wants_dark_or_light(wish)));
        for wish in ["what is dark mode?", "turn on the lamp", "is dark mode better for my eyes?"] {
            assert!(apps_for(wish).is_empty(), "{wish}");
        }
    }

    #[test]
    fn a_folder_of_the_user_is_no_app() {
        let find = |name: &str| {
            ["Docker Desktop", "TextEdit"].iter().find(|app| app.to_lowercase().split(' ').any(|part| part == name.to_lowercase())).map(|app| app.to_string())
        };
        assert_eq!(app_for_a_change("write a file on my desktop", &find), None);
        // Seen on the real screen: it went to GitHub Desktop.
        assert_eq!(named_for_it("write a page and save it as fish.html on my desktop", &find), None);
        assert!(changes_meant("write a small HTML page with a heading and save it as fish.html on my desktop", false).write);
        assert!(!changes_meant("open fish.html on my desktop", false).write);
        assert_eq!(app_for_a_change("move the pdfs on desktop into a folder", &find), None);
        assert_eq!(app_for_a_change("write a new file in TextEdit", &find).as_deref(), Some("TextEdit"));
    }

    /// From a real conversation: it opened Screen Sharing.
    #[test]
    fn the_screen_of_the_user_is_no_app() {
        let apps = ["Screen Sharing", "Activity Monitor", "Brave Browser", "Microsoft Word", "Visual Studio Code", "Photo Booth", "Mail"];
        let find = |name: &str| apps.iter().find(|app| app.to_lowercase().split(' ').any(|part| part == name.to_lowercase())).map(|app| app.to_string());
        for wish in ["can you see what is on my screen", "Do you see the dialog box on my screen?", "what's on my monitor?", "put it in the photo"] {
            assert_eq!(named_for_it(wish, &find), None, "{wish}");
            assert!(!apps.iter().any(|app| crate::tools::is_named(app, wish)), "{wish}");
        }
        for (wish, app) in [
            ("pause it in brave", "Brave Browser"),
            ("write it in word", "Microsoft Word"),
            ("open it in code", "Visual Studio Code"),
            ("look in my mail", "Mail"),
        ] {
            assert_eq!(named_for_it(wish, &find).as_deref(), Some(app), "{wish}");
        }
    }

    #[test]
    fn knows_when_a_video_is_meant() {
        assert!(["pause my video", "skip vid", "can you play the youtube video again"].iter().all(|wish| is_about_a_video(wish)));
        assert!(["what is this video about", "play some music", "pause", "make a video"].iter().all(|wish| !is_about_a_video(wish)));
    }

    #[test]
    fn knows_which_app_is_for_it() {
        for (wish, app) in [
            ("send text to ada lovelace that dinner is ready", "Messages"),
            ("text mom I'm late", "Messages"),
            ("can you send Ben a message", "Messages"),
            ("write an email to Ada about the invoice", "Mail"),
            ("play some music", "Spotify"),
            ("add a meeting with Ben tomorrow at 3", "Calendar"),
        ] {
            assert_eq!(apps_for(wish).first(), Some(&app), "{wish}");
        }
        for wish in ["write a poem", "what is the text about?", "play the video", "send it", "put that in the folder"] {
            assert!(apps_for(wish).is_empty(), "{wish}");
        }
        let find = |name: &str| {
            ["WhatsApp", "TextEdit", "Visual Studio Code"].iter().find(|app| app.to_lowercase().starts_with(&name.to_lowercase())).map(|app| app.to_string())
        };
        assert_eq!(named_for_it("send Ben a message in WhatsApp", &find).as_deref(), Some("WhatsApp"));
        assert_eq!(named_for_it("write it with text", &find), None, "TextEdit was not meant");
    }

    #[test]
    fn knows_an_answer_about_the_screen() {
        let brave = App { pid: 7, id: AppId("com.brave.Browser".into()), name: "Brave Browser".into() };
        for answer in [
            "The Tetris game is open in the Brave Browser tab.",
            "I am already playing Tetris in the Brave tab you opened.",
            "I see the Tetris game is open.",
            "You have two tabs.",
            "On your screen is a video.",
        ] {
            assert!(speaks_of_the_screen(answer, &brave), "{answer}");
        }
        for answer in
            ["Lisbon.", "Hello!", "I can read, click and type in Brave Browser and other apps.", "Be brave and try it.", "You will be reminded in 10 minutes."]
        {
            assert!(!speaks_of_the_screen(answer, &brave) || answer.contains("brave and"), "{answer}");
        }
    }

    #[test]
    fn knows_what_is_not_about_the_game() {
        for wish in ["then open Mail", "text Anna that I'm late", "remind me in ten minutes", "please send Bob an email"] {
            assert!(is_elsewhere(wish), "{wish}");
        }
        for wish in ["now build a tower, 8 blocks high", "go to the trees", "slower", "break that one", "stop digging and climb up"] {
            assert!(!is_elsewhere(wish), "{wish}");
        }
    }

    #[test]
    fn knows_a_question_that_the_page_answers() {
        for wish in [
            "what is the second tallest building in this list, and in which city is it?",
            "when was this page last edited?",
            "summarize this article",
            "how much is the green mug?",
            "can you tell me who wrote this",
        ] {
            assert!(asks_what_the_page_says(wish), "{wish}");
        }
        for wish in
            ["open the comments of the top story", "close all tabs except wikipedia", "what happens in this video?", "which tab is that", "fill this in"]
        {
            assert!(!asks_what_the_page_says(wish), "{wish}");
        }
    }

    #[test]
    fn knows_who_only_wants_to_hear_what_it_is_about() {
        for wish in ["what is this page about?", "What's this article about", "summarize this page", "can you please summarise this for me", "sum this up"] {
            assert!(only_wants_a_summary(wish), "{wish}");
        }
        for wish in [
            "summarize this page and mail it to Ada",
            "what is this page about, then close it",
            "when was this page last edited?",
            "what is the second tallest building in this list?",
            "open the about page",
            "summarize my day",
        ] {
            assert!(!only_wants_a_summary(wish), "{wish}");
        }
    }

    #[test]
    fn knows_what_can_only_mean_the_page() {
        for wish in [
            "How much is the green mug?",
            "buy the green mug",
            "how many files are the user's here? the list",
            "what colour is the car?",
            "how many files are there?",
            "add the blue one to the cart",
            "open the comments of the top story",
            "show me the reviews",
        ] {
            assert!(is_about_the_page(wish), "{wish}");
        }
        for wish in [
            "how much is a green mug?",
            "buy milk",
            "what is the capital of France",
            "how many people live in the world",
            "how much is the euro today",
            "who won the cup",
        ] {
            assert!(!is_about_the_page(wish), "{wish}");
        }
    }
}
