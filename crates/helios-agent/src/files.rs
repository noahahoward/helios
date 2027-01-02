//! The user's files, for the model. It says what kind of file is meant, Helios finds it, and from then on it has a number. A path
//! that a model writes is never used: small models make them up.
use crate::{
    Approvals,
    approval::{Answer, Fact, Request, is_a_no},
    looks,
    screen::folders::still_asked,
};
use helios_actions::{Assessment, Category, Level, text};
use helios_core::{ErrorCode, Problem, Result, StopToken, id::TaskId};
use helios_platform::{
    AppId, Permission,
    changes::Step,
    files::{File, Files, Found, Place, Sort, Wanted},
};
use std::path::Path;

/// Files the model is told of at once, and of one talk together.
const MOST: usize = 10;
const MOST_KNOWN: usize = 60;
const FINDER: &str = "com.apple.finder";

/// What is to be done with a file that was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Open,
    Show,
    Trash,
}
impl Use {
    /// The tool for it.
    pub fn word(self) -> &'static str {
        match self {
            Use::Open => "open_file",
            Use::Show => "show_file",
            Use::Trash => "move_to_trash",
        }
    }
}

/// What was found in this talk. A number never means another file than before.
#[derive(Clone, Default)]
pub(crate) struct Shelf {
    known: Vec<(usize, File)>,
    last: usize,
    /// Those of the last search or the last change.
    newest: Vec<usize>,
}
impl Shelf {
    pub fn numbers(&self) -> Vec<usize> {
        self.known.iter().map(|(number, _)| *number).collect()
    }
    pub fn get(&self, number: usize) -> Option<&File> {
        self.known.iter().find(|(known, _)| *known == number).map(|(_, file)| file)
    }
    /// Those that were found last, for the next task of the same talk.
    pub fn known_names(&self) -> String {
        let line = |(number, file): &(usize, File)| format!("f{number} \"{}\" in {}", text::clean(&file.name()), text::clean(&folder(file)));
        self.known[self.known.len().saturating_sub(MOST)..].iter().map(line).collect::<Vec<_>>().join("\n")
    }
    /// A search or a change begins. What is kept from now on is what there was to do with last.
    pub fn begin(&mut self) {
        self.newest.clear();
    }
    /// "That file", if there was just one.
    pub fn newest(&self) -> Option<&File> {
        if let [number] = self.newest[..] { self.get(number) } else { None }
    }
    /// Those that are folders, by their names.
    pub fn folders(&self) -> impl Iterator<Item = &File> {
        self.known.iter().map(|(_, file)| file).filter(|file| file.is_folder)
    }
    /// Files that Helios has moved keep their numbers.
    pub fn moved(&mut self, steps: &[Step], files: &dyn Files) {
        for step in steps {
            for (_, known) in self.known.iter_mut().filter(|(_, known)| known.which == step.which && known.path == step.from) {
                match files.look(&step.to) {
                    Ok(now) => *known = now,
                    Err(_) => known.path = step.to.clone(),
                }
            }
        }
    }
    pub fn keep(&mut self, file: File) -> usize {
        if let Some((number, known)) = self.known.iter_mut().find(|(_, known)| known.path == file.path && known.which == file.which) {
            *known = file;
            let number = *number;
            self.newest.push(number);
            return number;
        }
        self.last += 1;
        self.newest.push(self.last);
        self.known.push((self.last, file));
        let surplus = self.known.len().saturating_sub(MOST_KNOWN);
        self.known.drain(..surplus);
        self.last
    }
}

/// What the model means, from its two choices and the words it has written. It likes to write the kind and "newest" into the name.
/// The kind of file the user has named last, if it is one and not two. "My photos" are pictures, whatever a model takes them for.
pub(crate) fn kind_said(by_user: &str) -> Option<Sort> {
    let last = by_user.lines().rfind(|line| !line.trim().is_empty())?.to_lowercase();
    let mut kinds: Vec<Sort> = vec![];
    if last.contains("screen recording") {
        kinds.push(Sort::ScreenRecording);
    }
    for word in crate::looks::words(&last) {
        let kind = match word {
            "photo" | "photos" | "picture" | "pictures" | "pics" | "image" | "images" => Sort::Picture,
            "screenshot" | "screenshots" => Sort::Screenshot,
            "video" | "videos" | "movie" | "movies" => Sort::Video,
            "pdf" | "pdfs" => Sort::Pdf,
            "song" | "songs" => Sort::Audio,
            _ => continue,
        };
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    // "Into my pictures" and "from my movies" are places.
    let is_place = ["my pictures", "my movies", "pictures folder", "movies folder"].iter().any(|place| last.contains(place));
    match kinds[..] {
        [one] if !is_place => Some(one),
        _ => None,
    }
}

pub(crate) fn wanted(sort: Sort, place: Place, name: &str) -> Wanted {
    const EMPTY: [&str; 31] = [
        "the",
        "a",
        "an",
        "my",
        "your",
        "newest",
        "latest",
        "last",
        "recent",
        "most",
        "new",
        "just",
        "made",
        "from",
        "today",
        "file",
        "files",
        "named",
        "called",
        "i",
        "in",
        "on",
        "of",
        "any",
        "all",
        "mov",
        "mp4",
        "png",
        "jpg",
        "anywhere",
        "yesterday",
    ];
    let name = name.to_lowercase();
    let has = |words: &str| name.contains(words);
    let sort = match sort {
        Sort::Any | Sort::Video if has("screen recording") => Sort::ScreenRecording,
        Sort::Any | Sort::Picture if has("screenshot") || has("screen shot") => Sort::Screenshot,
        Sort::Any if has("pdf") => Sort::Pdf,
        sort => sort,
    };
    let is_kind = |word: &str| {
        let one = word.strip_suffix('s').unwrap_or(word);
        sort.word().split(' ').any(|part| part == one) || sort.endings().contains(&word) || place.word() == word || place.word() == one
    };
    let words = name
        .split(|sign: char| sign.is_whitespace() || matches!(sign, '"' | ',' | '*' | '?'))
        .map(|word| word.trim_matches('.'))
        .filter(|word| !word.is_empty() && !EMPTY.contains(word) && !is_kind(word))
        .map(String::from)
        .collect();
    Wanted { sort, place, words }
}

pub(crate) fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// The folder it lies in, from the user's own on.
fn folder(file: &File) -> String {
    place_of(file.path.parent().unwrap_or(&file.path))
}

/// A folder, from the user's own on.
pub(crate) fn place_of(folder: &Path) -> String {
    let below = std::env::home_dir().and_then(|home| folder.strip_prefix(home).ok().map(|below| below.to_string_lossy().into_owned()));
    match below {
        Some(below) if below.is_empty() => "your home folder".into(),
        Some(below) => below,
        None => folder.to_string_lossy().into_owned(),
    }
}

/// What one search gave: what there is, or the folder the system still asks about.
pub(crate) type Looked = Result<std::result::Result<Found, Permission>>;

/// Looks for it and says what there is, with numbers. True if there is something. `search` does the searching itself, and is
/// given how many to give back at most. `app` is an open app that is called what the file should be called.
pub(crate) fn find(
    files: &dyn Files,
    (wanted, app): (&Wanted, Option<&str>),
    shelf: &mut Shelf,
    search: &dyn Fn(&Wanted, usize) -> Looked,
) -> Result<(String, bool)> {
    macro_rules! search {
        ($wanted:expr) => {
            // One more than is told, so that it can be said that there are more.
            match search($wanted, MOST + 1)? {
                Ok(found) => found,
                Err(folder) => return Ok((still_asked(folder), false)),
            }
        };
    }
    let mut found = search!(wanted);
    let mut lines = vec![];
    if let Some(app) = app.filter(|_| found.files.is_empty()) {
        lines.push(format!(
            "No file is called that, but {app} is an app that is open. If the user means what is open in {app}, call open_app with it and look there."
        ));
    }
    if found.files.is_empty() && !wanted.words.is_empty() && wanted.sort != Sort::Any {
        let all = search!(&Wanted { words: vec![], ..wanted.clone() });
        if !all.files.is_empty() {
            lines.push(format!("No {} has \"{}\" in its name. These are the newest of that kind:", wanted.sort.word(), wanted.words.join(" ")));
            found = all;
        }
    }
    // A model likes to guess a folder. Where it really is, is what the user wants to know.
    if found.files.is_empty() && wanted.place != Place::Anywhere {
        let all = search!(&Wanted { place: Place::Anywhere, ..wanted.clone() });
        if !all.files.is_empty() {
            lines.push(format!("Not in {}, but in other folders, the newest first:", wanted.place.word()));
            found = all;
        }
    }
    let is_there = !found.files.is_empty();
    shelf.begin();
    if is_there && lines.is_empty() {
        lines.push("Found, the newest first:".into());
    }
    let has_more = found.files.len() > MOST;
    found.files.truncate(MOST);
    for file in found.files {
        let (name, made, bytes) = (text::clean(&file.name()), files.moment(file.made), size(file.bytes));
        let of = if file.is_folder { "a folder".to_string() } else { bytes };
        let place = text::clean(&folder(&file));
        let number = shelf.keep(file);
        lines.push(format!("f{number} \"{name}\" in {place}, {of}, made {made}"));
    }
    if has_more {
        lines.push(format!("There are more than these {MOST}. If the user meant all of them, tell them that only these are listed."));
    }
    if !is_there {
        lines.push("Nothing like that was found. Try another kind, another place or fewer words, or say that you did not find it.".into());
    }
    if !found.closed.is_empty() {
        lines.push(format!(
            "Helios may not look into {}, so something newer may be there. Tell the user that they can allow it in System Settings, Privacy & Security, Files & Folders.",
            found.closed.join(", ")
        ));
    } else if is_there {
        lines.push(
            "If the user has said to open, show or delete it, do that now: open_file, show_file or move_to_trash with its number. Do not ask first.".into(),
        );
    }
    Ok((lines.join("\n"), is_there))
}

/// Whether these words of the user ask for something to be deleted, in English or German. Only for looking whether an answer fits.
pub(crate) fn asks_to_delete(wish: &str) -> bool {
    let wish = wish.to_lowercase().replace('’', "'");
    let has = |any: &[&str]| looks::words(&wish).any(|word| any.contains(&word));
    let is_order = has(&["delete", "remove", "trash", "erase", "bin", "lösch", "lösche", "löschen", "entferne", "entfernen"])
        || ["get rid of", "throw away", "throw out"].iter().any(|words| wish.contains(words));
    is_order && !has(&["not", "never", "without", "nicht"]) && !wish.contains("don't")
}

/// A card of the Finder with these facts. None after a yes. `always_asks` of the assessment holds with full autonomy too.
pub(crate) fn ask(approvals: &Approvals, assessment: Assessment, facts: Vec<Fact>, typed: Option<String>, stop: StopToken) -> Option<Outcome> {
    let request =
        Request { task: TaskId::new(), assessment, app: AppId(FINDER.into()), app_name: "Finder".into(), in_web_page: false, host: None, facts, typed };
    match approvals.ask(request, stop) {
        Answer::Once | Answer::ForTask => None,
        Answer::Instead(words) if !is_a_no(&words) => Some(Outcome::Instead(words)),
        Answer::Expired => Some(Outcome::Declined("the user did not answer.")),
        Answer::No | Answer::Instead(_) | Answer::UntilQuit => Some(Outcome::Declined("the user said no to this. Do not try it again, and answer.")),
    }
}

/// Moves it to the trash after the user's yes. In words for the model.
pub(crate) fn trash(files: &dyn Files, file: &File, approvals: &Approvals, stop: StopToken) -> Result<Outcome> {
    let now = files.look(&file.path)?;
    if now.which != file.which {
        return Ok(Outcome::Not("another file has this name now. Look for it again.".into()));
    }
    // It asks with full autonomy as well: small models mix files up, and the name of a file or a page may have made one want this.
    // Whether the user has meant this very file cannot be read from their words with certainty.
    let assessment = Assessment { level: Level::Ask, category: Category::Delete, rule: "moves a file to the trash", always_asks: true, takes_a_hand: true };
    let facts = vec![
        Fact { name: if now.is_folder { "Folder" } else { "File" }, value: now.name() },
        Fact { name: "In", value: folder(&now) },
        Fact { name: "Made", value: files.moment(now.made).to_string() },
        Fact { name: "Size", value: if now.is_folder || now.holds_more { "a folder with all that is in it".into() } else { size(now.bytes) } },
        Fact { name: "Goes to", value: "the Trash, from where you can put it back".into() },
    ];
    if let Some(no) = ask(approvals, assessment, facts, None, stop) {
        return Ok(no);
    }
    // The card may have been open for minutes.
    if !files.look(&file.path)?.is_still(&now) {
        return Ok(Outcome::Not("the file has changed while the user was asked. Look for it again.".into()));
    }
    files.trash(&now)?;
    if files.look(&now.path).is_ok_and(|there| there.which == now.which) {
        return Err(Problem::about(ErrorCode::PathNotAllowed, now.name()));
    }
    Ok(Outcome::Done(format!("\"{}\" is in the Trash now. The user can put it back from there.", text::clean(&now.name()))))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Done(String),
    Not(String),
    Declined(&'static str),
    Instead(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_models_write_the_kind_into_the_name() {
        let of = |sort, place, name: &str| {
            let wanted = wanted(sort, place, name);
            (wanted.sort, wanted.words.join(" "))
        };
        assert_eq!(of(Sort::ScreenRecording, Place::Anywhere, "newest screen recording"), (Sort::ScreenRecording, String::new()));
        assert_eq!(of(Sort::Any, Place::Anywhere, "Screen Recording"), (Sort::ScreenRecording, String::new()));
        assert_eq!(of(Sort::Video, Place::Desktop, "the screen recordings on my desktop"), (Sort::ScreenRecording, String::new()));
        assert_eq!(of(Sort::Document, Place::Downloads, "Tax return 2026.docx"), (Sort::Document, "tax return 2026.docx".into()));
        assert_eq!(of(Sort::Any, Place::Downloads, "latest file"), (Sort::Any, String::new()));
        assert_eq!(of(Sort::Folder, Place::Anywhere, "Receipts folder"), (Sort::Folder, "receipts".into()));
    }

    #[test]
    fn deleting_has_to_be_in_the_users_words() {
        for wish in ["Can you find and delete the newest screen recording I just made?", "get rid of that file", "lösche die Datei", "trash it"] {
            assert!(asks_to_delete(wish), "{wish}");
        }
        for wish in ["find my newest recording", "find it but don’t delete it", "do not trash it", "open the report"] {
            assert!(!asks_to_delete(wish), "{wish}");
        }
    }

    #[test]
    fn a_number_stays_with_its_file() {
        let time = std::time::SystemTime::UNIX_EPOCH;
        let file =
            |name: &str, number| File { path: name.into(), is_folder: false, holds_more: false, bytes: 1, made: time, changed: time, which: (1, number) };
        let mut shelf = Shelf::default();
        assert_eq!([shelf.keep(file("/a", 1)), shelf.keep(file("/b", 2)), shelf.keep(file("/a", 1)), shelf.keep(file("/a", 3))], [1, 2, 1, 3]);
        assert_eq!(shelf.get(1).unwrap().which, (1, 1));
        for number in 10..100 {
            shelf.keep(file(&format!("/{number}"), number));
        }
        assert_eq!((shelf.numbers().len(), shelf.get(1), shelf.last), (MOST_KNOWN, None, 93));
    }
}
