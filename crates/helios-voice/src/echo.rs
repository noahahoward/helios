//! Helios hears its own voice. Words cannot tell reliably who said them: some are misheard, and a person may use the same ones. So
//! only the time decides what may become an order, and comparing words only decides whether anybody is asked to say it again.
use crate::commands::plain;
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

    /// Whether this sounds like what Helios said when the utterance began.
    pub fn is_echo(&self, text: &str, began: Instant) -> bool {
        let heard = plain(text);
        let lately = || self.0.iter().filter(|line| line.ended.is_none_or(|ended| ended + ECHO_MEMORY >= began));
        let said: Vec<_> = lately().flat_map(|line| &line.words).collect();
        in_order(&heard, &said) as f64 >= heard.len() as f64 * ECHO_SHARE
    }

    /// Whether Helios said exactly this as a sentence of its own.
    pub fn is_sentence(&self, text: &str) -> bool {
        let heard = plain(text);
        self.0.iter().any(|line| line.words == heard)
    }
}

/// How many of these words appear there in the same order, with anything in between.
fn in_order(heard: &[String], said: &[&String]) -> usize {
    let mut row = vec![0; said.len() + 1];
    for word in heard {
        let mut diagonal = 0;
        for (j, other) in said.iter().enumerate() {
            let best = if word == *other { diagonal + 1 } else { row[j].max(row[j + 1]) };
            diagonal = std::mem::replace(&mut row[j + 1], best);
        }
    }
    row[said.len()]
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

    #[test]
    fn seven_of_ten_words_are_an_echo() {
        let (echo, now) = after(0);
        assert!(echo.is_echo("the invoice from Berlin was paid on x y z", now));
        assert!(!echo.is_echo("the invoice from Berlin was paid w x y z", now), "six of ten");
        assert!(!echo.is_echo("May of second the on paid was Berlin from invoice", now), "another order");
    }

    #[test]
    fn only_while_it_speaks_and_shortly_after() {
        for (ms, expected) in [(0, true), (300, true), (301, false)] {
            let (echo, at) = after(ms);
            assert_eq!(echo.is_near(at), expected, "{ms}");
        }
        let (mut echo, now) = (Echo::default(), Instant::now());
        assert!(!echo.is_near(now));
        echo.began(SAID, now);
        assert!(echo.is_near(now + Duration::from_secs(30)), "it still plays");
    }

    #[test]
    fn ten_seconds_are_remembered() {
        for (ms, expected) in [(10_000, true), (11_000, false)] {
            let (echo, now) = after(ms);
            assert_eq!(echo.is_echo("the invoice from Berlin", now), expected, "{ms}");
        }
    }

    #[test]
    fn knows_its_whole_sentences() {
        let (mut echo, now) = (Echo::default(), Instant::now());
        echo.began("I will stop the timer.", now);
        assert!(!echo.is_sentence("stop"));
        echo.began("Stop!", now);
        assert!(echo.is_sentence("stop"));
    }
}
