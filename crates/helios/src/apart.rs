//! `helios --tell-apart FOLDER NETWORK [SENTENCES]`: how well the voiceprints of Helios tell people apart, to choose the threshold by.
//! FOLDER holds recordings of many people, laid out like LibriSpeech test-clean: a folder for each person, in it a folder for each
//! occasion. NETWORK is the file of the network. Each person is learned from eight sentences of one occasion, as when they read them aloud
//! to Helios, and heard in parts of the others, as recorded and through bad sound made by calculation. Debug builds only.
use helios_voiceprint::{
    Known, LEAST, Net, RATE, Voiceprint, print, prints,
    worse::{Microphone, through_microphone},
};
use std::{error::Error, fs, path::Path, path::PathBuf};

/// As Helios asks for.
const LEARNED: usize = 8;
const THRESHOLDS: [f32; 6] = [0.2, 0.25, 0.3, 0.35, 0.4, 0.45];
const CONDITIONS: [&str; 6] = ["quiet", "fan, 10 dB", "another voice, 10 dB", "cheap", "bluetooth", "awful"];

/// The folders or files in a folder, always in the same order.
fn inside(folder: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut all: Vec<_> = fs::read_dir(folder)?.filter_map(|one| one.ok()).map(|one| one.path()).collect();
    all.sort();
    Ok(all)
}

/// At `RATE` samples a second.
fn sound(file: &Path) -> Result<Vec<f32>, Box<dyn Error>> {
    let clip = helios_mac::read_sound(file)?;
    if clip.rate != RATE {
        return Err(format!("{}: {} samples a second, wanted {RATE}", file.display(), clip.rate).into());
    }
    Ok(clip.samples)
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32
}

fn mixed(speech: &[f32], noise: &[f32], below: f32) -> Vec<f32> {
    let scale = (power(speech) / power(noise).max(1e-12) / 10f32.powf(below / 10.0)).sqrt();
    speech.iter().zip(noise.iter().cycle()).map(|(sample, noise)| sample + noise * scale).collect()
}

/// Noise that is louder the deeper it is, like a fan.
fn fan(length: usize) -> Vec<f32> {
    let (mut random, mut last) = (0x9e37_79b9u32, 0.0);
    (0..length)
        .map(|_| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            last = last * 0.95 + (random as f32 / u32::MAX as f32 - 0.5);
            last
        })
        .collect()
}

fn heard(condition: usize, speech: &[f32], other: &[f32]) -> Vec<f32> {
    let through = |from, to, hump, hiss| through_microphone(speech, &Microphone { from, to, hump, hiss });
    let distorted = |samples: Vec<f32>, drive: f32| -> Vec<f32> { samples.into_iter().map(|sample| (sample * drive).tanh() / drive).collect() };
    match condition {
        1 => mixed(speech, &fan(speech.len()), 10.0),
        2 => mixed(speech, other, 10.0),
        3 => distorted(through(250.0, 6000.0, 6.0, 18.0), 3.0),
        4 => through(300.0, 3400.0, 0.0, 40.0),
        5 => distorted(through(400.0, 2800.0, 6.0, 9.0), 12.0),
        _ => speech.to_vec(),
    }
}

/// A part of so many seconds from where somebody first speaks.
fn part(samples: &[f32], seconds: f32) -> &[f32] {
    let loudest = samples.iter().fold(0f32, |most, sample| most.max(sample.abs()));
    let start = samples.iter().position(|sample| sample.abs() > loudest * 0.1).unwrap_or(0);
    // With room for the small pauses, which are no speech.
    let end = start + (seconds * 1.2 * RATE as f32) as usize;
    &samples[start.min(samples.len())..end.min(samples.len())]
}

struct Person {
    one: Known,
    three: Known,
    /// What the others are heard in.
    tests: Vec<Vec<f32>>,
}

/// Eight sentences of one occasion to learn from, and sentences of the others to be heard in. None if there are too few.
fn person(net: &Net, folder: &Path, many: usize) -> Result<Option<Person>, Box<dyn Error>> {
    let mut learned: Vec<[Voiceprint; 3]> = vec![];
    let mut tests = vec![];
    for occasion in inside(folder)?.into_iter().filter(|one| one.is_dir()) {
        let was_learned = learned.len() == LEARNED;
        if !was_learned {
            learned.clear();
        }
        for file in inside(&occasion)?.into_iter().filter(|file| file.extension().is_some_and(|end| end == "flac" || end == "wav")) {
            if !was_learned && learned.len() < LEARNED {
                learned.extend(prints(net, &sound(&file)?, RATE));
            } else if was_learned && tests.len() < many {
                let samples = sound(&file)?;
                // Long enough for the longest part.
                if samples.len() as f32 >= 4.5 * RATE as f32 {
                    tests.push(samples);
                }
            }
        }
    }
    if learned.len() < LEARNED || tests.is_empty() {
        return Ok(None);
    }
    let of = |way: usize| Voiceprint::of_all(&learned.iter().map(|one| one[way].clone()).collect::<Vec<_>>());
    let (Some(good), Some(muffled), Some(call)) = (of(0), of(1), of(2)) else { return Ok(None) };
    Ok(Known::new(vec![good.clone()]).zip(Known::new(vec![good, muffled, call])).map(|(one, three)| Person { one, three, tests }))
}

fn percent(part: usize, all: usize) -> String {
    format!("{:.1} %", 100.0 * part as f32 / all.max(1) as f32)
}

pub fn run() -> Result<(), Box<dyn Error>> {
    const USAGE: &str = "helios --tell-apart FOLDER NETWORK [SENTENCES]";
    let mut arguments = std::env::args_os().skip(2);
    let folder = PathBuf::from(arguments.next().ok_or(USAGE)?);
    let net = Net::read(&fs::read(arguments.next().ok_or(USAGE)?)?).ok_or("that is not the network")?;
    let many = arguments.next().and_then(|word| word.to_str()?.parse().ok()).unwrap_or(10);
    let mut people = vec![];
    for folder in inside(&folder)?.into_iter().filter(|one| one.is_dir()) {
        people.extend(person(&net, &folder, many)?);
        eprint!("\rlearned {}", people.len());
    }
    if people.len() < 2 {
        return Err("fewer than two people with enough sentences".into());
    }
    println!("\n{} people, {LEARNED} sentences learned of each. Strangers who reach the threshold are not found.", people.len());
    for seconds in [LEAST, 3.0] {
        for (condition, name) in CONDITIONS.iter().enumerate() {
            // Likeness to one's own profile and to that of every other, with one voiceprint and with three.
            let (mut own, mut strange) = ([vec![], vec![]], [vec![], vec![]]);
            for (place, person) in people.iter().enumerate() {
                for (number, test) in person.tests.iter().enumerate() {
                    let other = &people[(place + 1 + number) % people.len()].tests[0];
                    let Some(heard) = print(&net, &heard(condition, part(test, seconds), other), RATE) else { continue };
                    for (at, known) in people.iter().enumerate() {
                        let into = if at == place { &mut own } else { &mut strange };
                        into[0].push(known.one.likeness(&heard));
                        into[1].push(known.three.likeness(&heard));
                    }
                }
            }
            println!("\n{seconds} s, {name} ({} sentences)", own[0].len());
            println!("threshold | one print: turned away, strangers found | three prints: turned away, strangers found");
            for threshold in THRESHOLDS {
                let below = |all: &[f32]| percent(all.iter().filter(|likeness| **likeness < threshold).count(), all.len());
                println!("{threshold:9.2} | {:>8} {:>8} | {:>8} {:>8}", below(&own[0]), below(&strange[0]), below(&own[1]), below(&strange[1]));
            }
        }
    }
    Ok(())
}
