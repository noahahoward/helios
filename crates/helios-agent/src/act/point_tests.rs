//! Clicks on a place in a picture: they go where the model means, only onto what it has seen, and never past the rules.
use super::*;
use crate::act::point::is_same_screen;
use crate::{Eyes, eyes::View};
use helios_test::{FakeFeed, FakePermissions};

#[path = "drag_tests.rs"]
mod drag;

/// The window of the pretended screen, 800 × 600 points, moved to a display on the left.
const WINDOW: Rect = Rect { x: -1000.0, y: 100.0, width: 800.0, height: 600.0 };
/// The control `place` of `control`, moved along with it.
fn there(role: Role, label: &str, place: u16) -> Element {
    let element = control(role, label, place);
    let frame = Rect::new(element.frame.x + WINDOW.x, element.frame.y + WINDOW.y, 100.0, 20.0);
    Element { frame, visible: Some(frame), ..element }
}
/// The middle of the control in place 0, in thousandths.
const PLAY: Action = Action::ClickAt { x: 88, y: 50 };
/// Where nothing in the list lies: in the middle of the window.
const MIDDLE: Action = Action::ClickAt { x: 500, y: 500 };

struct Sees {
    b: Bench,
    feed: Arc<FakeFeed>,
    eyes: Eyes,
}
impl Sees {
    fn new(elements: Vec<Element>) -> Self {
        let b = Bench::new(elements);
        b.screen.world().tree.window.as_mut().unwrap().frame = WINDOW;
        let (feed, permissions) = (FakeFeed::new(), FakePermissions::default());
        permissions.set(|granted| granted.screen = true);
        let eyes = Eyes::new(feed.clone(), Arc::new(permissions), &b.hand.arbiter, &b.hand.signal);
        Self { b, feed, eyes }
    }
    /// What the model gets. `meanwhile` happens while it thinks.
    fn point(&mut self, action: Action, meanwhile: impl FnOnce(&Self), change: impl FnOnce(View) -> View) -> Result<Outcome> {
        self.point_unless(action, meanwhile, change, &|_, _, _| false)
    }
    fn point_unless(&mut self, action: Action, meanwhile: impl FnOnce(&Self), change: impl FnOnce(View) -> View, doubts: &HasDoubts) -> Result<Outcome> {
        let mut scene = self.b.hand.read(&self.b.work.app)?;
        let mut sight = self.eyes.open();
        let view = sight.see(&scene, Instant::now(), &self.b.hand.arbiter).0.expect("a picture");
        scene.view = Some(Arc::new(change(Arc::try_unwrap(view).ok().expect("only one"))));
        meanwhile(self);
        let (epoch, stop) = (self.b.hand.arbiter.epoch(), self.b.hand.signal.token());
        self.b.hand.act_unless(&mut self.b.work, scene, &Step { action, expect: String::new() }, (epoch, stop), doubts)
    }
    fn click(&mut self, action: Action) -> Outcome {
        self.point(action, |_| (), |view| view).unwrap()
    }
    /// Answers every card like this. `sees` gets it first.
    fn answers(&self, answer: Answer, sees: impl Fn(&crate::Request) + Send + Sync + 'static) {
        let approvals = self.b.hand.approvals.clone();
        self.b.hand.approvals.on_change(move || {
            let Some(card) = approvals.card() else { return };
            if let Asks::Approval(request) = &card.asks {
                sees(request);
            }
            let (approvals, answer) = (approvals.clone(), answer.clone());
            thread::spawn(move || {
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
                approvals.answer(card.number, answer);
            });
        });
    }
    fn has_clicked(&self) -> bool {
        self.b.input.log().contains(&"left down".to_string())
    }
}

#[test]
fn clicks_the_place_on_the_screen() {
    let mut s = Sees::new(vec![there(Role::Button, "Play", 0), there(Role::Checkbox, "Runs", 1)]);
    let screen = s.b.screen.clone();
    s.b.input.then_after(2, move || screen.world().find("Runs").unwrap().states.push(State::On));
    let outcome = s.click(PLAY);
    assert_eq!((outcome.verdict, outcome.line.as_str()), (Verdict::Confirmed, "confirmed: \"Runs\" is new or has changed"));
    // 88 thousandths of 800 points to the right of the left edge, which lies on another display.
    assert_eq!(s.b.input.log(), ["move -929.6 130", "left down", "left up"]);
}

#[test]
fn the_cursor_goes_to_the_place_and_not_to_the_middle() {
    let mut s = Sees::new(vec![there(Role::Slider, "Position", 0)]);
    Arc::get_mut(&mut s.b.hand).unwrap().cursor = Some(Arc::new(Glides(s.b.screen.clone(), false)));
    s.click(Action::ClickAt { x: 50, y: 50 });
    assert_eq!(s.b.screen.log()[0], "glides to -960 130");
    assert!(s.b.input.log().contains(&"move -960 130".to_string()));
}

#[test]
fn a_known_button_is_judged_by_its_name() {
    let mut s = Sees::new(vec![there(Role::Button, "Send", 0)]);
    let titles = s.b.answers(Answer::No);
    let outcome = s.click(PLAY);
    assert_eq!((outcome.verdict, titles.lock().unwrap().clone(), s.has_clicked()), (Verdict::Declined, vec!["Send this message?".to_string()], false));
}

/// Nothing lies there, the app does not answer, or it is something without a name: the user decides, and hears where it is.
#[test]
fn what_nobody_knows_is_asked() {
    let nameless = Element { visible: Some(WINDOW), frame: WINDOW, ..there(Role::Button, "", 3) };
    for (elements, is_mute) in [(vec![], false), (vec![there(Role::Button, "Play", 0)], true), (vec![nameless], false)] {
        for (answer, clicks) in [(Answer::No, false), (Answer::Once, true)] {
            let mut s = Sees::new(elements.clone());
            s.b.screen.world().is_mute = is_mute;
            let requests = Arc::new(std::sync::Mutex::new(vec![]));
            let seen = requests.clone();
            s.answers(answer, move |request| {
                let place = request.facts.iter().find(|fact| fact.name == "Place").map(|fact| fact.value.clone());
                seen.lock().unwrap().push((request.title(), place));
            });
            s.click(MIDDLE);
            let asked = requests.lock().unwrap().clone();
            assert_eq!(asked[0], ("Allow this anyway?".to_string(), Some("middle of the window".to_string())));
            assert_eq!((asked.len(), s.has_clicked()), (1, clicks), "{is_mute}");
        }
    }
}

fn refused(s: &mut Sees, action: Action, meanwhile: impl FnOnce(&Sees), change: impl FnOnce(View) -> View, why: &str) {
    let outcome = s.point(action, meanwhile, change).unwrap();
    assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
    assert!(outcome.line.contains(why), "{}", outcome.line);
    assert!(!s.has_clicked());
}

#[test]
fn an_old_picture_or_none_is_not_clicked_on() {
    let play = || vec![there(Role::Button, "Play", 0)];
    refused(&mut Sees::new(play()), PLAY, |_| (), |view| view.aged(Duration::from_secs(31)), "too old");
    let mut s = Sees::new(play());
    assert_eq!(s.b.act(PLAY).unwrap().verdict, Verdict::Refused, "without a picture");
    assert!(!s.has_clicked() && s.point(PLAY, |_| (), |view| view.aged(Duration::from_secs(20))).unwrap().verdict != Verdict::Refused);
}

#[test]
fn a_window_that_has_moved_is_not_clicked_on() {
    let moves = |by: f64| {
        move |s: &Sees| {
            let mut world = s.b.screen.world();
            world.tree.window.as_mut().unwrap().frame.x += by;
            // Something of the same name may lie at the old place all the same.
        }
    };
    refused(&mut Sees::new(vec![there(Role::Button, "Play", 0)]), PLAY, moves(30.0), |view| view, "has moved");
    let grows = |s: &Sees| s.b.screen.world().tree.window.as_mut().unwrap().frame.height += 100.0;
    refused(&mut Sees::new(vec![there(Role::Button, "Play", 0)]), PLAY, grows, |view| view, "has moved");
    let mut s = Sees::new(vec![there(Role::Button, "Play", 0)]);
    assert_ne!(s.point(PLAY, moves(0.5), |view| view).unwrap().verdict, Verdict::Refused, "that is nothing");
}

#[test]
fn another_control_at_the_same_place_is_not_clicked() {
    let becomes = |name: &'static str| {
        move |s: &Sees| {
            // Only right before the click, after everything was judged.
            s.b.screen.before_read(1, move |world| world.tree.elements[0] = there(Role::Button, name, 0));
        }
    };
    refused(&mut Sees::new(vec![there(Role::Button, "Play", 0)]), PLAY, becomes("Next"), |view| view, "the screen changed");
    let asks = |s: &Sees| s.b.screen.before_read(1, |world| world.tree.window.as_mut().unwrap().is_dialog = true);
    refused(&mut Sees::new(vec![there(Role::Button, "Play", 0)]), PLAY, asks, |view| view, "the screen changed");
    // A window that tells nothing about itself shows another page.
    let mut s = Sees::new(vec![]);
    s.b.answers(Answer::Once);
    refused(&mut s, MIDDLE, |s| s.b.screen.before_read(1, |world| world.tree.window.as_mut().unwrap().title = "Pay".into()), |view| view, "the screen changed");
}

/// The page was scrolled while the model was thinking, or while the card was open. The app knows nothing about either place.
#[test]
fn an_unknown_place_has_to_look_as_the_model_saw_it() {
    let around = Rect::new(-620.0, 380.0, 40.0, 40.0);
    refused(&mut Sees::new(vec![]), MIDDLE, |s| s.feed.paint(around, 255), |view| view, "looks different");
    let mut s = Sees::new(vec![]);
    let feed = s.feed.clone();
    s.answers(Answer::Once, move |_| feed.paint(around, 255));
    refused(&mut s, MIDDLE, |_| (), |view| view, "looks different");
    // What the app does know may look different: a film runs behind the button.
    let mut s = Sees::new(vec![there(Role::Button, "Pause", 0)]);
    assert_ne!(s.point(PLAY, |s| s.feed.paint(WINDOW, 10), |view| view).unwrap().verdict, Verdict::Refused);
    assert!(s.has_clicked());
    // One that was not in the list is no known one.
    let late = |s: &Sees| {
        s.b.screen.world().tree.elements.push(there(Role::Button, "Pay", 0));
        s.feed.paint(WINDOW, 10);
    };
    refused(&mut Sees::new(vec![]), PLAY, late, |view| view, "looks different");
}

#[test]
fn never_clicks_into_something_else() {
    // Another app lies over the place.
    let mut s = Sees::new(vec![there(Role::Button, "Play", 0)]);
    s.b.screen.world().covers = Some(Rect::new(-940.0, 120.0, 50.0, 50.0));
    assert_eq!((s.click(PLAY).verdict, s.has_clicked()), (Verdict::Refused, false));
    // A password app is not even read, so there is no picture of it either.
    let s = Sees::new(vec![there(Role::Button, "Show password", 0)]);
    let app = App { id: AppId("com.apple.Passwords".into()), ..s.b.work.app.clone() };
    assert!(s.b.hand.read(&app).is_err());
    // Nothing is dragged between two places without a yes.
    let mut s = Sees::new(vec![there(Role::Button, "Play", 0)]);
    let outcome = s.point(Action::DragAt { from: (88, 50), to: (500, 500) }, |s| _ = s.b.answers(Answer::No), |view| view).unwrap();
    assert_eq!((outcome.verdict, s.has_clicked()), (Verdict::Declined, false), "{}", outcome.line);
}

/// Its app has to come to the front first, and then everything is looked at once more.
#[test]
fn brings_the_window_to_the_front_first() {
    let mut s = Sees::new(vec![there(Role::Button, "Play", 0)]);
    s.b.screen.world().front = App { pid: 50, id: AppId("other".into()), name: "Other".into() };
    s.click(PLAY);
    assert!(s.b.screen.log().contains(&"front TextEdit".to_string()) && s.has_clicked());
}

/// The list says nothing about what was clicked. That something looks different is told, but it proves nothing.
#[test]
fn a_changed_picture_is_no_proof() {
    let s = Sees::new(vec![there(Role::Button, "Play", 0)]);
    let scene = s.b.hand.read(&s.b.work.app).unwrap();
    let mut sight = s.eyes.open();
    let view = sight.see(&scene, Instant::now(), &s.b.hand.arbiter).0.unwrap();
    let at = view.place(88, 50);
    let mut outcome = Outcome { verdict: Verdict::NoEffect, line: "no change was seen".into(), scene };
    super::super::point::weigh(&mut outcome, &view, at);
    assert_eq!((outcome.verdict.clone(), outcome.line.as_str()), (Verdict::NoEffect, "no change was seen"));
    s.feed.paint(Rect::new(-945.0, 115.0, 30.0, 30.0), 255);
    super::super::point::weigh(&mut outcome, &view, at);
    assert_eq!(outcome.verdict, Verdict::Unexpected);
    assert!(outcome.line.contains("the picture has changed"));
}

/// The place is painted anew at any moment between the first look of the model and the click: while it thinks, while the card is
/// open, while the pointer glides, right before the button goes down.
#[test]
fn an_unknown_place_is_compared_until_the_very_last_moment() {
    let count = {
        let mut s = Sees::new(vec![]);
        s.answers(Answer::Once, |_| ());
        Arc::get_mut(&mut s.b.hand).unwrap().cursor = Some(Arc::new(Glides(s.b.screen.clone(), false)));
        s.click(MIDDLE);
        assert!(s.has_clicked());
        s.feed.looks()
    };
    assert_eq!(count, 7, "the model, its choice, the yes of the user, what is written there, the way there, and before the click a slow look and a quick one");
    for number in 2..=7 {
        let mut s = Sees::new(vec![]);
        s.answers(Answer::Once, |_| ());
        let feed = s.feed.clone();
        s.feed.before_look(number, move || feed.paint(WINDOW, 255));
        refused(&mut s, MIDDLE, |_| (), |view| view, "");
    }
}

/// While the pointer is on its way, and while the app comes to the front.
#[test]
fn a_place_that_is_painted_anew_on_the_way_is_not_clicked() {
    struct Repaints(Arc<FakeFeed>);
    impl Leads for Repaints {
        fn lead(&self, _: Point, _: Rect) -> f64 {
            self.0.paint(WINDOW, 255);
            0.02
        }
        fn show(&self, _: Cursor) {}
    }
    let mut s = Sees::new(vec![]);
    s.answers(Answer::Once, |_| ());
    Arc::get_mut(&mut s.b.hand).unwrap().cursor = Some(Arc::new(Repaints(s.feed.clone())));
    refused(&mut s, MIDDLE, |_| (), |view| view, "looks different");
    let mut s = Sees::new(vec![]);
    s.answers(Answer::Once, |_| ());
    s.b.screen.world().front = App { pid: 50, id: AppId("other".into()), name: "Other".into() };
    let feed = s.feed.clone();
    s.b.screen.on_press("front", move |_| feed.paint(WINDOW, 255));
    refused(&mut s, MIDDLE, |_| (), |view| view, "looks different");
}

/// Only a real control with a name may look different, by the same measure as in the rules. A row is the same row whatever is
/// drawn inside it.
#[test]
fn being_in_the_list_is_not_enough() {
    for (role, label) in [(Role::Row, "Report"), (Role::Cell, "Report"), (Role::Other, "Report"), (Role::SeenText, "Report"), (Role::Button, "")] {
        refused(&mut Sees::new(vec![there(role, label, 0)]), PLAY, |s| s.feed.paint(WINDOW, 255), |view| view, "looks different");
    }
}

/// The rules have judged the window that was read. A click into another one of the same app would be judged by the wrong one.
#[test]
fn another_window_of_the_app_may_lie_above() {
    let above = |x: f64, title: &str| {
        let frame = Rect::new(x, WINDOW.y, 300.0, 200.0);
        Some(helios_platform::WindowRef { number: 0, title: title.into(), frame, is_dialog: false })
    };
    let play = || vec![there(Role::Button, "Play", 0)];
    refused(&mut Sees::new(play()), PLAY, |s| s.b.screen.world().window_above = above(WINDOW.x, "Other"), |view| view, "another window");
    let late = |s: &Sees| s.b.screen.before_read(1, move |world| world.window_above = above(WINDOW.x, "Other"));
    refused(&mut Sees::new(play()), PLAY, late, |view| view, "another window");
    // Just as large and at the same place, but another one.
    let same = |s: &Sees| s.b.screen.world().window_above = Some(helios_platform::WindowRef { frame: WINDOW, ..above(0.0, "Other").unwrap() });
    refused(&mut Sees::new(play()), PLAY, same, |view| view, "another window");
    let mut s = Sees::new(play());
    s.point(PLAY, |s| s.b.screen.world().window_above = above(-500.0, "Other"), |view| view).unwrap();
    assert!(s.has_clicked(), "it lies beside the place");
}

/// Two letters without a name, one exactly over the other.
#[test]
fn a_window_that_only_looks_like_the_one_that_was_read_is_another_one() {
    let twin = |s: &Sees| s.b.screen.world().tree.window.clone();
    let play = || vec![there(Role::Button, "Play", 0)];
    refused(&mut Sees::new(play()), PLAY, |s| s.b.screen.world().window_above = twin(s), |view| view, "another window");
    // It has come to the front, and is the one that is read now.
    refused(&mut Sees::new(play()), PLAY, |s| s.b.screen.before_read(1, |world| world.window_mark = 2), |view| view, "another window");
    let asks = |s: &Sees| s.b.screen.world().window_above = twin(s).map(|window| helios_platform::WindowRef { is_dialog: true, ..window });
    refused(&mut Sees::new(play()), PLAY, asks, |view| view, "another window");
}

/// The last comparison of the pictures takes a moment. What comes up in it is noticed all the same.
#[test]
fn who_owns_the_place_is_asked_last() {
    let last: [fn(&mut helios_test::World); 4] = [
        |world| world.covers = Some(WINDOW),
        |world| world.window_above = Some(helios_platform::WindowRef { number: 0, title: "Other".into(), frame: WINDOW, is_dialog: false }),
        |world| world.tree.window.as_mut().unwrap().is_dialog = true,
        |world| world.tree.elements.push(there(Role::Button, "Pay", 0)),
    ];
    for (number, change) in last.into_iter().enumerate() {
        let mut s = Sees::new(vec![]);
        s.answers(Answer::Once, |_| ());
        let screen = s.b.screen.clone();
        s.feed.before_look(6, move || change(&mut screen.world()));
        let outcome = s.click(PLAY);
        assert_eq!((outcome.verdict, s.has_clicked(), s.feed.looks()), (Verdict::Refused, false, 6), "{number}: {}", outcome.line);
    }
}

/// It is another window, or the one that was read has begun to ask something, and that cannot be read. Nobody is asked then: a yes
/// would be for a window that nobody knows.
#[test]
fn a_window_that_cannot_be_read_to_its_end_is_not_clicked_into() {
    let play = || vec![there(Role::Button, "Play", 0)];
    refused(&mut Sees::new(play()), PLAY, |s| s.b.screen.world().window_is_unsure = true, |view| view, "cannot be found out");
    let other = |s: &Sees| {
        let mut world = s.b.screen.world();
        (world.window_above, world.window_is_unsure) = (world.tree.window.clone(), true);
    };
    refused(&mut Sees::new(play()), PLAY, other, |view| view, "another window");
}

/// Once the window was known. That nobody knows it any more is not the same as before, even if nothing in it was ever known.
#[test]
fn a_window_that_was_known_has_to_stay_known() {
    for look in [4, 5] {
        for change in [|world: &mut helios_test::World| world.is_mute = true, |world: &mut helios_test::World| world.window_is_unsure = true] {
            let mut s = Sees::new(vec![]);
            s.answers(Answer::Once, |_| ());
            let screen = s.b.screen.clone();
            s.feed.before_look(look, move || change(&mut screen.world()));
            let outcome = s.click(MIDDLE);
            assert_eq!((outcome.verdict, s.has_clicked()), (Verdict::Refused, false), "{look}: {}", outcome.line);
        }
    }
}

#[path = "elsewhere_tests.rs"]
mod elsewhere;

/// A game that draws everything itself: the page has only one thing without a name.
#[test]
fn presses_what_a_game_has_drawn_and_asks_about_everything_else() {
    let board = |in_page: bool| {
        let element = there(Role::Other, "", 0);
        let frame = Rect::new(WINDOW.x + 100.0, WINDOW.y + 100.0, 600.0, 400.0);
        Element { frame, visible: Some(frame), in_page, ..element }
    };
    let middle = |down: f64| Rect::new(WINDOW.x + 370.0, WINDOW.y + 290.0 + down, 60.0, 20.0);
    for (is_page, words, beside, is_free) in
        [(true, "EASY", "HARD", true), (true, "EASY", "Buy coins", false), (true, "Send", "", false), (false, "EASY", "HARD", false)]
    {
        let mut s = Sees::new(vec![board(is_page)]);
        let browser = helios_platform::AppId("com.google.Chrome".into());
        (s.b.work.app.id, s.b.screen.world().tree.app.id) = (browser.clone(), browser);
        s.feed.write(words, middle(0.0));
        s.feed.write(beside, middle(60.0));
        let asked = Arc::new(std::sync::Mutex::new(0));
        let count = asked.clone();
        s.answers(Answer::No, move |_| *count.lock().unwrap() += 1);
        s.click(MIDDLE);
        assert_eq!((s.has_clicked(), *asked.lock().unwrap()), (is_free, usize::from(!is_free)), "{words} {beside} {is_page}");
    }
}

/// The place is resolved only when it is acted on, and the model hears what really lies there.
#[test]
fn a_place_in_the_picture_gets_a_second_look() {
    let mut s = Sees::new(vec![there(Role::Button, "Go live", 0)]);
    s.b.answers(Answer::No);
    let shown = std::sync::Mutex::new(vec![]);
    let doubts = |_: &str, names: &str, _: &str| {
        shown.lock().unwrap().push(names.to_string());
        true
    };
    let outcome = s.point_unless(PLAY, |_| (), |view| view, &doubts).unwrap();
    assert_eq!((outcome.verdict, s.has_clicked()), (Verdict::Declined, false), "{}", outcome.line);
    assert_eq!(*shown.lock().unwrap(), ["Go live"]);
}

/// A film counts its seconds in the title of its page. Until this was seen, no key and no button worked on such a page.
#[test]
fn a_clock_in_the_title_is_the_same_screen() {
    use helios_platform::{AppId, WindowMark};
    let scene = |app: &str, title: &str, address: &str, mark: u64, is_dialog: bool| {
        let line = Element { value: Some(address.into()), ..there(Role::Field, "Address and search bar", 1) };
        let s = Sees::new(vec![line]);
        let mut tree = s.b.screen.world().tree.clone();
        tree.app.id = AppId(app.into());
        let window = tree.window.as_mut().unwrap();
        (window.title, window.is_dialog) = (title.into(), is_dialog);
        Scene { window: Some(WindowMark(mark)), ..Scene::new(tree) }
    };
    let (chrome, film) = ("com.google.Chrome", "film.example/a");
    let before = scene(chrome, "playing 0:47", film, 1, false);
    assert!(is_same_screen(&before, &scene(chrome, "playing 0:48", film, 1, false)));
    for (now, why) in [
        (scene(chrome, "PAUSED 0:48", film, 1, false), "it says something else"),
        (scene(chrome, "playing 0:48 for $5", film, 1, false), "an amount"),
        (scene(chrome, "playing 0:48", "film.example/b", 1, false), "another page"),
        (scene(chrome, "playing 0:48", film, 2, false), "another window"),
        (scene(chrome, "playing 0:48", film, 1, true), "it asks something"),
    ] {
        assert!(!is_same_screen(&before, &now), "{why}");
    }
    for (one, other, is_same) in [
        ("(3) Inbox", "(12) Inbox", true),
        ("Film 1:02:33 - Chrome", "Film 1:02:34 - Chrome", true),
        ("Pay 10", "Pay 1000", false),
        ("Order 1:5", "Order 1:6", false),
        ("Level 1", "Level 2", false),
        ("(abc) x", "(abd) x", false),
        ("2026 12", "2026 13", false),
    ] {
        let page = |title: &str| scene(chrome, title, film, 1, false);
        assert_eq!(is_same_screen(&page(one), &page(other)), is_same, "{one} | {other}");
    }
    let asks = |number: u32| scene(chrome, &format!("Delete file {number}?"), film, 1, true);
    assert!(!is_same_screen(&asks(1), &asks(2)), "in a question every sign counts");
    let paper = |number: u32| scene("com.apple.TextEdit", &format!("Untitled {number}"), "", 1, false);
    assert!(!is_same_screen(&paper(1), &paper(2)), "two papers");
}
