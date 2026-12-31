//! Helios hears its own voice. Words cannot tell reliably who said them: some are misheard, and a person may use the same ones. So
//! only the time decides what may become an order: a voice that goes on after Helios has fallen silent is a person. Words are
//! compared for two things: whether Helios falls silent for somebody, and whether a stop was its own.
use crate::{
    Command,
    commands::{plain, stop_of},
};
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
        self.lines_at(at).next().is_some()
    }

    fn lines_at(&self, at: Instant) -> impl Iterator<Item = &Line> {
        self.0.iter().filter(move |line| line.ended.is_none_or(|ended| at <= ended + ECHO_BEGINS))
    }

    /// The stop or pause with which this utterance begins or ends, whatever else is in it. Only if Helios itself was saying that
    /// at that very moment, with the same word beside it, it does not count.
    pub fn stop(&self, text: &str, began: Instant, ended: Instant) -> Option<Command> {
        let heard = plain(text);
        let all = heard.len();
        if let Some(command) = stop_of(&heard) {
            return (!self.lines_at(began).any(|line| line.words == heard)).then_some(command);
        }
        let last = (1..all).rev().find_map(|count| stop_of(&heard[all - count..]).map(|command| (command, &heard[all - count - 1..])));
        let first = (1..all).rev().find_map(|count| stop_of(&heard[..count]).map(|command| (command, &heard[..=count])));
        let last = last.filter(|(_, words)| !self.lines_at(ended).any(|line| line.words.ends_with(words)));
        let first = first.filter(|(_, words)| !self.lines_at(began).any(|line| line.words.starts_with(words)));
        last.or(first).map(|(command, _)| command)
    }

    /// Whether these can be the first words of what Helios is saying.
    pub fn is_beginning(&self, text: &str, began: Instant) -> bool {
        let heard = plain(text);
        self.lines_at(began).any(|line| line.words.starts_with(&heard))
    }

    /// Whether this sounds like what Helios said when the utterance began.
    pub fn is_echo(&self, text: &str, began: Instant) -> bool {
        self.share(text, began) >= ECHO_SHARE
    }

    /// How much of this Helios said itself when the utterance began, from 0 to 1.
    pub fn share(&self, text: &str, began: Instant) -> f64 {
        let heard = plain(text);
        let lately = || self.0.iter().filter(|line| line.ended.is_none_or(|ended| ended + ECHO_MEMORY >= began));
        let said: Vec<_> = lately().flat_map(|line| &line.words).collect();
        if heard.is_empty() { 1.0 } else { in_order(&heard, &said) as f64 / heard.len() as f64 }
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
    fn a_stop_counts_unless_helios_says_it_right_now() {
        const STOP: Option<Command> = Some(Command::Stop);
        const PAUSE: Option<Command> = Some(Command::Pause);
        for (said, heard, expected) in [
            (SAID, "the invoice from Berlin was paid on the second of May, stop!", STOP),
            (SAID, "stop the invoice from Berlin was paid", STOP),
            (SAID, "the invoice from Berlin hold on", PAUSE),
            (SAID, "the invoice from Berlin", None),
            (SAID, "please go on", None),
            ("I will stop the timer.", "stop", STOP),
            ("I will stop the timer.", "I will stop the timer", None),
            ("Stop!", "stop", None),
            ("Stop!", "stop, stop", STOP),
            ("Count to ten and then stop.", "count to ten and then stop", None),
            ("Count to ten and then stop.", "count to ten and then stop, stop", STOP),
            ("Count to ten and then stop.", "count to ten stop", STOP),
            ("Count to ten and then stop.", "stop", STOP),
            ("Wait for the mail.", "wait for the mail", None),
            ("Wait for the mail.", "wait wait for the mail", PAUSE),
        ] {
            let (mut echo, now) = (Echo::default(), Instant::now());
            echo.began(said, now);
            assert_eq!(echo.stop(heard, now, now), expected, "{said} / {heard}");
        }
    }

    /// What Helios said earlier swallows nothing.
    #[test]
    fn an_old_stop_of_helios_is_forgotten() {
        let (mut echo, start) = (Echo::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        echo.began("Then stop.", start);
        echo.began("Stop.", start);
        echo.ended(at(1_000));
        assert_eq!(echo.stop("stop", at(1_300), at(1_300)), None);
        assert_eq!(echo.stop("stop", at(1_301), at(1_301)), Some(Command::Stop));
        echo.began("Something else.", at(2_000));
        assert_eq!(echo.stop("stop", at(2_000), at(2_000)), Some(Command::Stop), "it speaks again, but about something else");
        assert_eq!(echo.stop("something then stop", at(900), at(1_300)), None);
        assert_eq!(echo.stop("something then stop", at(900), at(1_301)), Some(Command::Stop), "the end came later than its own");
    }
}
