//! The user's own words: names and words the dictation often gets wrong, and what was meant each time.
use crate::commands::{called, plain, stop_of};
use helios_core::{
    Json,
    settings::{Key, Stored},
};

/// So many entries, and so many letters on each side: a list that somebody reads and keeps by hand.
const MOST: usize = 100;
const LONGEST: usize = 60;

/// Why an entry was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// One side says nothing.
    Empty,
    TooLong,
    /// Control characters.
    Signs,
    /// What was heard stops or pauses Helios.
    Stops,
    Full,
}

/// What was heard and what was meant.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnWords(Vec<(String, String)>);

impl OwnWords {
    pub fn all(&self) -> &[(String, String)] {
        &self.0
    }

    /// The same words heard, in any case, take the place of the old entry.
    pub fn add(&mut self, heard: &str, meant: &str) -> Result<(), Refused> {
        let (heard, meant) = (heard.trim(), meant.trim());
        if plain(heard).is_empty() || meant.is_empty() {
            return Err(Refused::Empty);
        }
        if [heard, meant].iter().any(|side| side.chars().count() > LONGEST) {
            return Err(Refused::TooLong);
        }
        if [heard, meant].iter().any(|side| side.chars().any(char::is_control)) {
            return Err(Refused::Signs);
        }
        // Also with the name of Helios: "Helios stop" stops.
        if [Some(heard.to_string()), called(heard)].into_iter().flatten().any(|words| stop_of(&plain(&words)).is_some()) {
            return Err(Refused::Stops);
        }
        let entry = (heard.to_string(), meant.to_string());
        match self.0.iter().position(|(old, _)| old.to_lowercase() == heard.to_lowercase()) {
            Some(at) => self.0[at] = entry,
            None if self.0.len() >= MOST => return Err(Refused::Full),
            None => self.0.push(entry),
        }
        Ok(())
    }

    pub fn remove(&mut self, at: usize) {
        if at < self.0.len() {
            self.0.remove(at);
        }
    }

    /// Puts in what was meant: whole words only, in any case, the longest first. Everything is looked for in what was heard, so nothing
    /// that was put in is changed again.
    pub fn mend(&self, text: &str) -> String {
        let signs: Vec<char> = text.chars().collect();
        let mut entries: Vec<(Vec<char>, &str)> = self.0.iter().map(|(heard, meant)| (heard.chars().collect(), meant.as_str())).collect();
        entries.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.len()));
        // At the place where something begins: where it ends, and what stands there instead.
        let mut found: Vec<Option<(usize, &str)>> = vec![None; signs.len()];
        let mut is_taken = vec![false; signs.len()];
        for (heard, meant) in entries {
            for at in 0..signs.len() {
                let end = at + heard.len();
                let is_it = end <= signs.len()
                    && signs[at..end].iter().zip(&heard).all(|(one, other)| one.to_lowercase().eq(other.to_lowercase()))
                    && !is_taken[at..end].contains(&true)
                    && !goes_on_before(&signs[..at])
                    && !goes_on_after(&signs[end..]);
                if is_it {
                    is_taken[at..end].fill(true);
                    found[at] = Some((end, meant));
                }
            }
        }
        let (mut mended, mut at) = (String::new(), 0);
        while at < signs.len() {
            match found[at] {
                Some((end, meant)) => {
                    mended += meant;
                    at = end;
                }
                None => {
                    mended.push(signs[at]);
                    at += 1;
                }
            }
        }
        mended
    }
}

/// What holds two parts of one word together, as in "don't" and "e-mail".
fn joins(sign: char) -> bool {
    matches!(sign, '\'' | '’' | '-')
}

fn goes_on_before(before: &[char]) -> bool {
    match before {
        [.., other, last] if joins(*last) => other.is_alphanumeric(),
        [.., last] => last.is_alphanumeric(),
        [] => false,
    }
}

/// "Anna's" is still Anna.
fn goes_on_after(after: &[char]) -> bool {
    match after {
        ['\'' | '’', 's', rest @ ..] if !rest.first().is_some_and(|sign| sign.is_alphanumeric()) => false,
        [first, second, ..] if joins(*first) => second.is_alphanumeric(),
        [first, ..] => first.is_alphanumeric(),
        [] => false,
    }
}

impl Stored for OwnWords {
    fn write(&self) -> Json {
        Json::List(self.0.iter().map(|(heard, meant)| Json::List(vec![Json::text(heard), Json::text(meant)])).collect())
    }
    /// The file may be written by hand, so every entry is checked, and only a wrong one is dropped.
    fn read(json: &Json) -> Option<Self> {
        let Json::List(entries) = json else { return None };
        let mut words = Self::default();
        for entry in entries {
            let Json::List(sides) = entry else { continue };
            if let [heard, meant] = sides.as_slice()
                && let (Some(heard), Some(meant)) = (heard.as_str(), meant.as_str())
            {
                let _ = words.add(heard, meant);
            }
        }
        Some(words)
    }
}
pub const OWN_WORDS: Key<OwnWords> = Key { name: "voice.ownWords", fallback: OwnWords::default };

#[cfg(test)]
impl OwnWords {
    /// For tests of what holds even if a bad entry came in.
    pub(crate) fn unchecked(pairs: &[(&str, &str)]) -> Self {
        Self(pairs.iter().map(|(heard, meant)| ((*heard).into(), (*meant).into())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(pairs: &[(&str, &str)]) -> OwnWords {
        let mut words = OwnWords::default();
        for (heard, meant) in pairs {
            words.add(heard, meant).unwrap_or_else(|why| panic!("{heard}: {why:?}"));
        }
        words
    }

    #[test]
    fn puts_in_what_was_meant() {
        let words = of(&[("versus code", "VS Code"), ("code", "Xcode"), ("anna", "Ana"), ("cat", "dog"), ("dog", "fox"), ("jürgen", "Jörg"), ("mail", "Post")]);
        for (heard, meant) in [
            ("Open Versus Code.", "Open VS Code."),
            ("Open code and versus code", "Open Xcode and VS Code"),
            ("VERSUS CODE, versus code!", "VS Code, VS Code!"),
            ("Cats versus coders decode", "Cats versus coders decode"),
            ("the cat and the dog", "the dog and the fox"),
            ("Anna's file for Anna", "Ana's file for Ana"),
            ("JÜRGEN und Jürgens", "Jörg und Jürgens"),
            ("e-mail the mail", "e-mail the Post"),
            ("İİ code İ", "İİ Xcode İ"),
            ("", ""),
        ] {
            assert_eq!(words.mend(heard), meant, "{heard}");
        }
        assert_eq!(of(&[("don", "Dan")]).mend("I don't know, don"), "I don't know, Dan");
        // The longer one wins, wherever it begins, and what it took is not taken again.
        assert_eq!(of(&[("new york", "NY"), ("york city hall", "the town hall")]).mend("in new york city hall"), "in new the town hall");
    }

    #[test]
    fn refuses_what_must_not_be_in_it() {
        let mut words = OwnWords::default();
        let long = "a".repeat(LONGEST + 1);
        for (heard, meant, why) in [
            ("", "x", Refused::Empty),
            ("x", "  ", Refused::Empty),
            ("…", "x", Refused::Empty),
            (long.as_str(), "x", Refused::TooLong),
            ("x", long.as_str(), Refused::TooLong),
            ("a\tb", "x", Refused::Signs),
            ("x", "a\nb", Refused::Signs),
            ("stop", "go", Refused::Stops),
            ("Stop!", "go", Refused::Stops),
            ("never mind", "go", Refused::Stops),
            ("Hold on.", "go", Refused::Stops),
            ("wait wait", "go", Refused::Stops),
            ("Helios stop", "go on", Refused::Stops),
            ("hey Helios, wait", "go", Refused::Stops),
        ] {
            assert_eq!(words.add(heard, meant), Err(why), "{heard:?} {meant:?}");
        }
        assert!(words.all().is_empty());
        assert_eq!(words.add(&"ü".repeat(LONGEST), "x"), Ok(()), "letters and not bytes");
        for number in 1..MOST {
            words.add(&format!("word {number}"), "x").unwrap();
        }
        assert_eq!(words.add("one more", "x"), Err(Refused::Full));
        assert_eq!(words.add("Word 1", "y"), Ok(()), "the same one again takes the place of the old one");
        assert_eq!((words.all().len(), words.all()[1].1.as_str()), (MOST, "y"));
        words.remove(0);
        words.remove(1000);
        assert_eq!(words.all().len(), MOST - 1);
    }

    #[test]
    fn is_kept_in_the_settings() {
        let words = of(&[("versus code", "VS Code"), ("anna", "Ana")]);
        assert_eq!(OwnWords::read(&words.write()), Some(words));
        // Written by hand. Only what is wrong is dropped.
        let by_hand = Json::parse(br#"[["stop","x"],["a","b"],["c"],7,["d","e"]]"#).unwrap();
        assert_eq!(OwnWords::read(&by_hand), Some(of(&[("a", "b"), ("d", "e")])));
        assert_eq!(OwnWords::read(&Json::Bool(true)), None);
    }
}
