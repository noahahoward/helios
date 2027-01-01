//! Clicks on the picture of the whole screen: in the Dock, in the menu bar and in other windows, each judged by the rules for
//! what lies there.
use super::*;
use helios_platform::WindowRef;
use helios_test::Other;

/// The display on which the window of the task stands, to the left of the main one.
const DISPLAY: Rect = Rect { x: -1200.0, y: 0.0, width: 1600.0, height: 1000.0 };
const DOCK: Rect = Rect { x: -1200.0, y: 940.0, width: 1600.0, height: 60.0 };
const BAR: Rect = Rect { x: -1200.0, y: 0.0, width: 1600.0, height: 24.0 };
/// The panel of Control Center, and the window of another app.
const PANEL: Rect = Rect { x: 100.0, y: 30.0, width: 300.0, height: 300.0 };
const BESIDE: Rect = Rect { x: -150.0, y: 100.0, width: 200.0, height: 600.0 };

fn item(role: Role, label: &str, x: f64, y: f64) -> Element {
    let frame = Rect::new(x, y, 40.0, 20.0);
    Element { frame, visible: Some(frame), actions: vec![helios_platform::Action::Press], ..control(role, label, 0) }
}
/// The middle of this control, as the model names it.
fn at(element: &Element) -> Action {
    let middle = element.frame.center();
    let share = |at: f64, start: f64, length: f64| ((at - start) / length * 1000.0).round() as u16;
    Action::ClickAt { x: share(middle.x, DISPLAY.x, DISPLAY.width), y: share(middle.y, DISPLAY.y, DISPLAY.height) }
}
fn app(pid: u32, id: &str, name: &str) -> App {
    App { pid, id: AppId(id.into()), name: name.into() }
}
fn window(frame: Rect) -> Option<WindowRef> {
    Some(WindowRef { number: 0, title: "Theirs".into(), frame, is_dialog: false })
}

/// The task works in TextEdit.
fn sees(others: Vec<Other>) -> Sees {
    let s = Sees::new(vec![there(Role::Button, "Play", 0)]);
    s.b.screen.world().others = others;
    s
}
fn dock(elements: Vec<Element>) -> Other {
    Other { app: app(20, "com.apple.dock", "Dock"), area: DOCK, window: None, elements }
}
fn bar(elements: Vec<Element>) -> Other {
    Other { app: app(21, "com.apple.controlcenter", "Control Center"), area: BAR, window: None, elements }
}
fn panel(elements: Vec<Element>) -> Other {
    Other { app: app(21, "com.apple.controlcenter", "Control Center"), area: PANEL, window: window(PANEL), elements }
}
fn beside(id: &str, name: &str, elements: Vec<Element>) -> Other {
    Other { app: app(22, id, name), area: BESIDE, window: window(BESIDE), elements }
}

impl Sees {
    /// Looks at the whole screen, and acts on it.
    fn look_and(&mut self, action: Action, meanwhile: impl FnOnce(&Self)) -> Outcome {
        self.look_and_unless(action, meanwhile, &|_, _, _| false)
    }
    fn look_and_unless(&mut self, action: Action, meanwhile: impl FnOnce(&Self), doubts: &HasDoubts) -> Outcome {
        let mut scene = self.b.hand.read(&self.b.work.app).unwrap();
        let mut sight = self.eyes.open();
        let screen = (DISPLAY, self.b.hand.hides());
        scene.view = sight.see_screen(&scene, screen, Instant::now(), &self.b.hand.arbiter).0;
        assert!(scene.view.as_ref().is_some_and(|view| view.is_screen));
        meanwhile(self);
        let (epoch, stop) = (self.b.hand.arbiter.epoch(), self.b.hand.signal.token());
        self.b.hand.act_unless(&mut self.b.work, scene, &Step { action, expect: String::new() }, (epoch, stop), doubts).unwrap()
    }
    fn asked(&self, answer: Answer) -> Arc<std::sync::Mutex<Vec<(String, String)>>> {
        let asked = Arc::new(std::sync::Mutex::new(vec![]));
        let seen = asked.clone();
        self.answers(answer, move |request| seen.lock().unwrap().push((request.app_name.clone(), request.title())));
        asked
    }
    fn pressed(&self) -> Vec<String> {
        self.b.screen.log().into_iter().filter(|line| line.starts_with("press ")).collect()
    }
    fn app(&self) -> &str {
        &self.b.work.app.name
    }
}

#[test]
fn the_dock_and_the_menu_bar_are_pressed_without_a_question() {
    for (other, element) in [
        (dock as fn(Vec<Element>) -> Other, item(Role::Button, "Trash", -400.0, 950.0)),
        (dock, item(Role::Button, "Downloads", -500.0, 950.0)),
        (bar, item(Role::Popup, "Sound", 200.0, 2.0)),
    ] {
        let mut s = sees(vec![other(vec![element.clone()])]);
        let outcome = s.look_and(at(&element), |_| ());
        assert_eq!(s.pressed(), [format!("press {}", element.label.to_lowercase())], "{}", outcome.line);
        assert!(!s.has_clicked(), "the pointer stays: the Dock grows under it and would look different");
        assert_eq!(s.app(), "TextEdit");
    }
}

#[test]
fn a_menu_of_the_app_in_front_opens() {
    // Its menu bar lies on no window.
    let mut s = sees(vec![Other { app: app(7, "com.apple.TextEdit", "TextEdit"), area: BAR, window: None, elements: vec![] }]);
    let file = item(Role::MenuItem, "File", -1000.0, 2.0);
    s.b.screen.world().tree.elements.push(file.clone());
    s.b.screen.world().others.clear();
    let outcome = s.look_and(at(&file), |_| ());
    assert_eq!(s.pressed(), ["press file"], "{}", outcome.line);
}

/// What the rules of this app say about this control, not those of the app of the task.
#[test]
fn what_lies_there_decides() {
    for (element, question) in [
        (item(Role::Checkbox, "Wi-Fi", 120.0, 60.0), "Control Center"),
        (item(Role::Button, "Bluetooth", 120.0, 100.0), "Control Center"),
        (item(Role::Popup, "", 120.0, 140.0), "Control Center"),
    ] {
        let mut s = sees(vec![panel(vec![element.clone()])]);
        let asked = s.asked(Answer::No);
        let outcome = s.look_and(at(&element), |_| ());
        assert_eq!((outcome.verdict, s.has_clicked(), s.pressed()), (Verdict::Declined, false, vec![]), "{}", element.label);
        assert_eq!(asked.lock().unwrap()[0].0, question);
    }
    // Where nothing is known, nothing is harmless.
    let mut s = sees(vec![dock(vec![])]);
    let asked = s.asked(Answer::No);
    let outcome = s.look_and(at(&item(Role::Button, "x", -300.0, 950.0)), |_| ());
    assert_eq!((outcome.verdict, s.has_clicked(), asked.lock().unwrap().len()), (Verdict::Declined, false, 1));
}

#[test]
fn another_window_is_judged_by_its_app_and_the_task_goes_on_there() {
    let send = item(Role::Button, "Send", -100.0, 200.0);
    let mut s = sees(vec![beside("com.apple.mail", "Mail", vec![send.clone()])]);
    let asked = s.asked(Answer::No);
    let outcome = s.look_and(at(&send), |_| ());
    assert_eq!((outcome.verdict, s.has_clicked(), s.app()), (Verdict::Declined, false, "TextEdit"), "{}", outcome.line);
    assert_eq!(asked.lock().unwrap()[0], ("Mail".to_string(), "Send this message?".to_string()));

    let bold = item(Role::Button, "Bold", -100.0, 200.0);
    let mut s = sees(vec![beside("com.apple.Notes", "Notes", vec![bold.clone()])]);
    s.b.screen.on_press("Bold", |_| ());
    let outcome = s.look_and(at(&bold), |_| ());
    assert!(s.has_clicked(), "{}", outcome.line);
    assert_eq!((s.app(), outcome.scene.tree.app.name.as_str()), ("Notes", "Notes"));
}

#[test]
fn what_helios_may_not_see_is_not_touched() {
    for (id, name) in [("com.apple.Passwords", "Passwords"), ("com.apple.SecurityAgent", "SecurityAgent")] {
        let show = item(Role::Button, "Allow", -100.0, 200.0);
        let mut s = sees(vec![beside(id, name, vec![show.clone()])]);
        let outcome = s.look_and(at(&show), |_| ());
        assert_eq!((outcome.verdict, s.has_clicked(), s.pressed()), (Verdict::Refused, false, vec![]), "{name}");
        assert!(s.feed.hides(22, id) && s.feed.hides(1, "com.example.helios") && !s.feed.hides(7, "com.apple.TextEdit"));
    }
}

#[test]
fn a_place_that_something_has_come_over_is_not_pressed() {
    /// Changes the screen while the cursor is on its way there.
    struct Meanwhile(Arc<FakeScreen>, fn(&mut helios_test::World));
    impl Leads for Meanwhile {
        fn lead(&self, _: Point, _: Rect) -> f64 {
            (self.1)(&mut self.0.world());
            0.0
        }
        fn show(&self, _: Cursor) {}
    }
    let trash = item(Role::Button, "Trash", -400.0, 950.0);
    for change in [
        (|world| world.covers = Some(DOCK)) as fn(&mut helios_test::World),
        |world| world.others[0].elements.clear(),
        |world| world.others[0].elements[0].label = "Empty".into(),
    ] {
        let mut s = sees(vec![dock(vec![trash.clone()])]);
        Arc::get_mut(&mut s.b.hand).unwrap().cursor = Some(Arc::new(Meanwhile(s.b.screen.clone(), change)));
        let outcome = s.look_and(at(&trash), |_| ());
        assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
        assert!(!s.has_clicked() && s.pressed().is_empty());
    }
}

/// Only the window that was read is judged. Another one is brought forward, and looked at before anything is clicked in it.
#[test]
fn a_window_that_is_not_the_one_of_its_app_is_brought_forward_first() {
    let bold = item(Role::Button, "Bold", -100.0, 200.0);
    let mut s = sees(vec![]);
    s.b.screen.world().window_above = window(BESIDE);
    let outcome = s.look_and(at(&bold), |_| ());
    assert!(outcome.line.contains("in front now"), "{}", outcome.line);
    assert!(s.b.screen.log().contains(&"raise TextEdit".to_string()) && !s.has_clicked());
}

#[test]
fn an_app_in_the_dock_opens_by_the_rules_for_opening_it() {
    for (path, name, id, asks) in [
        ("/System/Applications/Notes.app", "Notes", "com.apple.Notes", false),
        ("/System/Applications/Utilities/Terminal.app", "Terminal", "com.apple.Terminal", true),
    ] {
        let icon = Element { file: Some(path.into()), ..item(Role::Button, name, -400.0, 950.0) };
        let mut s = sees(vec![dock(vec![icon.clone()])]);
        s.b.screen.world().installed = vec![(AppId(id.into()), name.into(), path.into())];
        let asked = s.asked(Answer::No);
        let outcome = s.look_and(at(&icon), |_| ());
        assert_eq!(asked.lock().unwrap().len(), usize::from(asks), "{name}: {}", outcome.line);
        assert_eq!(s.b.screen.log().contains(&format!("open {id}")), !asks, "{name}");
        assert!(s.pressed().is_empty());
    }
}

/// The list of the other window is read after the model has chosen, so nothing in it counts as seen.
#[test]
fn another_window_has_to_look_as_the_model_saw_it() {
    let bold = item(Role::Button, "Bold", -100.0, 200.0);
    for swapped in [false, true] {
        let mut s = sees(vec![beside("com.apple.Notes", "Notes", vec![bold.clone()])]);
        let outcome = s.look_and(at(&bold), |s| {
            if swapped {
                s.b.screen.world().others[0].elements[0].label = "Italic".into();
            }
            s.feed.paint(BESIDE, 255);
        });
        assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
        assert!(!s.has_clicked() && s.app() == "TextEdit", "{swapped}");
    }
}

/// Whatever is kept in the Dock is opened by the rules for opening it. A script there is no icon like the others.
#[test]
fn a_file_in_the_dock_is_judged_as_a_file_that_is_opened() {
    let folder = std::env::temp_dir().join(format!("helios-dock-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let script = folder.join("tidy.command");
    std::fs::write(&script, "echo").unwrap();
    let icon = |path: &std::path::Path, name: &str| Element { file: Some(path.into()), ..item(Role::Button, name, -400.0, 950.0) };
    let tidy = icon(&script, "tidy.command");
    let mut s = sees(vec![dock(vec![tidy.clone()])]);
    let asked = s.asked(Answer::No);
    let outcome = s.look_and(at(&tidy), |_| ());
    assert_eq!((outcome.verdict, asked.lock().unwrap().len(), s.pressed().len()), (Verdict::Declined, 1, 0), "{}", outcome.line);
    let kept = icon(&folder, "Kept");
    let mut s = sees(vec![dock(vec![kept.clone()])]);
    s.look_and(at(&kept), |_| ());
    assert_eq!(s.pressed(), ["press kept"], "a folder only opens");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The list of installed apps names Finder by a way round.
#[test]
fn finder_in_the_dock_is_found() {
    let finder = Element { file: Some("/System/Library/CoreServices/Finder.app".into()), ..item(Role::Button, "Finder", -400.0, 950.0) };
    let mut s = sees(vec![dock(vec![finder.clone()])]);
    let way_round = "/System/Library/CoreServices/Finder.app/../Finder.app".into();
    s.b.screen.world().installed = vec![(AppId("com.apple.finder".into()), "Finder".into(), way_round)];
    let outcome = s.look_and(at(&finder), |_| ());
    assert!(s.b.screen.log().contains(&"open com.apple.finder".to_string()), "{}", outcome.line);
}

#[test]
fn what_the_user_says_instead_of_a_yes_is_kept() {
    let wifi = item(Role::Checkbox, "Wi-Fi", 120.0, 60.0);
    let mut s = sees(vec![panel(vec![wifi.clone()])]);
    s.answers(Answer::Instead("leave it on".into()), |_| ());
    s.look_and(at(&wifi), |_| ());
    assert!(s.b.work.by_user.contains("leave it on"));
}

#[test]
fn a_no_in_the_dock_or_control_center_is_enough() {
    let wifi = item(Role::Checkbox, "Wi-Fi", 120.0, 60.0);
    let mut s = sees(vec![panel(vec![wifi.clone()])]);
    let asked = s.asked(Answer::No);
    for _ in 0..2 {
        assert_eq!(s.look_and(at(&wifi), |_| ()).verdict, Verdict::Declined);
    }
    assert_eq!(asked.lock().unwrap().len(), 1);
}

/// By their names. A symbol in the menu bar asks anyway. "Pay" says on top of that that it may cost money, so it asks even a
/// user who has allowed everything.
#[test]
fn a_symbol_that_says_pay_or_share_asks() {
    for (name, is_free) in [("Pay €30", true), ("Share Screen", false)] {
        let symbol = item(Role::Symbol, name, 200.0, 2.0);
        let mut s = sees(vec![bar(vec![symbol.clone()])]);
        s.b.hand.approvals.free_if(move || is_free);
        let asked = s.asked(Answer::No);
        let outcome = s.look_and(at(&symbol), |_| ());
        assert_eq!((outcome.verdict, s.has_clicked(), s.pressed(), asked.lock().unwrap().len()), (Verdict::Declined, false, vec![], 1), "{name}");
    }
}

fn slider() -> Element {
    let frame = Rect::new(120.0, 200.0, 200.0, 20.0);
    Element { frame, visible: Some(frame), actions: vec![], ..item(Role::Slider, "Sound", 0.0, 0.0) }
}
fn drag_at(from: (f64, f64), to: (f64, f64)) -> Action {
    let place = |(x, y): (f64, f64)| match at(&item(Role::Button, "", x - 20.0, y - 10.0)) {
        Action::ClickAt { x, y } => (x, y),
        _ => unreachable!(),
    };
    Action::DragAt { from: place(from), to: place(to) }
}

#[test]
fn the_volume_slider_is_dragged() {
    let mut s = sees(vec![panel(vec![slider()])]);
    let outcome = s.look_and(drag_at((140.0, 210.0), (260.0, 210.0)), |_| ());
    let log = s.b.input.log();
    assert!(log.contains(&"left down".to_string()) && log.contains(&"left up".to_string()), "{log:?} {}", outcome.line);
}

#[test]
fn only_a_slider_of_the_system_is_dragged_and_only_along_itself() {
    let wifi = item(Role::Checkbox, "Wi-Fi", 120.0, 60.0);
    for action in [drag_at((140.0, 210.0), (140.0, 70.0)), drag_at((140.0, 70.0), (160.0, 70.0))] {
        let mut s = sees(vec![panel(vec![slider(), wifi.clone()])]);
        let outcome = s.look_and(action, |_| ());
        assert_eq!((outcome.verdict, s.has_clicked()), (Verdict::Refused, false), "{}", outcome.line);
    }
}

/// In the window of another app and in a menu of the menu bar just as in the app of the task. Not for an icon, which only shows something.
#[test]
fn what_lies_elsewhere_gets_a_second_look_too() {
    let live = item(Role::Button, "Go live", -100.0, 200.0);
    let leave = item(Role::MenuItem, "Leave the network", 200.0, 2.0);
    let trash = item(Role::Button, "Trash", -400.0, 950.0);
    for (other, element, looks) in [
        (beside("com.apple.Notes", "Notes", vec![live.clone()]), live, 1),
        (Other { app: app(23, "com.example.tunnel", "Tunnel"), area: BAR, window: None, elements: vec![leave.clone()] }, leave, 1),
        (dock(vec![trash.clone()]), trash, 0),
    ] {
        let mut s = sees(vec![other]);
        let asked = s.asked(Answer::No);
        let shown = std::sync::atomic::AtomicUsize::new(0);
        let doubts = |_: &str, names: &str, _: &str| {
            assert_eq!(names, element.label);
            shown.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            true
        };
        let outcome = s.look_and_unless(at(&element), |_| (), &doubts);
        assert_eq!((shown.into_inner(), asked.lock().unwrap().len()), (looks, looks), "{}: {}", element.label, outcome.line);
        assert_eq!(outcome.verdict == Verdict::Declined, looks == 1, "{}", element.label);
    }
}

/// In a picture of the whole screen the click may land in the window of another app in which a code stands.
#[test]
fn nothing_is_clicked_in_another_app_s_closed_window() {
    let button = item(Role::Button, "Send again", -100.0, 300.0);
    let code = Element { value: Some("482913".into()), ..item(Role::Field, "Verification code", -100.0, 200.0) };
    let mut s = sees(vec![]);
    let mut scene = s.b.hand.read(&s.b.work.app).unwrap();
    let mut sight = s.eyes.open();
    scene.view = sight.see_screen(&scene, (DISPLAY, s.b.hand.hides()), Instant::now(), &s.b.hand.arbiter).0;
    s.b.screen.world().others = vec![beside("com.apple.Notes", "Notes", vec![code, button.clone()])];
    let (epoch, stop) = (s.b.hand.arbiter.epoch(), s.b.hand.signal.token());
    let outcome = s.b.hand.act(&mut s.b.work, scene, &Step { action: at(&button), expect: String::new() }, epoch, stop).unwrap();
    assert!(outcome.line.contains("A sign-in is open") && !outcome.line.contains("482913"), "{}", outcome.line);
    assert!(s.pressed().is_empty() && !s.has_clicked());
    assert_eq!(s.app(), "TextEdit");
}

/// Both ends lie in the window that was read. Nothing is dragged into the Dock, into the window of another app or onto the desktop.
#[test]
fn what_is_dragged_stays_in_its_window() {
    let trash = item(Role::Button, "Trash", -400.0, 950.0);
    let there = item(Role::Button, "Archive", -100.0, 200.0);
    for end in [trash.frame.center(), there.frame.center(), Point { x: 300.0, y: 800.0 }] {
        let mut s = sees(vec![dock(vec![trash.clone()]), beside("com.apple.mail", "Mail", vec![there.clone()])]);
        let start = s.b.screen.world().tree.elements[0].frame.center();
        let outcome = s.look_and(drag_at((start.x, start.y), (end.x, end.y)), |_| ());
        assert_eq!((outcome.verdict, s.has_clicked()), (Verdict::Refused, false), "{end:?}: {}", outcome.line);
    }
}

/// A window goes wherever its title bar is taken, also beyond where it stood.
#[test]
fn a_window_is_moved_across_the_screen() {
    let mut s = sees(vec![]);
    let screen = s.b.screen.clone();
    let old = screen.world().tree.window.as_ref().unwrap().frame;
    s.b.input.on_drag(move |from, now, _| {
        let mut world = screen.world();
        let frame = &mut world.tree.window.as_mut().unwrap().frame;
        (frame.x, frame.y) = (old.x + now.x - from.x, old.y + now.y - from.y);
    });
    let start = (old.x + old.width / 2.0, old.y + 14.0);
    let outcome = s.look_and(drag_at(start, (start.0 - 150.0, start.1 + 200.0)), |_| ());
    assert_eq!((outcome.verdict, outcome.line.as_str()), (Verdict::Confirmed, "confirmed: the window has moved"));
}
