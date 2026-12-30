//! What macOS allows only on the main thread. A test of its own, because Rust runs the usual ones on other threads.
#[cfg(target_os = "macos")]
fn main() {
    use helios_core::{ErrorCode, settings::Keys};
    use helios_mac::{MacShortcuts, displays};
    use helios_platform::{Shortcut, Shortcuts};
    use std::sync::Arc;

    let main = objc2::MainThreadMarker::new().expect("the main thread");
    let quiet = || Arc::new(|_| {});
    let mut shortcuts = MacShortcuts::new(main);
    for (code, modifiers, label) in [(49, 12, "⌃⌥Space"), (53, 0, "Escape"), (96, 15, "⌃⌥⇧⌘F5")] {
        assert_eq!(shortcuts.label(Keys { code, modifiers }), label);
    }
    assert_eq!(shortcuts.label(Keys { code: 35, modifiers: 8 }).chars().count(), 2, "a control key with a letter");

    // Nobody uses this one. It is taken for a moment only.
    let rare = Keys { code: 105, modifiers: 15 };
    shortcuts.take(Shortcut::Pause, rare, quiet()).expect("free");
    let clash = shortcuts.take(Shortcut::Summon, rare, quiet()).unwrap_err();
    assert_eq!(clash.code, ErrorCode::ShortcutTaken, "macOS gives a key only once");
    shortcuts.give(Shortcut::Pause);
    shortcuts.take(Shortcut::Summon, rare, quiet()).expect("free again");
    drop(shortcuts);
    MacShortcuts::new(main).take(Shortcut::Stop, rare, quiet()).expect("given back at the end");

    let displays = displays(main);
    assert!(displays.0.iter().filter(|d| d.is_main).count() == 1 && displays.0.iter().all(|d| d.bounds.width > 0.0 && d.scale >= 1.0), "{displays:?}");
    println!("main thread: ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
