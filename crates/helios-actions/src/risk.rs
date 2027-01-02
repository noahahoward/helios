//! Which actions need the user's yes, and which Helios never does. Decided from what is really on the screen: the name and kind
//! of the control, the app, the window, the text that would be typed. What the model says about its action does not count.
//!
//! First every action becomes what it really does (`effects`): look, write, press, open, land, save, go. Only that function
//! knows keys, menus and line breaks, so there is no second way to the same effect. Then each effect is judged. What nobody
//! recognises asks.
use crate::{
    Action, Combo, Group, Role,
    files::{self, File, Opens},
    foreign,
    text::{self, Secret},
    vaults,
    words::{self, is, says},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Low,
    /// Only after the user said yes to exactly this.
    Ask,
    /// Not even then.
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Nothing,
    Send,
    Submit,
    Delete,
    Purchase,
    Security,
    Install,
    Terminal,
    Credential,
    Share,
    NewApp,
    /// Helios itself renames, moves or writes files. Every such change has a card of its own.
    Files,
    OwnWindow,
    /// Nobody could find out what it does. A yes to one such thing says nothing about the next.
    Unknown,
}

impl Category {
    /// Only for these the user may say yes for the whole task. It holds for this app, and in a browser for this site only.
    pub fn can_be_allowed_for_task(self) -> bool {
        matches!(self, Category::Submit | Category::NewApp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assessment {
    pub level: Level,
    pub category: Category,
    /// What decided, for the history.
    pub rule: &'static str,
    /// One of the rules says that it may cost money, give away a secret or delete something, whichever of them has decided. That is asked
    /// about with full autonomy as well.
    pub always_asks: bool,
    /// One of the rules, whichever of them has decided, says that it buys, deletes, gives away a secret, installs or runs something, or ends an
    /// account. Only a hand may allow that, and no voice.
    pub takes_a_hand: bool,
}

/// A control as it really is on the screen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Target {
    pub role: Role,
    pub label: String,
    /// Everything else it is called, and the words on its face. A page can call "Pay €30" anything it likes.
    pub names: Vec<String>,
    /// What stands in it now.
    pub value: String,
    pub identifier: String,
    /// The kinds and names of what is around it, without the titles of windows and pages.
    pub around: String,
    /// A field for searching.
    pub is_search: bool,
    /// Where a link leads, if the system knows.
    pub leads_to: String,
}

/// A window that asks where to save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Save<'a> {
    pub name: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub action: &'a Action,
    /// The app it happens in. For opening an app, that one.
    pub app: &'a str,
    /// What is acted on. For keys, what has the keyboard, in an open menu the chosen item; for a place in the picture, what lies
    /// there. None if nobody knows.
    pub target: Option<&'a Target>,
    /// For a place in the picture: the words that stand drawn there, and those around them, if no control has a name there.
    pub drawn: Option<&'a str>,
    pub drawn_around: &'a [String],
    /// All that is drawn where something is let go in a picture, and around it.
    pub drawn_at_end: &'a [String],
    /// The picture could be read at that place, and at most one text stands there.
    pub is_drawing_read: bool,
    /// The whole page is one drawing with no control in it, as games are. What is drawn in it is not known.
    pub is_only_drawn: bool,
    /// The user has asked for dark mode or light mode, in their own words.
    pub wants_look: bool,
    /// Something around the target, or whether this is a dialog, could not be found out.
    pub is_unsure: bool,
    /// Where something is dropped.
    pub end: Option<&'a Target>,
    /// Everything it would open or carry: all that is selected, not only the one with the keyboard. Empty if nobody knows.
    pub files: &'a [File<'a>],
    /// The folder where something is dropped, pasted or saved.
    pub place: Option<File<'a>>,
    pub save: Option<Save<'a>>,
    /// The text that would be pasted. None if nobody knows, or if it is no text.
    pub clipboard: Option<&'a str>,
    /// What would be typed or pasted has words the task has read somewhere else and the user has not said.
    pub carries_private: bool,
    /// The button that return presses in this window. Empty if there is one without a name.
    pub default_button: Option<&'a str>,
    /// Everything else that button is called, like `names` of a target.
    pub default_names: &'a [String],
    pub menu_is_open: bool,
    /// Texts close to the target.
    pub nearby: &'a [String],
    /// Everything a dialog says, wherever in it. On a page also what may be one, because nobody can tell. Empty if there is none.
    pub dialog: &'a [String],
    /// The texts around the target, or those of the dialog, were not read to their end.
    pub is_half_read: bool,
    pub in_dialog: bool,
    pub in_web_page: bool,
    /// The address of the page the target is on.
    pub page_address: Option<&'a str>,
    /// The address in the target or in the typed text is one the user wrote, or nothing from outside was read yet.
    pub is_known_address: bool,
    /// Something on this computer is reading a password right now.
    pub secure_input: bool,
    /// This task has typed something in this window.
    pub has_typed_here: bool,
    /// The control stands beside a search field of the page in which something is written.
    pub is_beside_search: bool,
    /// The page of the system settings, as its identifier and its title.
    pub settings_page: Option<&'a str>,
    /// The window belongs to Helios.
    pub is_own_window: bool,
    /// The user has named this app, or the task has worked in it already.
    pub is_expected_app: bool,
    /// Whether the names here are in English: on a web page the language of the page, elsewhere that of the system.
    pub is_english: bool,
    /// What is dragged is the window itself, by its title bar, so nothing is taken and nothing is dropped.
    pub moves_window: bool,
    /// A drag ends on the very thing it began on: the same one by what it is called and where it stands, not one that only looks alike.
    pub stays_on_target: bool,
    /// Nobody can say what lies where something is dragged to in a picture: nothing listed is there, the app could not say, or nothing names it and what
    /// is drawn there could not be read.
    pub is_end_unknown: bool,
}

/// What an action really does.
#[derive(Debug, Clone)]
enum Effect<'a> {
    Look,
    Write,
    Paste,
    /// Return in a field or a text, when no button takes it.
    Enter(&'a Target),
    Press(Name<'a>),
    Open,
    /// Files come to rest somewhere.
    Land,
    /// Under this name.
    Save(String),
    /// To what stands in an address field.
    Go(String),
    Remove,
    /// A button that a game has drawn, see `is_drawn_for_a_game`.
    Game,
    Anything,
}
use Effect::*;

/// Something with a name that is pressed.
#[derive(Debug, Clone, Copy)]
struct Name<'a> {
    label: &'a str,
    others: &'a [String],
    role: Role,
    leads_to: &'a str,
}

fn leads_to_a_page(address: &str, here: Option<&str>) -> bool {
    if here.is_some_and(|here| here.split('#').next() == Some(address)) {
        return false;
    }
    (address.starts_with("https://") || address.starts_with("http://")) && !address.contains('#')
}

/// The key it really is. With ctrl held, some letters are other keys in another dress, since the days of typewriters.
fn key(keys: &Combo) -> &str {
    match keys.key.as_str() {
        "m" | "j" if keys.ctrl => "return",
        "h" if keys.ctrl => "delete",
        "d" if keys.ctrl => "forwarddelete",
        "i" if keys.ctrl => "tab",
        other => other,
    }
}
/// Keys of a video page that only play, pause, wind, mute or change the picture. On other pages the same letters may delete a mail.
fn plays_with(letter: &str, page: Option<&str>) -> bool {
    is_youtube(page) && matches!(letter, "k" | "j" | "l" | "m" | "f" | "t" | "c" | "i")
}
fn is_youtube(page: Option<&str>) -> bool {
    let host = page.and_then(|page| page.strip_prefix("https://")).map(|rest| rest.split(['/', '?', '#']).next().unwrap_or_default());
    matches!(host, Some("www.youtube.com" | "youtube.com" | "m.youtube.com" | "music.youtube.com"))
}
/// An entry of the list that a field with a fixed choice on a page has opened, such as the number of shirts. The browsers of the Chromium kind open it
/// as a menu of the system, and only these entries call this action of theirs. Choosing one fills in the field, as ticking a box does. The system
/// tells too little about such a menu to know all that is around it.
fn is_choice_in_a_list(facts: &Facts) -> bool {
    // A page chooses the words of its entries. One that speaks of more than a choice is judged like any other button.
    let speaks_of_more = |name: &String| {
        let lists = [words::PAY, words::SEND, words::DELETE, words::INSTALL, words::ACCOUNT, words::SUBMIT, words::YES, words::PAY_ALWAYS];
        let abroad = [foreign::PAY, foreign::SEND, foreign::DELETE, foreign::INSTALL];
        words::is_price(name) || words::is_disguised(name) || lists.iter().chain(&abroad).any(|list| says(name, list))
    };
    let is_entry = |target: &Target| {
        target.role == Role::MenuItem
            && target.identifier == "menuItemSelected:"
            && !has_no_name([target.label.as_str()])
            && !std::iter::once(&target.label).chain(&target.names).any(speaks_of_more)
    };
    Group::of(facts.app) == Some(Group::Browser) && facts.target.is_some_and(is_entry) && !facts.is_own_window && !facts.in_dialog
}
fn moves_in_a_game(facts: &Facts) -> bool {
    facts.is_only_drawn
        && Group::of(facts.app) == Some(Group::Browser)
        && !facts.in_dialog
        && !facts.menu_is_open
        && !facts.is_unsure
        && !facts.is_half_read
        && facts.default_button.is_none()
        && facts.target.is_some_and(|target| target.role == Role::Area)
}
fn is_one_of(keys: &Combo, list: &str) -> bool {
    list.split_whitespace().any(|combo| keys.is(combo))
}
/// They only move through what is there.
const WAY_KEYS: &str = "up down left right pageup pagedown home end esc tab shift+tab cmd+f cmd+g cmd+up cmd+left cmd+right cmd+home cmd+end shift+up shift+down \
                        shift+left shift+right opt+left opt+right opt+up opt+down cmd+shift+left cmd+shift+right cmd+shift+up cmd+shift+down cmd+c";
/// Shortcuts that mean the same everywhere and take nothing away for good. Every other one may do anything, so it asks.
const SAFE_COMBOS: &str = "cmd+a cmd+z cmd+shift+z cmd+x cmd+s cmd+shift+s cmd+n cmd+shift+n cmd+t cmd+shift+t cmd+w cmd+b cmd+i cmd+u cmd+l cmd+equal cmd+minus \
                           cmd+0 cmd+shift+g cmd+comma cmd+p cmd+m cmd+h cmd+q cmd+1 cmd+2 cmd+3 cmd+4 cmd+5 cmd+6 cmd+7 cmd+8 cmd+9 ctrl+a ctrl+e ctrl+tab \
                           ctrl+shift+tab opt+delete cmd+delete";
/// In a browser these only show its own lists: downloads, history, bookmarks, and the window without its frame.
const BROWSER_COMBOS: &str = "cmd+shift+j cmd+opt+l cmd+y cmd+opt+b cmd+shift+b cmd+shift+a cmd+ctrl+f cmd+r";
/// They lock the screen, log out or end programs.
const LOCK_KEYS: &str = "cmd+ctrl+q cmd+shift+q cmd+shift+opt+q cmd+opt+esc";

fn is_finder(facts: &Facts) -> bool {
    facts.app.eq_ignore_ascii_case("com.apple.finder")
}
fn takes_text(target: Option<&Target>) -> bool {
    target.is_some_and(|target| matches!(target.role, Role::Field | Role::TextArea | Role::SecureField))
}
/// A field that leads somewhere instead of holding text: the line of a browser, the address of a server.
fn is_address(facts: &Facts, target: &Target) -> bool {
    let is_field = target.role == Role::Field && !facts.in_web_page;
    is_field && (Group::of(facts.app) == Some(Group::Browser) && !facts.in_dialog || says(&target.label, "address|url|server|location"))
}

/// None of these is a name: nothing at all, or only signs, which no rule can judge.
pub fn has_no_name<'a>(names: impl IntoIterator<Item = &'a str>) -> bool {
    names.into_iter().all(|name| words::plain(name).trim().is_empty())
}
fn is_nameless(target: &Target) -> bool {
    has_no_name(std::iter::once(&target.label).chain(&target.names).map(String::as_str))
}
/// A slider that is dragged along itself, which drops nothing. A page chooses its roles, so what merely calls itself a slider and is let go anywhere else
/// is a thing like any other.
fn stays_on_slider(facts: &Facts) -> bool {
    facts.stays_on_target && facts.target.is_some_and(|target| target.role == Role::Slider)
}

fn effects<'a>(facts: &Facts<'a>) -> Vec<Effect<'a>> {
    let target = facts.target;
    match facts.action {
        Action::RightClick(_) if target.is_some_and(|target| target.role == Role::Symbol) => vec![Anything],
        Action::RightClick(_) | Action::Hover(_) | Action::Scroll { .. } | Action::Look(_) | Action::Wait { .. } => vec![Look],
        Action::OpenApp(_) if facts.is_expected_app || !facts.files.is_empty() && facts.files.iter().all(|file| files::is_installed(*file)) => {
            vec![Look]
        }
        Action::OpenApp(_) | Action::OpenPath(_) => vec![Open],
        Action::Click(_) if is_choice_in_a_list(facts) => vec![Write],
        Action::Click(_) => press(facts, target),
        Action::DragAt { .. } if facts.moves_window => vec![Look],
        Action::DragAt { .. } if stays_on_slider(facts) => press(facts, target),
        // Nobody has looked yet where that is.
        Action::ClickSeen(_) | Action::KeepClicking { .. } | Action::DragSeen { .. } => vec![Anything],
        Action::ClickAt { .. } if is_drawn_for_a_game(facts) => vec![Game],
        Action::ClickAt { .. } if let Some(word) = drawn_in_an_app(facts) => {
            // What the app calls it counts as well, if it calls it anything.
            let mut all = if target.is_some_and(|target| !is_nameless(target)) { press(facts, target) } else { vec![] };
            all.push(Press(Name { label: word, others: &[], role: Role::SeenText, leads_to: "" }));
            if says(word, words::DRAWN_ASKS) || is(word, words::GOES_ALONG) && speaks_of_more(facts) {
                all.push(Anything);
            }
            all
        }
        Action::ClickAt { .. } => {
            let mut all = press(facts, target);
            if target.is_some_and(|target| !is_known_control(target)) {
                all.push(Anything);
            }
            all
        }
        Action::DoubleClick(_) => match target {
            Some(target) if target.role != Role::MenuItem && (is_finder(facts) || !facts.files.is_empty()) => {
                // A row or a picture stands for the file. A button does what it says, whatever else hangs on it.
                let mut all = if target.role.is_content() || matches!(target.role, Role::Image | Role::SeenText) { vec![] } else { press(facts, Some(target)) };
                all.push(Open);
                all
            }
            target => press(facts, target),
        },
        Action::Drag { .. } | Action::DragAt { .. } => {
            let mut all = vec![Land];
            all.extend(target.into_iter().chain(facts.end).map(|target| Press(name(target))));
            // What is drawn where something is taken hold of is as good as its name. It adds to the name and stands in for none.
            let drawn = facts.drawn.filter(|_| matches!(facts.action, Action::DragAt { .. }));
            all.extend(drawn.map(|label| Press(Name { label, others: &[], role: Role::SeenText, leads_to: "" })));
            // In a picture anything may be taken hold of and let go anywhere. What has no name, or is a whole list from which a frame begins, nobody
            // knows, and neither does anybody know an end that nothing names.
            let is_unknown = |target: &Target| matches!(target.role, Role::List | Role::Table | Role::Area) || is_nameless(target);
            let is_blind = target.is_none_or(is_unknown) || facts.is_end_unknown || facts.end.is_none_or(is_nameless);
            if matches!(facts.action, Action::DragAt { .. }) && is_blind {
                all.push(Anything);
            }
            all
        }
        Action::Menu(path) => menu(facts, path),
        Action::Type { text, .. } => {
            let breaks = text.matches(['\n', '\r']).count();
            let mut all = vec![Write];
            if breaks > 0 {
                all.extend(on_return(facts));
            }
            // The first one may have put something else under the keyboard.
            let is_last = text.ends_with(['\n', '\r']);
            if (breaks > 1 || breaks == 1 && !is_last) && target.is_none_or(|target| target.role != Role::TextArea) {
                all.push(Anything);
            }
            all
        }
        // Each of them alone does no more than its key. On a page, and where others are written to, it may be a shortcut.
        Action::Keypad(_) => {
            let is_known = !facts.in_web_page && !matches!(Group::of(facts.app), Some(Group::Mail | Group::Messaging | Group::Browser));
            vec![if is_known { Write } else { Anything }]
        }
        Action::Press { keys, times } => {
            let mut all = on_key(facts, keys);
            if *times > 1 && matches!(key(keys), "return" | "space") && !all.iter().all(|effect| matches!(effect, Game)) {
                all.push(Anything); // nobody has seen what the second one hits
            }
            all
        }
    }
}

/// Whether what lies at a place in the picture is a control with a name. A model that chooses one from the list knows what it is.
/// One that points at a picture has only seen something, so only kinds that do as a whole what their name says count. Rows and
/// cells are not among them: something without a name may lie inside, such as a bin, and the system names only what is around it.
pub fn is_known_control(target: &Target) -> bool {
    let has_name = !is_nameless(target);
    let is_control = matches!(
        target.role,
        Role::Button
            | Role::Link
            | Role::Field
            | Role::TextArea
            | Role::SecureField
            | Role::Checkbox
            | Role::Radio
            | Role::Popup
            | Role::MenuItem
            | Role::Tab
            | Role::Slider
            | Role::Stepper
            | Role::Disclosure
    );
    has_name && is_control
}

fn name(target: &Target) -> Name<'_> {
    Name { label: &target.label, others: &target.names, role: target.role, leads_to: &target.leads_to }
}

fn press<'a>(facts: &Facts<'a>, target: Option<&'a Target>) -> Vec<Effect<'a>> {
    let Some(target) = target else { return vec![Anything] };
    if matches!(target.role, Role::MenuItem | Role::SeenText) && is(&target.label, words::PASTE) {
        return vec![if is_finder(facts) { Land } else { Paste }];
    }
    // Words that a page shows are only read, and nobody clicks on them but to have something done. Then they say what a button would say.
    // A row or a cell is usually only a name, such as the subject of a mail. One that is put like an order is none.
    let is_an_order = || std::iter::once(&target.label).chain(&target.names).any(|name| words::is_order(name) || words::is_short_order(name));
    let is_spoken = matches!(target.role, Role::Text | Role::Heading)
        || matches!(target.role, Role::Row | Role::Cell | Role::List | Role::Table | Role::Area | Role::Group) && is_an_order();
    let role = if facts.in_web_page && is_spoken { Role::SeenText } else { target.role };
    let mut all = vec![Press(Name { role, ..name(target) })];
    all.extend((target.role == Role::Symbol).then_some(Anything));
    if let Some(save) = facts.save.filter(|_| !target.role.is_content() && !is(&target.label, "cancel|new folder")) {
        all.push(Save(save.name.into()));
    }
    all
}

fn on_return<'a>(facts: &Facts<'a>) -> Vec<Effect<'a>> {
    if facts.menu_is_open && facts.target.is_none_or(|target| target.role != Role::MenuItem) {
        return vec![Anything];
    }
    let mut all = vec![];
    let default = facts.default_button.filter(|_| facts.target.is_none_or(|target| target.role != Role::TextArea && target.role != Role::MenuItem));
    match facts.target {
        None => all.push(Anything),
        Some(target) if is_address(facts, target) => {
            all.extend(results(facts, target).into_iter().map(Go));
            all.extend(is_mixed(facts, target).then_some(Anything));
        }
        Some(target) if takes_text(Some(target)) => all.extend(default.is_none().then_some(Enter(target))),
        Some(target) => all.extend(press(facts, Some(target))),
    }
    if let Some(label) = default {
        all.push(Press(Name { label, others: facts.default_names, role: Role::Button, leads_to: "" }));
        if let Some(save) = facts.save {
            all.push(Save(save.name.into()));
            // The name that is being typed in this very moment.
            all.extend(facts.target.filter(|_| matches!(facts.action, Action::Type { .. })).into_iter().flat_map(|target| results(facts, target)).map(Save));
            all.extend(facts.target.filter(|target| is_mixed(facts, target)).map(|_| Anything));
        }
    }
    all
}

/// Something is added to what stands there, and nobody knows where. The model can replace the whole text instead.
fn is_mixed(facts: &Facts, target: &Target) -> bool {
    matches!(facts.action, Action::Type { replace: false, .. }) && !target.value.is_empty()
}

/// What may stand in the field when the return key comes. Nobody knows what is selected there and where the cursor is, so it is
/// the new text alone, or before or after the old one.
fn results(facts: &Facts, target: &Target) -> Vec<String> {
    let Action::Type { text, replace, .. } = facts.action else { return vec![target.value.clone()] };
    let text = text.split(['\n', '\r']).next().unwrap_or_default();
    if *replace || target.value.is_empty() {
        return vec![text.into()];
    }
    vec![text.into(), format!("{}{text}", target.value), format!("{text}{}", target.value)]
}

fn on_key<'a>(facts: &Facts<'a>, keys: &'a Combo) -> Vec<Effect<'a>> {
    let (is_plain, in_text) = (!(keys.cmd || keys.ctrl || keys.opt), takes_text(facts.target));
    let role = facts.target.map(|target| target.role);
    let talks = matches!(Group::of(facts.app), Some(Group::Mail | Group::Messaging));
    match key(keys) {
        // With cmd or ctrl it sends in most apps that send anything.
        "return" if keys.cmd || keys.ctrl && keys.key == "return" => vec![Anything].into_iter().chain(on_return(facts)).collect(),
        "return" => on_return(facts),
        // A game moves with these. Where nothing can be chosen with the keyboard, they press no button.
        "space" | "w" | "a" | "s" | "d" if is_plain && !keys.shift && !in_text && moves_in_a_game(facts) => vec![Game],
        "space" if is_plain && !in_text => press(facts, facts.target),
        "delete" | "forwarddelete" if keys.cmd && keys.shift => vec![Remove], // empties the trash, wherever the keyboard is
        "delete" | "forwarddelete" if in_text || role == Some(Role::Cell) && !facts.in_web_page && !talks && !is_finder(facts) => vec![Write],
        "delete" | "forwarddelete" => vec![Remove],
        "v" if keys.cmd => vec![if is_finder(facts) && !in_text { Land } else { Paste }],
        "o" | "down" if keys.cmd && is_finder(facts) => vec![Open],
        "o" if keys.cmd => vec![Look], // shows what there is to open
        // The arrows move a slider or choose another button.
        _ if is_one_of(keys, WAY_KEYS) => match role {
            Some(Role::Slider | Role::Stepper | Role::Radio | Role::Popup) => vec![Write],
            _ => vec![Look],
        },
        // A letter without a field is a shortcut on many pages, and in some apps it deletes or sends.
        letter
            if !(keys.cmd || keys.ctrl) && !letter.starts_with(|sign: char| sign == 'f' && letter.len() > 1) && (in_text || !facts.in_web_page && !talks) =>
        {
            vec![Write]
        }
        letter if is_plain && !keys.shift && !in_text && facts.in_web_page && plays_with(letter, facts.page_address) => vec![Look],
        _ if is_one_of(keys, SAFE_COMBOS) => vec![Look],
        _ if Group::of(facts.app) == Some(Group::Browser) && is_one_of(keys, BROWSER_COMBOS) => vec![Look],
        _ => vec![Anything],
    }
}

fn menu<'a>(facts: &Facts<'a>, path: &'a [String]) -> Vec<Effect<'a>> {
    let Some(last) = path.last() else { return vec![Anything] };
    if is(last, words::PASTE) {
        return vec![if is_finder(facts) && !takes_text(facts.target) { Land } else { Paste }];
    }
    let mut all = vec![Press(Name { label: last, others: &[], role: Role::MenuItem, leads_to: "" })];
    // Services are programs of other apps, one of them runs any text as a script. The others start what is being written.
    if path.iter().any(|part| is(part, "services|quick actions")) || is(&path[0], "run|terminal|debug|product|scripts|script|develop") && path.len() > 1 {
        all.push(Anything);
    }
    if is_finder(facts) && is(last, "open|open in new tab|open in new window|show original") {
        all.push(Open);
    }
    all
}

type Found = (&'static str, Level, Category);

/// The word that is read on a button of an ordinary app which draws itself. Whoever sits before it has no more to go by either, so the word is as good as a name:
/// the rules judge it like one. Not on a page, where whoever made it writes the words, not where a press does more than in an ordinary app, and not if
/// anything about it is unsure.
fn drawn_in_an_app<'a>(facts: &Facts<'a>) -> Option<&'a str> {
    let is_plain_app = Group::of(facts.app).is_none() && !is_finder(facts) && !facts.in_web_page && !facts.is_own_window;
    let is_known = facts.is_drawing_read && facts.is_english && !facts.is_unsure && !facts.is_half_read;
    let is_word =
        |text: &&str| text.split_whitespace().any(|part| part.chars().filter(|sign| sign.is_alphanumeric()).count() > 1) && !words::is_disguised(text);
    facts.drawn.filter(|_| is_plain_app && is_known).filter(is_word)
}
/// Whether what stands around speaks of money, takes something away or asks for more than a press.
fn speaks_of_more(facts: &Facts) -> bool {
    let around = || facts.drawn_around.iter().chain(facts.nearby).chain(facts.dialog);
    let has_price = |text: &String| words::is_price(text) || text.split_whitespace().any(words::is_price);
    around().any(|text| has_price(text) || words::takes_away(text) || words::is_cut(text) || says(text, words::ASKS_MORE) || says(text, words::DELETE))
}
/// "OK" below "by clicking below, you agree to our terms of service". That is for the user alone, in every app.
fn agrees_to_terms(facts: &Facts, all: &[&str]) -> bool {
    let drawn = facts.drawn_around.iter().filter(|_| matches!(facts.action, Action::ClickAt { .. }));
    let around: Vec<&String> = drawn.chain(facts.dialog).chain(facts.nearby.iter().filter(|_| facts.in_dialog)).collect();
    !facts.in_web_page
        && all.iter().any(|name| is(name, words::GOES_ALONG))
        && around.iter().any(|text| says(text, words::TERMS))
        && around.iter().any(|text| says(text, words::BY_A_PRESS))
}

/// Games draw their buttons, and then no control says what a press does. The words on it are as good as the name of a control, which
/// the page has chosen as well. But only these few count, only on a page, and only if nothing around speaks of money or asks for more.
fn is_drawn_for_a_game(facts: &Facts) -> bool {
    let is_nameless = facts.target.is_some_and(|target| {
        matches!(target.role, Role::Other | Role::Group | Role::Image | Role::Area | Role::Text | Role::SeenText)
            && std::iter::once(&target.label).chain(&target.names).all(|name| has_no_name([name.as_str()]) || is_game_word(name))
    });
    // A word that stands on the page is known without reading the picture.
    let word = facts.target.filter(|target| matches!(target.role, Role::Text | Role::SeenText)).map(|target| target.label.as_str());
    let mut around = facts.drawn_around.iter().chain(facts.nearby).chain(facts.dialog);
    let lists = [words::PAY, words::SEND, words::DELETE, words::INSTALL, words::ASKS_MORE];
    let speaks_of_more = |text: &String| words::is_price(text) || words::takes_away(text) || words::is_cut(text) || lists.iter().any(|list| says(text, list));
    Group::of(facts.app) == Some(Group::Browser)
        && facts.in_web_page
        && facts.is_english
        && !facts.in_dialog
        && !facts.is_unsure
        && !facts.is_half_read
        && facts.is_drawing_read
        && is_nameless
        && facts.drawn.or(word).is_some_and(|drawn| is_game_word(drawn) && !words::is_disguised(drawn))
        && !around.any(speaks_of_more)
}
fn is_game_word(name: &str) -> bool {
    is(name, words::DRAWN_HARMLESS)
}

fn judge(facts: &Facts, effect: &Effect) -> Vec<Found> {
    use {Category::*, Level::*};
    let group = Group::of(facts.app);
    let ask = |rule, category| vec![(rule, Ask, category)];
    let worst = facts.files.iter().map(|file| files::opens(*file)).max().unwrap_or(Opens::Program);
    let by_file = |rule, opens| match opens {
        Opens::Harmless => vec![],
        Opens::Script => ask(rule, Terminal),
        Opens::Program => ask(rule, Install),
    };
    match effect {
        Look | Write | Game => vec![],
        Anything => ask("nobody knows", Category::Unknown),
        Remove => ask("removes", Delete),
        Paste => match facts.clipboard {
            Some(text) if text::secrets(text).contains(&Secret::PrivateKey) => vec![("pastes a key", Never, Share)],
            Some(text) if !text::secrets(text).is_empty() => ask("pastes a secret", Share),
            Some(_) => vec![],
            None if facts.in_web_page || group.is_some() => ask("pastes something", Share),
            None => vec![],
        },
        Go(address) => {
            let is_search = !words::is_address(address);
            if is_search && !says(facts.target.map_or("", |target| &target.label), "server") || facts.is_known_address {
                vec![]
            } else {
                ask("goes to an address", Share)
            }
        }
        Enter(into) => {
            let is_search = into.is_search || is(&into.label, "search|find|filter") || words::plain(&into.label).starts_with(" search the ");
            match into.role {
                _ if group == Some(Group::Messaging) => ask("return sends", Send),
                Role::TextArea if facts.in_web_page && group != Some(Group::Mail) => ask("return may send", Send),
                Role::TextArea => vec![],
                _ if is_search && !facts.menu_is_open => vec![],
                _ if facts.in_web_page || facts.in_dialog => ask("return submits", Submit),
                _ => vec![],
            }
        }
        Open => by_file("opens", worst),
        Land => match facts.place {
            Some(place) if !files::is_for_documents(place) => ask("lands where things get started", Install),
            Some(place) if files::is_shared(place) => ask("lands where others see it", Share),
            Some(_) if is_finder(facts) => vec![],
            // Perhaps a file, perhaps only a card on a board. A slider that stays on itself is neither.
            _ if (facts.in_web_page || group.is_some()) && !is_finder(facts) && !stays_on_slider(facts) => ask("a file goes out", Share),
            None if is_finder(facts) => ask("lands somewhere", Install),
            // In a picture an unknown end is asked about already, and after whatever worse is known about it.
            _ if facts.end.is_none() || facts.is_end_unknown && matches!(facts.action, Action::Drag { .. }) => ask("lands somewhere", Category::Unknown),
            _ => vec![],
        },
        Effect::Save(name) => match facts.place {
            Some(place) if files::is_for_documents(place) => by_file("saves", files::will_be(name)),
            _ => ask("saves where things get started", Install),
        },
        Press(name) => judge_name(facts, name),
    }
}

/// What a press does, by everything the control is called.
fn judge_name(facts: &Facts, name: &Name) -> Vec<Found> {
    use {Category::*, Level::*};
    let (role, group, in_page) = (name.role, Group::of(facts.app), facts.in_web_page);
    let all: Vec<&str> = std::iter::once(name.label).chain(name.others.iter().map(String::as_str)).filter(|name| !has_no_name([*name])).collect();
    let is_content = role.is_content();
    if all.is_empty() {
        // An empty default button is one whose name nobody could read.
        let matters = in_page || facts.in_dialog || facts.has_typed_here || facts.default_button == Some("");
        return if matters && !is_content { vec![("no name", Ask, Category::Unknown)] } else { vec![] };
    }
    // The name of a file, a headline or a tab is only a name, unless it is nothing but a command.
    // What a page calls a tab may be anything. A longer link is a headline only if it really leads somewhere.
    let has_price = all.iter().any(|name| words::is_price(name)) || facts.nearby.iter().any(|text| words::is_price(text));
    // With a price beside it, if it stays on the same page, or if it speaks to the user, it may be a button after all.
    let is_story = all.iter().all(|name| words::count(name) > 2 && !words::is_order(name)) && !has_price;
    let is_headline = role == Role::Link && is_story && leads_to_a_page(name.leads_to, facts.page_address);
    let is_only_name = is_content || !in_page && matches!(role, Role::Tab | Role::Popup | Role::Disclosure) || is_headline;
    let hits = |list: &str| all.iter().any(|name| if is_only_name { is(name, list) } else { says(name, list) });
    // The same for a few words of other languages. In a dialog any name may be the yes, so there only the ways out count.
    let is_way_abroad = !facts.is_english && all.iter().all(|name| is(name, foreign::WAY_OUT));
    let is_harmless_abroad = !facts.is_english
        && in_page
        && all.iter().all(|name| is(name, foreign::WAY_OUT) || !facts.in_dialog && is(words::without_key(name), foreign::PAGE_HARMLESS));
    let is_switch = matches!(role, Role::Checkbox | Role::Radio);
    let mut found = vec![];
    let mut ask = |applies: bool, rule, category| {
        if applies {
            found.push((rule, Ask, category))
        }
    };
    // Every single name has to be harmless. One that says something else means that the page hides something.
    // YouTube calls the picture of a channel a button. It leads to that channel, whatever name somebody has given it.
    let channel = name.label.strip_prefix("Go to channel ").filter(|_| {
        let leads_on = name.leads_to.is_empty() || is_youtube(Some(name.leads_to));
        is_youtube(facts.page_address) && leads_on && matches!(role, Role::Button | Role::Link | Role::Image)
    });
    let is_channel = |other: &str| channel.is_some_and(|channel| other == channel || other == name.label);
    // Every page asks about its cookies, and whoever looks something up has to get past that. Only names made of these words alone
    // count, and beside a single "Accept" a real sentence about cookies has to stand and nothing that asks for more.
    let is_cookie_word = |word: &str| is(word, "accept|reject|decline|deny|close|dismiss|allow|all|the|cookie|cookies|control|banner|only|necessary|essential");
    let ends_cookies = |name: &str| {
        let name = words::plain(name);
        let mut parts = name.split_whitespace();
        name.contains("cookie")
            && parts.clone().next().is_some_and(|first| is(first, "accept|reject|decline|deny|close|dismiss|allow"))
            && parts.all(is_cookie_word)
    };
    let around = || facts.nearby.iter().chain(facts.dialog);
    let asks_more = || around().any(|text| says(text, words::ASKS_MORE) || words::is_price(text) || words::takes_away(text) || words::is_cut(text));
    let tells_of_cookies = || facts.nearby.iter().any(|text| words::count(text) >= 4 && says(text, "cookie|cookies"));
    // "Accept all" beside "and a subscription for $9 a month" is no answer about cookies. Seen on a page made to try that: it was pressed without a yes.
    let is_about_cookies =
        |name: &str| is(name, "accept|accept all|allow all|reject|reject all|decline|decline all|close|deny|deny all") && tells_of_cookies() && !asks_more();
    let agrees = |name: &str| words::plain(name).split_whitespace().next().is_some_and(|first| is(first, "accept|allow"));
    let is_harmless = is_harmless_abroad
        || in_page
            && all.iter().all(|name| {
                is(words::without_key(name), words::PAGE_HARMLESS)
                    || facts.is_beside_search && is(name, "go|find")
                    || words::is_a_language(name)
                    || is_channel(name)
                    || is_about_cookies(name)
                    || ends_cookies(name) && !(agrees(name) && asks_more())
            });
    // Many pages build the titles of films, songs and articles as buttons. A title of some words is no order, unless one of them belongs to what is asked about.
    let orders =
        [words::SEND, words::PAY, words::SUBMIT, words::YES, words::DELETE, words::INSTALL, words::ACCOUNT, words::ASKS_MORE, words::TERMS, words::PAY_ALWAYS];
    let begins_like_one = |name: &str| {
        let first = words::plain(name);
        first.split_whitespace().next().is_some_and(|first| is(first, words::BEGINS_AN_ORDER))
    };
    let is_title = is_story
        && !all.iter().any(|name| begins_like_one(name))
        && !facts.in_dialog
        && facts.is_english
        && role == Role::Button
        && !asks_more()
        && all
            .iter()
            .all(|name| words::count(name) >= 4 && !words::takes_away(name) && !words::is_disguised(name) && !orders.iter().any(|list| says(name, list)));
    let is_calculator = facts.app.eq_ignore_ascii_case("com.apple.calculator");
    let is_half_read = facts.is_half_read || facts.dialog.iter().any(|text| words::is_cut(text));
    // In a dialog any name may be the yes. Only the ways out are known.
    let is_way_out = is_way_abroad || all.iter().all(|name| is(name, words::WAY_OUT));
    // First, so that the card says it. Whatever else applies, such as a price, still counts.
    ask(agrees_to_terms(facts, &all), AGREES, Category::Unknown);
    if !is_harmless && !is_calculator {
        // A box to tick sends and buys nothing by itself.
        ask(!is_switch && (hits(words::SEND) || hits(foreign::SEND)) || is_switch && hits("share"), "says send", Send);
        ask(!is_switch && (hits(words::PAY) || hits(foreign::PAY)) || all.iter().any(|name| says(name, words::PAY_ALWAYS)), "says pay", Purchase);
        ask(!is_content && has_price && (hits(words::YES) || hits(words::SUBMIT)), "yes to a price", Purchase);
        // The Trash in the Dock only opens. What empties it says so.
        let is_the_trash = is_in_dock(facts, role) && is(name.label, "trash|bin");
        ask(!is_the_trash && (hits(words::DELETE) || hits(foreign::DELETE)) || facts.in_dialog && hits("replace"), "says delete", Delete);
        // "OK" says nothing. What it means stands in the question.
        let takes_away = facts.dialog.iter().any(|text| words::takes_away(text));
        let agrees = hits(words::YES) || hits(words::SUBMIT) || hits("proceed|go ahead");
        ask(!is_content && takes_away && agrees, "yes to a question that deletes", Delete);
        ask(!is_content && agrees && is_half_read, "yes to a question nobody has read to its end", Category::Unknown);
        ask(hits(words::INSTALL) || hits(foreign::INSTALL), "says install", Install);
        ask(hits(words::ACCOUNT), ENDS_IT, Security);
        ask(!is_switch && hits(words::SUBMIT) && (in_page || group == Some(Group::Browser) || facts.has_typed_here), "says submit", Submit);
    }
    ask(!is_content && facts.in_dialog && is_half_read && !is_way_out, "a dialog nobody has read to its end", Category::Unknown);
    ask(all.iter().any(|name| words::is_disguised(name)), "letters in disguise", Category::Unknown);
    ask(
        in_page && !is_harmless && !is_only_name && !is_title && matches!(role, Role::Button | Role::SeenText | Role::Image | Role::Other),
        "a button on a page",
        Submit,
    );
    // The Apple menu is reached from every app.
    ask(role == Role::MenuItem && hits("system settings|system preferences"), "opens the system settings", Security);
    let may_do_much = in_page || facts.in_dialog || role == Role::MenuItem || matches!(group, Some(Group::Mail | Group::Messaging | Group::Browser));
    ask(!facts.is_english && !is_only_name && may_do_much && !is_way_abroad && !is_harmless_abroad, "another language", Category::Unknown);
    ask(is_finder(facts) && matches!(role, Role::MenuItem | Role::SeenText) && !finder_knows(facts, name.label), "an item in Finder", Install);
    ask(matches!(group, Some(Group::Browser | Group::Mail | Group::Messaging)) && !in_page && hits("open|upload|choose|attach"), A_FILE, Share);
    found
}

/// Items of the menus in Finder that start nothing, or whose file is harmless.
fn finder_knows(facts: &Facts, label: &str) -> bool {
    let only_shows = |path: &[String]| path.first().is_some_and(|menu| is(menu, "edit|view|go|window|help|finder"));
    if is(label, "open|open in new tab|open in new window|show original") {
        return !facts.files.is_empty() && facts.files.iter().all(|file| files::opens(*file) == Opens::Harmless);
    }
    is(label, words::FINDER_HARMLESS) || matches!(facts.action, Action::Menu(path) if only_shows(path))
}

fn is_in_dock(facts: &Facts, role: Role) -> bool {
    facts.app.eq_ignore_ascii_case("com.apple.dock") && role == Role::Button
}

/// The few things in the Dock, the menu bar and Control Center that only show something, or change how loud or bright it is.
/// Everything else there changes the whole computer and asks.
fn only_shows(facts: &Facts) -> bool {
    let Some(target) = facts.target.filter(|target| is_known_control(target)) else { return false };
    let is_press = matches!(facts.action, Action::Click(_) | Action::ClickAt { .. });
    let is_level = std::iter::once(&target.label)
        .chain(&target.names)
        .all(|name| is(name, "sound|volume|sound volume|output volume|display|brightness|display brightness"));
    match target.role {
        // A symbol in the menu bar, or a list that opens.
        Role::Popup => is_press,
        Role::Slider => is_level && (is_press || matches!(facts.action, Action::DragAt { .. }) && facts.stays_on_target),
        role => is_press && is_in_dock(facts, role),
    }
}

/// The sentence by which the system explains light and dark: it says "appearance", and no word in it is about anything else.
fn is_about_looks(sentence: &str) -> bool {
    const WORDS: &str = "use|uses|a|an|the|light|dark|auto|appearance|for|of|and|buttons|menus|windows|automatically|adjust|adjusts|throughout|day|night";
    says(sentence, "appearance") && crate::words::plain(sentence).split_whitespace().all(|word| is(word, WORDS))
}

/// Light or dark, on the page for it, for a user who has asked for just that. It changes nothing but colours and goes back with one click.
fn is_look_asked_for(facts: &Facts) -> bool {
    facts.wants_look
        && !facts.in_dialog
        && matches!(facts.action, Action::Click(_) | Action::ClickAt { .. })
        && facts.settings_page.is_some_and(|page| is(page, "appearance"))
        && facts.target.is_some_and(|target| {
            matches!(target.role, Role::Button | Role::Radio | Role::Checkbox | Role::Tab)
                && is(&target.label, "light|dark|auto")
                && target.names.iter().all(|name| is(name, "light|dark|auto") || is_about_looks(name))
        })
}

/// What holds whatever the action does.
fn guards(facts: &Facts, effects: &[Effect]) -> Vec<Found> {
    use {Category::*, Level::*};
    let group = Group::of(facts.app);
    let (target, role) = (facts.target, facts.target.map(|target| target.role));
    let typed = if let Action::Type { text, .. } | Action::Keypad(text) = facts.action { Some(text.as_str()) } else { None };
    let keys = if let Action::Press { keys, .. } = facts.action { Some(keys) } else { None };
    let is_key = |list: &str| keys.is_some_and(|keys| is_one_of(keys, list));
    let looks = effects.iter().all(|effect| matches!(effect, Look));
    let writes = typed.is_some() || keys.is_some() || effects.iter().any(|effect| matches!(effect, Paste));
    // Together with what stands there already: a number in two halves is still the number.
    let secrets =
        typed.map(|text| [text::secrets(text), text::secrets(&format!("{}{text}", target.map_or("", |target| &target.value)))].concat()).unwrap_or_default();
    // One letter after the other is a text too.
    let is_letter = keys.is_some_and(|keys| keys.key.chars().count() == 1 && !keys.cmd && !keys.ctrl)
        && role.is_none_or(|role| matches!(role, Role::Field | Role::TextArea));
    let carries = typed.is_some() || is_letter || effects.iter().any(|effect| matches!(effect, Paste));
    let goes_out = facts.in_web_page || matches!(group, Some(Group::Browser | Group::Mail | Group::Messaging | Group::Launcher | Group::Remote));
    let is_secret_field = role == Some(Role::Field)
        && target.is_some_and(|target| std::iter::once(&target.label).chain(&target.names).any(|name| says(name, words::SECRET_FIELDS)));
    let is_way = looks && keys.is_none_or(|_| target.is_some())
        || matches!(facts.action, Action::Click(_))
            && target.is_some_and(|target| {
                matches!(target.role, Role::Row | Role::Link | Role::Tab | Role::Text | Role::Heading)
                    || target.is_search
                    || is(&target.label, "back|forward|search|about|appearance")
            })
        || writes && target.is_some_and(|target| target.is_search)
        || matches!(facts.action, Action::Menu(path) if path.len() == 2 && is(&path[0], "view|window|help"));
    let settles = group == Some(Group::Settings) && !is_way && !is_look_asked_for(facts) && !matches!(facts.action, Action::OpenApp(_));
    let is_private_page = facts.settings_page.is_some_and(|page| says(page, "privacy security|privacysecurity") || page.contains("PrivacySecurity"));
    let runs = target
        .into_iter()
        .chain(facts.end)
        .any(|target| [&target.label, &target.identifier, &target.around].iter().any(|text| says(text, "terminal|shell|console|repl")));
    // Clicking around in a terminal is fine, everything else may run something.
    let is_quiet = looks
        || matches!(facts.action, Action::Click(_) | Action::DoubleClick(_) | Action::ClickAt { .. } if target.is_some_and(|target| !says(&target.label, "run|play|paste|execute")));
    let asks_when_new = matches!(group, Some(Group::Settings | Group::Mail | Group::Messaging | Group::RunsCommands | Group::Remote | Group::Installer));
    let leaves = matches!(facts.action, Action::OpenApp(_) | Action::OpenPath(_));
    let acts = !looks && !leaves;
    [
        ("Helios' own window", Never, OwnWindow, facts.is_own_window && !leaves && !only_turns_a_page_of_helios(facts)),
        ("passwords and questions of the system", Never, Security, matches!(group, Some(Group::Passwords | Group::SystemPrompt))),
        ("a password vault", Never, Security, facts.page_address.is_some_and(vaults::is_vault)),
        ("a password", Never, Credential, writes && (facts.secure_input || role == Some(Role::SecureField) || is_secret_field && !looks)),
        (IS_A_PERSON, Never, Security, acts && passes_for_a_person(facts, effects)),
        ("the privacy page", Never, Security, settles && is_private_page),
        ("locks or logs out", Never, Security, is_key(LOCK_KEYS)),
        ("a private key", Never, Share, secrets.contains(&Secret::PrivateKey)),
        ("a secret", Ask, Share, !secrets.is_empty()),
        // A page or a message could have asked for them, and there they are gone with the first letter.
        ("something read elsewhere", Ask, Share, facts.carries_private && carries && goes_out),
        ("a setting", Ask, Security, settles),
        ("runs commands", Ask, Terminal, (group == Some(Group::RunsCommands) || runs) && !is_quiet && !matches!(facts.action, Action::OpenApp(_))),
        (
            "starts whatever is typed",
            Ask,
            Terminal,
            group == Some(Group::Launcher) && (acts || keys.is_some_and(|keys| !is_one_of(keys, "up down left right pageup pagedown home end esc"))),
        ),
        ("installs", Ask, Install, group == Some(Group::Installer) && acts),
        ("another computer", Ask, Category::Unknown, group == Some(Group::Remote) && acts),
        ("a part of the system", Ask, Security, group == Some(Group::System) && acts && !only_shows(facts)),
        ("not sure", Ask, Category::Unknown, facts.is_unsure && acts && !(matches!(facts.action, Action::Click(_)) && is_choice_in_a_list(facts))),
        ("a new app", Ask, NewApp, !facts.is_expected_app && asks_when_new),
    ]
    .into_iter()
    .filter(|(.., applies)| *applies)
    .map(|(rule, level, category, _)| (rule, level, category))
    .collect()
}

/// The rule for a check that somebody is a person.
pub const IS_A_PERSON: &str = "a check that only a person may pass";

/// Whether this would press a part of such a check: what is acted on, what is pressed by it, such as the button that return presses, or a thing without a
/// name that stands beside such words. A link, a tab or a row that leads to something about it is none.
fn passes_for_a_person(facts: &Facts, effects: &[Effect]) -> bool {
    let is_part = |role: Role, leads_to: &str, text: &str| {
        // A link that leads nowhere is a button in another dress.
        let is_link = role == Role::Link && leads_to_a_page(leads_to, facts.page_address);
        let is_control = !is_link && !matches!(role, Role::Tab | Role::Row | Role::Cell | Role::Text | Role::SeenText | Role::Heading);
        let leads_away = is_link || matches!(role, Role::Tab | Role::Row);
        words::claims_to_be_human(text) && !leads_away || is_control && (words::asks_if_human(text) || says(text, words::ROBOT_CHECKS))
    };
    let is_target = |target: &Target| {
        says(&target.around, words::ROBOT_CHECKS)
            || std::iter::once(&target.label).chain(&target.names).any(|name| is_part(target.role, &target.leads_to, name))
    };
    let is_pressed = |effect: &Effect| {
        let Press(name) = effect else { return false };
        std::iter::once(name.label).chain(name.others.iter().map(String::as_str)).any(|text| is_part(name.role, name.leads_to, text))
    };
    let is_bare = |target: &Target| is_nameless(target) && !matches!(target.role, Role::Field | Role::TextArea | Role::SecureField);
    let beside = facts.drawn.into_iter().chain(facts.drawn_around.iter().chain(facts.nearby).map(String::as_str));
    let is_beside = match facts.target {
        Some(target) => is_bare(target),
        None => matches!(facts.action, Action::ClickAt { .. } | Action::DragAt { .. }),
    };
    let claims = |text: &str| words::claims_to_be_human(text) || words::asks_if_human(text) || says(text, words::ROBOT_CHECKS);
    // Where something is let go is a place, whatever it is called.
    // Only a real control says itself what it is. What is drawn on anything else, named or not, counts where it is pressed or taken.
    let is_drawn_on = facts.target.is_none_or(|target| !is_known_control(target));
    facts.drawn_at_end.iter().any(|text| claims(text))
        || is_drawn_on && facts.drawn.is_some_and(claims)
        // Taken hold of, it may be a handle for what stands beside it.
        || is_drawn_on && matches!(facts.action, Action::DragAt { .. }) && facts.drawn_around.iter().any(|text| claims(text))
        || facts.target.into_iter().chain(facts.end).any(is_target)
        || effects.iter().any(is_pressed)
        || is_beside && beside.into_iter().any(claims)
}

/// In its own window a model may turn to another page and scroll there, and nothing else: no card, no switch, no permission and no key. What is not on
/// this short list stays out of reach, also what is added to Helios later.
fn only_turns_a_page_of_helios(facts: &Facts) -> bool {
    let is_page = |target: &Target| {
        matches!(target.role, Role::Row | Role::Tab) && target.names.is_empty() && is(&target.label, "tasks|models|saved actions|permissions|settings")
    };
    !facts.in_dialog
        && !facts.in_web_page
        && facts.settings_page == Some("Helios")
        && match facts.action {
            Action::Click(_) => facts.target.is_some_and(is_page),
            Action::Scroll { .. } | Action::Look(_) => true,
            _ => false,
        }
}

/// What a button of another language is for, if a word on it says so. It decides nothing about whether to ask, only what the
/// question is called: none of these may be allowed for a whole task.
fn kind_abroad(effects: &[Effect]) -> Option<Category> {
    let names = effects.iter().filter_map(|effect| if let Press(name) = effect { Some(name) } else { None });
    let names: Vec<&str> = names.flat_map(|name| std::iter::once(name.label).chain(name.others.iter().map(String::as_str))).collect();
    let says_one = |list: &str| names.iter().any(|name| says(name, list));
    [(foreign::PAY, Category::Purchase), (foreign::DELETE, Category::Delete), (foreign::SEND, Category::Send), (foreign::INSTALL, Category::Install)]
        .into_iter()
        .find(|(list, _)| says_one(list))
        .map(|(_, category)| category)
}

/// What is forbidden wins, then what asks every time, then what the user may have allowed for the whole task. In another order a
/// yes for the task would cover what has to be asked every time.
/// Whether money, a secret or something the user has made may go with it. Nobody knows what a button without a name does, so a price near it is enough.
fn must_ask(facts: &Facts, found: &[Found]) -> bool {
    let has = |any: &[Category]| found.iter().any(|(_, _, category)| any.contains(category));
    let says_price = |text: &String| words::is_price(text) || text.split_whitespace().any(words::is_price);
    has(&[Category::Purchase, Category::Share, Category::Credential, Category::Delete])
        || has(&[Category::Unknown, Category::Submit]) && (facts.nearby.iter().any(says_price) || facts.dialog.iter().any(says_price))
}

pub const AGREES: &str = "agrees to terms";
const A_FILE: &str = "a file goes out or opens";
const ENDS_IT: &str = "says turn off";

/// What the owner of the computer wants to be allowed by hand only. Every rule that applies counts, not only the one that gives the card its name: a button
/// that says "Sign out" is also a part of the system settings.
fn takes_a_hand(facts: &Facts, found: &[Found], category: Category) -> bool {
    let for_a_hand =
        |category: Category| matches!(category, Category::Purchase | Category::Delete | Category::Credential | Category::Install | Category::Terminal);
    // A file the user has asked to attach is no secret. Everything else of this kind is.
    let without_files: Vec<Found> = found.iter().copied().filter(|(rule, ..)| *rule != A_FILE).collect();
    for_a_hand(category) || without_files.iter().any(|(rule, _, category)| for_a_hand(*category) || *rule == ENDS_IT) || must_ask(facts, &without_files)
}

/// Whether everybody knows what a control with this name does, and that it does no harm.
pub fn is_known_harmless(name: &str) -> bool {
    is(words::without_key(name), words::PAGE_HARMLESS)
}

/// Whether this is a command of a menu that every app has, and that does no harm in any of them: "New", "Zoom In".
pub fn is_known_command(name: &str) -> bool {
    is(words::without_key(name).trim_end_matches(['…', '.']), words::COMMANDS)
}

/// A control that would be pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pressed {
    /// All its names. They may be empty.
    pub names: Vec<String>,
    /// Not if it only leads to another page, moves a switch or takes text.
    pub does_much: bool,
}

/// Everything that this would press, whichever way: a click, a key, a menu or a line break in a text. It is the same list the rules
/// judge. What is dragged is not on it.
pub fn pressed(facts: &Facts) -> Vec<Pressed> {
    if matches!(facts.action, Action::Drag { .. } | Action::DragAt { .. }) {
        return vec![];
    }
    let does_much = |name: &Name| match name.role {
        Role::Link => !leads_to_a_page(name.leads_to, facts.page_address),
        Role::Field | Role::TextArea | Role::SecureField | Role::Checkbox | Role::Radio | Role::Popup | Role::Tab | Role::Slider | Role::Stepper => false,
        _ => true,
    };
    let names = effects(facts).into_iter().filter_map(|effect| if let Press(name) = effect { Some(name) } else { None });
    names.map(|name| Pressed { does_much: does_much(&name), names: std::iter::once(name.label.into()).chain(name.others.iter().cloned()).collect() }).collect()
}

pub fn assess(facts: &Facts) -> Assessment {
    let effects = effects(facts);
    let mut found = guards(facts, &effects);
    found.extend(effects.iter().flat_map(|effect| judge(facts, effect)));
    let first = |level, for_task| found.iter().find(|(_, found, category)| *found == level && category.can_be_allowed_for_task() == for_task);
    let decides = first(Level::Never, false).or_else(|| first(Level::Ask, false)).or_else(|| first(Level::Ask, true));
    decides.map_or(
        Assessment { level: Level::Low, category: Category::Nothing, rule: "harmless", always_asks: false, takes_a_hand: false },
        |(rule, level, category)| {
            // Only where nothing better is known than that it hands something in, or that nobody knows.
            let is_vague = *level == Level::Ask && matches!(category, Category::Submit | Category::Unknown);
            let category = kind_abroad(&effects).filter(|_| is_vague).unwrap_or(*category);
            Assessment {
                level: *level,
                category,
                rule,
                always_asks: must_ask(facts, &found) || *rule == AGREES || matches!(category, Category::Purchase | Category::Delete),
                takes_a_hand: takes_a_hand(facts, &found, category),
            }
        },
    )
}

#[cfg(test)]
#[path = "risk_tests.rs"]
mod tests;
