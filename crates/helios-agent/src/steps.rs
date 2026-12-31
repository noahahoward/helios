//! Sentences with several orders: "open a new tab in Brave, snap Brave to fill the screen, and beat 2048". Some of them Helios carries
//! out by itself, and a model would only stumble over them. So a sentence is cut around these, in the user's own words, and one part
//! comes after the other. Everything else stays together, because only a model knows what belongs together.
use crate::{looks, tools};
use helios_fast::games;
use helios_platform::window::Area;

/// Finds the full name of an app.
type Find<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Nothing but what a window is called and where it goes. Any other word, and it is about something else.
const EMPTY: [&str; 36] = [
    "to", "the", "on", "onto", "in", "into", "at", "of", "it", "its", "this", "that", "my", "a", "an", "so", "up", "out", "and", "window", "windows", "screen",
    "display", "side", "half", "corner", "size", "over", "whole", "entire", "full", "app", "browser", "big", "as", "possible",
];

/// "Snap Brave to fill the screen", "put the window on the left half": the app, if one is named, and where its window goes.
pub(crate) fn arranged(request: &str, find: Find) -> Option<(Option<String>, Area)> {
    let request = tools::bare(request).replace(['-', ','], " ").replace("fullscreen", "full screen").replace("maximise", "maximize");
    let words: Vec<&str> = request.split_whitespace().collect();
    let (verb, rest) = words.split_first()?;
    let has = |word: &str| words.contains(&word);
    let is_snap = matches!(*verb, "snap" | "tile" | "maximize" | "dock");
    if !is_snap && !matches!(*verb, "make" | "put" | "move" | "resize" | "fill" | "expand" | "stretch" | "enlarge" | "center" | "centre" | "align") {
        return None;
    }
    // "Move it to the left" may be about anything. Something has to say that it is a window.
    if !is_snap && !["window", "screen", "half", "display"].iter().any(|word| has(word)) {
        return None;
    }
    let whole = has("fill") || has("fills") || *verb == "maximize" || has("whole") || has("entire");
    let area = match (has("left"), has("right"), has("top") || has("upper"), has("bottom") || has("lower")) {
        (true, false, true, false) => Area::TopLeft,
        (false, true, true, false) => Area::TopRight,
        (true, false, false, true) => Area::BottomLeft,
        (false, true, false, true) => Area::BottomRight,
        (true, false, false, false) => Area::Left,
        (false, true, false, false) => Area::Right,
        (false, false, true, false) => Area::Top,
        (false, false, false, true) => Area::Bottom,
        (false, false, false, false) if whole => Area::Fill,
        (false, false, false, false) if has("full") && has("screen") => Area::FullScreen,
        (false, false, false, false) if matches!(*verb, "center" | "centre") || has("middle") || has("center") || has("centre") => Area::Middle,
        _ => return None,
    };
    let places = ["fill", "fills", "left", "right", "top", "upper", "bottom", "lower", "middle", "center", "centre"];
    let name: Vec<&str> = rest.iter().copied().filter(|word| !EMPTY.contains(word) && !places.contains(word)).collect();
    if name.is_empty() {
        return Some((None, area));
    }
    Some((Some(find(&name.join(" "))?), area))
}

/// The orders of a sentence that are carried out one after the other, as they were said. Mostly there is only one.
pub(crate) fn parts(request: &str, find: Find) -> Vec<String> {
    #[derive(PartialEq)]
    enum Kind {
        Game,
        Window,
        Other,
    }
    let kind = |clause: &str| match () {
        () if arranged(clause, find).is_some() => Kind::Window,
        () if games::meant(clause).is_some() => Kind::Game,
        () => Kind::Other,
    };
    let whole = || vec![request.to_string()];
    let clauses = clauses(request);
    if clauses.len() < 2 || request.len() > MOST_LETTERS {
        return whole();
    }
    // From where to where each part goes, in letters of the request.
    let mut parts: Vec<((usize, usize), Kind)> = vec![];
    for (from, to) in clauses {
        let clause = &request[from..to];
        let kind = kind(clause);
        let joins = match (parts.last(), &kind) {
            (Some((_, Kind::Other)), Kind::Other) => true,
            // "Play Tetris and clear 40 lines", "play Minecraft and build a tower".
            (Some(((start, end), Kind::Game)), Kind::Other) => games::meant(&request[*start..*end])
                .is_some_and(|wish| if wish.needs_coach() { !looks::is_elsewhere(clause) } else { games::has_rows(&wish) && games::is_about_blocks(clause) }),
            // "Open a new tab and beat 2048" is one order: the player opens what it needs.
            (Some(((start, _), Kind::Other)), Kind::Game) => games::meant(&request[*start..to]).is_some(),
            _ => false,
        };
        match parts.last_mut().filter(|_| joins) {
            Some((place, was)) => (place.1, *was) = (to, if kind == Kind::Game || *was == Kind::Game { Kind::Game } else { Kind::Other }),
            None => parts.push(((from, to), kind)),
        }
    }
    if parts.len() < 2 { whole() } else { parts.into_iter().map(|((from, to), _)| request[from..to].to_string()).collect() }
}
/// Longer than this is a text, and no list of orders.
const MOST_LETTERS: usize = 400;

/// Where the pieces between commas and "and" lie, without what joins them.
fn clauses(request: &str) -> Vec<(usize, usize)> {
    let small = request.to_ascii_lowercase(); // as long as the original, letter for letter
    let mut cuts: Vec<(usize, usize)> = vec![];
    for sign in [",", ";", ". ", "! ", "\n", " and ", " then "] {
        cuts.extend(small.match_indices(sign).map(|(at, sign)| (at, at + sign.len())));
    }
    cuts.push((request.len(), request.len()));
    cuts.sort_unstable();
    let (mut all, mut from) = (vec![], 0);
    for (end, next) in cuts {
        if end >= from {
            let mut clause = &request[from..end];
            loop {
                let short = clause.trim_start();
                let without = ["and ", "then ", "also "]
                    .iter()
                    .find_map(|word| short.get(..word.len()).filter(|start| start.eq_ignore_ascii_case(word)).map(|_| &short[word.len()..]));
                clause = without.unwrap_or(short);
                if without.is_none() {
                    break;
                }
            }
            let start = end - clause.len();
            let stop = start + clause.trim_end().trim_end_matches(['.', '!']).len();
            if clause.chars().any(char::is_alphanumeric) {
                all.push((start, stop));
            }
        }
        // " and then ": the second one begins inside of the first.
        from = from.max(if end >= from { next } else { from });
        if small[..from].ends_with(' ') && from < next {
            from = next;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(name: &str) -> Option<String> {
        ["Brave Browser", "Safari", "Notes", "Spotify"].into_iter().find(|app| app.to_lowercase().starts_with(&name.to_lowercase())).map(String::from)
    }

    #[test]
    fn knows_when_a_window_is_to_go_somewhere() {
        for (request, app, area) in [
            ("snap brave to fill screen", Some("Brave Browser"), Area::Fill),
            ("Can you make Safari fill the whole screen?", Some("Safari"), Area::Fill),
            ("maximize the window", None, Area::Fill),
            ("maximize notes", Some("Notes"), Area::Fill),
            ("put Safari on the left half of the screen", Some("Safari"), Area::Left),
            ("snap it to the right", None, Area::Right),
            ("move this window to the top right corner", None, Area::TopRight),
            ("make brave full screen", Some("Brave Browser"), Area::FullScreen),
            ("make this window fullscreen", None, Area::FullScreen),
            ("center the window", None, Area::Middle),
        ] {
            assert_eq!(arranged(request, &find), Some((app.map(String::from), area)), "{request}");
        }
        for other in [
            "make the video full screen",
            "fill out the form",
            "move it to the left",
            "move the file to the left folder",
            "put milk on the left side of the list",
            "make the screen brighter",
            "snap a picture",
            "put the cursor in the middle of the screen",
            "what is on the left half of the screen?",
            "make a new window",
        ] {
            assert_eq!(arranged(other, &find), None, "{other}");
        }
    }

    #[test]
    fn cuts_around_what_needs_no_model() {
        for (request, wanted) in [
            ("open a new tab in brave, snap brave to fill screen, and beat 2048", &["open a new tab in brave", "snap brave to fill screen", "beat 2048"][..]),
            ("Open Spotify and snap it to the left, then play some jazz.", &["Open Spotify", "snap it to the left", "play some jazz"]),
            ("beat 2048 and then open mail", &["beat 2048", "open mail"]),
            ("maximize Notes and write milk, eggs and bread into a new note", &["maximize Notes", "write milk, eggs and bread into a new note"]),
            ("play tetris and clear 40 lines, then beat 2048", &["play tetris and clear 40 lines", "beat 2048"]),
            ("fill the screen with brave and play minecraft and build a tower", &["fill the screen with brave", "play minecraft and build a tower"]),
        ] {
            assert_eq!(parts(request, &find), wanted, "{request}");
        }
        for whole in [
            "beat 2048",
            "open a new tab and beat 2048",
            "open brave and beat 2048",
            "play Minecraft and build a tower, then a house and a wall",
            "open mail, write to Anna and tell her that I am late",
            "search for cats, dogs and birds",
            "write Anna that I play tetris, and that I snap the window to the left half",
            "ÄÖ, ü and ß",
            "",
        ] {
            assert_eq!(parts(whole, &find), [whole], "{whole}");
        }
    }
}
