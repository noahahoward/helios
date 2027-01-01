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

/// Where the one thing with the quoted name is, in thousandths of the picture. None if nothing is quoted, if the name only says where something else is, or
/// if nothing in sight or more than one thing is called exactly so.
pub(super) fn place(scene: &Scene, view: &View, what: &str) -> Option<(u16, u16)> {
    let (before, name, after) = quoted(what)?;
    let is_beside = |text: &str| text.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).any(|word| BESIDE.contains(&word));
    // Behind the name other things may be named as well: "in the column on the right" still means the thing itself.
    if name.trim().is_empty() || is_beside(before) || after.contains(['"', '“', '‘']) || after.to_lowercase().contains("'s ") {
        return None;
    }
    let name = clean(name).trim().to_lowercase();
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

#[cfg(test)]
mod tests {
    use super::*;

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
