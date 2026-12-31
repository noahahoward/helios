//! Whole conversations in a file of their own, if the user wants to keep them. Off until then. The usual log never holds a word
//! of the user.
//!
//! What stands in a window is not written down, only how much of it there was.
use helios_core::{
    Settings,
    settings::{KEEP_IGNORED, KEEP_TALKS},
};
use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
};

/// Then the file begins anew, and the one before it is kept as `talks.1.txt`.
const LARGEST: u64 = 5_000_000;

/// The files there are, the newest first.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    ["talks.txt", "talks.1.txt"].map(|name| folder.join(name)).into_iter().filter(|file| file.exists()).collect()
}

pub(crate) struct Journal {
    settings: Settings,
    folder: Option<PathBuf>,
}

impl Journal {
    pub fn new(settings: Settings) -> Self {
        Self { settings, folder: None }
    }
    pub fn into_folder(self, folder: PathBuf) -> Self {
        Self { folder: Some(folder), ..self }
    }

    pub fn keeps_ignored(&self) -> bool {
        self.settings.get(&KEEP_IGNORED)
    }

    /// One thing that was said or done. `text` is only asked for if it will be written. A file that cannot be written stops nothing.
    pub fn note(&self, who: &str, text: impl FnOnce() -> String) {
        let Some(folder) = self.folder.as_ref().filter(|_| self.settings.get(&KEEP_TALKS)) else { return };
        if helios_core::paths::private_folder(folder).is_err() {
            return;
        }
        let file = folder.join("talks.txt");
        if fs::metadata(&file).is_ok_and(|file| file.len() > LARGEST) {
            let _ = fs::rename(&file, folder.join("talks.1.txt"));
        }
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        if let Ok(mut file) = options.open(file) {
            let _ = writeln!(file, "{} {who}: {}", helios_core::log::now(), text().trim().replace('\n', "\n    "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_if_it_was_switched_on() {
        let place = std::env::temp_dir().join(format!("helios-journal-{}", std::process::id()));
        let settings = Settings::open(&place.join("settings.json"));
        let journal = Journal::new(settings.clone()).into_folder(place.join("logs"));
        journal.note("user", || panic!("nobody asked for it"));
        assert!(!place.join("logs").exists());
        settings.set(&KEEP_TALKS, &true).unwrap();
        journal.note("user", || "open the browser".into());
        journal.note("model", || "one\ntwo".into());
        let file = place.join("logs/talks.txt");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains(" user: open the browser\n") && text.ends_with(" model: one\n    two\n"), "{text}");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        assert_eq!(files(&place.join("logs")), [file]);
        Journal::new(settings).note("user", || panic!("it has no folder"));
        fs::remove_dir_all(place).unwrap();
    }
}
