//! Saved actions: what has worked once is done the next time without asking a model. A saved step says what a control is called
//! and what it is, never where it lies, so every time it is looked up on the present screen and goes the same way as an action of
//! a model, with the same rules and the same questions. Only words of a fixed list are written into the file, so that nothing
//! private can get into it: see `VOCABULARY`.
use crate::{
    NewTask, Phase,
    act::Verdict,
    screen::{Screen, Seat},
    tools::{self, Private},
};
use helios_actions::{
    Action, Combo, Role,
    text::{secrets, words},
    words as names,
};
use helios_core::{ErrorCode, Json, Result, StopToken};
use helios_platform::{App, Element, State, Tree};
use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const VERSION: i64 = 1;
const MOST_STEPS: usize = 5;
const MOST_HABITS: usize = 200;
const LARGEST_FILE: u64 = 300_000;
const MOST_WORDS: usize = 10;
/// So often in a row it may not work.
const FORGOTTEN: i64 = 2;
/// How long a control may take to come up after the step before it.
const COMES: Duration = Duration::from_millis(1000);
/// And how long what a step does may take to be seen.
const SHOWS: Duration = Duration::from_millis(1500);

/// The words apps use for their controls, and users for what they want from them. A name or a wish with any other word in it is
/// not saved: it could be the name of a person, of a file or of a page.
const VOCABULARY: &str = "about accept action actions actual add address all allow and app apps archive as audio auto autoplay back backward bar big bigger \
bold bookmark bookmarks bottom box browser bullet bullets button by camera cancel captions center chat check checkbox clear click close closed code \
collapse color colour column columns compose compress contrast control controls copy create cut dark data decrease default delete details dialog \
dictation disable dislike dismiss display do document documents done down download downloads draft edit eject emoji empty enable end enter \
exit expand extensions favorite favorites field file files fill filter filters find fit fold folder folders font for format forward forwards from full \
gallery go grid heading help hide highlight history hit home icon icons image in incognito increase indent info insert inspector italic items jump \
justify keyboard language larger last layout left less light like line lines link links list lock loop louder mail make mark maximize media menu message \
messages microphone minimize miniplayer mode more move movie music mute name navigation new next none normal note notes number numbered of off ok on \
only open options outline page pages pane panel paragraph password paste pause picture pin play playback player playlist plus preferences press \
preview previous print private profile quality queue quick quieter read reader recent redo refresh reload remove rename reopen repeat replay reply \
reset restore resume reveal rewind right room row rows save saved screen screens scroll search second seconds section select selection send sent settings share \
shortcut shortcuts show shuffle side sidebar site size skip small smaller song sort sound source space speed spelling split start status stop style \
submit subscribe subscribed subtitle subtitles switch tab table tabs text theater theatre theme this to today toggle tool toolbar tools top track \
translate trash turn type underline undo unfold unlike unmute unpin unsubscribe up update use video view views volume web wide width window windows with \
word words wrap write zoom";
/// The wish asks for a state. Doing the same again could undo it, so there has to be a control that shows which state it is.
const STATES: &str = "pause|play|resume|stop|mute|unmute|off|enable|disable|toggle|show|hide|turn|check|uncheck|bold|italic|underline|like|unlike|dislike|\
                      subscribe|unsubscribe|full|pin|unpin|lock|shuffle|repeat|loop|autoplay|captions|subtitles";
/// Words that mean something only together with what was said before.
const LEANS: &str = "it|that|again|them|these|those|same|one|yes|no|instead|too|also|else|other|here|there|then|he|she|they|him|her";
/// Keys that do the same however often they are pressed, or make something new. None of them switches something on and off.
const KEYS: &str = "cmd+t cmd+n cmd+shift+t cmd+shift+n cmd+l cmd+r cmd+f cmd+w cmd+left cmd+right ctrl+tab ctrl+shift+tab cmd+0 cmd+equal cmd+minus cmd+a \
                    cmd+c cmd+s cmd+1 cmd+2 cmd+3 cmd+4 cmd+5 cmd+6 cmd+7 cmd+8 cmd+9";
/// These must change the title or the tabs of the window, or they have not worked.
const MAKES_TABS: &str = "cmd+t cmd+n cmd+shift+t cmd+shift+n cmd+w";
const ROLES: [Role; 24] = [
    Role::Button,
    Role::Link,
    Role::Field,
    Role::TextArea,
    Role::SecureField,
    Role::Checkbox,
    Role::Radio,
    Role::Popup,
    Role::MenuItem,
    Role::Tab,
    Role::Row,
    Role::Cell,
    Role::Slider,
    Role::Stepper,
    Role::Disclosure,
    Role::Image,
    Role::Text,
    Role::Heading,
    Role::List,
    Role::Table,
    Role::Area,
    Role::Group,
    Role::SeenText,
    Role::Other,
];

fn role_word(role: Role) -> String {
    format!("{role:?}").to_lowercase()
}
/// Controls whose name says what they do. Rows, links and tabs are named after what is in them.
fn is_command(role: Role) -> bool {
    matches!(role, Role::Button | Role::Checkbox | Role::Radio | Role::Popup | Role::MenuItem | Role::Disclosure | Role::Field)
}
fn is_known(word: &str, app: &str) -> bool {
    VOCABULARY.split_whitespace().any(|known| known == word) || words(app).any(|own| own == word)
}
fn listed(word: &str, list: &str) -> bool {
    list.split('|').any(|one| one == word)
}

/// A name of a control as it may be saved, or None.
pub(crate) fn plain_label(label: &str, app: &str) -> Option<String> {
    let label = names::without_key(label).trim();
    let is_shown_as_written = names::visible(label) == label && !names::is_disguised(label);
    let is_text = label.chars().count() <= 40 && !label.chars().any(|sign| sign.is_numeric() || sign == '@' || sign.is_control());
    let all: Vec<_> = words(label).collect();
    (is_shown_as_written && is_text && (1..=5).contains(&all.len()) && all.iter().all(|word| is_known(word, app))).then(|| label.to_string())
}

/// An identifier that is made of the same words, or short pieces of them. Any other one is left out.
fn plain_identifier(identifier: &str, app: &str) -> String {
    let mut apart = String::new();
    for sign in identifier.chars() {
        if sign.is_uppercase() {
            apart.push(' ');
        }
        apart.push(if sign.is_alphabetic() { sign } else { ' ' });
    }
    let is_plain = identifier.len() <= 60
        && identifier.chars().all(|sign| sign.is_ascii_alphabetic() || matches!(sign, '-' | '_' | '.' | ' '))
        && words(&apart).all(|word| word.len() <= 3 || is_known(&word, app));
    if is_plain { identifier.into() } else { String::new() }
}

/// The kinds of what is around a control, without any of their names.
fn kinds(around: &str) -> String {
    let is_kind = |word: &&str| *word == "window" || ROLES.iter().any(|role| role_word(*role) == *word);
    around.split('/').filter_map(|part| part.split(' ').next()).filter(is_kind).collect::<Vec<_>>().join("/")
}

/// "youtube.com" of "https://www.youtube.com/watch?v=x". Empty if it is not an ordinary page.
fn host(page: &str) -> String {
    let rest = page.strip_prefix("https://").or_else(|| page.strip_prefix("http://")).unwrap_or_default();
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let is_plain = !host.is_empty() && !host.contains(['@', ':']);
    if is_plain { host.strip_prefix("www.").unwrap_or(host).to_lowercase() } else { String::new() }
}

/// One word of a wish, in small letters and as it was written.
#[derive(Debug, Clone)]
struct Word {
    small: String,
    written: String,
    /// "the", "my" and the like.
    is_empty: bool,
    /// Where it begins in the request.
    at: usize,
}

/// The words of a wish without politeness. None if it cannot be saved or found again.
fn said(request: &str) -> Option<Vec<Word>> {
    let request = request.trim();
    let long_number = request.split(|sign: char| !sign.is_ascii_digit()).any(|number| number.len() >= 4);
    if request.contains(['@', '\n', '\\']) || request.contains("://") || long_number || !secrets(request).is_empty() {
        return None;
    }
    let mut all: Vec<&str> = request.split_whitespace().collect();
    // Two sentences are two wishes, but "Hey Helios." is a greeting.
    let ends = |word: &&str| word.ends_with(['.', '!', '?', ';']) && !word.to_lowercase().starts_with("helios");
    if all.iter().rev().skip(1).any(ends) {
        return None;
    }
    all.retain(|word| word.chars().any(char::is_alphanumeric));
    let word = |written: &&str| {
        let at = written.as_ptr() as usize - request.as_ptr() as usize;
        let written = written.trim_matches(|sign: char| !sign.is_alphanumeric());
        let small = written.to_lowercase().replace('’', "'");
        let is_empty = matches!(small.as_str(), "the" | "a" | "an" | "my" | "this" | "please" | "just");
        Word { small, written: written.into(), is_empty, at }
    };
    let mut all: Vec<Word> = all.iter().map(word).collect();
    const BEFORE: [&[&str]; 10] =
        [&["hey"], &["helios"], &["ok"], &["okay"], &["please"], &["now"], &["can", "you"], &["could", "you"], &["would", "you"], &["will", "you"]];
    const AFTER: [&[&str]; 5] = [&["please"], &["for", "me"], &["thanks"], &["thank", "you"], &["now"]];
    let is = |words: &[Word], phrase: &[&str]| words.len() == phrase.len() && words.iter().zip(phrase).all(|(word, one)| word.small == *one);
    while let Some(phrase) = BEFORE.iter().find(|phrase| all.get(..phrase.len()).is_some_and(|start| is(start, phrase))) {
        all.drain(..phrase.len());
    }
    while let Some(phrase) = AFTER.iter().find(|phrase| all.len().checked_sub(phrase.len()).is_some_and(|from| is(&all[from..], phrase))) {
        all.truncate(all.len() - phrase.len());
    }
    (!all.is_empty()).then_some(all)
}

/// Different ways to say the same: "turn the captions on" is "turn on captions". Only what never means anything else.
fn alike(wish: &str) -> String {
    let wish = wish.replace("fullscreen", "full screen").replace("full-screen", "full screen");
    let mut words: Vec<&str> = wish
        .split_whitespace()
        .map(|word| match word {
            "vid" => "video",
            "subtitles" => "captions",
            "unpause" => "resume",
            "colour" => "color",
            "favourite" => "favorite",
            "favourites" => "favorites",
            "theatre" => "theater",
            word => word,
        })
        .collect();
    match words[..] {
        ["enable", _, ..] => _ = words.splice(..1, ["turn", "on"]),
        ["disable", _, ..] => _ = words.splice(..1, ["turn", "off"]),
        ["turn" | "switch", "on" | "off", _, ..] => words[0] = "turn",
        ["turn" | "switch", _, .., way @ ("on" | "off")] | ["turn", _, .., way @ ("up" | "down")] => {
            words.pop();
            words.splice(..1, ["turn", way]);
        }
        ["go" | "enter", "full", "screen"] | ["go", "to" | "into", "full", "screen"] => words = vec!["full", "screen"],
        ["new", what @ ("tab" | "window")]
        | ["open" | "make" | "create" | "add", "new" | "another", what @ ("tab" | "window")]
        | ["open", "up", "new" | "another", what @ ("tab" | "window")] => words = vec!["open", "new", what],
        _ => {}
    }
    words.join(" ")
}

fn key_of(words: &[Word]) -> Option<String> {
    plain_key(words).map(|key| alike(&key))
}

/// The words themselves. What stands before a slot is compared one by one.
fn plain_key(words: &[Word]) -> Option<String> {
    let kept: Vec<_> = words.iter().filter(|word| !word.is_empty).map(|word| word.small.as_str()).collect();
    let is_usable = (1..=MOST_WORDS).contains(&kept.len()) && !kept.iter().any(|word| listed(word, LEANS));
    is_usable.then(|| kept.join(" "))
}

/// The wish as it is saved and compared: "Can you pause my video, please?" is "pause video".
#[cfg(test)]
pub(crate) fn wish(request: &str) -> Option<String> {
    key_of(&said(request)?)
}

/// What stands for the words the user wants written.
const SLOT: &str = "{}";

/// What the user wants written, as it stands in the request from the first of these words on. None if taking the words apart has
/// changed anything about it: a sign, a "for me". "cats and close the tab" is two wishes.
fn slot(words: &[Word], request: &str) -> Option<String> {
    let first = words.first()?;
    let is_loose = |word: &Word| matches!(word.small.as_str(), "and" | "then" | "on" | "in" | "this");
    let is_bound = matches!(first.small.as_str(), "for" | "on" | "in" | "to" | "about" | "at" | "with" | "up");
    let is_usable = words.len() <= MOST_WORDS && !is_bound && !words.iter().any(|word| is_loose(word) || listed(&word.small, LEANS));
    let mut tail = request.trim().get(first.at..)?;
    tail = tail.strip_suffix(['.', '!', '?']).unwrap_or(tail);
    if let Some(before) = tail.len().checked_sub(" please".len()).filter(|at| tail.get(*at..).is_some_and(|end| end.eq_ignore_ascii_case(" please"))) {
        tail = tail[..before].trim_end_matches(',');
    }
    let is_as_written = tail.split_whitespace().eq(words.iter().map(|word| word.written.as_str()));
    (is_usable && is_as_written).then(|| tail.to_string())
}

/// What goes into the slot of a saved wish for this request.
#[cfg(test)]
pub(crate) fn filled(saved: &str, request: &str) -> Option<String> {
    fits(saved, &said(request)?, request)?
}

/// What goes into the slot of a saved wish, if the request fits it.
fn fits(saved: &str, request: &[Word], written: &str) -> Option<Option<String>> {
    let Some(head) = saved.strip_suffix(SLOT) else {
        return (key_of(request).as_deref() == Some(saved)).then_some(None);
    };
    let mut at = 0;
    for wanted in head.split_whitespace() {
        while request.get(at).is_some_and(|word| word.is_empty) {
            at += 1;
        }
        if request.get(at)?.small != wanted {
            return None;
        }
        at += 1;
    }
    slot(&request[at..], written).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    role: Role,
    label: String,
    identifier: String,
    around: String,
    in_page: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Click,
    Press { keys: String, times: u8 },
    Menu(Vec<String>),
    Type { replace: bool, sends: bool },
}

/// What has to be seen after a step.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Proof {
    /// That something has happened is enough.
    Seen,
    /// The title of the window or its tabs have changed.
    Window,
    /// The control is switched on, or off.
    On(bool),
    /// The control is called like this now: "Pause" has become "Play".
    Becomes(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    kind: Kind,
    target: Option<Mark>,
    proof: Proof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Habit {
    wish: String,
    app: String,
    name: String,
    /// Empty: it does not matter which page is shown.
    host: String,
    /// The wish names the app, so it may be said from any other.
    anywhere: bool,
    uses: i64,
    last: i64,
    failed: i64,
    steps: Vec<Kept>,
}

/// One saved action, as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub wish: String,
    pub app: String,
    pub app_name: String,
    pub host: String,
    pub uses: i64,
    /// Seconds since 1970.
    pub last: i64,
}

// What a task has done

fn is_on(element: &Element) -> bool {
    element.states.contains(&State::On)
}
fn same_place(one: &Element, other: &Element) -> bool {
    let (one, two) = (one.frame, other.frame);
    [one.x - two.x, one.y - two.y, one.width - two.width, one.height - two.height].iter().all(|gap| gap.abs() <= 2.0)
}
/// The title of the window and its tabs.
fn heading(tree: &Tree) -> Vec<String> {
    let title = tree.window.as_ref().map(|window| window.title.clone()).unwrap_or_default();
    let tabs = tree.elements.iter().filter(|element| matches!(element.role, Role::Tab | Role::Radio)).map(|element| element.label.clone());
    std::iter::once(title).chain(tabs).collect()
}

/// One step that was confirmed.
#[derive(Clone)]
pub(crate) struct Done {
    action: Action,
    app: App,
    target: Option<Element>,
    before: Vec<String>,
    /// The window at the next look.
    after: Option<Tree>,
    /// There was a password field in the window.
    is_secret: bool,
}

impl Done {
    pub(crate) fn before(tree: &Tree, action: &Action, target: Option<&Element>) -> Self {
        let is_secret = tree.elements.iter().any(|element| element.role == Role::SecureField);
        Self { action: action.clone(), app: tree.app.clone(), target: target.cloned(), before: heading(tree), after: None, is_secret }
    }
}

/// The way a task has gone, kept while it works in apps.
#[derive(Clone, Default)]
pub(crate) struct Trail {
    done: Vec<Done>,
    /// Something happened that makes it no way to go again.
    pub is_spoiled: bool,
    /// The user has taken the mouse or the keyboard.
    pub is_taken_over: bool,
}

impl Trail {
    pub(crate) fn after(&mut self, done: Done, verdict: &Verdict, line: &str) {
        match verdict {
            // It has changed nothing, so it led nowhere.
            Verdict::Confirmed if line.contains("it was so already") => {}
            // Going to the app is not a step of its own: the app is saved with the others.
            Verdict::Confirmed if matches!(done.action, Action::OpenApp(_)) => {}
            Verdict::Confirmed => {
                self.is_spoiled |= done.is_secret;
                self.done.push(done);
            }
            Verdict::Refused => {}
            Verdict::Unexpected | Verdict::NoEffect | Verdict::Declined => self.is_spoiled = true,
        }
    }
    pub(crate) fn take_over(&mut self) {
        (self.is_spoiled, self.is_taken_over) = (true, true);
    }
    /// A new look at the window, which shows what the step before has done.
    pub(crate) fn seen(&mut self, tree: &Tree) {
        if let Some(done) = self.done.last_mut().filter(|done| done.after.is_none() && done.app.pid == tree.app.pid) {
            done.after = Some(tree.clone());
        }
    }
}

fn mark(element: &Element, app: &str) -> Option<Mark> {
    let label = plain_label(&element.label, app).filter(|_| is_command(element.role) && element.file.is_none())?;
    let identifier = plain_identifier(element.identifier.as_deref().unwrap_or_default(), app);
    Some(Mark { role: element.role, label, identifier, around: kinds(&element.around), in_page: element.in_page })
}

/// What shows that the step has done what it is for. None if nothing does.
fn proof(done: &Done, is_last: bool) -> Option<Proof> {
    let (target, after) = (done.target.as_ref()?, done.after.as_ref());
    if let Some(now) = after.and_then(|after| after.elements.iter().find(|one| one.role == target.role && same_place(target, one))) {
        if is_on(target) != is_on(now) {
            return Some(Proof::On(is_on(now)));
        }
        let name = |element: &Element| names::without_key(&element.label).to_string();
        if matches!(now.role, Role::Button | Role::Checkbox) && name(target) != name(now) {
            return plain_label(&now.label, &done.app.name).map(Proof::Becomes);
        }
    }
    if after.is_some_and(|after| heading(after) != done.before) {
        return Some(Proof::Window);
    }
    // The next step looks for something that only this one brings up.
    (!is_last).then_some(Proof::Seen)
}

fn kept(done: &Done, is_last: bool, typed: Option<&str>, after_typing: bool) -> Option<Kept> {
    let app = &done.app.name;
    let step = |kind, target, proof| Some(Kept { kind, target, proof });
    let target = || done.target.as_ref().and_then(|element| mark(element, app));
    match &done.action {
        Action::Click(_) => step(Kind::Click, Some(target()?), proof(done, is_last)?),
        // A place in the picture is only worth something if a control lies there that shows what it has done.
        Action::ClickAt { .. } => {
            let proof = proof(done, is_last).filter(|proof| matches!(proof, Proof::On(_) | Proof::Becomes(_)))?;
            step(Kind::Click, Some(target()?), proof)
        }
        Action::Press { keys, times } => {
            let keys = keys.to_string();
            let is_return = keys == "return" && after_typing;
            if !is_return && !KEYS.split_whitespace().any(|one| Combo::parse(one) == Combo::parse(&keys)) {
                return None;
            }
            let makes_tabs = MAKES_TABS.split_whitespace().any(|one| Combo::parse(one) == Combo::parse(&keys));
            if makes_tabs && done.after.as_ref().is_none_or(|after| heading(after) == done.before) {
                return None;
            }
            step(Kind::Press { keys, times: *times }, None, if makes_tabs { Proof::Window } else { Proof::Seen })
        }
        Action::Menu(path) => {
            // These menus list what the user has been to and has open.
            let is_personal = path.first().is_none_or(|top| ["History", "Bookmarks", "Window", "Profiles"].contains(&top.as_str()))
                || path.iter().any(|part| part.contains("Recent"));
            let all: Option<Vec<_>> = path.iter().map(|part| plain_label(part.trim_end_matches(['…', '.']), app).map(|_| part.clone())).collect();
            step(Kind::Menu(all.filter(|_| !is_personal)?), None, Proof::Seen)
        }
        Action::Type { text, replace, .. } => {
            let element = done.target.as_ref()?;
            let target = target()?;
            let is_searching = element.is_search || names::says(&target.label, "search|address");
            let (text, sends) = text.strip_suffix('\n').map_or((text.as_str(), false), |text| (text, true));
            (is_searching && typed == Some(text)).then_some(())?;
            step(Kind::Type { replace: *replace, sends }, Some(target), Proof::Seen)
        }
        _ => None,
    }
}

/// The saved form of what has been done for this wish, if it may be saved.
fn learned(request: &str, start: Option<&App>, trail: &Trail) -> Option<Habit> {
    // Looking around is no step. If it was needed after all, what comes next is not found, and the model takes over.
    let is_step = |done: &&Done| !matches!(done.action, Action::Wait { .. } | Action::Hover(_) | Action::Scroll { .. } | Action::Look(_));
    let done: Vec<_> = trail.done.iter().filter(is_step).collect();
    let first = done.first()?;
    let (app, name) = (first.app.id.0.clone(), first.app.name.clone());
    let anywhere = tools::is_named(&name, request);
    let is_here = start.is_some_and(|start| start.id.0 == app);
    if trail.is_spoiled || done.len() > MOST_STEPS || done.iter().any(|done| done.app.id.0 != app) || !(is_here || anywhere) {
        return None;
    }
    let all = said(request)?;
    // Only one text may be written, and only if it is the end of the wish itself.
    let mut texts = done.iter().filter_map(|done| if let Action::Type { text, .. } = &done.action { Some(text.trim_end_matches('\n')) } else { None });
    let (typed, more) = (texts.next(), texts.next());
    let (key, typed) = match typed {
        None => (key_of(&all)?, None),
        Some(typed) => {
            let count = typed.split_whitespace().count();
            let from = all.len().checked_sub(count).filter(|from| *from > 0 && count > 0 && more.is_none())?;
            slot(&all[from..], request).filter(|text| text.to_lowercase() == typed.to_lowercase())?;
            (format!("{} {SLOT}", plain_key(&all[..from])?), Some(typed))
        }
    };
    let steps: Option<Vec<_>> = done
        .iter()
        .enumerate()
        .map(|(number, one)| {
            let after_typing = number > 0 && matches!(done[number - 1].action, Action::Type { .. });
            kept(one, number + 1 == done.len(), typed, after_typing)
        })
        .collect();
    let mut hosts: Vec<_> = done.iter().filter_map(|done| done.target.as_ref().filter(|target| target.in_page)).map(|target| host(&target.page)).collect();
    hosts.dedup();
    let host = match &hosts[..] {
        [] => String::new(),
        [one] if !one.is_empty() => one.clone(),
        _ => return None,
    };
    let habit = Habit { wish: key, app, name, host, anywhere, uses: 1, last: now(), failed: 0, steps: steps? };
    is_sound(&habit).then_some(habit)
}

fn is_state(wish: &str) -> bool {
    wish.split_whitespace().any(|word| listed(word, STATES))
}

/// What holds for every saved action, also for one read from the file: that is data like any other.
fn is_sound(habit: &Habit) -> bool {
    let known = |word: &str| word == SLOT || is_known(word, &habit.name) || words(&habit.host).any(|own| own == word);
    let is_wish = habit.wish.split_whitespace().all(|word| known(word) || word.split(['-', '\'']).all(known));
    let is_name = |label: &str| plain_label(label, &habit.name).is_some();
    let is_step = |step: &Kept| {
        let target = step.target.as_ref().is_none_or(|mark| {
            is_name(&mark.label)
                && is_command(mark.role)
                && plain_identifier(&mark.identifier, &habit.name) == mark.identifier
                && kinds(&mark.around) == mark.around
        });
        let proof = !matches!(&step.proof, Proof::Becomes(label) if !is_name(label));
        let kind = match &step.kind {
            Kind::Click => step.target.is_some(),
            Kind::Type { .. } => step.target.is_some() && habit.wish.ends_with(SLOT),
            Kind::Press { keys, times } => Combo::parse(keys).is_some() && (1..=5).contains(times),
            Kind::Menu(path) => (1..=5).contains(&path.len()) && path.iter().all(|part| is_name(part.trim_end_matches(['…', '.']))),
        };
        target && proof && kind
    };
    // A wish for a state needs a control at its end that shows the state.
    let shows_it = habit.steps.iter().all(|step| step.kind == Kind::Click)
        && habit.steps.last().is_some_and(|step| matches!(step.proof, Proof::On(_) | Proof::Becomes(_)));
    let is_plain_host = habit.host.chars().all(|sign| sign.is_alphanumeric() || matches!(sign, '.' | '-'));
    is_wish && (1..=MOST_STEPS).contains(&habit.steps.len()) && habit.steps.iter().all(is_step) && (!is_state(&habit.wish) || shows_it) && is_plain_host
}

pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(0))
}

// The file

fn object(members: Vec<(&str, Json)>) -> Json {
    Json::Object(members.into_iter().map(|(name, value)| (name.to_string(), value)).collect())
}

fn write_step(step: &Kept) -> Json {
    let mut all = match &step.kind {
        Kind::Click => vec![("do", Json::text("click"))],
        Kind::Press { keys, times } => vec![("do", Json::text("press")), ("keys", Json::text(keys)), ("times", Json::Int((*times).into()))],
        Kind::Menu(path) => vec![("do", Json::text("menu")), ("path", Json::List(path.iter().map(Json::text).collect()))],
        Kind::Type { replace, sends } => vec![("do", Json::text("type")), ("replace", Json::Bool(*replace)), ("sends", Json::Bool(*sends))],
    };
    if let Some(mark) = &step.target {
        all.extend([
            ("role", Json::text(role_word(mark.role))),
            ("label", Json::text(&mark.label)),
            ("id", Json::text(&mark.identifier)),
            ("around", Json::text(&mark.around)),
            ("page", Json::Bool(mark.in_page)),
        ]);
    }
    match &step.proof {
        Proof::Seen => all.push(("proof", Json::text("seen"))),
        Proof::Window => all.push(("proof", Json::text("window"))),
        Proof::On(on) => all.extend([("proof", Json::text("on")), ("on", Json::Bool(*on))]),
        Proof::Becomes(label) => all.extend([("proof", Json::text("becomes")), ("after", Json::text(label))]),
    }
    object(all)
}

fn write(habit: &Habit) -> Json {
    object(vec![
        ("wish", Json::text(&habit.wish)),
        ("app", Json::text(&habit.app)),
        ("name", Json::text(&habit.name)),
        ("host", Json::text(&habit.host)),
        ("anywhere", Json::Bool(habit.anywhere)),
        ("uses", Json::Int(habit.uses)),
        ("last", Json::Int(habit.last)),
        ("failed", Json::Int(habit.failed)),
        ("steps", Json::List(habit.steps.iter().map(write_step).collect())),
    ])
}

fn read_step(json: &Json) -> Option<Kept> {
    let text = |name: &str| json.get(name).and_then(Json::as_str).map(String::from);
    let flag = |name: &str| json.get(name).and_then(Json::as_bool);
    let kind = match json.get("do")?.as_str()? {
        "click" => Kind::Click,
        "press" => Kind::Press { keys: text("keys")?, times: u8::try_from(json.get("times")?.as_int()?).ok()? },
        "menu" => Kind::Menu(json.get("path")?.as_list()?.iter().map(|part| part.as_str().map(String::from)).collect::<Option<_>>()?),
        "type" => Kind::Type { replace: flag("replace")?, sends: flag("sends")? },
        _ => return None,
    };
    let target = match text("role") {
        None => None,
        Some(role) => Some(Mark {
            role: ROLES.into_iter().find(|one| role_word(*one) == role)?,
            label: text("label")?,
            identifier: text("id")?,
            around: text("around")?,
            in_page: flag("page")?,
        }),
    };
    let proof = match json.get("proof")?.as_str()? {
        "seen" => Proof::Seen,
        "window" => Proof::Window,
        "on" => Proof::On(flag("on")?),
        "becomes" => Proof::Becomes(text("after")?),
        _ => return None,
    };
    Some(Kept { kind, target, proof })
}

fn read(json: &Json) -> Option<Habit> {
    let text = |name: &str| json.get(name).and_then(Json::as_str).filter(|text| text.len() <= 200).map(String::from);
    let number = |name: &str| json.get(name).and_then(Json::as_int).filter(|number| *number >= 0);
    let habit = Habit {
        // One from an older version is saved in the words it was said in.
        wish: text("wish").map(|wish| if wish.ends_with(SLOT) { wish } else { alike(&wish) })?,
        app: text("app")?,
        name: text("name")?,
        host: text("host")?,
        anywhere: json.get("anywhere")?.as_bool()?,
        uses: number("uses")?,
        last: number("last")?,
        failed: number("failed")?,
        steps: json.get("steps")?.as_list()?.iter().map(read_step).collect::<Option<_>>()?,
    };
    is_sound(&habit).then_some(habit)
}

/// Whether nobody but the user can have written it.
fn is_private(file: &Path) -> bool {
    let Ok(facts) = fs::symlink_metadata(file) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let owner = file.parent().and_then(|folder| fs::metadata(folder).ok()).map(|folder| folder.uid());
        if facts.mode() & 0o077 != 0 || owner != Some(facts.uid()) {
            return false;
        }
    }
    facts.is_file() && facts.len() <= LARGEST_FILE
}

/// None if it is damaged, or if somebody else could have written it.
pub(crate) fn read_private(file: &Path) -> Option<Json> {
    if is_private(file) { fs::read(file).ok().and_then(|bytes| Json::parse(&bytes).ok()) } else { None }
}

/// `{head:[lines]}`, written beside the old file, for the user alone from the first byte, and then put in its place.
pub(crate) fn write_private(file: &Path, head: &str, lines: impl Iterator<Item = Json>) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        helios_core::paths::private_folder(folder)?;
    }
    let lines: Vec<_> = lines.map(|line| format!("  {line}")).collect();
    let fresh = file.with_extension("json.new");
    let _ = fs::remove_file(&fresh);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    writeln!(options.open(&fresh)?, "{{{head}:[\n{}\n]}}", lines.join(",\n"))?;
    fs::rename(fresh, file)
}

fn load(file: &Path) -> Vec<Habit> {
    let Some(json) = read_private(file).filter(|json| json.get("version").and_then(Json::as_int) == Some(VERSION)) else { return vec![] };
    json.get("actions").and_then(Json::as_list).unwrap_or_default().iter().filter_map(read).take(MOST_HABITS).collect()
}

/// The saved actions. All copies are the same list, so that what is deleted in the window stays deleted.
#[derive(Clone)]
pub struct Habits {
    file: Arc<PathBuf>,
    all: Arc<Mutex<Vec<Habit>>>,
}

impl Habits {
    /// A file that is damaged, or that somebody else could have written, counts as empty.
    pub fn open(file: &Path) -> Self {
        Self { file: Arc::new(file.into()), all: Arc::new(Mutex::new(load(file))) }
    }

    fn all(&self) -> MutexGuard<'_, Vec<Habit>> {
        self.all.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// The last used first.
    pub fn list(&self) -> Vec<Saved> {
        let saved = |habit: &Habit| Saved {
            wish: habit.wish.clone(),
            app: habit.app.clone(),
            app_name: habit.name.clone(),
            host: habit.host.clone(),
            uses: habit.uses,
            last: habit.last,
        };
        let mut all: Vec<_> = self.all().iter().map(saved).collect();
        all.sort_by_key(|one| -one.last);
        all
    }

    /// It will be learned anew.
    pub fn forget(&self, one: &Saved) -> std::io::Result<()> {
        let mut all = self.all();
        all.retain(|habit| (&habit.wish, &habit.app, &habit.host) != (&one.wish, &one.app, &one.host));
        self.save(&all)
    }

    pub fn clear(&self) -> std::io::Result<()> {
        let mut all = self.all();
        all.clear();
        self.save(&all)
    }

    fn save(&self, all: &[Habit]) -> std::io::Result<()> {
        write_private(&self.file, &format!("\"version\":{VERSION},\"actions\""), all.iter().map(write))
    }

    /// After a task that has worked. A file that cannot be written stops nothing.
    pub(crate) fn learn(&self, request: &str, start: Option<&App>, trail: &Trail) {
        let Some(habit) = learned(request, start, trail) else { return };
        let mut all = self.all();
        all.retain(|one| (&one.wish, &one.app, &one.host) != (&habit.wish, &habit.app, &habit.host));
        all.sort_by_key(|one| -one.last);
        all.truncate(MOST_HABITS - 1);
        all.insert(0, habit);
        let _ = self.save(&all);
    }

    fn came_of(&self, habit: &Habit, has_worked: bool) {
        let mut all = self.all();
        let Some(at) = all.iter().position(|one| (&one.wish, &one.app, &one.host) == (&habit.wish, &habit.app, &habit.host)) else { return };
        if has_worked {
            (all[at].uses, all[at].last, all[at].failed) = (all[at].uses + 1, now(), 0);
        } else {
            all[at].failed += 1;
            if all[at].failed >= FORGOTTEN {
                all.remove(at);
            }
        }
        let _ = self.save(&all);
    }
}

// Doing it again

/// How a saved action ended.
pub(crate) enum End {
    Done,
    /// There was nothing to do.
    Already,
    /// The user did not want a step.
    Declined,
    /// The model has to go on. With why.
    GaveUp(String),
}

pub(crate) struct Ran<'a> {
    /// Where it has worked, for the model to go on from.
    pub seat: Seat<'a>,
    pub end: End,
}

enum Sought {
    /// Its id on the present screen.
    Found(String),
    Already,
    Not(&'static str),
}

fn matches<'a>(tree: &'a Tree, mark: &Mark, label: &str, at: &str) -> Vec<(usize, &'a Element)> {
    let is_it = |element: &Element| {
        element.role == mark.role
            && names::plain(names::without_key(&element.label)) == names::plain(label)
            && (mark.identifier.is_empty() || element.identifier.as_deref() == Some(&mark.identifier))
            && element.in_page == mark.in_page
            && (!mark.in_page || host(&element.page) == at)
            && !element.states.contains(&State::Disabled)
    };
    let mut found: Vec<_> = tree.elements.iter().enumerate().filter(|(_, element)| is_it(element)).collect();
    if found.len() > 1 {
        found.retain(|(_, element)| kinds(&element.around) == mark.around);
    }
    found
}

/// The other name of a button says "so already" only of a wish for a state: "next" that shows "previous" says nothing.
fn seek(tree: &Tree, step: &Kept, at: &str, is_state: bool) -> Sought {
    let Some(mark) = &step.target else { return Sought::Not("") };
    match matches(tree, mark, &mark.label, at)[..] {
        [(_, element)] if step.proof == Proof::On(is_on(element)) => Sought::Already,
        [(number, _)] => Sought::Found(format!("e{}", number + 1)),
        [] => match &step.proof {
            Proof::Becomes(after) if is_state && matches(tree, mark, after, at).len() == 1 => Sought::Already,
            _ => Sought::Not("is not there"),
        },
        _ => Sought::Not("is there more than once"),
    }
}

fn is_proven(tree: &Tree, step: &Kept, at: &str, pressed: Option<&Element>, before: &[String]) -> bool {
    let same = || pressed.and_then(|old| tree.elements.iter().find(|one| one.role == old.role && same_place(old, one)));
    match &step.proof {
        Proof::Seen => true,
        Proof::Window => heading(tree) != before,
        Proof::On(on) => same().is_some_and(|now| is_on(now) == *on),
        Proof::Becomes(after) => {
            same().is_some_and(|now| names::plain(names::without_key(&now.label)) == names::plain(after))
                || step.target.as_ref().is_some_and(|mark| matches(tree, mark, &mark.label, at).is_empty() && matches(tree, mark, after, at).len() == 1)
        }
    }
}

/// The step in the form in which a model writes it, so that it is read by the same rules.
fn written(step: &Kept, on: &str, text: Option<&str>) -> Json {
    let mut all = vec![("say", Json::text("")), ("expect", Json::text(""))];
    match &step.kind {
        Kind::Click => all.extend([("do", Json::text("click")), ("on", Json::text(on))]),
        Kind::Press { keys, times } => all.extend([("do", Json::text("press")), ("keys", Json::text(keys)), ("times", Json::Int((*times).into()))]),
        Kind::Menu(path) => all.extend([("do", Json::text("menu")), ("path", Json::List(path.iter().map(Json::text).collect()))]),
        Kind::Type { replace, sends } => {
            let text = format!("{}{}", text.unwrap_or_default(), if *sends { "\n" } else { "" });
            all.extend([("do", Json::text("type")), ("on", Json::text(on)), ("text", Json::text(text)), ("replace", Json::Bool(*replace))]);
        }
    }
    object(all)
}

/// What the replay needs from the one who talks.
pub(crate) struct Around<'a> {
    pub find: &'a dyn Fn(&str) -> Option<String>,
    pub report: &'a dyn Fn(Phase),
    /// Takes note of a window that was read, and says what of it is private.
    pub seen: &'a dyn Fn(&str) -> Private,
    pub stop: StopToken,
}

/// Every action that was tried, with a line about it.
pub(crate) type Tried = Vec<(Action, Option<Verdict>, String)>;

impl Habits {
    /// Does what is saved for these words of the user. None if nothing is, or if nothing of it fits to what is on the screen.
    /// `done` is filled as it goes, so that it is known also after a stop.
    pub(crate) fn replay<'a>(&self, screen: &'a Screen, task: &NewTask, by_user: &str, around: Around, done: &mut Tried) -> Result<Option<Ran<'a>>> {
        let (Some(request), Some(start)) = (said(&task.request), &task.starting_app) else { return Ok(None) };
        let fitting: Vec<_> = self
            .all()
            .iter()
            .filter(|habit| habit.app == start.id.0 || habit.anywhere && tools::is_named(&habit.name, &task.request))
            .filter_map(|habit| fits(&habit.wish, &request, &task.request).map(|slot| (habit.clone(), slot)))
            .collect();
        // Words that are saved as they are come before words with a slot.
        let Some((first, _)) = fitting.iter().min_by_key(|(habit, slot)| (slot.is_some(), habit.app != start.id.0)) else { return Ok(None) };
        let (app, name) = (first.app.clone(), first.name.clone());
        let stop = around.stop;
        let seat = match screen.sit(&name, around.find, task, by_user, false, stop).map(|sits| sits.seat) {
            Ok(sat) => sat,
            Err(problem) if problem.code == ErrorCode::Stopped => return Err(problem),
            Err(_) => return Ok(None),
        };
        let Some(mut seat) = seat.filter(|seat| seat.work.app.id.0 == app) else { return Ok(None) };
        let look = |seat: &mut Seat| -> Result<()> {
            let window = seat.look(around.report, stop)?;
            seat.work.private = (around.seen)(&window);
            Ok(())
        };
        if look(&mut seat).is_err_and(|problem| problem.code != ErrorCode::Stopped) {
            return Ok(None);
        }
        screen.hand.signal.check(stop)?;
        let shows = |seat: &Seat, host_of: &str| {
            host_of.is_empty() || seat.tree().is_some_and(|tree| tree.elements.iter().any(|element| element.in_page && host(&element.page) == host_of))
        };
        let is_here = |habit: &&(Habit, Option<String>)| habit.0.app == app && shows(&seat, &habit.0.host);
        let Some((habit, text)) = fitting.iter().filter(is_here).min_by_key(|(_, slot)| slot.is_some()) else { return Ok(None) };
        let mut end = End::Done;
        for (number, step) in habit.steps.iter().enumerate() {
            if number > 0 {
                look(&mut seat)?;
            }
            let since = Instant::now();
            let on = loop {
                let sought = match (&step.target, seat.tree()) {
                    (Some(_), Some(tree)) => seek(tree, step, &habit.host, is_state(&habit.wish)),
                    (None, Some(_)) => Sought::Found(String::new()),
                    (_, None) => Sought::Not("is not there"),
                };
                match sought {
                    // What the first step brings up may take a moment.
                    Sought::Not(_) if number > 0 && since.elapsed() < COMES => {
                        screen.hand.signal.check(stop)?;
                        thread::sleep(Duration::from_millis(100));
                        look(&mut seat)?;
                    }
                    sought => break sought,
                }
            };
            let label = step.target.as_ref().map(|mark| mark.label.as_str()).unwrap_or_default();
            let place = |on: &str| on.strip_prefix('e').and_then(|at| at.parse::<usize>().ok()).unwrap_or_default();
            let (place, on) = match on {
                Sought::Found(on) => (place(&on), seat.id_at(place(&on))),
                Sought::Already if number + 1 == habit.steps.len() => {
                    end = if done.is_empty() { End::Already } else { End::Done };
                    break;
                }
                Sought::Already => {
                    end = End::GaveUp(format!("\"{label}\" shows that a later part of it is done already"));
                    break;
                }
                Sought::Not(why) => {
                    end = End::GaveUp(format!("\"{label}\" {why}"));
                    break;
                }
            };
            let read = seat.choices().and_then(|choices| choices.read(&written(step, &on, text.as_deref()))?.ok());
            let Some(action) = read else {
                end = End::GaveUp("the next step is not possible on this screen".into());
                break;
            };
            let pressed = seat.tree().and_then(|tree| tree.elements.get(place.checked_sub(1)?).cloned());
            let before = seat.tree().map(heading).unwrap_or_default();
            let what = seat.describe(&action.action);
            // It was learned from the user's own yes, or from what needed none.
            let line = seat.act(&action, stop, &|_, _, _| false)?;
            let verdict = seat.verdict().cloned();
            done.push((action.action, verdict.clone(), format!("You {what}: {line}")));
            match verdict {
                Some(Verdict::Declined) => {
                    end = End::Declined;
                    break;
                }
                Some(Verdict::Confirmed) => {}
                _ => {
                    end = End::GaveUp(line);
                    break;
                }
            }
            let since = Instant::now();
            let is_proven = loop {
                screen.hand.signal.check(stop)?;
                if step.proof == Proof::Seen
                    || screen.hand.read(&seat.work.app).is_ok_and(|now| is_proven(&now.tree, step, &habit.host, pressed.as_ref(), &before))
                {
                    break true;
                }
                if since.elapsed() >= SHOWS {
                    break false;
                }
                thread::sleep(Duration::from_millis(40));
            };
            if !is_proven {
                end = End::GaveUp("it could not be seen that this has worked".into());
                break;
            }
        }
        // A pause or a no of the user says nothing about whether the way is right.
        match &end {
            End::Done | End::Already => self.came_of(habit, true),
            End::GaveUp(_) if !seat.trail.is_taken_over => self.came_of(habit, false),
            _ => {}
        }
        seat.trail.is_spoiled = true; // what was saved is not learned a second time, and a half of it never
        Ok(Some(Ran { seat, end }))
    }
}
