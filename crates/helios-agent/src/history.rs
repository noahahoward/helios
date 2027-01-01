//! What was asked and how it ended, so that it is still there after Helios was quit. One file in Helios' own folder, a task
//! on each line, for the user alone.
//!
//! Only words the user asked and words Helios answered are kept, with secrets in them hidden. Never pictures, sound, text
//! read from the screen, files or their names. Of what was done only the kinds of steps and the names of apps are kept.
//!
//! The file is never changed in place: a new one is written beside it and then takes its place. A file that does not make
//! sense is kept beside the new one.
use crate::trace::{Cause, Step};
use helios_actions::text::hidden;
use helios_core::{Json, settings::KeepHistory};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

const VERSION: i64 = 1;
const DAY: i64 = 86_400;
/// In letters. More than anybody reads again, and it keeps the file from growing without end.
const LONGEST_REQUEST: usize = 4_000;
const LONGEST_ANSWER: usize = 20_000;

/// When something was asked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct When {
    /// Seconds since 1970, for how long it stays.
    pub at: i64,
    /// The day and time on the clock of this computer, as "2026-12-31" and "14:05".
    pub day: String,
    pub time: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Outcome {
    #[default]
    Done,
    NotSure,
    NotDone,
    Stopped,
    Failed,
}

impl Outcome {
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NotSure => "not-sure",
            Self::NotDone => "not-done",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }

    fn read(word: &str) -> Option<Self> {
        [Self::Done, Self::NotSure, Self::NotDone, Self::Stopped, Self::Failed].into_iter().find(|one| one.word() == word)
    }
}

/// One task.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Entry {
    /// Given by the history. Stays with the task.
    pub id: i32,
    pub when: When,
    pub spoken: bool,
    pub request: String,
    pub answer: String,
    pub outcome: Outcome,
    /// The code of what went wrong, a fixed word. Empty if nothing did.
    pub code: String,
    /// The app Helios worked in, or the one in front when the user asked. May be empty.
    pub app: String,
    pub took_ms: u64,
    /// What was done, as kinds and names of apps. Files of earlier versions have none.
    pub steps: Vec<Step>,
    /// Why it began, if it was neither typed nor spoken. `spoken` says that.
    pub started_by: Option<Cause>,
    /// Whether it may be in the file. Not if it was asked while nothing was to be kept.
    pub kept: bool,
}

impl Entry {
    /// Why it began. None if the user has just typed it.
    pub fn cause(&self) -> Option<Cause> {
        self.started_by.clone().or_else(|| self.spoken.then_some(Cause::Voice))
    }

    fn write(&self) -> Json {
        let members = [
            ("v", Json::Int(VERSION)),
            ("id", Json::Int(self.id.into())),
            ("at", Json::Int(self.when.at)),
            ("day", Json::text(&self.when.day)),
            ("time", Json::text(&self.when.time)),
            ("spoken", Json::Bool(self.spoken)),
            ("request", Json::text(&self.request)),
            ("answer", Json::text(&self.answer)),
            ("outcome", Json::text(self.outcome.word())),
            ("code", Json::text(&self.code)),
            ("app", Json::text(&self.app)),
            ("tookMs", Json::Int(self.took_ms.try_into().unwrap_or(i64::MAX))),
            ("steps", Json::List(self.steps.iter().map(Step::write).collect())),
            ("startedBy", Json::text(self.started_by.as_ref().map(Cause::word).unwrap_or_default())),
        ];
        Json::Object(members.map(|(name, value)| (name.to_string(), value)).into())
    }

    fn read(line: &str) -> Option<Self> {
        let json = Json::parse(line.as_bytes()).ok()?;
        let text = |name| json.get(name)?.as_str().map(String::from);
        let number = |name| json.get(name)?.as_int();
        if number("v")? != VERSION {
            return None;
        }
        Some(Self {
            id: number("id")?.try_into().ok()?,
            when: When { at: number("at")?, day: text("day")?, time: text("time")? },
            spoken: json.get("spoken")?.as_bool()?,
            request: text("request")?,
            answer: text("answer")?,
            outcome: Outcome::read(json.get("outcome")?.as_str()?)?,
            code: text("code")?,
            app: text("app")?,
            took_ms: number("tookMs")?.try_into().ok()?,
            // Not there in files of earlier versions, and a step of a later one is left out.
            steps: json.get("steps").and_then(Json::as_list).map_or_else(Vec::new, |steps| steps.iter().filter_map(Step::read).collect()),
            started_by: json.get("startedBy").and_then(Json::as_str).and_then(Cause::read),
            kept: true,
        })
    }

    /// Every one of these words stands somewhere in it, however it is written.
    fn has(&self, words: &[String]) -> bool {
        let all = format!("{}\n{}\n{}", self.request, self.answer, self.app).to_lowercase();
        words.iter().all(|word| all.contains(word))
    }
}

fn shortened(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

/// Lives on one thread.
#[derive(Default)]
pub struct History {
    /// None keeps everything in memory.
    file: Option<PathBuf>,
    /// The oldest first.
    entries: Vec<Entry>,
    /// The file is there and could not be read. Writing would lose it.
    blocked: bool,
    /// The last change could not be written.
    stuck: bool,
}

impl History {
    /// What is in the file. `now` names a file that has to be put aside.
    pub fn open(file: &Path, now: i64) -> Self {
        let mut history = Self { file: Some(file.into()), ..Self::default() };
        let _ = fs::remove_file(beside(file, "new")); // a write that never ended
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(problem) => {
                history.blocked = problem.kind() != io::ErrorKind::NotFound;
                history.stuck = history.blocked;
                return history;
            }
        };
        restrict(file, 0o600);
        let mut broken = false;
        for line in bytes.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
            match std::str::from_utf8(line).ok().and_then(Entry::read) {
                Some(entry) => history.entries.push(entry),
                None => broken = true,
            }
        }
        if broken {
            if fs::rename(file, beside(file, &format!("broken-{now}"))).is_ok() {
                history.save(); // what could still be read begins the new one
            } else {
                (history.blocked, history.stuck) = (true, true);
            }
        }
        history
    }

    /// The oldest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The last change could not be written.
    pub fn is_stuck(&self) -> bool {
        self.stuck
    }

    /// The newest first. All of them without words.
    pub fn search(&self, words: &str) -> impl Iterator<Item = &Entry> {
        let words: Vec<String> = words.to_lowercase().split_whitespace().map(Into::into).collect();
        self.entries.iter().rev().filter(move |entry| entry.has(&words))
    }

    pub fn find(&self, id: i32) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Takes in a task that is over. Secrets are hidden before anybody gets to see it here again.
    pub fn add(&mut self, mut entry: Entry, keep: KeepHistory) {
        entry.id = self.entries.iter().map(|one| one.id).max().unwrap_or(0).saturating_add(1);
        entry.request = shortened(&hidden(&entry.request), LONGEST_REQUEST);
        entry.answer = shortened(&hidden(&entry.answer), LONGEST_ANSWER);
        entry.steps = std::mem::take(&mut entry.steps).into_iter().map(Step::kept).collect();
        entry.kept = keep != KeepHistory::Never;
        let is_kept = entry.kept;
        self.entries.push(entry);
        if is_kept {
            self.save();
        }
    }

    /// Also takes away the copies of broken files, because it may stand in one of them.
    pub fn remove(&mut self, id: i32) {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.id != id);
        if self.entries.len() < before {
            self.remove_beside(|_| true);
            self.save();
        }
    }

    /// Everything, also the file.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.delete_files();
    }

    /// How many tasks `sweep` would take away.
    pub fn older_than(&self, keep: KeepHistory, now: i64) -> usize {
        self.entries.iter().filter(|entry| is_over(entry, keep, now)).count()
    }

    /// Whether "Do not keep" would take something away.
    pub fn has_files(&self) -> bool {
        self.file.as_ref().is_some_and(|file| file.exists()) || !self.beside().is_empty()
    }

    /// Removes what is older than the user wants. With `Never` the files go, and only what was asked since stays in memory.
    pub fn sweep(&mut self, keep: KeepHistory, now: i64) {
        if keep == KeepHistory::Never {
            self.entries.retain(|entry| !entry.kept);
            self.delete_files();
            return;
        }
        if let Some(days) = keep.days() {
            // A broken file is kept as long as a task would be.
            self.remove_beside(|since| now - since > i64::from(days) * DAY);
        }
        let before = self.entries.len();
        self.entries.retain(|entry| !is_over(entry, keep, now));
        if self.entries.len() < before {
            self.save();
        }
    }

    fn delete_files(&mut self) {
        let Some(file) = &self.file else { return };
        self.remove_beside(|_| true);
        match fs::remove_file(file) {
            Err(problem) if problem.kind() != io::ErrorKind::NotFound => self.stuck = true,
            _ => (self.blocked, self.stuck) = (false, false),
        }
    }

    /// The copies of broken files, each with the time it was put aside.
    fn beside(&self) -> Vec<(PathBuf, i64)> {
        let Some((folder, name)) = self.file.as_ref().and_then(|file| Some((file.parent()?, file.file_name()?.to_str()?))) else { return vec![] };
        let start = format!("{name}.broken-");
        let copies = fs::read_dir(folder).into_iter().flatten().flatten();
        copies.filter_map(|copy| Some((copy.path(), copy.file_name().to_str()?.strip_prefix(&start)?.parse().ok()?))).collect()
    }

    fn remove_beside(&self, goes: impl Fn(i64) -> bool) {
        for (copy, since) in self.beside() {
            if goes(since) {
                let _ = fs::remove_file(copy);
            }
        }
    }

    fn save(&mut self) {
        if !self.blocked {
            self.stuck = self.write().is_err();
        }
    }

    /// Written beside the old file, for the user alone from the first byte, and then put in its place.
    fn write(&self) -> io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        if let Some(folder) = file.parent() {
            helios_core::paths::private_folder(folder)?;
            restrict(folder, 0o700); // also one that was there before
        }
        let text: String = self.entries.iter().filter(|entry| entry.kept).map(|entry| format!("{}\n", entry.write())).collect();
        let fresh = beside(file, "new");
        let _ = fs::remove_file(&fresh);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options.open(&fresh).and_then(|mut new| {
            new.write_all(text.as_bytes())?;
            new.sync_all()
        });
        let done = written.and_then(|()| fs::rename(&fresh, file));
        if done.is_err() {
            let _ = fs::remove_file(fresh); // a full disk: the old one stays as it is
        }
        done
    }
}

fn is_over(entry: &Entry, keep: KeepHistory, now: i64) -> bool {
    keep.days().is_some_and(|days| now - entry.when.at > i64::from(days) * DAY)
}

/// `history.jsonl` and `new` give `history.jsonl.new`.
fn beside(file: &Path, end: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".");
    name.push(end);
    name.into()
}

fn restrict(path: &Path, mode: u32) {
    #[cfg(unix)]
    let _ = fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode));
    #[cfg(not(unix))]
    let _ = (path, mode);
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
