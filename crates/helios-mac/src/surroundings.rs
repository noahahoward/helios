//! What the safety rules ask the system before every action.
use crate::{capture, ffi::*};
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

impl Surroundings for MacSurroundings {
    fn clipboard(&self) -> Option<String> {
        // SAFETY: a constant of AppKit.
        autoreleasepool(|_| NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|text| text.to_string()))
    }

    fn is_secret_typed(&self) -> bool {
        // SAFETY: only asks.
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    fn owner_at(&self, point: Point) -> Option<u32> {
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

    fn display_at(&self, point: Point) -> Option<Rect> {
        let (mut display, mut count) = (0, 0);
        // SAFETY: there is room for the one display that is asked for. The second call only reads.
        let bounds = unsafe {
            let status = CGGetDisplaysWithPoint(CGPoint { x: point.x, y: point.y }, 1, &raw mut display, &raw mut count);
            (status == 0 && count == 1).then(|| CGDisplayBounds(display))?
        };
        Some(Rect::new(bounds.x, bounds.y, bounds.width, bounds.height))
    }

    /// A question of macOS is a window of one of the apps that ask for the system, in the public list of windows.
    fn system_asks(&self) -> bool {
        let Some(windows) = capture::to_be_seen() else { return true };
        autoreleasepool(|_| {
            windows.iter().filter(|(_, frame)| frame.width > ASKS_FROM.0 && frame.height > ASKS_FROM.1).any(|(pid, _)| {
                let app = NSRunningApplication::runningApplicationWithProcessIdentifier(*pid);
                let id = app.and_then(|app| app.bundleIdentifier()).map(|id| id.to_string());
                id.is_some_and(|id| Group::of(&id) == Some(Group::SystemPrompt))
            })
        })
    }

    fn is_english(&self) -> bool {
        autoreleasepool(|_| NSLocale::preferredLanguages().firstObject().is_some_and(|language| language.to_string().starts_with("en")))
    }
}

/// The languages the user has set for this Mac, the first one first, like "en-US".
pub fn languages() -> Vec<String> {
    autoreleasepool(|_| NSLocale::preferredLanguages().iter().map(|language| language.to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// To be run by hand, with and without a question of macOS on the screen:
    /// `cargo test --offline -p helios-mac --lib says_whether_the_system_asks -- --ignored --nocapture`
    #[test]
    #[ignore = "says what is on the real screen"]
    fn says_whether_the_system_asks() {
        println!("system_asks: {}", MacSurroundings.system_asks());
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
