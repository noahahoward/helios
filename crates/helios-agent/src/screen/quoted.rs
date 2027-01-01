//! What can be said exactly is not left to a model that points: a name in quotes, the title bar, and a distance.
//!
//! "The 'Water the plants' card in the To do column": whoever quotes the very name of something in the list means that thing, and the list knows where it
//! is. A model that points once took the middle of the column instead, where nothing was to be taken hold of.
use crate::{eyes::View, scene::Scene};
use helios_actions::text::clean;

/// Words by which a name only says where something else is, or which part of it is meant.
const BESIDE: [&str; 33] = [
    "next",
    "beside",
    "besides",
    "near",
    "left",
    "right",
    "above",
    "below",
    "under",
    "underneath",
    "over",
    "between",
    "after",
    "before",
    "behind",
    "around",
    "opposite",
    "from",
    "than",
    "not",
    "without",
    "handle",
    "edge",
    "corner",
    "border",
    "end",
    "start",
    "top",
    "bottom",
    "side",
    "knob",
    "arrow",
    "symbol",
];

/// The first words in quotes, and what stands before and after them.
fn quoted(what: &str) -> Option<(&str, &str, &str)> {
    let what = what.trim();
    let (open, close) = [('"', '"'), ('“', '”'), ('‘', '’'), ('\'', '\'')].into_iter().find(|(open, _)| what.contains(*open))?;
    let (before, rest) = what.split_once(open)?;
    // An apostrophe inside a word opens nothing, and one in the name does not close it.
    if before.chars().last().is_some_and(char::is_alphanumeric) {
        return None;
    }
    let ends = |at: usize| !rest[at + close.len_utf8()..].starts_with(char::is_alphanumeric);
    let end = rest.match_indices(close).map(|(at, _)| at).find(|at| ends(*at))?;
    Some((before, &rest[..end], &rest[end + close.len_utf8()..]))
}

/// The one name of something in the list that is said without quotes: "the row report.txt at the bottom of the list". Only what stands before the first word that
/// speaks of a place, and only if nothing else there is a name as well.
fn mentioned(what: &str, labels: impl Iterator<Item = String>) -> Option<String> {
    /// Kinds of things, which are also names now and then.
    const KINDS: [&str; 22] = [
        "file", "folder", "row", "list", "view", "item", "card", "text", "image", "icon", "column", "button", "field", "window", "page", "table", "line",
        "document", "the", "selected", "name", "empty",
    ];
    let words = |text: &str| {
        let text = text.to_lowercase();
        let bare = text.split_whitespace().map(|word| word.trim_matches(|sign: char| !sign.is_alphanumeric()).to_string());
        bare.filter(|word| !word.is_empty()).collect::<Vec<_>>()
    };
    let said = words(what);
    // Here the thing itself ends and what is said about it begins.
    let is_turn =
        |word: &String| BESIDE.contains(&word.as_str()) || ["in", "on", "of", "at", "for", "with", "that", "like", "as", "to"].contains(&word.as_str());
    let subject = said.iter().position(is_turn).unwrap_or(said.len());
    if said[..subject].iter().any(|word| ["empty", "space", "gap", "area"].contains(&word.as_str())) {
        return None;
    }
    let labels: Vec<(String, Vec<String>)> = labels.map(|label| (label.clone(), words(&label))).filter(|(_, parts)| !parts.is_empty()).collect();
    let mut found: Vec<(&String, &Vec<String>, usize)> = vec![];
    for (label, parts) in &labels {
        let is_kind = parts.iter().all(|part| KINDS.contains(&part.as_str()) || part.chars().count() < 3);
        // It begins before the turn. A name may have such a small word in it: "Notes for Bob".
        let at = said.windows(parts.len()).position(|run| run == parts).filter(|at| *at < subject);
        if let Some(at) = at.filter(|_| !is_kind && !found.iter().any(|(other, ..)| *other == label)) {
            found.push((label, parts, at));
        }
    }
    // "Bread" stands in "Bread and milk": the longer name is meant. Two that have nothing to do with each other leave it open.
    let (longest, parts, at) = *found.iter().max_by_key(|(_, parts, _)| parts.len())?;
    let is_one = found.iter().all(|(_, other, _)| parts.windows(other.len()).any(|run| run == *other));
    // Around it only words for kinds of things may stand. Any other would be a part of a name that is not in the list: "Archive old".
    let is_plain = |word: &String| KINDS.contains(&word.as_str()) || ["this", "my", "a", "an", "called", "named"].contains(&word.as_str());
    let end = at + parts.len();
    let is_whole = said[..at].iter().all(is_plain) && said[end..].iter().take_while(|word| !is_turn(word)).all(is_plain);
    // "Notes for Carl", and the list has "Notes" and "Notes for Bob": such names go on with a small word here, so this one may do so too.
    let goes_on = |next: &String| labels.iter().any(|(_, other)| other.len() > parts.len() && other[..parts.len()] == parts[..] && other[parts.len()] == *next);
    (is_one && is_whole && !said.get(end).is_some_and(goes_on)).then(|| longest.clone())
}

/// Where the one thing with the quoted name is, in thousandths of the picture. None if nothing is quoted, if the name only says where something else is, or
/// if nothing in sight or more than one thing is called exactly so.
pub(super) fn place(scene: &Scene, view: &View, what: &str) -> Option<(u16, u16)> {
    let is_beside = |text: &str| text.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).any(|word| BESIDE.contains(&word));
    let name = match quoted(what) {
        // Behind the name other things may be named as well: "in the column on the right" still means the thing itself.
        Some((before, name, after)) => {
            if name.trim().is_empty() || is_beside(before) || after.contains(['"', '“', '‘']) || after.to_lowercase().contains("'s ") {
                return None;
            }
            clean(name).trim().to_lowercase()
        }
        None => {
            let labels = scene.tree.elements.iter().filter(|one| one.visible.is_some()).map(|one| clean(&one.label).trim().to_lowercase());
            mentioned(what, labels)?
        }
    };
    let mut all: Vec<_> = scene
        .tree
        .elements
        .iter()
        .filter(|one| clean(&one.label).trim().to_lowercase() == name)
        .filter_map(|one| one.visible)
        .filter(|part| view.window.contains(part.center()))
        .collect();
    // The words on a thing and the thing itself are one.
    all.sort_by(|one, other| (one.width * one.height).total_cmp(&(other.width * other.height)));
    let smallest = *all.first()?;
    all.iter().all(|part| part.contains(smallest.center())).then(|| view.thousandths(smallest.center())).flatten()
}

/// Whether the bar at the top of the window is meant, by which a window is moved, and nothing in it.
pub(super) fn is_title_bar(what: &str) -> bool {
    let words: Vec<String> = what.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect();
    let is_named = words.windows(2).any(|two| two == ["title", "bar"]) || words.iter().any(|word| word == "titlebar");
    is_named && !words.iter().any(|word| ["button", "icon", "symbol", "menu", "close", "below", "under", "tab"].contains(&word.as_str()))
}

/// "200 points to the right", "50 px down and 20 left": how far from where it is taken. None if it says anything else, such as what lies there.
pub(super) fn distance(to: &str) -> Option<(f64, f64)> {
    const SMALL: [&str; 16] = ["about", "around", "roughly", "by", "to", "the", "and", "its", "further", "more", "from", "here", "there", "where", "it", "is"];
    const UNITS: [&str; 7] = ["points", "point", "pixels", "pixel", "px", "pt", "pts"];
    let text = to.to_lowercase().replace("px", " px").replace("pt", " pt");
    let words = text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty() && !SMALL.contains(word));
    let (mut number, mut way) = (None, (0.0, 0.0));
    let mut is_any = false;
    for word in words {
        if let Ok(points) = word.parse::<u16>() {
            number = Some(f64::from(points));
            continue;
        }
        let side = match word {
            _ if UNITS.contains(&word) => continue,
            "right" => (1.0, 0.0),
            "left" => (-1.0, 0.0),
            "down" | "downwards" | "lower" => (0.0, 1.0),
            "up" | "upwards" | "higher" => (0.0, -1.0),
            _ => return None,
        };
        let points = number.take()?;
        way = (way.0 + side.0 * points, way.1 + side.1 * points);
        is_any = true;
    }
    (is_any && number.is_none()).then_some(way)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_distance_is_only_a_distance() {
        for (to, way) in [
            ("200 points right", Some((200.0, 0.0))),
            ("about 200 points to the right", Some((200.0, 0.0))),
            ("50px down and 20 px to the left", Some((-20.0, 50.0))),
            ("30 points up from where it is", Some((0.0, -30.0))),
            ("the right", None),
            ("200 points right of bar 5", None),
            ("the empty space on the right", None),
            ("right 200", None),
            ("200", None),
            ("", None),
        ] {
            assert_eq!(distance(to), way, "{to}");
        }
    }

    #[test]
    fn a_title_bar_and_what_lies_in_it() {
        for what in ["the title bar", "title bar of window.txt", "the TextEdit window's titlebar"] {
            assert!(is_title_bar(what), "{what}");
        }
        for what in ["the close button in the title bar", "the title", "the bar with the title", "the tab below the title bar"] {
            assert!(!is_title_bar(what), "{what}");
        }
    }

    #[test]
    fn what_is_mentioned_without_quotes() {
        let labels = ["report.txt", "Archive", "Bread", "Bread and milk", "list", "Done", "To do", "x", "Notes", "Notes for Bob"];
        for (what, name) in [
            ("the row report.txt at the bottom of the list view", Some("report.txt")),
            ("the row Archive above it in the list view", Some("archive")),
            ("the folder Archive row", Some("archive")),
            ("the Bread and milk card", Some("bread and milk")),
            ("the file report.txt in the folder Archive", Some("report.txt")),
            ("the symbol left of Archive", None),
            ("the empty space in the Done column", None),
            ("report.txt and Archive", None),
            ("the list", None),
            ("the red circle", None),
            ("fat letter D for done", None),
            // The longer name, also with one of the small words in it, and no name that only begins like the one that is said.
            ("the file Notes for Bob", Some("notes for bob")),
            ("the file Notes", Some("notes")),
            ("the file Notes for Carl", None),
            ("the folder Archive old", None),
            ("old Archive", None),
            ("the Archive folder in the sidebar", Some("archive")),
            ("the row x", None),
            ("", None),
        ] {
            assert_eq!(mentioned(what, labels.iter().map(|label| label.to_lowercase())).as_deref(), name, "{what}");
        }
    }

    #[test]
    fn what_is_quoted() {
        for (what, name) in [
            ("the 'Water the plants' card in the To do column", Some("Water the plants")),
            ("\"Apples\"", Some("Apples")),
            ("the text ‘Bob's list’", Some("Bob's list")),
            ("the 'Bob's list' row", Some("Bob's list")),
            ("the user's card", None),
            ("the red circle", None),
            ("the 'broken", None),
        ] {
            assert_eq!(quoted(what).map(|(_, name, _)| name), name, "{what}");
        }
    }
}
