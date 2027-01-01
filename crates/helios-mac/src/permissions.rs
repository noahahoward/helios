//! What macOS allows. Since macOS 27.3 the user allows single apps or all of them, and can change that at any time. So every
//! question goes to macOS and no answer is kept.
use crate::{MacDiary, ffi::*, text};
use helios_platform::{
    Allowed, Announced, Answer, AppId, Permission, Permissions, QUIET,
    diary::{Access, Diary, Kind},
    folders::{Folders, Notes},
};
use objc2::{
    Message,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL, NSUserDefaults};
use std::{
    process::{Command, Stdio},
    sync::{Arc, OnceLock},
};

/// The only one whose answers are ever forgotten. Without it `tccutil` would forget those of every app.
const OWN_ID: &str = "io.github.noahahoward.helios";

/// In the settings macOS keeps for Helios, which `uninstall.sh` deletes.
struct Noted;
impl Noted {
    fn key(what: Permission) -> Retained<NSString> {
        text(&format!("folder.{}", what.folder().unwrap_or_default()))
    }
}
impl Notes for Noted {
    fn get(&self, what: Permission) -> Option<bool> {
        autoreleasepool(|_| {
            let (kept, key) = (NSUserDefaults::standardUserDefaults(), Self::key(what));
            kept.objectForKey(&key).is_some().then(|| kept.boolForKey(&key))
        })
    }
    fn set(&self, what: Permission, allowed: Option<bool>) {
        autoreleasepool(|_| {
            let (kept, key) = (NSUserDefaults::standardUserDefaults(), Self::key(what));
            match allowed {
                Some(allowed) => kept.setBool_forKey(allowed, &key),
                None => kept.removeObjectForKey(&key),
            }
        })
    }
}

fn folders() -> &'static Folders {
    static ONE: OnceLock<Folders> = OnceLock::new();
    // Without a home folder every look fails, and nothing is noted.
    let home = || std::env::home_dir().unwrap_or_default();
    ONE.get_or_init(|| Folders::new(home(), Arc::new(Noted), |folder| std::fs::read_dir(folder)?.next().transpose().map(drop)))
}

/// What `tccutil` calls it. None for what it does not know.
fn service(what: Permission) -> Option<&'static str> {
    Some(match what {
        Permission::Control => "Accessibility",
        Permission::Screen => "ScreenCapture",
        Permission::Microphone | Permission::Hearing => "Microphone",
        Permission::Speech => "SpeechRecognition",
        Permission::Camera => "Camera",
        Permission::Calendars => "Calendar",
        Permission::Reminders => "Reminders",
        Permission::Desktop => "SystemPolicyDesktopFolder",
        Permission::Documents => "SystemPolicyDocumentsFolder",
        Permission::Downloads => "SystemPolicyDownloadsFolder",
        Permission::Notifications => return None,
    })
}

/// Always one service and always Helios alone.
fn forgetting(what: Permission) -> Option<[&'static str; 3]> {
    Some(["reset", service(what)?, OWN_ID])
}

/// The page of the System Settings where it can be given.
fn page(what: Permission, hears: bool) -> String {
    let page = match what {
        Permission::Notifications => return "x-apple.systempreferences:com.apple.Notifications-Settings.extension".into(),
        Permission::Control => "Privacy_Accessibility",
        Permission::Screen => "Privacy_ScreenCapture",
        // Two switches on two pages: first the one that is missing.
        Permission::Microphone if hears => "Privacy_SpeechRecognition",
        Permission::Microphone | Permission::Hearing => "Privacy_Microphone",
        Permission::Speech => "Privacy_SpeechRecognition",
        Permission::Camera => "Privacy_Camera",
        Permission::Calendars => "Privacy_Calendars",
        Permission::Reminders => "Privacy_Reminders",
        Permission::Desktop | Permission::Documents | Permission::Downloads => "Privacy_FilesAndFolders",
    };
    format!("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?{page}")
}

fn of_diary(access: Access) -> Answer {
    match access {
        Access::Allowed => Answer::Yes,
        Access::NotAsked => Answer::NotAsked,
        Access::Denied => Answer::No,
    }
}

/// The permissions of this Mac: one for everybody, and whoever makes macOS ask through it has said so first. There is no
/// other way to them from outside.
pub fn permissions() -> Arc<dyn Permissions> {
    static ONE: OnceLock<Arc<Announced>> = OnceLock::new();
    ONE.get_or_init(|| Arc::new(Announced::new(Arc::new(MacPermissions), QUIET))).clone()
}

#[derive(Clone, Copy, Default)]
struct MacPermissions;

/// None asks about any app at all.
enum Target<'a> {
    Any,
    All,
    One(&'a AppId),
}

fn trusted(target: Target, prompt: bool) -> bool {
    autoreleasepool(|_| {
        // SAFETY: the keys are strings that live as long as the program, and the values have the kinds the header names.
        unsafe {
            let key = |key: Ref| &*key.cast::<NSString>();
            let mut entries: Vec<(&NSString, Retained<AnyObject>)> = vec![(key(kAXTrustedCheckOptionPrompt), NSNumber::new_bool(prompt).into())];
            match target {
                Target::Any => {}
                Target::All => entries.push((key(kAXTrustedCheckOptionTargetBundleIdentifier), key(kAXTrustedCheckTargetAllApplications).retain().into())),
                Target::One(app) => entries.push((key(kAXTrustedCheckOptionTargetBundleIdentifier), text(&app.0).into())),
            }
            let (keys, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
            let options = NSDictionary::from_retained_objects(&keys, &values);
            AXIsProcessTrustedWithOptions(Retained::as_ptr(&options).cast())
        }
    })
}

impl Permissions for MacPermissions {
    fn state(&self, what: Permission) -> Allowed {
        match what {
            Permission::Control if trusted(Target::All, false) => Allowed::All,
            Permission::Control if trusted(Target::Any, false) => Allowed::Some,
            Permission::Control => Allowed::No,
            // SAFETY: only looks, shows nothing.
            Permission::Screen if unsafe { CGPreflightScreenCaptureAccess() } => Allowed::All,
            Permission::Screen => Allowed::No,
            Permission::Microphone => crate::listen::allowed(),
            what if self.answer(what) == Some(Answer::Yes) => Allowed::All,
            _ => Allowed::No,
        }
    }

    fn may_control(&self, app: &AppId) -> bool {
        trusted(Target::One(app), false)
    }

    fn answer(&self, what: Permission) -> Option<Answer> {
        Some(match what {
            // macOS says only "yes" or "not yet" for these two.
            Permission::Control | Permission::Screen => return None,
            // Two questions. Each is asked for by its own name below.
            Permission::Microphone => return None,
            Permission::Hearing => crate::listen::heard(),
            Permission::Speech => crate::listen::recognised(),
            Permission::Camera => crate::camera::answer(),
            Permission::Notifications => crate::notices::answer(),
            Permission::Calendars => of_diary(MacDiary.access(Kind::Event)),
            Permission::Reminders => of_diary(MacDiary.access(Kind::Reminder)),
            Permission::Desktop | Permission::Documents | Permission::Downloads => folders().answer(what),
        })
    }

    /// macOS may show nothing at all (see docs/findings/platform-probes.md), so never wait only for its dialog. Every one of
    /// these only asks: no microphone and no camera is opened by it.
    fn ask(&self, what: Permission, app: Option<&AppId>) {
        match (what, app) {
            (Permission::Control, Some(app)) => _ = trusted(Target::One(app), true),
            (Permission::Control, None) => _ = trusted(Target::Any, true),
            // SAFETY: shows macOS's own dialog.
            (Permission::Screen, _) => _ = unsafe { CGRequestScreenCaptureAccess() },
            (Permission::Microphone, _) => crate::listen::ask(),
            (Permission::Hearing, _) => crate::listen::ask_microphone(),
            (Permission::Speech, _) => crate::listen::ask_recognition(),
            (Permission::Camera, _) => crate::camera::ask(Box::new(|_| {})),
            (Permission::Notifications, _) => crate::notices::ask(),
            // macOS has the answer. The block need do nothing.
            (Permission::Calendars, _) => MacDiary.ask(Kind::Event, Box::new(|_| {})),
            (Permission::Reminders, _) => MacDiary.ask(Kind::Reminder, Box::new(|_| {})),
            (Permission::Desktop | Permission::Documents | Permission::Downloads, _) => folders().look_into(what),
        }
    }

    fn look_into(&self, what: Permission) {
        folders().look_into(what);
    }

    fn is_looking(&self, what: Permission) -> bool {
        folders().is_looking(what)
    }

    fn reset(&self, what: Permission) -> bool {
        let Some(arguments) = forgetting(what) else { return false };
        let ran = Command::new("/usr/bin/tccutil").args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        folders().forget(what);
        ran.is_ok_and(|status| status.success())
    }

    fn open_settings(&self, what: Permission) {
        if let Some(url) = NSURL::URLWithString(&text(&page(what, crate::listen::hears()))) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
}

/// Only what runs nothing and asks nothing.
#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Permission; 12] = [
        Permission::Control,
        Permission::Screen,
        Permission::Microphone,
        Permission::Hearing,
        Permission::Speech,
        Permission::Camera,
        Permission::Notifications,
        Permission::Calendars,
        Permission::Reminders,
        Permission::Desktop,
        Permission::Documents,
        Permission::Downloads,
    ];

    #[test]
    fn a_reset_names_helios_alone() {
        for what in ALL {
            match forgetting(what) {
                Some([command, service, id]) => {
                    assert_eq!((command, id), ("reset", "io.github.noahahoward.helios"));
                    assert!(!service.is_empty() && service != "All", "{what:?}");
                }
                None => assert_eq!(what, Permission::Notifications, "tccutil does not know these"),
            }
        }
        assert_eq!(forgetting(Permission::Documents).unwrap()[1], "SystemPolicyDocumentsFolder");
        let bundle = include_str!("../../../uninstall.sh");
        assert!(bundle.contains(&format!("id={OWN_ID}")), "the same id as the app's");
    }

    #[test]
    fn every_permission_has_its_page_in_the_settings() {
        for what in ALL {
            assert!(page(what, false).starts_with("x-apple.systempreferences:com.apple."), "{what:?}");
        }
        assert!(page(Permission::Documents, false).ends_with("?Privacy_FilesAndFolders"));
        assert!(page(Permission::Microphone, true).ends_with("?Privacy_SpeechRecognition"));
    }

    /// To know is not to ask: no folder is looked into and nothing comes up.
    #[test]
    fn an_answer_is_known_without_asking() {
        assert_eq!([Access::Allowed, Access::NotAsked, Access::Denied].map(of_diary), [Answer::Yes, Answer::NotAsked, Answer::No]);
        assert_eq!(MacPermissions.answer(Permission::Control), None);
        assert_eq!(MacPermissions.answer(Permission::Screen), None);
        assert!(!MacPermissions.is_looking(Permission::Documents));
    }
}
