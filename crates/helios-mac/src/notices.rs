//! Whether Helios may show notifications, from UserNotifications. Nothing sends one yet: this is only the question.
use block2::RcBlock;
use helios_platform::Answer;
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSBundle, NSError};
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {
    /// Only asked for so that the system loads UserNotifications.
    static UNNotificationDefaultActionIdentifier: &'static objc2_foundation::NSString;
}

/// `UNAuthorizationStatus` as it was last told. macOS says it only some time after it is asked for.
static LAST: AtomicIsize = AtomicIsize::new(0);
/// `UNAuthorizationOptionSound | UNAuthorizationOptionAlert`.
const WANTED: usize = 2 | 4;

/// Outside an app there is no center, and asking for it ends the program.
fn center() -> Option<Retained<AnyObject>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    // SAFETY: a constant of the framework, and the center of this app.
    unsafe {
        std::hint::black_box(UNNotificationDefaultActionIdentifier);
        Some(msg_send![class!(UNUserNotificationCenter), currentNotificationCenter])
    }
}

fn answer_of(status: isize) -> Answer {
    match status {
        0 => Answer::NotAsked,
        1 => Answer::No,
        _ => Answer::Yes,
    }
}

/// What was last told, and has macOS tell it again. Nothing comes up.
pub(crate) fn answer() -> Answer {
    if let Some(center) = center() {
        // SAFETY: the block takes the settings that the method hands to it, and only reads them.
        unsafe {
            let told = RcBlock::new(|settings: *mut AnyObject| {
                if let Some(settings) = settings.as_ref() {
                    let status: isize = msg_send![settings, authorizationStatus];
                    LAST.store(status, SeqCst);
                }
            });
            let () = msg_send![&*center, getNotificationSettingsWithCompletionHandler: &*told];
        }
    }
    answer_of(LAST.load(SeqCst))
}

/// macOS shows its question only if it has not been answered yet.
pub(crate) fn ask() {
    let Some(center) = center() else { return };
    // SAFETY: the block has the form the method takes, holds nothing and may run on any thread.
    unsafe {
        let answered = RcBlock::new(|granted: Bool, _: *mut NSError| LAST.store(if granted.as_bool() { 2 } else { 1 }, SeqCst));
        let () = msg_send![&*center, requestAuthorizationWithOptions: WANTED, completionHandler: &*answered];
    }
}

/// A test program is no app, so nothing here reaches macOS.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_an_app_nothing_is_asked() {
        assert!(center().is_none());
        ask();
        assert_eq!(answer(), Answer::NotAsked);
        assert_eq!([0, 1, 2, 3].map(answer_of), [Answer::NotAsked, Answer::No, Answer::Yes, Answer::Yes]);
    }
}
