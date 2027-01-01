//! Finds the user's files: with Spotlight, and by looking into the folders themselves, because Spotlight learns of a new file
//! only after a while. Whoever deletes "the newest recording" must not get the one before it.
use crate::{ffi::*, text};
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{
    Moment,
    files::{File, Files, Found, Place, Sort, Wanted, is_the_users},
};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSFileManager, NSString, NSURL, NSUserDefaults};
use std::{
    collections::HashSet,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// So many of them are looked at on the disk. With more, a shorter time is asked for first.
const MOST_LOOKED_AT: isize = 20_000;
/// Days that are asked for, one after the other, until there are enough.
const DAYS: [Option<u32>; 3] = [Some(30), Some(365), None];

#[derive(Clone, Copy, Default)]
pub struct MacFiles;

pub(crate) fn read(path: &Path) -> io::Result<File> {
    let data = fs::symlink_metadata(path)?;
    let made = data.created().or_else(|_| data.modified())?;
    // What looks like one file to the user, such as a document of Pages, may be a folder.
    let is_folder = data.is_dir() && path.extension().is_none();
    Ok(File { path: path.into(), is_folder, holds_more: data.is_dir(), bytes: data.len(), made, changed: data.modified()?, which: (data.dev(), data.ino()) })
}

/// Where the system puts pictures and recordings of the screen, if the user has chosen a folder.
fn screenshots() -> Option<PathBuf> {
    autoreleasepool(|_| {
        let settings = NSUserDefaults::initWithSuiteName(objc2::AllocAnyThread::alloc(), Some(&text("com.apple.screencapture")))?;
        Some(PathBuf::from(settings.stringForKey(&text("location"))?.to_string()))
    })
}

/// What Spotlight is asked for. The words of the model stand in it only as the text of a name.
fn question(wanted: &Wanted, days: Option<u32>) -> String {
    let plain = |word: &str| word.replace(['\\', '"', '*', '\''], "?");
    let mut all = vec![];
    if wanted.sort == Sort::Folder {
        all.push("kMDItemContentType == \"public.folder\"".to_string());
    } else if !wanted.sort.endings().is_empty() {
        let any: Vec<_> = wanted.sort.endings().iter().map(|ending| format!("kMDItemFSName == \"*.{ending}\"c")).collect();
        all.push(format!("({})", any.join(" || ")));
    }
    all.extend(wanted.words.iter().map(|word| format!("kMDItemFSName == \"*{}*\"cd", plain(word))));
    if let Some(days) = days {
        let since = format!("$time.now(-{})", u64::from(days) * 86_400);
        all.push(format!("(kMDItemFSCreationDate >= {since} || kMDItemFSContentChangeDate >= {since})"));
    }
    if all.is_empty() { "kMDItemFSName == \"*\"".into() } else { all.join(" && ") }
}

fn ask_spotlight(question: &str, folder: &Path) -> Vec<PathBuf> {
    autoreleasepool(|_| {
        let (question, scope) = (text(question), NSArray::from_retained_slice(&[text(&folder.to_string_lossy())]));
        // SAFETY: strings and arrays of Foundation are those of CoreFoundation. What is created here is released here, and what
        // the query hands out belongs to it.
        unsafe {
            let query = MDQueryCreate(std::ptr::null(), (&raw const *question).cast(), std::ptr::null(), std::ptr::null());
            if query.is_null() {
                return vec![];
            }
            MDQuerySetSearchScope(query, (&raw const *scope).cast(), 0);
            MDQuerySetMaxCount(query, MOST_LOOKED_AT);
            let mut found = vec![];
            if MDQueryExecute(query, kMDQuerySynchronous) != 0 {
                for place in 0..MDQueryGetResultCount(query) {
                    let item = MDQueryGetResultAtIndex(query, place);
                    let path = if item.is_null() { std::ptr::null() } else { MDItemCopyAttribute(item, kMDItemPath) };
                    if let Some(path) = objc2::rc::Retained::from_raw(path.cast_mut().cast::<NSString>()) {
                        found.push(PathBuf::from(path.to_string()));
                    }
                }
            }
            CFRelease(query);
            found
        }
    })
}

/// The folders that are looked into themselves.
fn folders(wanted: &Wanted, home: &Path, shots: Option<PathBuf>) -> Vec<PathBuf> {
    let own = |names: &[&str]| names.iter().map(|name| home.join(name)).collect::<Vec<_>>();
    match (wanted.place.folder(), wanted.sort) {
        (Some(folder), _) => own(&[folder]),
        // Asking to look into Downloads for a picture of the screen would only make the system ask the user for nothing.
        (None, Sort::ScreenRecording | Sort::Screenshot) => own(&["Desktop"]).into_iter().chain(shots).collect(),
        (None, _) => own(&["Desktop", "Downloads", "Documents"]),
    }
}

fn find(wanted: &Wanted, most: usize, home: &Path, shots: Option<PathBuf>, spotlight: &dyn Fn(&str, &Path) -> Vec<PathBuf>) -> Found {
    let mut closed = vec![];
    let mut paths: HashSet<PathBuf> = HashSet::new();
    let is_meant = |path: &Path| {
        let below = path.strip_prefix(home).is_ok_and(is_the_users);
        below && path.file_name().is_some_and(|name| wanted.fits(&name.to_string_lossy(), path.extension().is_none() && path.is_dir()))
    };
    for folder in folders(wanted, home, shots) {
        match fs::read_dir(&folder) {
            Ok(entries) => paths.extend(entries.flatten().map(|entry| entry.path()).filter(|path| is_meant(path))),
            Err(problem) if problem.kind() == io::ErrorKind::NotFound => {}
            Err(_) => closed.push(folder.file_name().unwrap_or_default().to_string_lossy().into_owned()),
        }
    }
    let scope = wanted.place.folder().map_or_else(|| home.to_path_buf(), |folder| home.join(folder));
    for days in DAYS {
        paths.extend(spotlight(&question(wanted, days), &scope).into_iter().filter(|path| is_meant(path)));
        if paths.len() >= most {
            break;
        }
    }
    let mut files: Vec<_> = paths.iter().filter_map(|path| read(path).ok()).collect();
    let age = |file: &File| if wanted.sort.changes() { file.changed.max(file.made) } else { file.made };
    files.sort_by(|one, two| age(two).cmp(&age(one)).then_with(|| one.path.cmp(&two.path)));
    files.truncate(most);
    Found { files, closed }
}

impl Files for MacFiles {
    fn find(&self, wanted: &Wanted, most: usize) -> Result<Found> {
        let home = std::env::home_dir().ok_or_else(|| Problem::new(ErrorCode::FileNotFound))?;
        let shots = if wanted.place == Place::Anywhere { screenshots() } else { None };
        Ok(find(wanted, most, &home, shots, &ask_spotlight))
    }

    fn look(&self, path: &Path) -> Result<File> {
        read(path).map_err(|_| Problem::about(ErrorCode::FileNotFound, path.file_name().unwrap_or_default().to_string_lossy()))
    }

    fn trash(&self, file: &File) -> Result<()> {
        let url = NSURL::fileURLWithPath(&text(&file.path.to_string_lossy()));
        let moved = autoreleasepool(|_| NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None).is_ok());
        // Only what is really gone from there counts.
        if moved && !file.path.exists() { Ok(()) } else { Err(Problem::about(ErrorCode::PathNotAllowed, file.name())) }
    }

    fn show(&self, file: &File) -> Result<()> {
        self.look(&file.path)?;
        let url = NSURL::fileURLWithPath(&text(&file.path.to_string_lossy()));
        autoreleasepool(|_| NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url])));
        Ok(())
    }

    fn moment(&self, time: SystemTime) -> Moment {
        crate::computer::moment(time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("helios-files-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&home);
        for folder in ["Desktop", "Downloads", "Documents", "Movies/Screen Recordings", "Pictures/Screenshots", "Library/Caches"] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        home
    }
    fn put(home: &Path, path: &str, age: u64) -> PathBuf {
        let path = home.join(path);
        fs::write(&path, "x").unwrap();
        // Setting an earlier change also sets the time it was made, on this file system.
        fs::File::options().write(true).open(&path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        path
    }
    fn names(found: &Found) -> Vec<String> {
        found.files.iter().map(File::name).collect()
    }

    /// Seen on a real computer: the recording was made a minute ago, and the search knew only the one from November.
    #[test]
    fn a_new_file_is_found_before_spotlight_knows_it() {
        let home = home("new");
        let old = put(&home, "Movies/Screen Recordings/Screen Recording 2026-11-24.mov", 9000);
        put(&home, "Desktop/Screen Recording 2026-12-31 at 11.43.58.mov", 60);
        put(&home, "Pictures/Screenshots/Screen Recording 2026-12-30.mov", 5000);
        put(&home, "Desktop/Holiday.mov", 10);
        put(&home, "Library/Caches/Screen Recording 2027.mov", 1);
        let hidden = home.join("Library/Caches/Screen Recording 2027.mov");
        let wanted = Wanted { sort: Sort::ScreenRecording, ..Wanted::default() };
        let found = find(&wanted, 10, &home, Some(home.join("Pictures/Screenshots")), &|_, _| vec![old.clone(), hidden.clone()]);
        assert_eq!(names(&found), ["Screen Recording 2026-12-31 at 11.43.58.mov", "Screen Recording 2026-12-30.mov", "Screen Recording 2026-11-24.mov"]);
        assert!(found.closed.is_empty());
        fs::remove_dir_all(home).unwrap();
    }

    /// What is asked for before a search is what the search looks into.
    #[test]
    fn a_search_says_beforehand_what_it_looks_into() {
        for sort in Sort::ALL {
            for place in Place::ALL {
                let wanted = Wanted { sort, place, words: vec![] };
                let mut looked: Vec<_> =
                    folders(&wanted, Path::new("/u"), None).iter().filter_map(|folder| folder.file_name()?.to_str().map(String::from)).collect();
                looked.retain(|name| !["Movies", "Pictures"].contains(&name.as_str()));
                let said: Vec<_> = wanted.needs().iter().filter_map(|what| what.folder()).collect();
                assert_eq!(looked, said, "{sort:?} {place:?}");
            }
        }
    }

    #[test]
    fn a_folder_with_an_ending_is_still_a_folder() {
        let home = home("ending");
        fs::create_dir_all(home.join("Documents/Work 2026.backup/all")).unwrap();
        let file = read(&home.join("Documents/Work 2026.backup")).unwrap();
        assert!(file.holds_more && !file.is_folder);
        assert!(!read(&put(&home, "Documents/a.pdf", 5)).unwrap().holds_more);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_folder_that_is_closed_is_told() {
        use std::os::unix::fs::PermissionsExt;
        let home = home("closed");
        fs::set_permissions(home.join("Desktop"), fs::Permissions::from_mode(0o000)).unwrap();
        let found = find(&Wanted { sort: Sort::ScreenRecording, ..Wanted::default() }, 10, &home, None, &|_, _| vec![]);
        fs::set_permissions(home.join("Desktop"), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(found, Found { files: vec![], closed: vec!["Desktop".into()] });
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_name_is_only_a_name_in_the_question() {
        let wanted = Wanted { sort: Sort::Pdf, place: Place::Anywhere, words: vec!["a\" || kMDItemFSName == \"*".into()] };
        assert_eq!(question(&wanted, None), "(kMDItemFSName == \"*.pdf\"c) && kMDItemFSName == \"*a? || kMDItemFSName == ??*\"cd");
        assert!(question(&Wanted::default(), Some(30)).contains("$time.now(-2592000)"));
    }

    /// With the real Spotlight of this computer. Only that it answers, and only with what was asked for.
    #[test]
    fn spotlight_answers() {
        let Some(home) = std::env::home_dir() else { return };
        for path in ask_spotlight(&question(&Wanted { sort: Sort::Pdf, ..Wanted::default() }, None), &home) {
            assert!(path.starts_with(&home) && path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("pdf")));
        }
    }

    #[test]
    fn the_trash_takes_only_what_is_there() {
        let home = home("trash");
        let file = read(&put(&home, "Desktop/helios-test-of-the-trash.txt", 5)).unwrap();
        fs::remove_file(&file.path).unwrap();
        assert!(MacFiles.trash(&file).is_err() && MacFiles.look(&file.path).is_err() && MacFiles.show(&file).is_err());
        fs::remove_dir_all(home).unwrap();
    }
}
