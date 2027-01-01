//! The folders a system asks about before Helios may look into them. macOS has no way to find out whether it has asked, and
//! looking into a folder that is not decided does not come back until the user has answered. So a look runs on a thread of its
//! own, which nothing waits for, and what came of it is noted for the pages of Helios.
use crate::{Answer, Permission};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// What came of a look, kept through a restart.
pub trait Notes: Send + Sync {
    fn get(&self, what: Permission) -> Option<bool>;
    fn set(&self, what: Permission, allowed: Option<bool>);
}

type Look = dyn Fn(&Path) -> io::Result<()> + Send + Sync;

pub struct Folders {
    home: PathBuf,
    look: Arc<Look>,
    notes: Arc<dyn Notes>,
    looking: Arc<Mutex<HashSet<Permission>>>,
}

fn locked(looking: &Mutex<HashSet<Permission>>) -> MutexGuard<'_, HashSet<Permission>> {
    looking.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Folders {
    /// `look` reads the beginning of the folder, which is what makes a system ask.
    pub fn new(home: PathBuf, notes: Arc<dyn Notes>, look: impl Fn(&Path) -> io::Result<()> + Send + Sync + 'static) -> Self {
        Self { home, look: Arc::new(look), notes, looking: Arc::default() }
    }

    /// Only what is noted. Nothing here touches the folder.
    pub fn answer(&self, what: Permission) -> Answer {
        match self.notes.get(what) {
            None => Answer::NotAsked,
            Some(true) => Answer::Yes,
            Some(false) => Answer::No,
        }
    }

    /// Returns at once. While one look into a folder has not come back, no other is begun.
    pub fn look_into(&self, what: Permission) {
        let Some(name) = what.folder() else { return };
        if !locked(&self.looking).insert(what) {
            return;
        }
        let (path, look, notes, looking) = (self.home.join(name), self.look.clone(), self.notes.clone(), self.looking.clone());
        let thread = std::thread::Builder::new().name("folder-question".into()).spawn(move || {
            match look(&path) {
                Ok(()) => notes.set(what, Some(true)),
                // A folder that is not there has nothing to keep anybody out of.
                Err(problem) if problem.kind() == io::ErrorKind::NotFound => notes.set(what, Some(true)),
                Err(problem) if problem.kind() == io::ErrorKind::PermissionDenied => notes.set(what, Some(false)),
                Err(_) => {}
            }
            locked(&looking).remove(&what);
        });
        if thread.is_err() {
            locked(&self.looking).remove(&what);
        }
    }

    pub fn is_looking(&self, what: Permission) -> bool {
        locked(&self.looking).contains(&what)
    }

    /// Forgets what is noted, when the system has been made to forget it.
    pub fn forget(&self, what: Permission) {
        self.notes.set(what, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        sync::mpsc,
        time::{Duration, Instant},
    };

    #[derive(Default)]
    struct Memory(Mutex<HashMap<Permission, bool>>);
    impl Notes for Memory {
        fn get(&self, what: Permission) -> Option<bool> {
            self.0.lock().unwrap().get(&what).copied()
        }
        fn set(&self, what: Permission, allowed: Option<bool>) {
            let mut kept = self.0.lock().unwrap();
            match allowed {
                Some(allowed) => _ = kept.insert(what, allowed),
                None => _ = kept.remove(&what),
            }
        }
    }

    fn until(is_so: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !is_so() {
            assert!(Instant::now() < end, "never");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A look that stays, as behind a question of the system, until the test answers it.
    fn held() -> (Folders, mpsc::Sender<bool>, Arc<Mutex<Vec<PathBuf>>>) {
        let (answer, answers) = mpsc::channel::<bool>();
        let (answers, seen) = (Mutex::new(answers), Arc::new(Mutex::new(vec![])));
        let looked = seen.clone();
        let folders = Folders::new("/u".into(), Arc::new(Memory::default()), move |path| {
            looked.lock().unwrap().push(path.to_path_buf());
            match answers.lock().unwrap().recv() {
                Ok(false) => Err(io::ErrorKind::PermissionDenied.into()),
                _ => Ok(()),
            }
        });
        (folders, answer, seen)
    }

    #[test]
    fn a_folder_that_is_not_decided_holds_nobody_up_and_is_looked_into_once() {
        let (folders, answer, seen) = held();
        assert_eq!(folders.answer(Permission::Documents), Answer::NotAsked);
        assert!(seen.lock().unwrap().is_empty(), "to know is not to look");
        let start = Instant::now();
        folders.look_into(Permission::Documents);
        folders.look_into(Permission::Documents);
        assert!(start.elapsed() < Duration::from_secs(1) && folders.is_looking(Permission::Documents));
        until(|| seen.lock().unwrap().len() == 1);
        assert_eq!(folders.answer(Permission::Documents), Answer::NotAsked, "nobody has answered yet");
        answer.send(false).unwrap();
        until(|| !folders.is_looking(Permission::Documents));
        assert_eq!(folders.answer(Permission::Documents), Answer::No);
        assert_eq!(*seen.lock().unwrap(), [PathBuf::from("/u/Documents")], "one thread for one question");
        folders.look_into(Permission::Documents);
        answer.send(true).unwrap();
        until(|| !folders.is_looking(Permission::Documents));
        assert_eq!(folders.answer(Permission::Documents), Answer::Yes, "what is so now");
        folders.forget(Permission::Documents);
        assert_eq!(folders.answer(Permission::Documents), Answer::NotAsked);
    }

    #[test]
    fn what_is_no_folder_is_left_alone() {
        let (folders, _answer, seen) = held();
        folders.look_into(Permission::Camera);
        assert!(!folders.is_looking(Permission::Camera) && seen.lock().unwrap().is_empty());
    }
}
