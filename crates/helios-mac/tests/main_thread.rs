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

    two_at_once(main);
    keyboard(main);
    let displays = displays(main);
    assert!(displays.0.iter().filter(|d| d.is_main).count() == 1 && displays.0.iter().all(|d| d.bounds.width > 0.0 && d.scale >= 1.0), "{displays:?}");
    overlay(main, &displays);
    marks(main, &displays);
    desk(main, &displays);
    println!("main thread: ok");
}

/// Two that hold shortcuts side by side each hear only their own, also after one of them is gone. The presses are made inside
/// this program and reach no other.
#[cfg(target_os = "macos")]
fn two_at_once(main: objc2::MainThreadMarker) {
    use helios_core::settings::Keys;
    use helios_mac::MacShortcuts;
    use helios_platform::{Shortcut, Shortcuts};
    use std::sync::{Arc, Mutex};

    let heard = Arc::new(Mutex::new(vec![]));
    let hears = |who: &'static str| {
        let heard = heard.clone();
        Arc::new(move |down| heard.lock().unwrap().push((who, down)))
    };
    let (mut first, mut second) = (MacShortcuts::new(main), MacShortcuts::new(main));
    first.take(Shortcut::Summon, Keys { code: 105, modifiers: 15 }, hears("first")).expect("free");
    second.take(Shortcut::Summon, Keys { code: 107, modifiers: 15 }, hears("second")).expect("free");
    press_every_shortcut();
    let mut both = std::mem::take(&mut *heard.lock().unwrap());
    both.sort();
    assert_eq!(both, [("first", true), ("second", true)]);
    drop(first);
    press_every_shortcut();
    assert_eq!(*heard.lock().unwrap(), [("second", true)]);
}

/// What macOS sends when a shortcut is pressed, for every number one of ours may have got.
#[cfg(target_os = "macos")]
fn press_every_shortcut() {
    use std::{ffi::c_void, ptr};

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetEventDispatcherTarget() -> *const c_void;
        fn CreateEvent(allocator: *const c_void, class: u32, kind: u32, time: f64, attributes: u32, event: *mut *const c_void) -> i32;
        fn SetEventParameter(event: *const c_void, name: u32, kind: u32, size: usize, data: *const c_void) -> i32;
        fn SendEventToEventTarget(event: *const c_void, target: *const c_void) -> i32;
        fn ReleaseEvent(event: *const c_void);
    }
    let four = |letters: &[u8; 4]| u32::from_be_bytes(*letters);
    for number in 1..=50u32 {
        let (name, mut event) = ([four(b"HELI"), number], ptr::null());
        // SAFETY: the event is made, filled with the eight bytes a hot key's name has, sent and released on the main thread.
        unsafe {
            assert_eq!(CreateEvent(ptr::null(), four(b"keyb"), 5, 0.0, 0, &mut event), 0);
            assert_eq!(SetEventParameter(event, four(b"----"), four(b"hkid"), size_of_val(&name), name.as_ptr().cast()), 0);
            SendEventToEventTarget(event, GetEventDispatcherTarget());
            ReleaseEvent(event);
        }
    }
}

/// Every key a model may name exists on this keyboard, each only once.
#[cfg(target_os = "macos")]
fn keyboard(main: objc2::MainThreadMarker) {
    use helios_platform::Input;

    let input = helios_mac::MacInput::new(main);
    let signs = ('a'..='z').chain('0'..='9').map(String::from);
    let named = "comma period minus slash return tab esc space delete forwarddelete up down left right home end pageup pagedown f1 f20 cmd shift opt ctrl";
    let mut codes: Vec<_> = signs.chain(named.split(' ').map(String::from)).map(|key| input.key_code(&key).unwrap_or_else(|| panic!("no key {key}"))).collect();
    let count = codes.len();
    codes.sort();
    codes.dedup();
    assert_eq!((codes.len(), input.key_code("banana")), (count, None));
    let _ = input.user_events(); // only looks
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
    for (state, with_pointer) in states.into_iter().flat_map(|state| [(state, false), (state, true)]) {
        overlay.with_pointer(with_pointer);
        overlay.show(state);
        let (side, pixels) = overlay.picture();
        assert!(pixels.chunks(4).any(|p| p[3] == 255), "{state:?} shows nothing");
        // Under the real pointer nothing may cover what it points at: that lies above and to the left of its tip.
        let alpha = |x: usize, y: usize| pixels[(y * side + x) * 4 + 3];
        let (middle, inside) = (side / 2, 12);
        let is_clear = (middle - inside..middle - 2).all(|y| (middle - inside..middle - 2).all(|x| alpha(x, y) < 130));
        assert!(is_clear, "{state:?}");
        assert!(pixels[3] == 0, "clear around the cursor");
        assert!(
            !seen.contains(&pixels) || matches!(state, Cursor::Moving | Cursor::Clicking | Cursor::Observing | Cursor::Receiving),
            "{state:?} looks like another state"
        );
        let mut file = format!("P7\nWIDTH {side}\nHEIGHT {side}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        file.extend(&pixels);
        fs::write(folder.join(format!("cursor-{state:?}{}.pam", if with_pointer { "-real" } else { "" }).to_lowercase()), file).unwrap();
        seen.push(pixels);
    }
    // The light is strongest at the edge, gone before its strip ends, and nowhere near the middle of the display.
    for state in [Cursor::Thinking, Cursor::Approval, Cursor::Paused] {
        let (width, height) = (1280, 800);
        let light = MacOverlay::light(state, width, height);
        let alpha = |x: usize, y: usize| light[(y * width + x) * 4 + 3];
        for (edge, inner) in [((640, 0), (640, 63)), ((640, 799), (640, 736)), ((0, 400), (63, 400)), ((1279, 400), (1216, 400))] {
            assert!(alpha(edge.0, edge.1) > 150 && alpha(inner.0, inner.1) < 12, "{state:?}: {} {}", alpha(edge.0, edge.1), alpha(inner.0, inner.1));
        }
        assert!((70..730).all(|y| alpha(640, y) == 0), "only strips");
        let mut file = format!("P7\nWIDTH {width}\nHEIGHT {height}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        file.extend(&light);
        fs::write(folder.join(format!("light-{state:?}.pam").to_lowercase()), file).unwrap();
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

/// Nothing appears. The windows of the marks are only as large as what is in them, take nothing, and go when there is nothing.
#[cfg(target_os = "macos")]
fn marks(main: objc2::MainThreadMarker, displays: &helios_platform::Displays) {
    use helios_core::Rect;
    use helios_mac::{MacMarks, marks_width};
    use helios_platform::marks::{Mark, Marks, Shape, Slate, Target};
    use std::sync::Arc;

    assert!(marks_width("Save", 15.0) > 20.0 && marks_width("Save all of it", 15.0) > marks_width("Save", 15.0));
    let (mut marks, mut windows) = (Marks::new(displays.clone(), Arc::new(marks_width)), MacMarks::hidden(main));
    let bounds = displays.0.iter().find(|display| display.is_main).expect("one is").bounds;
    let button = Rect::new(bounds.x + 200.0, bounds.y + 200.0, 90.0, 30.0);
    marks.add(Mark::new(Shape::Step(1), Target::Area(button)).saying("Press Save"), 0.0).expect("something to show");
    marks.tick(1.0, &mut windows);
    let frames = windows.frames();
    assert!(frames.len() == 1 && frames[0].1.overlap(&button).is_some() && frames[0].1.width < bounds.width / 2.0, "{frames:?}");
    assert!(windows.lets_everything_through() && windows.stays_in_place());
    // While a question is open nothing is up, also what was added meanwhile, and afterwards it is all there again.
    windows.hold_back(true);
    assert!(windows.frames().is_empty(), "at once");
    marks.add(Mark::new(Shape::Ring, Target::Area(button)), 1.0).expect("something to show");
    marks.tick(2.0, &mut windows);
    assert!(windows.frames().is_empty());
    windows.hold_back(false);
    assert!(windows.frames().len() == 1 && windows.stays_in_place());
    windows.hold_back(true);
    marks.tick(60.0, &mut windows);
    windows.hold_back(false);
    assert!(windows.frames().is_empty(), "their time ran on");
    marks.add(Mark::new(Shape::Ring, Target::Area(button)), 60.0).expect("something to show");
    marks.tick(61.0, &mut windows);
    marks.tick(90.0, &mut windows);
    assert!(windows.frames().is_empty());
}

#[cfg(target_os = "macos")]
fn desk(main: objc2::MainThreadMarker, displays: &helios_platform::Displays) {
    use helios_mac::MacDesk;
    use helios_platform::{Desk, DeskNews};
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_core_graphics::{CGEvent, CGEventField};
    use objc2_foundation::{NSPoint, NSString};
    use std::{cell::RefCell, rc::Rc};

    let desk = MacDesk::new(main);
    for display in &displays.0 {
        let area = desk.work_area(display.id).expect("every display has one");
        assert_eq!(area.overlap(&display.bounds), Some(area), "measured from the top left, like everything else");
        assert!(area.height < display.bounds.height || !display.is_main, "without the menu bar");
    }
    assert!(displays.containing(desk.mouse()).is_some(), "the mouse is on one of them: {:?}", desk.mouse());
    let _ = desk.opens_at_login();
    let (id, name) = desk.describe_app(std::path::Path::new("/System/Applications/Calculator.app")).expect("every Mac has it");
    assert_eq!((id.0.as_str(), name.as_str()), ("com.apple.calculator", "Calculator"));

    // Helios must never be able to press its own buttons. Nothing is posted: the events go only through Helios' own hands.
    let heard = Rc::new(RefCell::new(vec![]));
    let list = heard.clone();
    desk.listen(Rc::new(move |news| {
        list.borrow_mut().push(news);
        true
    }));
    let app = NSApplication::sharedApplication(main);
    let send = |tag: i64| {
        let key = NSString::from_str("a");
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags::Control,
            0.0,
            0,
            None,
            &key,
            &key,
            false,
            0,
        );
        let made = event.expect("an event").CGEvent().expect("with its inside");
        CGEvent::set_integer_value_field(Some(&made), CGEventField::EventSourceUserData, tag);
        app.postEvent_atStart(&NSEvent::eventWithCGEvent(&made).expect("and back"), true);
        let next =
            app.nextEventMatchingMask_untilDate_inMode_dequeue(objc2_app_kit::NSEventMask::KeyDown, None, &NSString::from_str("kCFRunLoopDefaultMode"), true);
        if let Some(event) = next {
            app.sendEvent(&event);
        }
    };
    send(helios_core::tunables::EVENT_TAG);
    assert_eq!(*heard.borrow(), [], "its own");
    send(0);
    assert_eq!(*heard.borrow(), [DeskNews::Key(helios_core::settings::Keys { code: 0, modifiers: 8 })], "the user's");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
