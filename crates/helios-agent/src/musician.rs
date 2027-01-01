//! Plays on the piano that music apps put onto the keys of the computer, and records it there, like a person would. It opens that piano, starts the
//! recording by its button, listens to the beat on the screen, and plays in time with it. A model is asked for none of this: it is far too slow.
//!
//! The letters it presses are shortcuts as soon as the piano is not there. So the piano has to be seen before the first key and again and again while it
//! plays. And it says that something was recorded only if the notes stand there afterwards.
use crate::act::Hand;
use helios_core::{Epoch, ErrorCode, Problem, Result, StopToken};
use helios_fast::music::{self, BAR, Note, Seen};
use helios_platform::{Action, App, Element, Limits, Role, State};
use std::{
    cell::Cell,
    thread,
    time::{Duration, Instant},
};

/// What the window with the piano is called, and the command that opens it.
pub(crate) const PIANO: &str = "Musical Typing";
/// What the controls are called that it needs. Apple's music apps have all of them.
const BAR_SHOWN: &str = "bar";
const BEAT_SHOWN: &str = "beat";
const TEMPO: &str = "Tempo";
const RECORD: &str = "Record";
const PLAY: &str = "Play";
const TO_BEGINNING: &str = "Go to Beginning";
const EDITOR: &str = "Editor";
/// How a recorded note begins in the editor: "Note at 3 bars 2 beats, C2".
const A_NOTE: &str = "Note at ";
const NEW_TRACK: &str = "New Tracks…";
const CREATE: &str = "Create";
/// The kind of track that is played on keys. All others but the drummer listen to the microphone.
const PLAYED_ON_KEYS: &str = "Software Instrument";
const LIBRARY: &str = "Library";
/// Before the name of a sound that would have to be fetched first.
const NOT_HERE: &str = "downloadable ";

/// Every part begins with the third bar, so that all of them fit together. Before that it listens to the beat.
const FIRST_BAR: u32 = 2;
const BEATS_HEARD: usize = 4;
/// So long the apps take from a key to its note. Measured in GarageBand 10.4.15: 20 to 24 ms, always the same.
const BEHIND: Duration = Duration::from_millis(22);
/// So late a key may be before a take is worth nothing.
const LATE: Duration = Duration::from_millis(40);
const APPEARS: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 3000 });
const BEGINS: Duration = Duration::from_secs(9);
/// Octaves from the lowest one. So often down, and it is there wherever it was.
const OCTAVES: u8 = 10;
const LOOKS: Duration = Duration::from_millis(3);
/// Bar and beat change one after the other. What stands there for so short a time is half of the old and half of the new.
const HALF: Duration = Duration::from_millis(40);
const WINDOW: Limits = Limits { visited: 3000, listed: 900, depth: 30, children: 400, total: Duration::from_millis(2000) };

pub(crate) enum Played {
    /// So many notes stand there now.
    Recorded(usize),
    /// It was played to the end, and nobody can see what came of it.
    Unseen,
    /// Why not. For the model and the user.
    Not(&'static str),
}

pub(crate) struct Musician<'a> {
    pub hand: &'a Hand,
    pub app: &'a App,
    pub stop: StopToken,
}

impl Musician<'_> {
    fn all(&self) -> Vec<Element> {
        self.hand.reader.read(self.app, WINDOW).map(|tree| tree.elements).unwrap_or_default()
    }
    fn named(&self, name: &str) -> Option<Element> {
        self.all().into_iter().find(|element| element.label.eq_ignore_ascii_case(name))
    }
    fn has_piano(&self) -> bool {
        self.hand.reader.window_named(self.app, PIANO).is_some()
    }
    fn is_in_front(&self) -> bool {
        self.hand.apps.front().is_some_and(|front| front.pid == self.app.pid)
    }

    /// Chooses what the menus call this, wherever it stands in them.
    fn choose(&self, command: &str) -> Result<bool> {
        let all = self.hand.reader.menu_list(self.app)?;
        let Some(path) = crate::offers::meant(&all, command).map(|one| one.path.clone()) else { return Ok(false) };
        let Some(item) = self.hand.reader.menu_item(self.app, &path)? else { return Ok(false) };
        self.hand.reader.perform(&item, Action::Press)?;
        Ok(true)
    }

    fn until(&self, is_so: impl Fn() -> bool) -> Result<bool> {
        let end = Instant::now() + APPEARS;
        loop {
            self.hand.signal.check(self.stop)?;
            if is_so() {
                return Ok(true);
            }
            if Instant::now() > end {
                return Ok(false);
            }
            thread::sleep(Duration::from_millis(40));
        }
    }

    /// Makes a track that is played on keys. False if it is not sure that it would be one: a track of another kind records the room.
    pub fn new_track(&self) -> Result<bool> {
        if !self.is_in_front() || !self.choose(NEW_TRACK)? || !self.until(|| self.named(CREATE).is_some())? {
            return Ok(false);
        }
        let kind = || self.all().into_iter().find(|element| element.label.contains(PLAYED_ON_KEYS));
        let is_on = || kind().is_some_and(|kind| kind.states.iter().any(|state| matches!(state, State::On | State::Selected)));
        if !is_on()
            && let Some(kind) = kind()
        {
            self.hand.reader.perform(&kind, Action::Press)?;
        }
        if !self.until(is_on)? {
            return Ok(false);
        }
        let Some(create) = self.named(CREATE) else { return Ok(false) };
        self.hand.reader.perform(&create, Action::Press)?;
        self.until(|| self.named(CREATE).is_none())
    }

    /// The sounds as they stand there: kinds of them in the first list, and in the next one those of the kind that is chosen. Only what is on this
    /// computer and can be seen.
    fn library(&self) -> Vec<Vec<Element>> {
        let all = self.all();
        let Some(place) = all.iter().position(|element| element.role == Role::List && element.label == LIBRARY) else { return vec![] };
        let mut lists: Vec<Vec<Element>> = vec![];
        for element in all[place + 1..].iter().take_while(|element| element.depth > all[place].depth) {
            match (element.role, lists.last_mut()) {
                (Role::List, _) => lists.push(vec![]),
                (_, Some(list)) if !element.label.starts_with(NOT_HERE) && !element.label.trim().is_empty() && element.visible.is_some() => {
                    list.push(element.clone())
                }
                _ => {}
            }
        }
        lists
    }

    /// Chooses a sound for the track. `pick` is asked twice, with what stands there: for the kind, and for one of that kind.
    pub fn sound(&self, pick: &dyn Fn(&[String]) -> Result<Option<usize>>, epoch: Epoch) -> Result<Option<String>> {
        if self.library().is_empty() && !(self.choose(LIBRARY)? && self.until(|| !self.library().is_empty())?) {
            return Ok(None);
        }
        let mut chosen = None;
        for step in 0..2 {
            let before: Vec<String> = self.library().get(1).map(|list| list.iter().map(|one| one.label.clone()).collect()).unwrap_or_default();
            let lists = self.library();
            let Some(list) = lists.get(step).filter(|list| !list.is_empty()) else { return Ok(None) };
            let names: Vec<String> = list.iter().map(|one| helios_actions::text::clean(&one.label)).collect();
            let Some(one) = pick(&names)?.and_then(|place| list.get(place)) else { return Ok(None) };
            let Some(at) = one.visible.map(|part| part.center()).filter(|_| self.is_in_front()) else { return Ok(None) };
            self.hand.fingers.click(at, false, 1, true, epoch)?;
            if step == 0 {
                // The same kind once more changes nothing, and that is no fault.
                self.until(|| self.library().get(1).is_some_and(|list| !list.is_empty() && !list.iter().map(|one| &one.label).eq(before.iter())))?;
            }
            chosen = Some(one.label.clone());
        }
        Ok(chosen)
    }

    /// Switches one of the buttons for playing, and sees whether it has changed.
    fn switch(&self, name: &str, on: bool) -> Result<bool> {
        let is_on = || self.named(name).map(|element| element.states.contains(&State::On));
        match is_on() {
            Some(now) if now == on => return Ok(true),
            None => return Ok(false),
            _ => {}
        }
        let Some(button) = self.named(name) else { return Ok(false) };
        self.hand.reader.perform(&button, Action::Press)?;
        self.until(|| is_on() == Some(on))
    }

    /// When the song has begun, counted from `begin`. It looks at the numbers for bar and beat as often as it can.
    fn listen(&self, begin: Instant, bpm: u32) -> Result<Option<f64>> {
        let (Some(bar), Some(beat)) = (self.named(BAR_SHOWN), self.named(BEAT_SHOWN)) else { return Ok(None) };
        let read = || -> Option<u32> {
            let number = |element: &Element| self.hand.reader.look_again(element)?.value?.trim().parse::<u32>().ok();
            Some(number(&bar)?.checked_sub(1)? * (BAR / 4) + number(&beat)?.checked_sub(1)?)
        };
        let (mut seen, mut last, mut before): (Vec<Seen>, _, _) = (vec![], read(), begin.elapsed());
        while begin.elapsed() < BEGINS {
            self.hand.signal.check(self.stop)?;
            let asked = begin.elapsed();
            let now = read();
            let there = begin.elapsed();
            if now != last
                && let Some(beat) = now
            {
                let since = match seen.last() {
                    Some(half) if there.saturating_sub(half.there) < HALF => seen.pop().map_or(before, |half| half.before),
                    _ => before,
                };
                seen.push(Seen { before: since, there, beat });
            }
            // The last one may be half of two until the next look.
            if seen.len() >= BEATS_HEARD && seen.last().is_some_and(|last| there.saturating_sub(last.there) > HALF) {
                // What stood there before the song began, and its first number, belong to another place of the song.
                let whole = &seen[seen.len() - (BEATS_HEARD - 1)..];
                return Ok(music::first_beat(whole, bpm).map(|(at, _)| at));
            }
            (last, before) = (now.or(last), asked);
            thread::sleep(LOOKS);
        }
        Ok(None)
    }

    fn notes(&self) -> usize {
        self.all().iter().filter(|element| element.label.starts_with(A_NOTE)).count()
    }

    /// Plays these notes on the track that is chosen, from its third bar on, and records them.
    pub fn play(&self, notes: &[Note], epoch: Epoch) -> Result<Played> {
        if !self.is_in_front() {
            return Ok(Played::Not("the music app is not in front"));
        }
        if !self.has_piano() && !(self.choose(PIANO)? && self.until(|| self.has_piano())?) {
            return Ok(Played::Not("the piano on the keys could not be opened"));
        }
        let Some(bpm) =
            self.named(TEMPO).and_then(|tempo| tempo.value?.trim().parse::<f64>().ok()).map(|bpm| bpm.round() as u32).filter(|bpm| (30..=300).contains(bpm))
        else {
            return Ok(Played::Not("the tempo cannot be read"));
        };
        let (low, strokes) = music::on_keys(notes, bpm);
        // To the lowest octave first. Nowhere can be read which one it is.
        let octave = |key: &str| helios_actions::Combo::parse(key).ok_or_else(|| Problem::new(ErrorCode::Unsupported));
        self.hand.fingers.press(&octave("z")?, OCTAVES, epoch)?;
        if low >= 12 {
            self.hand.fingers.press(&octave("x")?, low / 12, epoch)?;
        }
        if let Some(button) = self.named(TO_BEGINNING) {
            self.hand.reader.perform(&button, Action::Press)?;
        }
        let begin = Instant::now();
        if !self.switch(RECORD, true)? {
            return Ok(Played::Not("the recording did not begin"));
        }
        let taken = self.take(&strokes, (begin, bpm), epoch);
        // However it went, nothing goes on recording.
        let has_ended = self.switch(PLAY, false);
        let late = match taken? {
            Ok(late) => late,
            Err(why) => return Ok(Played::Not(why)),
        };
        if !has_ended? {
            return Ok(Played::Not("the recording could not be ended"));
        }
        if late > LATE {
            return Ok(Played::Not("this computer was too busy to keep the time"));
        }
        // The new piece of the track is chosen by itself, and the editor lists its notes.
        if self.notes() == 0 && self.choose(EDITOR)? {
            self.until(|| self.notes() > 0)?;
        }
        Ok(match self.notes() {
            0 => Played::Unseen,
            there if there == notes.len() => Played::Recorded(there),
            _ => Played::Not("not all notes are there"),
        })
    }

    /// From the running recording to the last note. How late the latest key was, or why it was given up.
    fn take(&self, strokes: &[music::Stroke], (begin, bpm): (Instant, u32), epoch: Epoch) -> Result<std::result::Result<Duration, &'static str>> {
        let Some(first) = self.listen(begin, bpm)? else { return Ok(Err("the beat cannot be seen")) };
        let bar = 4.0 * 60.0 / f64::from(bpm);
        let start = first + bar * f64::from(FIRST_BAR) - BEHIND.as_secs_f64();
        if start < begin.elapsed().as_secs_f64() {
            return Ok(Err("the beat was found too late"));
        }
        // The piano has gone, or another app has come: then the same letters would do something else.
        let asked = Cell::new(0u32);
        let goes_on = || {
            asked.set(asked.get() + 1);
            self.is_in_front() && self.has_piano()
        };
        let late = self.hand.fingers.play(strokes, begin + Duration::from_secs_f64(start), epoch, &goes_on)?;
        // The last note needs its end.
        thread::sleep(Duration::from_millis(150));
        Ok(Ok(late))
    }
}

#[cfg(test)]
#[path = "musician_tests.rs"]
pub(crate) mod tests;
