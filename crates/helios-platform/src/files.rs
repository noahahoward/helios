//! The user's own files: finding them by what they are, and the three things Helios does with one it has found. The rules about
//! which of it needs a yes are in `helios-agent`.
use crate::{Moment, Permission};
use helios_core::Result;
use std::{
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

/// What kind of file is meant, in the words people use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Any,
    ScreenRecording,
    Screenshot,
    Video,
    Picture,
    Audio,
    Document,
    Pdf,
    Folder,
}
const VIDEO: [&str; 6] = ["mov", "mp4", "m4v", "mkv", "avi", "webm"];
const PICTURE: [&str; 9] = ["png", "jpg", "jpeg", "heic", "gif", "webp", "tiff", "tif", "bmp"];
const AUDIO: [&str; 6] = ["mp3", "m4a", "wav", "aiff", "flac", "aac"];
const DOCUMENT: [&str; 17] = ["pdf", "doc", "docx", "pages", "txt", "md", "rtf", "rtfd", "odt", "key", "ppt", "pptx", "xls", "xlsx", "numbers", "csv", "epub"];
/// How the system calls what it records, in the languages Helios knows. In small letters.
const RECORDING: [&str; 9] = [
    "screen recording",
    "bildschirmaufnahme",
    "enregistrement de l’écran",
    "enregistrement de l'écran",
    "grabación de pantalla",
    "registrazione schermo",
    "gravação de tela",
    "gravação do ecrã",
    "schermopname",
];
const SHOT: [&str; 9] = [
    "screenshot",
    "screen shot",
    "bildschirmfoto",
    "capture d’écran",
    "capture d'écran",
    "captura de pantalla",
    "schermata",
    "captura de tela",
    "schermafbeelding",
];

impl Sort {
    pub const ALL: [Sort; 9] =
        [Sort::Any, Sort::ScreenRecording, Sort::Screenshot, Sort::Video, Sort::Picture, Sort::Audio, Sort::Document, Sort::Pdf, Sort::Folder];

    pub fn word(self) -> &'static str {
        match self {
            Sort::Any => "any",
            Sort::ScreenRecording => "screen recording",
            Sort::Screenshot => "screenshot",
            Sort::Video => "video",
            Sort::Picture => "picture",
            Sort::Audio => "audio",
            Sort::Document => "document",
            Sort::Pdf => "pdf",
            Sort::Folder => "folder",
        }
    }
    /// The endings of such files. Empty if the ending does not decide.
    pub fn endings(self) -> &'static [&'static str] {
        match self {
            Sort::Any | Sort::Folder => &[],
            Sort::ScreenRecording | Sort::Video => &VIDEO,
            Sort::Screenshot | Sort::Picture => &PICTURE,
            Sort::Audio => &AUDIO,
            Sort::Document => &DOCUMENT,
            Sort::Pdf => &["pdf"],
        }
    }
    /// How their names begin, if that decides.
    pub fn beginnings(self) -> &'static [&'static str] {
        match self {
            Sort::ScreenRecording => &RECORDING,
            Sort::Screenshot => &SHOT,
            _ => &[],
        }
    }
    /// A text is as new as its last change. Everything else is made once.
    pub fn changes(self) -> bool {
        matches!(self, Sort::Document | Sort::Pdf | Sort::Folder)
    }
}

/// Where to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    #[default]
    Anywhere,
    Desktop,
    Downloads,
    Documents,
    Movies,
    Pictures,
}
impl Place {
    pub const ALL: [Place; 6] = [Place::Anywhere, Place::Desktop, Place::Downloads, Place::Documents, Place::Movies, Place::Pictures];

    pub fn word(self) -> &'static str {
        match self {
            Place::Anywhere => "anywhere",
            Place::Desktop => "desktop",
            Place::Downloads => "downloads",
            Place::Documents => "documents",
            Place::Movies => "movies",
            Place::Pictures => "pictures",
        }
    }
    /// What the system asks before anything looks into it. None where it does not ask.
    pub fn permission(self) -> Option<Permission> {
        match self {
            Place::Desktop => Some(Permission::Desktop),
            Place::Documents => Some(Permission::Documents),
            Place::Downloads => Some(Permission::Downloads),
            Place::Anywhere | Place::Movies | Place::Pictures => None,
        }
    }
    /// The folder with this name in the user's own. None for all of it.
    pub fn folder(self) -> Option<&'static str> {
        match self {
            Place::Anywhere => None,
            Place::Desktop => Some("Desktop"),
            Place::Downloads => Some("Downloads"),
            Place::Documents => Some("Documents"),
            Place::Movies => Some("Movies"),
            Place::Pictures => Some("Pictures"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wanted {
    pub sort: Sort,
    pub place: Place,
    /// Words that all have to be in the name, in small letters. Empty for any name.
    pub words: Vec<String>,
}

impl Wanted {
    /// Whether a file with this name is meant. The place is not looked at.
    pub fn fits(&self, name: &str, is_folder: bool) -> bool {
        let name = name.to_lowercase();
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        let is_sort = match self.sort {
            Sort::Any => true,
            Sort::Folder => is_folder,
            sort => sort.endings().contains(&ending) && (sort.beginnings().is_empty() || sort.beginnings().iter().any(|beginning| name.starts_with(beginning))),
        };
        is_sort && self.words.iter().all(|word| name.contains(word))
    }

    /// The folders that are looked into for it and that a system asks the user about.
    pub fn needs(&self) -> Vec<Permission> {
        match (self.place, self.sort) {
            (Place::Anywhere, Sort::ScreenRecording | Sort::Screenshot) => vec![Permission::Desktop],
            (Place::Anywhere, _) => vec![Permission::Desktop, Permission::Downloads, Permission::Documents],
            (place, _) => place.permission().into_iter().collect(),
        }
    }
}

/// The folder the system asks about in which this lies: the Desktop, the Documents or the Downloads below `home`.
pub fn asks_for(home: &Path, path: &Path) -> Option<Permission> {
    let first = path.strip_prefix(home).ok()?.components().next()?.as_os_str();
    [Permission::Desktop, Permission::Documents, Permission::Downloads].into_iter().find(|what| what.folder().is_some_and(|name| first == name))
}

/// Whether something at this path below the user's folder is theirs to be found: not what programs keep for themselves, and not
/// what lies inside of something that looks like one file.
pub fn is_the_users(below_home: &Path) -> bool {
    const PACKED: [&str; 12] =
        ["app", "photoslibrary", "bundle", "framework", "xcodeproj", "xcassets", "plugin", "kext", "imovielibrary", "fcpbundle", "logicx", "band"];
    let names: Vec<_> = below_home.components().filter_map(|part| if let Component::Normal(name) = part { name.to_str() } else { None }).collect();
    let in_cloud = names.starts_with(&["Library", "Mobile Documents"]);
    let around = names.split_last().map_or(&names[..], |(_, around)| around);
    !names.is_empty()
        && (in_cloud || names[0] != "Library")
        && !names.iter().any(|name| name.starts_with('.') || *name == "node_modules")
        && !around.iter().any(|name| name.rsplit_once('.').is_some_and(|(_, ending)| PACKED.contains(&ending.to_lowercase().as_str())))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    /// It looks like a folder to the user.
    pub is_folder: bool,
    /// It really is one on the disk, also if it looks like one file, as some documents and projects do.
    pub holds_more: bool,
    pub bytes: u64,
    pub made: SystemTime,
    pub changed: SystemTime,
    /// The disk and its number there. Another file with the same name has another one.
    pub which: (u64, u64),
}
impl File {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
    /// Whether it is the very same as `other`, and nothing was written into it since.
    pub fn is_still(&self, other: &File) -> bool {
        (&self.path, self.which, self.bytes, self.changed) == (&other.path, other.which, other.bytes, other.changed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// The newest first.
    pub files: Vec<File>,
    /// Folders that belong to the search and that Helios may not look into.
    pub closed: Vec<String>,
}

pub trait Files: Send + Sync {
    /// At most so many of the user's files that are meant, the newest first.
    fn find(&self, wanted: &Wanted, most: usize) -> Result<Found>;
    /// What is at this path now.
    fn look(&self, path: &Path) -> Result<File>;
    /// Moves it to the trash, from where the user can put it back. Never deletes.
    fn trash(&self, file: &File) -> Result<()>;
    /// Shows it in its folder.
    fn show(&self, file: &File) -> Result<()>;
    /// The clock on the wall at that time.
    fn moment(&self, time: SystemTime) -> Moment;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system asks about each of these once, and the one who searches waits for it first.
    #[test]
    fn a_search_says_which_folders_it_looks_into() {
        use Permission::{Desktop, Documents, Downloads};
        let needs = |sort, place| Wanted { sort, place, words: vec![] }.needs();
        assert_eq!(needs(Sort::Any, Place::Anywhere), [Desktop, Downloads, Documents]);
        assert_eq!(needs(Sort::ScreenRecording, Place::Anywhere), [Desktop], "nothing else is asked for");
        assert_eq!(needs(Sort::Pdf, Place::Documents), [Documents]);
        assert_eq!(needs(Sort::Video, Place::Movies), [], "macOS does not ask about Movies and Pictures");
        assert_eq!(needs(Sort::Picture, Place::Pictures), []);
        assert_eq!(Place::Downloads.permission(), Some(Downloads));
    }

    fn wanted(sort: Sort, words: &[&str]) -> Wanted {
        Wanted { sort, place: Place::Anywhere, words: words.iter().map(|word| word.to_string()).collect() }
    }

    #[test]
    fn a_file_says_which_folder_of_the_system_it_lies_in() {
        let home = Path::new("/somewhere/home");
        assert_eq!(asks_for(home, &home.join("Desktop/a/film.mov")), Some(Permission::Desktop));
        assert_eq!(asks_for(home, &home.join("Downloads")), Some(Permission::Downloads));
        assert_eq!(asks_for(home, &home.join("Movies/film.mov")), None);
        assert_eq!(asks_for(home, Path::new("/elsewhere/Desktop/film.mov")), None);
    }

    #[test]
    fn knows_what_is_meant() {
        let recording = wanted(Sort::ScreenRecording, &[]);
        assert!(recording.fits("Screen Recording 2026-12-31 at 11.43.58.mov", false) && recording.fits("Bildschirmaufnahme 2026-12-31.mov", false));
        assert!(!recording.fits("Holiday.mov", false) && !recording.fits("Screen Recording notes.txt", false));
        assert!(wanted(Sort::Screenshot, &[]).fits("Screenshot 2026-12-31 at 09.00.00.png", false));
        assert!(!wanted(Sort::Screenshot, &[]).fits("cat.png", false) && wanted(Sort::Picture, &[]).fits("cat.PNG", false));
        assert!(wanted(Sort::Pdf, &["tax", "2026"]).fits("Tax return 2026.pdf", false) && !wanted(Sort::Pdf, &["tax"]).fits("Invoice.pdf", false));
        assert!(wanted(Sort::Folder, &["receipts"]).fits("Receipts", true) && !wanted(Sort::Folder, &["receipts"]).fits("receipts.txt", false));
        assert!(wanted(Sort::Any, &[]).fits("whatever", false));
    }

    #[test]
    fn leaves_out_what_belongs_to_programs() {
        for theirs in ["Desktop/a.mov", "Documents/Taxes/2026.pdf", "Library/Mobile Documents/com~apple~CloudDocs/a.txt", "Slides.key"] {
            assert!(is_the_users(Path::new(theirs)), "{theirs}");
        }
        for not in ["Library/Caches/a.png", ".ssh/id_rsa", "code/.git/config", "Applications/X.app/Contents/a.png", "Pictures/Photos.photoslibrary/a.heic", ""]
        {
            assert!(!is_the_users(Path::new(not)), "{not}");
        }
    }

    #[test]
    fn another_file_with_the_same_name_is_another_file() {
        let time = SystemTime::UNIX_EPOCH;
        let file = File { path: "/a/b.mov".into(), is_folder: false, holds_more: false, bytes: 7, made: time, changed: time, which: (1, 2) };
        assert!(file.is_still(&file.clone()) && file.name() == "b.mov");
        assert!(!file.is_still(&File { which: (1, 3), ..file.clone() }) && !file.is_still(&File { bytes: 8, ..file.clone() }));
    }
}
