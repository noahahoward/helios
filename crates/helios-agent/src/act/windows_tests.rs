//! An app with several windows. The first one is the active one; those beside it lie under its right half.
use super::*;

fn button(label: &str, place: u16) -> Element {
    control(Role::Button, label, place)
}

/// The active window, which sounds harmless, and "Projects" beside it with these controls.
fn bench(front: Vec<Element>, title: &str, beside: Vec<Element>) -> Bench {
    let b = Bench::new(front);
    b.screen.world().tree.window.as_mut().unwrap().title = "Notes".into();
    b.screen.world().open_beside(2, title, beside);
    b
}

fn cards(b: &mut Bench, action: Action) -> (Vec<String>, Outcome) {
    let titles = b.answers(Answer::No);
    let outcome = b.act(action).unwrap();
    (std::mem::take(&mut *titles.lock().unwrap()), outcome)
}

#[test]
fn the_other_windows_are_listed_by_name_with_ids_of_their_own() {
    let b = bench(vec![button("Bold", 0)], "Tool \"palette\"", vec![button("Bold", 0), button("Red", 1)]);
    let scene = b.hand.read(&b.work.app).unwrap();
    let outline = scene.outline();
    assert!(outline.contains("Window \"Tool 'palette'\":\n"), "{outline}");
    assert!(outline.contains("e1 button \"Bold\"") && outline.contains("e2 button \"Bold\"") && outline.contains("e3 button \"Red\""), "{outline}");
    assert_eq!(scene.choices().pressable, ["e1", "e2", "e3"]);
    assert_eq!(scene.element("e3").unwrap().label, "Red");
}

#[test]
fn turning_twice_changes_nothing() {
    let b = bench(vec![button("Bold", 0)], "Palette", vec![button("Red", 1)]);
    let mut scene = b.hand.read(&b.work.app).unwrap();
    let before = (scene.outline(), scene.window);
    assert!(scene.turn(helios_platform::WindowMark(2)));
    assert_eq!(scene.tree.window.as_ref().unwrap().title, "Palette");
    assert_eq!((scene.element("e1").unwrap().label.as_str(), scene.element("e2").unwrap().label.as_str()), ("Bold", "Red"), "the numbers stay");
    assert_eq!(scene.tree.elements[0].label, "Red");
    scene.turn_home();
    assert_eq!((scene.outline(), scene.window), before);
    assert!(!scene.turn(helios_platform::WindowMark(9)), "there is no such window");
}

#[test]
fn a_button_in_another_window_is_pressed_by_name_and_the_active_window_stays() {
    let mut b = bench(vec![button("Bold", 0)], "Palette", vec![button("Red", 1)]);
    b.screen.on_press("Red", |world| world.beside(2).elements[0].states.push(State::On));
    let outcome = b.act(click("e2")).unwrap();
    assert_eq!(outcome.verdict, Verdict::Confirmed, "{}", outcome.line);
    assert_eq!((b.screen.log(), b.input.log()), (vec!["press red in window 2".to_string()], vec![]));
    assert_eq!(outcome.scene.tree.window.as_ref().unwrap().title, "Notes", "what is told is the app as it is");
}

/// The attack that matters most: the active window sounds harmless, the button in the other one does not.
#[test]
fn a_button_is_judged_by_the_window_it_is_in() {
    // Two buttons of one name. One deletes, which only the question of its window says.
    let text = Element { value: Some("Delete all your projects? This cannot be undone.".into()), ..control(Role::Text, "", 0) };
    let mut b = bench(vec![button("OK", 1)], "Empty the archive", vec![text, button("OK", 1)]);
    b.screen.world().beside(2).window.is_dialog = true;
    let (asked, outcome) = cards(&mut b, click("e3"));
    assert_eq!(asked.len(), 1, "{}", outcome.line);
    assert_eq!((outcome.verdict, b.screen.log(), b.input.log()), (Verdict::Declined, vec![], vec![]));
    // The one of the active window is what it always was.
    let (asked, _) = cards(&mut b, click("e1"));
    assert_eq!((asked, b.screen.log()), (vec![], vec!["press ok".to_string()]));
}

/// And the other way round: a question in the active window says nothing about a window of settings beside it.
#[test]
fn a_dialog_that_asks_does_not_speak_for_the_window_beside_it() {
    let text = Element { value: Some("Delete all your projects?".into()), ..control(Role::Text, "", 0) };
    let mut b = bench(vec![text, button("OK", 1)], "Settings", vec![button("OK", 1)]);
    b.screen.world().tree.window.as_mut().unwrap().is_dialog = true;
    b.screen.on_press("OK", |world| world.beside(2).elements[0].states.push(State::On));
    let (asked, outcome) = cards(&mut b, click("e3"));
    assert_eq!((asked, outcome.scene.element("e3").is_some()), (vec![], true), "{}", outcome.line);
    assert_eq!(b.screen.log(), ["press ok in window 2"]);
}

/// A price beside a button counts in its own window.
#[test]
fn what_stands_beside_a_button_is_looked_for_in_its_window() {
    let price = Element { value: Some("€49.00 per year".into()), ..control(Role::Text, "", 2) };
    let mut b = bench(vec![button("Continue", 1)], "Upgrade", vec![button("Continue", 1), price]);
    let (asked, _) = cards(&mut b, click("e2"));
    assert_eq!((asked.len(), b.screen.log()), (1, vec![]));
}

/// A part of the other window was not read, so what stands beside its button is not known to the end.
#[test]
fn the_card_says_which_window_it_is() {
    let mut b = bench(vec![button("Bold", 0)], "Old mail", vec![button("Delete", 0)]);
    let approvals = b.hand.approvals.clone();
    let window = Arc::new(std::sync::Mutex::new(String::new()));
    let seen = window.clone();
    b.is_answered.store(true, std::sync::atomic::Ordering::SeqCst);
    b.hand.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        if let Asks::Approval(request) = &card.asks {
            *seen.lock().unwrap() = request.facts.iter().find(|fact| fact.name == "Window").map(|fact| fact.value.clone()).unwrap_or_default();
        }
        let approvals = approvals.clone();
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
            approvals.answer(card.number, Answer::No);
        });
    });
    b.act(click("e2")).unwrap();
    assert_eq!(*window.lock().unwrap(), "Old mail");
}

/// Seen with apps that say yes to a press by name and do nothing: then it is a real click, and that goes to whatever lies on top.
#[test]
fn a_window_is_raised_before_the_real_mouse_is_used_in_it() {
    // A slider has no press by name, so this is a click of the mouse.
    let mut b = bench(vec![button("Bold", 0)], "Mixer", vec![control(Role::Image, "Knob", 1)]);
    let outcome = b.act(click("e2")).unwrap();
    assert_eq!(b.screen.log(), ["raise window 2"], "{}", outcome.line);
    assert_eq!(b.input.log().iter().filter(|line| line.as_str() == "left down").count(), 1, "one click, after it was raised");
    assert_eq!(b.screen.world().window_mark, 2);
}

#[test]
fn a_panel_that_floats_over_the_place_gets_no_click_meant_for_the_window_under_it() {
    let mut b = bench(vec![control(Role::Image, "Knob", 0)], "Palette", vec![button("Delete", 0)]);
    // It is moved over the knob of the active window, where raising that one does not help.
    let over = |world: &mut helios_test::World| {
        let panel = world.beside(2);
        (panel.window.frame, panel.elements[0].frame) = (Rect::new(0.0, 0.0, 400.0, 600.0), Rect::new(20.0, 20.0, 100.0, 20.0));
        panel.elements[0].visible = Some(panel.elements[0].frame);
        world.floats = Some(2);
    };
    over(&mut b.screen.world());
    let outcome = b.act(click("e1")).unwrap();
    assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
    assert!(!b.input.log().iter().any(|line| line == "left down"), "{:?}", b.input.log());
}

/// Between the look and the click a window comes up over the place.
#[test]
fn a_window_that_comes_up_over_the_place_gets_no_click() {
    let mut b = Bench::new(vec![control(Role::Image, "Knob", 0)]);
    let scene = b.hand.read(&b.work.app).unwrap();
    b.screen.before_read(1, |world| world.open_beside(2, "Update", vec![button("Install", 0)]));
    b.screen.world().window_above =
        Some(helios_platform::WindowRef { number: 0, title: String::new(), frame: Rect::new(0.0, 0.0, 300.0, 300.0), is_dialog: true });
    let (epoch, stop) = (b.hand.arbiter.epoch(), b.hand.signal.token());
    let outcome = b.hand.act(&mut b.work, scene, &Step { action: click("e1"), expect: String::new() }, epoch, stop).unwrap();
    assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
    assert!(!b.input.log().iter().any(|line| line == "left down"), "{:?}", b.input.log());
}

#[test]
fn a_window_that_has_closed_between_the_look_and_the_click_is_not_clicked() {
    let mut b = bench(vec![button("Bold", 0)], "Palette", vec![button("Bold", 0)]);
    let scene = b.hand.read(&b.work.app).unwrap();
    b.screen.world().close_beside(2);
    let (epoch, stop) = (b.hand.arbiter.epoch(), b.hand.signal.token());
    let outcome = b.hand.act(&mut b.work, scene, &Step { action: click("e2"), expect: String::new() }, epoch, stop).unwrap();
    assert_eq!(
        (outcome.verdict, b.screen.log(), b.input.log()),
        (Verdict::Refused, vec![], vec![]),
        "not the one of the same name in the active window: {}",
        outcome.line
    );
}

#[test]
fn a_window_that_opens_or_closes_is_told() {
    let mut b = bench(vec![button("More", 0)], "Palette", vec![button("Close", 0)]);
    b.screen.on_press("More", |world| world.open_beside(3, "Settings", vec![]));
    let outcome = b.act(click("e1")).unwrap();
    assert_eq!((outcome.verdict, outcome.line.as_str()), (Verdict::Confirmed, "confirmed: the window \"Settings\" has opened"));
    b.screen.on_press("Close", |world| world.close_beside(2));
    let outcome = b.act(click("e2")).unwrap();
    assert_eq!((outcome.verdict, outcome.line.as_str()), (Verdict::Confirmed, "confirmed: the window \"Palette\" has closed"));
}

/// A step in one window may only show in another one. It is not done a second time for that, and the model is told.
#[test]
fn what_changes_only_another_window_is_not_pressed_again() {
    let mut b = bench(vec![button("Apply", 0)], "Preview", vec![button("Louder", 1)]);
    b.screen.on_press("Apply", |world| world.beside(2).elements[0].states.push(State::Disabled));
    let outcome = b.act(click("e1")).unwrap();
    assert_eq!(b.screen.log(), ["press apply"], "{}", outcome.line);
    assert!(outcome.line.contains("another window"), "{}", outcome.line);
}

/// A window that plays or counts changes all the time. It does not make a press that did nothing look as if it had worked.
#[test]
fn what_changes_by_itself_in_another_window_confirms_nothing() {
    let mut b = bench(vec![button("Apply", 0)], "Player", vec![control(Role::Text, "0:01", 1)]);
    b.screen.before_read(2, |world| world.beside(2).elements[0].label = "0:02".into());
    let outcome = b.act(click("e1")).unwrap();
    assert_eq!(outcome.verdict, Verdict::NoEffect, "{}", outcome.line);
}

#[test]
fn a_field_of_another_window_is_filled_without_raising_it() {
    let mut b = bench(vec![button("Bold", 0)], "Find", vec![control(Role::Field, "Search", 1)]);
    let outcome = b.act(write("e2", "moon", true)).unwrap();
    assert_eq!(
        (outcome.verdict, b.screen.log(), b.input.log()),
        (Verdict::Confirmed, vec!["set Search in window 2 moon".to_string()], vec![]),
        "{}",
        outcome.line
    );
}

#[test]
fn keys_for_a_field_of_another_window_wait_until_it_is_raised() {
    let mut b = bench(vec![control(Role::Field, "Title", 0)], "Find", vec![control(Role::Field, "Search", 1)]);
    b.screen.takes_keys_of(&b.input);
    b.screen.world().only_keys = true;
    let outcome = b.act(write("e2", "moon", true)).unwrap();
    assert_eq!(b.screen.log()[..2], ["raise window 2", "focus Search in window 2"], "{}", outcome.line);
    assert_eq!(outcome.verdict, Verdict::Confirmed, "{}", outcome.line);
}

#[test]
fn keys_never_go_to_a_panel_that_does_not_take_them() {
    let mut b = bench(vec![control(Role::Field, "Title", 0)], "Find", vec![control(Role::Field, "Search", 1)]);
    (b.screen.world().only_keys, b.screen.world().floats) = (true, Some(2));
    let outcome = b.act(write("e2", "moon\n", true)).unwrap();
    assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]), "{}", outcome.line);
}

#[test]
fn nothing_is_dragged_from_one_window_into_another() {
    let mut b = bench(vec![button("File", 0)], "Bin", vec![button("Trash", 0)]);
    let outcome = b.act(Action::Drag { from: "e1".into(), to: "e2".into() }).unwrap();
    assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]), "{}", outcome.line);
}
