//! What needs no model.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Stop,
    Pause,
    Continue,
    Helper,
}

const COMMANDS: &[(&str, Command)] = &[
    ("stop", Command::Stop),
    ("cancel", Command::Stop),
    ("never mind", Command::Stop),
    ("nevermind", Command::Stop),
    ("pause", Command::Pause),
    ("wait", Command::Pause),
    ("hold on", Command::Pause),
    ("continue", Command::Continue),
    ("go on", Command::Continue),
    ("resume", Command::Continue),
    ("hand this to the helper", Command::Helper),
    ("let the helper do it", Command::Helper),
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
        ] {
            assert_eq!(command(text), expected, "{text}");
        }
    }

    #[test]
    fn a_command_is_the_whole_utterance() {
        for text in ["", "…", "stop it please", "stop the music", "wait for the mail", "go", "on", "go on holiday", "stop wait", "hold on hold", "pauses"] {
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
}
