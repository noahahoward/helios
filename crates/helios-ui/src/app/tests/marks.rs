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

/// What lies on the screen beside Helios. It notes who asks.
#[derive(Default)]
pub(super) struct FakeAround {
    pub(super) asks: std::sync::atomic::AtomicBool,
    /// While a test holds it, no check ends.
    hangs: Mutex<()>,
    asked_on: Mutex<Vec<std::thread::ThreadId>>,
}

impl helios_platform::Surroundings for FakeAround {
    fn clipboard(&self) -> Option<String> {
        None
    }
    fn is_secret_typed(&self) -> bool {
        false
    }
    fn owner_at(&self, _: helios_core::Point) -> Option<u32> {
        None
    }
    fn is_english(&self) -> bool {
        true
    }
    fn display_at(&self, _: helios_core::Point) -> Option<Rect> {
        None
    }
    fn system_asks(&self) -> bool {
        self.asked_on.lock().unwrap().push(std::thread::current().id());
        let _free = self.hangs.lock().unwrap_or_else(|broken| broken.into_inner());
        self.asks.load(SeqCst)
    }
}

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
    /// Hands marks over as a task does, from a thread of its own, and says what it was told.
    fn hand_over(&self, marks: Vec<Pointed>) -> Result<(), &'static str> {
        let pointing = self.marks();
        let task = std::thread::spawn(move || pointing.show(marks));
        self.until("an answer", |_| task.is_finished());
        task.join().unwrap()
    }
    #[track_caller]
    fn shows(&self, control: &Control) {
        assert_eq!(self.hand_over(vec![control.mark()]), Ok(()));
        self.until("the mark is up", |b| b.slate.is_showing_round(HERE));
    }
    /// New marks are handed over and must not come up, and the task must hear of it.
    #[track_caller]
    fn nothing_comes_up(&self, when: &str) {
        assert!(self.hand_over(vec![Control::at(HERE).mark()]).is_err(), "{when}: called drawn");
        self.for_a_while();
        assert!(!self.slate.is_showing() && !self.marks().is_up() && !self.app.marks_are_timed(), "{when}");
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
    assert!(b.hand_over(vec![control.mark()]).is_err()); // what the task still had to say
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
    b.nothing_comes_up("locked");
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
    assert_eq!(b.hand_over(vec![second.mark()]), Ok(()));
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

/// Whoever caused it, and however: the window of the question is what counts.
#[test]
fn a_question_of_the_system_takes_the_marks_down_for_good_and_once_it_is_gone_marks_work_at_once() {
    let b = Bench::known("marks-asked");
    let control = Control::at(HERE);
    b.shows(&control);
    b.around.asks.store(true, SeqCst);
    b.until("they are gone", |b| !b.slate.is_showing() && !b.app.marks_are_timed() && !b.marks().is_up());
    b.around.asks.store(false, SeqCst);
    b.for_a_while();
    assert!(!b.slate.is_showing(), "they do not come back");
    b.shows(&control);
    let me = std::thread::current().id();
    let asked_on = b.around.asked_on.lock().unwrap().clone();
    assert!(!asked_on.is_empty() && asked_on.iter().all(|thread| *thread != me), "never on the thread of the windows");
}

/// Between the request and its window there is a gap, whoever asks.
#[test]
fn a_request_from_the_task_takes_the_marks_down_and_keeps_new_ones_away_for_a_moment() {
    let b = Bench::known("marks-task-asks");
    b.shows(&Control::at(HERE));
    let permissions = b.app.permissions.clone();
    std::thread::spawn(move || permissions.ask(Permission::Screen, None)).join().unwrap();
    b.until("they are gone", |b| !b.slate.is_showing() && !b.app.marks_are_timed());
    b.nothing_comes_up("just asked");
    std::thread::sleep(QUIET_HERE);
    b.shows(&Control::at(HERE));
}

#[test]
fn every_request_from_the_windows_takes_the_marks_down_at_once() {
    type Request = fn(&super::camera::Seen);
    let paths: [(&str, Request); 4] = [
        ("permission", |s| s.bench.app.ask_permission(1)),
        ("allow-app", |s| s.bench.app.allow_app(0)),
        ("add-app", |s| {
            *s.bench.desk.files.borrow_mut() = vec!["/Applications/Notes.app".into()];
            s.bench.app.add_app();
        }),
        ("camera", |s| {
            s.bench.app.open_bar();
            s.click();
            assert_eq!(s.camera.asked(), 1);
            assert!(!s.bench.slate.is_showing(), "at once");
        }),
    ];
    for (name, request) in paths {
        let seen = super::camera::Seen::new(&format!("marks-{name}"));
        let b = &seen.bench;
        b.app.access.borrow_mut().remember(AppId("safari".into()), "Safari".into());
        b.shows(&Control::at(HERE));
        request(&seen);
        b.turn();
        assert!(!b.slate.is_showing(), "{name}");
        seen.camera.answer(false);
        b.nothing_comes_up(name);
        std::thread::sleep(QUIET_HERE);
        b.shows(&Control::at(HERE));
    }
}

/// The task says "drawn" only of what is on the screen.
#[test]
fn what_is_not_on_the_screen_is_not_called_drawn() {
    let b = Bench::working("marks-honest");
    // Nobody turns the wheel of the windows.
    let pointing = b.marks();
    let control = Control::at(HERE);
    let marks = vec![control.mark()];
    assert!(std::thread::spawn(move || pointing.show(marks)).join().unwrap().is_err(), "no answer is no");
    b.for_a_while();
    assert!(!b.slate.is_showing() && !b.marks().is_up(), "and they do not come up later");
    // Held back by a card.
    let asked = b.request(Category::Send);
    b.nothing_comes_up("a card");
    b.app.approvals.close();
    b.until("the card goes", |b| b.app.card_shown.get().is_none());
    asked.join().unwrap();
    b.for_a_while();
    assert!(!b.slate.is_showing(), "nor after the card");
    // Covered, so nothing of it would be seen.
    control.at.lock().unwrap().as_mut().unwrap().is_seen = false;
    assert!(b.hand_over(vec![control.mark()]).is_err());
}

/// An app that waits on a question of macOS may not answer about its controls. Asking whether there is one must not wait
/// with it.
#[test]
fn a_look_that_hangs_does_not_delay_the_check() {
    let b = Bench::known("marks-hang");
    let control = Control::at(HERE);
    b.shows(&control);
    let hangs = control.gate.lock().unwrap();
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(1) {
        b.turn();
        assert!(b.slate.is_showing(), "the system still asks nothing");
        sleep(Duration::from_millis(5));
    }
    b.around.asks.store(true, SeqCst);
    let asked = Instant::now();
    b.until("they are gone", |b| !b.slate.is_showing() && !b.marks().is_up());
    assert!(asked.elapsed() < Duration::from_millis(600), "{:?}", asked.elapsed());
    drop(hangs);
}

/// A short hiccup of the check must not cost the user the marks, and nothing is shown while nobody can say.
#[test]
fn an_old_check_hides_the_marks_and_a_fresh_one_brings_them_back() {
    let b = Bench::known("marks-old");
    b.shows(&Control::at(HERE));
    let around = b.around.clone();
    let hiccup = around.hangs.lock().unwrap();
    b.until("they are hidden", |b| !b.slate.is_showing());
    b.for_a_while();
    assert!(!b.slate.is_showing() && b.marks().is_up() && b.app.marks_are_timed(), "hidden, not taken down");
    drop(hiccup);
    b.until("they are back", |b| b.slate.is_showing_round(HERE));
}

#[test]
fn of_several_marks_all_are_on_the_screen_or_none_are_called_drawn() {
    let b = Bench::known("marks-all");
    let (seen, covered) = (Control::at(HERE), Control::at(THERE));
    covered.at.lock().unwrap().as_mut().unwrap().is_seen = false;
    assert!(b.hand_over(vec![seen.mark(), covered.mark()]).is_err());
    b.for_a_while();
    assert!(!b.slate.is_showing() && !b.marks().is_up() && !b.app.marks_are_timed());
}
