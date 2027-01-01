//! Plays on the piano that music apps put onto the keys of the computer, and records it there, like a person would. It opens that piano, starts the
//! recording by its button, listens to the beat on the screen, and plays in time with it. A model is asked for none of this: it is far too slow.
//!
//! The letters it presses are shortcuts as soon as the piano is not there. So the piano has to be seen before the first key and again and again while it
//! plays. And it says that something was recorded only if the notes stand there afterwards.
use crate::act::Hand;
use helios_core::{Epoch, ErrorCode, Problem, Result, StopToken};
use helios_fast::music::{self, BAR, Note, Seen};
use helios_platform::{Action, App, Element, Limits, Role, State, Value};
use std::{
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
const TO_BEGINNING: [&str; 2] = ["Go to Beginning", "Return to Beginning"];
/// The song runs round and round in a part of it. Nothing can be played in from the first bar on then.
const CYCLE: &str = "Cycle";
const EDITOR: &str = "Editor";
/// How a recorded note begins in the editor: "Note at 3 bars 2 beats, C2".
const A_NOTE: &str = "Note at ";
const NEW_TRACK: [&str; 2] = ["New Track…", "New Tracks…"];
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
/// So often it tries to end a recording, and so long it waits for that each time.
const ENDS: usize = 3;
const ENDED: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 600 });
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

/// `epoch` is from the moment the piece was wanted. As soon as the user takes over, pauses or stops, nothing more is pressed for all of it.
pub(crate) struct Musician<'a> {
    pub hand: &'a Hand,
    pub app: &'a App,
    pub epoch: Epoch,
    pub stop: StopToken,
}

/// A recording that runs. However this ends, with a stop, a fault or the last note, the recording ends with it: nobody wants to find it running for hours.
struct Recording<'a>(&'a Musician<'a>);
impl Recording<'_> {
    /// Whether it runs. None if that cannot be read at this moment: then nobody may say that it has ended.
    fn runs(&self) -> Option<bool> {
        let all = self.0.all();
        let is_on = |name: &str| all.iter().find(|element| element.label.eq_ignore_ascii_case(name)).map(|button| button.states.contains(&State::On));
        Some(is_on(RECORD)? | is_on(PLAY)?)
    }

    /// True only if it was seen that it has ended. It does not ask whether it may: ending is always allowed. And it presses only while it is seen to run,
    /// because the same button starts the song.
    fn end(&self) -> bool {
        for _ in 0..ENDS {
            match self.runs() {
                Some(false) => return true,
                Some(true) => {
                    if let Some(play) = self.0.named(PLAY) {
                        _ = self.0.hand.reader.perform(&play, Action::Press);
                    }
                }
                None => {}
            }
            let end = Instant::now() + ENDED;
            while Instant::now() < end && self.runs() != Some(false) {
                thread::sleep(Duration::from_millis(30));
            }
        }
        self.runs() == Some(false)
    }
}
impl Drop for Recording<'_> {
    fn drop(&mut self) {
        self.end();
    }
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

    /// Nothing is pressed while anything holds Helios, or after the user had the Mac in between.
    fn may(&self) -> Result<()> {
        self.hand.signal.check(self.stop)?;
        if self.hand.arbiter.current().is_some() || self.hand.arbiter.epoch() != self.epoch { Err(Problem::new(ErrorCode::Stopped)) } else { Ok(()) }
    }
    fn press(&self, element: &Element) -> Result<()> {
        self.may()?;
        self.hand.reader.perform(element, Action::Press)
    }

    /// The song runs at this tempo then. The one of the piece if the app takes it, or its own. None if it cannot be read.
    pub fn tempo(&self, wanted: u32) -> Result<Option<u32>> {
        let read = || {
            let shown = self.named(TEMPO)?.value?.trim().parse::<f64>().ok()?.round();
            Some(shown as u32).filter(|bpm| (30..=300).contains(bpm))
        };
        let Some(now) = read() else { return Ok(None) };
        if now != wanted
            && let Some(tempo) = self.named(TEMPO)
        {
            self.may()?;
            // Not every app listens to that. What counts is what stands there afterwards.
            _ = self.hand.reader.set(&tempo, Value::Number(f64::from(wanted)));
            self.until(|| read() == Some(wanted))?;
        }
        Ok(read())
    }

    /// Chooses what the menus call this, wherever it stands in them.
    fn choose(&self, command: &str) -> Result<bool> {
        let all = self.hand.reader.menu_list(self.app)?;
        let Some(path) = crate::offers::meant(&all, command).map(|one| one.path.clone()) else { return Ok(false) };
        let Some(item) = self.hand.reader.menu_item(self.app, &path)? else { return Ok(false) };
        self.press(&item)?;
        Ok(true)
    }

    /// The same under one of these names: they change from one version of an app to the next.
    fn choose_one(&self, commands: &[&str]) -> Result<bool> {
        for command in commands {
            if self.choose(command)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Switches going round in a part of the song on or off. Whether it was the other way before.
    fn cycle(&self, on: bool) -> Result<bool> {
        let is_on = || self.named(CYCLE).map(|button| button.states.contains(&State::On));
        if is_on().is_none_or(|is| is == on) {
            return Ok(false);
        }
        if let Some(button) = self.named(CYCLE) {
            self.press(&button)?;
        }
        self.until(|| is_on() == Some(on))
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
        if !self.is_in_front() || !self.choose_one(&NEW_TRACK)? || !self.until(|| self.named(CREATE).is_some())? {
            return Ok(false);
        }
        let kind = || self.all().into_iter().find(|element| element.label.contains(PLAYED_ON_KEYS));
        let is_on = || kind().is_some_and(|kind| kind.states.iter().any(|state| matches!(state, State::On | State::Selected)));
        if !is_on()
            && let Some(kind) = kind()
        {
            self.press(&kind)?;
        }
        if !self.until(is_on)? {
            return Ok(false);
        }
        let Some(create) = self.named(CREATE) else { return Ok(false) };
        self.press(&create)?;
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
    pub fn sound(&self, pick: &dyn Fn(&[String]) -> Result<Option<usize>>) -> Result<Option<String>> {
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
            // The model has taken its time. The list may have moved, and something else may lie over it by now.
            let now = self.library().get(step).and_then(|list| list.iter().find(|now| now.label == one.label).cloned());
            let Some(at) = now.as_ref().and_then(|now| now.visible).map(|part| part.center()) else { return Ok(None) };
            let lies_there = self.hand.reader.at(self.app, at)?.is_some_and(|found| found.label.trim() == one.label.trim());
            if !lies_there || !self.is_in_front() || self.hand.around.owner_at(at) != Some(self.app.pid) {
                return Ok(None);
            }
            self.may()?;
            self.hand.fingers.click(at, false, 1, true, self.epoch)?;
            if step == 0 {
                // The same kind once more changes nothing, and that is no fault.
                self.until(|| self.library().get(1).is_some_and(|list| !list.is_empty() && !list.iter().map(|one| &one.label).eq(before.iter())))?;
            }
            chosen = Some(one.label.clone());
        }
        Ok(chosen)
    }

    /// Presses the button that records. What comes back ends the recording in the end, also if nobody could see that it has begun.
    fn record(&self) -> Result<(Recording<'_>, bool)> {
        let Some(button) = self.named(RECORD) else { return Ok((Recording(self), false)) };
        self.may()?;
        let recording = Recording(self);
        self.hand.reader.perform(&button, Action::Press)?;
        let has_begun = self.until(|| self.named(RECORD).is_some_and(|button| button.states.contains(&State::On)))?;
        Ok((recording, has_begun))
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
    pub fn play(&self, notes: &[Note], bpm: u32) -> Result<Played> {
        if !self.is_in_front() {
            return Ok(Played::Not("the music app is not in front"));
        }
        let was_cycling = self.cycle(false)?;
        let played = self.play_once(notes, bpm);
        // As the user had it.
        if was_cycling {
            let _ = self.cycle(true);
        }
        played
    }

    fn play_once(&self, notes: &[Note], bpm: u32) -> Result<Played> {
        if !self.has_piano() && !(self.choose(PIANO)? && self.until(|| self.has_piano())?) {
            return Ok(Played::Not("the piano on the keys could not be opened"));
        }
        if self.named(RECORD).is_none_or(|button| button.states.contains(&State::On)) {
            return Ok(Played::Not("a recording runs already, or nothing here records"));
        }
        let (low, strokes) = music::on_keys(notes, bpm);
        // To the lowest octave first. Nowhere can be read which one it is.
        let octave = |key: &str| helios_actions::Combo::parse(key).ok_or_else(|| Problem::new(ErrorCode::Unsupported));
        self.may()?;
        self.hand.fingers.press(&octave("z")?, OCTAVES, self.epoch)?;
        if low >= 12 {
            self.hand.fingers.press(&octave("x")?, low / 12, self.epoch)?;
        }
        if let Some(button) = TO_BEGINNING.iter().find_map(|name| self.named(name)) {
            self.press(&button)?;
        }
        let begin = Instant::now();
        let (recording, has_begun) = self.record()?;
        let taken = if has_begun { self.take(&strokes, (begin, bpm)) } else { Ok(Err("the recording did not begin")) };
        // First of all it has to end, and if it does not, nothing else is worth saying.
        if !recording.end() {
            return Ok(Played::Not("nobody can see whether the recording has ended. Please look, and press the button that stops it"));
        }
        let late = match taken? {
            Ok(late) => late,
            Err(why) => return Ok(Played::Not(why)),
        };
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
    fn take(&self, strokes: &[music::Stroke], (begin, bpm): (Instant, u32)) -> Result<std::result::Result<Duration, &'static str>> {
        let Some(first) = self.listen(begin, bpm)? else { return Ok(Err("the beat cannot be seen")) };
        let bar = 4.0 * 60.0 / f64::from(bpm);
        let start = first + bar * f64::from(FIRST_BAR) - BEHIND.as_secs_f64();
        if start < begin.elapsed().as_secs_f64() {
            return Ok(Err("the beat was found too late"));
        }
        // The piano has gone, or another app has come: then the same letters would do something else.
        let goes_on = || self.is_in_front() && self.has_piano();
        let late = self.hand.fingers.play(strokes, begin + Duration::from_secs_f64(start), self.epoch, &goes_on)?;
        // The last note needs its end.
        thread::sleep(Duration::from_millis(150));
        Ok(Ok(late))
    }
}

#[cfg(test)]
#[path = "musician_tests.rs"]
pub(crate) mod tests;
