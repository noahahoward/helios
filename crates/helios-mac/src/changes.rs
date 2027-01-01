//! Renames, moves, copies and new text files. Nothing is ever written over: the system itself refuses a name that is taken. A
//! file is known by its number on the disk, which is looked at before and after each step.
use crate::{
    ffi::{CLONE_NOFOLLOW, RENAME_EXCL, clonefile, renamex_np},
    files::{MacFiles, read},
};
use helios_platform::{
    changes::{FileChanges, NotDone, Plan, Rename, TextKind, name_problem, new_content, new_music, new_names, plan_into, plan_rename},
    files::{File, Files, Place, is_the_users},
};
use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    fs, io,
    io::Write,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Default)]
pub struct MacChanges;

type Which = (u64, u64);

fn which(path: &Path) -> Option<Which> {
    fs::symlink_metadata(path).ok().map(|data| (data.dev(), data.ino()))
}
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}
fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Calls one of the two that take two paths.
fn call(from: &Path, to: &Path, what: unsafe extern "C" fn(*const std::ffi::c_char, *const std::ffi::c_char, u32) -> i32, flags: u32) -> io::Result<()> {
    let path = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput));
    let (from, to) = (path(from)?, path(to)?);
    // SAFETY: both paths end with a zero and live until the call is over.
    if unsafe { what(from.as_ptr(), to.as_ptr(), flags) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

fn said(problem: &io::Error, from: &Path, to: &Path) -> NotDone {
    match problem.kind() {
        io::ErrorKind::AlreadyExists | io::ErrorKind::DirectoryNotEmpty => NotDone::Taken(name(to)),
        io::ErrorKind::CrossesDevices => NotDone::OtherDisk(name(from)),
        io::ErrorKind::NotFound => NotDone::Changed(name(from)),
        kind => NotDone::Failed(format!("{}: {kind}", name(from))),
    }
}

/// Whether this is a folder of the user's own that things can be put into.
fn is_a_users_folder(home: &Path, folder: &Path) -> bool {
    let (Ok(folder), Ok(home)) = (fs::canonicalize(folder), fs::canonicalize(home)) else { return false };
    // Documents that are folders on the disk, which `is_the_users` does not know: putting something into one would spoil it.
    const DOCUMENTS: [&str; 7] = ["key", "pages", "numbers", "rtfd", "playground", "pkg", "sparsebundle"];
    let is_one = |part: &std::ffi::OsStr| Path::new(part).extension().is_some_and(|ending| DOCUMENTS.iter().any(|one| ending.eq_ignore_ascii_case(one)));
    // Asked for a file inside, so that a folder that looks like one file does not count.
    folder.is_dir() && folder.strip_prefix(home).is_ok_and(|below| is_the_users(&below.join("file")) && !below.iter().any(is_one))
}

/// The files that have been moved, and where each was and is.
#[derive(Default)]
struct Journal {
    steps: Vec<(PathBuf, PathBuf, Which)>,
}
impl Journal {
    fn move_one(&mut self, from: &Path, to: &Path, meant: Which) -> Result<(), NotDone> {
        if which(from) != Some(meant) {
            return Err(NotDone::Changed(name(from)));
        }
        call(from, to, renamex_np, RENAME_EXCL).map_err(|problem| said(&problem, from, to))?;
        let moved = which(to);
        // Another one was put there between the look and the move. It goes back, or is told of with the others.
        if moved != Some(meant) {
            if call(to, from, renamex_np, RENAME_EXCL).is_err() {
                self.steps.push((from.into(), to.into(), moved.unwrap_or(meant)));
            }
            return Err(NotDone::Changed(name(from)));
        }
        self.steps.push((from.into(), to.into(), meant));
        Ok(())
    }

    /// Puts everything back, the last first. What stays where it should not is told.
    fn back(self, problem: NotDone) -> NotDone {
        let mut began: HashMap<Which, PathBuf> = HashMap::new();
        let mut now: HashMap<Which, PathBuf> = HashMap::new();
        for (from, to, which) in &self.steps {
            began.entry(*which).or_insert_with(|| from.clone());
            now.insert(*which, to.clone());
        }
        for (from, to, meant) in self.steps.iter().rev() {
            if now.get(meant) == Some(to) && which(to) == Some(*meant) && call(to, from, renamex_np, RENAME_EXCL).is_ok() {
                now.insert(*meant, from.clone());
            }
        }
        let left: Vec<_> = began
            .iter()
            .filter(|(which, was)| now.get(which) != Some(was))
            .map(|(which, was)| format!("\"{}\" is now at {}", name(was), now[which].display()))
            .collect();
        if left.is_empty() { problem } else { NotDone::Stranded(left) }
    }
}

/// Before anything is touched: every file is still the one that was meant, and every other folder is one of the user's.
fn check(home: &Path, plan: &Plan) -> Result<(), NotDone> {
    let mut goals = HashSet::new();
    for step in &plan.steps {
        if which(&step.from) != Some(step.which) {
            return Err(NotDone::Changed(name(&step.from)));
        }
        if !goals.insert(step.to.to_string_lossy().to_lowercase()) {
            return Err(NotDone::Twice(name(&step.to)));
        }
        let folder = step.to.parent().unwrap_or(&step.to);
        if step.from.parent() != Some(folder) && !is_a_users_folder(home, folder) {
            return Err(NotDone::BadFolder(name(folder)));
        }
    }
    Ok(())
}

fn carry_out(home: &Path, plan: &Plan) -> Result<(), NotDone> {
    check(home, plan)?;
    let key = |path: &Path| path.to_string_lossy().to_lowercase();
    let goals: HashSet<_> = plan.steps.iter().map(|step| key(&step.to)).collect();
    let mut journal = Journal::default();
    let mut run = || {
        // Who has a name that somebody gets steps aside first. So names can swap, go round, or change only their capitals.
        let mut aside = HashMap::new();
        for (number, step) in plan.steps.iter().enumerate().filter(|(_, step)| goals.contains(&key(&step.from))) {
            let between = step.from.with_file_name(format!("helios-renaming-{}-{number}", std::process::id()));
            journal.move_one(&step.from, &between, step.which)?;
            aside.insert(number, between);
        }
        for (number, step) in plan.steps.iter().enumerate() {
            journal.move_one(aside.get(&number).unwrap_or(&step.from), &step.to, step.which)?;
        }
        Ok(())
    };
    run().map_err(|problem| journal.back(problem))
}

/// Removes a copy that was made a moment ago, if it is still that.
fn remove_own(copy: &File) -> bool {
    which(&copy.path) == Some(copy.which) && if copy.holds_more { fs::remove_dir_all(&copy.path) } else { fs::remove_file(&copy.path) }.is_ok()
}

fn copy(home: &Path, plan: &Plan) -> Result<Vec<File>, NotDone> {
    check(home, plan)?;
    let mut made: Vec<File> = vec![];
    let mut run = || {
        for step in &plan.steps {
            // A clone is there in one go or not at all, also of a folder, and never over something else.
            call(&step.from, &step.to, clonefile, CLONE_NOFOLLOW).map_err(|problem| said(&problem, &step.from, &step.to))?;
            made.push(read(&step.to).map_err(|problem| said(&problem, &step.from, &step.to))?);
            if which(&step.from) != Some(step.which) {
                return Err(NotDone::Changed(name(&step.from)));
            }
        }
        Ok(())
    };
    match run() {
        Ok(()) => Ok(made),
        Err(problem) => {
            let left: Vec<_> = made.iter().filter(|copy| !remove_own(copy)).map(|copy| format!("a copy stayed at {}", copy.path.display())).collect();
            Err(if left.is_empty() { problem } else { NotDone::Stranded(left) })
        }
    }
}

/// `remove` is the trash. Tests have their own, so that nothing of theirs gets into the user's.
fn undo_copy(copies: &[File], remove: &dyn Fn(&File) -> bool) -> Result<(), NotDone> {
    if let Some(other) = copies.iter().find(|copy| !read(&copy.path).is_ok_and(|now| now.is_still(copy))) {
        return Err(NotDone::Changed(other.name()));
    }
    let left: Vec<_> = copies.iter().filter(|copy| !remove(copy)).map(|copy| format!("the copy is still at {}", copy.path.display())).collect();
    if left.is_empty() { Ok(()) } else { Err(NotDone::Stranded(left)) }
}

fn write(home: &Path, place: Place, wanted: &str, kind: TextKind, text: &str) -> Result<File, NotDone> {
    put(home, place, wanted, kind, new_content(text, kind)?.as_bytes())
}

/// A new file with what was looked at before.
fn put(home: &Path, place: Place, wanted: &str, kind: TextKind, content: &[u8]) -> Result<File, NotDone> {
    let folder = match place {
        Place::Desktop | Place::Documents | Place::Downloads => home.join(place.folder().unwrap_or_default()),
        _ => return Err(NotDone::BadFolder(place.word().into())),
    };
    for new in new_names(wanted, kind)? {
        let path = folder.join(&new);
        // Never one that is there, and never one that can be run.
        let mut file = match fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&path) {
            Ok(file) => file,
            Err(problem) if problem.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(problem) => return Err(NotDone::Failed(format!("{new}: {}", problem.kind()))),
        };
        let written = file.write_all(content).and_then(|()| file.sync_all()).and_then(|()| read(&path));
        return written.map_err(|problem| {
            _ = fs::remove_file(&path);
            NotDone::Failed(format!("{new}: {}", problem.kind()))
        });
    }
    Err(NotDone::Taken(wanted.into()))
}

fn make_folder(home: &Path, path: &Path) -> Result<File, NotDone> {
    let new = name(path);
    if let Some(why) = name_problem(&new) {
        return Err(NotDone::BadName(new, why));
    }
    if !is_a_users_folder(home, path.parent().unwrap_or(path)) {
        return Err(NotDone::BadFolder(new));
    }
    fs::create_dir(path).map_err(|problem| said(&problem, path, path))?;
    // A name such as "x.key" would make a document of it, and nothing goes into one.
    if !is_a_users_folder(home, path) {
        _ = fs::remove_dir(path);
        return Err(NotDone::BadFolder(new));
    }
    read(path).map_err(|problem| said(&problem, path, path))
}

/// Only empty folders go, which the system itself makes sure of.
fn remove_folder(folder: &File) -> Result<(), NotDone> {
    if which(&folder.path) != Some(folder.which) {
        return Err(NotDone::Changed(folder.name()));
    }
    fs::remove_dir(&folder.path).map_err(|problem| NotDone::Failed(format!("{}: {}", folder.name(), problem.kind())))
}

fn home() -> Result<PathBuf, NotDone> {
    std::env::home_dir().ok_or_else(|| NotDone::Failed("there is no home folder".into()))
}

impl FileChanges for MacChanges {
    fn folder(&self, place: Place) -> Option<PathBuf> {
        Some(home().ok()?.join(place.folder()?))
    }
    fn make_folder(&self, path: &Path) -> Result<File, NotDone> {
        make_folder(&home()?, path)
    }
    fn remove_folder(&self, folder: &File) -> Result<(), NotDone> {
        remove_folder(folder)
    }
    fn plan_rename(&self, files: &[File], how: &Rename) -> Result<Plan, NotDone> {
        plan_rename(files, how, &crate::computer::moment, &is_there)
    }
    fn plan_into(&self, files: &[File], folder: &Path) -> Result<Plan, NotDone> {
        // By their real paths, so that no link leads a folder into itself.
        let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.into());
        let into_itself = files.iter().any(|file| file.holds_more && real(folder).starts_with(real(&file.path)));
        if into_itself || !is_a_users_folder(&home()?, folder) {
            return Err(NotDone::BadFolder(name(folder)));
        }
        plan_into(files, folder, &is_there)
    }
    fn carry_out(&self, plan: &Plan) -> Result<(), NotDone> {
        carry_out(&home()?, plan)
    }
    fn undo(&self, plan: &Plan) -> Result<(), NotDone> {
        carry_out(&home()?, &plan.reversed())
    }
    fn copy(&self, plan: &Plan) -> Result<Vec<File>, NotDone> {
        copy(&home()?, plan)
    }
    fn undo_copy(&self, copies: &[File]) -> Result<(), NotDone> {
        undo_copy(copies, &|copy| MacFiles.trash(copy).is_ok())
    }
    fn write(&self, place: Place, name: &str, kind: TextKind, text: &str) -> Result<File, NotDone> {
        write(&home()?, place, name, kind, text)
    }
    fn write_music(&self, place: Place, name: &str, midi: &[u8]) -> Result<File, NotDone> {
        put(&home()?, place, name, TextKind::Midi, new_music(midi)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::changes::Case;

    /// A made-up user's folder of its own, gone again at the end, also if the test fails.
    struct Home(PathBuf);
    impl Home {
        fn new(test: &str) -> Home {
            let home = std::env::temp_dir().join(format!("helios-changes-{test}-{}", std::process::id()));
            _ = fs::remove_dir_all(&home);
            for folder in ["Desktop", "Documents/Old", "Downloads"] {
                fs::create_dir_all(home.join(folder)).unwrap();
            }
            Home(home)
        }
        /// A file that holds its own name.
        fn put(&self, path: &str) -> File {
            fs::write(self.0.join(path), name(Path::new(path))).unwrap();
            read(&self.0.join(path)).unwrap()
        }
        fn holds(&self, path: &str) -> String {
            fs::read_to_string(self.0.join(path)).unwrap_or_default()
        }
        fn names(&self, folder: &str) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(self.0.join(folder)).unwrap().map(|entry| name(&entry.unwrap().path())).collect();
            names.sort();
            names
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }

    fn step(from: &File, to: &str) -> helios_platform::changes::Step {
        helios_platform::changes::Step { from: from.path.clone(), to: from.path.with_file_name(to), which: from.which }
    }

    #[test]
    fn names_swap_and_come_back() {
        let home = Home::new("swap");
        let (a, b, c) = (home.put("Desktop/a.txt"), home.put("Desktop/b.txt"), home.put("Desktop/c.txt"));
        let plan = Plan { steps: vec![step(&a, "b.txt"), step(&b, "a.txt"), step(&c, "C.txt")] };
        carry_out(&home.0, &plan).unwrap();
        assert_eq!(home.names("Desktop"), ["C.txt", "a.txt", "b.txt"]);
        assert_eq!((home.holds("Desktop/a.txt"), home.holds("Desktop/b.txt")), ("b.txt".into(), "a.txt".into()));
        carry_out(&home.0, &plan.reversed()).unwrap();
        assert_eq!(home.names("Desktop"), ["a.txt", "b.txt", "c.txt"]);
        assert_eq!(home.holds("Desktop/a.txt"), "a.txt");
    }

    #[test]
    fn a_pattern_on_real_files() {
        let home = Home::new("pattern");
        let files = [home.put("Desktop/IMG_2.jpg"), home.put("Desktop/IMG_10.jpg")];
        let plan = MacChanges.plan_rename(&files, &Rename::Pattern { pattern: "trip-{n}".into(), first: 1 }).unwrap();
        carry_out(&home.0, &plan).unwrap();
        assert_eq!((home.holds("Desktop/trip-1.jpg"), home.holds("Desktop/trip-2.jpg")), ("IMG_2.jpg".into(), "IMG_10.jpg".into()));
        let now = [read(&home.0.join("Desktop/trip-1.jpg")).unwrap()];
        let capitals = MacChanges.plan_rename(&now, &Rename::Case(Case::Capital)).unwrap();
        carry_out(&home.0, &capitals).unwrap();
        assert_eq!(home.names("Desktop"), ["TRIP-1.jpg", "trip-2.jpg"]);
    }

    #[test]
    fn a_failed_step_puts_everything_back() {
        let home = Home::new("back");
        let (a, b) = (home.put("Desktop/a.txt"), home.put("Desktop/b.txt"));
        home.put("Desktop/taken.txt");
        // Made after the plan, so only the system can say no.
        let plan = Plan { steps: vec![step(&a, "b.txt"), step(&b, "taken.txt")] };
        assert_eq!(carry_out(&home.0, &plan), Err(NotDone::Taken("taken.txt".into())));
        assert_eq!(home.names("Desktop"), ["a.txt", "b.txt", "taken.txt"]);
        assert_eq!(
            (home.holds("Desktop/a.txt"), home.holds("Desktop/b.txt"), home.holds("Desktop/taken.txt")),
            ("a.txt".into(), "b.txt".into(), "taken.txt".into())
        );
    }

    #[test]
    fn another_file_with_the_name_is_not_touched() {
        let home = Home::new("other");
        let (a, b) = (home.put("Desktop/a.txt"), home.put("Desktop/b.txt"));
        let plan = Plan { steps: vec![step(&a, "x.txt"), step(&b, "y.txt")] };
        // Kept under another name, so that the disk cannot give its number to the new one.
        fs::rename(&b.path, home.0.join("Desktop/kept.txt")).unwrap();
        home.put("Desktop/b.txt");
        assert_eq!(carry_out(&home.0, &plan), Err(NotDone::Changed("b.txt".into())));
        assert_eq!(home.names("Desktop"), ["a.txt", "b.txt", "kept.txt"]);
    }

    #[test]
    fn moves_into_a_folder_and_back() {
        let home = Home::new("move");
        let a = home.put("Desktop/a.txt");
        fs::create_dir(home.0.join("Desktop/Work")).unwrap();
        home.put("Desktop/Work/in.txt");
        let work = read(&home.0.join("Desktop/Work")).unwrap();
        let old = home.0.join("Documents/Old");
        let plan = plan_into(&[a, work], &old, &is_there).unwrap();
        carry_out(&home.0, &plan).unwrap();
        assert_eq!(home.names("Documents/Old"), ["Work", "a.txt"]);
        carry_out(&home.0, &plan.reversed()).unwrap();
        assert_eq!(home.names("Desktop"), ["Work", "a.txt"]);
        assert!(home.names("Documents/Old").is_empty());
    }

    #[test]
    fn only_folders_of_the_user() {
        let home = Home::new("folders");
        for folder in [".hidden", "Library/Caches", "Documents/Slides.key"] {
            fs::create_dir_all(home.0.join(folder)).unwrap();
            assert!(!is_a_users_folder(&home.0, &home.0.join(folder)), "{folder}");
        }
        std::os::unix::fs::symlink(home.0.join("Library/Caches"), home.0.join("Desktop/link")).unwrap();
        assert!(!is_a_users_folder(&home.0, &home.0.join("Desktop/link")));
        assert!(!is_a_users_folder(&home.0, Path::new("/")) && !is_a_users_folder(&home.0, &home.0.join("none")));
        assert!(is_a_users_folder(&home.0, &home.0) && is_a_users_folder(&home.0, &home.0.join("Documents/Old")));
        let a = home.put("Desktop/a.txt");
        let plan = plan_into(&[a], &home.0.join("Library/Caches"), &is_there).unwrap();
        assert!(matches!(carry_out(&home.0, &plan), Err(NotDone::BadFolder(_))));
    }

    #[test]
    fn copies_all_or_nothing_and_takes_them_back() {
        let home = Home::new("copy");
        let (a, b) = (home.put("Desktop/a.txt"), home.put("Desktop/b.txt"));
        let old = home.0.join("Documents/Old");
        let plan = plan_into(&[a, b], &old, &is_there).unwrap();
        let blocker = home.put("Documents/Old/b.txt");
        assert_eq!(copy(&home.0, &plan), Err(NotDone::Taken("b.txt".into())));
        assert_eq!(home.names("Documents/Old"), ["b.txt"]);
        fs::remove_file(blocker.path).unwrap();
        let made = copy(&home.0, &plan).unwrap();
        assert_eq!((home.names("Documents/Old"), home.names("Desktop")), (vec!["a.txt".into(), "b.txt".into()], vec!["a.txt".into(), "b.txt".into()]));
        let remove = |copy: &File| fs::remove_file(&copy.path).is_ok();
        fs::write(&made[1].path, "the user wrote more").unwrap();
        assert_eq!(undo_copy(&made, &remove), Err(NotDone::Changed("b.txt".into())));
        assert_eq!(home.names("Documents/Old").len(), 2, "nothing goes if one was changed");
        undo_copy(&made[..1], &remove).unwrap();
        assert_eq!(home.names("Documents/Old"), ["b.txt"]);
    }

    #[test]
    fn a_folder_is_made_once_and_only_goes_while_empty() {
        let home = Home::new("make");
        let path = home.0.join("Desktop/Receipts");
        let made = make_folder(&home.0, &path).unwrap();
        assert_eq!(make_folder(&home.0, &path), Err(NotDone::Taken("Receipts".into())));
        home.put("Desktop/Receipts/a.txt");
        assert!(remove_folder(&made).is_err() && path.is_dir(), "not with something in it");
        fs::remove_file(path.join("a.txt")).unwrap();
        remove_folder(&made).unwrap();
        assert!(home.names("Desktop").is_empty());
        for never in [".hidden", "Slides.key", "a/b"] {
            assert!(make_folder(&home.0, &home.0.join("Desktop").join(never)).is_err(), "{never}");
        }
        assert!(make_folder(&home.0, &home.0.join("Library/Nothing")).is_err());
        assert!(home.names("Desktop").is_empty());
    }

    #[test]
    fn a_new_text_never_writes_over() {
        use std::os::unix::fs::PermissionsExt;
        let home = Home::new("write");
        let one = write(&home.0, Place::Desktop, "list", TextKind::Txt, "one").unwrap();
        let two = write(&home.0, Place::Desktop, "list.txt", TextKind::Txt, "two").unwrap();
        assert_eq!((one.name(), two.name()), ("list.txt".into(), "list 2.txt".into()));
        assert_eq!((home.holds("Desktop/list.txt"), home.holds("Desktop/list 2.txt")), ("one".into(), "two".into()));
        assert_eq!(fs::metadata(&one.path).unwrap().permissions().mode() & 0o111, 0);
        assert!(write(&home.0, Place::Anywhere, "a", TextKind::Txt, "").is_err());
        assert!(write(&home.0, Place::Desktop, ".zshrc", TextKind::Txt, "").is_err());
        assert_eq!(home.names("Desktop").len(), 2);
    }
}
