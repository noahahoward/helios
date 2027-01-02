//! The models Helios recommends. `scripts/update-catalog.py` writes the file, and only models that passed the tests of
//! `docs/findings/models.md` are in it.
use crate::memory::{self, Fit};
use helios_core::Json;
use helios_platform::Memory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Weights,
    Vision,
    /// A small model that guesses ahead for the large one, which then only checks. The answers stay the same and come sooner. The model also works without it.
    Drafter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFile {
    pub role: Role,
    pub repo: String,
    pub revision: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

impl ModelFile {
    pub fn address(&self) -> String {
        format!("https://huggingface.co/{}/resolve/{}/{}", self.repo, self.revision, self.path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// One sentence for somebody who has never heard of it.
    pub line: String,
    pub maker: String,
    pub sees: bool,
    pub hears: bool,
    pub licence: String,
    /// The first choice for its size.
    pub first: bool,
    /// From so many GB of memory on it comes before all others, whatever is the first choice below that.
    pub first_from: Option<u64>,
    /// The one to move up to on a computer with room for it.
    pub stronger: bool,
    pub architecture: String,
    pub files: Vec<ModelFile>,
}

impl Entry {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }
    pub fn file(&self, role: Role) -> Option<&ModelFile> {
        self.files.iter().find(|file| file.role == role)
    }
    /// Whether this computer is large enough for it, however full it is right now. An estimate, because the file is not here yet.
    pub fn suits(&self, machine: Memory) -> Fit {
        memory::estimate(self.bytes(), machine)
    }
    pub fn is_light(&self) -> bool {
        self.bytes() < 10_000_000_000
    }
}

pub fn all() -> Vec<Entry> {
    read(include_bytes!("../catalog.json")).expect("the catalogue is part of the program and tested")
}

/// The one model that writes down speech best on this computer. The larger one understands people better in company, and needs
/// about 3 GB beside the model that answers.
pub fn dictation(machine: Memory) -> Entry {
    let all = read(include_bytes!("../dictation.json")).expect("the catalogue is part of the program and tested");
    let is_large = machine.physical >= 32 * memory::GB;
    all.into_iter().find(|entry| entry.first == is_large).expect("there is one of each")
}

/// The model that finds places in a picture, beside the one that talks: `docs/findings/models.md`. None is needed.
pub fn pointing() -> Entry {
    read(include_bytes!("../pointing.json")).and_then(|all| all.into_iter().next()).expect("the catalogue is part of the program and tested")
}

/// Models that speak. None is needed: without one the voice of the system speaks.
pub fn voices() -> Vec<Entry> {
    read(include_bytes!("../voices.json")).expect("the catalogue is part of the program and tested")
}

/// The network that tells one voice from another.
pub fn voiceprint() -> Entry {
    read(include_bytes!("../voiceprint.json")).and_then(|all| all.into_iter().next()).expect("the catalogue is part of the program and tested")
}

/// A voice Helios can speak with. Several can belong to one model.
#[derive(Debug, PartialEq, Eq)]
pub struct Voice {
    pub name: &'static str,
    /// What it sounds like, and what is special about it.
    pub line: &'static str,
    /// The model that has it, by its name in the catalogue.
    pub model: &'static str,
    /// What the engine calls it. Empty if the model has only this one.
    pub code: &'static str,
    /// It speaks like whoever is heard in `SAMPLE`.
    pub copies: bool,
    /// One sentence of it as a WAV file, to be heard before anything is downloaded.
    pub clip: &'static [u8],
}

macro_rules! clip {
    ($name:literal) => {
        include_bytes!(concat!("../voices/", $name, ".wav"))
    };
}

/// All that can be chosen, the ones that answer fastest first.
pub static VOICES: &[Voice] = &[
    Voice { name: "Heart", line: "A warm voice, American.", model: "Kokoro", code: "af_heart", copies: false, clip: clip!("heart") },
    Voice { name: "Michael", line: "A calm, low voice, American.", model: "Kokoro", code: "am_michael", copies: false, clip: clip!("michael") },
    Voice { name: "Emma", line: "A clear voice, British.", model: "Kokoro", code: "bf_emma", copies: false, clip: clip!("emma") },
    Voice { name: "Phonon", line: "The smallest and the quickest.", model: "Phonon", code: "", copies: false, clip: clip!("phonon") },
    Voice { name: "Zonos", line: "Lively.", model: "ZONOS3 Mini", code: "", copies: false, clip: clip!("zonos") },
    Voice {
        name: "Chatterbox",
        line: "Expressive. Pauses a second before each sentence.",
        model: "Chatterbox Turbo",
        code: "",
        copies: true,
        clip: clip!("chatterbox"),
    },
    Voice { name: "Qwen", line: "The largest. Pauses longest before each sentence.", model: "Qwen3-TTS", code: "", copies: true, clip: clip!("qwen") },
];

/// Somebody who speaks, made with Kokoro, and the words. Models that can sound like anybody get it, so that they sound the same each time.
pub static SAMPLE: (&[u8], &str) = (clip!("sample"), "It is 14 degrees and sunny in Lisbon today, with a light wind from the west.");

fn read(bytes: &[u8]) -> Option<Vec<Entry>> {
    let Ok(Json::List(items)) = Json::parse(bytes) else { return None };
    items.iter().map(entry).collect()
}

fn entry(json: &Json) -> Option<Entry> {
    let text = |json: &Json, key: &str| json.get(key)?.as_str().map(String::from);
    let number = |json: &Json, key: &str| u64::try_from(json.get(key)?.as_int()?).ok();
    let Some(Json::List(files)) = json.get("files") else { return None };
    let file = |file: &Json| {
        Some(ModelFile {
            role: match file.get("role")?.as_str()? {
                "vision" => Role::Vision,
                "drafter" => Role::Drafter,
                _ => Role::Weights,
            },
            repo: text(file, "repo")?,
            revision: text(file, "revision")?,
            path: text(file, "path")?,
            bytes: number(file, "bytes")?,
            sha256: text(file, "sha256")?,
        })
    };
    Some(Entry {
        name: text(json, "name")?,
        line: text(json, "line")?,
        maker: text(json, "maker")?,
        sees: json.get("sees")?.as_bool()?,
        hears: json.get("hears")?.as_bool()?,
        licence: text(json, "licence")?,
        first: json.get("first")?.as_bool()?,
        first_from: json.get("first_from").and_then(Json::as_int).and_then(|gb| gb.try_into().ok()),
        stronger: json.get("stronger").and_then(Json::as_bool).unwrap_or(false),
        architecture: text(json, "architecture")?,
        files: files.iter().map(file).collect::<Option<_>>()?,
    })
}

/// The one to suggest first: the best light one that runs well here and sees. Light, because it shares the memory with the
/// user's own apps.
pub fn recommended(entries: &[Entry], machine: Memory) -> Option<&Entry> {
    entries.iter().filter(|entry| entry.suits(machine) == Fit::Fits && entry.is_light() && entry.sees).max_by_key(|entry| {
        let has_room = entry.first_from.is_some_and(|gb| machine.physical >= gb * memory::GB);
        (has_room, entry.first, entry.bytes())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::GB;

    #[test]
    fn every_entry_is_complete() {
        let entries = all();
        assert!(entries.len() >= 5);
        for entry in &entries {
            let weights: Vec<_> = entry.files.iter().filter(|file| file.role == Role::Weights).map(|file| file.path.as_str()).collect();
            let is_part = |(at, path): (usize, &&str)| path.ends_with(&format!("-{:05}-of-{:05}.gguf", at + 1, weights.len()));
            assert!(weights.len() == 1 || weights.len() > 1 && weights.iter().enumerate().all(is_part), "{}: all parts, in their order", entry.name);
            assert_eq!(entry.sees, entry.file(Role::Vision).is_some(), "{}: what it can do and what is downloaded belong together", entry.name);
            assert!(entry.line.ends_with('.') && !entry.licence.is_empty(), "{}", entry.name);
            for file in &entry.files {
                assert!(file.sha256.len() == 64 && file.revision.len() == 40 && file.bytes > 100_000_000, "{}", file.path);
                assert!(file.path.ends_with(".gguf") && !file.path.contains(".."), "{}", file.path);
            }
        }
        let mut names: Vec<_> = entries.iter().map(|entry| &entry.name).collect();
        names.dedup();
        assert_eq!(names.len(), entries.len());
    }

    #[test]
    fn the_dictation_suits_the_computer() {
        assert_eq!([dictation(mac(16)).name, dictation(mac(32)).name, dictation(mac(128)).name], ["Qwen3-ASR 0.6B", "Qwen3-ASR 1.7B", "Qwen3-ASR 1.7B"]);
        for entry in [dictation(mac(16)), dictation(mac(32))] {
            assert!(entry.hears && entry.file(Role::Weights).is_some() && entry.file(Role::Vision).is_some(), "the second file holds its ear");
            assert!(entry.files.iter().all(|file| file.sha256.len() == 64 && file.revision.len() == 40 && file.path.ends_with(".gguf")));
            assert!(all().iter().all(|other| other.name != entry.name), "it answers no questions");
        }
    }

    /// They are published, so nothing may be in them but the sound: no names, no programs, no dates. `scripts/check-private.sh`
    /// lets only these through, and a new one has to be added there.
    #[test]
    fn the_clips_hold_nothing_but_sound() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("voices");
        let files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()).collect();
        assert_eq!(files.len(), VOICES.len() + 1, "each file is a clip or the sample");
        for file in files {
            let wav = std::fs::read(&file).unwrap();
            let length = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
            assert!(&wav[8..20] == b"WAVEfmt \x10\0\0\0" && &wav[36..40] == b"data" && wav.len() == 44 + length, "{}", file.display());
        }
    }

    #[test]
    fn the_network_for_voices_is_complete() {
        let entry = voiceprint();
        assert!(entry.files.len() == 1 && entry.licence == "CC-BY-4.0" && entry.bytes() < 30_000_000);
        assert!(entry.files[0].sha256.len() == 64 && entry.files[0].revision.len() == 40);
    }

    #[test]
    fn the_voices_are_complete() {
        let voices = voices();
        assert_eq!(voices.iter().filter(|entry| entry.first).count(), 1);
        for entry in &voices {
            assert!(entry.file(Role::Weights).is_some() && entry.file(Role::Vision).is_some(), "the second file makes the sound");
            assert!(entry.files.iter().all(|file| file.sha256.len() == 64 && file.revision.len() == 40 && file.path.ends_with(".gguf")));
            assert!(["Apache-2.0", "MIT"].contains(&entry.licence.as_str()) && all().iter().all(|other| other.name != entry.name), "it answers no questions");
            assert!(VOICES.iter().any(|voice| voice.model == entry.name), "somebody can choose it");
        }
        for (place, voice) in VOICES.iter().enumerate() {
            assert!(voices.iter().any(|entry| entry.name == voice.model) && VOICES[..place].iter().all(|other| other.name != voice.name));
            assert!(voice.clip.starts_with(b"RIFF") && voice.clip.len() < 150_000, "{}", voice.name);
            assert_eq!(voice.code.is_empty(), VOICES.iter().filter(|other| other.model == voice.model).count() == 1, "{}", voice.name);
        }
    }

    /// Macs let the graphics part use about two thirds of a small memory, and more of a large one.
    fn mac(gb: u64) -> Memory {
        Memory { physical: gb * GB, used: 0, graphics: if gb <= 36 { gb * GB * 2 / 3 } else { gb * GB * 3 / 4 } }
    }

    #[test]
    fn there_is_one_for_every_computer() {
        let entries = all();
        let size = |gb| recommended(&entries, mac(gb)).map_or(0, |entry| entry.bytes() / 1_000_000_000);
        assert_eq!(size(4), 0, "honest: none of them runs well there");
        // Larger is not better: the one that did best in our tests comes first wherever it fits.
        let best = |gb| recommended(&entries, mac(gb)).map(|entry| entry.name.as_str());
        assert!((1..4).contains(&size(8)), "{}", size(8));
        assert_eq!([16, 18].map(best), [Some("Qwen3.5 4B"); 2]);
        assert_eq!([24, 32, 128].map(best), [Some("Qwen3.5 9B"); 3], "it does tasks with several steps, and there is room");
    }

    #[test]
    fn one_larger_model_is_the_one_to_move_up_to() {
        let entries = all();
        let stronger: Vec<_> = entries.iter().filter(|entry| entry.stronger).collect();
        assert_eq!(stronger.len(), 1);
        assert!(stronger[0].sees && !stronger[0].is_light() && !stronger[0].first);
    }

    #[test]
    fn large_ones_need_large_computers() {
        let entries = all();
        let large = entries.iter().max_by_key(|entry| entry.bytes()).unwrap();
        assert!(matches!(large.suits(mac(16)), Fit::TooBig { short } if short > 8 * GB));
        assert_eq!((large.suits(mac(64)), large.suits(mac(128))), (Fit::Fits, Fit::Fits));
    }

    #[test]
    fn a_damaged_list_is_no_list() {
        assert!(read(b"{}").is_none() && read(br#"[{"name":"x"}]"#).is_none());
    }
}
