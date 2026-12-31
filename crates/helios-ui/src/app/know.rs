//! Helios learns how the user sounds, from a few sentences they read aloud, and from then on does not listen to anybody else. It is off
//! until the user asks for it. What it keeps is a list of numbers that says how a voice sounds. No sound is kept, and no words.
use super::*;
use helios_voice::{Acquaintance, State, wrong_words};
use helios_voiceprint::{Net, Voiceprint};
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
    prints: Vec<Voiceprint>,
    /// What was wrong with the last one.
    again: &'static str,
}

pub(super) struct Know {
    knows: Knows,
    is_known: Cell<bool>,
    reading: RefCell<Option<Reading>>,
    /// How the last attempt ended, if it did not work.
    problem: Cell<&'static str>,
}

fn read_print(file: &std::path::Path) -> Option<Voiceprint> {
    Voiceprint::new(fs::read_to_string(file).ok()?.split_whitespace().map(|value| value.parse().ok()).collect::<Option<_>>()?)
}
fn write_print(file: &std::path::Path, print: &Voiceprint) -> io::Result<()> {
    helios_core::paths::private_folder(file.parent().unwrap_or(file))?;
    let fresh = file.with_extension("new");
    let _ = fs::remove_file(&fresh);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let words: Vec<_> = print.values().iter().map(|value| format!("{value:.6}")).collect();
    io::Write::write_all(&mut options.open(&fresh)?, words.join(" ").as_bytes())?;
    fs::rename(fresh, file)
}

/// Those that sound like the others, as one. None if too few do: then it was not one person, or there was too much noise.
fn together(prints: &[Voiceprint]) -> Option<Voiceprint> {
    let fits = |place: &usize| {
        let others: Vec<_> = prints.iter().enumerate().filter(|(other, _)| other != place).map(|(_, print)| print.clone()).collect();
        Voiceprint::of_all(&others).is_some_and(|others| others.likeness(&prints[*place]) >= ALIKE)
    };
    let good: Vec<_> = (0..prints.len()).filter(fits).map(|place| prints[place].clone()).collect();
    if good.len() < LEAST { None } else { Voiceprint::of_all(&good) }
}

impl Know {
    /// The one with the network for it, which may be on its way.
    pub(super) fn shelf(&self) -> &Shelf {
        &self.knows.shelf
    }

    pub(super) fn new(knows: Knows) -> Self {
        let user = read_print(&knows.file);
        let know = Self { is_known: Cell::new(user.is_some()), knows, reading: RefCell::default(), problem: Cell::default() };
        know.knows.who.set_user(user);
        if know.is_known.get() {
            know.load();
        }
        know
    }

    /// False if the network is not here or is broken.
    fn load(&self) -> bool {
        if !self.knows.who.has_net()
            && let Some(model) = self.knows.shelf.keeper().model()
        {
            self.knows.who.set_net(fs::read(model.weights).ok().and_then(|file| Net::read(&file)));
        }
        self.knows.who.has_net()
    }

    pub(super) fn end(&self) {
        self.knows.shelf.end();
    }

    /// The sentence the user has to read now, for the orb.
    pub(super) fn sentence(&self) -> Option<String> {
        let reading = self.reading.borrow();
        reading.as_ref().and_then(|reading| Some(format!("{}Read aloud: “{}”", reading.again, SENTENCES.get(reading.step)?)))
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
                    *know.reading.borrow_mut() = Some(Reading::default());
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
        let print = know.knows.who.take_heard();
        let all = {
            let mut reading = know.reading.borrow_mut();
            let Some(reading) = reading.as_mut() else { return };
            let (wrong, meant) = wrong_words(SENTENCES[reading.step], words);
            reading.again = match print {
                _ if wrong * 5 > meant * 2 => "Not quite. ",
                None => "A little slower. ",
                Some(print) => {
                    reading.prints.push(print);
                    reading.step += 1;
                    ""
                }
            };
            (reading.step == SENTENCES.len()).then(|| std::mem::take(&mut reading.prints))
        };
        if let Some(prints) = all {
            match together(&prints) {
                Some(print) => match write_print(&know.knows.file, &print) {
                    Ok(()) => {
                        know.knows.who.set_user(Some(print));
                        know.is_known.set(true);
                    }
                    Err(_) => know.problem.set("Your voice could not be saved. Is the disk full?"),
                },
                None => know.problem.set("The sentences did not sound like one person. Try again where it is quiet."),
            }
            self.end_voice();
            self.voice_has_ended();
        }
        self.refresh_settings();
    }

    pub(super) fn refresh_known(&self, window: &SettingsWindow) {
        let Some(know) = self.know() else { return };
        let row = &know.knows.shelf.rows()[0];
        let reading = know.reading.borrow().as_ref().map(|reading| reading.step);
        let (detail, button) = match (&row.standing, reading) {
            (_, Some(step)) => (format!("Sentence {} of {}. It stands beside the orb.", step + 1, SENTENCES.len()), "Cancel"),
            _ if know.is_known.get() && know.knows.who.has_net() => (
                "Helios knows your voice and leaves out what others say. From very short sentences it cannot tell, so those count from anybody.".into(),
                "Forget it",
            ),
            (Standing::Coming(_), _) => words::knowing(row),
            _ if know.is_known.get() => ("The file that tells voices apart is gone, so Helios listens to everybody.".into(), "Get it again"),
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

    #[test]
    fn one_person_is_enough_and_two_are_too_many() {
        let same: Vec<_> = (0..8).map(|noise| like(100, noise)).collect();
        let print = together(&same).unwrap();
        assert!(print.likeness(&like(100, 50)) > 0.8);
        // A cough, or somebody who called in between, falls out.
        let mut mixed = same.clone();
        mixed[3] = like(200, 9);
        assert!(together(&mixed).unwrap().likeness(&like(200, 9)) < 0.1);
        let strangers: Vec<_> = (0..8).map(|who| like(who * 20, 255)).collect();
        assert!(together(&strangers).is_none_or(|print| print.likeness(&strangers[0]) < 0.9) && together(&same[..4]).is_none());
    }

    #[test]
    fn a_voiceprint_is_kept_for_the_user_alone() {
        let file = std::env::temp_dir().join(format!("helios-print-{}", std::process::id())).join("voiceprint.txt");
        write_print(&file, &like(3, 4)).unwrap();
        assert!(read_print(&file).unwrap().likeness(&like(3, 4)) > 0.9999);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        fs::write(&file, "1 2 three").unwrap();
        assert!(read_print(&file).is_none());
        fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    /// Helios has to understand them, and the network needs a second and a half of each.
    #[test]
    fn the_sentences_are_long_enough() {
        assert!(SENTENCES.iter().all(|sentence| (9..=14).contains(&sentence.split_whitespace().count()) && sentence.len() < 70));
    }
}
