use super::*;
use helios_core::StopReason;
use helios_platform::Element;
use helios_test::{FakeFeed, FakePermissions, FakeScreen, control};

struct Bench {
    eyes: Eyes,
    feed: Arc<FakeFeed>,
    permissions: FakePermissions,
    arbiter: Arbiter,
    signal: StopSignal,
    scene: Scene,
}

impl Bench {
    fn new() -> Self {
        let (feed, permissions, arbiter, signal) = (FakeFeed::new(), FakePermissions::default(), Arbiter::default(), StopSignal::default());
        permissions.set(|granted| granted.screen = true);
        let eyes = Eyes::new(feed.clone(), Arc::new(permissions.clone()), &arbiter, &signal);
        let tree = FakeScreen::new("com.apple.Safari", "Safari", vec![control(Role::Button, "Play", 0)]).world().tree.clone();
        Self { eyes, feed, permissions, arbiter, signal, scene: Scene::new(tree) }
    }
    fn see(&self, sight: &mut Sight) -> (bool, &'static str) {
        let (view, why) = sight.see(&self.scene, Instant::now(), &self.arbiter);
        (view.is_some(), why)
    }
    fn move_window(&mut self, to: Rect) {
        self.scene.tree.window.as_mut().unwrap().frame = to;
    }
}

const FIRST: &str = "watch Safari 0 0 800 600";

#[test]
fn one_feed_for_as_long_as_the_window_stays() {
    let mut b = Bench::new();
    {
        let mut sight = b.eyes.open();
        assert!(!b.feed.is_on(), "nothing runs before the first look");
        for _ in 0..3 {
            assert_eq!(b.see(&mut sight), (true, SHOWN));
        }
        assert_eq!(b.feed.log(), [FIRST]);
    }
    assert!(!b.feed.is_on(), "it ends with the task");
    b.feed.log();
    let mut sight = b.eyes.open();
    let shows = |b: &Bench, sight: &mut Sight| sight.see(&b.scene, Instant::now(), &b.arbiter).0.unwrap().picture.captured;
    shows(&b, &mut sight);
    // A little to the side is the same, to the other display is not.
    for (x, wanted) in [(1.0, vec![FIRST]), (-900.0, vec!["watch Safari -900 0 800 600"])] {
        b.scene.tree.window.as_mut().unwrap().frame.x = x;
        let captured = shows(&b, &mut sight);
        assert_eq!((b.feed.log(), captured.x), (wanted.iter().map(|line| line.to_string()).collect(), x.min(0.0)));
    }
}

/// A menu may hang out of the window, so the picture needs other edges.
#[test]
fn an_open_menu_gets_a_picture_of_its_own() {
    let mut b = Bench::new();
    let (eyes, feed) = (Eyes::new(b.feed.clone(), Arc::new(b.permissions.clone()), &b.arbiter, &b.signal), b.feed.clone());
    let mut sight = eyes.open();
    b.see(&mut sight);
    let hangs = Rect::new(700.0, 500.0, 200.0, 300.0);
    b.scene.tree.menu_is_open = true;
    b.scene.tree.elements.push(Element { visible: Some(hangs), ..control(Role::MenuItem, "Quality", 1) });
    assert!(b.see(&mut sight).0 && b.see(&mut sight).0);
    b.scene.tree.menu_is_open = false;
    b.see(&mut sight);
    assert_eq!(feed.log().len(), 3, "with the menu, and again without it");
}

#[test]
fn nothing_is_captured_without_the_permission() {
    let b = Bench::new();
    b.permissions.set(|granted| granted.screen = false);
    assert_eq!(b.permissions.log().len(), 0, "nobody is asked before a model wants to look");
    for _ in 0..2 {
        let mut sight = b.eyes.open();
        assert_eq!((b.see(&mut sight), b.see(&mut sight)), ((false, NOT_ALLOWED), (false, NOT_ALLOWED)));
    }
    assert_eq!((b.permissions.log(), b.feed.log().len()), (vec!["ask Screen".to_string()], 0), "asked once, and nothing begun");
    // Given in the middle of a task, and taken away again.
    let mut sight = b.eyes.open();
    b.see(&mut sight);
    b.permissions.set(|granted| granted.screen = true);
    assert!(b.see(&mut sight).0 && b.feed.is_on());
    b.permissions.set(|granted| granted.screen = false);
    assert_eq!((b.see(&mut sight), b.feed.is_on()), ((false, NOT_ALLOWED), false));
}

#[test]
fn a_stop_a_pause_and_a_lock_end_it_at_once() {
    for reason in [Hold::User, Hold::Button, Hold::Locked, Hold::Stopped] {
        let b = Bench::new();
        let mut sight = b.eyes.open();
        b.see(&mut sight);
        b.arbiter.hold(Hold::Voice);
        assert!(b.feed.is_on(), "a voice only waits");
        b.arbiter.hold(reason);
        assert!(!b.feed.is_on(), "{reason:?}");
        assert_eq!(b.see(&mut sight), (false, NO_PICTURE), "nor does it begin while that lasts");
        assert!(!b.feed.is_on());
        b.arbiter.release(reason);
        b.arbiter.release(Hold::User);
        assert!(b.see(&mut sight).0, "{reason:?}: it goes on afterwards");
    }
    let b = Bench::new();
    let mut sight = b.eyes.open();
    b.see(&mut sight);
    b.signal.trip(StopReason::Hotkey);
    assert!(!b.feed.is_on());
}

/// The stop comes while the feed is being started, so there was nothing yet to be stopped.
#[test]
fn a_lock_during_the_start_wins() {
    let b = Bench::new();
    let (arbiter, mut sight) = (b.arbiter.clone(), b.eyes.open());
    b.feed.before_it_begins(move || arbiter.session(true));
    assert_eq!((b.see(&mut sight), b.feed.is_on()), ((false, NO_PICTURE), false));
}

#[test]
fn what_the_user_has_ended_stays_ended() {
    let b = Bench::new();
    let mut sight = b.eyes.open();
    b.see(&mut sight);
    b.feed.ends(ErrorCode::ScreenNotAllowed);
    assert_eq!((b.see(&mut sight), b.see(&mut sight)), ((false, ENDED), (false, ENDED)));
    assert_eq!(b.feed.log(), [FIRST], "not begun again");
    drop(sight);
    assert!(b.see(&mut b.eyes.open()).0, "the next task may look again");
}

#[test]
fn what_the_system_has_ended_begins_again() {
    let b = Bench::new();
    let mut sight = b.eyes.open();
    b.see(&mut sight);
    b.feed.ends(ErrorCode::Unsupported);
    assert!(b.see(&mut sight).0, "in the same turn");
    b.feed.log();
    // macOS asks the user something and nothing comes. That must not hold up every step.
    b.feed.refuses(Some(ErrorCode::Unsupported));
    b.feed.ends(ErrorCode::Unsupported);
    assert_eq!((b.see(&mut sight), b.see(&mut sight), b.see(&mut sight)), ((false, NO_PICTURE), (false, NO_PICTURE), (false, NO_PICTURE)));
    assert_eq!(b.feed.log(), ["watch Safari 0 0 800 600"], "tried once and not three times");
}

/// Twice as many pixels, a display to the left of the main one: neither changes where a place in the picture is.
#[test]
fn places_are_places_on_the_screen() {
    let mut b = Bench::new();
    b.move_window(Rect::new(-1500.0, 100.0, 1000.0, 500.0));
    let mut sight = b.eyes.open();
    let view = sight.see(&b.scene, Instant::now(), &b.arbiter).0.unwrap();
    assert_eq!(
        (view.place(0, 0), view.place(500, 500), view.place(100, 900)),
        (Point::new(-1500.0, 100.0), Point::new(-1000.0, 350.0), Point::new(-1400.0, 550.0))
    );
    assert!(view.window.contains(view.place(1000, 1000)), "the last point is still inside");
    let small = View {
        picture: Picture { rgba: vec![0; 4], width: 1, height: 1, ..view.picture.clone() },
        jpeg: vec![],
        window: view.window,
        is_screen: false,
        is_unlisted: false,
        at: view.at,
        feed: b.feed.clone(),
    };
    assert_eq!(small.place(500, 500), view.place(500, 500), "however many pixels it has");
}

/// The whole display, with one feed for as long as the display stays, whatever the window does.
#[test]
fn the_screen_is_one_feed_for_each_display() {
    let mut b = Bench::new();
    let hides: helios_platform::feed::Hides = Arc::new(|_, id| id == "com.apple.Passwords");
    let display = Rect::new(0.0, 0.0, 1600.0, 1000.0);
    let eyes = Eyes::new(b.feed.clone(), Arc::new(b.permissions.clone()), &b.arbiter, &b.signal);
    let mut sight = eyes.open();
    let see = |b: &Bench, sight: &mut Sight, display| sight.see_screen(&b.scene, (display, hides.clone()), Instant::now(), &b.arbiter);
    let (view, about) = see(&b, &mut sight, display);
    assert_eq!((view.as_ref().map(|view| (view.is_screen, view.picture.captured)), about), (Some((true, display)), SHOWN_SCREEN));
    b.move_window(Rect::new(100.0, 100.0, 300.0, 300.0));
    assert!(see(&b, &mut sight, display).0.is_some());
    assert_eq!(b.feed.log(), ["screen 0 0 1600 1000"]);
    assert!(b.feed.hides(9, "com.apple.Passwords"));
    // A closer look at the window, and back.
    assert!(!sight.see(&b.scene, Instant::now(), &b.arbiter).0.unwrap().is_screen);
    assert!(see(&b, &mut sight, display).0.is_some());
    assert_eq!(b.feed.log(), ["watch Safari 100 100 300 300", "screen 0 0 1600 1000"]);
    // Even without a window there is a screen to see.
    b.scene.tree.window = None;
    assert!(see(&b, &mut sight, Rect::new(1600.0, 0.0, 800.0, 600.0)).0.is_some_and(|view| view.is_screen));
}
