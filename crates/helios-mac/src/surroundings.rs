//! What the safety rules ask the system before every action.
use crate::{caller, capture, ffi::*};
use helios_actions::Group;
use helios_core::{Point, Rect};
use helios_platform::Surroundings;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSRunningApplication};
use objc2_foundation::NSLocale;

#[derive(Clone, Copy, Default)]
pub struct MacSurroundings;

/// A window smaller than this asks nothing: such an app may have small things of its own on the screen.
const ASKS_FROM: (f64, f64) = (100.0, 80.0);

/// A window on the screen that is large enough to ask something, and whose it is as far as macOS says.
struct Large {
    /// For the test that is run by hand.
    #[cfg_attr(not(test), expect(dead_code))]
    pid: i32,
    bundle: Option<String>,
    path: Option<String>,
    level: i32,
}

/// Without those of this program, which are never a question of macOS. None if macOS does not say which windows there are.
fn large_windows() -> Option<Vec<Large>> {
    let windows = capture::to_be_seen()?;
    autoreleasepool(|_| {
        let own = i32::try_from(std::process::id()).ok();
        let large = windows.iter().filter(|(pid, frame, _)| Some(*pid) != own && frame.width > ASKS_FROM.0 && frame.height > ASKS_FROM.1);
        let one = |&(pid, _, level): &(i32, Rect, i32)| {
            let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid);
            let bundle = app.and_then(|app| app.bundleIdentifier()).map(|id| id.to_string());
            let path = if bundle.is_none() { caller::path_of(pid).map(|path| path.to_string_lossy().into_owned()) } else { None };
            Large { pid, bundle, path, level }
        };
        Some(large.map(one).collect())
    })
}

/// The programs in which macOS asks, by the names of their files.
const ASKERS: [&str; 6] =
    ["SecurityAgent", "UserNotificationCenter", "CoreServicesUIAgent", "universalAccessAuthWarn", "coreautha", "LocalAuthentication.UIAgent"];
/// The window server has windows of its own on every desktop.
const WINDOW_SERVER: (&str, &str) = ("/System/Library/PrivateFrameworks/SkyLight.framework/", "/WindowServer");

/// Whether a window that is large enough and not see-through belongs to a question of macOS. `bundle` and `path` say whose
/// it is, as far as that is known. What nobody knows counts if it lies over the usual windows.
fn asks(bundle: Option<&str>, path: Option<&str>, level: i32) -> bool {
    if let Some(id) = bundle {
        return Group::of(id) == Some(Group::SystemPrompt);
    }
    match path {
        Some(path) if path.starts_with(WINDOW_SERVER.0) && path.ends_with(WINDOW_SERVER.1) => false,
        Some(path) if path.rsplit('/').next().is_some_and(|name| ASKERS.contains(&name)) => true,
        _ => level > 0,
    }
}

impl Surroundings for MacSurroundings {
    fn clipboard(&self) -> Option<String> {
        // SAFETY: a constant of AppKit.
        autoreleasepool(|_| NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|text| text.to_string()))
    }

    fn is_secret_typed(&self) -> bool {
        // SAFETY: only asks.
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    /// By where the program lies: nobody can put anything there, and a name could be borrowed.
    fn draws_file_pickers(&self, pid: u32) -> bool {
        const LIES_IN: &str = "/System/Library/Frameworks/AppKit.framework/";
        const IS: &str = "com.apple.appkit.xpc.openAndSavePanelService";
        let path = i32::try_from(pid).ok().and_then(crate::caller::path_of);
        path.is_some_and(|path| path.starts_with(LIES_IN) && path.file_name().is_some_and(|name| name == IS))
    }

    fn owner_at(&self, point: Point) -> Option<u32> {
        // If a window of Helios lies there, Helios asks itself.
        let is_own = |(pid, frame, _): &(i32, Rect, i32)| crate::home::is_own(*pid) && frame.contains(point);
        if crate::capture::to_be_seen().is_none_or(|windows| windows.iter().any(is_own)) {
            crate::home::on_main(move || owner_at(point))?
        } else {
            owner_at(point)
        }
    }

    fn display_at(&self, point: Point) -> Option<Rect> {
        let (mut display, mut count) = (0, 0);
        // SAFETY: there is room for the one display that is asked for. The second call only reads.
        let bounds = unsafe {
            let status = CGGetDisplaysWithPoint(CGPoint { x: point.x, y: point.y }, 1, &raw mut display, &raw mut count);
            (status == 0 && count == 1).then(|| CGDisplayBounds(display))?
        };
        Some(Rect::new(bounds.x, bounds.y, bounds.width, bounds.height))
    }

    /// A question of macOS is a window of one of the programs that ask for the system, in the public list of windows.
    fn system_asks(&self) -> bool {
        large_windows().is_none_or(|windows| windows.iter().any(|one| asks(one.bundle.as_deref(), one.path.as_deref(), one.level)))
    }

    fn is_english(&self) -> bool {
        autoreleasepool(|_| NSLocale::preferredLanguages().firstObject().is_some_and(|language| language.to_string().starts_with("en")))
    }
}

/// The languages the user has set for this Mac, the first one first, like "en-US".
pub fn languages() -> Vec<String> {
    autoreleasepool(|_| NSLocale::preferredLanguages().iter().map(|language| language.to_string()).collect())
}

/// The process to which belongs what lies in front at this place.
fn owner_at(point: Point) -> Option<u32> {
    let (mut element, mut pid) = (std::ptr::null(), 0);
    // SAFETY: asks the whole screen, so it finds what really lies in front. Both elements are let go once.
    unsafe {
        let screen = AXUIElementCreateSystemWide();
        if screen.is_null() {
            return None;
        }
        let hit = AXUIElementCopyElementAtPosition(screen, point.x as f32, point.y as f32, &raw mut element);
        let known = hit == kAXErrorSuccess && !element.is_null() && AXUIElementGetPid(element, &raw mut pid) == kAXErrorSuccess;
        if !element.is_null() {
            CFRelease(element);
        }
        CFRelease(screen);
        if !known {
            return None;
        }
    }
    u32::try_from(pid).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_windows_ask_something() {
        const SERVER: &str = "/System/Library/PrivateFrameworks/SkyLight.framework/Versions/A/Resources/WindowServer";
        let table: [(Option<&str>, Option<&str>, i32, bool); 14] = [
            (Some("com.apple.UserNotificationCenter"), None, 8, true),
            (Some("com.apple.securityagent"), None, 0, true),
            (Some("com.apple.TextEdit"), Some("/System/Applications/TextEdit.app/Contents/MacOS/TextEdit"), 8, false),
            // Nobody knows the app, but the program says it.
            (None, Some("/System/Library/Frameworks/Security.framework/Versions/A/MachServices/SecurityAgent.bundle/Contents/MacOS/SecurityAgent"), 0, true),
            (None, Some("/System/Library/CoreServices/UserNotificationCenter.app/Contents/MacOS/UserNotificationCenter"), 0, true),
            (None, Some("/System/Library/CoreServices/CoreServicesUIAgent.app/Contents/MacOS/CoreServicesUIAgent"), 0, true),
            (None, Some("/System/Library/PrivateFrameworks/x/universalAccessAuthWarn.app/Contents/MacOS/universalAccessAuthWarn"), 0, true),
            (None, Some("/System/Library/Frameworks/LocalAuthentication.framework/Support/coreautha.bundle/Contents/MacOS/coreautha"), 0, true),
            // An ordinary desktop: the window server lies far below everything, and now and then above it.
            (None, Some(SERVER), -2_147_483_626, false),
            (None, Some(SERVER), 2_147_483_630, false),
            // Anything else that nobody knows counts only if it lies over the usual windows.
            (None, Some("/usr/local/bin/tool"), 8, true),
            (None, None, 3, true),
            (None, None, 0, false),
            (None, Some("/tmp/WindowServer"), -1, false),
        ];
        for (bundle, path, level, is_asking) in table {
            assert_eq!(asks(bundle, path, level), is_asking, "{bundle:?} {path:?} {level}");
        }
        assert!(asks(None, Some("/tmp/WindowServer"), 1), "only the real one is harmless");
    }

    /// To be run by hand, with and without a question of macOS on the screen:
    /// `cargo test --offline -p helios-mac --lib says_whether_the_system_asks -- --ignored --nocapture`
    #[test]
    #[ignore = "says what is on the real screen"]
    fn says_whether_the_system_asks() {
        println!("system_asks: {}", MacSurroundings.system_asks());
        for one in large_windows().expect("macOS says which windows there are") {
            let whose = one.bundle.as_deref().or(one.path.as_deref()).unwrap_or("unknown");
            let is_asking = asks(one.bundle.as_deref(), one.path.as_deref(), one.level);
            println!("  window of {} at level {}: {whose}{}", one.pid, one.level, if is_asking { "  <- asks" } else { "" });
        }
    }

    /// Only looks. What is in the clipboard belongs to the user, so nobody prints it.
    #[test]
    fn answers_every_question() {
        let system = MacSurroundings;
        let _ = (system.clipboard().map(|text| text.len()), system.is_secret_typed());
        let said = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLanguages"]).output().unwrap();
        let first = String::from_utf8_lossy(&said.stdout).lines().nth(1).unwrap_or_default().trim().trim_matches(['"', ',']).to_string();
        assert_eq!(system.is_english(), first.starts_with("en"), "{first}");
        assert_eq!(system.owner_at(Point { x: -50_000.0, y: -50_000.0 }), None, "nothing lies there");
    }
}
