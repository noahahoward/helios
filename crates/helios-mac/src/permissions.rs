//! What macOS allows. Since macOS 27.3 the user allows single apps or all of them, and can change that at any time. So every
//! question goes to macOS and no answer is kept.
use crate::{ffi::*, text};
use helios_platform::{Allowed, Announced, AppId, Permission, Permissions, QUIET};
use objc2::{
    Message,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use std::sync::{Arc, OnceLock};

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
            // SAFETY: only looks, shows nothing.
            Permission::Screen if unsafe { CGPreflightScreenCaptureAccess() } => Allowed::All,
            Permission::Microphone => crate::listen::allowed(),
            Permission::Hearing if crate::listen::hears() => Allowed::All,
            Permission::Camera if crate::camera::may_see() => Allowed::All,
            Permission::Control | Permission::Screen | Permission::Hearing | Permission::Camera => Allowed::No,
        }
    }

    fn may_control(&self, app: &AppId) -> bool {
        trusted(Target::One(app), false)
    }

    /// macOS may show nothing at all (see docs/findings/platform-probes.md), so never wait only for its dialog.
    fn ask(&self, what: Permission, app: Option<&AppId>) {
        match (what, app) {
            (Permission::Control, Some(app)) => _ = trusted(Target::One(app), true),
            (Permission::Control, None) => _ = trusted(Target::Any, true),
            // SAFETY: shows macOS's own dialog.
            (Permission::Screen, _) => _ = unsafe { CGRequestScreenCaptureAccess() },
            (Permission::Microphone, _) => crate::listen::ask(),
            (Permission::Hearing, _) => crate::listen::ask_microphone(),
            (Permission::Camera, _) => crate::camera::ask(Box::new(|_| {})),
        }
    }

    fn open_settings(&self, what: Permission) {
        let page = match what {
            Permission::Control => "Privacy_Accessibility",
            Permission::Screen => "Privacy_ScreenCapture",
            // Two switches on two pages: first the one that is missing.
            Permission::Microphone if crate::listen::hears() => "Privacy_SpeechRecognition",
            Permission::Microphone | Permission::Hearing => "Privacy_Microphone",
            Permission::Camera => "Privacy_Camera",
        };
        let address = format!("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?{page}");
        if let Some(url) = NSURL::URLWithString(&text(&address)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
}
