//! The second look is taken at exactly what the rules say would be pressed, whichever way it is pressed.
use super::*;
use std::sync::Mutex;

/// Does this with a model that doubts everything, and says "no" on the card. With what the model was shown.
fn doubting(b: &mut Bench, action: Action) -> (Outcome, Vec<(String, String)>) {
    b.answers(Answer::No);
    let shown = Mutex::new(vec![]);
    let doubts = |_: &str, names: &str, around: &str| {
        shown.lock().unwrap().push((names.to_string(), around.to_string()));
        true
    };
    let scene = b.hand.read(&b.work.app).unwrap();
    let now = (b.hand.arbiter.epoch(), b.hand.signal.token());
    let outcome = b.hand.act_unless(&mut b.work, scene, &Step { action, expect: String::new() }, now, &doubts).unwrap();
    (outcome, shown.into_inner().unwrap())
}
fn focused(element: Element) -> Element {
    Element { states: vec![State::Focused], ..element }
}

#[test]
fn every_key_that_presses_a_button_gets_a_look() {
    for keys in ["return", "enter", "ctrl+m", "ctrl+j", "space", "shift+return"] {
        let mut b = Bench::new(vec![focused(control(Role::Button, "Archive everything", 0))]);
        let (outcome, shown) = doubting(&mut b, press(keys));
        assert_eq!((outcome.verdict, b.input.log()), (Verdict::Declined, vec![]), "{keys}");
        // What the rules ask about by themselves needs no second look.
        assert!(shown.iter().all(|(names, _)| names.contains("Archive everything")), "{keys}: {shown:?}");
    }
}

#[test]
fn the_default_button_gets_a_look_whatever_has_the_keyboard() {
    let around = control(Role::Text, "All 14 members will see it", 1);
    for (has_it, action) in [
        (control(Role::Checkbox, "Remember", 9), press("return")),
        (control(Role::Field, "Title", 9), press("return")),
        (control(Role::Field, "Title", 9), write("e3", "Party\n", true)),
    ] {
        let mut b = Bench::new(vec![control(Role::Button, "Go live", 0), around.clone(), focused(has_it)]);
        b.screen.world().tree.default_button = Some("Go live".into());
        let (outcome, shown) = doubting(&mut b, action.clone());
        assert_eq!((outcome.verdict, b.input.log()), (Verdict::Declined, vec![]), "{action:?}: {}", outcome.line);
        let (names, beside) = shown.first().unwrap_or_else(|| panic!("no look at {action:?}"));
        assert!(names.contains("Go live") && beside.contains("14 members"), "{names} | {beside}");
    }
}

#[test]
fn what_is_known_to_be_harmless_gets_none() {
    for (element, action) in [
        (control(Role::Button, "Play", 0), click("e1")),
        (control(Role::Checkbox, "Wrap", 0), click("e1")),
        (focused(control(Role::Field, "Title", 0)), write("e1", "Party", true)),
        (focused(control(Role::Field, "Title", 0)), press("down")),
    ] {
        let mut b = Bench::new(vec![element]);
        let (outcome, shown) = doubting(&mut b, action.clone());
        assert!(shown.is_empty() && outcome.verdict != Verdict::Declined, "{action:?}: {shown:?}, {}", outcome.line);
    }
}

#[test]
fn a_button_that_nobody_has_looked_at_is_not_pressed() {
    let mut b = Bench::new(vec![control(Role::Button, "Go live", 0), focused(control(Role::Checkbox, "Remember", 9))]);
    b.screen.world().tree.default_button = Some("Bold".into());
    b.screen.before_read(2, |world| world.tree.default_button = Some("Go live".into()));
    let outcome = b.act(press("return")).unwrap();
    assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]), "{}", outcome.line);
}

/// Also a button with no name or a very short one is another one, and so is none at all or another one with the keyboard.
#[test]
fn whatever_the_key_would_press_has_to_be_the_same() {
    let default = |name: Option<&'static str>| move |world: &mut helios_test::World| world.tree.default_button = name.map(Into::into);
    for (has_keyboard, is) in [(false, Some("")), (false, Some("Go")), (false, None), (true, Some("")), (true, Some("Go")), (true, None)] {
        for asks_always in [true, false] {
            let checkbox = control(Role::Checkbox, "Remember", 9);
            let mut b = Bench::new(vec![if has_keyboard { focused(checkbox) } else { checkbox }]);
            b.hand.approvals.ask_always_if(move || asks_always);
            b.screen.world().tree.default_button = Some("Bold".into());
            b.answers(Answer::Once);
            b.screen.before_read(2, default(is));
            let outcome = b.act(press("return")).unwrap();
            assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]), "{is:?} {has_keyboard}: {}", outcome.line);
        }
    }
    for keys in ["space", "return"] {
        let mut b = Bench::new(vec![focused(control(Role::Checkbox, "Wrap", 0)), control(Role::Checkbox, "Share", 1)]);
        b.answers(Answer::Once);
        b.screen.before_read(2, |world| {
            world.find("Wrap").unwrap().states.clear();
            world.find("Share").unwrap().states.push(State::Focused);
        });
        let outcome = b.act(press(keys)).unwrap();
        assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]), "{keys}: {}", outcome.line);
    }
}

/// A yes is for the button that stood there. Return would press another one by now.
#[test]
fn a_yes_is_not_for_the_button_that_came_after_it() {
    for (asks_always, was, is) in [(true, "Bold", "Go live"), (true, "Go on air", "Go live"), (false, "Delete draft", "Delete everything")] {
        let mut b = Bench::new(vec![control(Role::Button, is, 0), focused(control(Role::Checkbox, "Remember", 9))]);
        b.hand.approvals.ask_always_if(move || asks_always);
        b.screen.world().tree.window.as_mut().unwrap().is_dialog = true;
        b.screen.world().tree.default_button = Some(was.into());
        let titles = b.answers(Answer::Once);
        b.screen.before_read(2, |world| world.tree.default_button = Some(is.into()));
        let outcome = b.act(press("return")).unwrap();
        assert_eq!((titles.lock().unwrap().len(), outcome.verdict, b.input.log()), (1, Verdict::Refused, vec![]), "{was}: {}", outcome.line);
    }
}
