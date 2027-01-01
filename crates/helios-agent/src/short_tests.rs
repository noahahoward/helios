//! Orders that need no model: "scroll down", "new tab", "again". See `short`.
use super::*;

/// A web page: the area that scrolls, and two lines of it.
fn page() -> Vec<Element> {
    let area = Element {
        frame: helios_core::Rect::new(0.0, 0.0, 800.0, 600.0),
        visible: Some(helios_core::Rect::new(0.0, 0.0, 800.0, 600.0)),
        actions: vec![helios_platform::Action::ScrollPageDown, helios_platform::Action::ScrollPageUp],
        in_page: true,
        ..control(Role::Area, "Dash cams", 0)
    };
    let line = |label: &str, place| Element { in_page: true, ..control(Role::Text, label, place) };
    vec![area, line("First line", 3), line("Second line", 4)]
}
fn web(name: &str, script: &[&str]) -> Bench {
    browser(name, "Dash cams - Brave", page(), script)
}
/// The lines of the page move, and read the same.
fn shift(world: &mut helios_test::World) {
    for element in world.tree.elements.iter_mut().filter(|element| element.role == Role::Text) {
        element.frame.y = if element.frame.y < 60.0 { element.frame.y + 200.0 } else { element.frame.y - 7.0 };
        element.visible = Some(element.frame);
    }
}
/// A page that has this much room.
fn scrolls(b: &Bench, mut room: usize) {
    b.screen.on_press("Dash cams", move |world| {
        if room > 0 {
            room -= 1;
            shift(world);
        }
    });
}
fn not_done(text: &str) -> Phase {
    Phase::NotDone(text.into())
}
fn unconfirmed(text: &str) -> Phase {
    Phase::Unconfirmed(text.into())
}
/// The keys that went down.
fn keys(b: &Bench) -> Vec<String> {
    b.input.log().iter().filter_map(|line| line.strip_suffix(" down").map(String::from)).collect()
}

#[test]
fn scrolls_without_a_model_and_says_what_it_has_seen() {
    let b = web("short-scroll", &[]);
    scrolls(&b, 1);
    assert_eq!(from_here(&b, "Scroll down, please."), done("Scrolled down."));
    assert_eq!((b.screen.log(), b.asked().len()), (vec!["scrollpagedown dash cams".to_string()], 0));
    assert_eq!(from_here(&b, "scroll down"), unconfirmed("Nothing moved. This may be the end."));
    assert_eq!(from_here(&b, "scroll up"), unconfirmed("Nothing moved. This may be the top."));
    assert_eq!(b.asked().len(), 0);
    // It is part of the talk, so a model knows of it.
    assert_eq!(lock(&b.answers.talk).turns.len(), 3);
}

/// Less than a page is turned with the wheel, and what has only moved a little has moved.
#[test]
fn a_bit_is_the_wheel() {
    let b = web("short-bit", &[]);
    b.screen.before_read(3, shift);
    assert_eq!(from_here(&b, "scroll down a bit"), done("Scrolled down."));
    let wheel: i32 = b.input.log().iter().filter_map(|line| line.strip_prefix("wheel 0 ")?.parse::<i32>().ok()).sum();
    assert_eq!((wheel, b.screen.log()), (-150, Vec::<String>::new()));
}

#[test]
fn goes_to_the_top_and_the_bottom() {
    let b = web("short-top", &[]);
    scrolls(&b, 2);
    assert_eq!(from_here(&b, "go to the top"), done("Went to the top."));
    assert_eq!(b.screen.log().len(), 10, "five pages at a time, once more when nothing moves");
    assert_eq!(from_here(&b, "go to the bottom"), unconfirmed("Nothing moved. This may be the end."));
    assert_eq!(b.asked().len(), 0);
}

#[test]
fn keeps_scrolling_until_the_end_a_stop_or_the_users_hand() {
    let b = web("short-keep", &[]);
    // A third of a page each time, three times, and then the end.
    for read in [3, 6, 9] {
        b.screen.before_read(read, shift);
    }
    assert_eq!(from_here(&b, "keep scrolling"), done("Scrolled down until nothing moved any more."));
    let turned = b.input.log().iter().filter(|line| line.starts_with("wheel")).count();
    assert!(turned > 0);

    let forever = |b: &Bench| (1..2000).for_each(|read| b.screen.before_read(read, shift));
    let b = web("short-keep-long", &[]);
    forever(&b);
    assert_eq!(from_here(&b, "keep scrolling"), done("I stopped scrolling after a while."));

    let b = web("short-keep-stop", &[]);
    forever(&b);
    let (signal, arbiter) = (b.signal.clone(), b.arbiter.clone());
    b.screen.before_read(5, move |_| {
        arbiter.hold(Hold::Stopped);
        signal.trip(StopReason::Hotkey);
    });
    assert_eq!(from_here(&b, "keep scrolling"), Phase::Stopped);

    let b = web("short-keep-hand", &[]);
    forever(&b);
    let arbiter = b.arbiter.clone();
    b.screen.before_read(5, move |_| arbiter.hold(Hold::User));
    assert_eq!(from_here(&b, "keep scrolling"), done("You took over, so I stopped."));
    assert_eq!(b.asked().len(), 0);
}

#[test]
fn a_written_stop_ends_the_scrolling() {
    let b = web("short-keep-written", &[]);
    (1..2000).for_each(|read| b.screen.before_read(read, shift));
    let answers = b.answers.clone();
    b.screen.before_read(5, move |_| assert!(answers.add(NewTask::new("stop")).is_none()));
    assert_eq!(from_here(&b, "keep scrolling"), done("I stopped scrolling."));
    assert_eq!(b.asked().len(), 0, "and it is no order for anybody else");
}

#[test]
fn tabs_pages_and_zoom_are_keys_of_the_browser() {
    let b = web("short-keys", &[]);
    for (order, pressed, said) in [
        ("new tab", &["cmd", "t"][..], "Opened a new tab."),
        ("next tab", &["ctrl", "tab"], "Went to the next tab."),
        ("previous tab", &["shift", "ctrl", "tab"], "Went to the previous tab."),
        ("close this tab", &["cmd", "w"], "Closed the tab."),
        ("reopen the tab I closed", &["cmd", "shift", "t"], "Opened the closed tab again."),
        ("go back", &["cmd", "left"], "Went back."),
        ("go forward", &["cmd", "right"], "Went forward."),
        ("zoom in", &["cmd", "equal"], "Zoomed in."),
        ("zoom out", &["cmd", "minus"], "Zoomed out."),
        ("normal size", &["cmd", "0"], "Back to normal size."),
        ("reload", &["cmd", "r"], "Reloaded the page."),
    ] {
        b.screen.before_read(3, |world| world.tree.window.as_mut().unwrap().title.push('.'));
        assert_eq!(from_here(&b, order), done(said), "{order}");
        assert_eq!(keys(&b), pressed, "{order}");
    }
    assert_eq!(from_here(&b, "reload"), unconfirmed("I reloaded, and the page looks the same."));
    assert_eq!(from_here(&b, "next tab"), unconfirmed("Nothing changed."));
    assert_eq!(b.asked().len(), 0);
}

/// With the keyboard in a field, cmd and an arrow only move inside of it.
#[test]
fn goes_back_by_the_button_while_the_keyboard_is_in_a_field() {
    let field = Element { states: vec![Is::Focused], ..control(Role::Field, "Search", 1) };
    let b = browser("short-field", "Dash cams - Brave", vec![control(Role::Button, "Back", 0), field.clone()], &[]);
    b.screen.on_press("Back", |world| world.tree.window.as_mut().unwrap().title = "Before - Brave".into());
    assert_eq!(from_here(&b, "go back"), done("Went back."));
    assert_eq!((b.screen.log(), keys(&b)), (vec!["press back".to_string()], Vec::<String>::new()));
    // Without such a button a model has to find the way.
    let b = browser("short-no-button", "Dash cams - Brave", vec![field], &[&says("I cannot.")]);
    from_here(&b, "go back");
    assert!(!b.asked().is_empty());
    assert_eq!(keys(&b), Vec::<String>::new());
}

#[test]
fn a_tab_order_outside_a_browser_is_for_the_model() {
    let b = Bench::new("short-editor", bold(), &[&says("Which tab?")]);
    from_here(&b, "next tab");
    let asked = b.asked().len();
    assert!(asked > 0 && keys(&b).is_empty());
}

/// cmd and minus deletes cells in a spreadsheet. So outside of a browser only the app's own command for it is chosen.
#[test]
fn zoom_keys_are_for_browsers_only() {
    for order in ["zoom in", "zoom out", "make the text bigger", "normal size"] {
        let b = Bench::new("short-sheet", bold(), &[&says("I cannot.")]);
        b.screen.world().tree.app.id = AppId("com.microsoft.Excel".into());
        from_here(&b, order);
        assert_eq!((keys(&b), b.screen.log()), (Vec::<String>::new(), Vec::<String>::new()), "{order}");
        assert!(!b.asked().is_empty(), "{order}");
    }
    let b = Bench::new("short-menu", bold(), &[]);
    let command = |name: &str| helios_platform::MenuCommand { path: vec!["View".into(), name.into()], keys: String::new(), is_enabled: true, is_on: false };
    b.screen.world().commands = ["Zoom In", "Zoom Out", "Actual Size"].map(command).to_vec();
    for (order, item, said) in
        [("zoom in", "Zoom In", "Zoomed in."), ("zoom out", "Zoom Out", "Zoomed out."), ("normal size", "Actual Size", "Back to normal size.")]
    {
        b.screen.on_press(item, |world| world.tree.window.as_mut().unwrap().title.push('.'));
        assert_eq!(from_here(&b, order), done(said), "{order}");
        assert_eq!((keys(&b), b.screen.log()), (Vec::<String>::new(), vec![format!("press {}", item.to_lowercase())]), "{order}");
    }
    assert_eq!(b.asked().len(), 0);
}

#[test]
fn the_card_is_asked_like_for_every_action() {
    let b = web("short-asked", &[]);
    b.approvals.ask_always_if(|| true);
    let approvals = b.approvals.clone();
    b.approvals.on_change(move || {
        if let Some(card) = approvals.card() {
            let approvals = approvals.clone();
            thread::spawn(move || {
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
                approvals.answer(card.number, crate::Answer::No)
            });
        }
    });
    assert_eq!(from_here(&b, "close this tab"), not_done("All right, I did not do it."));
    assert_eq!((keys(&b), b.asked().len()), (Vec::<String>::new(), 0));
}

#[test]
fn again_and_the_other_way_are_about_the_order_just_before() {
    let b = web("short-again", &[&says("What again?")]);
    scrolls(&b, 100);
    assert_eq!(from_here(&b, "scroll down"), done("Scrolled down."));
    assert_eq!(from_here(&b, "again"), done("Scrolled down."));
    assert_eq!(from_here(&b, "the other way"), done("Scrolled up."));
    assert_eq!(b.screen.log(), ["scrollpagedown dash cams", "scrollpagedown dash cams", "scrollpageup dash cams"]);
    assert_eq!(b.asked().len(), 0);
    // Too long ago.
    lock(&b.answers.short).as_mut().unwrap().when -= Duration::from_secs(31);
    assert_eq!(from_here(&b, "again"), done("What again?"));
    assert_eq!((b.asked().len(), b.screen.log()), (1, Vec::<String>::new()));
}

#[test]
fn again_means_nothing_in_another_app_or_after_something_else() {
    let b = web("short-elsewhere", &[&says("What again?")]);
    scrolls(&b, 100);
    from_here(&b, "scroll down");
    lock(&b.answers.short).as_mut().unwrap().pid += 1;
    assert_eq!(from_here(&b, "again"), done("What again?"));
    from_here(&b, "scroll down");
    from_here(&b, "thanks");
    let asked = b.asked().len();
    from_here(&b, "again");
    assert!(b.asked().len() > asked);
    assert_eq!(b.screen.log().len(), 2);
}

/// A real page lists only what can be seen. A long way down, none of its lines is left, and much of the browser around it stays.
#[test]
fn a_page_of_which_everything_is_replaced_has_moved() {
    for (order, said) in [("scroll down", "Scrolled down."), ("go to the bottom", "Went to the bottom.")] {
        let mut elements = page();
        for number in 0..20 {
            let frame = helios_core::Rect::new(30.0 * f64::from(number), -40.0, 20.0, 20.0);
            elements.push(Element { frame, visible: Some(frame), ..control(Role::Button, &format!("Tool {number}"), 0) });
        }
        let b = browser("short-replaced", "Dash cams - Brave", elements, &[]);
        let mut screens = 0;
        b.screen.on_press("Dash cams", move |world| {
            if screens < 2 {
                screens += 1;
                for (number, line) in world.tree.elements.iter_mut().filter(|element| element.role == Role::Text).enumerate() {
                    line.label = format!("Line {number} of screen {screens}");
                }
            }
        });
        assert_eq!(from_here(&b, order), done(said), "{order}");
    }
}

#[test]
fn a_clock_that_goes_on_is_no_movement() {
    let b = web("short-clock", &[]);
    b.screen.on_press("Dash cams", |world| world.find("First line").unwrap().label = "12:01".into());
    assert_eq!(from_here(&b, "scroll down"), unconfirmed("Nothing moved. This may be the end."));
}

/// The user takes the mouse just after the key. The tab is closed by then, and closing once more would close another one.
#[test]
fn a_key_is_never_pressed_a_second_time_after_the_hand_has_come() {
    let b = web("short-once", &[]);
    let arbiter = b.arbiter.clone();
    b.input.then_after(2, move || {
        arbiter.hold(Hold::User);
        let later = arbiter.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            later.release(Hold::User);
        });
    });
    assert_eq!(from_here(&b, "close this tab"), not_done("You took over, so I stopped."));
    assert_eq!(keys(&b), ["cmd", "w"]);
}

#[test]
fn a_key_is_not_pressed_again_if_the_window_cannot_be_read_afterwards() {
    let b = web("short-unread", &[]);
    b.screen.before_read(3, |world| world.hangs = 1000);
    assert_eq!(from_here(&b, "close this tab"), not_done("That did not work, as far as I can see."));
    assert_eq!(keys(&b), ["cmd", "w"]);
}
