//! What needs no model.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Stop,
    Pause,
    Continue,
    Helper,
    /// The last thing Helios said, once more.
    Repeat,
}

const COMMANDS: &[(&str, Command)] = &[
    ("stop", Command::Stop),
    ("cancel", Command::Stop),
    ("never mind", Command::Stop),
    ("nevermind", Command::Stop),
    ("scratch that", Command::Stop),
    ("forget it", Command::Stop),
    ("forget that", Command::Stop),
    ("cancel that", Command::Stop),
    ("stop that", Command::Stop),
    ("stop it", Command::Stop),
    ("pause", Command::Pause),
    ("wait", Command::Pause),
    ("hold on", Command::Pause),
    ("continue", Command::Continue),
    ("go on", Command::Continue),
    ("resume", Command::Continue),
    ("hand this to the helper", Command::Helper),
    ("let the helper do it", Command::Helper),
    ("say that again", Command::Repeat),
    ("repeat that", Command::Repeat),
    ("what did you say", Command::Repeat),
    ("come again", Command::Repeat),
];

/// Only if it is everything that was said. People also say it twice when it is urgent.
pub fn command(text: &str) -> Option<Command> {
    command_of(&plain(text))
}

/// Sounds that mean nothing by themselves. Kept tiny: what is not here is judged by the model.
const FILLERS: &[&str] = &["uh", "uhh", "um", "umm", "uhm", "er", "erm", "ah", "eh", "hm", "hmm", "mm", "mhm"];

pub(crate) fn is_filler(text: &str) -> bool {
    let words = plain(text);
    !words.is_empty() && words.iter().all(|word| FILLERS.contains(&word.as_str()))
}

/// These two only make Helios do less, so a false one does no harm and a missed one does.
pub(crate) fn stop_of(words: &[String]) -> Option<Command> {
    command_of(words).filter(|command| matches!(command, Command::Stop | Command::Pause))
}

fn command_of(words: &[String]) -> Option<Command> {
    let is_all = |phrase: &str| {
        let phrase: Vec<_> = phrase.split(' ').collect();
        !words.is_empty() && words.chunks(phrase.len()).all(|part| part == phrase)
    };
    COMMANDS.iter().find(|(phrase, _)| is_all(phrase)).map(|(_, command)| *command)
}

/// How dictation writes the name of Helios. It is a rare word, and a tired or unclear voice makes others of it.
const NAMES: &[&str] = &["helios", "helio", "helious", "helius", "heelios", "helleos", "hellios", "hilios", "heleos", "helos", "elios", "helioss", "helium"];
const CALLS: &[&str] = &["hey", "hi", "hello", "ok", "okay", "yo", "so", "and", "please"];

/// What was said to Helios by its name, without the name: "Hey Helios, open my mail" and "open my mail, Helios". Empty if it was only called.
/// None if nobody has called it. Somewhere in the middle the name does not count: people also talk about it.
pub(crate) fn called(text: &str) -> Option<String> {
    let all: Vec<&str> = text.split_whitespace().collect();
    let bare = |word: &str| plain(word).concat();
    // "Helio's" and "Helios's" as well.
    let is_name = |word: &str| NAMES.contains(&bare(word).as_str()) || NAMES.contains(&bare(word).trim_end_matches('s'));
    let before = all.iter().take_while(|word| is_filler(word) || CALLS.contains(&bare(word).as_str())).count();
    let trim = |words: &[&str]| words.join(" ").trim_matches(|sign: char| sign.is_whitespace() || ",.!?;:-–".contains(sign)).to_string();
    if all.get(before).is_some_and(|word| is_name(word)) {
        // "Helios, Helios!"
        let names = all[before..].iter().take_while(|word| is_name(word)).count();
        let rest = all[before + names..].join(" ");
        return Some(rest.trim_start_matches(|sign: char| sign.is_whitespace() || ",.!?;:-–".contains(sign)).to_string());
    }
    let (last, rest) = all.split_last()?;
    (is_name(last) && !rest.is_empty() && rest.last().is_some_and(|word| word.ends_with(','))).then(|| trim(rest))
}

/// What somebody says to a card that may be answered aloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Consent {
    Yes,
    No,
    /// No, but do this.
    Instead(String),
    /// Neither, or nobody can tell. Helios asks again.
    Unclear,
}

/// Only a sentence that is nothing but a yes is one. "Okay" and "go on" are said all day long, and to everybody.
pub(crate) fn consent(text: &str) -> Consent {
    const YES: [&str; 5] = ["yes", "yeah", "yep", "yup", "yea"];
    const NO: [&str; 4] = ["no", "nope", "nah", "dont"];
    // They may stand beside either and mean nothing of their own.
    const BESIDE: [&str; 19] =
        ["please", "do", "it", "that", "this", "send", "allow", "go", "ahead", "thanks", "thank", "you", "now", "just", "helios", "hey", "sure", "for", "me"];
    let words = plain(text);
    let all: Vec<&str> = words.iter().map(String::as_str).filter(|word| !FILLERS.contains(word)).collect();
    let has = |list: &[&str]| all.iter().any(|word| list.contains(word));
    let only = |list: &[&str]| all.iter().all(|word| list.contains(word) || BESIDE.contains(word));
    if has(&YES) && only(&YES) {
        return Consent::Yes;
    }
    if has(&NO) && only(&NO) {
        return Consent::No;
    }
    let order = text.trim_start().split_once([',', '.', ' ']).filter(|(first, _)| matches!(plain(first).as_slice(), [one] if NO[..3].contains(&one.as_str())));
    let order = order.map(|(_, rest)| rest.trim_start_matches([',', '.', ' ']).trim_end_matches(['.', '!', ' '])).filter(|_| !has(&YES));
    match order.filter(|order| plain(order).len() > 1) {
        Some(order) => Consent::Instead(order.into()),
        None => Consent::Unclear,
    }
}

/// The words as they sound: no signs, no capitals.
pub(crate) fn plain(text: &str) -> Vec<String> {
    let text = text.replace(['\'', '’'], "").to_lowercase();
    text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).map(Into::into).collect()
}

/// How many words are wrong, missing or too many, and how many there should be.
pub fn wrong_words(meant: &str, heard: &str) -> (usize, usize) {
    let (meant, heard) = (plain(meant), plain(heard));
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, word) in meant.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, other) in heard.iter().enumerate() {
            let best = (diagonal + usize::from(word != other)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = std::mem::replace(&mut row[j + 1], best);
        }
    }
    (row[heard.len()], meant.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        for (text, expected) in [
            ("Stop.", Some(Command::Stop)),
            ("cancel", Some(Command::Stop)),
            ("Never mind!", Some(Command::Stop)),
            ("stop, stop!", Some(Command::Stop)),
            ("Pause", Some(Command::Pause)),
            ("wait", Some(Command::Pause)),
            ("Hold on…", Some(Command::Pause)),
            ("continue", Some(Command::Continue)),
            ("Go on.", Some(Command::Continue)),
            ("resume", Some(Command::Continue)),
            ("Hand this to the helper.", Some(Command::Helper)),
            ("Let the helper do it", Some(Command::Helper)),
            ("Say that again.", Some(Command::Repeat)),
            ("repeat that", Some(Command::Repeat)),
            ("What did you say?", Some(Command::Repeat)),
            ("Come again?", Some(Command::Repeat)),
        ] {
            assert_eq!(command(text), expected, "{text}");
        }
    }

    #[test]
    fn a_command_is_the_whole_utterance() {
        for text in [
            "",
            "…",
            "stop it please",
            "stop the music",
            "wait for the mail",
            "go",
            "on",
            "go on holiday",
            "stop wait",
            "hold on hold",
            "pauses",
            "say that again to Anna in the chat",
            "what did you say to her",
            "please say that again",
            "can you repeat that",
        ] {
            assert_eq!(command(text), None, "{text}");
        }
    }

    #[test]
    fn counts_wrong_words() {
        for (meant, heard, wrong) in [
            ("Open the report, please.", "open the report please", 0),
            ("Open the report please", "open a report please", 1),
            ("Open the report please", "open report please", 1),
            ("Open the report please", "open the the report please", 1),
            ("Open the report please", "", 4),
            ("Don't", "don’t", 0),
        ] {
            assert_eq!(wrong_words(meant, heard).0, wrong, "{heard}");
        }
        assert_eq!(wrong_words("one two three", "one").1, 3);
        assert_eq!(wrong_words("", "one two"), (2, 0));
    }

    #[test]
    fn hears_when_it_is_called() {
        for (said, rest) in [
            ("Hey Helios, open my mail.", Some("open my mail.")),
            ("Helios open my mail", Some("open my mail")),
            ("Um, hey Helio's, what time is it?", Some("what time is it?")),
            ("Hey Helium. Call Anna.", Some("Call Anna.")),
            ("Open my mail, Helios.", Some("Open my mail")),
            ("Helios! Helios!", Some("")),
            ("Hey Helios.", Some("")),
            ("Open my mail.", None),
            ("I told you that Helios can do that.", None),
            ("We could ask Helios.", None),
            ("Hello there, how are you?", None),
            ("", None),
        ] {
            assert_eq!(called(said).as_deref(), rest, "{said}");
        }
    }
}
