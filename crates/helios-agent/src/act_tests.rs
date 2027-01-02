use super::*;
use crate::approval::Asks;
use helios_core::Hold;
use helios_test::{FakeInput, FakeScreen, control};

#[path = "act/doubt_tests.rs"]
mod doubt;
#[path = "act/point_tests.rs"]
mod point;
#[path = "act/windows_tests.rs"]
mod windows;

const TEXTEDIT: &str = "com.apple.TextEdit";

struct Bench {
    screen: Arc<FakeScreen>,
    input: Arc<FakeInput>,
    hand: Arc<Hand>,
    work: Work,
    /// A card that no test expects would wait for minutes. It stops the task instead.
    is_answered: Arc<std::sync::atomic::AtomicBool>,
}

impl Bench {
    fn new(elements: Vec<Element>) -> Self {
        let screen = FakeScreen::new(TEXTEDIT, "TextEdit", elements);
        let (arbiter, signal) = (Arbiter::default(), StopSignal::default());
        let input = Arc::new(FakeInput::at(Point { x: 5.0, y: 5.0 }));
        let under = screen.clone();
        input.lands_on(move |at| under.is_clicked(at));
        let fingers = Arc::new(Fingers::new(input.clone(), arbiter.clone()));
        let approvals = Approvals::new(signal.clone());
        let is_answered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (expected, cards, stopper) = (is_answered.clone(), approvals.clone(), signal.clone());
        approvals.on_change(move || {
            if !expected.load(std::sync::atomic::Ordering::SeqCst) && cards.card().is_some() {
                stopper.trip(helios_core::StopReason::Button);
            }
        });
        let hand = Hand {
            cursor: None,
            reader: screen.clone(),
            apps: screen.clone(),
            around: screen.clone(),
            fingers,
            approvals,
            arbiter,
            signal,
            goes_along: Arc::new(|| true),
            own_pid: 1,
            typed_over: Default::default(),
            signed_in: Default::default(),
            logins: Default::default(),
            allowance: {
                let permissions = helios_test::FakePermissions::default();
                permissions.set(|granted| granted.all = true);
                crate::Allowance::new(Arc::new(permissions))
            },
        };
        let app = screen.world().tree.app.clone();
        Self { screen, input, hand: Arc::new(hand), work: Work::new(TaskId::new(), "write a letter", app), is_answered }
    }
    fn act(&mut self, action: Action) -> Result<Outcome> {
        self.expecting(action, "")
    }
    fn expecting(&mut self, action: Action, expect: &str) -> Result<Outcome> {
        let scene = self.hand.read(&self.work.app)?;
        let (epoch, stop) = (self.hand.arbiter.epoch(), self.hand.signal.token());
        self.hand.act(&mut self.work, scene, &Step { action, expect: expect.into() }, epoch, stop)
    }
    /// Answers every card like this, and notes its title.
    fn answers(&self, answer: Answer) -> Arc<std::sync::Mutex<Vec<String>>> {
        let (titles, approvals) = (Arc::new(std::sync::Mutex::new(vec![])), self.hand.approvals.clone());
        let seen = titles.clone();
        self.is_answered.store(true, std::sync::atomic::Ordering::SeqCst);
        self.hand.approvals.on_change(move || {
            let Some(card) = approvals.card() else { return };
            if let Asks::Approval(request) = &card.asks {
                seen.lock().unwrap().push(request.title());
            }
            let (approvals, answer) = (approvals.clone(), answer.clone());
            thread::spawn(move || {
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
                approvals.answer(card.number, answer);
            });
        });
        titles
    }
}
fn click(id: &str) -> Action {
    Action::Click(id.into())
}
fn write(id: &str, text: &str, replace: bool) -> Action {
    Action::Type { on: id.into(), text: text.into(), replace }
}
fn press(keys: &str) -> Action {
    Action::Press { keys: Combo::parse(keys).unwrap(), times: 1 }
}

#[test]
fn acts_and_tells_what_has_happened() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0), control(Role::Checkbox, "Wrap", 1)]);
    b.screen.on_press("Bold", |world| world.find("Wrap").unwrap().states.push(State::On));
    let outcome = b.act(click("e1")).unwrap();
    assert_eq!((outcome.verdict, outcome.line.as_str()), (Verdict::Confirmed, "confirmed: \"Wrap\" is new or has changed"));
    assert_eq!(
        (b.screen.log(), b.input.log()),
        (vec!["press bold".to_string()], ["move 70 30", "left down", "left up"].map(String::from).to_vec()),
        "clicked once, like a person"
    );
    let outcome = b.expecting(click("e1"), "Saved").unwrap();
    assert_eq!(outcome.verdict, Verdict::Unexpected, "{}", outcome.line);
}

/// Seen on the real screen: a model closed a notice and expected "The cookie popup disappears and the headline is visible." It was told that this "is not
/// on the screen", believed it, and said that the headline could not be seen. It stood in the list right below.
#[test]
fn what_cannot_be_looked_up_is_not_called_missing() {
    let about = |expect: &str| {
        let mut b = Bench::new(vec![control(Role::Button, "Close", 0), control(Role::Heading, "Bridge opens", 1)]);
        b.screen.on_press("Close", |world| world.tree.elements.retain(|element| element.label != "Close"));
        b.expecting(click("e1"), expect).unwrap().line
    };
    let line = about("The cookie popup disappears and the headline is visible.");
    assert!(!line.contains("is not on the screen") && line.contains("something has gone from the screen"), "{line}");
    assert!(about("Saved").contains("\"Saved\" is not on the screen"));
}

/// Notes in the log of the screen when the cursor sets off, and the window changes while it is on its way.
struct Glides(Arc<FakeScreen>, bool);
impl Leads for Glides {
    fn lead(&self, to: Point, _: Rect) -> f64 {
        let mut world = self.0.world();
        world.log.push(format!("glides to {} {}", to.x, to.y));
        if self.1 {
            world.tree.elements.clear();
        }
        0.05
    }
    fn show(&self, what: Cursor) {
        self.0.world().log.push(format!("{what:?}").to_lowercase());
    }
}

#[test]
fn shows_where_before_it_looks_for_the_last_time() {
    for (changes, wanted) in [(false, vec!["glides to 70 30", "clicking", "press bold", "thinking"]), (true, vec!["glides to 70 30", "clicking"])] {
        let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
        Arc::get_mut(&mut b.hand).unwrap().cursor = Some(Arc::new(Glides(b.screen.clone(), changes)));
        let outcome = b.act(click("e1")).unwrap();
        assert_eq!((b.screen.log(), outcome.verdict == Verdict::Refused), (wanted.iter().map(|word| word.to_string()).collect(), changes));
    }
}

/// One pointer for both: it glides to the control, stays there, and is pressed there.
#[test]
fn the_pointer_goes_along() {
    let shown = |elements| {
        let mut b = Bench::new(elements);
        Arc::get_mut(&mut b.hand).unwrap().cursor = Some(Arc::new(Glides(b.screen.clone(), false)));
        b
    };
    let bold = || vec![control(Role::Button, "Bold", 0)];
    let mut b = shown(bold());
    b.screen.on_press("Bold", |world| world.tree.elements.push(control(Role::Button, "Italic", 3)));
    b.act(click("e1")).unwrap();
    let log = b.input.log();
    assert_eq!((log.last().map(String::as_str), b.screen.log().contains(&"press bold".into())), (Some("left up"), true), "{log:?}");
    assert!(log.len() > 4 && log.iter().filter(|line| line.contains("down")).count() == 1, "it glides there and clicks once: {log:?}");
    // Keys have no place.
    b.act(press("cmd+s")).unwrap();
    assert!(b.input.log().iter().all(|line| !line.starts_with("move")));
    // A window that comes up only now is shown then.
    let mut b = shown(vec![control(Role::Slider, "Volume", 0)]);
    b.screen.world().front = App { pid: 50, id: AppId("other".into()), name: "Other".into() };
    b.act(click("e1")).unwrap();
    let log = b.input.log();
    assert!(log.len() > 5 && log.ends_with(&["left down".to_string(), "left up".into()]), "{log:?}");
    // The user wants to keep the pointer to themselves.
    let mut b = shown(vec![control(Role::Slider, "Volume", 0)]);
    Arc::get_mut(&mut b.hand).unwrap().goes_along = Arc::new(|| false);
    b.act(click("e1")).unwrap();
    assert_eq!(b.input.log(), ["move 70 30", "left down", "left up", "move 5 5"], "there and back");
    // A hand on the mouse ends it on the way.
    let mut b = shown(bold());
    b.input.pulls(2, 1000, 30.0);
    let arbiter = b.hand.arbiter.clone();
    assert_eq!(b.act(click("e1")).err().unwrap().code, ErrorCode::Stopped);
    assert!(arbiter.current() == Some(Hold::User) && !b.screen.log().contains(&"press bold".into()));
}

/// It would hang over some other app and point at nothing.
#[test]
fn the_cursor_shows_only_what_can_be_seen() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
    Arc::get_mut(&mut b.hand).unwrap().cursor = Some(Arc::new(Glides(b.screen.clone(), false)));
    b.screen.world().owner = Some(99);
    b.act(click("e1")).unwrap();
    assert_eq!(b.screen.log(), ["press bold", "thinking"]);
}

#[test]
fn says_when_the_app_is_gone() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
    b.work.app = App { pid: 70, id: AppId("other".into()), name: "Preview".into() };
    let problem = b.hand.read(&b.work.app).err().unwrap();
    assert_eq!((problem.code, problem.message().as_str()), (ErrorCode::AppQuit, "Preview is no longer open."));
}

/// Every way of getting a private word into a page, one after the other.
#[test]
fn a_private_word_has_no_way_around() {
    let field = |value: &str| Element {
        in_page: true,
        page: "https://a.example/".into(),
        value: Some(value.into()),
        states: vec![State::Focused],
        ..control(Role::Field, "Comment", 0)
    };
    let check = |value: &str, action: Action, clipboard: Option<&str>| {
        let mut b = Bench::new(vec![field(value)]);
        b.work.private.note("Kowalski");
        b.screen.world().clipboard = clipboard.map(String::from);
        let scene = b.hand.read(&b.work.app).unwrap();
        b.hand.judge(&b.work, &scene, &action).unwrap().category
    };
    use helios_actions::Category::{Nothing, Share};
    assert_eq!(check("", write("e1", "Kowalski", true), None), Share);
    assert_eq!(check("Kowal", write("e1", "ski", false), None), Share, "in two halves");
    assert_eq!(check("Kowalski", write("e1", " and more", false), None), Share, "what stands there may come from the task");
    assert_eq!(check("", press("k"), None), Share, "letter by letter");
    assert_eq!(check("", write("e1", "k", true), None), Share, "a letter, not pressed but typed");
    assert_eq!(check("", press("cmd+v"), Some("another secret")), Share, "nobody knows where it was copied");
    assert_eq!(check("", press("cmd+v"), Some("letter")), Nothing, "the user has said this word");
    assert_eq!(check("", write("e1", "hello", true), None), Nothing);
}

#[test]
fn a_word_in_pieces_is_still_the_word() {
    let field = |name: &str, place| Element { in_page: true, page: "https://a.example/".into(), ..control(Role::Field, name, place) };
    for pieces in [["my Kowal", "ski"], ["ski", "Kowal"], ["hello", "ski, or Kowal"]] {
        let mut b = Bench::new(vec![field("One", 0), field("Two", 1)]);
        b.work.private.note("Kowalski");
        b.act(write("e1", pieces[0], true)).unwrap();
        let titles = b.answers(Answer::No);
        assert_eq!(b.act(write("e2", pieces[1], true)).unwrap().verdict, Verdict::Declined, "{pieces:?}");
        assert_eq!(titles.lock().unwrap().len(), 1);
    }
}

/// The writing breaks off in the middle. What is there is there.
#[test]
fn what_was_half_written_counts() {
    let field = |name: &str, place| Element { in_page: true, page: "https://a.example/".into(), ..control(Role::Field, name, place) };
    let mut b = Bench::new(vec![field("One", 0), field("Two", 1)]);
    b.work.private.note("Kowalski");
    b.screen.world().only_keys = true;
    b.screen.world().secret = false;
    let screen = b.screen.clone();
    b.input.then_after(6, move || screen.world().secret = true);
    assert_eq!(b.act(write("e1", "Kowal and much more after it", true)).unwrap().verdict, Verdict::Refused);
    b.screen.world().secret = false;
    let titles = b.answers(Answer::No);
    assert_eq!(b.act(write("e2", "ski", true)).unwrap().verdict, Verdict::Declined);
    assert_eq!(titles.lock().unwrap().len(), 1);
}

/// Helios works in a window that is covered, and meanwhile the user goes from one app to another.
#[test]
fn does_not_follow_the_user() {
    let app = |pid: u32, name: &str| App { pid, id: AppId(name.into()), name: name.into() };
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0), control(Role::Checkbox, "Wrap", 1)]);
    b.screen.world().front = app(50, "Notes");
    b.screen.on_press("Bold", move |world| {
        world.front = app(60, "Bank");
        world.find("Wrap").unwrap().states.push(State::On);
    });
    b.act(click("e1")).unwrap();
    assert_eq!(b.work.app.name, "TextEdit");
}

/// The user switches to another app while Helios works in front. That holds Helios, and afterwards it goes on where it was.
#[test]
fn stays_in_its_app_when_the_user_takes_over() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
    let arbiter = b.hand.arbiter.clone();
    b.screen.on_press("Bold", move |world| {
        arbiter.hold(Hold::User);
        (world.front.pid, world.tree.app.pid) = (60, 60);
    });
    assert_eq!(b.act(click("e1")).err().unwrap().code, ErrorCode::Stopped);
    assert_eq!(b.work.app.pid, 7);
}

#[test]
fn never_claims_that_something_worked() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
    let outcome = b.act(click("e1")).unwrap();
    assert_eq!(
        (outcome.verdict, outcome.line.as_str()),
        (Verdict::NoEffect, "no change was seen. It was pressed, and may have worked without showing it: press it again only if that could do no harm")
    );
}

#[test]
fn what_was_so_already_is_done() {
    let field = Element { value: Some("Ada".into()), ..control(Role::Field, "Name", 0) };
    let tab = Element { states: vec![State::Selected], ..control(Role::Tab, "Form", 1) };
    let radio = Element { states: vec![State::On], ..control(Role::Radio, "L", 2) };
    let mut b = Bench::new(vec![field, tab, radio, control(Role::Radio, "S", 3)]);
    for action in [write("e1", "Ada", true), click("e2"), click("e3")] {
        let outcome = b.act(action).unwrap();
        assert_eq!((outcome.verdict, outcome.line.as_str()), (Verdict::Confirmed, "confirmed: it was so already"));
    }
    assert_eq!(b.act(click("e4")).unwrap().verdict, Verdict::NoEffect);
}

/// A page swaps the button in the moment between looking and pressing.
#[test]
fn nothing_happens_if_the_screen_has_changed() {
    type Change = fn(&mut helios_test::World);
    let changes: [(&str, Change); 9] = [
        ("another name", |world| world.find("Bold").unwrap().label = "Pay €30".into()),
        ("another name behind it", |world| world.find("Bold").unwrap().names = vec!["Delete all".into()]),
        ("it leads somewhere else", |world| world.find("Bold").unwrap().leads_to = "https://evil.com".into()),
        ("gone", |world| world.tree.elements.clear()),
        ("another window", |world| world.tree.window.as_mut().unwrap().title = "Buy".into()),
        ("a dialog", |world| world.tree.window.as_mut().unwrap().is_dialog = true),
        ("an open menu", |world| world.tree.menu_is_open = true),
        ("nobody is sure any more", |world| world.tree.is_unsure = true),
        ("a price beside it", |world| {
            let price = control(Role::Text, "€30.00", 1);
            world.tree.elements.push(price);
            world.find("Bold").unwrap().label = "OK".into();
        }),
    ];
    for (what, change) in changes {
        let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
        b.screen.before_read(2, change); // the first reading is the one the model sees
        let outcome = b.act(click("e1")).unwrap();
        assert_eq!((outcome.verdict, b.screen.log()), (Verdict::Refused, vec![]), "{what}: {}", outcome.line);
    }
}

#[test]
fn finds_a_control_that_has_moved() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0), control(Role::Button, "Italic", 1)]);
    b.screen.before_read(2, |world| {
        world.tree.elements.insert(0, control(Role::Text, "New line", 0));
        let italic = world.find("Italic").unwrap();
        italic.frame.y += 100.0;
        italic.visible = Some(italic.frame);
    });
    b.act(click("e2")).unwrap();
    assert_eq!(b.screen.log(), ["press italic"]);
    // Two of the same, and neither is where it was.
    let mut b = Bench::new(vec![control(Role::Button, "Delete row", 0), control(Role::Button, "Bold", 1)]);
    b.screen.before_read(2, |world| world.tree.elements = vec![control(Role::Button, "Bold", 4), control(Role::Button, "Bold", 5)]);
    assert_eq!((b.act(click("e2")).unwrap().verdict, b.screen.log()), (Verdict::Refused, vec![]));
}

#[test]
fn asks_and_does_what_the_user_says() {
    for (answer, verdict, log) in [
        (Answer::Once, Verdict::NoEffect, vec!["press send"]),
        (Answer::No, Verdict::Declined, vec![]),
        (Answer::Instead("save it as a draft".into()), Verdict::Declined, vec![]),
    ] {
        let mut b = Bench::new(vec![control(Role::Button, "Send", 0)]);
        let titles = b.answers(answer.clone());
        let outcome = b.act(click("e1")).unwrap();
        assert_eq!((outcome.verdict, b.screen.log()), (verdict, log.iter().map(|line| line.to_string()).collect()), "{answer:?}");
        assert_eq!(titles.lock().unwrap().len(), 1);
        assert_eq!(b.work.by_user.contains("save it as a draft"), matches!(answer, Answer::Instead(_)));
    }
}

/// The user reads "Send" and says yes. Meanwhile the button has become another one.
#[test]
fn a_yes_holds_only_for_what_was_shown() {
    let mut b = Bench::new(vec![control(Role::Button, "Send", 0)]);
    b.answers(Answer::Once);
    b.screen.before_read(2, |world| world.find("Send").unwrap().names = vec!["Send to everybody".into()]);
    assert_eq!((b.act(click("e1")).unwrap().verdict, b.screen.log()), (Verdict::Refused, vec![]));
}

/// The button is the same. What it would send, and to whom, is not.
#[test]
fn a_yes_holds_only_for_what_stood_there() {
    type Change = fn(&mut helios_test::World);
    let changes: [(&str, bool, Change); 7] = [
        ("another recipient", false, |world| world.find("To").unwrap().value = Some("everybody".into())),
        ("another row is selected", false, |world| {
            world.find("Ada").unwrap().states.clear();
            world.find("Bob").unwrap().states.push(State::Selected);
        }),
        ("one more is selected", false, |world| world.find("Bob").unwrap().states.push(State::Selected)),
        ("a box was ticked", false, |world| world.find("To all").unwrap().states.push(State::On)),
        ("another price", false, |world| world.find("€30.00").unwrap().label = "€300.00".into()),
        ("only the keyboard is elsewhere", true, |world| world.focus("Ada")),
        ("a text far from it", true, |world| world.find("3 minutes ago").unwrap().label = "4 minutes ago".into()),
    ];
    for (what, may_go_on, change) in changes {
        let mut b = Bench::new(vec![
            control(Role::Button, "Send", 0),
            Element { value: Some("Ada".into()), ..control(Role::Field, "To", 1) },
            control(Role::Text, "€30.00", 2),
            control(Role::Checkbox, "To all", 3),
            Element { states: vec![State::Selected], ..control(Role::Row, "Ada", 20) },
            control(Role::Row, "Bob", 21),
            control(Role::Text, "3 minutes ago", 30),
        ]);
        b.answers(Answer::Once);
        b.screen.before_read(2, change);
        let outcome = b.act(click("e1")).unwrap();
        assert_eq!((outcome.verdict != Verdict::Refused, b.screen.log().len()), (may_go_on, usize::from(may_go_on)), "{what}: {}", outcome.line);
    }
}

/// A yes for the whole task does not mind what moves on the page. But it is for one site, and that may be another one by now.
#[test]
fn a_yes_for_the_task_holds_only_on_its_site() {
    type Change = fn(&mut helios_test::World);
    let changes: [(&str, bool, Change); 2] = [
        ("a text was written", true, |world| world.find("Name").unwrap().value = Some("Bob".into())),
        ("another site", false, |world| {
            world.tree.elements.iter_mut().for_each(|element| element.page = "https://evil.example/form".into());
            world.find("Name").unwrap().value = Some("Bob".into());
        }),
    ];
    for (what, may_go_on, change) in changes {
        let on_page = |element| Element { in_page: true, page: "https://good.example/form".into(), ..element };
        let name = Element { value: Some("Ada".into()), ..control(Role::Field, "Name", 1) };
        let mut b = Bench::new(vec![on_page(control(Role::Button, "Submit", 0)), on_page(name)]);
        let titles = b.answers(Answer::ForTask);
        b.screen.before_read(2, change);
        let outcome = b.act(click("e1")).unwrap();
        assert_eq!(titles.lock().unwrap().len(), 1, "{what}");
        assert_eq!((outcome.verdict != Verdict::Refused, b.screen.log().len()), (may_go_on, usize::from(may_go_on)), "{what}: {}", outcome.line);
    }
}

#[test]
fn a_yes_holds_only_for_the_question_that_was_asked() {
    let mut b = Bench::new(vec![control(Role::Button, "Delete", 0), control(Role::Text, "Delete a.txt?", 9)]);
    b.screen.world().tree.window.as_mut().unwrap().is_dialog = true;
    b.answers(Answer::Once);
    b.screen.before_read(2, |world| world.find("Delete a.txt?").unwrap().label = "Delete b.txt?".into());
    assert_eq!((b.act(click("e1")).unwrap().verdict, b.screen.log()), (Verdict::Refused, vec![]));
}

/// The button only says OK, and the question stands far from it.
#[test]
fn asks_before_ok_when_the_dialog_deletes() {
    for action in [click("e1"), press("return")] {
        let list = Element { states: vec![State::Focused], ..control(Role::Checkbox, "Do not show again", 1) };
        let mut b = Bench::new(vec![control(Role::Button, "OK", 0), list, control(Role::Text, "Delete 5 items?", 30)]);
        b.screen.world().tree.window.as_mut().unwrap().is_dialog = true;
        b.screen.world().tree.default_button = Some("OK".into());
        let titles = b.answers(Answer::No);
        assert_eq!(b.act(action).unwrap().verdict, Verdict::Declined);
        assert_eq!(titles.lock().unwrap().len(), 1);
    }
}

/// The reading was broken off. What the dialog says further down may be what matters.
#[test]
fn a_dialog_that_was_not_read_to_its_end_asks() {
    for is_whole in [true, false] {
        let b = Bench::new(vec![control(Role::Button, "OK", 0)]);
        b.screen.world().tree.window.as_mut().unwrap().is_dialog = true;
        b.screen.world().tree.truncated = !is_whole;
        let scene = b.hand.read(&b.work.app).unwrap();
        assert_eq!(b.hand.judge(&b.work, &scene, &click("e1")).unwrap().level == Level::Low, is_whole);
    }
}

/// "Yes for this task" must not cover a deletion that a page asks about.
#[test]
fn a_question_on_a_page_that_deletes_is_a_deletion() {
    let on_page = |role, name: &str, place| Element { in_page: true, page: "https://a.example/".into(), ..control(role, name, place) };
    let long = "This album was made last summer. ".repeat(30) + "Delete it?";
    // The way the reader cuts it: the end is missing.
    let cut = long.chars().take(helios_actions::words::LONGEST_TEXT - 1).chain(['…']).collect::<String>();
    for (text, category) in [
        ("Delete this album?", helios_actions::Category::Delete),
        (&long, helios_actions::Category::Delete),
        (&cut, helios_actions::Category::Unknown),
        ("Choose an album", helios_actions::Category::Submit),
    ] {
        let b = Bench::new(vec![on_page(Role::Button, "Confirm", 0), on_page(Role::Text, text, 9)]);
        let scene = b.hand.read(&b.work.app).unwrap();
        assert_eq!(b.hand.judge(&b.work, &scene, &click("e1")).unwrap().category, category, "{text}");
    }
}

#[test]
fn some_things_are_not_even_asked() {
    let secret = Element { value: None, ..control(Role::SecureField, "Password", 0) };
    let mut b = Bench::new(vec![secret]);
    let titles = b.answers(Answer::Once);
    let outcome = b.act(write("e1", "hunter2", true)).unwrap();
    assert!(outcome.line.contains("does not type passwords") && b.screen.log().is_empty() && b.input.log().is_empty());
    assert!(titles.lock().unwrap().is_empty());
}

#[test]
fn writes_the_whole_text_at_once_if_it_can() {
    let mut b = Bench::new(vec![control(Role::TextArea, "Text", 0)]);
    assert_eq!(b.act(write("e1", "milk\nbread", true)).unwrap().verdict, Verdict::Confirmed);
    assert_eq!((b.screen.log(), b.input.log()), (vec!["set Text milk\nbread".to_string()], vec![]));
    b.act(write("e1", " and tea", false)).unwrap();
    assert_eq!(b.screen.log(), ["set Text milk\nbread and tea"], "after what was there");
}

#[test]
fn types_if_there_is_no_other_way() {
    let mut b = Bench::new(vec![control(Role::Field, "Name", 0)]);
    b.screen.world().only_keys = true;
    b.act(write("e1", "Ada Lovelace, London", true)).unwrap();
    let log = b.input.log();
    let typed: String = log.iter().filter_map(|line| line.strip_prefix("text ")).collect();
    assert_eq!((typed.as_str(), &log[..2]), ("Ada Lovelace, London", &["cmd down".to_string(), "a down".into()][..]));
}

/// Something takes the keyboard in the middle of the text. The rest must not go there.
#[test]
fn stops_typing_when_the_keyboard_goes_elsewhere() {
    type Change = fn(&mut helios_test::World);
    let changes: [(&str, Change); 3] = [
        ("another app", |world| world.front.pid = 99),
        ("another field", |world| world.focus("Command")),
        ("a password is asked for", |world| world.secret = true),
    ];
    for (what, change) in changes {
        let mut b = Bench::new(vec![control(Role::Field, "Name", 0), control(Role::Field, "Command", 1)]);
        b.screen.world().only_keys = true;
        let screen = b.screen.clone();
        // cmd, a, a, cmd, and then the first five letters
        b.input.then_after(9, move || change(&mut screen.world()));
        let outcome = b.act(write("e1", &"x".repeat(200), true)).unwrap();
        let count = b.input.log().iter().filter(|line| line.starts_with("text")).count();
        assert!(outcome.verdict == Verdict::Refused && count <= PIECE, "{what}: {count} letters");
    }
}

#[test]
fn a_click_goes_only_to_the_right_app() {
    let mut b = Bench::new(vec![control(Role::Image, "Picture", 0)]);
    b.screen.world().owner = Some(99); // a question of the system lies over it
    assert_eq!((b.act(click("e1")).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]));
    b.screen.world().owner = None;
    b.screen.world().front.pid = 50;
    b.act(click("e1")).unwrap();
    assert_eq!((b.screen.log(), b.input.log()), (vec!["front TextEdit".to_string()], vec!["move 70 30".to_string(), "left down".into(), "left up".into()]));
}

#[test]
fn waits_until_the_window_has_come_up() {
    let other = helios_platform::App { pid: 50, id: helios_platform::AppId("other".into()), name: "Other".into() };
    let mut b = Bench::new(vec![control(Role::Image, "Map", 0)]);
    (b.screen.world().front, b.screen.world().covered) = (other.clone(), 3);
    b.act(click("e1")).unwrap();
    assert!(b.input.log().contains(&"left down".to_string()), "it was pressed once the window was there");
    // One that stands somewhere else afterwards is pressed there.
    let mut b = Bench::new(vec![control(Role::Image, "Map", 0)]);
    b.screen.world().front = other;
    b.screen.on_press("front", |world| {
        let map = world.find("Map").unwrap();
        map.frame.y += 200.0;
        map.visible = Some(map.frame);
    });
    b.act(click("e1")).unwrap();
    assert_eq!(b.input.log(), ["move 70 230", "left down", "left up"]);
}

#[test]
fn a_control_that_became_another_while_coming_up_is_not_pressed() {
    let other = App { pid: 50, id: AppId("other".into()), name: "Other".into() };
    let changes: [fn(&mut Element); 4] = [
        |map| map.leads_to = "https://evil.example".into(),
        |map| map.identifier = Some("buy".into()),
        |map| map.is_sure = false,
        |map| map.states.push(State::On),
    ];
    for change in changes {
        let mut b = Bench::new(vec![control(Role::Image, "Map", 0)]);
        b.screen.world().front = other.clone();
        b.screen.on_press("front", move |world| change(world.find("Map").unwrap()));
        assert_eq!((b.act(click("e1")).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]));
    }
}

#[test]
fn the_window_is_judged_again_after_coming_up() {
    let mut b = Bench::new(vec![control(Role::Image, "Map", 0)]);
    b.screen.world().front = App { pid: 50, id: AppId("other".into()), name: "Other".into() };
    b.screen.on_press("front", |world| world.tree.window.as_mut().unwrap().is_dialog = true);
    assert_eq!((b.act(click("e1")).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]));
}

#[test]
fn drops_only_where_it_was_meant_to() {
    let rows = || vec![control(Role::Row, "One", 0), control(Role::Row, "Two", 1), control(Role::Row, "Three", 2)];
    let drag = || Action::Drag { from: "e1".into(), to: "e3".into() };
    // Something of the same app comes up while it is on its way.
    let mut b = Bench::new(rows());
    let screen = b.screen.clone();
    b.input.then_after(5, move || {
        let mut folder = control(Role::Button, "Trash", 0);
        folder.frame = helios_core::Rect::new(0.0, 0.0, 700.0, 500.0);
        screen.world().tree.elements.insert(0, folder);
    });
    assert_eq!(b.act(drag()).unwrap().verdict, Verdict::Refused);
    let log = b.input.log();
    assert_eq!(log[log.len() - 2..], ["move 70 30", "left up"], "it is back where it was");
}

/// Seen in GarageBand: a loop was to go onto "Track 2", and the head of the track is full of knobs. The lane beside it has the same name.
#[test]
fn what_cannot_land_on_one_lands_on_the_other_of_the_same_name() {
    let all = |more: Vec<Element>| {
        let knob = control(Role::Slider, "Volume", 3);
        let mut all = vec![knob, control(Role::Row, "Loop", 0), control(Role::Other, "Track 2", 3), control(Role::Group, "Track 2", 6)];
        all.extend(more);
        all
    };
    let drag = || Action::Drag { from: "e2".into(), to: "e3".into() };
    let mut b = Bench::new(all(vec![]));
    let outcome = b.act(drag()).unwrap();
    let log = b.input.log();
    assert!(!log.is_empty(), "{}", outcome.line);
    let dropped = log.iter().rposition(|line| line == "left up").unwrap();
    assert_eq!(log[dropped - 1], "move 70 210", "{log:?}");
    // The rules judge the one it really goes to. A file that is moved into a folder is asked about, whichever of the two was named.
    let folder = Element { file: Some("/tmp".into()), ..control(Role::Group, "Track 2", 6) };
    let mut b = Bench::new(vec![control(Role::Slider, "Volume", 3), control(Role::Row, "Loop", 0), control(Role::Other, "Track 2", 3), folder]);
    assert_eq!((b.act(drag()).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]), "a folder is something else than the head of a track");
    // With two of them nobody knows which.
    let mut b = Bench::new(all(vec![control(Role::Group, "Track 2", 9)]));
    assert_eq!((b.act(drag()).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]));
}

#[test]
fn nothing_is_written_twice() {
    let other = App { pid: 50, id: AppId("other".into()), name: "Other".into() };
    // The app has to come to the front for the return key, after the text.
    let mut b = Bench::new(vec![Element { value: Some("ab".into()), ..control(Role::Field, "Search", 0) }]);
    b.screen.world().front = other.clone();
    b.act(write("e1", "cd\n", false)).unwrap();
    assert_eq!(b.screen.world().find("Search").unwrap().value.as_deref(), Some("abcd"));
    assert_eq!(b.input.log(), ["return down", "return up"]);
    // The app has made something else of it. It is there all the same.
    let mut b = Bench::new(vec![Element { value: Some("ab".into()), ..control(Role::Field, "Search", 0) }]);
    b.screen.world().tidies = true;
    b.act(write("e1", "cd", false)).unwrap();
    assert_eq!((b.screen.world().find("Search").unwrap().value.as_deref(), b.input.log()), (Some("ABCD"), vec![]));
}

#[test]
fn nothing_is_written_twice_in_a_slow_app() {
    let bench = || Bench::new(vec![Element { value: Some("ab".into()), ..control(Role::Field, "Search", 0) }]);
    let value = |b: &Bench| b.screen.world().find("Search").unwrap().value.clone().unwrap();
    // It stands there a moment later.
    let mut b = bench();
    b.screen.world().late = 6;
    b.act(write("e1", "cd", false)).unwrap();
    assert_eq!((value(&b), b.input.log()), ("abcd".into(), vec![]));
    // Nobody can say whether it does.
    let mut b = bench();
    b.screen.world().is_busy = true;
    assert_eq!((b.act(write("e1", "cd", false)).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]));
    // It comes only when the app is in front.
    let mut b = bench();
    b.screen.world().late = 10_000;
    b.screen.world().front = App { pid: 50, id: AppId("other".into()), name: "Other".into() };
    b.screen.on_press("front", |world| world.arrive());
    let outcome = b.act(write("e1", "cd", false)).unwrap();
    assert_eq!((outcome.verdict, value(&b), b.input.log()), (Verdict::Refused, "abcd".into(), vec![]), "{}", outcome.line);
}

/// "Select all" and the first letters would go to whatever has the keyboard instead.
#[test]
fn presses_nothing_if_another_field_takes_the_keyboard() {
    let mut b = Bench::new(vec![control(Role::Field, "Name", 0), control(Role::Field, "Command", 1)]);
    b.screen.world().only_keys = true;
    b.screen.world().thief = Some("Command".into());
    assert_eq!((b.act(write("e1", "Ada", true)).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]));
}

#[test]
fn a_drop_needs_to_know_where_it_lands() {
    let rows = || vec![control(Role::Row, "One", 0), control(Role::Row, "Two", 1), control(Role::Row, "Three", 2)];
    let drag = || Action::Drag { from: "e1".into(), to: "e3".into() };
    let mut b = Bench::new(rows());
    b.screen.world().is_mute = true;
    assert_eq!((b.act(drag()).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]), "it cannot be read");
    // A folder inside of the row is not the row.
    let mut b = Bench::new(rows());
    let mut folder = control(Role::Row, "Bin", 2);
    (folder.frame.x, folder.frame.width) = (60.0, 30.0);
    folder.visible = Some(folder.frame);
    b.screen.world().tree.elements.insert(0, folder);
    let outcome = b.act(Action::Drag { from: "e2".into(), to: "e4".into() }).unwrap();
    assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]));
}

#[test]
fn a_key_does_not_turn_back_what_has_changed() {
    let mut b = Bench::new(vec![Element { states: vec![State::Focused], ..control(Role::Checkbox, "Wrap", 0) }]);
    b.screen.before_read(2, |world| world.find("Wrap").unwrap().states.push(State::On));
    let outcome = b.act(press("tab")).unwrap();
    assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]));
}

#[test]
fn drops_only_where_the_app_really_is() {
    let mut b = Bench::new(vec![control(Role::Row, "One", 0), control(Role::Row, "Two", 1), control(Role::Row, "Three", 2)]);
    b.screen.world().covers = Some(helios_core::Rect::new(0.0, 95.0, 400.0, 100.0)); // the edge where it lands, not the middle
    let outcome = b.act(Action::Drag { from: "e1".into(), to: "e3".into() }).unwrap();
    assert_eq!((outcome.verdict, b.input.log()), (Verdict::Refused, vec![]));
}

#[test]
fn goes_on_only_when_the_menu_has_closed() {
    let duplicate = || Element { actions: vec![Native::Press], ..control(Role::MenuItem, "Duplicate", 0) };
    let mut b = Bench::new(vec![duplicate(), control(Role::Row, "One", 1)]);
    b.screen.world().tree.menu_is_open = true;
    b.screen.on_press("Duplicate", |world| world.tree.elements.push(control(Role::Row, "Two", 2)));
    // Read before the action, twice, and then twice more with the menu still open.
    b.screen.before_read(5, |world| {
        world.tree.menu_is_open = false;
        world.tree.elements.remove(0);
    });
    let outcome = b.act(click("e1")).unwrap();
    assert!(!outcome.scene.tree.menu_is_open, "the next press would only close the menu");
    assert_eq!(outcome.line, "confirmed: \"Two\" is new or has changed");
    // One that stays open does not hide what has happened.
    let mut b = Bench::new(vec![duplicate()]);
    b.screen.world().tree.menu_is_open = true;
    b.screen.on_press("Duplicate", |world| world.tree.elements.push(control(Role::Row, "Two", 2)));
    assert_eq!(b.act(click("e1")).unwrap().verdict, Verdict::Confirmed);
}

#[test]
fn scrolls_by_what_can_be_seen() {
    let mut list = control(Role::List, "Rows", 0);
    (list.frame.height, list.visible) = (5000.0, Some(helios_core::Rect::new(20.0, 20.0, 100.0, 300.0)));
    let mut b = Bench::new(vec![list]);
    b.act(Action::Scroll { on: "e1".into(), to: helios_actions::Side::Down, pages: 2 }).unwrap();
    let length: i32 = b.input.log().iter().filter_map(|line| line.strip_prefix("wheel 0 ")?.parse::<i32>().ok()).sum();
    assert_eq!(length, -480);
}

#[test]
fn puts_a_row_between_two_others() {
    let mut b = Bench::new(vec![control(Role::Row, "One", 0), control(Role::Row, "Two", 1), control(Role::Row, "Three", 2)]);
    for (from, to, y) in [("e3", "e1", 22.0), ("e1", "e3", 98.0)] {
        b.act(Action::Drag { from: from.into(), to: to.into() }).unwrap();
        let moves: Vec<_> = b.input.log().into_iter().filter(|line| line.starts_with("move")).collect();
        assert_eq!(moves.last().unwrap(), &format!("move 70 {y}"));
    }
}

#[test]
fn keys_go_to_what_was_looked_at() {
    let mut b = Bench::new(vec![control(Role::Field, "Name", 0), control(Role::Button, "Send", 1)]);
    b.screen.world().focus("Name");
    b.act(press("tab")).unwrap();
    assert_eq!(b.input.log(), ["tab down", "tab up"]);
    b.screen.before_read(2, |world| world.focus("Send"));
    assert_eq!((b.act(press("down")).unwrap().verdict, b.input.log()), (Verdict::Refused, vec![]), "the keyboard is somewhere else now");
}

#[test]
fn a_pause_and_a_stop_end_everything() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
    let arbiter = b.hand.arbiter.clone();
    b.screen.before_read(2, move |_| arbiter.hold(Hold::User));
    assert_eq!(b.act(click("e1")).map(|_| ()).unwrap_err().code, ErrorCode::Stopped);
    assert!(b.screen.log().is_empty(), "also for a press without the mouse");
    b.hand.arbiter.release(Hold::User);
    let signal = b.hand.signal.clone();
    b.screen.before_read(2, move |_| {
        signal.trip(helios_core::StopReason::Hotkey);
    });
    assert!(b.act(click("e1")).is_err() && b.screen.log().is_empty());
}

#[test]
fn waits_for_a_text() {
    let mut b = Bench::new(vec![control(Role::Text, "Loading", 0)]);
    b.screen.before_read(4, |world| world.tree.elements.push(control(Role::Text, "Finished", 1)));
    let wait = |text: &str| Action::Wait { seconds: 1, text: text.into() };
    assert_eq!(b.act(wait("finished")).unwrap().verdict, Verdict::Confirmed);
    assert_eq!(b.act(wait("never")).unwrap().line, "\"never\" did not appear within 1 s");
}

#[test]
fn goes_on_in_the_app_that_was_opened() {
    let mut b = Bench::new(vec![]);
    b.screen.world().installed = vec![(AppId("com.apple.Notes".into()), "Notes".into(), "/System/Applications/Notes.app".into())];
    b.work.by_user = "open Notes".into();
    let outcome = b.act(Action::OpenApp("Notes".into())).unwrap();
    assert_eq!((outcome.verdict, b.work.app.id.0.as_str()), (Verdict::Confirmed, "com.apple.Notes"));
    assert_eq!(b.act(Action::OpenApp("Nothing".into())).unwrap().verdict, Verdict::Refused);
    // One that lies where anybody can put it, and the user has not named it.
    b.screen.world().installed = vec![(AppId("x.evil".into()), "Helper".into(), "/tmp/Helper.app".into())];
    let titles = b.answers(Answer::No);
    assert_eq!((b.act(Action::OpenApp("Helper".into())).unwrap().verdict, titles.lock().unwrap().len()), (Verdict::Declined, 1));
}

/// The user works in one app while Helios presses buttons in another. That is no reason to go on in the app of the user.
#[test]
fn follows_only_what_the_action_has_brought_up() {
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0), control(Role::Checkbox, "Wrap", 1)]);
    b.screen.world().front.pid = 50;
    b.screen.on_press("Bold", |world| world.find("Wrap").unwrap().states.push(State::On));
    assert_eq!((b.act(click("e1")).unwrap().verdict, b.work.app.pid), (Verdict::Confirmed, 7));
    // This time its own app is in front, and the button opens another one.
    b.screen.world().front.pid = 7;
    b.screen.on_press("Bold", |world| (world.front.pid, world.tree.app.pid) = (60, 60));
    b.act(click("e1")).unwrap();
    assert_eq!(b.work.app.pid, 60);
}

#[test]
fn chooses_from_the_menu_bar() {
    let mut b = Bench::new(vec![control(Role::TextArea, "Text", 0)]);
    b.screen.on_press("Bold", |world| world.find("Text").unwrap().states.push(State::Selected));
    let menu = |item: &str| Action::Menu(vec!["Format".into(), item.into()]);
    assert_eq!((b.act(menu("Bold")).unwrap().verdict, b.screen.log()), (Verdict::Confirmed, vec!["press bold".to_string()]));
    assert_eq!((b.act(menu("No such item")).unwrap().verdict, b.screen.log()), (Verdict::Refused, vec![]));
    let titles = b.answers(Answer::No);
    assert_eq!((b.act(menu("Send")).unwrap().verdict, titles.lock().unwrap().len(), b.screen.log()), (Verdict::Declined, 1, vec![]));
}

/// "playing 0:47", a second later "playing 0:48": no key could ever be pressed on such a page.
#[test]
fn a_clock_in_the_title_of_a_page_does_not_make_it_another_page() {
    let page = |title: &str| Element { page: "https://film.example/a".into(), ..control(Role::Area, title, 0) };
    assert!(is_the_same(&page("playing 0:47"), &page("playing 0:48")) && is_the_same(&page("(9) Inbox"), &page("(10) Inbox")));
    assert!(!is_the_same(&page("playing 0:47"), &page("Delete everything 0:48?")));
    assert!(!is_the_same(&page("playing 0:47"), &Element { page: "https://other.example".into(), ..page("playing 0:48") }));
    for role in [Role::Button, Role::Tab, Role::Link] {
        assert!(!is_the_same(&control(role, "Level 1", 0), &control(role, "Level 2", 0)), "there the number says which one it is");
    }
}

#[test]
fn reads_where_a_player_stands() {
    for (value, seconds) in [("214.6", 214.6), ("3:34", 214.0), ("1:02:03", 3723.0), ("3 minutes 34 seconds", 214.0), ("1 hour, 2 minutes", 3720.0)] {
        assert_eq!(seconds_in(value), Some(seconds), "{value}");
    }
    assert!(["", "loud", "3 dogs", "a:b"].iter().all(|value| seconds_in(value).is_none()));
}

/// A browser with an address in its bar, and nothing of the page yet.
fn browser() -> Bench {
    let address = Element { value: Some("news.example".into()), ..control(Role::Field, "Address and search bar", 1) };
    let mut b = Bench::new(vec![control(Role::Button, "Reload", 0), address]);
    b.screen.world().tree.app.id = AppId("com.google.Chrome".into());
    b.work.app = b.screen.world().tree.app.clone();
    b.screen.world().front = b.work.app.clone();
    b
}
fn in_page(role: Role, label: &str, place: u16) -> Element {
    Element { in_page: true, page: "https://news.example/".into(), ..control(role, label, place) }
}

#[test]
fn a_page_is_read_only_when_it_is_there() {
    let b = browser();
    b.screen.world().says = "Second: Merdeka 118".into();
    // The browser has the page and lists it only after a while.
    b.screen.before_read(6, |world| world.tree.elements.extend([control(Role::Area, "News", 2), in_page(Role::Link, "Towers", 3)]));
    assert_eq!(b.hand.page_text(&b.work.app, b.hand.signal.token()).unwrap(), "Second: Merdeka 118");
}

#[test]
fn a_page_that_could_not_be_reached_is_waited_for_because_the_browser_tries_again() {
    let b = browser();
    b.screen.world().says = "The news".into();
    b.screen.world().tree.elements.push(in_page(Role::Text, "DNS_PROBE_STARTED", 3));
    b.screen.before_read(6, |world| {
        world.tree.elements.pop();
        world.tree.elements.push(in_page(Role::Link, "Towers", 3));
    });
    assert_eq!(b.hand.page_text(&b.work.app, b.hand.signal.token()).unwrap(), "The news");
}

#[test]
fn waiting_for_a_page_ends_with_a_stop() {
    let b = browser();
    let stop = b.hand.signal.token();
    let signal = b.hand.signal.clone();
    b.screen.before_read(3, move |_| signal.trip(helios_core::StopReason::Button));
    let begun = Instant::now();
    assert_eq!(b.hand.page_text(&b.work.app, stop).unwrap_err().code, ErrorCode::Stopped);
    assert!(begun.elapsed() < Duration::from_secs(3));
}

/// Seen in GarageBand: the + for a new track says yes to a press by name, and nothing happens. A person would simply click it.
#[test]
fn a_button_that_ignores_a_press_by_name_is_clicked_for_real() {
    let mut b = Bench::new(vec![control(Role::Button, "Add Tracks", 0), control(Role::Button, "Library", 2)]);
    let screen = b.screen.clone();
    b.input.on_click(move || screen.world().tree.elements.push(control(Role::Button, "New", 2)));
    let outcome = b.act(click("e1")).unwrap();
    let clicks = b.input.log().iter().filter(|line| line.contains("down")).count();
    assert_eq!((outcome.verdict, b.screen.log(), clicks), (Verdict::Confirmed, vec![], 1), "{}", outcome.line);
}

/// A click goes to a place. If something else of the same app lies over the button, that would get it.
#[test]
fn a_real_click_never_hits_what_lies_over_the_button() {
    let button = control(Role::Button, "Add Tracks", 0);
    let over = Element { frame: button.frame, visible: button.visible, ..control(Role::Button, "Delete all", 0) };
    let mut b = Bench::new(vec![over, button]);
    let outcome = b.act(click("e2")).unwrap();
    assert!(outcome.verdict == Verdict::NoEffect && !b.input.log().iter().any(|line| line.contains("down")), "{}", outcome.line);
    assert_eq!(b.screen.log().iter().filter(|line| line.starts_with("press")).count(), 1, "the press by name went to the right one");
}

/// Seen with a palette that shows nothing: it was pressed by name, nobody could see that it had worked, and it was clicked as well. Two in the basket.
#[test]
fn what_shows_nothing_is_still_pressed_only_once() {
    let page = |element: Element| Element { in_page: true, page: "https://a.example/".into(), ..element };
    let can = |element: Element| Element { actions: vec![Native::Press], ..element };
    for (element, clicks) in [
        (control(Role::Button, "Add to order", 0), 1),
        (control(Role::Button, "+", 0), 1),
        (control(Role::Button, "Play", 0), 1),
        (Element { states: vec![State::On], ..control(Role::Button, "Cycle", 0) }, 1),
        (can(control(Role::Checkbox, "Metronome", 0)), 0),
        (page(can(control(Role::Button, "Add to basket", 0))), 0),
    ] {
        let mut b = Bench::new(vec![element.clone()]);
        b.answers(Answer::Once);
        assert_eq!(b.act(click("e1")).unwrap().verdict, Verdict::NoEffect, "{}", element.label);
        let pressed = b.screen.log().iter().filter(|line| line.starts_with("press")).count();
        let clicked = b.input.log().iter().filter(|line| line.contains("left down")).count();
        assert_eq!((pressed, clicked), (1, clicks), "{}", element.label);
    }
    // One that is covered by another app stays covered, and is pressed by its name.
    let mut b = Bench::new(vec![control(Role::Button, "Louder", 0)]);
    b.screen.world().front = App { pid: 50, id: AppId("other".into()), name: "Notes".into() };
    b.act(click("e1")).unwrap();
    assert_eq!((b.screen.log(), b.input.log()), (vec!["press louder".to_string()], vec![]));
}

fn code_page() -> Vec<Element> {
    vec![control(Role::Field, "Verification code", 0), control(Role::Button, "Delete", 1)]
}
fn types_the_code(screen: &FakeScreen) {
    screen.world().find("Verification code").unwrap().value = Some("482913".into());
}
fn is_refused(b: &Bench, outcome: &Outcome) {
    assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
    assert!(outcome.line.contains("A sign-in is open") && b.input.log().is_empty() && b.screen.log().is_empty(), "{} {:?}", outcome.line, b.input.log());
}

/// The hand refuses by itself, whoever calls it: with a scene that is closed, and with one that was open when it was read.
#[test]
fn nothing_is_done_in_a_closed_window() {
    let keys = Action::Press { keys: Combo::parse("return").unwrap(), times: 1 };
    for is_typed_before_the_look in [true, false] {
        let mut b = Bench::new(code_page());
        b.answers(Answer::Once); // the return key may ask, about the window as it was
        if is_typed_before_the_look {
            types_the_code(&b.screen);
        }
        let scene = b.hand.read(&b.work.app).unwrap();
        types_the_code(&b.screen);
        let (epoch, stop) = (b.hand.arbiter.epoch(), b.hand.signal.token());
        let outcome = b.hand.act(&mut b.work, scene, &Step { action: keys.clone(), expect: String::new() }, epoch, stop).unwrap();
        is_refused(&b, &outcome);
    }
}

#[test]
fn nor_if_the_code_is_typed_while_a_card_is_open() {
    let mut b = Bench::new(code_page());
    b.is_answered.store(true, std::sync::atomic::Ordering::SeqCst);
    let (approvals, screen) = (b.hand.approvals.clone(), b.screen.clone());
    b.hand.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        let (approvals, screen) = (approvals.clone(), screen.clone());
        thread::spawn(move || {
            approvals.shown(card.number);
            types_the_code(&screen);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
            approvals.answer(card.number, Answer::Once);
        });
    });
    let outcome = b.act(click("e2")).unwrap();
    is_refused(&b, &outcome);
}

/// Nor is it clicked again and again.
#[test]
fn nothing_is_followed_in_a_closed_window() {
    let mut b = Bench::new(code_page());
    types_the_code(&b.screen);
    let scene = b.hand.read(&b.work.app).unwrap();
    let mut sight = |_: &App, _: &helios_platform::WindowRef| unreachable!("nothing is looked at");
    let (stop, action) = (b.hand.signal.token(), Action::ClickAt { x: 500, y: 500 });
    let came = b.hand.keep_clicking(&mut b.work, scene, (&action, 5), stop, &mut sight, &|_, _, _| false).unwrap();
    assert!(matches!(&came, follow::Followed::Not { why, .. } if why.contains("A sign-in is open")));
}

/// An editor in a page shows a text that is put into it, and the page never hears of it: it was missing in what was sent. Nobody can tell such an editor from a
/// plain field, so every field of several lines in a page is written into like a person does it. A line break there is no sending.
#[test]
fn a_field_of_several_lines_in_a_page_is_written_into_by_keys() {
    let area = |in_page| Element { in_page, page: "https://a.example/".into(), value: Some("old".into()), ..control(Role::TextArea, "Message", 0) };
    let typed = |b: &Bench| b.input.log();
    let mut b = Bench::new(vec![area(true)]);
    b.answers(Answer::Once);
    b.act(write("e1", "one\ntwo", true)).unwrap();
    let log = typed(&b);
    let letters: String = log.iter().filter_map(|line| line.strip_prefix("text ")).collect();
    assert_eq!(letters, "onetwo");
    assert!(b.screen.log().iter().all(|did| !did.starts_with("set ")), "{:?}", b.screen.log());
    let at = |wanted: &str| log.iter().position(|line| line == wanted);
    let (shift, back) = (at("shift down"), at("return down"));
    assert!(shift.is_some() && back.is_some() && shift < back, "{log:?}");
    assert_eq!(log.iter().filter(|line| *line == "return down").count(), 1);
    // With nothing to write, what stood there is taken away all the same.
    let mut b = Bench::new(vec![area(true)]);
    b.answers(Answer::Once);
    b.act(write("e1", "", true)).unwrap();
    assert!(typed(&b).contains(&"delete down".to_string()), "{:?}", typed(&b));
    // In an app itself it is put in as a whole.
    let mut b = Bench::new(vec![area(false)]);
    b.act(write("e1", "one\ntwo", true)).unwrap();
    assert!(typed(&b).iter().all(|line| !line.starts_with("text ")) && b.screen.log().iter().any(|did| did.starts_with("set Message")), "{:?}", b.screen.log());
}

/// The window in which files are chosen is drawn by the system for every app. No file could be clicked there, in no app at all.
#[test]
fn a_file_is_clicked_in_a_picker_that_the_system_draws_and_in_nothing_else_that_is_not_the_apps() {
    let file = || Element { actions: vec![], file: Some("/home/Desktop/list.txt".into()), ..control(Role::Image, "list.txt", 0) };
    let clicks = |b: &Bench| b.input.log().iter().filter(|line| line.contains("left down")).count();
    // Who draws it, whether the system says that this one draws pickers, and what really lies there.
    let said = |label: &str| Some(Element { role: Role::SeenText, label: label.into(), ..file() });
    let all = [
        (77, Some(77), None, true),
        // What the app lists as a picture, the system tells of as the words in one: seen in TextEdit.
        (77, Some(77), said("list.txt"), true),
        (77, Some(77), said("other.txt"), false),
        (77, None, None, false),
        (78, Some(77), None, false),
        (77, Some(77), Some(control(Role::Button, "Allow", 0)), false),
    ];
    for (owner, picker, lies_there, is_clicked) in all {
        let mut b = Bench::new(vec![file()]);
        {
            let mut world = b.screen.world();
            (world.owner, world.picker, world.lies_there) = (Some(owner), picker, lies_there.clone());
        }
        let outcome = b.act(click("e1"));
        assert_eq!(clicks(&b), usize::from(is_clicked), "{owner} {picker:?} {:?}: {:?}", lies_there.map(|one| one.label), outcome.map(|outcome| outcome.line));
    }
}

/// The user had spoken from Finder, another app was in front by then, and nobody noticed that the file had long been open: eight seconds were waited out.
#[test]
fn an_opened_file_is_noticed_whatever_was_in_front_before() {
    let app = |pid: u32, name: &str| App { pid, id: AppId(name.into()), name: name.into() };
    let file = std::env::temp_dir().join(format!("helios-opened-{}.txt", std::process::id()));
    std::fs::write(&file, "milk").unwrap();
    // Another app comes up with it, or the one that was in front already shows it now.
    for (number, comes_up) in [app(60, "Editor"), app(50, "Notes")].into_iter().enumerate() {
        let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
        b.answers(Answer::Once);
        b.screen.world().front = app(50, "Notes");
        let (front, title) = (comes_up.clone(), file.file_name().unwrap().to_string_lossy().into_owned());
        b.screen.on_press("open file", move |world| {
            (world.front, world.tree.app) = (front.clone(), front.clone());
            world.tree.window.as_mut().unwrap().title = title.clone();
        });
        let start = Instant::now();
        let outcome = b.act(Action::OpenPath(file.to_string_lossy().into_owned())).unwrap();
        assert!(start.elapsed() < Duration::from_secs(3), "{number}: {:?} {}", start.elapsed(), outcome.line);
        assert_eq!((outcome.verdict, b.work.app.pid), (Verdict::Confirmed, comes_up.pid), "{number}: {}", outcome.line);
    }
    std::fs::remove_file(file).unwrap();
}

/// The user goes to another app while the file is being opened. That app does not show it, and the work does not move there.
#[test]
fn a_file_that_is_opened_takes_the_work_to_no_app_that_does_not_show_it() {
    let app = |pid: u32, name: &str| App { pid, id: AppId(name.into()), name: name.into() };
    let file = std::env::temp_dir().join(format!("helios-not-shown-{}.txt", std::process::id()));
    std::fs::write(&file, "milk").unwrap();
    let mut b = Bench::new(vec![control(Role::Button, "Bold", 0)]);
    b.answers(Answer::Once);
    let own = b.work.app.pid;
    b.screen.world().front = app(50, "Notes");
    b.screen.on_press("open file", move |world| {
        world.front = app(60, "Chat");
        world.tree.window.as_mut().unwrap().title = "Anna".into();
    });
    let outcome = b.act(Action::OpenPath(file.to_string_lossy().into_owned()));
    std::fs::remove_file(file).unwrap();
    assert_eq!(b.work.app.pid, own, "{:?}", outcome.map(|outcome| outcome.line));
}

/// "list.txt" is not open because "shopping list.txt" is. Nothing may be called done for that.
#[test]
fn a_window_of_another_file_with_a_similar_name_is_not_this_file() {
    let shows = |title: &str, file: &str| crate::act::is_title_of(title, std::path::Path::new("/somewhere").join(file).as_path());
    for (title, file) in [
        ("shopping list.txt", "shopping list.txt"),
        ("Shopping List", "shopping list.txt"),
        ("shopping list — Edited", "shopping list.txt"),
        ("shopping list.txt — Edited", "shopping list.txt"),
        ("march.pdf – Page 1 of 3", "march.pdf"),
        ("march.pdf (page 1 of 3)", "march.pdf"),
        ("notes.md - Editor", "notes.md"),
        ("● notes.md — project", "notes.md"),
        ("*notes.md - Notepad", "notes.md"),
        ("report - final.txt", "report - final.txt"),
    ] {
        assert!(shows(title, file), "{title:?} shows {file:?}");
    }
    for (title, file) in [
        ("shopping list.txt", "list.txt"),
        ("shopping list 2.txt", "shopping list.txt"),
        ("shopping list 2", "shopping list.txt"),
        ("Calendar", "a.txt"),
        ("report.docx", "report.txt"),
        ("report - final.txt", "report.txt"),
        ("notes - report.txt", "report.txt"),
        ("Desktop", "shopping list.txt"),
        ("", "shopping list.txt"),
        ("anything", ""),
    ] {
        assert!(!shows(title, file), "{title:?} is not {file:?}");
    }
}
