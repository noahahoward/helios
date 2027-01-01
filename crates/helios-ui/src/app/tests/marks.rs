//! Marks as the user meets them: a task hands them over, and the windows that would show them only write down what they are
//! given.
use super::*;
use helios_actions::Category;
use helios_core::Rect;
use helios_platform::marks::{Item, Place, Pointed, Pointing, Shape, Sheet, Slate};
use std::{cell::RefCell, rc::Rc, sync::atomic::Ordering::SeqCst, thread::sleep};

const ESCAPE: Keys = Keys { code: crate::keys::ESCAPE, modifiers: 0 };

#[derive(Default)]
struct Wall {
    drawn: Vec<Sheet>,
    is_held_back: bool,
    /// Everything that could be seen at any moment.
    seen: Vec<Vec<Sheet>>,
}

impl Wall {
    fn look(&mut self) {
        if !self.is_held_back && !self.drawn.is_empty() {
            self.seen.push(self.drawn.clone());
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct FakeSlate(Rc<RefCell<Wall>>);

impl Slate for FakeSlate {
    fn draw(&mut self, sheets: &[Sheet]) {
        let mut wall = self.0.borrow_mut();
        wall.drawn = sheets.to_vec();
        wall.look();
    }
    fn hold_back(&mut self, on: bool) {
        let mut wall = self.0.borrow_mut();
        wall.is_held_back = on;
        wall.look();
    }
}

/// Whether a ring of one of these sheets goes round this point.
fn is_round(sheets: &[Sheet], x: f64, y: f64) -> bool {
    fn strokes(item: &Item, x: f64, y: f64) -> bool {
        match item {
            Item::Stroke { points, .. } => {
                let inside = |values: Vec<f64>, value: f64| values.iter().any(|v| *v < value) && values.iter().any(|v| *v > value);
                inside(points.iter().map(|point| point.x).collect(), x) && inside(points.iter().map(|point| point.y).collect(), y)
            }
            Item::Group { items, .. } => items.iter().any(|item| strokes(item, x, y)),
            _ => false,
        }
    }
    sheets.iter().any(|sheet| sheet.items.iter().any(|item| strokes(item, x, y)))
}

impl FakeSlate {
    /// Whether anything is to be seen now.
    fn is_showing(&self) -> bool {
        let wall = self.0.borrow();
        !wall.is_held_back && !wall.drawn.is_empty()
    }
    fn is_showing_round(&self, place: Rect) -> bool {
        self.is_showing() && is_round(&self.0.borrow().drawn, place.x + place.width / 2.0, place.y + place.height / 2.0)
    }
    fn forget(&self) {
        self.0.borrow_mut().seen.clear();
    }
    fn has_seen_round(&self, place: Rect) -> bool {
        self.0.borrow().seen.iter().any(|sheets| is_round(sheets, place.x + place.width / 2.0, place.y + place.height / 2.0))
    }
}

const HERE: Rect = Rect { x: 100.0, y: 100.0, width: 60.0, height: 20.0 };
const THERE: Rect = Rect { x: 600.0, y: 400.0, width: 60.0, height: 20.0 };

/// A control as the follower sees it. A look waits while the test holds `gate`.
#[derive(Clone)]
struct Control {
    at: Arc<Mutex<Option<Place>>>,
    gate: Arc<Mutex<()>>,
    looks: Arc<std::sync::atomic::AtomicUsize>,
}

impl Control {
    fn at(rect: Rect) -> Self {
        Self { at: Arc::new(Mutex::new(Some(Place { rect, is_seen: true }))), gate: Arc::default(), looks: Arc::default() }
    }
    fn moves(&self, rect: Rect) {
        *self.at.lock().unwrap() = Some(Place { rect, is_seen: true });
    }
    fn goes(&self) {
        *self.at.lock().unwrap() = None;
    }
    fn mark(&self) -> Pointed {
        let (me, at) = (self.clone(), self.at.lock().unwrap().unwrap());
        let look = move || {
            me.looks.fetch_add(1, SeqCst);
            let _open = me.gate.lock().unwrap_or_else(|broken| broken.into_inner());
            *me.at.lock().unwrap()
        };
        Pointed { shape: Shape::Ring, words: "Share".into(), at, look: Box::new(look) }
    }
}

impl Bench {
    fn marks(&self) -> Arc<dyn Pointing> {
        self.app.model.borrow().given().marks
    }
    fn lock_screen(&self, locked: bool) {
        let arbiter = self.app.model.borrow().arbiter.clone();
        if locked { arbiter.hold(Hold::Locked) } else { arbiter.release(Hold::Locked) }
    }
    fn shows(&self, control: &Control) {
        self.marks().show(vec![control.mark()]);
        self.until("the mark is up", |b| b.slate.is_showing_round(HERE));
    }
    fn for_a_while(&self) {
        let end = Instant::now() + Duration::from_millis(400);
        while Instant::now() < end {
            self.turn();
            sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn what_a_task_shows_is_drawn_and_follows_its_control() {
    let b = Bench::known("marks-follow");
    let control = Control::at(HERE);
    b.for_a_while();
    assert!(!b.slate.is_showing() && !b.app.marks_are_timed() && !b.marks().is_up(), "no timer without marks");
    b.shows(&control);
    assert!(b.marks().is_up() && b.app.marks_are_timed());
    control.moves(THERE);
    b.until("it has moved", |b| b.slate.is_showing_round(THERE) && !b.slate.is_showing_round(HERE));
}

#[test]
fn a_control_that_is_gone_loses_its_mark_and_then_nothing_runs() {
    let b = Bench::known("marks-gone");
    let control = Control::at(HERE);
    b.shows(&control);
    control.goes();
    b.until("the mark goes", |b| !b.slate.is_showing() && !b.app.marks_are_timed() && !b.marks().is_up());
    let looks = control.looks.load(SeqCst);
    b.for_a_while();
    assert_eq!(control.looks.load(SeqCst), looks, "nobody asks any more");
}

/// A card may have stood for a long time. Nothing is ever shown where the control was before it.
#[test]
fn a_card_hides_the_marks_and_once_it_is_closed_they_are_at_the_new_place() {
    let b = Bench::working("marks-card");
    let control = Control::at(HERE);
    b.shows(&control);
    let asked = b.request(Category::Send);
    assert!(!b.slate.is_showing(), "not over or beside a question");
    // The look hangs, so nobody knows yet that it has moved.
    let closed = control.gate.lock().unwrap();
    control.moves(THERE);
    b.slate.forget();
    b.app.approvals.close();
    b.until("the card goes", |b| b.app.card_shown.get().is_none());
    asked.join().unwrap();
    b.for_a_while();
    assert!(!b.slate.is_showing(), "not before a new look");
    drop(closed);
    b.until("the mark is back", |b| b.slate.is_showing_round(THERE));
    assert!(!b.slate.has_seen_round(HERE));
}

#[test]
fn nothing_is_to_be_seen_while_a_dialog_is_open() {
    let b = Bench::known("marks-dialog");
    b.shows(&Control::at(HERE));
    assert!(b.shortcuts.has(ESCAPE), "Escape takes them down");
    let (slate, shortcuts) = (b.slate.clone(), b.shortcuts.clone());
    let was = b.app.ask(|_| (slate.is_showing(), shortcuts.has(ESCAPE)));
    assert_eq!(was, (false, false), "hidden, and Escape belongs to the question");
    b.until("they are back", |b| b.slate.is_showing() && b.shortcuts.has(ESCAPE));
}

#[test]
fn escape_takes_the_marks_down_and_the_bar_keeps_its_own_escape() {
    let b = Bench::known("marks-escape");
    assert!(!b.shortcuts.has(ESCAPE));
    b.shows(&Control::at(HERE));
    b.app.open_bar();
    assert!(!b.shortcuts.has(ESCAPE) && b.slate.is_showing(), "the bar is no question");
    b.app.close_bar(true);
    assert!(b.shortcuts.has(ESCAPE));
    b.shortcuts.press(ESCAPE);
    b.until("they are gone", |b| !b.slate.is_showing() && !b.shortcuts.has(ESCAPE) && !b.marks().is_up());
    assert_eq!(b.app.model.borrow().arbiter.stops(), 0, "nothing was stopped, there was nothing to stop");
}

/// What a task shows stays after it has ended, and until then the stop key is the task's.
#[test]
fn a_stop_takes_them_down_and_what_comes_after_it_stays_away() {
    let b = Bench::working("marks-stop");
    let control = Control::at(HERE);
    b.shows(&control);
    b.app.command(Command::Stop);
    b.marks().show(vec![control.mark()]); // what the task still had to say
    b.until("they are gone", |b| !b.slate.is_showing() && !b.marks().is_up() && !b.app.marks_are_timed());
    b.end.send(Phase::Stopped).unwrap();
    b.until("the stop is over", |b| !b.app.model.borrow().can_stop());
    b.for_a_while();
    assert!(!b.slate.is_showing() && !b.shortcuts.has(ESCAPE));
}

#[test]
fn locking_the_screen_takes_them_down_and_none_are_put_up_behind_it() {
    let b = Bench::known("marks-lock");
    let control = Control::at(HERE);
    b.shows(&control);
    b.lock_screen(true);
    b.until("they are gone", |b| !b.slate.is_showing() && !b.marks().is_up());
    b.marks().show(vec![control.mark()]);
    b.for_a_while();
    assert!(!b.slate.is_showing() && !b.marks().is_up());
    b.lock_screen(false);
    b.for_a_while();
    assert!(!b.slate.is_showing(), "they do not come back");
}

#[test]
fn newer_marks_take_the_place_of_those_whose_look_still_hangs_and_clear_takes_all() {
    let b = Bench::known("marks-newer");
    let first = Control::at(HERE);
    let stuck = first.gate.lock().unwrap();
    b.shows(&first);
    let second = Control::at(THERE);
    b.marks().show(vec![second.mark()]);
    b.until("the newer ones", |b| b.slate.is_showing_round(THERE) && !b.slate.is_showing_round(HERE));
    drop(stuck);
    b.for_a_while();
    assert!(b.slate.is_showing_round(THERE) && !b.slate.is_showing_round(HERE));
    b.marks().clear();
    b.until("none", |b| !b.slate.is_showing() && !b.app.marks_are_timed());
}

#[test]
fn quitting_takes_them_down() {
    let b = Bench::known("marks-quit");
    b.shows(&Control::at(HERE));
    assert!(b.desk.tell(DeskNews::Quit));
    assert!(!b.slate.is_showing() && !b.app.marks_are_timed());
}

/// The usual way: a task shows something, answers and ends, and the marks stay for a while.
#[test]
fn once_the_task_has_answered_the_marks_stay_and_escape_takes_down_only_them() {
    let b = Bench::working("marks-after");
    b.shows(&Control::at(HERE));
    b.end.send(Phase::Done("There.".into())).unwrap();
    b.until("it has ended", |b| !b.app.model.borrow().is_running());
    assert!(b.slate.is_showing() && b.shortcuts.has(ESCAPE));
    b.shortcuts.press(ESCAPE);
    b.until("they are gone", |b| !b.slate.is_showing() && !b.shortcuts.has(ESCAPE));
    let model = b.app.model.borrow();
    assert_eq!((model.arbiter.stops(), &model.activity().phase), (0, &Phase::Done("There.".into())));
}

#[test]
fn escape_while_the_task_still_works_stops_it_and_the_marks_go() {
    let b = Bench::working("marks-while-working");
    b.shows(&Control::at(HERE));
    b.shortcuts.press(ESCAPE);
    b.until("they are gone", |b| !b.slate.is_showing() && !b.marks().is_up());
    assert_eq!(b.app.model.borrow().arbiter.stops(), 1);
}

/// macOS has more questions than Helios has cards, and no mark may lie beside any of them: every request that can raise
/// one takes the marks away, and none come until it is over.
#[test]
fn before_macos_may_ask_anything_the_marks_go_and_none_come_until_it_is_over() {
    type Request = fn(&super::camera::Seen);
    let row = |what| words::PERMISSIONS.iter().position(|one| *one == what).unwrap() as i32;
    let paths: [(&str, Request, Request); 7] = [
        ("control", |s| s.bench.app.ask_permission(0), |s| s.bench.permissions.allow("notes")),
        ("screen", |s| s.bench.app.ask_permission(1), |s| s.bench.permissions.set(|granted| granted.screen = true)),
        ("microphone", |s| s.bench.app.ask_permission(2), |s| s.bench.permissions.set(|granted| (granted.microphone, granted.dictation) = (true, true))),
        ("camera-row", |s| s.bench.app.ask_permission(3), |s| s.bench.permissions.set(|granted| granted.camera = true)),
        ("allow-app", |s| s.bench.app.allow_app(0), |s| s.bench.permissions.allow("safari")),
        (
            "add-app",
            |s| {
                *s.bench.desk.files.borrow_mut() = vec!["/Applications/Notes.app".into()];
                s.bench.app.add_app();
            },
            |s| s.bench.permissions.allow("notes"),
        ),
        (
            "camera-button",
            |s| {
                s.bench.app.open_bar();
                s.bench.slate.forget(); // the bar is no question, and beside it they may be
                s.click();
                assert_eq!(s.camera.asked(), 1);
                assert!(!s.bench.slate.is_showing(), "at once, not at the next tick");
            },
            |s| s.camera.answer(true),
        ),
    ];
    assert_eq!([row(Permission::Control), row(Permission::Screen), row(Permission::Microphone), row(Permission::Camera)], [0, 1, 2, 3]);
    for (name, request, answer) in paths {
        let seen = super::camera::Seen::new(&format!("marks-{name}"));
        let b = &seen.bench;
        // An app in the list that may not be used yet.
        b.app.access.borrow_mut().remember(AppId("safari".into()), "Safari".into());
        let control = Control::at(HERE);
        b.shows(&control);
        b.slate.forget();
        request(&seen);
        assert!(!b.slate.is_showing(), "{name}");
        b.marks().show(vec![control.mark()]);
        b.for_a_while();
        assert!(!b.slate.is_showing() && !b.slate.has_seen_round(HERE) && !b.marks().is_up() && !b.app.marks_are_timed(), "{name}");
        answer(&seen);
        b.until("the wait is over", |b| !b.app.access.borrow().may_be_asking() && !b.app.camera_unanswered());
        b.shows(&control);
    }
}

/// A click can be taken back, the question of macOS cannot.
#[test]
fn the_cameras_question_counts_until_it_is_answered() {
    let seen = super::camera::Seen::new("marks-taken-back");
    let b = &seen.bench;
    b.app.open_bar();
    seen.click();
    seen.click();
    b.marks().show(vec![Control::at(HERE).mark()]);
    b.for_a_while();
    assert!(!b.slate.is_showing());
    seen.camera.answer(false);
    b.until("answered", |b| !b.app.camera_unanswered());
    b.shows(&Control::at(HERE));
}

impl Bench {
    /// New marks are handed over and must not come up.
    #[track_caller]
    fn nothing_comes_up(&self, when: &str) {
        self.marks().show(vec![Control::at(HERE).mark()]);
        self.for_a_while();
        assert!(!self.slate.is_showing() && !self.marks().is_up(), "{when}");
    }
}

/// The second request must not make the first forgotten: its question is still on the screen.
#[test]
fn of_two_requests_both_have_to_be_over() {
    let seen = super::camera::Seen::new("marks-two");
    let b = &seen.bench;
    b.app.ask_permission(1); // the screen
    b.app.ask_permission(0); // using apps
    b.nothing_comes_up("both open");
    b.permissions.allow("notes");
    b.until("the second is over", |b| !b.app.access.borrow().is_waiting());
    b.nothing_comes_up("the screen has not been answered");
    b.permissions.set(|granted| granted.screen = true);
    b.until("over", |b| !b.app.access.borrow().may_be_asking());
    b.shows(&Control::at(HERE));

    b.app.open_bar();
    seen.click();
    b.app.ask_permission(2); // the microphone
    seen.camera.answer(true);
    b.until("the camera is answered", |b| !b.app.camera_unanswered());
    b.nothing_comes_up("the microphone has not been answered");
    // Half of it is no answer: a second question may follow.
    b.permissions.set(|granted| granted.microphone = true);
    b.for_a_while();
    std::thread::sleep(Duration::from_millis(800));
    b.nothing_comes_up("speech recognition has not been answered");
    b.permissions.set(|granted| granted.dictation = true);
    b.until("over", |b| !b.app.access.borrow().may_be_asking());
    b.shows(&Control::at(HERE));
}
