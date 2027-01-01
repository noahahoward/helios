//! The system asks the user before Helios may look into some folders, and a look into one that is not decided does not come
//! back until the user has answered. So the look runs on a thread of its own, Helios says what it waits for, and a stop ends
//! the wait at once.
use super::*;
use helios_platform::files::{Files, Found, Wanted};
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
    /// answered after the longest wait: then nothing must be done that looks into it.
    pub(crate) fn wait_for_folders(&self, what: &[Permission], report: &dyn Fn(Phase), stop: StopToken) -> Result<Option<Permission>> {
        let permissions = &self.hand.allowance.permissions;
        for &folder in what {
            self.hand.signal.check(stop)?;
            permissions.look_into(folder);
            let since = Instant::now();
            let (mut is_said, mut watched) = (false, false);
            let has_come = loop {
                if !permissions.is_looking(folder) {
                    break Ok(true);
                }
                if let Err(stopped) = self.hand.signal.check(stop) {
                    break Err(stopped);
                }
                if !is_said && since.elapsed() >= QUIETLY {
                    is_said = true;
                    // Whoever answers uses the mouse and the keyboard, and takes nothing over by that.
                    if let Some(takeover) = &self.takeover {
                        watched = takeover.is_running();
                        takeover.stop();
                    }
                    permissions.about_to_ask();
                    report(Phase::Helper(waits_for(folder)));
                }
                if since.elapsed() >= self.hand.allowance.most {
                    break Ok(false);
                }
                std::thread::sleep(SLICE);
            };
            if let Some(takeover) = self.takeover.as_ref().filter(|_| watched) {
                takeover.start();
            }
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
