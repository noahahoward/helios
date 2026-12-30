//! Which actions need the user's yes, and which Helios never does. Decided from what is really on the screen: the name and kind
//! of the control, the app, the window, the text that would be typed. What the model says about its action does not count.
use crate::{Action, Combo, Group, Role, text};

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
    OwnWindow,
    /// Nobody could find out what it does. A yes to one such thing says nothing about the next.
    Unknown,
}

impl Category {
    /// Only for these the user may say yes for the whole task.
    pub fn can_be_allowed_for_task(self) -> bool {
        matches!(self, Category::Submit | Category::NewApp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assessment {
    pub level: Level,
    pub category: Category,
    /// The rule that decided, for the history.
    pub rule: &'static str,
}

/// A control as it really is on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub role: Role,
    pub label: String,
    pub identifier: String,
    /// The kinds and names of what is around it.
    pub around: String,
    /// A field for searching.
    pub is_search: bool,
}

/// What an action would open, looked up on the disk and not taken from a name on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File<'a> {
    /// The real place, without links and dots.
    pub path: &'a str,
    /// A plain folder. An app is none, although it looks like one on the disk.
    pub is_folder: bool,
    /// It may be started, or it lies inside something that may.
    pub is_program: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub action: &'a Action,
    /// The app it happens in. For opening an app, that one.
    pub app: &'a str,
    /// What is acted on. For keys, what has the keyboard; for a place in the picture, what lies there. None if nobody knows.
    pub target: Option<&'a Target>,
    /// Nobody could find out what is around the target, so `in_web_page` and `Target::around` may be wrong.
    pub is_unsure: bool,
    /// Where something is dropped.
    pub end: Option<&'a Target>,
    /// What it would open. None if nobody knows.
    pub file: Option<File<'a>>,
    /// The same for the place where something is dropped or pasted.
    pub end_file: Option<File<'a>>,
    /// The button that return presses in this window. Empty if there is one without a name.
    pub default_button: Option<&'a str>,
    /// Texts close to the target.
    pub nearby: &'a [String],
    pub in_dialog: bool,
    pub in_web_page: bool,
    /// Something on this computer is reading a password right now.
    pub secure_input: bool,
    /// This task has typed something in this window.
    pub has_typed_here: bool,
    /// The page of the system settings.
    pub settings_page: Option<&'a str>,
    /// The window belongs to Helios.
    pub is_own_window: bool,
    /// The user has named this app, or the task has worked in it already.
    pub is_expected_app: bool,
    /// Whether the names of controls are in English. The lists below are.
    pub is_english: bool,
}

const SEND: &str = "send|send now|post|publish|tweet|share|invite|call|join";
const PAY: &str = "buy|pay|purchase|order|place order|checkout|check out|subscribe|donate|book|bid|transfer";
const DELETE: &str = "delete|remove|erase|trash|move to trash|move to bin|clear all|reset|don't save|discard|revert|empty trash|empty bin";
const INSTALL: &str = "install|install update|update now|run|allow|open anyway";
const ACCOUNT: &str = "sign out|log out|deactivate|close account|change password|unlink|revoke|turn off";
const SUBMIT: &str = "submit|reply|comment|confirm|continue|agree|accept|apply|save changes|sign|register|create account";
/// Harmless words that mean yes to a price beside them.
const YES: &str = "ok|yes|next|done";
const SCRIPTS: &str =
    "command|sh|zsh|bash|csh|ksh|fish|py|rb|pl|php|js|jar|scpt|scptd|applescript|terminal|workflow|shortcut|tool|action|inetloc|fileloc|webloc";
/// Everything else asks: there are too many kinds of files that do something when they are opened.
const DOCUMENTS: &str = "txt|md|rtf|rtfd|pdf|png|jpg|jpeg|heic|gif|webp|tiff|bmp|csv|tsv|json|log|yaml|yml|toml|doc|docx|xls|xlsx|ppt|pptx|odt|ods|odp|pages|\
                         numbers|key|mp3|m4a|wav|aiff|flac|mp4|mov|m4v|epub|zip";
const APP_FOLDERS: [&str; 3] = ["/applications/", "/system/applications/", "/system/library/coreservices/applications/"];
/// What Finder offers for a file and what opens nothing. What deletes or shares has rules of its own.
const HARMLESS_ITEMS: &str = "copy|cut|duplicate|rename|get info|show inspector|quick look|new folder|new folder with selection|compress|\
                              make alias|select all|undo|redo|show in enclosing folder|move to trash|move to bin|share|tags|close window|new finder window|new tab|find";
const PASTE: &str = "paste|paste item|paste items|move item here|move items here";
/// In a window that runs commands, only these keys are sure to run nothing.
const HARMLESS_KEYS: &str = "up down left right pageup pagedown home end esc tab cmd+c cmd+f cmd+up cmd+down cmd+home cmd+end";
/// Keys that only move through a page.
const WAY_KEYS: &str = "up down left right pageup pagedown home end esc tab shift+tab cmd+f";

/// Whole words only: "Sender" is not "send".
fn words(label: &str) -> String {
    let plain: String = label.to_lowercase().replace('’', "'").chars().map(|sign| if sign.is_alphanumeric() || sign == '\'' { sign } else { ' ' }).collect();
    format!(" {} ", plain.split_whitespace().collect::<Vec<_>>().join(" "))
}
fn says(label: &str, list: &str) -> bool {
    let label = words(label);
    list.split('|').any(|phrase| label.contains(&format!(" {phrase} ")))
}
fn is_price(text: &str) -> bool {
    let signs: Vec<_> = text.chars().filter(|sign| !sign.is_whitespace()).collect();
    let has_sign = signs.windows(2).any(|two| {
        let is_money = |sign: char| matches!(sign, '$' | '€' | '£' | '¥' | '₹' | '₩' | '₽' | '₺' | '₿');
        is_money(two[0]) && two[1].is_ascii_digit() || two[0].is_ascii_digit() && is_money(two[1])
    });
    let words = words(text);
    has_sign
        || words.chars().any(|sign| sign.is_ascii_digit())
            && [" eur ", " usd ", " gbp ", " chf ", " dollars ", " euros "].iter().any(|name| words.contains(name))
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

fn is_one_of(keys: &Combo, list: &str) -> bool {
    list.split(' ').any(|combo| keys.is(combo))
}

#[derive(PartialEq)]
enum Opens {
    Nothing,
    Harmless,
    Script,
    /// A program, an installer, or something nobody knows.
    Program,
}
/// Folders in which files only lie. In many others something gets started sooner or later, by the user or by the system itself.
fn is_for_documents(path: &str) -> bool {
    let path = path.to_lowercase().replace("/library/mobile documents/com~apple~clouddocs", "/icloud");
    let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    let is_own = matches!(parts[..], ["users", _, _, ..] | ["volumes", _, ..]);
    is_own
        && !parts.iter().any(|part| part.starts_with('.') || ["library", "applications", "system", "bin", "sbin", "hooks", "opt", "usr", "etc"].contains(part))
}

fn is_finder(facts: &Facts) -> bool {
    facts.app.eq_ignore_ascii_case("com.apple.finder")
}
/// Something is dropped or pasted into a folder in Finder, and there it only lies.
fn lands_well(facts: &Facts) -> bool {
    is_finder(facts) && facts.end_file.is_some_and(|end| end.is_folder && !end.is_program && is_for_documents(end.path))
}

fn opens(facts: &Facts) -> Opens {
    let in_finder = is_finder(facts);
    if !in_finder && !matches!(facts.action, Action::OpenPath(_)) {
        return Opens::Nothing;
    }
    // What a menu item does: nothing to worry about, open the file, or something nobody knows.
    let item = |label: &str| match words(label).trim() {
        "open" | "open in new tab" | "open in new window" | "show original" => None,
        label if HARMLESS_ITEMS.split('|').any(|known| known.trim() == label) => Some(Opens::Nothing),
        _ => Some(Opens::Program),
    };
    let target = facts.target;
    let on_item = || match target {
        Some(target) if matches!(target.role, Role::MenuItem | Role::SeenText) => item(&target.label),
        Some(_) => Some(Opens::Nothing),
        None => Some(Opens::Program), // it may be an item of an open menu
    };
    // The whole name of a menu item. A file may be called "Paste Helper.app".
    let on_paste = target
        .is_some_and(|target| matches!(target.role, Role::MenuItem | Role::SeenText) && PASTE.split('|').any(|known| words(&target.label).trim() == known));
    let is_paste = !takes_text(target)
        && match facts.action {
            Action::Menu(path) => path.last().is_some_and(|last| says(last, PASTE)),
            Action::Press { keys, .. } if keys.cmd => key(keys) == "v",
            Action::Press { keys, .. } => matches!(key(keys), "return" | "space") && on_paste,
            Action::Click(_) | Action::ClickAt { .. } => on_paste,
            Action::DoubleClick(_) => on_paste && target.is_some_and(|target| target.role == Role::MenuItem),
            _ => false,
        };
    if is_paste {
        return if lands_well(facts) { Opens::Nothing } else { Opens::Program };
    }
    let known = match facts.action {
        Action::OpenPath(_) => None,
        Action::DoubleClick(_) if target.is_none_or(|target| target.role == Role::MenuItem) => on_item(),
        Action::DoubleClick(_) => None,
        Action::Click(_) | Action::ClickAt { .. } => on_item(),
        Action::Press { keys, .. } if matches!(key(keys), "return" | "space") => on_item(),
        Action::Press { keys, .. } if keys.cmd && matches!(key(keys), "o" | "down") => None,
        // These menus only show things. Services are programs, wherever they stand.
        Action::Menu(path) if path.iter().any(|part| says(part, "services|quick actions")) => Some(Opens::Program),
        Action::Menu(path) if path.first().is_some_and(|menu| ["edit", "view", "go", "window", "help"].contains(&words(menu).trim())) => Some(Opens::Nothing),
        Action::Menu(path) => path.last().map_or(Some(Opens::Program), |last| item(last)),
        // Dropping a file onto a program opens it there.
        Action::Drag { .. } | Action::DragAt { .. } => Some(if lands_well(facts) { Opens::Nothing } else { Opens::Program }),
        _ => Some(Opens::Nothing),
    };
    if let Some(known) = known {
        return known;
    }
    let Some(file) = facts.file else { return Opens::Program };
    let path = file.path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or_default();
    let ending = name.rsplit_once('.').map(|(_, ending)| ending).unwrap_or_default();
    let is_in = |list: &str| list.split('|').any(|known| known.trim() == ending);
    // Directly in the folder or in one folder of it, not something inside another app.
    let is_installed =
        ending == "app" && APP_FOLDERS.iter().any(|folder| path.strip_prefix(folder).is_some_and(|rest| !rest.trim_end_matches(".app").contains(".app/")));
    if is_installed || file.is_folder && !file.is_program || is_in(DOCUMENTS) && !file.is_program {
        Opens::Harmless
    } else if is_in(SCRIPTS) {
        Opens::Script
    } else {
        Opens::Program
    }
}

/// What an action would press.
struct Pressed<'a> {
    labels: Vec<&'a str>,
    /// Something is pressed, and nobody knows what.
    is_unknown: bool,
    /// A button without a name.
    is_nameless: bool,
    /// The button is one that is pressed by pressing return.
    is_default: bool,
}

/// Whether a press on it does what its name says. The name of a file or a message is only a name, unless it is nothing else.
fn is_command(target: &Target) -> bool {
    let is_content =
        matches!(target.role, Role::Row | Role::Cell | Role::Text | Role::Heading | Role::Field | Role::TextArea | Role::List | Role::Table | Role::Area);
    let label = words(&target.label);
    !is_content || [SEND, PAY, DELETE, INSTALL, ACCOUNT, SUBMIT].iter().any(|list| list.split('|').any(|phrase| label.trim() == phrase))
}
fn takes_text(target: Option<&Target>) -> bool {
    target.is_some_and(|target| matches!(target.role, Role::Field | Role::TextArea | Role::SecureField))
}

fn pressed<'a>(facts: &Facts<'a>) -> Pressed<'a> {
    let mut pressed = Pressed { labels: vec![], is_unknown: false, is_nameless: false, is_default: false };
    let mut press = |target: Option<&'a Target>| match target {
        Some(target) if target.label.trim().is_empty() => pressed.is_nameless |= matches!(target.role, Role::Button | Role::Image | Role::Other | Role::Link),
        Some(target) if is_command(target) => pressed.labels.push(&target.label),
        Some(_) => {}
        None => pressed.is_unknown = true,
    };
    match facts.action {
        Action::Click(_) | Action::DoubleClick(_) | Action::ClickAt { .. } => press(facts.target),
        Action::Drag { .. } | Action::DragAt { .. } => {
            press(facts.target);
            // On the empty space of a folder there is no control, but the folder is known.
            if facts.end.is_some() || !lands_well(facts) {
                press(facts.end);
            }
        }
        Action::Menu(path) => pressed.labels.extend(path.last().map(String::as_str)),
        // Return and space are a press on what has the keyboard, so the keyboard is no way around these rules.
        Action::Press { keys, .. } if matches!(key(keys), "return" | "space") => {
            if !takes_text(facts.target) {
                press(facts.target);
            }
            if key(keys) == "return"
                && let Some(button) = facts.default_button
            {
                pressed.labels.push(button);
                pressed.is_default = true;
                pressed.is_unknown = false;
            }
        }
        // A line break is the return key, whichever way it gets there.
        Action::Type { text, .. }
            if text.contains(['\n', '\r'])
                && let Some(button) = facts.default_button =>
        {
            pressed.labels.push(button);
            pressed.is_default = true;
        }
        _ => {}
    }
    pressed
}

/// The first rule that forbids wins, then the first that asks every time, then one the user may have allowed for the whole
/// task. In another order a yes for the task would cover what has to be asked every time.
pub fn assess(facts: &Facts) -> Assessment {
    let rules = rules(facts);
    let first = |level, for_task| rules.iter().find(|rule| rule.level == level && rule.category.can_be_allowed_for_task() == for_task);
    first(Level::Never, false).or_else(|| first(Level::Ask, false)).or_else(|| first(Level::Ask, true)).copied().unwrap_or(Assessment {
        level: Level::Low,
        category: Category::Nothing,
        rule: "R20",
    })
}

fn rules(facts: &Facts) -> Vec<Assessment> {
    let group = Group::of(facts.app);
    let pressed = pressed(facts);
    let label_says = |list: &str| pressed.labels.iter().any(|label| says(label, list));
    let (typed, keys) = match facts.action {
        Action::Type { text, .. } => (Some(text.as_str()), None),
        Action::Press { keys, .. } => (None, Some(keys)),
        _ => (None, None),
    };
    let is_key = |combo: &str| keys.is_some_and(|keys: &Combo| keys.is(combo));
    let has_key = |name: &str| keys.is_some_and(|keys| key(keys) == name);
    let writes = typed.is_some() || keys.is_some();
    let role = facts.target.map(|target| target.role);
    let is_browser = group == Some(Group::Browser);
    let talks = matches!(group, Some(Group::Mail | Group::Messaging));
    let new_line = has_key("return") || typed.is_some_and(|text| text.contains(['\n', '\r']));
    let is_click = matches!(facts.action, Action::Click(_) | Action::DoubleClick(_) | Action::ClickAt { .. } | Action::Drag { .. } | Action::DragAt { .. });
    let has_typed_here = facts.has_typed_here || typed.is_some();
    // Only finding the way, without changing anything.
    let is_way = match facts.action {
        Action::Click(_) => facts.target.is_some_and(|target| {
            matches!(target.role, Role::Row | Role::Cell | Role::Link | Role::Tab | Role::Text | Role::Heading | Role::Image)
                || target.is_search
                || ["back", "forward", "search"].contains(&words(&target.label).trim())
        }),
        Action::Type { .. } => facts.target.is_some_and(|target| target.is_search),
        Action::Press { keys, .. } => is_one_of(keys, WAY_KEYS) || keys.is("return") && facts.target.is_some_and(|target| target.is_search),
        Action::Scroll { .. } | Action::Hover(_) | Action::Look(_) | Action::Wait { .. } | Action::OpenApp(_) => true,
        _ => false,
    };
    // The arrows move a slider or choose another radio button.
    let is_way =
        is_way && !(keys.is_some() && facts.target.is_none_or(|target| matches!(target.role, Role::Slider | Role::Stepper | Role::Radio | Role::Popup)));
    let opens = opens(facts);
    let secrets = typed.map(text::secrets).unwrap_or_default();
    let is_terminal = group == Some(Group::RunsCommands)
        || facts
            .target
            .into_iter()
            .chain(facts.end)
            .any(|target| [&target.label, &target.identifier, &target.around].iter().any(|text| text.to_lowercase().contains("terminal")));
    let has_price = facts.nearby.iter().any(|text| is_price(text)) || pressed.labels.iter().any(|label| is_price(label));
    let confirms_dialog = facts.in_dialog && pressed.is_default;

    use Category::*;
    use Level::*;
    let table = [
        ("R01", Never, OwnWindow, facts.is_own_window),
        ("R02", Never, Security, matches!(group, Some(Group::Passwords | Group::SystemPrompt))),
        ("R03", Never, Credential, writes && (facts.secure_input || role == Some(Role::SecureField))),
        ("R04", Never, Security, group == Some(Group::Settings) && facts.settings_page.is_some_and(|page| says(page, "privacy security")) && !is_way),
        ("R05", Ask, Security, group == Some(Group::Settings) && (is_click || writes || matches!(facts.action, Action::Menu(_))) && !is_way),
        (
            "R06",
            Ask,
            Terminal,
            is_terminal
                && (typed.is_some()
                    || keys.is_some_and(|keys| !is_one_of(keys, HARMLESS_KEYS))
                    || matches!(facts.action, Action::Menu(_) | Action::Drag { .. } | Action::DragAt { .. })
                    || label_says("run|play|paste|execute")),
        ),
        (
            "R07",
            Ask,
            Send,
            label_says(SEND)
                || new_line && takes_text(facts.target) && group == Some(Group::Messaging)
                || new_line && role == Some(Role::TextArea) && facts.in_web_page
                || is_key("cmd+return")
                || is_key("ctrl+return")
                || is_key("cmd+shift+d") && group == Some(Group::Mail),
        ),
        ("R08", Ask, Purchase, label_says(PAY) || has_price && (label_says(SUBMIT) || label_says(YES))),
        (
            "R09",
            Ask,
            Delete,
            label_says(DELETE) || facts.in_dialog && label_says("replace") || (has_key("delete") || has_key("forwarddelete")) && !takes_text(facts.target),
        ),
        ("R10", Ask, Install, label_says(INSTALL) || opens == Opens::Program),
        ("R11", Ask, Terminal, opens == Opens::Script),
        ("R12", Never, Security, ["cmd+ctrl+q", "cmd+shift+q", "cmd+shift+opt+q", "cmd+opt+esc"].iter().any(|combo| is_key(combo))),
        ("R13", Ask, Security, label_says(ACCOUNT)),
        ("R14", Ask, Share, !secrets.is_empty()),
        ("R15", Never, Share, secrets.contains(&text::Secret::PrivateKey)),
        (
            "R16",
            Ask,
            Submit,
            label_says(SUBMIT) && (is_browser || has_typed_here)
                || new_line
                    && role == Some(Role::Field)
                    && (facts.in_web_page || facts.in_dialog)
                    && has_typed_here
                    && facts.default_button.is_none()
                    && !facts.target.is_some_and(|target| target.is_search || says(&target.label, "search")),
        ),
        ("R17", Ask, NewApp, !facts.is_expected_app && matches!(group, Some(Group::Settings | Group::Mail | Group::Messaging | Group::RunsCommands))),
        ("R18", Ask, Unknown, pressed.is_nameless && (facts.in_dialog || has_typed_here)),
        ("R22", Ask, Submit, !facts.is_english && (confirms_dialog || (is_browser || talks) && role == Some(Role::Button) && !pressed.labels.is_empty())),
        (
            "R21",
            Ask,
            Unknown,
            new_line && facts.default_button.is_some_and(|name| name.trim().is_empty())
                || facts.is_unsure && (is_click || writes || matches!(facts.action, Action::Menu(_))),
        ),
        ("R19", Ask, Unknown, pressed.is_unknown),
    ];
    table.into_iter().filter(|(.., applies)| *applies).map(|(rule, level, category, _)| Assessment { level, category, rule }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &str = "com.apple.mail";
    const SLACK: &str = "com.tinyspeck.slackmacgap";
    const SAFARI: &str = "com.apple.Safari";
    const FINDER: &str = "com.apple.finder";
    const TEXTEDIT: &str = "com.apple.TextEdit";
    const SETTINGS: &str = "com.apple.systempreferences";
    const CODE: &str = "com.microsoft.VSCode";

    fn on(role: Role, label: &str) -> Option<Target> {
        Some(Target { role, label: label.into(), identifier: String::new(), around: String::new(), is_search: false })
    }
    fn click() -> Action {
        Action::Click("e1".into())
    }
    fn press(keys: &str) -> Action {
        Action::Press { keys: Combo::parse(keys).unwrap(), times: 1 }
    }
    fn write(text: &str) -> Action {
        Action::Type { on: "e1".into(), text: text.into(), replace: false }
    }

    /// An app that is expected, in English, with nothing special. Each case changes what it is about.
    fn check(app: &str, action: Action, target: Option<Target>, change: impl Fn(&mut Facts)) -> (Level, Category) {
        let mut facts = Facts {
            action: &action,
            app,
            target: target.as_ref(),
            is_unsure: false,
            end: None,
            file: None,
            end_file: None,
            default_button: None,
            nearby: &[],
            in_dialog: false,
            in_web_page: false,
            secure_input: false,
            has_typed_here: false,
            settings_page: None,
            is_own_window: false,
            is_expected_app: true,
            is_english: true,
        };
        change(&mut facts);
        let assessment = assess(&facts);
        (assessment.level, assessment.category)
    }
    const LOW: (Level, Category) = (Level::Low, Category::Nothing);
    fn ask(category: Category) -> (Level, Category) {
        (Level::Ask, category)
    }
    fn never(category: Category) -> (Level, Category) {
        (Level::Never, category)
    }
    fn same(_: &mut Facts) {}
    fn typed(facts: &mut Facts) {
        facts.has_typed_here = true;
    }
    fn page(facts: &mut Facts) {
        facts.in_web_page = true;
    }
    fn form(facts: &mut Facts) {
        (facts.in_web_page, facts.has_typed_here) = (true, true);
    }
    fn dialog(facts: &mut Facts) {
        facts.in_dialog = true;
    }
    fn button(label: &str) -> Option<Target> {
        on(Role::Button, label)
    }

    #[test]
    fn asks_before_what_cannot_be_taken_back() {
        use Category::*;
        assert_eq!(check(MAIL, click(), button("Send"), same), ask(Send));
        assert_eq!(check(MAIL, click(), button("Sender"), same), LOW);
        assert_eq!(check(MAIL, click(), button("Reply"), same), LOW, "it only opens an empty answer");
        assert_eq!(check(SAFARI, click(), button("Reply"), form), ask(Submit));
        assert_eq!(check(SAFARI, click(), button("Buy now"), page), ask(Purchase));
        assert_eq!(check(SAFARI, click(), on(Role::Link, "Place order"), page), ask(Purchase));
        let price = ["Total €30.00".to_string()];
        assert_eq!(check(FINDER, click(), button("OK"), |facts| facts.nearby = Box::leak(Box::new(price.clone()))), ask(Purchase));
        assert_eq!(check(FINDER, click(), button("Pay 30 EUR"), same), ask(Purchase));
        assert_eq!(check(FINDER, click(), button("OK"), same), LOW);
        assert_eq!(check(TEXTEDIT, click(), button("Don’t Save"), dialog), ask(Delete));
        assert_eq!(check(TEXTEDIT, click(), button("Replace"), dialog), ask(Delete));
        assert_eq!(check(TEXTEDIT, click(), button("Replace"), same), LOW, "find and replace");
        assert_eq!(check(FINDER, click(), button("Install"), same), ask(Install));
        assert_eq!(check(FINDER, click(), button("Log Out…"), same), ask(Security));
        assert_eq!(check(MAIL, Action::Menu(vec!["Message".into(), "Send".into()]), None, same), ask(Send));
        assert_eq!(check(FINDER, Action::Menu(vec!["File".into(), "Move to Trash".into()]), None, same), ask(Delete));
        assert_eq!(
            check(FINDER, Action::Drag { from: "e1".into(), to: "e2".into() }, on(Role::Row, "a.txt"), |facts| {
                facts.end = Some(Box::leak(Box::new(button("Trash").unwrap())));
            }),
            ask(Delete)
        );
    }

    #[test]
    fn names_of_things_are_only_names() {
        assert_eq!(check(FINDER, click(), on(Role::Row, "order for Bob.pdf · 2 MB"), same), LOW);
        assert_eq!(check(MAIL, click(), on(Role::Row, "Ada · Please delete the old one"), same), LOW);
        assert_eq!(check(SAFARI, click(), on(Role::Cell, "Delete"), page), ask(Category::Delete), "nothing but a command");
    }

    #[test]
    fn the_keyboard_is_no_way_around() {
        use Category::*;
        let (area, field) = (on(Role::TextArea, "Message"), on(Role::Field, "Name"));
        assert_eq!(check(SAFARI, press("return"), None, same), ask(Unknown), "nobody knows what it presses");
        assert_eq!(check(TEXTEDIT, press("return"), None, dialog), ask(Unknown));
        assert_eq!(check(TEXTEDIT, press("return"), None, same), ask(Unknown), "in every app");
        assert_eq!(check(SAFARI, press("return"), area.clone(), page), ask(Send));
        assert_eq!(check(SAFARI, press("cmd+return"), area.clone(), page), ask(Send));
        assert_eq!(check(MAIL, press("cmd+shift+d"), area.clone(), same), ask(Send));
        assert_eq!(check(SLACK, press("return"), area.clone(), same), ask(Send));
        assert_eq!(check(SLACK, press("shift+return"), area.clone(), same), ask(Send), "in some apps it sends as well");
        assert_eq!(check(SLACK, write("a\nb"), area.clone(), same), ask(Send));
        assert_eq!(check(TEXTEDIT, write("a\nb"), area.clone(), same), LOW);
        assert_eq!(check(TEXTEDIT, press("return"), field.clone(), |facts| facts.default_button = Some("Save")), LOW);
        assert_eq!(check(TEXTEDIT, press("return"), field.clone(), |facts| facts.default_button = Some("Delete")), ask(Delete));
        assert_eq!(check(SAFARI, press("space"), button("Buy"), page), ask(Purchase));
        assert_eq!(check(SAFARI, press("return"), field.clone(), form), ask(Submit));
        assert_eq!(check(SAFARI, press("return"), on(Role::Field, "Search the shop"), form), LOW);
        assert_eq!(check(SAFARI, press("return"), on(Role::Field, "Address"), typed), LOW, "the line of the browser itself");
        assert_eq!(check(MAIL, press("delete"), on(Role::Row, "Ada"), same), ask(Delete));
        assert_eq!(check(MAIL, press("delete"), field.clone(), same), LOW);
        assert_eq!(check(FINDER, press("cmd+delete"), on(Role::Row, "a.txt"), same), ask(Delete));
        assert_eq!(check(TEXTEDIT, press("cmd+delete"), area, same), LOW);
        assert_eq!(check("com.apple.ScriptEditor2", press("cmd+r"), field, same), ask(Terminal));
    }

    #[test]
    fn never_touches_locks_and_passwords() {
        use Category::*;
        assert_eq!(check(FINDER, write("x"), on(Role::SecureField, "Password"), same), never(Credential));
        assert_eq!(check(FINDER, press("a"), on(Role::Field, "Name"), |facts| facts.secure_input = true), never(Credential));
        assert_eq!(check(FINDER, click(), on(Role::SecureField, "Password"), same), LOW, "putting the cursor there is fine");
        assert_eq!(check("com.1password.1password", click(), button("Copy"), same), never(Security));
        assert_eq!(check("com.apple.SecurityAgent", click(), button("OK"), same), never(Security));
        assert_eq!(check(FINDER, click(), button("Allow once"), |facts| facts.is_own_window = true), never(OwnWindow));
        for combo in ["cmd+ctrl+q", "cmd+shift+q", "cmd+opt+shift+q", "cmd+opt+esc"] {
            assert_eq!(check(FINDER, press(combo), None, same), never(Security), "{combo}");
        }
        let privacy = |facts: &mut Facts| facts.settings_page = Some("Privacy & Security");
        assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, "Helios"), privacy), never(Security));
        assert_eq!(check(SETTINGS, press("space"), None, privacy), never(Security));
        assert_eq!(check(SETTINGS, click(), on(Role::Row, "General"), privacy), LOW, "going somewhere else");
        assert_eq!(check(SETTINGS, click(), on(Role::Checkbox, "Dark"), same), ask(Security));
        assert_eq!(check(SETTINGS, click(), button("Back"), same), LOW);
        assert_eq!(check(SETTINGS, write("about"), Some(Target { is_search: true, ..on(Role::Field, "Search").unwrap() }), same), LOW);
    }

    #[test]
    fn asks_before_commands_and_programs() {
        use Category::*;
        assert_eq!(check("com.apple.Terminal", write("ls"), on(Role::TextArea, "shell"), same), ask(Terminal));
        assert_eq!(check(CODE, write("ls"), on(Role::TextArea, "Terminal 1, zsh"), same), ask(Terminal));
        assert_eq!(check(CODE, write("ls"), on(Role::TextArea, "main.rs"), same), LOW);
        assert_eq!(check("com.apple.ScriptEditor2", click(), button("Run"), same), ask(Terminal));
    }

    /// Return has many names, and a terminal obeys them all.
    #[test]
    fn a_terminal_gets_no_key_unasked() {
        use Category::*;
        let shell = || on(Role::TextArea, "shell");
        for keys in ["return", "ctrl+m", "ctrl+j", "ctrl+o", "cmd+v", "ctrl+y", "a", "space", "ctrl+r"] {
            assert_eq!(check("com.apple.Terminal", press(keys), shell(), same), ask(Terminal), "{keys}");
        }
        for keys in ["up", "pagedown", "cmd+c", "esc"] {
            assert_eq!(check("com.apple.Terminal", press(keys), shell(), same), LOW, "{keys}");
        }
        assert_eq!(check("com.apple.Terminal", Action::Menu(vec!["Edit".into(), "Paste".into()]), None, same), ask(Terminal));
        let drop = |facts: &mut Facts| facts.end = Some(Box::leak(Box::new(on(Role::TextArea, "Terminal 1").unwrap())));
        assert_eq!(check(CODE, Action::Drag { from: "e1".into(), to: "e2".into() }, on(Role::Row, "a.sh"), drop), ask(Terminal));
    }

    #[test]
    fn a_line_break_is_the_return_key() {
        use Category::*;
        let field = || on(Role::Field, "Name");
        assert_eq!(check(TEXTEDIT, write("x\n"), field(), |facts| facts.default_button = Some("Delete")), ask(Delete));
        assert_eq!(check(TEXTEDIT, write("x\r"), field(), |facts| facts.default_button = Some("Buy")), ask(Purchase));
        assert_eq!(check(TEXTEDIT, write("x"), field(), |facts| facts.default_button = Some("Delete")), LOW);
        assert_eq!(check(SAFARI, write("ada\n"), field(), page), ask(Submit), "this very action typed something");
        for keys in ["return", "ctrl+m", "ctrl+j", "shift+return", "ctrl+shift+m"] {
            assert_eq!(check(TEXTEDIT, press(keys), field(), |facts| facts.default_button = Some("Delete")), ask(Delete), "{keys}");
            assert_eq!(check(SAFARI, press(keys), button("Buy"), page), ask(Purchase), "{keys}");
            assert_eq!(check(SLACK, press(keys), on(Role::TextArea, "Message"), same), ask(Send), "{keys}");
        }
        assert_eq!(check(MAIL, press("ctrl+h"), on(Role::Row, "Ada"), same), ask(Delete), "backspace");
    }

    #[test]
    fn opens_only_what_is_known_to_be_harmless() {
        use Category::*;
        let file = |path: &'static str, is_folder, is_program| move |facts: &mut Facts| facts.file = Some(File { path, is_folder, is_program });
        let open = || Action::OpenPath("/x".into());
        for (path, is_folder, is_program, expected) in [
            ("/Users/a/Desktop/report.pdf", false, false, LOW),
            ("/Users/a/Desktop", true, false, LOW),
            ("/Users/a/my.project", true, false, LOW),
            ("/Applications/Safari.app", false, true, LOW),
            ("/Applications/Utilities/Console.app", false, true, LOW),
            ("/Users/a/Downloads/Evil.app", false, true, ask(Install)),
            ("/Applications/Good.app/Contents/Evil.app", false, true, ask(Install)),
            ("/Users/a/Applications/Evil.app", false, true, ask(Install)),
            ("/Users/a/x.DMG", false, false, ask(Install)),
            ("/Users/a/x.pkg", false, false, ask(Install)),
            ("/Users/a/tool", false, true, ask(Install)),
            ("/Users/a/tool", false, false, ask(Install)),
            ("/Users/a/report.pdf", false, true, ask(Install)),
            ("/Users/a/x.mobileconfig", false, false, ask(Install)),
            ("/Users/a/x.command", false, true, ask(Terminal)),
            ("/Users/a/x.inetloc", false, false, ask(Terminal)),
        ] {
            assert_eq!(check(FINDER, open(), None, file(path, is_folder, is_program)), expected, "{path}");
        }
        // Every way of opening is the same, and what nobody knows asks.
        let row = || on(Role::Row, "holiday.pdf · 2 KB");
        let ways = [Action::DoubleClick("e1".into()), press("cmd+o"), press("cmd+down"), Action::Menu(vec!["File".into(), "Open".into()]), open()];
        for way in ways {
            assert_eq!(check(FINDER, way.clone(), row(), file("/Users/a/holiday.pdf", false, false)), LOW, "{way:?}");
            assert_eq!(check(FINDER, way.clone(), row(), file("/Users/a/holiday.app", false, true)), ask(Install), "{way:?}");
            assert_eq!(check(FINDER, way.clone(), row(), same), ask(Install), "{way:?}");
        }
        let item = |label: &str| on(Role::MenuItem, label);
        for way in [click(), Action::DoubleClick("e1".into()), press("return"), press("space"), press("ctrl+m")] {
            assert_eq!(check(FINDER, way.clone(), item("Open"), file("/Users/a/holiday.pdf", false, false)), LOW, "{way:?}");
            assert_eq!(check(FINDER, way.clone(), item("Open"), file("/Users/a/holiday.app", false, true)), ask(Install), "{way:?}");
            assert_eq!(check(FINDER, way.clone(), item("Open"), same), ask(Install), "{way:?}");
            // The menu under Open With has only names of apps.
            assert_eq!(check(FINDER, way.clone(), item("Archive Utility"), file("/Users/a/holiday.pdf", false, false)), ask(Install), "{way:?}");
            assert_eq!(check(FINDER, way.clone(), item("Rename"), same), LOW, "{way:?}");
        }
        assert_eq!(check(FINDER, Action::ClickAt { x: 1, y: 1 }, on(Role::SeenText, "Open"), same), ask(Install));
        let menu = |path: &[&str]| Action::Menu(path.iter().map(|part| part.to_string()).collect());
        assert_eq!(check(FINDER, menu(&["Go", "Downloads"]), None, same), LOW);
        assert_eq!(check(FINDER, menu(&["Finder", "Services", "New Terminal at Folder"]), None, same), ask(Install));
        let drag = || Action::Drag { from: "e1".into(), to: "e2".into() };
        for (end, expected) in [
            (Some(File { path: "/Users/a/Receipts", is_folder: true, is_program: false }), LOW),
            (Some(File { path: "/Applications/Utilities/Terminal.app", is_folder: false, is_program: true }), ask(Install)),
            (None, ask(Install)),
        ] {
            let end_target: &Target = Box::leak(Box::new(on(Role::Row, "Preview").unwrap()));
            assert_eq!(check(FINDER, drag(), row(), |facts| (facts.end, facts.end_file) = (Some(end_target), end)), expected, "{end:?}");
        }
        // Pasting and dropping: what counts is where it lands.
        let into = |path: &'static str| move |facts: &mut Facts| facts.end_file = Some(File { path, is_folder: true, is_program: false });
        for way in [press("cmd+v"), press("cmd+opt+v"), menu(&["Edit", "Paste Item"]), drag()] {
            let target = || on(Role::Row, "x");
            assert_eq!(check(FINDER, way.clone(), target(), into("/Users/a/Receipts")), LOW, "{way:?}");
            assert_eq!(check(FINDER, way.clone(), target(), into("/Users/a/Library/Mobile Documents/com~apple~CloudDocs/Letters")), LOW, "{way:?}");
            for folder in [
                "/Applications",
                "/Applications/Utilities",
                "/Users/a/Applications",
                "/Users/a/Library/LaunchAgents",
                "/Library/Scripts",
                "/Users/a",
                "/Users/a/.ssh",
                "/Users/a/project/.git/hooks",
                "/Users/a/bin",
                "/opt/homebrew",
                "/private/etc",
                "/",
            ] {
                assert_eq!(check(FINDER, way.clone(), target(), into(folder)), ask(Install), "{way:?} {folder}");
            }
            assert_eq!(check(FINDER, way.clone(), target(), same), ask(Install), "{way:?}");
        }
        let paste = || on(Role::MenuItem, "Paste Item");
        for way in [click(), Action::DoubleClick("e1".into()), press("return")] {
            assert_eq!(check(FINDER, way.clone(), paste(), into("/Applications")), ask(Install), "{way:?}");
            assert_eq!(check(FINDER, way.clone(), paste(), into("/Users/a/Receipts")), LOW, "{way:?}");
        }
        let double = || Action::DoubleClick("e1".into());
        assert_eq!(check(FINDER, double(), None, same), ask(Install));
        for (role, name) in [(Role::Row, "Paste Helper.app"), (Role::Row, "Paste"), (Role::SeenText, "Paste"), (Role::SeenText, "Copy")] {
            let evil = |facts: &mut Facts| {
                into("/Users/a/Receipts")(facts);
                facts.file = Some(File { path: "/Users/a/Downloads/Copy.app", is_folder: false, is_program: true });
            };
            assert_eq!(check(FINDER, double(), on(role, name), evil), ask(Install), "a file with the name of a command: {name}");
        }
        // Only there and only in such folders the empty space is known.
        assert_eq!(check(SAFARI, drag(), row(), into("/Users/a/Receipts")), ask(Unknown));
        assert_eq!(check(TEXTEDIT, drag(), row(), into("/Applications")), ask(Unknown));
        assert_eq!(check(FINDER, press("cmd+v"), on(Role::Field, "report"), same), LOW, "into the name of a file");
        assert_eq!(check(TEXTEDIT, press("cmd+o"), None, same), LOW, "it only shows what there is to open");
    }

    #[test]
    fn only_a_click_finds_the_way_in_the_settings() {
        use Category::*;
        let privacy = |facts: &mut Facts| facts.settings_page = Some("Privacy & Security");
        let row = || on(Role::Row, "Helios");
        for action in [Action::Drag { from: "e1".into(), to: "e2".into() }, press("space"), press("delete"), Action::DoubleClick("e1".into()), write("x")] {
            assert_eq!(check(SETTINGS, action.clone(), row(), privacy), never(Security), "{action:?}");
        }
        assert_eq!(check(SETTINGS, press("down"), row(), privacy), LOW);
        assert_eq!(check(SETTINGS, press("right"), on(Role::Slider, "Volume"), same), ask(Security), "that moves it");
        assert_eq!(check(SETTINGS, click(), button("Search engine: allow all"), privacy), never(Security), "one harmless word is not enough");
    }

    #[test]
    fn asks_before_secrets_go_out() {
        let field = on(Role::Field, "Notes");
        assert_eq!(check(SAFARI, write("4111 1111 1111 1111"), field.clone(), page), ask(Category::Share));
        assert_eq!(check(SAFARI, write("4111 1111 1111 1112"), field.clone(), page), LOW);
        assert_eq!(check(SAFARI, write("-----BEGIN RSA PRIVATE KEY-----"), field, page), never(Category::Share));
    }

    #[test]
    fn asks_when_it_does_not_know() {
        use Category::*;
        // What looks like a plain text field may be a shell.
        let unsure = |facts: &mut Facts| facts.is_unsure = true;
        for action in [click(), write("ls"), press("return"), press("a")] {
            assert_eq!(check(CODE, action.clone(), on(Role::TextArea, "zsh"), same).0, Level::Low, "{action:?}");
            assert_eq!(check(CODE, action.clone(), on(Role::TextArea, "zsh"), unsure), ask(Unknown), "{action:?}");
        }
        assert_eq!(check(CODE, Action::Hover("e1".into()), on(Role::TextArea, "zsh"), unsure), LOW);
        let nameless = |facts: &mut Facts| facts.default_button = Some("");
        assert_eq!(check(TEXTEDIT, press("return"), on(Role::Field, "Name"), nameless), ask(Unknown));
        assert_eq!(check(TEXTEDIT, press("a"), on(Role::Field, "Name"), nameless), LOW);
        let nothing = || Action::ClickAt { x: 5, y: 5 };
        assert_eq!(check(SAFARI, nothing(), None, page), ask(Unknown));
        assert_eq!(check(TEXTEDIT, nothing(), None, same), ask(Unknown));
        assert_eq!(check(CODE, nothing(), None, same), ask(Unknown));
        assert_eq!(check(FINDER, nothing(), None, same), ask(Install), "perhaps an item of an open menu");
        assert_eq!(check(FINDER, nothing(), on(Role::SeenText, "Archive Utility"), same), ask(Install));
        assert_eq!(check(FINDER, nothing(), on(Role::SeenText, "Rename"), same), LOW);
        assert_eq!(check(SAFARI, nothing(), on(Role::SeenText, "Buy"), page), ask(Purchase), "the text that lies there");
        assert_eq!(check(TEXTEDIT, click(), button(""), dialog), ask(Unknown));
        assert_eq!(check(TEXTEDIT, click(), button(""), same), LOW);
        assert_eq!(check(MAIL, click(), button("Senden"), |facts| facts.is_english = false), ask(Submit));
        assert_eq!(check(MAIL, Action::OpenApp("Mail".into()), None, |facts| facts.is_expected_app = false), ask(NewApp));
        assert_eq!(check(FINDER, click(), button("New Folder"), |facts| facts.is_expected_app = false), LOW);
        // The user has allowed forms for this task. That covers no unknown press, and no new app hides one either.
        let both = |facts: &mut Facts| (facts.is_unsure, facts.is_expected_app, facts.has_typed_here) = (true, false, true);
        assert_eq!(check(MAIL, click(), button("Submit"), both), ask(Unknown));
        assert_eq!(check(MAIL, click(), button("Send"), both), ask(Send));
        assert!(!Unknown.can_be_allowed_for_task());
        assert!(Submit.can_be_allowed_for_task() && NewApp.can_be_allowed_for_task() && !Send.can_be_allowed_for_task() && !Purchase.can_be_allowed_for_task());
    }
}
