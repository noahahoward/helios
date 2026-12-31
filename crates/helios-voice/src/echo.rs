//! Helios hears its own voice. This finds out what came from there.
use crate::commands::{Command, command, plain};
use helios_core::tunables::{ECHO_BEGINS, ECHO_MEMORY, ECHO_SHARE, FINAL_WORDS, UTTERANCE_LONGEST};
use std::time::Instant;

struct Line {
    words: Vec<String>,
    /// None while it plays.
    ended: Option<Instant>,
}

/// What Helios said lately.
#[derive(Default)]
pub struct Echo(Vec<Line>);

/// What is left of an utterance without the words of Helios.
#[derive(Debug, PartialEq, Eq)]
pub enum Rest {
    Nothing,
    Words(String),
    /// Words of both, one in the other. Nobody can tell what the user wants.
    Mixed,
}

/// So many words of Helios in a row are no accident.
const IN_A_ROW: usize = 3;

impl Echo {
    /// This sentence begins to play.
    pub fn began(&mut self, sentence: &str, now: Instant) {
        // An utterance may be long, and what counts is what was said before it began.
        let kept = ECHO_MEMORY + UTTERANCE_LONGEST + FINAL_WORDS;
        self.0.retain(|line| line.ended.is_none_or(|ended| ended + kept > now));
        self.0.push(Line { words: plain(sentence), ended: None });
    }

    /// Nothing plays any more.
    pub fn ended(&mut self, now: Instant) {
        for line in &mut self.0 {
            line.ended.get_or_insert(now);
        }
    }

    /// Whether sound from this moment can hold Helios' own voice.
    pub fn is_near(&self, at: Instant) -> bool {
        self.0.iter().any(|line| line.ended.is_none_or(|ended| at <= ended + ECHO_BEGINS))
    }

    /// Only when the utterance began counts. When it ended says nothing: a person or a noise can make it longer, and the words of
    /// Helios are still in it.
    pub fn without(&self, text: &str, began: Instant) -> Rest {
        let heard = plain(text);
        if heard.is_empty() {
            return Rest::Nothing;
        }
        if !self.is_near(began) {
            return Rest::Words(text.into());
        }
        let lately = || self.0.iter().filter(|line| line.ended.is_none_or(|ended| ended + ECHO_MEMORY >= began));
        // Stop has to work although Helios just used the word. Only if it was a whole sentence of its own, nobody else said it.
        if stops(text) {
            return if lately().any(|line| line.words == heard) { Rest::Nothing } else { Rest::Words(text.into()) };
        }
        let said: Vec<_> = lately().flat_map(|line| &line.words).collect();
        let found = in_order(&heard, &said);
        let is_own = |count: usize| found[count] as f64 >= count as f64 * ECHO_SHARE;
        // The utterance began with Helios, so its words come first. They end with the last one that is found.
        let own = (1..=heard.len()).rev().find(|count| found[*count] > found[*count - 1] && is_own(*count)).unwrap_or(0);
        let mut left = own;
        let rest = text.split_whitespace().skip_while(|word| {
            let is_out = left > 0;
            left = left.saturating_sub(plain(word).len());
            is_out
        });
        let rest = if own == 0 { text.into() } else { rest.collect::<Vec<_>>().join(" ") };
        // What is left of an echo are words that were misheard. Only a stop counts even then.
        if is_own(heard.len()) && !stops(&rest) {
            return Rest::Nothing;
        }
        let is_said = |part: &[String]| said.windows(IN_A_ROW).any(|other| part.iter().eq(other.iter().copied()));
        if heard[own..].windows(IN_A_ROW).any(is_said) { Rest::Mixed } else { Rest::Words(rest) }
    }
}

/// These only make Helios do less.
fn stops(text: &str) -> bool {
    matches!(command(text), Some(Command::Stop | Command::Pause))
}

/// For every beginning of `heard`: how many of its words appear there in the same order, with anything in between.
fn in_order(heard: &[String], said: &[&String]) -> Vec<usize> {
    let mut row = vec![0; said.len() + 1];
    let mut found = vec![0];
    for word in heard {
        let mut diagonal = 0;
        for (j, other) in said.iter().enumerate() {
            let best = if word == *other { diagonal + 1 } else { row[j].max(row[j + 1]) };
            diagonal = std::mem::replace(&mut row[j + 1], best);
        }
        found.push(row[said.len()]);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SAID: &str = "The invoice from Berlin was paid on the second of May";

    fn after(ms: u64) -> (Echo, Instant) {
        let (mut echo, start) = (Echo::default(), Instant::now());
        echo.began(SAID, start);
        echo.ended(start + Duration::from_secs(4));
        (echo, start + Duration::from_secs(4) + Duration::from_millis(ms))
    }
    fn words(text: &str) -> Rest {
        Rest::Words(text.into())
    }

    #[test]
    fn seven_of_ten_words_are_an_echo() {
        let (echo, now) = after(0);
        for (text, rest) in [
            ("the invoice from Berlin was paid on x y z", Rest::Nothing),
            ("the invoice from Berlin was paid w x y z", words("w x y z")),
            ("May of second the on paid was Berlin from invoice", words("of second the on paid was Berlin from invoice")),
            ("tell me the names of all files", words("tell me the names of all files")),
            ("", Rest::Nothing),
        ] {
            assert_eq!(echo.without(text, now), rest, "{text}");
        }
    }

    /// The signs and capitals of the user stay.
    #[test]
    fn helios_words_are_taken_out() {
        let (echo, now) = after(0);
        for (text, rest) in [
            ("The invoice from Berlin was paid. Who paid it, and why?", words("Who paid it, and why?")),
            ("was paid on the second-of May: stop!", words("stop!")),
            ("no wait a moment the invoice from Berlin is not what I asked for", Rest::Mixed),
        ] {
            assert_eq!(echo.without(text, now), rest, "{text}");
        }
    }

    #[test]
    fn only_what_began_while_it_spoke_or_shortly_after() {
        let text = "the invoice from Berlin";
        for (ms, rest) in [(0, Rest::Nothing), (300, Rest::Nothing), (301, words(text))] {
            let (echo, began) = after(ms);
            assert_eq!(echo.without(text, began), rest, "{ms}");
        }
        let (mut echo, now) = (Echo::default(), Instant::now());
        echo.began(SAID, now);
        assert_eq!(echo.without(text, now + Duration::from_secs(30)), Rest::Nothing, "it still plays");
    }

    /// Helios is still speaking, but about something else.
    #[test]
    fn ten_seconds_are_remembered() {
        for (ms, rest) in [(10_000, Rest::Nothing), (11_000, words("the invoice from Berlin"))] {
            let (mut echo, now) = after(ms);
            echo.began("Something quite different", now - Duration::from_secs(5));
            assert_eq!(echo.without("the invoice from Berlin", now), rest, "{ms}");
        }
    }

    #[test]
    fn stop_is_heard_although_helios_said_the_word() {
        let (mut echo, now) = (Echo::default(), Instant::now());
        echo.began("I will stop the timer and wait. Go on?", now);
        for text in ["Stop.", "wait"] {
            assert_eq!(echo.without(text, now), words(text));
        }
        assert_eq!(echo.without("go on", now), Rest::Nothing, "this one would make Helios do more");
        echo.began("Hold on.", now);
        assert_eq!(echo.without("hold on", now), Rest::Nothing);
    }
}
