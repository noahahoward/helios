//! Which files do something when they are opened, and in which folders files only lie. Decided by the real place on the disk.

/// Looked up on the disk and not taken from a name on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File<'a> {
    /// The real place, without links and dots.
    pub path: &'a str,
    /// A plain folder. An app is none, although it looks like one on the disk.
    pub is_folder: bool,
    /// It may be started, or it lies inside something that may.
    pub is_program: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Opens {
    Harmless,
    Script,
    /// A program, an installer, or something nobody knows.
    Program,
}

const SCRIPTS: &str =
    "command|sh|zsh|bash|csh|ksh|fish|py|rb|pl|php|js|jar|scpt|scptd|applescript|terminal|workflow|shortcut|tool|action|inetloc|fileloc|webloc";
/// Everything else asks: there are too many kinds of files that do something when they are opened.
const DOCUMENTS: &str = "txt|md|rtf|rtfd|pdf|png|jpg|jpeg|heic|gif|webp|tiff|bmp|csv|tsv|json|log|yaml|yml|toml|doc|docx|xls|xlsx|ppt|pptx|odt|ods|odp|pages|\
                         numbers|key|mp3|m4a|wav|aiff|flac|mp4|mov|m4v|epub|zip|html|htm";
const APP_FOLDERS: [&str; 3] = ["/applications/", "/system/applications/", "/system/library/coreservices/applications/"];
const NOT_ONLY_LYING: [&str; 9] = ["library", "applications", "system", "bin", "sbin", "hooks", "opt", "usr", "etc"];

fn ending(name: &str) -> &str {
    name.rsplit_once('.').map(|(_, ending)| ending).unwrap_or_default()
}
fn is_in(ending: &str, list: &str) -> bool {
    list.split('|').any(|known| known.trim() == ending)
}

/// An app where apps belong, not something inside another one.
pub fn is_installed(file: File) -> bool {
    let path = file.path.to_lowercase();
    let is_direct = |folder: &str| path.strip_prefix(folder).is_some_and(|rest| !rest.trim_end_matches(".app").contains(".app/"));
    // Finder lies among the parts of the system.
    path == "/system/library/coreservices/finder.app" || ending(&path) == "app" && APP_FOLDERS.iter().any(|folder| is_direct(folder))
}

pub fn opens(file: File) -> Opens {
    let path = file.path.to_lowercase();
    let ending = ending(path.trim_end_matches('/').rsplit('/').next().unwrap_or_default());
    if is_installed(file) || !file.is_program && (file.is_folder || is_in(ending, DOCUMENTS)) {
        Opens::Harmless
    } else if is_in(ending, SCRIPTS) {
        Opens::Script
    } else {
        Opens::Program
    }
}

/// What a file is that will get this name.
pub fn will_be(name: &str) -> Opens {
    let name = name.trim().to_lowercase();
    match ending(&name) {
        _ if name.starts_with('.') || name.contains('/') => Opens::Script,
        "" => Opens::Harmless, // the app adds the ending of its documents, and nothing starts a file without one
        ending if is_in(ending, DOCUMENTS) => Opens::Harmless,
        ending if is_in(ending, SCRIPTS) => Opens::Script,
        _ => Opens::Program,
    }
}

/// Folders in which files only lie. In many others something gets started sooner or later, by the user or by the system itself.
pub fn is_for_documents(place: File) -> bool {
    let path = place.path.to_lowercase().replace("/library/mobile documents/com~apple~clouddocs", "/icloud");
    let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    let is_own = matches!(parts[..], ["users", _, _, ..] | ["volumes", _, ..]);
    place.is_folder && !place.is_program && is_own && !parts.iter().any(|part| part.starts_with('.') || NOT_ONLY_LYING.contains(part))
}

/// Others can look in here, or it is not this computer at all.
pub fn is_shared(place: File) -> bool {
    let path = place.path.to_lowercase();
    path.starts_with("/volumes/") || path.starts_with("/users/shared") || path.split('/').nth(3) == Some("public")
}
