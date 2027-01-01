//! Logins that the password manager of the user fills in, with a pretended manager and a pretended screen. No real vault is ever touched.
use super::waiting::*;
use super::*;
use crate::Answer;
use helios_actions::Combo;
use helios_platform::{App, AppId, Rect, State as Is, Vault};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

const FILLS: [&str; 4] = ["cmd down", "backslash down", "backslash up", "cmd up"];

fn page(elements: Vec<Element>) -> Vec<Element> {
    elements.into_iter().map(|element| Element { in_page: true, page: "https://bank.example/in".into(), ..element }).collect()
}

/// A browser at a sign-in, and beside it a manager, if one runs.
fn bank(name: &str, elements: Vec<Element>, is_on: bool, manager: Option<&str>) -> Bench {
    let mut b = browser(name, "Bank", elements, &[USE_BRAVE, WAIT, &claims("Here is your mail.", "not done")]);
    if let Some(id) = manager {
        let app = App { pid: 77, id: AppId(id.into()), name: "1Password".into() };
        b.screen.world().others.push(helios_test::Other { app, area: Rect::default(), window: None, elements: vec![] });
    }
    let hand = &mut Arc::get_mut(&mut b.answers).expect("nothing runs yet").screen.as_mut().unwrap().hand;
    hand.logins = crate::Logins::new(move || is_on, String::new);
    let (apps, logins) = (hand.apps.clone(), hand.logins.clone());
    hand.fingers.keep_back(move |keys| logins.keeps(&*apps, keys));
    b
}
const MANAGER: Option<&str> = Some("com.1password.1password");

/// Answers each card, and says what stood on it.
fn cards(b: &Bench, answer: Answer, before: impl Fn() + Send + Sync + 'static) -> Arc<Mutex<Vec<crate::Request>>> {
    let (approvals, seen, before) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])), Arc::new(before));
    let notes = seen.clone();
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        if let crate::Asks::Approval(request) = &card.asks {
            lock(&notes).push(request.clone());
        }
        let (approvals, answer, before) = (approvals.clone(), answer.clone(), before.clone());
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(50));
            before();
            approvals.answer(card.number, answer);
        });
    });
    seen
}
/// The window belongs to another app.
fn becomes(b: &Bench, id: &str) -> App {
    let mut world = b.screen.world();
    let app = App { id: AppId(id.into()), name: "Chat".into(), ..world.tree.app.clone() };
    (world.tree.app, world.front) = (app.clone(), app.clone());
    app
}
fn keys(b: &Bench) -> Vec<String> {
    b.input.log().into_iter().filter(|line| !line.starts_with("move")).collect()
}

#[test]
fn a_yes_presses_the_shortcut_of_the_manager_once_and_then_it_waits_as_ever() {
    let b = bank("login-yes", page(sign_in()), true, MANAGER);
    let seen = cards(&b, Answer::Once, || ());
    let end = waits(&b, |user| {
        thread::sleep(Duration::from_millis(300));
        user.shows(vec![Element { in_page: true, page: "https://bank.example/home".into(), ..control(Role::Button, "Accounts", 4) }]);
    });
    assert!(end.text().contains("Here is your mail."), "{end:?}");
    assert_eq!(keys(&b), FILLS, "once, however long it waits");
    let seen = lock(&seen);
    let [card] = &seen[..] else { panic!("{seen:?}") };
    assert_eq!((card.title().as_str(), card.host.as_deref(), card.app_name.as_str()), ("Fill in your login?", Some("bank.example"), "Brave Browser"));
    assert!(card.facts.iter().any(|fact| fact.value == "1Password") && card.takes_a_hand() && card.is_login() && card.for_task().is_none(), "{card:?}");
    assert!(b.asked().iter().all(|asked| !asked.to_lowercase().contains("1password")), "no model hears of it");
}

#[test]
fn it_is_offered_only_when_switched_on_with_a_manager_that_runs_and_at_a_sign_in() {
    let two = vec![control(Role::SecureField, "Password", 1), control(Role::SecureField, "Repeat it", 2)];
    let new = vec![control(Role::SecureField, "Choose a password", 1), control(Role::Button, "Sign up", 2)];
    let code = vec![control(Role::Field, "Verification code", 1)];
    for (name, elements, is_on, manager) in [
        ("login-off", page(sign_in()), false, MANAGER),
        ("login-none", page(sign_in()), true, None),
        ("login-other", page(sign_in()), true, Some("com.example.1password")),
        ("login-two", page(two), true, MANAGER),
        ("login-new", page(new), true, MANAGER),
        ("login-code", page(code), true, MANAGER),
        ("login-http", sign_in().into_iter().map(|one| Element { in_page: true, page: "http://bank.example/in".into(), ..one }).collect(), true, MANAGER),
    ] {
        let b = bank(name, elements, is_on, manager);
        let seen = cards(&b, Answer::Once, || ());
        gave_up(&waits(&b, |_| ()));
        assert!(lock(&seen).is_empty() && keys(&b).is_empty(), "{name}");
    }
}

/// A site that was made an app of its own is a page like any other, whatever the app is called. So is an app that shows a page in its window.
#[test]
fn a_page_in_an_app_has_to_be_as_safe_as_one_in_a_browser() {
    for app in ["com.google.Chrome.app.abcdefgh", "com.apple.Safari.WebApp.1234", "com.example.notes"] {
        for (address, is_offered) in [("https://bank.example/in", true), ("http://bank.example/in", false), ("", false)] {
            let elements = sign_in().into_iter().map(|one| Element { in_page: true, page: address.into(), ..one }).collect();
            let b = bank("login-webapp", elements, true, MANAGER);
            let shown = becomes(&b, app);
            let hand = b.answers.screen.as_ref().unwrap().hand.clone();
            let scene = hand.read(&shown).unwrap();
            let login = hand.logins.here(&*hand.apps, &scene);
            assert_eq!(login.is_some(), is_offered, "{app} {address}");
            if let Some(login) = login {
                let card = login.request(&helios_core::id::TaskId::new(), &scene);
                assert_eq!((card.in_web_page, card.host.as_deref()), (true, Some("bank.example")), "{app}");
            }
        }
    }
}

/// A page can hold the field of another site in a frame. The card would name the one, and the password would go to the other.
#[test]
fn a_field_from_another_site_in_the_page_is_not_filled_in() {
    let framed = |field: &str| {
        let mut all = page(vec![control(Role::Heading, "Welcome", 0), control(Role::SecureField, "Password", 1)]);
        all[1].page = field.into();
        all
    };
    for (name, field, is_offered) in [
        ("login-frame", "https://evil.example/in", false),
        ("login-frame-below", "https://bank.example.evil.example/in", false),
        ("login-frame-plain", "http://bank.example/in", false),
        ("login-frame-unknown", "", false),
        ("login-frame-same", "https://bank.example/frame", true),
    ] {
        let b = bank(name, framed(field), true, MANAGER);
        let seen = cards(&b, Answer::Once, || ());
        waits(&b, |_| ());
        assert_eq!((lock(&seen).len(), keys(&b).is_empty()), (usize::from(is_offered), !is_offered), "{name}");
    }
    // What could not be read for certain is no ground to stand on.
    let mut unsure = page(sign_in());
    unsure[1].is_sure = false;
    let b = bank("login-unsure-field", unsure, true, MANAGER);
    let seen = cards(&b, Answer::Once, || ());
    waits(&b, |_| ());
    assert!(lock(&seen).is_empty());
}

/// An app without pages has no address to tell two sign-ins apart. There the window has to be the very same one.
#[test]
fn another_window_of_an_ordinary_app_gets_no_key() {
    for (name, is_changed) in [("login-app", false), ("login-app-window", true)] {
        let b = bank(name, sign_in(), true, MANAGER);
        let app = becomes(&b, "com.example.chat");
        let hand = b.answers.screen.as_ref().unwrap().hand.clone();
        let scene = hand.read(&app).unwrap();
        let login = hand.logins.here(&*hand.apps, &scene).expect("an app can ask for a password too");
        let card = login.request(&helios_core::id::TaskId::new(), &scene);
        let title = scene.tree.window.as_ref().unwrap().title.clone();
        assert!(!title.is_empty() && card.facts.iter().any(|fact| fact.name == "Window" && fact.value == title), "{card:?}");
        b.screen.world().window_mark += u64::from(is_changed);
        assert_eq!((login.fill(&hand, &app, |_| true), keys(&b).is_empty()), (!is_changed, is_changed), "{name}");
    }
}

#[test]
fn a_no_is_the_ordinary_wait_and_it_is_not_asked_again() {
    let b = bank("login-no", page(sign_in()), true, MANAGER);
    let seen = cards(&b, Answer::No, || ());
    gave_up(&waits(&b, |_| ()));
    assert_eq!((lock(&seen).len(), keys(&b)), (1, vec![]));
}

/// Between the question and the yes the page can have become another one.
#[test]
fn what_is_no_longer_the_same_sign_in_gets_no_key() {
    type Change = fn(&mut helios_test::World);
    let changes: [(&str, Change); 7] = [
        ("login-field", |world| world.tree.elements[1].page = "https://evil.example/in".into()),
        ("login-page", |world| world.tree.elements.iter_mut().for_each(|one| one.page = "https://evil.example/in".into())),
        ("login-window", |world| world.window_mark += 1),
        ("login-gone", |world| world.tree.elements.retain(|one| one.role != Role::SecureField)),
        ("login-vault", |world| world.vault = Vault::InFront),
        ("login-unsure", |world| world.vault = Vault::Unknown),
        ("login-manager", |world| world.others.clear()),
    ];
    for (name, change) in changes {
        let b = bank(name, page(sign_in()), true, MANAGER);
        let screen = b.screen.clone();
        let seen = cards(&b, Answer::Once, move || change(&mut screen.world()));
        waits(&b, |_| ());
        assert_eq!((lock(&seen).len(), keys(&b)), (1, vec![]), "{name}");
    }
}

/// A manager puts a small button of its own into the field, which is a frame of it in the page.
#[test]
fn the_button_of_the_manager_in_the_field_is_no_open_vault() {
    let b = bank("login-button", page(sign_in()), true, MANAGER);
    b.screen.world().vault = Vault::NoPicture;
    cards(&b, Answer::Once, || ());
    waits(&b, |_| ());
    assert_eq!(keys(&b), FILLS);
}

#[test]
fn a_stop_at_the_card_presses_nothing() {
    let b = bank("login-stop", page(sign_in()), true, MANAGER);
    let signal = b.signal.clone();
    cards(&b, Answer::Once, move || signal.trip(helios_core::StopReason::Button));
    let task = NewTask { starting_app: Some(b.screen.world().tree.app.clone()), ..NewTask::new("read my new mail") };
    let last = Mutex::new(None);
    b.answers.run(task, b.signal.token(), &|phase| *lock(&last) = Some(phase));
    assert_eq!((lock(&last).clone(), keys(&b)), (Some(Phase::Stopped), vec![]));
}

/// With full autonomy a card is still shown: nothing fills in a password by itself.
#[test]
fn full_autonomy_asks_as_well() {
    let b = bank("login-free", page(sign_in()), true, MANAGER);
    b.approvals.free_if(|| true);
    let seen = cards(&b, Answer::No, || ());
    waits(&b, |_| ());
    assert_eq!((lock(&seen).len(), keys(&b)), (1, vec![]));
}

/// Whoever else presses keys gets a refusal for this one: a model, a saved action, another program, a game.
#[test]
fn nobody_else_can_press_the_shortcut() {
    let b = bank("login-kept", page(sign_in()), false, MANAGER);
    let hand = b.answers.screen.as_ref().unwrap().hand.clone();
    for (keys, is_kept) in [("cmd+backslash", true), ("cmd+shift+backslash", false), ("cmd+s", false)] {
        let told = hand.fingers.press(&Combo::parse(keys).unwrap(), 1, hand.arbiter.epoch());
        assert_eq!(told.err().map(|problem| problem.code), is_kept.then_some(ErrorCode::BlockedByRule), "{keys}");
    }
    b.screen.world().others.clear();
    assert!(hand.fingers.press(&Combo::parse("cmd+backslash").unwrap(), 1, hand.arbiter.epoch()).is_ok(), "without a manager it is a key like any other");
}

/// The shortcut can be changed in the manager, and then in Helios. What makes no sense is the usual one.
#[test]
fn another_shortcut_can_be_named() {
    let b = bank("login-keys", page(sign_in()), true, MANAGER);
    let apps = b.answers.screen.as_ref().unwrap().hand.apps.clone();
    for (named, wanted) in [("", "cmd+backslash"), ("ctrl+opt+p", "ctrl+opt+p"), ("p", "cmd+backslash"), ("nonsense", "cmd+backslash")] {
        for is_on in [true, false] {
            let logins = crate::Logins::new(move || is_on, move || named.into());
            assert!(logins.keeps(&*apps, &Combo::parse(wanted).unwrap()), "{named}, also while Helios fills in nothing");
        }
    }
}

/// The user takes the keyboard back at once if the page belongs to an app that is no longer in front.
#[test]
fn the_key_goes_only_to_the_app_of_the_sign_in() {
    let b = bank("login-front", page(sign_in()), true, MANAGER);
    let was_front = Arc::new(AtomicBool::new(false));
    let (screen, seen) = (b.screen.clone(), was_front.clone());
    // Another app jumps in front the moment the browser is brought back.
    b.screen.world().on_press.push((
        "front".into(),
        Box::new(move |world| {
            world.front = App { pid: 99, id: AppId("com.example.chat".into()), name: "Chat".into() };
            seen.store(true, SeqCst);
        }),
    ));
    drop(screen);
    cards(&b, Answer::Once, || ());
    waits(&b, |_| ());
    assert!(was_front.load(SeqCst) && keys(&b).is_empty(), "{:?}", keys(&b));
}

#[test]
fn a_greyed_out_field_is_no_sign_in() {
    let grey = vec![Element { states: vec![Is::Disabled], ..control(Role::SecureField, "Password", 1) }, control(Role::Field, "Security code", 2)];
    let b = bank("login-grey", page(grey), true, MANAGER);
    let seen = cards(&b, Answer::Once, || ());
    gave_up(&waits(&b, |_| ()));
    assert!(lock(&seen).is_empty());
}
