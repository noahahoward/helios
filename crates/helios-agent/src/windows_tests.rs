//! An app with several windows, as the model gets to see it.
use super::*;
use crate::screen::{Numbers, largest_to_scroll};
use helios_core::Rect;
use helios_platform::Shown;
use helios_test::{FakeFeed, FakePermissions};

fn seeing(name: &str, script: &[&str]) -> Bench {
    watched(name, script).0
}
fn watched(name: &str, script: &[&str]) -> (Bench, Arc<FakeFeed>) {
    let (feed, permissions) = (FakeFeed::new(), FakePermissions::default());
    permissions.set(|granted| granted.screen = true);
    let (gives, allows) = (feed.clone(), Arc::new(permissions.clone()));
    let eyes = |arbiter: &Arbiter, signal: &StopSignal| Some(crate::Eyes::new(gives, allows, arbiter, signal));
    (Bench::allowed(permissions, name, vec![control(Role::Button, "Bold", 0)], script, Some("/v".into()), eyes), feed)
}
fn code(value: &str) -> Element {
    Element { value: Some(value.into()), ..control(Role::Field, "Verification code", 0) }
}
/// What the model was asked after its first look at the app.
fn first_look(b: &Bench) -> String {
    b.ask("what is there?");
    b.asked()[1].clone()
}

#[test]
fn the_model_is_told_of_every_window_and_of_what_is_in_it() {
    let b = seeing("windows", &[USE, &says("Done.")]);
    b.screen.world().open_beside(2, "Colours", vec![control(Role::Button, "Vermilion", 0)]);
    let asked = first_look(&b);
    assert!(asked.contains("Colours") && asked.contains("Vermilion"), "{asked}");
    assert!(asked.contains("data:image"), "nothing there keeps the picture away");
}

/// A sign-in in a window beside the active one: nothing of it is told, and no picture may show it.
#[test]
fn a_window_with_a_sign_in_is_closed_by_itself_and_keeps_pictures_away() {
    let b = seeing("windows-sign-in", &[USE, &says("Done.")]);
    b.screen.world().open_beside(2, "Bank of Anna", vec![code("482913"), control(Role::Button, "Verify", 1)]);
    let asked = first_look(&b);
    for secret in ["482913", "Bank of Anna", "Verify", "data:image"] {
        assert!(!asked.contains(secret), "{secret}: {asked}");
    }
    assert!(asked.contains("Bold") && asked.contains("closed to you"), "the active window is read as ever: {asked}");
}

/// And when the sign-in is in the active window, the app is as closed as ever: its other windows are not read through it.
#[test]
fn nothing_of_other_windows_is_told_beside_a_sign_in() {
    let b = seeing("windows-sign-in-front", &[]);
    b.screen.world().tree.elements = vec![code("482913")];
    b.screen.world().open_beside(2, "Colours", vec![control(Role::Button, "Vermilion", 0)]);
    let hand = &b.answers.screen.as_ref().unwrap().hand;
    let app = b.screen.world().tree.app.clone();
    let scene = hand.read(&app).unwrap();
    assert!(scene.is_closed && scene.tree.beside.is_empty(), "{}", scene.outline());
}

#[test]
fn a_window_that_the_reader_keeps_closed_or_has_not_read_keeps_pictures_away() {
    for (name, shown) in [("windows-closed", Shown::Closed), ("windows-unread", Shown::Unread)] {
        let b = seeing(name, &[USE, &says("Done.")]);
        b.screen.world().open_beside(2, "", vec![]);
        b.screen.world().beside(2).shown = shown;
        assert!(!first_look(&b).contains("data:image"), "{name}");
    }
    // One that is put away, and one that was not read but lies on another display, are in no picture.
    for (name, shown) in [("windows-away", Shown::PutAway), ("windows-elsewhere", Shown::Unread)] {
        let b = seeing(name, &[USE, &says("Done.")]);
        b.screen.world().open_beside(2, "Colours", vec![]);
        let mut world = b.screen.world();
        let other = world.beside(2);
        (other.shown, other.window.frame) = (shown, Rect::new(1200.0, 0.0, 90.0, 90.0));
        drop(world);
        assert!(first_look(&b).contains("data:image"), "{name}");
    }
}

#[test]
fn a_number_is_not_handed_on_to_the_button_of_the_same_name_in_another_window() {
    let b = seeing("windows-numbers", &[]);
    b.screen.world().tree.elements.clear();
    b.screen.world().open_beside(2, "Rename", vec![control(Role::Button, "OK", 0)]);
    let hand = &b.answers.screen.as_ref().unwrap().hand;
    let app = b.screen.world().tree.app.clone();
    let mut numbers = Numbers::default();
    let first = numbers.of(&hand.read(&app).unwrap());
    b.screen.world().close_beside(2);
    b.screen.world().open_beside(3, "Erase disk", vec![control(Role::Button, "OK", 0)]);
    assert_ne!(numbers.of(&hand.read(&app).unwrap()), first);
}

/// One that has opened or closed since the last look is told with the next one.
#[test]
fn the_next_look_tells_of_windows_that_have_opened_or_closed() {
    let b = seeing("windows-news", &[USE, r#"{"say":"","do":"click","on":"e1","expect":""}"#, &says("Done.")]);
    b.screen.on_press("Bold", |world| world.open_beside(2, "Fonts", vec![]));
    b.ask("make it bold");
    let asked = b.asked()[2].clone();
    assert!(asked.contains("window \\\\\\\"Fonts\\\\\\\" has opened") || asked.contains("has opened"), "{asked}");
}

/// Also when no step of Helios has opened it.
#[test]
fn a_window_that_comes_by_itself_is_told_with_the_next_look() {
    let scroll = r#"{"say":"","do":"wait","seconds":1,"for":"","expect":""}"#;
    let b = seeing("windows-by-itself", &[USE, scroll, &says("Done.")]);
    // The third reading, well after the first look.
    b.screen.before_read(3, |world| world.open_beside(2, "Update ready", vec![]));
    b.ask("wait a moment");
    let asked = b.asked()[2].clone();
    assert!(asked.contains("Since the last look: the window") && asked.contains("has opened"), "{asked}");
}

/// "Scroll down" and "go back" are about the window the user is in, however large a list of another one is.
#[test]
fn what_is_picked_without_a_name_is_in_the_active_window() {
    let b = seeing("windows-picked", &[]);
    let list = |width: f64| {
        let frame = Rect::new(0.0, 100.0, width, 100.0);
        Element { frame, visible: Some(frame), ..control(Role::List, "Items", 0) }
    };
    b.screen.world().tree.elements = vec![list(100.0)];
    b.screen.world().open_beside(2, "Library", vec![list(300.0)]);
    let hand = &b.answers.screen.as_ref().unwrap().hand;
    let app = b.screen.world().tree.app.clone();
    let scene = hand.read(&app).unwrap();
    assert_eq!(largest_to_scroll(&scene).as_deref(), Some("e1"));
}

/// The picture is of the whole display, and a window that was not read is in it wherever it lies there. Then the active window is pictured alone, and
/// not at all if nobody knows where the other one is.
#[test]
fn a_window_that_was_not_read_keeps_the_picture_of_the_screen_away() {
    for (name, frame, is_pictured) in [("windows-far", Rect::new(900.0, 0.0, 90.0, 90.0), true), ("windows-nowhere", Rect::default(), false)] {
        let (b, feed) = watched(name, &[USE, &says("Done.")]);
        b.screen.world().open_beside(2, "Colours", vec![]);
        let mut world = b.screen.world();
        let other = world.beside(2);
        (other.shown, other.window.frame) = (Shown::Unread, frame);
        drop(world);
        assert_eq!(first_look(&b).contains("data:image"), is_pictured, "{name}");
        assert!(!feed.log().iter().any(|line| line.starts_with("screen")), "{name}");
    }
}

#[test]
fn a_code_typed_into_a_window_beside_while_the_picture_is_made_drops_it() {
    let (b, feed) = watched("windows-typed-meanwhile", &[USE, &says("Done.")]);
    b.screen.world().open_beside(2, "Bank of Anna", vec![code(""), control(Role::Button, "Verify", 1)]);
    let screen = b.screen.clone();
    feed.before_look(1, move || screen.world().beside(2).elements[0].value = Some("482913".into()));
    let asked = first_look(&b);
    assert!(feed.log().iter().any(|line| line.starts_with("screen")), "a picture was made");
    for secret in ["482913", "Bank of Anna", "Verify", "data:image"] {
        assert!(!asked.contains(secret), "{secret}: {asked}");
    }
}

/// A sign-in window does not open up by being put away, or by there being no time to read it.
#[test]
fn a_closed_sign_in_window_stays_closed_when_it_is_no_longer_read() {
    for (name, shown) in [("windows-remembered-away", Shown::PutAway), ("windows-remembered-unread", Shown::Unread)] {
        let b = seeing(name, &[]);
        b.screen.world().open_beside(2, "Bank of Anna", vec![code("482913")]);
        let hand = &b.answers.screen.as_ref().unwrap().hand;
        let app = b.screen.world().tree.app.clone();
        assert_eq!(hand.read(&app).unwrap().tree.beside[0].shown, Shown::Closed);
        let mut world = b.screen.world();
        let other = world.beside(2);
        (other.shown, other.default_button) = (shown, Some("Verify".into()));
        other.elements.clear();
        drop(world);
        let scene = hand.read(&app).unwrap();
        let other = &scene.tree.beside[0];
        assert_eq!((other.shown, other.window.title.as_str(), &other.default_button), (Shown::Closed, "", &None), "{name}");
        assert!(!scene.outline().contains("Bank of Anna"), "{}", scene.outline());
    }
}

/// What was read only in part may hold what nobody has seen, so a picture may not show it either.
#[test]
fn a_window_that_was_read_in_part_keeps_pictures_away() {
    let parts: [fn(&mut helios_platform::Beside); 3] = [|one| one.truncated = true, |one| one.skipped = true, |one| one.is_unsure = true];
    for (number, part) in parts.into_iter().enumerate() {
        let b = seeing(&format!("windows-part-{number}"), &[USE, &says("Done.")]);
        b.screen.world().open_beside(2, "Colours", vec![control(Role::Button, "Vermilion", 0)]);
        part(b.screen.world().beside(2));
        b.screen.world().beside(2).window.frame = Rect::new(100.0, 100.0, 90.0, 90.0);
        assert!(!first_look(&b).contains("data:image"), "{number}");
    }
}

/// The reader keeps only so many windows in mind, and one it has let go gets a new mark. Then nobody can tell which of the windows that are not read
/// was the sign-in.
#[test]
fn a_sign_in_whose_window_the_reader_no_longer_knows_closes_what_is_not_read() {
    for (name, shown) in [("windows-forgotten-away", Shown::PutAway), ("windows-forgotten-unread", Shown::Unread)] {
        let b = seeing(name, &[]);
        b.screen.world().open_beside(2, "Bank of Anna", vec![code("482913")]);
        let hand = &b.answers.screen.as_ref().unwrap().hand;
        let app = b.screen.world().tree.app.clone();
        assert_eq!(hand.read(&app).unwrap().tree.beside[0].shown, Shown::Closed);
        let mut world = b.screen.world();
        world.close_beside(2);
        world.forgotten.push(2);
        world.open_beside(3, "Bank of Anna", vec![]);
        world.beside(3).shown = shown;
        drop(world);
        let scene = hand.read(&app).unwrap();
        assert_eq!((scene.tree.beside[0].shown, scene.tree.beside[0].window.title.as_str()), (Shown::Closed, ""), "{name}");
    }
}

/// Read only in part, without the field in the part that was read, it may still be the sign-in.
#[test]
fn a_sign_in_whose_window_was_forgotten_is_not_opened_by_a_reading_in_part() {
    for (name, in_front) in [("windows-forgotten-part-front", true), ("windows-forgotten-part-beside", false)] {
        let b = seeing(name, &[]);
        b.screen.world().open_beside(2, "Bank of Anna", vec![code("482913")]);
        let hand = &b.answers.screen.as_ref().unwrap().hand;
        let app = b.screen.world().tree.app.clone();
        assert_eq!(hand.read(&app).unwrap().tree.beside[0].shown, Shown::Closed);
        let mut world = b.screen.world();
        world.close_beside(2);
        world.forgotten.push(2);
        if in_front {
            world.tree.truncated = true;
        } else {
            world.open_beside(3, "Bank of Anna", vec![control(Role::Button, "Help", 0)]);
            world.beside(3).truncated = true;
        }
        drop(world);
        let scene = hand.read(&app).unwrap();
        let is_closed = if in_front { scene.is_closed } else { scene.tree.beside[0].shown == Shown::Closed };
        assert!(is_closed, "{name}: {}", scene.outline());
    }
}
