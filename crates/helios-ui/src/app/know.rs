//! Helios learns how the user sounds, from a few sentences they read aloud, and from then on does not listen to anybody else. It is off
//! until the user asks for it. What it keeps is a list of numbers that says how a voice sounds. No sound is kept, and no words.
use super::*;
use helios_core::settings::SPEAKS_SIMPLY;
use helios_voice::{Acquaintance, State, wrong_words};
use helios_voiceprint::{Known, Net, Voiceprint};
use std::{fs, io, path::PathBuf};

/// Long enough to tell a voice by, and with nothing in them that anybody would want done.
const SENTENCES: [&str; 8] = [
    "The old lighthouse stands on a cliff above the grey sea.",
    "Every morning my neighbour walks two small dogs around the lake.",
    "Fresh bread smells best when the kitchen window is still closed.",
    "Seven paper boats were floating slowly down the narrow river.",
    "My grandmother keeps her recipes in a blue tin on the shelf.",
    "The train was late again, so we shared a large cup of tea.",
    "In autumn the leaves turn yellow long before the first snow.",
    "A quiet voice can fill a room when everybody wants to hear it.",
];
/// For somebody who cannot read them: Helios says each one, and they say it after it. Short enough to be remembered, and long enough to tell a voice by.
const TO_REPEAT: [&str; 8] = [
    "The sun is very warm in the summer.",
    "I like to drink tea in the morning.",
    "The small dog runs around the big tree.",
    "We had fresh bread and butter for breakfast.",
    "The train to the city was late again.",
    "My sister has a red hat and a blue coat.",
    "In the winter the days are short and cold.",
    "The children are playing in the garden today.",
];
/// A sentence that was not understood so often counts all the same. Some people are hard to understand, and whether it was one and the same person is
/// decided by the sound alone.
const TRIES: u32 = 3;
/// So many of them have to sound like one and the same person.
const LEAST: usize = 5;
/// How much each has to be like all the others. The right person is above it in all but very few sentences.
const ALIKE: f32 = 0.35;

pub struct Knows {
    /// The one network for it.
    pub shelf: Shelf,
    pub who: Acquaintance,
    /// Where the voiceprint is kept.
    pub file: PathBuf,
}

/// While the user reads aloud.
#[derive(Default)]
struct Reading {
    step: usize,
    prints: Vec<[Voiceprint; 3]>,
    /// On which microphone each of them was read, and how loud.
    loudness: Vec<(String, f32, bool)>,
    /// What was wrong with the last one.
    again: &'static str,
    /// Helios says the sentences, and the user repeats them.
    repeats: bool,
    /// How often this one was tried.
    tries: u32,
    /// How often this one was said since the user last spoke, and when.
    said: (u32, Option<Instant>),
}
impl Reading {
    fn sentence(&self) -> Option<&'static str> {
        if self.repeats { &TO_REPEAT } else { &SENTENCES }.get(self.step).copied()
    }
}

pub(super) struct Know {
    knows: Knows,
    is_known: Cell<bool>,
    reading: RefCell<Option<Reading>>,
    /// How the last attempt ended, if it did not work.
    problem: Cell<&'static str>,
}

/// How the user sounds, a line for each voiceprint, and what is known of each microphone, a line for each that says "microphone". A
/// profile of before has one voiceprint and nothing else. A line that makes no sense costs only itself.
fn read_profile(file: &std::path::Path) -> (Option<Known>, String) {
    let (mut prints, mut places) = (vec![], String::new());
    for line in fs::read_to_string(file).unwrap_or_default().lines() {
        if line.starts_with("microphone ") {
            places = places + line + "\n";
        } else if let Some(print) = line.split_whitespace().map(|value| value.parse().ok()).collect::<Option<_>>().and_then(Voiceprint::new) {
            prints.push(print);
        }
    }
    (Known::new(prints), places)
}
fn write_profile(file: &std::path::Path, known: &Known, places: &str) -> io::Result<()> {
    helios_core::paths::private_folder(file.parent().unwrap_or(file))?;
    let fresh = file.with_extension("new");
    let _ = fs::remove_file(&fresh);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut all = String::new();
    for print in known.prints() {
        let words: Vec<_> = print.values().iter().map(|value| format!("{value:.6}")).collect();
        all = all + &words.join(" ") + "\n";
    }
    all += places;
    io::Write::write_all(&mut options.open(&fresh)?, all.as_bytes())?;
    fs::rename(fresh, file)
}

/// Those sentences that sound like the others, as one voiceprint for each way of hearing them. None if too few do: then it was not one
/// person, or there was too much noise. Which sentences those are is decided by how they sounded, not by the worsened copies.
fn together(prints: &[[Voiceprint; 3]]) -> Option<Known> {
    let fits = |place: &usize| {
        let others: Vec<_> = prints.iter().enumerate().filter(|(other, _)| other != place).map(|(_, one)| one[0].clone()).collect();
        Voiceprint::of_all(&others).is_some_and(|others| others.likeness(&prints[*place][0]) >= ALIKE)
    };
    let good: Vec<_> = (0..prints.len()).filter(fits).collect();
    if good.len() < LEAST {
        return None;
    }
    let of = |way: usize| Voiceprint::of_all(&good.iter().map(|place| prints[*place][way].clone()).collect::<Vec<_>>());
    Known::new(vec![of(0)?, of(1)?, of(2)?])
}

impl Know {
    /// The one with the network for it, which may be on its way.
    pub(super) fn shelf(&self) -> &Shelf {
        &self.knows.shelf
    }

    pub(super) fn new(knows: Knows) -> Self {
        let (user, places) = read_profile(&knows.file);
        let know = Self { is_known: Cell::new(user.is_some()), knows, reading: RefCell::default(), problem: Cell::default() };
        know.knows.who.set_user(user);
        know.knows.who.set_microphones(&places);
        if know.is_known.get() {
            know.load();
        }
        know
    }

    /// False if the network is not here or is broken.
    fn load(&self) -> bool {
        if !self.knows.who.has_net() {
            let model = self.knows.shelf.keeper().model();
            // Without it Helios listens to everybody, however faint.
            self.knows.who.set_net(model.and_then(|model| fs::read(model.weights).ok()).and_then(|file| Net::read(&file)));
        }
        self.knows.who.has_net()
    }

    pub(super) fn end(&self) {
        self.knows.shelf.end();
    }

    /// What is known of the user's voice, for whoever decides what is listened to.
    pub(super) fn who(&self) -> Acquaintance {
        self.knows.who.clone()
    }

    /// The sentence the user has to read now, for the orb.
    pub(super) fn sentence(&self) -> Option<String> {
        let reading = self.reading.borrow();
        reading.as_ref().and_then(|reading| {
            let how = if reading.repeats { "Say after me" } else { "Read aloud" };
            Some(format!("{}{how}: “{}”", reading.again, reading.sentence()?))
        })
    }

    /// Keeps what has been learned of a microphone meanwhile.
    pub(super) fn keep_learned(&self) {
        if self.knows.who.take_changed()
            && self.is_known.get()
            && let (Some(known), _) = read_profile(&self.knows.file)
        {
            // Nobody has to hear of it if this fails: then it is learned again.
            let _ = write_profile(&self.knows.file, &known, &self.knows.who.microphones());
        }
    }

    fn stop_reading(&self) {
        self.reading.take();
        self.knows.who.learn(false);
    }
}

impl App {
    fn know(&self) -> Option<&Know> {
        self.voice.as_ref()?.know.as_ref()
    }

    /// The one button for it: get the network, read, break off, or forget.
    pub(super) fn change_known(&self) {
        let (Some(voice), Some(know)) = (&self.voice, self.know()) else { return };
        know.problem.set("");
        let name = &know.knows.shelf.rows()[0].entry.name;
        match know.knows.shelf.rows()[0].standing {
            _ if know.reading.borrow().is_some() => self.end_voice(),
            _ if know.is_known.get() && know.knows.who.has_net() => self.forget_voice(),
            Standing::Away | Standing::Paused(_) => know.knows.shelf.want(name),
            Standing::Coming(_) => know.knows.shelf.pause(name),
            // The voice is known, but not what it takes to compare it.
            Standing::Here | Standing::On if know.is_known.get() => {
                know.knows.shelf.want(name);
                if !know.load() {
                    know.knows.shelf.remove(name);
                    know.knows.shelf.want(name);
                }
            }
            Standing::Here | Standing::On => {
                know.knows.shelf.want(name);
                if self.model.borrow().can_stop() {
                    know.problem.set("Helios is still working. Try again when it is done.");
                } else if !know.load() {
                    know.knows.shelf.remove(name); // it is not what it should be, so it has to be fetched again
                } else {
                    self.end_voice();
                    know.knows.who.learn(true);
                    *know.reading.borrow_mut() = Some(Reading { repeats: self.settings.get(&SPEAKS_SIMPLY), ..Reading::default() });
                    voice.control.borrow_mut().set_learns(true);
                    self.start_voice(false);
                    // The microphone may not be allowed yet, or may be taken.
                    self.voice_has_ended();
                }
            }
        }
        self.refresh_settings();
    }

    /// Something has arrived or is gone.
    pub(super) fn known_changed(&self) {
        if let Some(know) = self.know().filter(|know| know.is_known.get()) {
            know.load();
        }
        self.refresh_settings();
    }

    fn forget_voice(&self) {
        let Some(know) = self.know() else { return };
        match fs::remove_file(&know.knows.file) {
            Err(problem) if problem.kind() != io::ErrorKind::NotFound => know.problem.set("Your voice could not be deleted. Look into the folder of Helios."),
            _ => {
                know.knows.who.set_user(None);
                know.knows.who.set_net(None);
                know.is_known.set(false);
            }
        }
    }

    /// Whatever ends the listening ends the reading as well: Escape, a stop, a corner of the screen.
    pub(super) fn voice_has_ended(&self) {
        let (Some(voice), Some(know)) = (&self.voice, self.know()) else { return };
        if know.reading.borrow().is_some() && voice.state() == State::Off {
            know.stop_reading();
            voice.control.borrow_mut().set_learns(false);
            self.refresh_settings();
        }
    }

    /// Something was read aloud. Whether it was the sentence decides whether it counts.
    pub(super) fn was_read(&self, words: &str) {
        let Some(know) = self.know() else { return };
        let (print, loudness) = (know.knows.who.take_heard(), know.knows.who.take_read());
        let all = {
            let mut reading = know.reading.borrow_mut();
            let Some(reading) = reading.as_mut() else { return };
            let Some(sentence) = reading.sentence() else { return };
            let (wrong, meant) = wrong_words(sentence, words);
            // Whoever speaks too early again and again may be Helios itself, in a room with an echo. That must not go on for ever.
            reading.said = (if words.is_empty() { reading.said.0 } else { 0 }, None);
            reading.tries += u32::from(!words.is_empty());
            let counts_anyway = reading.repeats && reading.tries >= TRIES && !words.is_empty();
            reading.again = match print {
                _ if words.is_empty() => "Wait until I am done. ",
                _ if wrong * 5 > meant * 2 && !counts_anyway => "Not quite. ",
                None => "A little slower. ",
                Some(prints) => {
                    reading.prints.push(prints);
                    reading.loudness.extend(loudness);
                    reading.step += 1;
                    reading.tries = 0;
                    ""
                }
            };
            (reading.step == SENTENCES.len()).then(|| (reading.repeats, std::mem::take(&mut reading.prints), std::mem::take(&mut reading.loudness)))
        };
        if let Some((repeats, prints, loudness)) = all {
            match together(&prints) {
                Some(known) => {
                    // The user is set first: nothing is learned of a microphone without one.
                    know.knows.who.set_user(Some(known.clone()));
                    know.knows.who.learned(&loudness);
                    match write_profile(&know.knows.file, &known, &know.knows.who.microphones()) {
                        Ok(()) => know.is_known.set(true),
                        Err(_) => {
                            know.knows.who.set_user(None);
                            know.problem.set("Your voice could not be saved. Is the disk full?");
                        }
                    }
                }
                None => know.problem.set("The sentences did not sound like one person. Try again where it is quiet."),
            }
            self.end_voice();
            self.voice_has_ended();
            if repeats {
                let problem = know.problem.get();
                self.say(helios_voice::Reply::Result, if problem.is_empty() { "Thank you. Now I know your voice." } else { problem }, true);
            }
        }
        self.refresh_settings();
    }

    /// Says the sentence that is to be repeated, as soon as the microphone is open and nobody speaks, and once more if nothing comes.
    pub(super) fn mind_repeating(&self, voice: &Voice, now: Instant) {
        let Some(know) = self.know() else { return };
        let is_quiet = voice.state() == State::Listening;
        let words = {
            let mut reading = know.reading.borrow_mut();
            let Some(reading) = reading.as_mut().filter(|reading| reading.repeats) else { return };
            let (times, since) = reading.said;
            if !is_quiet {
                if since.is_some() {
                    reading.said.1 = Some(now); // from the end of it on
                }
                return;
            }
            if since.is_some_and(|since| now.saturating_duration_since(since) < tunables::REPEATS_AFTER) {
                return;
            }
            reading.said = (times + 1, Some(now));
            reading.sentence().filter(|_| times < tunables::REPEATS).map(|sentence| match () {
                () if since.is_none() && !reading.again.is_empty() => format!("{}{sentence}", reading.again),
                () if times > 0 => format!("Once more: {sentence}"),
                () if reading.step == 0 => format!("I will say eight sentences. Please say each one after me. {sentence}"),
                () => sentence.to_string(),
            })
        };
        let Some(words) = words else {
            know.problem.set("Helios has heard nothing. Try again when you have time.");
            self.end_voice();
            return self.voice_has_ended();
        };
        self.say(helios_voice::Reply::Question, &words, true);
    }

    pub(super) fn refresh_known(&self, window: &SettingsWindow) {
        let Some(know) = self.know() else { return };
        let row = &know.knows.shelf.rows()[0];
        let reading = know.reading.borrow().as_ref().map(|reading| reading.step);
        let (detail, button) = match (&row.standing, reading) {
            (_, Some(step)) => (format!("Sentence {} of {}. It stands beside the orb.", step + 1, SENTENCES.len()), "Cancel"),
            _ if know.is_known.get() && know.knows.who.has_net() => (
                "Helios knows how you sound and how loud you usually are, and leaves out what others say. No recording is kept. From very short sentences it cannot tell who spoke."
                    .into(),
                "Forget it",
            ),
            (Standing::Coming(_), _) => words::knowing(row),
            _ if know.is_known.get() => ("The file that tells voices apart is gone, so Helios listens to everybody.".into(), "Get it again"),
            (Standing::Here | Standing::On, _) if self.settings.get(&SPEAKS_SIMPLY) => {
                ("Helios says eight short sentences, and you say each one after it. That takes two minutes.".into(), "Start")
            }
            (Standing::Here | Standing::On, _) => ("You read eight short sentences aloud. That takes a minute.".into(), "Start"),
            _ => words::knowing(row),
        };
        let problem = know.problem.get();
        window.set_knows(if problem.is_empty() { detail } else { problem.into() }.into());
        window.set_knows_button(button.into());
        window.set_knows_failed(!problem.is_empty() || row.problem.is_some() || know.is_known.get() && !know.knows.who.has_net());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn like(place: usize, noise: usize) -> Voiceprint {
        Voiceprint::new(
            (0..256)
                .map(|at| {
                    if at == place {
                        1.0
                    } else if at == noise {
                        0.6
                    } else {
                        0.0
                    }
                })
                .collect(),
        )
        .unwrap()
    }

    fn thrice(place: usize, noise: usize) -> [Voiceprint; 3] {
        [like(place, noise), like(place + 1, noise), like(place + 2, noise)]
    }

    #[test]
    fn one_person_is_enough_and_two_are_too_many() {
        let same: Vec<_> = (0..8).map(|noise| thrice(100, noise)).collect();
        let known = together(&same).unwrap();
        assert_eq!(known.prints().len(), 3);
        // The worsened copies count as much as the good one.
        assert!([100, 101, 102].iter().all(|place| known.likeness(&like(*place, 50)) > 0.8));
        // A cough, or somebody who called in between, falls out, with all that was made of it.
        let mut mixed = same.clone();
        mixed[3] = thrice(200, 9);
        assert!(together(&mixed).unwrap().likeness(&like(201, 9)) < 0.1);
        let strangers: Vec<_> = (0..8).map(|who| thrice(who * 20, 255)).collect();
        assert!(together(&strangers).is_none_or(|known| known.likeness(&strangers[0][0]) < 0.9) && together(&same[..4]).is_none());
    }

    #[test]
    fn a_profile_of_before_with_one_print_still_loads() {
        let file = std::env::temp_dir().join(format!("helios-old-{}", std::process::id())).join("voiceprint.txt");
        let numbers: Vec<_> = like(3, 4).values().iter().map(|value| format!("{value:.6}")).collect();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, numbers.join(" ")).unwrap();
        let (known, places) = read_profile(&file);
        assert_eq!((known.unwrap().prints().len(), places.as_str()), (1, ""));
        // A line that is broken costs only itself.
        fs::write(&file, format!("{}\nmicrophone what\n1 2 three\n", numbers.join(" "))).unwrap();
        let (known, places) = read_profile(&file);
        assert_eq!((known.unwrap().prints().len(), places.as_str()), (1, "microphone what\n"));
        fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_voiceprint_is_kept_for_the_user_alone() {
        let file = std::env::temp_dir().join(format!("helios-print-{}", std::process::id())).join("voiceprint.txt");
        let known = Known::new(vec![like(3, 4), like(5, 6), like(7, 8)]).unwrap();
        write_profile(&file, &known, "microphone -20.00 3 0 0 desk\n").unwrap();
        let (read, places) = read_profile(&file);
        assert!(read.unwrap().likeness(&like(5, 6)) > 0.9999 && places == "microphone -20.00 3 0 0 desk\n");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        fs::write(&file, "1 2 three").unwrap();
        assert!(read_profile(&file).0.is_none());
        fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    /// Helios has to understand them, and the network needs a second and a half of each.
    #[test]
    fn the_sentences_are_long_enough() {
        assert!(TO_REPEAT.iter().all(|sentence| (8..=11).contains(&sentence.split_whitespace().count()) && helios_voice::sentences(sentence).len() == 1));
        assert!(SENTENCES.iter().all(|sentence| (9..=14).contains(&sentence.split_whitespace().count()) && sentence.len() < 70));
    }
}
