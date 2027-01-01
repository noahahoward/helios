//! Waiting for the user at a sign-in, with a pretended screen.
use super::*;
use crate::needs_user::{Need, needed};
use helios_platform::{Action, Rect, State as Is};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

pub(super) const WAIT: &str = r#"{"say":"","do":"wait_for_user"}"#;

/// As a browser tells it: these stand in the page.
fn paged(elements: Vec<Element>) -> Vec<Element> {
    elements.into_iter().map(|element| Element { in_page: true, ..element }).collect()
}
pub(super) fn sign_in() -> Vec<Element> {
    vec![control(Role::Field, "Email", 0), control(Role::SecureField, "Password", 1), control(Role::Button, "Sign in", 2)]
}
fn inbox() -> Vec<Element> {
    vec![control(Role::Button, "Compose", 0), control(Role::Button, "Refresh", 1)]
}
/// A moment after the task has begun to wait, the user does this.
fn the_user(b: &Bench, does: impl FnOnce(&Bench2) + Send + 'static) -> Arc<Mutex<Vec<Phase>>> {
    let phases = Arc::new(Mutex::new(vec![]));
    let (input, answers, screen, seen) = (b.input.clone(), b.answers.clone(), b.screen.clone(), phases.clone());
    thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(5);
        while !lock(&seen).iter().any(|phase| matches!(phase, Phase::Helper(_))) && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(60));
        does(&Bench2 { input, answers, screen });
    });
    phases
}
pub(super) struct Bench2 {
    input: Arc<FakeInput>,
    answers: Arc<Answers>,
    screen: Arc<helios_test::FakeScreen>,
}
impl Bench2 {
    pub(super) fn shows(&self, elements: Vec<Element>) {
        self.screen.world().tree.elements = elements;
    }
    pub(super) fn says(&self, words: &str) {
        assert!(self.answers.add(NewTask::new(words)).is_none(), "{words}");
    }
}
/// The task runs while the user does their part. Says how it ended.
pub(super) fn waits(b: &Bench, does: impl FnOnce(&Bench2) + Send + 'static) -> Phase {
    let phases = the_user(b, does);
    let task = NewTask { starting_app: Some(b.screen.world().tree.app.clone()), ..NewTask::new("read my new mail") };
    b.answers.run(task, b.signal.token(), &|phase| lock(&phases).push(phase));
    let all = lock(&phases);
    assert!(all.iter().any(|phase| matches!(phase, Phase::Helper(words) if words.ends_with("I will go on when you are done."))), "{all:?}");
    all.last().unwrap().clone()
}
fn waiting(name: &str, elements: Vec<Element>) -> Bench {
    Bench::new(name, elements, &[USE, WAIT, &claims("Here is your mail.", "not done")])
}
pub(super) fn gave_up(end: &Phase) {
    assert!(matches!(end, Phase::NotDone(text) if text.contains("waited")), "{end:?}");
}
fn went_on(b: &Bench, end: &Phase) {
    assert!(end.text().contains("Here is your mail."), "{end:?}");
    assert!(b.asked()[2].contains("has done their part"), "{}", b.asked()[2]);
}

/// "I cannot see your mail, the page wants a code." It was right about that, and then it has to wait, and not to leave the user alone with it.
#[test]
fn a_model_that_gives_up_at_a_sign_in_waits_there_all_the_same() {
    let cannot = claims("I cannot see your mail. The page asks for your password.", "not done");
    for claim in ["not done", "nothing"] {
        let cannot = cannot.replace("\"not done\"", &format!("\"{claim}\""));
        let b = Bench::new("wait-gives-up", sign_in(), &[USE, &cannot, &claims("Here is your mail.", "nothing")]);
        let end = waits(&b, |user| user.shows(inbox()));
        went_on(&b, &end);
    }
    // A plain answer about such a page is an answer.
    let b = Bench::new("wait-plain", sign_in(), &[USE, &claims("It is a page to sign in.", "nothing")]);
    assert_eq!(b.last("what is this page?"), Phase::Done("It is a page to sign in.".into()));
}

#[test]
fn goes_on_by_itself_once_the_sign_in_is_gone_and_presses_nothing() {
    let b = waiting("wait-signed-in", sign_in());
    // What they type while it waits, and then the page they get.
    let end = waits(&b, |user| {
        user.screen.world().find("Email").unwrap().value = Some("kowalski-typed".into());
        user.shows(inbox());
    });
    went_on(&b, &end);
    assert!(b.screen.log().is_empty() && b.input.log().is_empty(), "nothing is pressed");
    assert!(b.asked().iter().all(|asked| !asked.contains("kowalski-typed")));
    assert!(b.asked()[1].contains("wait_for_user"), "offered at a sign-in: {}", b.asked()[1]);
}

#[test]
fn an_ordinary_window_offers_no_wait() {
    let b = Bench::new("wait-not", bold(), &[USE, &says("Nothing.")]);
    b.ask("read my new mail");
    assert!(b.asked().iter().all(|asked| !asked.contains("wait_for_user")), "{}", b.asked()[1]);
}

#[test]
fn a_model_that_asks_for_it_anyway_does_not_wait() {
    let b = Bench::new("wait-uncalled", bold(), &[USE, WAIT, &says("Nothing.")]);
    let waited = AtomicBool::new(false);
    let task = NewTask { starting_app: Some(b.screen.world().tree.app.clone()), ..NewTask::new("read my new mail") };
    b.answers.run(task, b.signal.token(), &|phase| {
        waited.fetch_or(matches!(&phase, Phase::Helper(words) if words.contains("go on when")), SeqCst);
    });
    assert!(!waited.load(SeqCst));
}

#[test]
fn a_field_that_is_only_out_of_sight_is_not_done() {
    let b = waiting("wait-scrolled", sign_in());
    gave_up(&waits(&b, |user| {
        let mut elements = sign_in();
        elements[1].visible = None;
        user.shows(elements);
    }));
}

#[test]
fn a_window_that_cannot_be_read_is_not_done() {
    let b = waiting("wait-unreadable", sign_in());
    gave_up(&waits(&b, |user| {
        let mut world = user.screen.world();
        world.tree.elements = inbox();
        world.hangs = usize::MAX;
    }));
}

#[test]
fn nor_is_the_page_that_asks_for_the_code() {
    let b = waiting("wait-code", sign_in());
    gave_up(&waits(&b, |user| user.shows(vec![control(Role::Field, "Verification code", 0)])));
}

#[test]
fn nor_another_tab_in_which_the_user_looks_for_the_code() {
    let tab = |label: &str, place, is_on: bool| Element { states: if is_on { vec![Is::Selected] } else { vec![] }, ..control(Role::Tab, label, place) };
    let page = Element { in_page: true, page: "https://bank.example/in".into(), ..control(Role::SecureField, "Password", 3) };
    let b = browser("wait-tab", "Bank", vec![tab("Bank", 0, true), tab("Mail", 1, false), page], &[USE_BRAVE, WAIT, &claims("Here is your mail.", "not done")]);
    gave_up(&waits(&b, move |user| {
        let mail = Element { in_page: true, page: "https://mail.example/".into(), ..control(Role::Button, "Compose", 4) };
        user.shows(vec![tab("Bank", 0, false), tab("Mail", 1, true), mail]);
    }));
}

/// The user leaves the mail open, which moves the sign-in's tab, then comes back and signs in.
#[test]
fn goes_on_after_the_user_has_been_in_another_tab_and_come_back() {
    let tab = |label: &str, place, is_on: bool| Element { states: if is_on { vec![Is::Selected] } else { vec![] }, ..control(Role::Tab, label, place) };
    let page = |element: Element, url: &str| Element { in_page: true, page: url.into(), ..element };
    let bank = move || page(control(Role::SecureField, "Password", 3), "https://bank.example/in");
    let b = browser("wait-back", "Bank", vec![tab("Bank", 0, true), bank()], &[USE_BRAVE, WAIT, &claims("Here is your mail.", "nothing")]);
    let end = waits(&b, move |user| {
        user.shows(vec![tab("Mail", 0, true), tab("Bank", 1, false), page(control(Role::Button, "Compose", 4), "https://mail.example/")]);
        thread::sleep(Duration::from_millis(100));
        user.shows(vec![tab("Mail", 0, false), tab("Bank", 1, true), bank()]);
        thread::sleep(Duration::from_millis(100));
        user.shows(vec![tab("Mail", 0, false), tab("Bank", 1, true), page(control(Role::Button, "Accounts", 4), "https://bank.example/home")]);
    });
    assert!(end.text().contains("Here is your mail."), "{end:?}");
}

/// A large page is never read to the end. Only on the page of the sign-in itself does that say something.
#[test]
fn a_large_page_after_the_sign_in_is_done_but_not_a_cut_off_sign_in_page() {
    for (name, url, is_done) in [("wait-large", "https://bank.example/home", true), ("wait-cut", "https://bank.example/in", false)] {
        let page = |element: Element, url: &str| Element { in_page: true, page: url.into(), ..element };
        let sign_in = page(control(Role::SecureField, "Password", 3), "https://bank.example/in");
        let b = browser(name, "Bank", vec![sign_in], &[USE_BRAVE, WAIT, &claims("Here is your mail.", "nothing")]);
        let end = waits(&b, move |user| {
            user.screen.world().tree.truncated = true;
            user.shows(vec![page(control(Role::Button, "Accounts", 4), url)]);
        });
        assert_eq!(end.text().contains("Here is your mail."), is_done, "{name}: {end:?}");
    }
}

#[test]
fn what_the_user_does_while_it_waits_is_no_taking_over() {
    let mut b = waiting("wait-hands", sign_in());
    let fingers = Arc::new(helios_fast::Fingers::new(b.input.clone(), b.arbiter.clone()));
    let takeover = helios_fast::Takeover::new(b.input.clone(), fingers, b.arbiter.clone(), || true);
    Arc::get_mut(&mut b.answers).expect("nothing runs yet").screen.as_mut().unwrap().takeover = Some(Arc::new(takeover));
    let arbiter = b.arbiter.clone();
    let end = waits(&b, move |user| {
        thread::sleep(Duration::from_millis(400));
        user.input.user_does(helios_platform::UserEvents { buttons: 1, keys: 5, ..Default::default() });
        thread::sleep(Duration::from_millis(150));
        assert_eq!(arbiter.current(), None);
        user.shows(inbox());
    });
    went_on(&b, &end);
}

#[test]
fn the_user_can_say_never_mind() {
    let b = waiting("wait-never", sign_in());
    let end = waits(&b, |user| user.says("never mind"));
    assert!(matches!(&end, Phase::NotDone(text) if text.contains("stopped waiting")), "{end:?}");
    assert_eq!(b.asked().len(), 2, "the model is not asked again");
}

/// A step before that has worked does not keep a plan from seeing that only the user may go on.
#[test]
fn a_plan_that_has_come_to_a_sign_in_by_its_own_click_waits_too() {
    let plan = in_one_go("Opening your mail.", &[r#"{"do":"click","label":"Refresh"}"#], "look");
    let b = plans("wait-plan-click", paged(inbox()), &[&plan, WAIT, &claims("Here is your mail.", "nothing")]);
    let approvals = b.approvals.clone();
    b.approvals.on_change(move || {
        if let Some(card) = approvals.card() {
            let approvals = approvals.clone();
            thread::spawn(move || {
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(50));
                approvals.answer(card.number, crate::Answer::Once);
            });
        }
    });
    b.screen.world().on_press.push(("Refresh".into(), Box::new(|world| world.tree.elements = paged(sign_in()))));
    let end = waits(&b, |user| user.shows(paged(inbox())));
    assert!(end.text().contains("Here is your mail."), "{end:?}");
}

/// Also while half a code stands there. None of it is read to anybody.
#[test]
fn go_on_goes_on_and_what_was_typed_is_not_read() {
    for words in ["go on", "Done."] {
        let b = waiting("wait-go-on", vec![control(Role::Field, "Email", 0), control(Role::SecureField, "Password", 1)]);
        let end = waits(&b, move |user| {
            user.screen.world().find("Email").unwrap().value = Some("kowalski-typed".into());
            user.says(words);
        });
        went_on(&b, &end);
        assert!(b.asked().iter().all(|asked| !asked.contains("kowalski-typed")), "{}", b.asked()[2]);
    }
}

#[test]
fn go_on_can_also_come_from_the_button_or_the_voice() {
    let b = waiting("wait-button", sign_in());
    let end = waits(&b, |user| user.answers.go_on());
    went_on(&b, &end);
}

#[test]
fn a_stop_ends_the_wait() {
    let b = waiting("wait-stop", sign_in());
    let signal = b.signal.clone();
    assert_eq!(waits(&b, move |_| signal.trip(helios_core::StopReason::Voice)), Phase::Stopped);
}

/// The plan made in one go cannot type a password. The slower way that follows can wait for it.
#[test]
fn a_plan_that_meets_a_sign_in_waits_too() {
    let plan = in_one_go("Signed in.", &[r#"{"do":"type","into":"Password","text":"x"}"#], "done");
    let b = plans("wait-plan", paged(sign_in()), &[&plan, WAIT, &claims("Here is your mail.", "nothing")]);
    let end = waits(&b, |user| user.shows(paged(inbox())));
    assert!(end.text().contains("Here is your mail."), "{end:?}");
}

/// The next task sits down anew, and half a code and the name still stand there.
#[test]
fn no_later_task_reads_what_was_typed_at_the_sign_in() {
    let code = vec![control(Role::Field, "Email", 0), control(Role::Field, "Verification code", 1)];
    let plan = in_one_go("Done.", &[], "done");
    let first = in_one_go("Signed in.", &[r#"{"do":"type","into":"Verification code","text":"x"}"#], "done");
    for (name, plans_ahead) in [("wait-later", false), ("wait-later-plan", true)] {
        let script: &[&str] = if plans_ahead { &[&first, WAIT, &plan] } else { &[USE_BRAVE, WAIT, USE_BRAVE, &claims("Nothing.", "nothing")] };
        let b = if plans_ahead { plans(name, paged(code.clone()), script) } else { browser(name, "Bank", paged(code.clone()), script) };
        waits(&b, |user| {
            user.screen.world().find("Email").unwrap().value = Some("kowalski-typed".into());
            user.screen.world().find("Verification code").unwrap().value = Some("482913".into());
            user.says("never mind");
        });
        let before = b.asked().len();
        from_here(&b, "what is there?");
        let later = b.asked().split_off(before);
        assert!(!later.is_empty() && later.iter().all(|asked| !asked.contains("482913") && !asked.contains("kowalski-typed")), "{name}: {later:?}");
    }
}

/// Whether the last picture the model was told of is one of the whole screen, if it was told of any.
fn pictured(asked: &str) -> Option<bool> {
    let (whole, one) = (asked.rfind("shows the whole screen as it is"), asked.rfind("shows this window as it is"));
    (whole.is_some() || one.is_some()).then(|| whole > one)
}
/// One that sees, with these in front.
fn seeing(name: &str, elements: Vec<Element>, script: &[&str]) -> (Bench, Arc<helios_test::FakeFeed>) {
    let (feed, permissions) = (helios_test::FakeFeed::new(), helios_test::FakePermissions::default());
    permissions.set(|granted| granted.screen = true);
    let (gives, allows) = (feed.clone(), Arc::new(permissions.clone()));
    let eyes = |arbiter: &Arbiter, signal: &StopSignal| Some(crate::Eyes::new(gives, allows, arbiter, signal));
    (Bench::allowed(permissions, name, elements, script, Some("/v".into()), eyes), feed)
}

/// The sign-in may lie behind the window that is in front by then, and a picture of the screen would show it.
#[test]
fn after_a_wait_the_task_gets_pictures_of_its_window_only_and_the_next_task_as_before() {
    let done = &claims("Nothing.", "nothing");
    let (b, _feed) = seeing("wait-picture", sign_in(), &[USE, WAIT, done, USE, done]);
    waits(&b, |user| user.shows(inbox()));
    assert_eq!(pictured(&b.asked()[1]), Some(true), "nothing changes before the wait");
    assert_eq!(pictured(&b.asked()[2]), Some(false), "{}", b.asked()[2]);
    from_here(&b, "what is there?");
    assert_eq!(pictured(b.asked().last().unwrap()), Some(true));
}

/// The window with the sign-in is still there, and the next task may work beside it.
#[test]
fn a_later_task_gets_no_picture_of_the_whole_screen_while_the_sign_in_may_still_be_there() {
    let done = &claims("Nothing.", "nothing");
    let (b, _feed) = seeing("wait-other-app", sign_in(), &[USE, WAIT, done, done]);
    waits(&b, |user| user.says("never mind"));
    let mut world = b.screen.world();
    let frame = Rect::new(500.0, 100.0, 200.0, 200.0);
    let app = helios_platform::App { pid: 40, id: AppId("com.apple.Notes".into()), name: "Notes".into() };
    let theirs = std::mem::replace(&mut world.tree.app, app);
    world.others = vec![helios_test::Other { app: theirs, area: frame, window: None, elements: vec![] }];
    (world.window_mark, world.tree.elements) = (2, inbox());
    drop(world);
    from_here(&b, "what is there?");
    assert_eq!(pictured(b.asked().last().unwrap()), Some(false), "{}", b.asked().last().unwrap());
    b.screen.world().others.clear(); // the other app has quit
    from_here(&b, "and now?");
    assert_eq!(pictured(b.asked().last().unwrap()), Some(true), "{}", b.asked().last().unwrap());
}

/// A sheet is read in place of its window, and says nothing of what lies behind it.
#[test]
fn a_closed_window_stays_closed_behind_a_sheet() {
    let b = Bench::new("closed-sheet", vec![control(Role::Field, "Verification code", 0)], &[]);
    let hand = &b.answers.screen.as_ref().unwrap().hand;
    let app = b.screen.world().tree.app.clone();
    b.screen.world().find("Verification code").unwrap().value = Some("482913".into());
    assert!(hand.read(&app).unwrap().is_closed);
    let sheet = vec![control(Role::Button, "Cancel", 0), control(Role::Button, "OK", 1)];
    let mut world = b.screen.world();
    (world.tree.elements, world.tree.skipped) = (sheet, true);
    drop(world);
    assert!(hand.read(&app).unwrap().is_closed);
    b.screen.world().tree.skipped = false;
    assert!(!hand.read(&app).unwrap().is_closed, "all of the window has been read again");
}

#[test]
fn a_code_typed_while_the_picture_is_made_leaves_no_picture() {
    let (b, feed) = seeing("closed-late", vec![control(Role::Field, "Verification code", 0)], &[USE, &claims("Nothing.", "nothing")]);
    let screen = b.screen.clone();
    feed.before_look(1, move || screen.world().find("Verification code").unwrap().value = Some("482913".into()));
    b.ask("what is there?");
    assert_eq!(pictured(&b.asked()[1]), None, "{}", b.asked()[1]);
    none_says(&b, "482913");
}

#[test]
fn knows_what_only_the_user_may_do() {
    let field = |label: &str| vec![control(Role::Field, label, 0)];
    let page = |role, label: &str| vec![Element { in_page: true, ..control(role, label, 0) }];
    assert_eq!(needed(&sign_in()), Some(Need::Password));
    assert_eq!(needed(&field("Password")), Some(Need::Password), "shown with the eye button");
    for label in ["Verification code", "Enter the 6-digit code", "One-time code", "Security code (CVC)", "OTP"] {
        assert_eq!(needed(&field(label)), Some(Need::Code), "{label}");
    }
    let named = Element { identifier: Some("one-time-code".into()), ..control(Role::Field, "", 0) };
    assert_eq!(needed(&[named]), Some(Need::Code));
    for (role, label) in [
        (Role::Checkbox, "I'm not a robot"),
        (Role::Heading, "Verify you are human"),
        (Role::Group, "Widget containing a Cloudflare security challenge"),
        (Role::Area, "recaptcha challenge expires in two minutes"),
    ] {
        assert_eq!(needed(&page(role, label)), Some(Need::Robot), "{label}");
    }
    for label in [
        "One-time amount",
        "One-time payment",
        "Make a one time donation",
        "Promo code",
        "ZIP code",
        "Enter your 5-digit ZIP code",
        "Country code",
        "Area code",
        "Search",
        "Pin to top",
        "Secret Santa name",
    ] {
        assert_eq!(needed(&field(label)), None, "{label}");
    }
    for (role, label) in [
        (Role::Heading, "CAPTCHA"),
        (Role::Heading, "reCAPTCHA - how robots are told from people"),
        (Role::Area, "reCAPTCHA"),
        (Role::Link, "I'm not a robot: the history of a checkbox"),
        (Role::Text, "Verify you are human"),
        (Role::Button, "Change password"),
        (Role::Heading, "Forgot your password?"),
    ] {
        assert_eq!(needed(&page(role, label)), None, "{label}");
    }
    let search = Element { is_search: true, ..control(Role::Field, "Search passwords", 0) };
    let ticked = Element { states: vec![Is::On], ..page(Role::Checkbox, "I'm not a robot").remove(0) };
    let off = Element { states: vec![Is::Disabled], ..control(Role::SecureField, "Password", 0) };
    let unseen = Element { visible: None, ..control(Role::SecureField, "Password", 0) };
    for one in [search, ticked, off, unseen] {
        assert_eq!(needed(std::slice::from_ref(&one)), None, "{}", one.label);
    }
}

const CLOSED: &str = "A sign-in is open in this app. Only the user can go on there.";

/// A row is named after what stands in it, and a title may say the code too.
fn code_in_a_row() -> Vec<Element> {
    let row = Element { names: vec!["482913 is your code".into()], actions: vec![Action::Press], ..control(Role::Row, "Code 482913", 0) };
    let field = Element { value: Some("482913".into()), depth: 1, ..control(Role::Field, "Verification code", 1) };
    vec![row, field, control(Role::Button, "Next", 2)]
}
fn none_says(b: &Bench, secret: &str) {
    for asked in b.asked() {
        assert!(!asked.contains(secret), "{}", &asked[asked.find(secret).unwrap_or(0).saturating_sub(300)..]);
    }
}

/// Nothing of the window is told, and nothing but the wait and an answer is there to choose.
#[test]
fn a_filled_field_for_a_secret_closes_its_whole_window() {
    let b = Bench::new("closed-row", code_in_a_row(), &[USE, &claims("Nothing.", "nothing")]);
    b.screen.world().tree.window.as_mut().unwrap().title = "482913 is your code".into();
    b.ask("press the row with the code");
    none_says(&b, "482913");
    let asked = &b.asked()[1];
    assert!(asked.contains(CLOSED) && asked.contains("wait_for_user") && !asked.contains("button \\\"Next"), "{asked}");
    assert!(!asked.contains(r#"click ::="#) && !asked.contains(r#"\"click\\\"\""#), "{asked}");
}

/// The code comes between what the model has seen and what it does next.
#[test]
fn a_code_that_is_typed_meanwhile_is_not_told() {
    let empty = || vec![control(Role::Field, "Verification code", 1), control(Role::Button, "Next", 2)];
    let press = r#"{"say":"","do":"click","label":"Next","on":"e2","expect":""}"#;
    let b = Bench::new("closed-meanwhile", empty(), &[USE, press, &claims("Nothing.", "nothing")]);
    b.screen.on_press("Next", |world| {
        world.find("Verification code").unwrap().value = Some("482913".into());
        world.tree.window.as_mut().unwrap().title = "482913 is your code".into();
    });
    b.ask("press next");
    none_says(&b, "482913");
    assert!(b.asked()[2].contains(CLOSED), "{}", b.asked()[2]);
}

/// A page that is read as a whole is the same window.
#[test]
fn a_closed_window_gives_no_page_text() {
    let b = browser("closed-page", "Bank", paged(code_in_a_row()), &[]);
    b.screen.world().says = "Your code is 482913.".into();
    let hand = &b.answers.screen.as_ref().unwrap().hand;
    let app = b.screen.world().tree.app.clone();
    assert_eq!(hand.page_text(&app, b.signal.token()).unwrap().trim(), CLOSED);
}

/// An ordinary window with a sign-in form that nobody has filled stays as it was, and so does its picture. A filled one has neither.
#[test]
fn only_a_filled_field_for_a_secret_closes_a_window() {
    let code = |value: Option<&str>| Element { value: value.map(String::from), ..control(Role::Field, "Verification code", 0) };
    let password = |value: Option<&str>| Element { value: value.map(String::from), ..control(Role::SecureField, "Password", 0) };
    let hidden = Element { visible: None, ..code(Some("482913")) };
    for (name, field, is_open) in [
        ("password-empty", password(None), true),
        ("password-filled", password(Some("hunter2")), false),
        ("code-empty", code(Some("")), true),
        ("code-filled", code(Some("482913")), false),
        ("code-without-a-value", code(None), true),
        ("code-unreadable", code(None), false),
        ("code-unseen", hidden, true),
    ] {
        let (feed, permissions) = (helios_test::FakeFeed::new(), helios_test::FakePermissions::default());
        permissions.set(|granted| granted.screen = true);
        let (gives, allows) = (feed.clone(), Arc::new(permissions.clone()));
        let eyes = |arbiter: &Arbiter, signal: &StopSignal| Some(crate::Eyes::new(gives, allows, arbiter, signal));
        let elements = vec![field, control(Role::Button, "Next", 1)];
        let b = Bench::allowed(permissions, name, elements, &[USE, &claims("Nothing.", "nothing")], Some("/v".into()), eyes);
        if name == "code-unreadable" {
            b.screen.world().unreadable.push("Verification code".into());
        }
        b.ask("what is there?");
        let asked = &b.asked()[1];
        assert_eq!((asked.contains("data:image"), asked.contains("button \\\"Next"), !asked.contains(CLOSED)), (is_open, is_open, is_open), "{name}: {asked}");
    }
}

/// Also one that was only seen, and never waited at.
/// A card is open while the code is typed: the step is not done, and nobody says it was.
#[test]
fn a_step_that_is_refused_is_not_told_as_done() {
    let empty = vec![control(Role::Field, "Verification code", 1), control(Role::Button, "Delete", 2)];
    let press = r#"{"say":"","do":"click","label":"Delete","on":"e2","expect":""}"#;
    let b = Bench::new("closed-card", empty, &[USE, press, &claims("Nothing.", "nothing")]);
    let (approvals, screen) = (b.approvals.clone(), b.screen.clone());
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        let (approvals, screen) = (approvals.clone(), screen.clone());
        thread::spawn(move || {
            approvals.shown(card.number);
            if matches!(&card.asks, crate::Asks::Approval(request) if request.title().contains("Delete")) {
                screen.world().find("Verification code").unwrap().value = Some("482913".into());
            }
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(50));
            approvals.answer(card.number, crate::Answer::Once);
        });
    });
    b.ask("press delete");
    let asked = &b.asked()[2];
    assert!(asked.contains("not done: A sign-in is open") && !asked.contains("done. A sign-in"), "{asked}");
    assert!(b.screen.log().is_empty(), "{:?}", b.screen.log());
}

/// What the real reader makes of a page in a window, of which the second field has been scrolled out of sight.
fn walked(field_is_there: bool, is_scrolled_away: bool) -> (Vec<Element>, bool) {
    use helios_platform::tree::{self, Context, Source, Thing};
    struct Node(Thing, Vec<Node>);
    struct Page;
    impl Source for &Page {
        type Node = std::rc::Rc<Node>;
        fn look(&self, node: &Self::Node) -> Option<Thing> {
            Some(node.0.clone())
        }
        fn inside(&self, node: &Self::Node, _: &Thing, _: u32) -> Option<(Vec<Self::Node>, u32)> {
            Some((node.1.iter().map(|one| std::rc::Rc::new(Node(one.0.clone(), vec![]))).collect(), 0))
        }
    }
    let window = Rect::new(0.0, 0.0, 800.0, 600.0);
    let thing = |role, name: &str, frame| Thing {
        role,
        names: vec![name.into()],
        value: None,
        identifier: String::new(),
        frame: Some(frame),
        states: vec![],
        actions: vec![],
        is_search: false,
        is_page: false,
        clips: false,
        is_window: false,
        is_app: false,
        is_overlay: false,
        is_ornament: false,
        is_broken: false,
        file: None,
        leads_to: String::new(),
        native: control(role, name, 0).native,
    };
    let button = Node(thing(Role::Button, "Next", Rect::new(20.0, 20.0, 100.0, 20.0)), vec![]);
    let place = if is_scrolled_away { -400.0 } else { 60.0 };
    let field = Node(thing(Role::Field, "Verification code", Rect::new(20.0, place, 100.0, 20.0)), vec![]);
    let inside = if field_is_there { vec![button, field] } else { vec![button] };
    let root = std::rc::Rc::new(Node(thing(Role::Group, "", window), inside));
    let page = Page;
    let read = tree::read_noting_vaults(&&page, vec![root], window, Context::window(), LIMITS);
    (read.0, read.3)
}
const LIMITS: helios_platform::Limits = helios_platform::Limits { visited: 100, listed: 100, depth: 10, children: 20, total: Duration::from_secs(5) };

/// Not seeing the field is no proof that it is gone.
#[test]
fn a_closed_window_stays_closed_until_it_is_another_page_or_surely_without_the_field() {
    let b = Bench::new("closed-sticky", vec![], &[]);
    let hand = &b.answers.screen.as_ref().unwrap().hand;
    let app = b.screen.world().tree.app.clone();
    let is_closed = |(mut elements, skipped): (Vec<Element>, bool), value: &str, page: &str| {
        for element in &mut elements {
            (element.in_page, element.page) = (true, page.into());
            if element.role == Role::Field {
                element.value = Some(value.into());
            }
        }
        let mut world = b.screen.world();
        (world.tree.elements, world.tree.skipped) = (elements, skipped);
        drop(world);
        hand.read(&app).unwrap().is_closed
    };
    let (sign_in, home) = ("https://bank.example/in", "https://bank.example/home");
    assert!(!walked(true, false).1 && walked(true, true).1, "the walk says that it has left something out");
    assert!(!is_closed(walked(true, false), "", sign_in), "an empty sign-in page is open");
    assert!(!hand.signed_in.is_narrow(&hand.apps.running()));
    assert!(is_closed(walked(true, false), "482913", sign_in));
    assert!(hand.signed_in.is_narrow(&hand.apps.running()), "a task that has met a closed window sees one window only");
    hand.signed_in.next_task();
    assert!(hand.signed_in.is_narrow(&hand.apps.running()), "and so does the next, while that window may be there");
    assert!(is_closed(walked(true, false), "", sign_in), "emptied, and the field is still there");
    assert!(is_closed(walked(true, true), "", sign_in), "scrolled away");
    assert!(!is_closed(walked(true, true), "", home), "another page");
    assert!(is_closed(walked(true, true), "", sign_in), "back again");
    assert!(!is_closed(walked(false, false), "", sign_in), "read to its end, and no such field");
    assert!(!is_closed(walked(true, true), "", sign_in), "and that settles it");
}

/// Boxes of one sign each, side by side, as pages ask for a code.
fn boxes(names: &[&str], width: f64, step: (f64, f64)) -> Vec<Element> {
    let of = |(at, name): (usize, &&str)| {
        let frame = Rect::new(20.0 + step.0 * at as f64, 20.0 + step.1 * at as f64, width, 40.0);
        Element { frame, visible: Some(frame), ..control(Role::Field, name, 0) }
    };
    names.iter().enumerate().map(of).collect()
}

#[test]
fn knows_a_code_that_is_split_into_boxes() {
    let digits = ["Digit 1", "Digit 2", "Digit 3", "Digit 4"];
    for names in [digits, ["Character 1", "Character 2", "Character 3", "Character 4"], ["code 1", "code 2", "code 3", "code 4"]] {
        let row = boxes(&names, 40.0, (48.0, 0.0));
        assert_eq!(needed(&row), Some(Need::Code), "{names:?}");
        assert!(crate::needs_user::lingers(&row), "{names:?}");
    }
    assert_eq!(needed(&boxes(&["Digit 1 of 3", "Digit 2 of 3", "Digit 3 of 3"], 40.0, (48.0, 0.0))), Some(Need::Code));
    for (why, row) in [
        ("only two", boxes(&digits[..2], 40.0, (48.0, 0.0))),
        ("below each other", boxes(&digits, 40.0, (0.0, 48.0))),
        ("far apart", boxes(&digits, 40.0, (300.0, 0.0))),
        ("long fields", boxes(&digits, 240.0, (250.0, 0.0))),
        ("other names", boxes(&["Day", "Month", "Year"], 40.0, (48.0, 0.0))),
        ("no number", boxes(&["Area code", "Promo code", "ZIP code"], 40.0, (48.0, 0.0))),
    ] {
        assert_eq!(needed(&row), None, "{why}");
    }
}

#[test]
fn knows_a_pin_and_a_text_area_for_a_secret() {
    for role in [Role::Field, Role::TextArea] {
        for label in ["PIN", "Enter PIN", "PIN digit 1", "Confirm your new PIN", "Enter your 4-digit PIN", "PIN code"] {
            assert_eq!(needed(&[control(role, label, 0)]), Some(Need::Code), "{label}");
        }
        for label in ["Pinterest", "Pin this message", "Pin to top", "Shopping cart", "Pin", "Notes"] {
            let wanted = (label == "Pin").then_some(Need::Code);
            assert_eq!(needed(&[control(role, label, 0)]), wanted, "{label}");
        }
        assert_eq!(needed(&[control(role, "Password", 0)]), Some(Need::Password));
        assert_eq!(needed(&[control(role, "Verification code", 0)]), Some(Need::Code));
    }
}

/// Whatever is called a code is a secret, unless it is one of the harmless kinds.
#[test]
fn takes_every_code_for_a_secret_but_the_harmless_ones() {
    let field = |label: &str| control(Role::Field, label, 0);
    for role in [Role::Field, Role::TextArea] {
        for label in [
            "Code",
            "Confirmation code",
            "Access code",
            "Backup code",
            "Enter one of your backup codes",
            "Authenticator code",
            "Sign-in code",
            "Code from your email",
            "Enter the code we texted you",
            "Enter the code from your post box",
            "Passcode",
            "Gift card code",
            "PIN",
            "Enter the PIN to unlock",
            "Enter the PIN we sent to your phone",
            "OTP",
            "One-time",
            "One-time token",
            "One-time number",
            "One-time passwords",
            "Your one-time login",
            "One-time verification",
            "One-time payment password",
            "One-time payment token",
        ] {
            assert!(needed(&[control(role, label, 0)]).is_some(), "{label}");
        }
        for label in [
            "Promo code",
            "Promotion code",
            "Coupon code",
            "Voucher code",
            "Discount code",
            "Gift code",
            "Referral code",
            "Invite code",
            "ZIP code",
            "Enter your 5-digit ZIP code",
            "Postal code",
            "Post code",
            "Area code",
            "Country code",
            "Dialling code",
            "Currency code",
            "Product code",
            "Item code",
            "Article code",
            "SKU code",
            "Bar code",
            "QR code",
            "Source code",
            "Colour code",
            "Color codes",
            "Language code",
            "Error code",
            "Status code",
            "Class code",
            "Course code",
            "Dress code",
            "Pinterest",
            "Pin this message",
            "Pin to top",
            "Drop a pin",
            "Shopping cart",
            "Encode",
            "Notes",
        ] {
            assert_eq!(needed(&[control(role, label, 0)]), None, "{label}");
        }
    }
    let named = |label: &str, identifier: &str| Element { identifier: Some(identifier.into()), ..field(label) };
    assert_eq!(needed(&[named("Promo code", "one-time-code")]), Some(Need::Code), "the page says what it is");
    assert_eq!(needed(&[named("", "one-time-code")]), Some(Need::Code));
    assert_eq!(needed(&[named("Promo code", "code")]), None);
    assert_eq!(needed(&[Element { names: vec!["The code we texted you".into()], ..field("") }]), Some(Need::Code));
    // A code editor has room for several lines. A field for a code has room for one.
    let tall = |label: &str, height| {
        let frame = Rect::new(20.0, 20.0, 400.0, height);
        Element { frame, visible: Some(frame), ..control(Role::TextArea, label, 0) }
    };
    for label in ["Code", "Source code", "Code editor"] {
        assert_eq!(needed(&[tall(label, 300.0)]), None, "{label}");
    }
    assert_eq!(needed(&[tall("Code", 20.0)]), Some(Need::Code));
    assert_eq!(needed(&[tall("Backup code", 300.0)]), Some(Need::Code));
    assert_eq!(needed(&[Element { is_search: true, ..field("Search code") }]), None);
}

/// The model presses the box of a robot check. Nothing is pressed, and then it waits for the user like at every sign-in.
#[test]
fn a_robot_check_is_left_to_the_user_also_if_the_model_wants_to_press_it() {
    let check = || paged(vec![control(Role::Checkbox, "I'm not a robot", 0), control(Role::Button, "Continue", 1)]);
    let click = r#"{"say":"","do":"click","label":"I'm not a robot","on":"e1","expect":""}"#;
    let b = Bench::new("wait-robot-pressed", check(), &[USE, click, WAIT, &claims("Here is your mail.", "not done")]);
    let end = waits(&b, |user| user.shows(inbox()));
    assert!(end.text().contains("Here is your mail."), "{end:?}");
    assert!(b.screen.log().is_empty() && b.input.log().is_empty(), "nothing is pressed: {:?} {:?}", b.screen.log(), b.input.log());
    assert!(b.asked().iter().any(|asked| asked.contains("only the user may show that they are no robot")), "it is told why");
}
