//! A site that was searched once by typing is searched at once the next time.
use super::*;
use crate::Shortcuts;

const HOME: &str = "https://www.allrecipes.com/";
const FOUND: &str = "https://www.allrecipes.com/search?q=banana+bread";
const PASTA: &str = "page https://www.allrecipes.com/search?q=pasta";

fn in_page(role: Role, label: &str, place: u16, page: &str) -> Element {
    Element { in_page: true, page: page.into(), is_search: role == Role::Field, ..control(role, label, place) }
}
fn site(page: &str) -> Vec<Element> {
    vec![in_page(Role::Field, "Search recipes", 0, page), in_page(Role::Button, "Show recipes", 1, page)]
}
/// Pressing "Show recipes" brings up the page with this address.
fn finds(b: &Bench, address: &'static str) {
    b.screen.on_press("Show recipes", move |world| {
        world.tree.window.as_mut().unwrap().title = "Results".into();
        world.tree.elements.push(in_page(Role::Link, "Moist loaf", 3, address));
        world.tree.elements.iter_mut().filter(|element| element.in_page).for_each(|element| element.page = address.into());
    });
}
/// Opening a page brings the browser to the front with it, and this on it.
fn opens(b: &Bench, address: &'static str, heading: &'static str) {
    let screen = b.screen.clone();
    *lock(&b.hands.4) = Some(Box::new(move || {
        let mut world = screen.world();
        let app = App { pid: world.tree.app.pid, id: AppId("com.brave.Browser".into()), name: "Brave Browser".into() };
        (world.tree.app, world.front) = (app.clone(), app);
        world.tree.elements = vec![in_page(Role::Heading, heading, 0, address)];
    }));
}
/// The user says yes to whatever is asked.
fn agrees(b: &Bench) {
    let approvals = b.approvals.clone();
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        let approvals = approvals.clone();
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
            approvals.answer(card.number, crate::Answer::Once)
        });
    });
}
fn kept(b: &Bench) -> Vec<(String, u32, u32, bool)> {
    let all = Shortcuts::open(&b.folder.join("shortcuts.json")).list();
    all.iter().map(|one| (one.host().into(), one.good, one.bad, one.is_out)).collect()
}
fn one(good: u32, bad: u32, is_out: bool) -> Vec<(String, u32, u32, bool)> {
    vec![("allrecipes.com".into(), good, bad, is_out)]
}
fn write() -> String {
    r#"{"say":"","do":"type","on":"e1","text":"banana bread","replace":true,"expect":""}"#.into()
}
const FIND: &str = r#"{"say":"","do":"click","on":"e2","expect":""}"#;
const WISH: &str = "find me a recipe for banana bread";

fn searches_by_hand(name: &str, found: &'static str, page: Vec<Element>) -> Bench {
    let b = browser(name, "Allrecipes", page, &[&write(), FIND, &claims("Here they are.", "done")]);
    finds(&b, found);
    agrees(&b);
    from_here(&b, WISH);
    b
}
/// The bench has searched once, and what comes now is counted on its own.
fn learned(name: &str) -> Bench {
    let b = searches_by_hand(name, FOUND, site(HOME));
    assert_eq!(kept(&b), one(1, 0, false));
    b.did();
    b
}

#[test]
fn what_was_typed_into_a_search_field_is_a_way_there_the_next_time() {
    let b = learned("way-learns");
    let saved = fs::read_to_string(b.folder.join("shortcuts.json")).unwrap();
    assert!(!saved.contains("banana"), "{saved}");
    let asked = b.asked().len();
    opens(&b, "https://www.allrecipes.com/search?q=pasta", "Pasta");
    assert_eq!(from_here(&b, "find pasta on allrecipes"), done("These are the results for \"pasta\" on allrecipes.com."));
    assert_eq!((b.did(), b.asked().len()), (vec![PASTA.to_string()], asked));
    assert_eq!(kept(&b), one(2, 0, false));
}

/// A plan that is made as a whole ends elsewhere than one made step by step.
#[test]
fn a_planned_search_is_learned_as_well() {
    let steps = [r#"{"do":"type","into":"Search recipes","text":"banana bread"}"#, r#"{"do":"click","label":"Show recipes"}"#];
    let b = plans("way-planned", site(HOME), &[&in_one_go("Found them.", &steps, "done"), &says("There."), &says("There.")]);
    finds(&b, FOUND);
    agrees(&b);
    from_here(&b, WISH);
    assert_eq!(kept(&b), one(1, 0, false), "{:?}", b.asked());
}

#[test]
fn from_another_app_the_way_is_taken_too() {
    let b = Bench::new("way-elsewhere", bold(), &[]);
    let way = crate::shortcuts::way(FOUND, "banana bread", WISH).unwrap();
    Shortcuts::open(&b.folder.join("shortcuts.json")).worked(&way, None, 100, 1);
    let b = reopened(b);
    opens(&b, "https://www.allrecipes.com/search?q=pasta", "Pasta");
    assert_eq!(from_here(&b, "search allrecipes for pasta"), done("These are the results for \"pasta\" on allrecipes.com."));
    assert_eq!((b.did(), b.asked().len()), (vec![PASTA.to_string()], 0));
}
fn reopened(mut b: Bench) -> Bench {
    let shortcuts = Shortcuts::open(&b.folder.join("shortcuts.json"));
    let answers = Arc::get_mut(&mut b.answers).expect("nothing runs yet");
    answers.shortcuts = Some(shortcuts);
    b
}

#[test]
fn a_way_that_shows_an_error_is_left_for_the_ordinary_way() {
    let b = learned("way-error");
    opens(&b, "https://www.allrecipes.com/search?q=pasta", "404 Page not found");
    let asked = b.asked().len();
    from_here(&b, "find pasta on allrecipes");
    assert_eq!(b.did(), [PASTA]);
    assert!(b.asked().len() > asked, "the model goes on with it");
    assert_eq!(kept(&b), one(1, 1, true));
    from_here(&b, "find pasta on allrecipes");
    assert!(b.did().is_empty(), "it is not tried again");
}

const TIDE: &str = "https://en.wikipedia.org/w/index.php?search=tide+pools";

/// A site that Helios knows from the beginning is looked at as well, before it says that the results are there.
#[test]
fn a_search_on_a_known_site_says_what_has_really_come() {
    let results = "These are the results for \"tide pools\" on Wikipedia.";
    let only_opened = "I have opened the search for \"tide pools\" on Wikipedia, and could not see whether the results are there.";
    type Comes = fn() -> Vec<Element>;
    let all: [(&str, Comes, Option<&str>); 5] = [
        ("known-there", || vec![in_page(Role::Heading, "Search results", 0, TIDE)], Some(results)),
        // Sites send on to an address of their own.
        ("known-moved", || vec![in_page(Role::Heading, "Tide pool", 0, "https://en.m.wikipedia.org/wiki/Tide_pool")], Some(results)),
        ("known-robot", || vec![in_page(Role::Heading, "Verify you are human", 0, TIDE), in_page(Role::Checkbox, "I am not a robot", 1, TIDE)], None),
        ("known-elsewhere", || vec![in_page(Role::Heading, "Sign in to the network", 0, "https://wifi.example/login")], Some(only_opened)),
        ("known-never", || vec![control(Role::Button, "Stop", 0)], Some(only_opened)),
    ];
    for (name, comes, said) in all {
        let b = browser(name, "New Tab - Brave", bold(), &[&claims("Please show that you are no robot.", "not done")]);
        let screen = b.screen.clone();
        *lock(&b.hands.4) = Some(Box::new(move || {
            let mut world = screen.world();
            world.tree.window.as_mut().unwrap().title = "Wikipedia".into();
            world.tree.elements = comes();
        }));
        let end = b.last("search wikipedia for tide pools");
        match said {
            Some(said) => assert_eq!((end.text().as_str(), b.asked().len()), (said, 0), "{name}"),
            None => assert!(b.asked().len() == 1 && !end.text().contains("These are the results"), "{name}: {end:?}"),
        }
    }
}

/// Some sites take seconds for their first word. As long as the browser loads, the results can still come, and the ordinary way would take longer still.
#[test]
fn a_slow_site_is_waited_for_as_long_as_the_browser_loads() {
    for (name, comes) in [("ways-slow", true), ("ways-never", false)] {
        let b = learned(name);
        let screen = b.screen.clone();
        *lock(&b.hands.4) = Some(Box::new(move || {
            screen.world().tree.elements.insert(0, control(Role::Button, "Stop", 9));
            let screen = screen.clone();
            thread::spawn(move || {
                if comes {
                    thread::sleep(crate::act::PAGE_COMES + Duration::from_millis(600));
                    screen.world().tree.elements = vec![in_page(Role::Heading, "Pasta", 0, "https://www.allrecipes.com/search?q=pasta")];
                }
            });
        }));
        let end = from_here(&b, "find pasta on allrecipes");
        if comes {
            assert!(end.text().contains("These are the results"), "{end:?}");
        }
        assert_eq!(kept(&b), one(if comes { 2 } else { 1 }, 0, false), "{name}: a slow site is no wrong address");
    }
}

#[test]
fn what_the_user_calls_wrong_is_not_used_again() {
    let b = learned("way-wrong");
    opens(&b, "https://www.allrecipes.com/search?q=pasta", "Pasta");
    from_here(&b, "find pasta on allrecipes");
    from_here(&b, "no, that was wrong");
    assert_eq!(kept(&b), one(2, 1, true));
}

#[test]
fn nothing_is_learned_when_nothing_is_to_be_kept() {
    for (name, switch) in [("way-off", true), ("way-no-history", false)] {
        let b = browser(name, "Allrecipes", site(HOME), &[&write(), FIND, &claims("Here they are.", "done")]);
        finds(&b, FOUND);
        agrees(&b);
        if switch {
            b.answers.settings.set(&SAVE_ACTIONS, &false).unwrap();
        } else {
            b.answers.settings.set(&KEEP_HISTORY, &KeepHistory::Never).unwrap();
        }
        from_here(&b, WISH);
        assert!(kept(&b).is_empty(), "{name}");
    }
}

#[test]
fn a_page_with_a_password_a_private_window_or_the_users_own_server_teaches_nothing() {
    let secret = [site(HOME), vec![in_page(Role::SecureField, "Password", 2, HOME)]].concat();
    assert!(kept(&searches_by_hand("way-password", FOUND, secret)).is_empty());
    let b = browser("way-private", "Allrecipes (Incognito)", site(HOME), &[&write(), FIND, &claims("Here they are.", "done")]);
    finds(&b, FOUND);
    agrees(&b);
    from_here(&b, WISH);
    assert!(kept(&b).is_empty());
    let b = browser("way-own", "Allrecipes", site(HOME), &[&write(), FIND, &claims("Here they are.", "done")]);
    finds(&b, FOUND);
    agrees(&b);
    let settings = b.answers.settings.clone();
    let outside = helios_models::Outside::new(
        helios_models::outside::Job::Search,
        Arc::new(helios_test::ScriptedServer::default()),
        "/x".into(),
        settings,
        Arc::new(helios_test::FakeSecrets::default()),
    );
    outside.set_address("https://www.allrecipes.com").unwrap();
    from_here(&b, WISH);
    assert!(kept(&b).is_empty());
}

#[test]
fn a_kind_found_there_three_times_goes_there_before_anything_saved() {
    let b = learned("way-kind");
    let way = crate::shortcuts::way(FOUND, "banana bread", WISH).unwrap();
    let all = Shortcuts::open(&b.folder.join("shortcuts.json"));
    all.worked(&way, Some("recipe"), 100, 2);
    all.worked(&way, Some("recipe"), 100, 3);
    let b = reopened(b);
    let asked = b.asked().len();
    opens(&b, "https://www.allrecipes.com/search?q=pasta", "Pasta");
    assert_eq!(from_here(&b, "find me a recipe for pasta"), done("These are the results for \"pasta\" on allrecipes.com."));
    assert_eq!((b.did(), b.asked().len()), (vec![PASTA.to_string()], asked));
    // Switched off, nothing is used.
    b.answers.settings.set(&SAVE_ACTIONS, &false).unwrap();
    from_here(&b, "find me a recipe for pasta");
    assert!(b.did().is_empty());
}

/// Whoever has done it by hand may have a saved action for the same words. The address is shorter.
#[test]
fn a_learned_way_goes_before_a_saved_action() {
    let press = r#"{"do":"press","keys":"cmd+t","times":1,"proof":"window"}"#;
    let saved = format!(
        r#"{{"version":1,"actions":[{{"wish":"search allrecipes for settings","app":"com.brave.Browser","name":"Brave Browser","host":"allrecipes.com","anywhere":true,"uses":2,"last":1,"failed":0,"steps":[{press}]}}]}}"#
    );
    for has_way in [false, true] {
        let b = browser("way-habit", "Allrecipes", site(HOME), &[&says("Done.")]);
        let file = b.folder.join("actions.json");
        fs::write(&file, &saved).unwrap();
        fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        let mut b = reopened(b);
        Arc::get_mut(&mut b.answers).expect("nothing runs yet").habits = Some(crate::Habits::open(&file));
        if has_way {
            let way = crate::shortcuts::way(FOUND, "banana bread", WISH).unwrap();
            Shortcuts::open(&b.folder.join("shortcuts.json")).worked(&way, None, 100, 1);
            b = reopened(b);
            opens(&b, "https://www.allrecipes.com/search?q=settings", "Settings");
        }
        from_here(&b, "search allrecipes for settings");
        let opened = b.did() == ["page https://www.allrecipes.com/search?q=settings"];
        let pressed = !b.input.log().is_empty();
        assert_eq!((opened, pressed), (has_way, !has_way), "{has_way}");
    }
}

const AGAIN: &str = "https://www.allrecipes.com/search?q=pasta";
const NO: &str = "You said no, so it was not done.";

fn file(b: &Bench) -> String {
    fs::read_to_string(b.folder.join("shortcuts.json")).unwrap()
}

/// Without a history a way may still be taken, and nothing about it is counted.
#[test]
fn without_a_history_a_way_is_taken_and_nothing_is_counted() {
    let b = learned("way-unkept");
    b.answers.settings.set(&KEEP_HISTORY, &KeepHistory::Never).unwrap();
    let before = file(&b);
    opens(&b, AGAIN, "Pasta");
    assert_eq!(from_here(&b, "find pasta on allrecipes"), done("These are the results for \"pasta\" on allrecipes.com."));
    assert_eq!((b.did(), file(&b)), (vec![PASTA.to_string()], before));
}

/// It is left alone for as long as the program runs, and not a byte about it is written.
#[test]
fn a_failure_where_nothing_may_be_kept_writes_nothing() {
    for (name, is_private) in [("way-unkept-error", false), ("way-shy-error", true)] {
        let b = learned(name);
        if is_private {
            b.screen.world().tree.window.as_mut().unwrap().title = "Pasta (Incognito)".into();
        } else {
            b.answers.settings.set(&KEEP_HISTORY, &KeepHistory::Never).unwrap();
        }
        let before = file(&b);
        opens(&b, AGAIN, "404 Page not found");
        from_here(&b, "find pasta on allrecipes");
        assert_eq!((b.did(), file(&b)), (vec![PASTA.to_string()], before.clone()), "{name}");
        from_here(&b, "find pasta on allrecipes");
        assert_eq!((b.did(), file(&b)), (vec![], before), "{name}: it is not tried again");
    }
}

/// The results never come, and what is there instead is in a private window.
#[test]
fn another_page_in_a_private_window_writes_nothing() {
    let b = learned("way-shy-elsewhere");
    b.screen.world().tree.window.as_mut().unwrap().title = "Allrecipes (Incognito)".into();
    let before = file(&b);
    opens(&b, HOME, "Allrecipes");
    from_here(&b, "find pasta on allrecipes");
    assert_eq!((b.did(), file(&b)), (vec![PASTA.to_string()], before.clone()));
    from_here(&b, "find pasta on allrecipes");
    assert_eq!((b.did(), file(&b)), (vec![], before), "it is not tried again");
}

/// A way taken in a private window is not kept in mind, so what is said about it afterwards writes nothing either.
#[test]
fn what_is_called_wrong_in_a_private_window_writes_nothing() {
    let b = learned("way-shy-wrong");
    b.screen.world().tree.window.as_mut().unwrap().title = "Pasta (Incognito)".into();
    let before = file(&b);
    opens(&b, AGAIN, "Pasta");
    from_here(&b, "find pasta on allrecipes");
    from_here(&b, "no, that was wrong");
    assert_eq!(file(&b), before);
}

/// What is left alone in memory is not written out with the next thing that is saved.
#[test]
fn what_is_only_left_alone_is_not_saved_later() {
    let b = learned("way-left");
    let all = Shortcuts::open(&b.folder.join("shortcuts.json"));
    let way = crate::shortcuts::way(FOUND, "banana bread", WISH).unwrap();
    all.leave(&way);
    assert!(all.usable().is_empty());
    all.worked(&crate::shortcuts::Way { host: "other.com".into(), ..way.clone() }, None, 1, 9);
    assert!(kept(&b).iter().all(|one| !one.3), "{:?}", kept(&b));
    all.worked(&way, None, 1, 10);
    assert_eq!(all.usable().len(), 2, "it has worked by hand again");
}

#[test]
fn nothing_is_counted_in_a_private_window() {
    let b = learned("way-shy");
    let before = file(&b);
    opens(&b, AGAIN, "Pasta");
    b.screen.world().tree.window.as_mut().unwrap().title = "Pasta (Incognito)".into();
    assert_eq!(from_here(&b, "find pasta on allrecipes"), done("These are the results for \"pasta\" on allrecipes.com."));
    assert_eq!((b.did(), file(&b)), (vec![PASTA.to_string()], before));
}

/// Whoever wants to be asked before every step is asked before a page is opened by the program, and a no ends it.
#[test]
fn a_page_is_asked_about_before_it_is_opened() {
    let b = learned("way-asks");
    b.approvals.ask_always_if(|| true);
    let (asked, before) = (b.asked().len(), file(&b));
    for wish in ["find pasta on allrecipes", "search wikipedia for tide pools", "open youtube"] {
        user_says(&b, 0, crate::Answer::No);
        assert_eq!(from_here(&b, wish), Phase::NotDone(NO.into()), "{wish}");
    }
    assert_eq!((b.did(), b.asked().len(), file(&b)), (vec![], asked, before));
    agrees(&b);
    opens(&b, AGAIN, "Pasta");
    assert_eq!(from_here(&b, "find pasta on allrecipes"), done("These are the results for \"pasta\" on allrecipes.com."));
    assert_eq!((b.did(), kept(&b)), (vec![PASTA.to_string()], one(2, 0, false)));
}

#[test]
fn a_stop_at_that_card_opens_nothing() {
    let b = learned("way-stopped");
    b.approvals.ask_always_if(|| true);
    let before = file(&b);
    let (approvals, signal) = (b.approvals.clone(), b.signal.clone());
    b.approvals.on_change(move || {
        if approvals.card().is_some() {
            let signal = signal.clone();
            thread::spawn(move || signal.trip(helios_core::StopReason::Hotkey));
        }
    });
    assert_eq!(from_here(&b, "find pasta on allrecipes"), Phase::Stopped);
    assert_eq!((b.did(), file(&b)), (vec![], before));
}

/// A check that they are no robot is no result, and it is the user's to pass.
#[test]
fn results_behind_a_check_are_waited_for_and_not_counted() {
    let b = learned("way-robot");
    let before = file(&b);
    opens(&b, AGAIN, "Pasta");
    let screen = b.screen.clone();
    let open = lock(&b.hands.4).take().unwrap();
    *lock(&b.hands.4) = Some(Box::new(move || {
        open();
        screen.world().tree.elements.push(in_page(Role::Checkbox, "I'm not a robot", 1, AGAIN));
    }));
    // The model goes on in the ordinary way, and there the program offers it to wait.
    b.engine.answers.lock().unwrap().push_back(r#"{"say":"","do":"wait_for_user"}"#.into());
    let phases = b.ask("find pasta on allrecipes");
    assert!(phases.iter().any(|phase| matches!(phase, Phase::Helper(words) if words.contains("robot"))), "{phases:?}");
    assert_eq!(file(&b), before);
}

/// The results had come, and the end said less than that: then the way was forgotten.
#[test]
fn results_that_have_come_are_learned_from_although_the_answer_says_less() {
    let less = claims("The results are still loading.", "not done");
    let b = browser("way-less", "Allrecipes", site(HOME), &[&write(), FIND, &less, &less, &less]);
    finds(&b, FOUND);
    agrees(&b);
    assert!(matches!(from_here(&b, WISH), Phase::Done(_) | Phase::NotDone(_)));
    assert_eq!(kept(&b), one(1, 0, false));
}
