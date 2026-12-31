//! A model that sees works in an app: with every turn it gets the picture of now, and nothing of it stays or goes anywhere else.
use super::*;
use crate::Eyes;
use helios_test::{FakeFeed, FakePermissions};

/// What the pretended feed gives as a JPEG, as it goes to the engine.
const PICTURE: &str = "data:image/jpeg;base64,/9j/ZmFrZQ==";

struct Sees {
    b: Bench,
    feed: Arc<FakeFeed>,
    permissions: FakePermissions,
}
fn seeing(name: &str, elements: Vec<Element>, script: &[&str], has_vision: bool) -> Sees {
    let (feed, permissions) = (FakeFeed::new(), FakePermissions::default());
    permissions.set(|granted| granted.screen = true);
    let (gives, allows) = (feed.clone(), Arc::new(permissions.clone()));
    let b = Bench::with(name, elements, script, has_vision.then(|| "/v".into()), |arbiter, signal| Some(Eyes::new(gives, allows, arbiter, signal)));
    Sees { b, feed, permissions }
}
/// On the button in place 0, in the picture of the pretended display of 1000 × 800 points.
const POINT: &str = r#"{"say":"","do":"click_at","x":70,"y":38,"expect":""}"#;
fn system(asked: &str) -> &str {
    asked.split("\"role\":\"").nth(1).unwrap()
}

#[test]
fn gets_the_newest_picture_with_every_turn_and_clicks_in_it() {
    let s = seeing(
        "sees",
        vec![control(Role::Slider, "Bold", 0), control(Role::Checkbox, "Wrap", 1)],
        &[USE, POINT, POINT, &says("Done."), &says("Gladly.")],
        true,
    );
    let phases = s.b.ask("make it bold");
    assert!(matches!(phases.last(), Some(Phase::Done(_) | Phase::Unconfirmed(_))), "{phases:?}");
    assert!(!s.feed.is_on() && s.feed.log() == ["screen 0 0 1000 800", "stop"], "one feed, and it ends with the task");
    let asked = s.b.asked();
    assert!(!asked[0].contains("data:image"), "nothing is captured before the model wants to work in an app");
    assert!(asked[1..].iter().all(|asked| asked.matches(PICTURE).count() == 1), "only the newest one");
    assert!(
        asked[1].contains("The picture shows the whole screen as it is now")
            && asked[1].contains(r#"\\\"click_at\\\""#)
            && !asked[1].contains(r#"\\\"drag_at\\\""#)
    );
    let (before, after) = asked[1].split_once(PICTURE).unwrap();
    assert!(before.contains("begins: screen of TextEdit]") && after.contains("ends]"), "between the marks of what is only information");
    assert!(asked.iter().all(|one| system(one) == system(&asked[0])), "the engine reads the rules only once");
    // The next question knows what was done and what stood there, but has no picture.
    s.b.ask("thanks");
    let asked = s.b.asked().pop().unwrap();
    assert!(asked.contains("You clicked a place in the picture") && !asked.contains("data:image"), "{asked}");
}

/// Everything a model without eyes is asked stays as it was, also if the user has allowed pictures.
#[test]
fn a_model_that_does_not_see_works_as_before() {
    let script = [USE, CLICK, &says("It is bold.")];
    let (blind, before) = (seeing("blind", bold(), &script, false), Bench::new("before", bold(), &script));
    for b in [&blind.b, &before] {
        ticks(b);
        assert_eq!(b.last("make it bold"), done("It is bold."));
    }
    // The marks are other ones every time.
    let plain = |asked: Vec<String>| {
        let unmarked =
            |asked: String| asked.split('[').map(|part| part.split_once(' ').map_or(part.to_string(), |(_, rest)| rest.into())).collect::<Vec<_>>().join("[");
        asked.into_iter().map(unmarked).collect::<Vec<_>>()
    };
    let asked = blind.b.asked();
    assert!(asked.iter().all(|asked| !asked.contains("data:image") && !asked.contains("click_at") && !asked.to_lowercase().contains("picture of")));
    assert!(asked[0].contains("as text and not as a picture"));
    assert_eq!(plain(asked), plain(before.asked()));
    assert_eq!((blind.feed.log().len(), blind.permissions.log().len()), (0, 0), "nothing is captured and nobody is asked");
}

#[test]
fn says_that_it_cannot_see_without_the_permission() {
    let s = seeing("no-permission", bold(), &[USE, POINT, CLICK, &says("It is bold.")], true);
    ticks(&s.b);
    s.permissions.set(|granted| granted.screen = false);
    assert_eq!(s.b.last("make it bold"), done("It is bold."), "it goes on with the list");
    let asked = s.b.asked();
    assert!(asked[1].contains("the user has not allowed Helios to see windows") && !asked[1].contains("data:image"));
    let form = |asked: &str| asked.split("tool ::= ").nth(1).unwrap().split("short ::=").next().unwrap().to_string();
    assert!(!form(&asked[1]).contains("click_at"), "without a picture nobody points");
    assert_eq!((s.permissions.log(), s.feed.log().len()), (vec!["ask Screen".to_string()], 0));
}

/// Nobody here can say which words the model has read in the picture. So none of them may leave, as with an attached picture.
#[test]
fn words_from_the_picture_stay_here() {
    let search = |words: &str| format!(r#"{{"say":"","do":"search","query":"{words}"}}"#);
    let (evil, good) = (search("Kowalski"), search("weather Lisbon"));
    let s = seeing("private", bold(), &[USE, &evil, &good, &says("Sunny.")], true);
    s.b.ask("how is the weather in Lisbon?");
    assert_eq!(s.b.did(), ["search weather Lisbon"], "only words the user has said");
}

#[test]
fn a_stop_ends_the_pictures() {
    let s = seeing("stops", bold(), &[USE, CLICK, &says("It is bold.")], true);
    let (signal, arbiter) = (s.b.signal.clone(), s.b.arbiter.clone());
    s.feed.before_it_begins(move || {
        arbiter.hold(Hold::Stopped);
        signal.trip(StopReason::Hotkey);
    });
    assert_eq!(s.b.last("make it bold"), Phase::Stopped);
    assert!(!s.feed.is_on());
}

/// "Play" has become "Pause". Pointing at it once more would start the film again, whichever way the first press went.
#[test]
fn does_not_undo_what_it_has_just_pressed() {
    let s = seeing("undoes", vec![control(Role::Button, "Pause", 0)], &[USE, CLICK, POINT, &says("It is paused.")], true);
    s.b.screen.on_press("Pause", |world| world.find("Pause").unwrap().label = "Play".into());
    assert_eq!(s.b.last("pause the film"), done("It is paused."));
    assert_eq!(s.b.screen.log(), ["press pause"]);
    assert!(s.b.asked()[3].contains("Pressing it once more would undo it"));
}

/// "Look at it again" has to be possible: the list often says nothing about what has changed, and the model points at the same place.
#[test]
fn a_place_that_was_refused_can_be_tried_again() {
    let s = seeing("again-point", vec![control(Role::Slider, "Position", 0)], &[USE, POINT, POINT, &says("Done.")], true);
    // The third reading: it has looked by itself, then because the model asked for it.
    s.b.screen.before_read(3, |world| world.tree.window.as_mut().unwrap().frame.height = 700.0);
    s.b.last("go to the beginning");
    let asked = s.b.asked();
    assert!(asked[2].contains("the window has moved"), "{}", asked[2]);
    assert!(!asked[3].contains("tried exactly this"), "{}", asked[3]);
}
