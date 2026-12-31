//! `helios --files REPORT [desktop]`: whether this app, with the permissions it has itself, finds files and can move one to the
//! trash. It makes its own small file for that, in the folder Movies. Of the user's files only numbers are written down. With
//! "desktop" it also looks where macOS asks the user first. Debug builds only; start it with `open`.
use helios_platform::files::{Files, Place, Sort, Wanted};
use std::{error::Error, fs};

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let report = arguments.next().ok_or("helios --files REPORT [desktop]")?;
    let files = helios_mac::MacFiles;
    let mut lines = vec![];
    let places: &[Place] = if arguments.next().is_some() { &[Place::Movies, Place::Desktop, Place::Anywhere] } else { &[Place::Movies, Place::Pictures] };
    for place in places {
        for sort in [Sort::ScreenRecording, Sort::Screenshot, Sort::Pdf] {
            let start = std::time::Instant::now();
            let found = files.find(&Wanted { sort, place: *place, words: vec![] }, 10)?;
            let newest = found.files.first().map(|file| files.moment(file.made).to_string()).unwrap_or_default();
            let time = start.elapsed().as_millis();
            lines.push(format!("{} in {}: {} (newest {newest}), closed {:?}, {time} ms", sort.word(), place.word(), found.files.len(), found.closed));
        }
    }
    let name = format!("helios-test-{}.mov", std::process::id());
    let path = std::env::home_dir().ok_or("no home folder")?.join("Movies").join(&name);
    fs::write(&path, "")?;
    let found = files.find(&Wanted { sort: Sort::Video, place: Place::Movies, words: vec![name.trim_end_matches(".mov").into()] }, 10)?;
    lines.push(format!("a new file is found at once: {}", found.files.len() == 1));
    let trashed = found.files.first().map(|file| files.trash(file));
    lines.push(format!("moved to the trash: {trashed:?}, still there: {}", path.exists()));
    _ = fs::remove_file(&path);
    fs::write(report, lines.join("\n") + "\n")?;
    Ok(())
}
