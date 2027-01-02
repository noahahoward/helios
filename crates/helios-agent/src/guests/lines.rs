//! What another program wants done, in plain lines: "click Deutsch", "type Faroe Islands into Search Wikipedia". A model writes such a line in a few
//! words, where the same as an object with members takes it five times as long, and a small model gets it right. Each line becomes the same step as before
//! and is judged like one. It is read only when its turn comes, on the window as it is then, so it may name what the line before it brings up.
use super::{more::text_of, *};
use helios_actions::Choices;
use helios_platform::Element;
use std::time::Duration;

/// How it begins when no control is called so.
const NOTHING: &str = "Nothing here is called";
/// Lines of one call.
const MOST_LINES: usize = 20;
/// So long a control may take to come up after the line before it.
const COMES_UP: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 2500 });
/// The same for the first line: a menu that the last call has opened may still be filling.
const IS_FILLING: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 700 });
/// How the line about a step begins after which everything looks the same.
const NO_CHANGE: &str = "no change was seen";
const CLOSEST: &str = "What comes closest is";
/// A line that was refused so often gets another answer than the first times.
const TOO_OFTEN: usize = 3;
const HOW: &str = "A line begins with click, double click, right click, hover, type, press, scroll, menu, drag or wait for.";

/// What a line says, before it is known what on the screen is meant.
#[derive(Debug, PartialEq, Eq, Clone)]
pub(super) enum Line {
    /// click, double_click, right_click or hover, and the words.
    On(&'static str, String),
    At(u16, u16),
    /// The whole text. Whether "into" belongs to it is known only when the fields are.
    Type(String),
    Press(String, u8),
    Scroll(&'static str, u8, Option<String>),
    Menu(Vec<String>),
    Drag(String, String),
    DragAt([u16; 4]),
    /// The text, and for how many seconds.
    WaitFor(String, u8),
}

/// Keys that do something nobody can see in a list: what comes after them goes on.
const UNSEEN: [&str; 14] =
    ["cmd+a", "cmd+c", "ctrl+a", "ctrl+c", "left", "right", "home", "end", "cmd+left", "cmd+right", "cmd+up", "cmd+down", "shift+left", "shift+right"];
/// What empties a display or a field. Where it is empty already nothing changes.
const EMPTIES: [&str; 5] = ["all clear", "clear", "ac", "c", "clear entry"];
const SHIFTS: [&str; 9] = ["cmd", "command", "ctrl", "control", "opt", "option", "alt", "shift", "fn"];
const KEYS: [&str; 6] = ["return", "enter", "tab", "escape", "esc", "space"];
/// So long a text is waited for if nobody says how long.
const WAITS: u8 = 10;

const QUOTES: [(char, char); 4] = [('"', '"'), ('\'', '\''), ('“', '”'), ('`', '`')];

/// Without the quotation marks around it, if there are some.
fn bare(words: &str) -> String {
    let words = words.trim();
    let inner = QUOTES.into_iter().find_map(|(start, end)| {
        let inner = words.strip_prefix(start)?.strip_suffix(end)?;
        (!inner.contains(start)).then_some(inner)
    });
    inner.unwrap_or(words).to_string()
}

/// What follows these words at the beginning, whatever their case.
fn after<'a>(line: &'a str, start: &str) -> Option<&'a str> {
    let rest = line.get(start.len()..)?;
    (line[..start.len()].eq_ignore_ascii_case(start) && rest.chars().next().is_none_or(char::is_whitespace)).then(|| rest.trim())
}

fn place(words: &str) -> Option<(u16, u16)> {
    let numbers: Option<Vec<u16>> = words
        .trim_start_matches("at ")
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| part.trim_matches(['(', ')', '[', ']']).parse().ok())
        .collect();
    match numbers?[..] {
        [x, y] if x <= 1000 && y <= 1000 => Some((x, y)),
        _ => None,
    }
}

const BEGIN: [&str; 15] = [
    "click",
    "double click",
    "double-click",
    "right click",
    "right-click",
    "hover",
    "type",
    "write",
    "press",
    "scroll",
    "menu",
    "drag",
    "wait for",
    "wait",
    "look",
];
fn is_order(part: &str) -> bool {
    BEGIN.iter().any(|begin| after(part.trim(), begin).is_some())
}

/// A line in parts, each with the sign before it: a semicolon, or a stroke with room around it.
fn parts(line: &str) -> Vec<(&str, &str)> {
    let (mut all, mut sign, mut rest) = (vec![], "", line);
    while let Some((at, next)) = [";", " | "].into_iter().filter_map(|next| Some((rest.find(next)?, next))).min() {
        all.push((sign, &rest[..at]));
        (sign, rest) = (next, &rest[at + next.len()..]);
    }
    all.push((sign, rest));
    all
}

/// The single orders in what was written. Many models put several on one line with a semicolon or a stroke between them. It separates only before another
/// order, because a text that is typed may hold one. What is typed is often copied from somewhere, and somebody may have written an order into it. So a text is
/// never cut: an order after it needs its own line.
pub(super) fn orders(lines: &str) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for line in lines.lines() {
        let mut begins_new = true;
        for (sign, part) in parts(line) {
            let is_order = is_order(part);
            // Nothing follows a text on its line: nobody can tell for sure where it ends, whatever marks stand in it.
            let may_follow = |last: &str| after(last, "type").or_else(|| after(last, "write")).is_none();
            match all.last_mut() {
                Some(last) if !begins_new && !(is_order && may_follow(last)) => *last += &format!("{sign}{part}"),
                _ => all.push(part.trim().into()),
            }
            begins_new = false;
        }
    }
    all.into_iter().map(|order| order.trim().trim_end_matches([';', '|']).trim().to_string()).filter(|order| !order.is_empty()).collect()
}

impl Line {
    pub(super) fn read(line: &str) -> Result<Self, String> {
        let line = line.trim().trim_start_matches(['-', '*', '•']).trim();
        for (start, action) in [
            ("double click", "double_click"),
            ("double-click", "double_click"),
            ("right click", "right_click"),
            ("right-click", "right_click"),
            ("click", "click"),
            ("hover", "hover"),
        ] {
            let Some(words) = after(line, start) else { continue };
            let words = after(words, "on").unwrap_or(words);
            return match place(words) {
                Some((x, y)) if action == "click" => Ok(Self::At(x, y)),
                _ if words.is_empty() => Err(format!("{start} needs the words on the control, or its id, such as: {start} Save.")),
                _ => Ok(Self::On(action, bare(words))),
            };
        }
        if let Some(text) = after(line, "type").or_else(|| after(line, "write")) {
            // One text, or a text and an order after it? Nothing is guessed: typed by mistake it would stand in a field of somebody.
            // In quotation marks from its first letter to its last, or to the name of its field, with none of them in between.
            let stands_in_marks = |text: &str| bare(text) != text.trim();
            let is_quoted =
                stands_in_marks(text) || [" into ", " in ", " on "].iter().any(|word| text.rsplit_once(word).is_some_and(|(text, _)| stands_in_marks(text)));
            if !is_quoted && parts(text).into_iter().skip(1).any(|(_, part)| is_order(part)) {
                return Err("Put each order on its own line, or the text in quotation marks: this could be one text or several orders.".into());
            }
            return if text.is_empty() { Err("type needs the text, such as: type Ada into Name.".into()) } else { Ok(Self::Type(text.into())) };
        }
        if let Some(all) = after(line, "press") {
            let rest = all.trim_end_matches("times").trim();
            let (keys, times) = match rest.rsplit_once(' ') {
                Some((keys, times)) if times.parse::<u8>().is_ok() => (keys, times.parse().unwrap_or(1)),
                _ => (rest, 1),
            };
            if all.is_empty() {
                return Err("press needs a key, such as: press return, or press cmd+f.".into());
            }
            // "press Multiply" means the button. No key is called so.
            let known = bare(keys).replace(' ', "");
            return Ok(if helios_actions::Combo::parse(&known).is_some() { Self::Press(known, times) } else { Self::On("click", bare(all)) });
        }
        if let Some(rest) = after(line, "scroll") {
            let side = ["down", "up", "left", "right"].into_iter().find(|side| after(rest, side).is_some()).ok_or("scroll needs up, down, left or right.")?;
            let rest = after(rest, side).unwrap_or_default();
            let (number, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            let (pages, rest) = match number.parse::<u8>() {
                Ok(pages) => (pages.clamp(1, 5), rest.to_string()),
                Err(_) => (1, format!("{number} {rest}")),
            };
            let area = rest.trim().trim_start_matches("pages").trim().trim_start_matches("page").trim();
            let area = after(area, "in").or_else(|| after(area, "on")).unwrap_or(area);
            return Ok(Self::Scroll(side, pages, Some(bare(area)).filter(|area| !area.is_empty())));
        }
        if let Some(path) = after(line, "menu").or_else(|| Some(line).filter(|line| line.contains(" > "))) {
            let path: Vec<String> = path.split('>').map(bare).filter(|part| !part.is_empty()).collect();
            return if path.is_empty() { Err("menu needs its words, such as: menu View > Zoom In.".into()) } else { Ok(Self::Menu(path)) };
        }
        if let Some(rest) = after(line, "drag") {
            let (from, to) = rest.split_once(" to ").or_else(|| rest.split_once(" onto ")).ok_or("drag needs both, such as: drag Apples to Bread.")?;
            return Ok(match (place(from), place(to)) {
                (Some(from), Some(to)) => Self::DragAt([from.0, from.1, to.0, to.1]),
                _ => Self::Drag(bare(from), bare(to)),
            });
        }
        if let Some(text) = after(line, "wait for").or_else(|| after(line, "wait")) {
            // "Done for 5 seconds"
            let number = |rest: &str| rest.trim_end_matches("seconds").trim_end_matches("second").trim_end_matches('s').trim().parse::<u8>().ok();
            let (text, seconds) = text.rsplit_once(" for ").and_then(|(text, rest)| Some((text, number(rest)?))).unwrap_or((text, WAITS));
            let is_nothing = text.is_empty() || number(text).is_some();
            return if is_nothing { Err("wait for needs the text that should appear.".into()) } else { Ok(Self::WaitFor(bare(text), seconds.clamp(1, 60))) };
        }
        // Only the keys: "cmd+a".
        let keys = line.to_lowercase();
        if !keys.contains(' ')
            && (KEYS.contains(&keys.as_str()) || keys.split_once('+').is_some_and(|(first, rest)| SHIFTS.contains(&first) && !rest.is_empty()))
        {
            return Ok(Self::Press(keys, 1));
        }
        Err(format!("This line is not understood: {}. {HOW}", short(line)))
    }
}

/// What people call a key of a calculator, and what it is called in the list of one system or another.
const KEYS_OF_SUMS: [&[&str]; 8] = [
    &["multiply", "multiply by", "times", "×", "*", "x"],
    &["add", "plus", "+"],
    &["subtract", "minus", "−", "-"],
    &["divide", "divide by", "divided by", "÷", "/"],
    &["equals", "equal", "="],
    &["percent", "%"],
    &["all clear", "clear", "ac", "c"],
    &["point", "decimal point", "decimal separator", "."],
];
/// Kinds of controls. Many models put them before or after the name: "click link Deutsch", "click the Save button".
const KINDS: [&str; 14] = ["link", "button", "field", "text field", "tab", "checkbox", "menu item", "item", "icon", "image", "popup", "radio", "option", "key"];

/// The same words without the kind of the control around them. None if there is none.
fn without_kind(words: &str) -> Option<String> {
    let words = words.trim();
    let own = after(words, "the").unwrap_or(words);
    let before = KINDS.iter().find_map(|kind| after(own, kind)).map(|rest| after(rest, "called").or_else(|| after(rest, "named")).unwrap_or(rest));
    let behind = || {
        KINDS.iter().find_map(|kind| {
            own.len()
                .checked_sub(kind.len())
                .filter(|at| own.is_char_boundary(*at) && own[*at..].eq_ignore_ascii_case(kind) && own[..*at].ends_with(' '))
                .map(|at| &own[..at])
        })
    };
    let name = bare(before.or_else(behind).unwrap_or(own));
    (!name.is_empty() && name != words).then_some(name)
}

/// The one of these controls that is meant by the words. If nothing is called so, the kind before a name is left out, and the signs of a sum are known by all
/// their names. What fits at all closely is named in the answer.
pub(super) fn find(words: &str, ids: &[String], scene: &Scene) -> Result<String, String> {
    let why = match find_exactly(words, ids, scene) {
        Err(why) if why.starts_with(NOTHING) => why,
        found => return found,
    };
    let signs = |words: &str| KEYS_OF_SUMS.iter().find(|names| names.contains(&words.trim().to_lowercase().as_str())).copied().unwrap_or_default();
    let other = without_kind(words);
    let names = other.iter().map(String::as_str).chain(signs(words).iter().copied()).chain(other.iter().flat_map(|other| signs(other).iter().copied()));
    for name in names {
        // Only what is called exactly so, except for a name that was given in full.
        let is_sign = other.as_deref() != Some(name);
        let is_called = |id: &String| scene.element(id).is_some_and(|one| one.label.trim().eq_ignore_ascii_case(name));
        match find_exactly(name, ids, scene) {
            Ok(id) if !is_sign || is_called(&id) => return Ok(id),
            Err(several) if !is_sign && !several.starts_with(NOTHING) => return Err(several),
            _ => {}
        }
    }
    let close = closest(other.as_deref().unwrap_or(words), ids, scene);
    Err(if close.is_empty() { why } else { format!("{why} {CLOSEST} {}.", close.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(", ")) })
}

/// Up to three names that have a word with these in common, those with the most first.
fn closest(words: &str, ids: &[String], scene: &Scene) -> Vec<String> {
    let parts = |text: &str| {
        text.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).filter(|part| part.chars().count() > 2).map(String::from).collect::<Vec<_>>()
    };
    let wanted = parts(words);
    let same = |one: &str, other: &str| one == other || one.len().min(other.len()) > 3 && (one.starts_with(other) || other.starts_with(one));
    let mut all: Vec<(usize, String)> = vec![];
    for label in ids.iter().filter_map(|id| scene.element(id)).map(|one| short(&one.label)) {
        let has = parts(&label);
        let hits = wanted.iter().filter(|word| has.iter().any(|other| same(word, other))).count();
        if hits > 0 && !all.iter().any(|(_, known)| *known == label) {
            all.push((hits, label));
        }
    }
    all.sort_by_key(|(hits, label)| (std::cmp::Reverse(*hits), label.len()));
    all.into_iter().take(3).map(|(_, label)| label).collect()
}

/// By its id, by all of its words, by how it begins, or by what stands in it.
fn find_exactly(words: &str, ids: &[String], scene: &Scene) -> Result<String, String> {
    let wanted = words.trim().to_lowercase();
    if ids.contains(&wanted) {
        return Ok(wanted);
    }
    // Long names are shown cut, and who copies one copies the sign at its end.
    let (wanted, is_cut) = match wanted.strip_suffix('…').or_else(|| wanted.strip_suffix("...")) {
        Some(start) if start.chars().count() > 3 => (start.trim_end().to_string(), true),
        _ => (wanted, false),
    };
    let named: Vec<(&String, String)> = ids.iter().filter_map(|id| Some((id, scene.element(id)?.label.trim().to_lowercase()))).collect();
    let begins = |label: &str| label.starts_with(&wanted) && (is_cut || label[wanted.len()..].chars().next().is_some_and(|next| !next.is_alphanumeric()));
    let holds = |label: &str| wanted.chars().count() > 2 && label.split(|sign: char| !sign.is_alphanumeric()).collect::<Vec<_>>().join(" ").contains(&wanted);
    let ways: [&dyn Fn(&str) -> bool; 3] = [&|label| label == wanted, &begins, &holds];
    for way in ways {
        let found: Vec<&String> = named.iter().filter(|(_, label)| way(label)).map(|(id, _)| *id).collect();
        match found[..] {
            [] => {}
            [one] => return Ok(one.clone()),
            _ => {
                // A word often stands beside the control that is called by it. Then the control is meant.
                let is_control = |id: &&&String| scene.element(id).is_some_and(|one| !matches!(one.role, Role::Text | Role::Heading));
                let controls: Vec<_> = found.iter().filter(is_control).collect();
                if let [one] = controls[..] {
                    return Ok((*one).clone());
                }
                // The picture and the title of one thing are two links to the same page.
                let leads_to = |id: &&&String| scene.element(id).map(|one| one.leads_to.as_str()).filter(|to| !to.is_empty());
                if let Some(first) = controls.first()
                    && leads_to(first).is_some()
                    && controls.iter().all(|other| leads_to(other) == leads_to(first))
                {
                    return Ok((**first).clone());
                }
                // "Search" is often a field and the button beside it. With words in the field the button is meant, and without the field.
                let role = |id: &&&&String| scene.element(id).map(|one| one.role);
                let (fields, others): (Vec<_>, Vec<_>) = controls.iter().partition(|id| role(id) == Some(Role::Field));
                if let ([field], [button]) = (&fields[..], &others[..])
                    && role(button) == Some(Role::Button)
                {
                    let is_filled = scene.element(field).is_some_and(|field| field.value.as_deref().is_some_and(|value| !value.trim().is_empty()));
                    return Ok(if is_filled { (***button).clone() } else { (***field).clone() });
                }
                let some: Vec<String> =
                    found.iter().take(5).map(|id| format!("{id} \"{}\"", scene.element(id).map_or_else(String::new, |one| short(&one.label)))).collect();
                return Err(format!("Several fit {}: {}. Say which by its id.", short(words), some.join(", ")));
            }
        }
    }
    Err(format!("{NOTHING} {}.", short(words)))
}

/// Without what has neither a name nor a use: a list or a group that says nothing. What stands in it is listed itself.
pub(super) fn without_empty(words: &str) -> String {
    let is_empty = |line: &&str| {
        let rest = line.trim_start().split_once(' ').map_or("", |(_, rest)| rest.trim_end());
        line.trim_start().starts_with('e') && ["list \"\"", "group \"\"", "area \"\"", "table \"\""].contains(&rest)
    };
    words.lines().filter(|line| !is_empty(line)).collect::<Vec<_>>().join("\n")
}

/// The same list without the numbers of what is known by its words alone. A small model copies numbers, the wrong ones too, and the same one again and again.
/// Words it gets right, and the list becomes a third shorter.
pub(super) fn with_few_numbers(words: &str, all: &str) -> String {
    let parts = |line: &str| {
        let (number, rest) = line.trim_start().split_once(' ')?;
        let is_number = number.len() > 1 && number.starts_with('e') && number[1..].bytes().all(|sign| sign.is_ascii_digit());
        let (role, label) = rest.split_once(" \"")?;
        is_number.then(|| (rest.to_string(), matches!(role, "text" | "heading"), label.split('"').next().unwrap_or_default().trim().to_lowercase()))
    };
    let mut count: HashMap<String, (usize, usize)> = HashMap::new();
    for (_, is_word, label) in all.lines().filter_map(parts) {
        let (controls, plain) = count.entry(label).or_default();
        *(if is_word { plain } else { controls }) += 1;
    }
    let line = |line: &str| {
        let Some((rest, _, label)) = parts(line) else { return line.to_string() };
        let is_known = !label.is_empty() && matches!(count.get(&label), Some((1, _) | (0, 1)));
        if is_known { format!("{}{rest}", &line[..line.len() - line.trim_start().len()]) } else { line.to_string() }
    };
    words.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// The step that a line stands for, in the form every step has.
pub(super) fn step(line: &Line, choices: &Choices, scene: &Scene) -> Result<Vec<(&'static str, Json)>, String> {
    let text = |text: &str| Json::text(text);
    let number = |number: u16| Json::Int(number.into());
    Ok(match line {
        Line::On(action, words) => {
            let ids = if *action == "hover" { &choices.any } else { &choices.pressable };
            vec![("action", text(action)), ("on", text(&find(words, ids, scene)?))]
        }
        Line::At(x, y) => vec![("action", text("click_at")), ("x", number(*x)), ("y", number(*y))],
        Line::Type(whole) => {
            // "into" belongs to the text unless a field is called like what follows it.
            let places = [" into ", " in ", " on "].into_iter().flat_map(|word| whole.rmatch_indices(word));
            let field = places.into_iter().find_map(|(at, into)| {
                let field = find(whole[at + into.len()..].trim().trim_end_matches('.').trim_matches('"'), &choices.editable, scene).ok()?;
                Some((whole[..at].to_string(), field))
            });
            // Without any field what follows "into" is the display of a calculator or the like, and the keys go to the app.
            let field = field.map(|(words, field)| (words, Some(field))).or_else(|| {
                let (words, place) = whole.rsplit_once(" into ").filter(|_| choices.editable.is_empty())?;
                find(place.trim_matches('"'), &choices.any, scene).ok().map(|_| (words.to_string(), None))
            });
            let named = field.as_ref().is_some_and(|(_, field)| field.is_some());
            let (words, field) = field.unwrap_or((whole.clone(), None));
            let words = bare(&words).replace("\\n", "\n");
            let mut step = vec![("action", text("type")), ("text", text(&words))];
            // Into a line one writes what should stand there. In a text one writes on.
            let role = field.as_deref().or(only_field(choices, scene)).and_then(|id| scene.element(id)).map(|one: &Element| one.role);
            if role == Some(Role::Field) {
                step.push(("replace", Json::Bool(true)));
            }
            if named {
                step.push(("on", text(field.as_deref().unwrap_or_default())));
            }
            step
        }
        Line::Press(keys, times) => vec![("action", text("press")), ("keys", text(keys)), ("times", Json::Int((*times).into()))],
        Line::Scroll(side, pages, area) => {
            let area = match area {
                Some(words) => find(words, &choices.scrollable, scene)?,
                None => largest(choices, scene).ok_or("There is nothing to scroll here.")?,
            };
            vec![("action", text("scroll")), ("on", text(&area)), ("to", text(side)), ("pages", Json::Int((*pages).into()))]
        }
        Line::Menu(path) => vec![("action", text("menu")), ("path", Json::List(path.iter().map(|part| text(part)).collect()))],
        Line::Drag(from, to) => {
            vec![("action", text("drag")), ("on", text(&find(from, &choices.any, scene)?)), ("onto", text(&find(to, &choices.any, scene)?))]
        }
        Line::DragAt([x, y, x2, y2]) => vec![("action", text("drag_at")), ("x", number(*x)), ("y", number(*y)), ("x2", number(*x2)), ("y2", number(*y2))],
        Line::WaitFor(..) => vec![],
    })
}

/// Whether nobody can see what these keys do.
pub(super) fn is_unseen(keys: &str) -> bool {
    UNSEEN.contains(&keys.to_lowercase().as_str())
}

/// Whether the display of a calculator is empty already: the only number in the window is a nought.
fn shows_nought(scene: &Scene) -> bool {
    let texts = scene.tree.elements.iter().filter(|one| one.role == Role::Text && !one.in_page);
    let mut numbers = texts
        .map(|one| one.value.as_deref().filter(|value| !value.trim().is_empty()).unwrap_or(&one.label))
        .filter(|text| text.contains(|sign: char| sign.is_ascii_digit()));
    numbers.next().is_some_and(|text| text.chars().filter(|sign| !sign.is_control() && !sign.is_whitespace() && *sign != '\u{200e}').eq(['0']))
        && numbers.next().is_none()
}

/// Whether everybody knows that this may have worked although nothing looks different.
fn shows_nothing(line: &Line) -> bool {
    match line {
        Line::Press(keys, _) => is_unseen(keys),
        Line::On("click", words) => EMPTIES.contains(&words.trim().to_lowercase().as_str()),
        _ => false,
    }
}

fn in_app(name: &str, members: Vec<(&'static str, Json)>) -> Json {
    let members = [("app", Json::text(name))].into_iter().chain(members);
    Json::Object(members.map(|(name, value)| (name.to_string(), value)).collect())
}

/// The field and the text of a step that only writes.
fn written(step: &Json) -> Option<(String, String)> {
    let word = |name: &str| step.get(name).and_then(Json::as_str);
    (word("action") == Some("type")).then_some(())?;
    Some((word("on")?.into(), word("text").filter(|text| !text.contains('\n'))?.into()))
}

/// The same step with the return key after the text, if it goes into a line. In a longer text return begins a new one, and a calculator takes it as a key.
fn with_return(step: Json, took_both: &mut bool) -> Json {
    let Json::Object(mut members) = step else { return step };
    if members.iter().any(|(name, _)| name == "replace")
        && let Some((_, text)) = members.iter_mut().find(|(name, _)| name == "text")
        && let Some(words) = text.as_str().map(|words| format!("{}\n", words.trim_end_matches('\n')))
    {
        *text = Json::text(&words);
        *took_both = true;
    }
    Json::Object(members)
}

/// The field that has the keyboard, or the only one.
fn only_field<'a>(choices: &'a Choices, scene: &Scene) -> Option<&'a str> {
    let has_keyboard = |id: &&String| scene.element(id).is_some_and(|one| one.states.contains(&helios_platform::State::Focused));
    let only = || choices.editable.first().filter(|_| choices.editable.len() == 1);
    choices.editable.iter().find(has_keyboard).or_else(only).map(String::as_str)
}

fn largest(choices: &Choices, scene: &Scene) -> Option<String> {
    let size = |id: &&String| scene.element(id).and_then(|one| one.visible).map_or(0.0, |part| part.width * part.height);
    choices.scrollable.iter().max_by(|one, other| size(one).total_cmp(&size(other))).cloned()
}

impl Call<'_> {
    /// Lines of text, one after the other, until one does not show as done.
    pub(super) fn lines(&mut self, args: &Args) -> Told {
        args.only(&["app", "lines"])?;
        let lines = args.text("lines", 4000)?.ok_or_else(|| format!("do needs lines. {HOW}"))?;
        let orders = orders(lines);
        let read: Result<Vec<(&str, Line)>, String> = orders.iter().map(|line| Ok((line.as_str(), Line::read(line)?))).collect();
        let read = read.map_err(|why| self.refuses(lines, why))?;
        if read.len() > MOST_LINES {
            return Err(format!("At most {MOST_LINES} lines go in one call."));
        }
        // Whoever has just looked at an app means that one.
        let name = match args.text("app", 100)? {
            Some(name) => name.to_string(),
            None if self.inner.kept.scene().is_some() => self.inner.kept.work.app.name.clone(),
            None => self.running(None)?.name,
        };
        if self.inner.kept.scene().is_none() || !self.inner.kept.work.app.name.eq_ignore_ascii_case(name.trim()) {
            let app = self.running(Some(&name))?;
            self.may_see(&app)?;
            self.inner.kept.turn_to(app);
            self.look_again(&name)?;
            self.inner.listed.clear();
        }
        let (mut told, mut done, mut at) = (vec![], 0, 0);
        while let Some((words, line)) = read.get(at) {
            if at > 0
                && let Err(why) = self.look_again(&name)
            {
                told.push(why);
                break;
            }
            // Return after a text into a line belongs to it: in one step it surely goes to that field, and one yes is enough.
            let back = self.returns_to(line);
            let is_sent = matches!(line, Line::Type(_))
                && matches!(read.get(at + 1), Some((_, Line::Press(keys, 1))) if matches!(keys.to_lowercase().as_str(), "return" | "enter"));
            let mut took_both = false;
            let empties = matches!(line, Line::On("click", words) if EMPTIES.contains(&words.trim().to_lowercase().as_str()));
            let (came, goes_on) = match line {
                // Pressed all the same it shows nothing, and that is waited for twice.
                _ if empties && self.inner.kept.scene().is_some_and(shows_nought) => (Ok(vec![Out::Text("it is empty already".into())]), true),
                Line::WaitFor(text, seconds) => {
                    let members = [("app", Json::text(&name)), ("text", Json::text(text)), ("seconds", Json::Int((*seconds).into()))];
                    let wait = Json::Object(members.map(|(name, value)| (name.to_string(), value)).to_vec());
                    let came = self.wait_for(&Args { tool: "do", arguments: &wait });
                    let is_there = came.is_ok();
                    (came, is_there)
                }
                _ => match back.map_or_else(|| self.step_of(line, &name, at > 0), |step| Ok(in_app(&name, step))) {
                    Ok(step) => {
                        let typed = written(&step);
                        let step = if is_sent { with_return(step, &mut took_both) } else { step };
                        let came = self.act_line(line, step, &name);
                        self.inner.wrote = typed.filter(|_| came.0.is_ok() && !took_both);
                        came
                    }
                    Err(why)
                        if let Line::On("click", what) = line
                            && why.starts_with(NOTHING)
                            && self.can_find_by_sight() =>
                    {
                        self.click_by_sight(&name, what)
                    }
                    Err(why) => (Err(why), false),
                },
            };
            self.stopped()?;
            let is_done = came.is_ok();
            let came = came.as_deref().map_or_else(|why| why.clone(), text_of);
            let goes_on = goes_on || is_done && came.contains(NO_CHANGE) && shows_nothing(line);
            told.push(if took_both { format!("{words}, and return: {came}") } else { format!("{words}: {came}") });
            at += 1 + usize::from(took_both);
            done += usize::from(is_done);
            if !goes_on {
                break;
            }
        }
        let left = read.len() - at.min(read.len());
        if left > 0 {
            told.push(format!("The other {left} lines were not done."));
        }
        let news = self.news(&name).unwrap_or_default();
        let told = told.join("\n") + &news;
        if done == 0 {
            Err(self.refuses(lines, told))
        } else {
            self.inner.refused_last = (String::new(), 0);
            Ok(vec![Out::Text(told)])
        }
    }

    /// The answer to lines that were not done. Who sends the very same ones again and again does not get out of it alone, and hears something else the third time.
    fn refuses(&mut self, lines: &str, why: String) -> String {
        let (last, times) = &mut self.inner.refused_last;
        *times = if last == lines.trim() { *times + 1 } else { 1 };
        *last = lines.trim().into();
        if *times < TOO_OFTEN {
            return why;
        }
        let times = *times;
        // A name to copy: what came closest, or else what can be pressed at all.
        let close = why.split_once(CLOSEST).and_then(|(_, rest)| rest.split('"').nth(1)).map(String::from);
        let any = || {
            let scene = self.inner.kept.scene()?;
            scene.choices().pressable.iter().filter_map(|id| scene.element(id)).map(|one| short(&one.label)).find(|label| label.trim().chars().count() > 1)
        };
        let try_this = close.or_else(any).map(|name| format!(" One that would be understood: click {name}")).unwrap_or_default();
        format!("You have sent this {times} times and it will never work. Send something else, or say that you cannot do it.{try_this}\n{why}")
    }

    /// Return in a call of its own, after a text that was put into a field: it goes to that field, where a person would have the keyboard. Only as long as the text
    /// still stands there and nothing else has the keyboard that takes text.
    fn returns_to(&self, line: &Line) -> Option<Vec<(&'static str, Json)>> {
        let Line::Press(keys, 1) = line else { return None };
        let (id, text) = self.inner.wrote.as_ref().filter(|_| matches!(keys.to_lowercase().as_str(), "return" | "enter"))?;
        let scene = self.inner.kept.scene()?;
        let field = scene.element(id).filter(|field| field.role == Role::Field && field.value.as_deref().is_some_and(|value| value.trim() == text.trim()))?;
        let has_keyboard = |one: &Element| one.states.contains(&helios_platform::State::Focused);
        let is_elsewhere = scene.tree.elements.iter().any(|one| has_keyboard(one) && matches!(one.role, Role::Field | Role::TextArea | Role::SecureField));
        (!has_keyboard(field) && !is_elsewhere).then(|| {
            vec![("action", Json::text("type")), ("text", Json::text(format!("{}\n", text.trim()))), ("replace", Json::Bool(true)), ("on", Json::text(id))]
        })
    }

    /// A step, and what a person would do without a word if it does not go at once.
    fn act_line(&mut self, line: &Line, step: Json, name: &str) -> (Told, bool) {
        let (mut came, mut goes_on) = self.act(&Args { tool: "do", arguments: &step });
        // The page has built itself anew, and its controls have other numbers. The words still say which one is meant.
        if came.as_ref().is_err_and(|why| why == OLD_ID)
            && self.look_again(name).is_ok()
            && let Ok(step) = self.step_of(line, name, false)
        {
            (came, goes_on) = self.act(&Args { tool: "do", arguments: &step });
        }
        // The page in front may be the user's own work, so an address goes into a tab of its own.
        if came.as_ref().is_err_and(|why| why.starts_with(crate::screen::WRITES_OVER)) {
            let opens = [("app", name), ("action", "press"), ("keys", if cfg!(windows) { "ctrl+t" } else { "cmd+t" })];
            let opens = Json::Object(opens.map(|(name, value)| (name.to_string(), Json::text(value))).to_vec());
            if self.look_again(name).is_ok()
                && self.act(&Args { tool: "do", arguments: &opens }).0.is_ok()
                && self.look_again(name).is_ok()
                && let Ok(again) = self.step_of(line, name, true)
            {
                let ends = step.get("text").and_then(Json::as_str).is_some_and(|text| text.ends_with('\n'));
                let again = if ends { with_return(again, &mut false) } else { again };
                (came, goes_on) = self.act(&Args { tool: "do", arguments: &again });
                if let Ok(told) = &mut came
                    && let Some(Out::Text(text)) = told.first_mut()
                {
                    *text += ". It is in a new tab, so the page that was open is still there";
                }
            }
        }
        (came, goes_on)
    }

    /// Whether the small model that finds things in a picture is there, and may see.
    fn can_find_by_sight(&self) -> bool {
        let screen = &self.parts().screen;
        screen.finder.as_ref().is_some_and(|finder| finder.is_there()) && screen.hand.allowance.permissions.state(Permission::Screen) == Allowed::All
    }

    /// What has no words in the list, such as a symbol, is looked for in the picture of the window by what it is said to look like. The picture stays on this
    /// Mac. What lies at that place is judged like any other click at a place.
    fn click_by_sight(&mut self, name: &str, what: &str) -> (Told, bool) {
        if let Err(why) = self.look_anew(name, true) {
            return (Err(why), false);
        }
        let step = [("app", name), ("action", BY_SIGHT), ("text", what)].map(|(name, value)| (name.to_string(), Json::text(value)));
        self.act(&Args { tool: "do", arguments: &Json::Object(step.to_vec()) })
    }

    /// The step of a line on the window as it is now. What the line before it has opened may take a moment to be there.
    fn step_of(&mut self, line: &Line, name: &str, waits: bool) -> Result<Json, String> {
        let end = Instant::now() + if waits { COMES_UP } else { IS_FILLING };
        loop {
            let found = {
                let scene = self.inner.kept.scene().ok_or(LOOK_FIRST)?;
                step(line, &with_words(scene.choices(), scene), scene)
            };
            match found {
                Ok(members) => return Ok(in_app(name, members)),
                Err(why) if Instant::now() >= end => return Err(why),
                Err(_) => {
                    self.stopped()?;
                    thread::sleep(Duration::from_millis(100));
                    self.look_again(name)?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_without_a_name_is_left_out() {
        let words = "window \"W\"\ne1 list \"\"\n e2 button \"Go\"\ne3 group \"\"\ne4 list \"Files\"\ne5 field \"\" = \"\"";
        assert_eq!(without_empty(words), "window \"W\"\n e2 button \"Go\"\ne4 list \"Files\"\ne5 field \"\" = \"\"");
    }

    #[test]
    fn several_orders_may_stand_on_one_line() {
        for (lines, are) in [
            ("click 2; click 4;click Multiply", &["click 2", "click 4", "click Multiply"][..]),
            ("click Name\n\ntype a; b; c into Name\npress return", &["click Name", "type a; b; c into Name", "press return"]),
            ("type 1;2", &["type 1;2"]),
            ("type weather; press return", &["type weather; press return"]),
            ("type \"weather\"; press return", &["type \"weather\"; press return"]),
            // Somebody has written an order into what is copied.
            ("type a; click Send", &["type a; click Send"]),
            ("type \"a; press return; b\" into Name\nclick Next", &["type \"a; press return; b\" into Name", "click Next"]),
            ("press return;", &["press return"]),
            ("click Name | press cmd+a | type Ada", &["click Name", "press cmd+a", "type Ada"]),
            ("click \"Address\" | press return |", &["click \"Address\"", "press return"]),
            ("click A|B", &["click A|B"]),
            ("type a | b into Name", &["type a | b into Name"]),
            ("type a | press return", &["type a | press return"]),
        ] {
            assert_eq!(orders(lines), are, "{lines}");
        }
    }

    #[test]
    fn numbers_stand_only_where_words_are_not_enough() {
        let all = "window \"Calculator\"\ne1 button \"7\"\n e2 button \"Add\"\ne3 button \"Add\"\ne4 image \"\"\ne5 radio \"Wide\" (on)\ne6 text \"Wide\"\ne7 text \"twice\"\ne8 text \"twice\"";
        let few = "window \"Calculator\"\nbutton \"7\"\n e2 button \"Add\"\ne3 button \"Add\"\ne4 image \"\"\nradio \"Wide\" (on)\ntext \"Wide\"\ne7 text \"twice\"\ne8 text \"twice\"";
        assert_eq!(with_few_numbers(all, all), few);
        // Of a part it is judged by the whole.
        assert_eq!(with_few_numbers("e2 button \"Add\"", all), "e2 button \"Add\"");
    }

    #[test]
    fn reads_what_a_small_model_writes() {
        let on = |action, words: &str| Ok(Line::On(action, words.into()));
        for (line, is) in [
            ("click Deutsch", on("click", "Deutsch")),
            ("- Click \"Save as…\"", on("click", "Save as…")),
            ("click on e12", on("click", "e12")),
            ("double click report.pdf", on("double_click", "report.pdf")),
            ("right-click Trash", on("right_click", "Trash")),
            ("click 500, 300", Ok(Line::At(500, 300))),
            ("type Ada into Name", Ok(Line::Type("Ada into Name".into()))),
            ("press cmd+f", Ok(Line::Press("cmd+f".into(), 1))),
            ("press down 3 times", Ok(Line::Press("down".into(), 3))),
            ("scroll down", Ok(Line::Scroll("down", 1, None))),
            ("scroll down 3 in Files", Ok(Line::Scroll("down", 3, Some("Files".into())))),
            ("menu View > Zoom In", Ok(Line::Menu(vec!["View".into(), "Zoom In".into()]))),
            ("drag Apples to Bread", Ok(Line::Drag("Apples".into(), "Bread".into()))),
            ("drag 10,20 to 30,40", Ok(Line::DragAt([10, 20, 30, 40]))),
            ("cmd+a", Ok(Line::Press("cmd+a".into(), 1))),
            ("Return", Ok(Line::Press("return".into(), 1))),
            ("wait for Done for 5 seconds", Ok(Line::WaitFor("Done".into(), 5))),
            ("wait for the bus for Rome", Ok(Line::WaitFor("the bus for Rome".into(), 10))),
            ("wait for Done", Ok(Line::WaitFor("Done".into(), 10))),
            ("type \"a; click Send\" into Name", Ok(Line::Type("\"a; click Send\" into Name".into()))),
        ] {
            assert_eq!(Line::read(line), is, "{line}");
        }
        for (line, says) in [
            ("click", "words on the control"),
            ("launch the rocket", "click, double click"),
            ("scroll", "up, down"),
            ("press", "press return"),
            ("clickety", "not understood"),
            ("type a; click Send", "its own line"),
            ("type a | click Send", "its own line"),
            ("1+1", "not understood"),
            ("wait 5 seconds", "needs the text"),
            ("type \"weather\"; press return", "its own line"),
            ("type \"he said \"hi\" today; click Next; wait \"", "its own line"),
            ("type 'tis what they don't say; click Next", "its own line"),
        ] {
            assert!(Line::read(line).unwrap_err().contains(says), "{line}: {:?}", Line::read(line));
        }
    }
}
