//! `helios --voices FOLDER`: every voice that is here says the same sentences, through the engine as Helios starts it. The sound is
//! written into the folder and nothing is played. It shows how long somebody waits. Debug builds only.
use helios_core::Settings;
use helios_models::catalog::VOICES;
use helios_ui::shelf::{SPEAKS_AS, SPEAKS_WITH};
use std::{error::Error, fs, path::PathBuf, sync::mpsc, time::Instant};

const SAYS: [&str; 3] =
    ["Done.", "I opened a new tab and searched for sea stars.", "Your reminder is set for 25 minutes from now. I will tell you when it is time."];

pub fn run() -> Result<(), Box<dyn Error>> {
    let folder: PathBuf = std::env::args().nth(2).ok_or("--voices FOLDER")?.into();
    fs::create_dir_all(&folder)?;
    let settings = Settings::open(&folder.join("settings.json"));
    for voice in VOICES {
        settings.set(&SPEAKS_WITH, &voice.model.to_string())?;
        settings.set(&SPEAKS_AS, &voice.name.to_string())?;
        let parts = crate::parts::voice(&settings);
        let Some(mouth) = parts.mouth.filter(|mouth| mouth.on().is_some()) else {
            println!("{:11} is not here", voice.name);
            continue;
        };
        let mut line = format!("{:11}", voice.name);
        for (place, words) in SAYS.iter().enumerate() {
            let (tell, told) = mpsc::channel();
            let start = Instant::now();
            parts.speaker.speak(words, Box::new(move |clip| _ = tell.send(clip)));
            let clip = told.recv()?;
            let waited = start.elapsed();
            match clip {
                Ok(clip) => {
                    line += &format!(" | {:4} ms for {:.1} s", waited.as_millis(), clip.lasts().as_secs_f64());
                    fs::write(folder.join(format!("{}-{place}.wav", voice.name)), helios_engine::dictation::wav(clip.rate, &clip.samples))?;
                }
                Err(problem) => line += &format!(" | {}", problem.message()),
            }
        }
        println!("{line}");
        mouth.end();
    }
    Ok(())
}
