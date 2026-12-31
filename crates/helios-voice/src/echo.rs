//! Helios hears its own voice. This finds out what came from there.
use crate::commands::{Command, command, plain};
use helios_core::tunables::{ECHO_AFTER, ECHO_BEGINS, ECHO_MEMORY, ECHO_SHARE};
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
        let kept = ECHO_MEMORY + helios_core::tunables::UTTERANCE_LONGEST + ECHO_AFTER;
        self.0.retain(|line| line.ended.is_none_or(|ended| ended + kept > now));
        self.0.push(Line { words: plain(sentence), ended: None });
    }

    /// Nothing plays any more.
    pub fn ended(&mut self, now: Instant) {
        for line in &mut self.0 {
            line.ended.get_or_insert(now);
        }
    }

    /// Whether something heard from `first` to `last` can be Helios' own voice at all. Whoever answers right after Helios
    /// finished often repeats its words, so an utterance that began later is never an echo.
    pub fn is_possible(&self, first: Instant, last: Instant) -> bool {
        self.0.iter().any(|line| line.ended.is_none_or(|ended| first <= ended + ECHO_BEGINS && last <= ended + ECHO_AFTER))
    }

    pub fn is_echo(&self, text: &str, first: Instant, last: Instant) -> bool {
        let heard = plain(text);
        if heard.is_empty() || !self.is_possible(first, last) {
            return false;
        }
        let lately = || self.0.iter().filter(|line| line.ended.is_none_or(|ended| ended + ECHO_MEMORY >= first));
        // Stop has to work although Helios just used the word. Only if it was a whole sentence of its own, nobody else said it.
        if matches!(command(text), Some(Command::Stop | Command::Pause)) {
            return lately().any(|line| line.words == heard);
        }
        let said: Vec<_> = lately().flat_map(|line| &line.words).collect();
        in_order(&heard, &said) as f64 >= heard.len() as f64 * ECHO_SHARE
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
        assert!(echo.is_echo("the invoice from Berlin was paid on x y z", now, now));
        assert!(!echo.is_echo("the invoice from Berlin was paid w x y z", now, now), "six of ten");
        assert!(!echo.is_echo("May of second the on paid was Berlin from invoice", now, now), "another order");
        assert!(!echo.is_echo("", now, now));
    }

    #[test]
    fn only_while_it_speaks_and_shortly_after() {
        let words = "the invoice from Berlin";
        let (echo, end) = after(0);
        let later = |ms| end + Duration::from_millis(ms);
        assert!(echo.is_echo(words, end, later(1500)));
        assert!(!echo.is_echo(words, end, later(1501)));
        assert!(!echo.is_echo("Berlin", later(400), later(700)), "an answer that repeats a word");
        let mut echo = Echo::default();
        echo.began(SAID, end);
        assert!(echo.is_echo(words, later(30_000), later(30_000)), "it still plays");
    }

    /// Helios is still speaking, but about something else.
    #[test]
    fn ten_seconds_are_remembered() {
        for (ms, expected) in [(10_000, true), (11_000, false)] {
            let (mut echo, now) = after(ms);
            echo.began("Something quite different", now - Duration::from_secs(5));
            assert_eq!(echo.is_echo("the invoice from Berlin", now, now), expected, "{ms}");
        }
    }

    #[test]
    fn stop_is_heard_although_helios_said_the_word() {
        let (mut echo, now) = (Echo::default(), Instant::now());
        echo.began("I will stop the timer and wait. Go on?", now);
        for text in ["Stop.", "wait"] {
            assert!(!echo.is_echo(text, now, now), "{text}");
        }
        assert!(echo.is_echo("go on", now, now), "this one would make Helios do more");
        echo.began("Hold on.", now);
        assert!(echo.is_echo("hold on", now, now));
    }
}
