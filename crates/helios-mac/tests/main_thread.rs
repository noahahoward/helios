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
    for (code, modifiers, label) in [(49, 8, "⌃ Space"), (49, 12, "⌃⌥ Space"), (53, 0, "Escape"), (96, 15, "⌃⌥⇧⌘ F5")] {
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
    overlay(main, &displays);
    println!("main thread: ok");
}

/// Nothing appears. Every state is drawn into target/pictures for a person to look at.
#[cfg(target_os = "macos")]
fn overlay(main: objc2::MainThreadMarker, displays: &helios_platform::Displays) {
    use helios_core::{Point, Rect};
    use helios_mac::MacOverlay;
    use helios_platform::{Cursor, Overlay};
    use std::{fs, path::Path};

    let states = [
        Cursor::Thinking,
        Cursor::Observing,
        Cursor::Moving,
        Cursor::Clicking,
        Cursor::Typing,
        Cursor::Waiting,
        Cursor::Delegating,
        Cursor::Receiving,
        Cursor::Approval,
        Cursor::Paused,
        Cursor::Done,
        Cursor::Failed,
    ];
    let mut overlay = MacOverlay::hidden(main);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures");
    fs::create_dir_all(&folder).unwrap();
    let mut seen = vec![];
    for state in states {
        overlay.show(state);
        let (side, pixels) = overlay.picture();
        assert!(pixels.chunks(4).any(|p| p[3] == 255), "{state:?} shows nothing");
        assert!(pixels[3] == 0, "clear around the cursor");
        assert!(
            !seen.contains(&pixels) || matches!(state, Cursor::Moving | Cursor::Clicking | Cursor::Observing | Cursor::Receiving),
            "{state:?} looks like another state"
        );
        let mut file = format!("P7\nWIDTH {side}\nHEIGHT {side}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        file.extend(&pixels);
        fs::write(folder.join(format!("cursor-{state:?}.pam").to_lowercase()), file).unwrap();
        seen.push(pixels);
    }
    overlay.show(Cursor::Hidden);
    assert!(overlay.picture().1.iter().all(|byte| *byte == 0), "hidden is hidden");

    // The windows stand where they should, measured from the top left of the main display.
    overlay.place(Point::new(300.0, 200.0));
    let button = Rect::new(100.0, 50.0, 80.0, 30.0);
    overlay.ring(Some(button));
    let display = &displays.0[0];
    overlay.edges(Some(display.id));
    let frames = overlay.frames();
    assert_eq!(frames.cursor.center(), Point::new(300.0, 200.0), "the tip is in the middle");
    assert_eq!(frames.ring, Rect::new(96.0, 46.0, 88.0, 38.0));
    assert_eq!(frames.edges, helios_platform::edge_strips(&display.bounds));
    assert!(overlay.lets_everything_through());
}

#[cfg(not(target_os = "macos"))]
fn main() {}
