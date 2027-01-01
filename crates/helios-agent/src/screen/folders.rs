//! The system asks the user before Helios may look into some folders, and a look into one that is not decided does not come
//! back until the user has answered. So the look runs on a thread of its own, Helios says what it waits for, and a stop ends
//! the wait at once.
use super::*;
use helios_platform::{
    Answer,
    files::{Files, Found, Wanted},
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

/// A folder that is decided is looked into at once. After this long the system is taken to be asking.
const QUIETLY: Duration = Duration::from_millis(100);
/// How often a wait looks whether a stop has come.
const SLICE: Duration = Duration::from_millis(20);

impl Screen {
    /// Until the user has answered for each of these folders, one after the other. Gives back the first that is still not
    /// answered after the longest wait: then nothing must be done that looks into it. Only for a task of the user, which holds
    /// the turn on the screen.
    pub(crate) fn wait_for_folders(&self, what: &[Permission], report: &dyn Fn(Phase), stop: StopToken) -> Result<Option<Permission>> {
        let permissions = &self.hand.allowance.permissions;
        for &folder in what {
            self.hand.signal.check(stop)?;
            permissions.look_into(folder);
            let since = Instant::now();
            let mut paused = None;
            let has_come = loop {
                if !permissions.is_looking(folder) {
                    break Ok(true);
                }
                if let Err(stopped) = self.hand.signal.check(stop) {
                    break Err(stopped);
                }
                if paused.is_none() && since.elapsed() >= QUIETLY {
                    // Whoever answers uses the mouse and the keyboard, and takes nothing over by that.
                    paused = Some(self.pauses_watch());
                    permissions.about_to_ask();
                    report(Phase::Helper(waits_for(folder)));
                }
                if since.elapsed() >= self.hand.allowance.most {
                    break Ok(false);
                }
                std::thread::sleep(SLICE);
            };
            drop(paused);
            if !has_come? {
                return Ok(Some(folder));
            }
        }
        Ok(None)
    }

    /// Searches for files once the folders it looks into are answered for, on a thread of its own: a search can reach a
    /// folder nobody thought of, and a stop must not wait for it. The folder that is still asked about, if one is.
    pub(crate) fn search_files(
        &self,
        files: &Arc<dyn Files>,
        wanted: &Wanted,
        most: usize,
        report: &dyn Fn(Phase),
        stop: StopToken,
    ) -> Result<std::result::Result<Found, Permission>> {
        let needs = wanted.needs();
        if let Some(open) = self.wait_for_folders(&needs, report, stop)? {
            return Ok(Err(open));
        }
        self.find_aside(files, wanted, most, stop)
    }

    /// The same for whoever does not hold the turn on the screen, such as another program. It never waits for the user: where a
    /// folder is not decided, nothing is asked and nothing is searched.
    pub(crate) fn search_open_files(
        &self,
        files: &Arc<dyn Files>,
        wanted: &Wanted,
        most: usize,
        stop: StopToken,
    ) -> Result<std::result::Result<Found, Permission>> {
        let permissions = &self.hand.allowance.permissions;
        match wanted.needs().into_iter().find(|&folder| permissions.answer(folder) == Some(Answer::NotAsked)) {
            Some(closed) => Ok(Err(closed)),
            None => self.find_aside(files, wanted, most, stop),
        }
    }

    fn find_aside(&self, files: &Arc<dyn Files>, wanted: &Wanted, most: usize, stop: StopToken) -> Result<std::result::Result<Found, Permission>> {
        let needs = wanted.needs();
        let (files, wanted) = (files.clone(), wanted.clone());
        let (tell, told) = mpsc::channel();
        std::thread::Builder::new()
            .name("file-search".into())
            .spawn(move || _ = tell.send(files.find(&wanted, most)))
            .map_err(|_| Problem::new(ErrorCode::FileNotFound))?;
        let since = Instant::now();
        loop {
            self.hand.signal.check(stop)?;
            match told.recv_timeout(SLICE) {
                Ok(found) => return found.map(Ok),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Problem::new(ErrorCode::FileNotFound)),
                Err(mpsc::RecvTimeoutError::Timeout) if since.elapsed() >= self.hand.allowance.most => {
                    return Ok(Err(needs.first().copied().unwrap_or(Permission::Documents)));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

/// What the user reads if nobody has answered and no model says it for Helios.
pub(crate) fn not_answered(folder: Permission) -> String {
    let name = folder.folder().unwrap_or_default();
    format!("macOS is still asking whether Helios may look into your {name} folder. Answer that question, then ask again.")
}

/// What another program is told.
pub(crate) fn not_decided(folder: Permission) -> String {
    let name = folder.folder().unwrap_or_default();
    format!("Helios may not look into the {name} folder yet. The user can allow it in Helios, under Permissions.")
}

/// What the user reads while it waits.
fn waits_for(folder: Permission) -> String {
    let name = folder.folder().unwrap_or_default();
    format!("macOS asks whether Helios may look into your {name} folder. Answer that question and Helios goes on. Stop ends the wait.")
}

/// What the model is told if nobody has answered.
pub(crate) fn still_asked(folder: Permission) -> String {
    let name = folder.folder().unwrap_or_default();
    format!("Not done: macOS is still asking whether Helios may look into the {name} folder. Tell the user to answer that question and then to ask again.")
}
