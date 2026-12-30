//! Whether anybody is there: screen lock, sleep, another user.
use crate::{ffi::*, text};
use block2::RcBlock;
use helios_core::session::Away;
use helios_platform::SessionNews;
use objc2::{
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSDictionary, NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNumber, NSObject, NSString};
use std::{ptr::NonNull, sync::Arc};

type Tell = Arc<dyn Fn(Away, bool) + Send + Sync>;
type Token = Retained<ProtocolObject<dyn NSObjectProtocol>>;

#[derive(Default)]
pub struct MacSession(Vec<(Retained<NSNotificationCenter>, Token)>);

const LOCK: [(&str, Away, bool); 2] = [("com.apple.screenIsLocked", Away::ScreenLocked, true), ("com.apple.screenIsUnlocked", Away::ScreenLocked, false)];
const WORKSPACE: [(&str, Away, bool); 4] = [
    ("NSWorkspaceWillSleepNotification", Away::Asleep, true),
    ("NSWorkspaceDidWakeNotification", Away::Asleep, false),
    ("NSWorkspaceSessionDidResignActiveNotification", Away::OtherUser, true),
    ("NSWorkspaceSessionDidBecomeActiveNotification", Away::OtherUser, false),
];

impl SessionNews for MacSession {
    fn listen(&mut self, tell: Tell) {
        let distributed: Retained<NSNotificationCenter> = Retained::into_super(NSDistributedNotificationCenter::defaultCenter());
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        let news = LOCK.iter().map(|entry| (&distributed, entry)).chain(WORKSPACE.iter().map(|entry| (&workspace, entry)));
        for (center, &(name, cause, active)) in news {
            let tell = tell.clone();
            let block = RcBlock::new(move |_: NonNull<NSNotification>| tell(cause, active));
            // SAFETY: the block only calls `tell`, which may run on any thread.
            let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&text(name)), None, None, &block) };
            self.0.push((center.clone(), token));
        }
        // The news only tell what changes from now on.
        for (cause, active) in now() {
            tell(cause, active);
        }
    }
}

impl Drop for MacSession {
    fn drop(&mut self) {
        for (center, token) in &self.0 {
            // SAFETY: the token came from this center.
            unsafe { center.removeObserver(token.as_ref()) };
        }
    }
}

/// What macOS says about the session right now. If it says nothing, nobody is at this Mac as far as Helios knows.
fn now() -> [(Away, bool); 2] {
    // SAFETY: the function gives a dictionary that belongs to us, or nothing.
    let session = unsafe { Retained::from_raw(CGSessionCopyCurrentDictionary().cast_mut().cast::<NSDictionary<NSString, NSObject>>()) };
    let flag = |key: &str| session.as_ref()?.objectForKey(&text(key))?.downcast::<NSNumber>().ok().map(|n| n.as_bool());
    read(session.is_some(), flag("CGSSessionScreenIsLocked"), flag("kCGSSessionOnConsoleKey"))
}

fn read(is_there: bool, locked: Option<bool>, on_console: Option<bool>) -> [(Away, bool); 2] {
    [(Away::ScreenLocked, locked.unwrap_or(!is_there)), (Away::OtherUser, !on_console.unwrap_or(false))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn if_macos_does_not_say_assume_nobody_is_there() {
        let away = |is_there, locked, console| read(is_there, locked, console).iter().any(|(_, active)| *active);
        assert!(away(false, None, None));
        assert!(!away(true, None, Some(true)));
        assert!(away(true, Some(true), Some(true)));
        assert!(away(true, None, Some(false)) && away(true, None, None));
    }
}
