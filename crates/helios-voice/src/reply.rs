//! What of an answer is spoken, and how it is made fit to be heard.
use helios_core::{
    Json,
    settings::{Key, Stored},
    tunables::UTTERANCE_PAUSE,
};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpokenReplies {
    Off,
    /// Results and questions, if the request was spoken.
    Automatic,
    ResultsAndQuestions,
    Everything,
}
impl SpokenReplies {
    const WORDS: [(Self, &str); 4] =
        [(Self::Off, "off"), (Self::Automatic, "automatic"), (Self::ResultsAndQuestions, "results"), (Self::Everything, "everything")];
}
impl Stored for SpokenReplies {
    fn write(&self) -> Json {
        Json::text(Self::WORDS.iter().find(|(choice, _)| choice == self).map_or("", |(_, word)| word))
    }
    fn read(json: &Json) -> Option<Self> {
        Self::WORDS.iter().find(|(_, word)| Some(*word) == json.as_str()).map(|(choice, _)| *choice)
    }
}
pub const SPOKEN_REPLIES: Key<SpokenReplies> = Key { name: "voice.replies", fallback: || SpokenReplies::Automatic };

/// How long somebody may pause before what they said counts as finished. Some people look for every word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Patience {
    Usual,
    Patient,
    VeryPatient,
}
impl Patience {
    const WORDS: [(Self, &str); 3] = [(Self::Usual, "usual"), (Self::Patient, "patient"), (Self::VeryPatient, "very")];
    pub fn pause(self) -> Duration {
        match self {
            Self::Usual => UTTERANCE_PAUSE,
            Self::Patient => Duration::from_millis(1500),
            Self::VeryPatient => Duration::from_secs(3),
        }
    }
}
impl Stored for Patience {
    fn write(&self) -> Json {
        Json::text(Self::WORDS.iter().find(|(choice, _)| choice == self).map_or("", |(_, word)| word))
    }
    fn read(json: &Json) -> Option<Self> {
        Self::WORDS.iter().find(|(_, word)| Some(*word) == json.as_str()).map(|(choice, _)| *choice)
    }
}
pub const PATIENCE: Key<Patience> = Key { name: "voice.patience", fallback: || Patience::Usual };

/// Something Helios could say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// What it is doing right now.
    Progress,
    Question,
    /// How a task ended, well or not.
    Result,
}

pub fn speaks(setting: SpokenReplies, reply: Reply, was_spoken: bool) -> bool {
    match setting {
        SpokenReplies::Off => false,
        SpokenReplies::Automatic => was_spoken && reply != Reply::Progress,
        SpokenReplies::ResultsAndQuestions => reply != Reply::Progress,
        SpokenReplies::Everything => true,
    }
}

/// Without the signs that are only there for the eye. Links and code are named, not read out.
pub fn readable(answer: &str) -> String {
    let answer = &without_sources(answer);
    let (mut lines, mut is_code) = (vec![], false);
    for line in answer.lines().map(str::trim) {
        if line.starts_with("```") || line.starts_with("~~~") {
            is_code = !is_code;
            if is_code {
                lines.push("A code block.".into());
            }
        } else if !is_code && line.chars().any(char::is_alphanumeric) {
            lines.push(inline(without_bullet(line)));
        }
    }
    lines.join("\n")
}

/// An answer from research has the numbers of its sources behind its sentences and a list of them under it. Both are for the eye: a listener
/// only hears that the list is there. An answer without such a list stays as it is.
fn without_sources(answer: &str) -> String {
    let is_number = |text: &str| !text.is_empty() && text.chars().all(|sign| sign.is_ascii_digit());
    let is_entry = |line: &str| line.trim().strip_prefix('[').and_then(|line| line.split_once("] ")).is_some_and(|(number, _)| is_number(number));
    let lines: Vec<&str> = answer.lines().collect();
    let begins = lines.iter().rposition(|line| line.trim() == "Sources:");
    let Some(begins) = begins.filter(|at| at + 1 < lines.len() && lines[at + 1..].iter().all(|line| is_entry(line))) else { return answer.into() };
    let mut body = lines[..begins].join("\n");
    // From the end, so that the places before stay where they are.
    let opens: Vec<usize> = body.match_indices('[').map(|(at, _)| at).collect();
    for open in opens.into_iter().rev() {
        let Some(close) = body[open..].find(']').map(|close| open + close) else { continue };
        if is_number(&body[open + 1..close]) {
            let from = body[..open].trim_end_matches(' ').len();
            body.replace_range(from..=close, "");
        }
    }
    format!("{}\nThe sources are on the screen.", body.trim_end())
}

fn without_bullet(line: &str) -> &str {
    let line = line.trim_start_matches(['#', '>', ' ']);
    ["- ", "* ", "+ ", "• "].iter().find_map(|bullet| line.strip_prefix(bullet)).unwrap_or(line)
}

fn inline(line: &str) -> String {
    let mut words = String::new();
    let mut rest = line;
    while let Some(sign) = rest.chars().next() {
        if sign == '`'
            && let Some((code, after)) = rest[1..].split_once('`')
        {
            // A file name can be read. Anything with signs in it cannot.
            let is_plain = code.chars().all(|sign| sign.is_alphanumeric() || matches!(sign, ' ' | '.' | '-'));
            words += if is_plain { code } else { "some code" };
            rest = after;
        } else if let Some((name, after)) = link(rest) {
            words += &name;
            rest = after;
        } else {
            words.push(sign);
            rest = &rest[sign.len_utf8()..];
        }
    }
    let words = words.replace("**", "").replace("__", "");
    let spoken = |part: &str| part.split_whitespace().map(word).collect::<Vec<_>>().join(" ");
    if !words.starts_with('|') {
        return spoken(&words);
    }
    // A row of a table.
    words.split('|').map(spoken).filter(|cell| !cell.is_empty()).collect::<Vec<_>>().join(", ")
}

/// `[name](address)`, also with an exclamation mark for a picture.
fn link(text: &str) -> Option<(String, &str)> {
    let is_picture = text.starts_with("![");
    let (name, rest) = text.strip_prefix(if is_picture { "![" } else { "[" })?.split_once("](")?;
    let (_, after) = rest.split_once(')')?;
    (!name.contains('[')).then(|| (if is_picture { "a picture".into() } else { name.into() }, after))
}

fn word(word: &str) -> String {
    if word.contains("://") || word.trim_start_matches(['(', '<', '"']).to_lowercase().starts_with("www.") {
        let end = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '>', '"']).len();
        return format!("a link{}", word[end..].replace([')', '>', '"'], ""));
    }
    // Emphasis stands at the edge of a word. A star or line in the middle belongs to it.
    let is_only_signs = !word.chars().any(char::is_alphanumeric);
    if is_only_signs { word.into() } else { word.trim_matches(['*', '_']).into() }
}

/// One after the other, so that the first can be heard while the next is being made.
pub fn sentences(text: &str) -> Vec<String> {
    let mut found = vec![];
    for line in text.lines() {
        let mut start = 0;
        for (at, _) in line.match_indices(' ') {
            let (before, after) = (line[start..at].trim_end_matches(['"', '”', '’', ')', '\'']), line[at..].trim_start());
            let last = before.rsplit(' ').next().unwrap_or_default();
            let inner = last.trim_start_matches('(').trim_end_matches('.');
            // Also "J. Miller" and "e.g. Berlin", but not "It is 5."
            let is_initials = inner.starts_with(char::is_alphabetic) && inner.split('.').all(|part| part.chars().count() == 1);
            let is_short = is_initials || matches!(inner, "Dr" | "Mr" | "Mrs" | "Ms" | "St" | "vs");
            let ends = before.ends_with(['!', '?', '…']) || before.ends_with('.') && !is_short;
            if ends && !after.starts_with(char::is_lowercase) {
                found.push(&line[start..at]);
                start = at;
            }
        }
        found.push(&line[start..]);
    }
    found.into_iter().map(str::trim).filter(|sentence| sentence.chars().any(char::is_alphanumeric)).map(Into::into).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_requests_are_answered_aloud_by_default() {
        assert_eq!((SPOKEN_REPLIES.fallback)(), SpokenReplies::Automatic);
    }

    #[test]
    fn what_is_spoken() {
        use {Reply::*, SpokenReplies::*};
        let table = [
            (Off, [false; 6]),
            (Automatic, [false, true, true, false, false, false]),
            (ResultsAndQuestions, [false, true, true, false, true, true]),
            (Everything, [true; 6]),
        ];
        for (setting, expected) in table {
            let found: Vec<_> = [true, false].into_iter().flat_map(|spoken| [Progress, Question, Result].map(|reply| speaks(setting, reply, spoken))).collect();
            assert_eq!(found, expected, "{setting:?}");
        }
    }

    #[test]
    fn the_setting_can_be_stored() {
        assert_eq!((SPOKEN_REPLIES.fallback)(), SpokenReplies::Automatic);
        for (choice, _) in SpokenReplies::WORDS {
            assert_eq!(SpokenReplies::read(&choice.write()), Some(choice));
        }
        assert_eq!(SpokenReplies::read(&Json::text("loud")), None);
    }

    #[test]
    fn links_and_code_are_named() {
        for (answer, expected) in [
            ("See https://example.com/a?b=1.", "See a link."),
            ("See (www.example.com), please", "See a link, please"),
            ("Read [the manual](https://example.com/x) first.", "Read the manual first."),
            ("![logo](a.png) done", "a picture done"),
            ("Run this:\n```sh\nrm -rf x\n```\nThen wait.", "Run this:\nA code block.\nThen wait."),
            ("Never closed\n```\nlet x = 1;", "Never closed\nA code block."),
            ("Open `report.pdf` and call `f(x)`.", "Open report.pdf and call some code."),
            ("One ` alone", "One ` alone"),
        ] {
            assert_eq!(readable(answer), expected, "{answer}");
        }
    }

    #[test]
    fn signs_for_the_eye_are_not_heard() {
        for (answer, expected) in [
            ("## Result\n\n- **two** files\n* _one_ folder", "Result\ntwo files\none folder"),
            ("| Name | Size |\n|---|---|\n| a | 2 |", "Name, Size\na, 2"),
            ("> 2 * 3 is 6, my_file stays", "2 * 3 is 6, my_file stays"),
            ("Ärger [mit] Ümlauten 🎉", "Ärger [mit] Ümlauten 🎉"),
        ] {
            assert_eq!(readable(answer), expected, "{answer}");
        }
    }

    #[test]
    fn the_sources_of_research_are_not_read_out() {
        let answer = "It runs 80 km [1]. It weighs 21 kg. [2][13]\n\nSources:\n[1] Volt test (example.com)\n[2] Volt again (example.org)";
        assert_eq!(readable(answer), "It runs 80 km. It weighs 21 kg.\nThe sources are on the screen.");
        for other in ["Take a[0] or press [1].", "Sources:\nThe library, and a book [2]."] {
            assert_eq!(readable(other), other, "no list of research");
        }
    }

    #[test]
    fn speaks_by_sentence() {
        for (text, expected) in [
            ("There are 3.5 GB. Shall I go on? Yes!", &["There are 3.5 GB.", "Shall I go on?", "Yes!"][..]),
            ("Ask Dr. J. Miller, e.g. Tuesday. It is 5. Then rest.", &["Ask Dr. J. Miller, e.g. Tuesday.", "It is 5.", "Then rest."]),
            ("He said \"no.\" Then he left", &["He said \"no.\"", "Then he left"]),
            ("One\nTwo\n…\n", &["One", "Two"]),
            ("", &[]),
        ] {
            assert_eq!(sentences(text), expected, "{text}");
        }
    }
}
