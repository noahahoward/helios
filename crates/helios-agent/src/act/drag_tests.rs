//! Dragging from any thing to any place in a picture: both ends are judged before anything is pressed, and on any doubt it goes back.
use super::*;
use helios_platform::{State, WindowRef};
use helios_test::World;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const FINDER: &str = "com.apple.finder";
const CHROME: &str = "com.google.Chrome";

/// A control in the window, by its place in it.
fn lies(role: Role, label: &str, (x, y, width, height): (f64, f64, f64, f64)) -> Element {
    let frame = Rect::new(WINDOW.x + x, WINDOW.y + y, width, height);
    Element { frame, visible: Some(frame), actions: vec![], ..control(role, label, 0) }
}
fn kept(role: Role, label: &str, frame: (f64, f64, f64, f64), file: &std::path::Path) -> Element {
    Element { file: Some(file.into()), ..lies(role, label, frame) }
}
fn on_page(role: Role, label: &str, frame: (f64, f64, f64, f64)) -> Element {
    Element { in_page: true, page: "https://example.com/board".into(), ..lies(role, label, frame) }
}
fn thousandths((x, y): (f64, f64)) -> (u16, u16) {
    ((x / WINDOW.width * 1000.0).round() as u16, (y / WINDOW.height * 1000.0).round() as u16)
}
/// From one place of the window to another, in points.
fn drag(from: (f64, f64), to: (f64, f64)) -> Action {
    Action::DragAt { from: thousandths(from), to: thousandths(to) }
}
fn on_screen((x, y): (f64, f64)) -> Point {
    Point { x: WINDOW.x + x, y: WINDOW.y + y }
}
fn is_near(one: Point, other: Point) -> bool {
    (one.x - other.x).hypot(one.y - other.y) < 2.0
}

/// A folder with a file and a folder in it, of one test.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("helios-drag-{name}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("Archive")).unwrap();
        std::fs::write(path.join("report.txt"), "x").unwrap();
        Self(path)
    }
    /// The rows of a file and a folder in one list, and an empty list of the folder beside it.
    fn window(&self) -> Vec<Element> {
        vec![
            kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &self.0.join("report.txt")),
            kept(Role::Row, "Archive", (20.0, 90.0, 200.0, 20.0), &self.0.join("Archive")),
            kept(Role::List, "Files", (0.0, 40.0, 400.0, 500.0), &self.0),
            kept(Role::List, "Old", (400.0, 40.0, 400.0, 500.0), &self.0.join("Archive")),
        ]
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sees(app: &str, elements: Vec<Element>) -> Sees {
    let s = Sees::new(elements);
    {
        let mut world = s.b.screen.world();
        world.tree.app.id = AppId(app.into());
        world.front = world.tree.app.clone();
        world.skips_boxes = true;
    }
    let mut s = s;
    s.b.work.app = s.b.screen.world().tree.app.clone();
    s
}
impl Sees {
    /// Counts the cards, answers them like this, and does `meanwhile` while the first one is up.
    fn cards(&self, answer: Answer, meanwhile: impl Fn(&FakeScreen, &FakeFeed) + Send + Sync + 'static) -> Arc<AtomicUsize> {
        let (count, screen, feed) = (Arc::new(AtomicUsize::new(0)), self.b.screen.clone(), self.feed.clone());
        let seen = count.clone();
        self.b.is_answered.store(true, SeqCst);
        self.answers(answer, move |_| {
            if seen.fetch_add(1, SeqCst) == 0 {
                meanwhile(&screen, &feed);
            }
        });
        count
    }
    /// Whoever lets go at `to` does this. Anywhere else nothing happens.
    fn drops(&self, to: (f64, f64), change: impl Fn(&mut World, &FakeFeed) + Send + Sync + 'static) {
        let (screen, feed) = (self.b.screen.clone(), self.feed.clone());
        self.b.input.on_drag(move |_, now, is_released| {
            if is_released && is_near(now, on_screen(to)) {
                change(&mut screen.world(), &feed);
            }
        });
    }
    /// Once, with the first movement while something hangs on the pointer.
    fn on_the_way(&self, change: impl Fn(&mut World) + Send + Sync + 'static) {
        let (screen, count) = (self.b.screen.clone(), AtomicUsize::new(0));
        self.b.input.on_drag(move |from, now, _| {
            if !is_near(from, now) && count.fetch_add(1, SeqCst) == 0 {
                change(&mut screen.world());
            }
        });
    }
}
/// Where it was let go, if anything was pressed at all.
fn let_go(log: &[String]) -> Option<Point> {
    let up = log.iter().rposition(|line| line == "left up")?;
    let place = log[..up].iter().rev().find_map(|line| line.strip_prefix("move "))?;
    let mut numbers = place.split(' ').map(|number| number.parse().unwrap());
    Some(Point { x: numbers.next()?, y: numbers.next()? })
}
/// Nothing was pressed, or it was taken back to where it came from.
fn nothing_dropped(s: &Sees, from: (f64, f64), why: &str) {
    let log = s.b.input.log();
    assert!(let_go(&log).is_none_or(|at| is_near(at, on_screen(from))), "{why}: {log:?}");
    assert!(s.b.input.held().is_empty(), "{why}");
}

struct Case {
    kind: &'static str,
    app: &'static str,
    elements: Vec<Element>,
    from: (f64, f64),
    to: (f64, f64),
    /// What the app does when it is let go at `to`.
    does: fn(&mut World, &FakeFeed),
    /// The rules ask about it. Otherwise no card may come up.
    asks: bool,
}

fn found<'a>(world: &'a mut World, label: &str) -> &'a mut Element {
    world.find(label).unwrap()
}
fn moves_to(world: &mut World, label: &str, (x, y): (f64, f64)) {
    let element = found(world, label);
    (element.frame.x, element.frame.y) = (WINDOW.x + x, WINDOW.y + y);
    element.visible = Some(element.frame);
}

#[test]
fn drags_any_thing_to_any_place() {
    let folder = Folder::new("table");
    let rows = |labels: [&str; 3]| {
        labels.iter().enumerate().map(|(at, label)| lies(Role::Row, label, (20.0, 100.0 + 30.0 * at as f64, 200.0, 20.0))).collect::<Vec<_>>()
    };
    let cases = [
        Case {
            kind: "a file onto a folder",
            app: FINDER,
            elements: folder.window(),
            from: (60.0, 70.0),
            to: (60.0, 100.0),
            does: |world, _| world.tree.elements.retain(|one| one.label != "report.txt"),
            asks: true,
        },
        Case {
            kind: "a file onto an empty part of a window",
            app: FINDER,
            elements: folder.window(),
            from: (60.0, 70.0),
            to: (600.0, 300.0),
            does: |world, _| moves_to(world, "report.txt", (500.0, 290.0)),
            asks: true,
        },
        Case {
            kind: "a row in a list that is put in order",
            app: TEXTEDIT,
            elements: rows(["One", "Two", "Three"]),
            from: (120.0, 170.0),
            to: (120.0, 102.0),
            does: |world, _| {
                moves_to(world, "Three", (20.0, 100.0));
                moves_to(world, "One", (20.0, 130.0));
                moves_to(world, "Two", (20.0, 160.0));
            },
            asks: false,
        },
        Case {
            kind: "a card into an empty column of a web page",
            app: CHROME,
            elements: vec![on_page(Role::Text, "Fix the door", (20.0, 100.0, 150.0, 20.0)), on_page(Role::Group, "Done", (500.0, 60.0, 200.0, 400.0))],
            from: (60.0, 110.0),
            to: (600.0, 300.0),
            does: |world, _| moves_to(world, "Fix the door", (520.0, 100.0)),
            asks: true,
        },
        Case {
            kind: "a clip onto a lane of a timeline at a certain place",
            app: TEXTEDIT,
            elements: vec![lies(Role::Image, "Verse", (100.0, 100.0, 80.0, 20.0)), lies(Role::Group, "Drums", (0.0, 200.0, 800.0, 40.0))],
            from: (140.0, 110.0),
            to: (520.0, 220.0),
            does: |world, _| moves_to(world, "Verse", (480.0, 210.0)),
            asks: false,
        },
        Case {
            kind: "a shape on a canvas",
            app: TEXTEDIT,
            elements: vec![lies(Role::Area, "", (0.0, 40.0, 800.0, 500.0))],
            from: (100.0, 100.0),
            to: (600.0, 400.0),
            does: |_, feed| {
                feed.paint(Rect::new(WINDOW.x + 80.0, WINDOW.y + 80.0, 40.0, 40.0), 30);
                feed.paint(Rect::new(WINDOW.x + 580.0, WINDOW.y + 380.0, 40.0, 40.0), 220);
            },
            asks: true,
        },
        Case {
            kind: "a slider",
            app: TEXTEDIT,
            elements: vec![lies(Role::Slider, "Volume", (100.0, 300.0, 300.0, 20.0))],
            from: (120.0, 310.0),
            to: (380.0, 310.0),
            does: |world, _| found(world, "Volume").value = Some("90".into()),
            asks: false,
        },
        Case {
            kind: "a slider of a web page",
            app: CHROME,
            elements: vec![on_page(Role::Slider, "Loudness", (100.0, 300.0, 300.0, 20.0))],
            from: (120.0, 310.0),
            to: (380.0, 310.0),
            does: |world, _| found(world, "Loudness").value = Some("90".into()),
            asks: false,
        },
        Case {
            kind: "a frame that selects several things",
            app: TEXTEDIT,
            elements: {
                let mut all = rows(["One", "Two", "Three"]);
                all.push(lies(Role::List, "Things", (0.0, 40.0, 500.0, 400.0)));
                all
            },
            from: (300.0, 70.0),
            to: (30.0, 170.0),
            does: |world, _| world.tree.elements.iter_mut().take(3).for_each(|one| one.states.push(State::Selected)),
            asks: true,
        },
    ];
    for case in cases {
        let mut s = sees(case.app, case.elements);
        let cards = s.cards(Answer::Once, |_, _| ());
        s.drops(case.to, case.does);
        let outcome = s.click(drag(case.from, case.to));
        assert!(matches!(outcome.verdict, Verdict::Confirmed | Verdict::Unexpected), "{}: {}", case.kind, outcome.line);
        let log = s.b.input.log();
        assert!(let_go(&log).is_some_and(|at| is_near(at, on_screen(case.to))), "{}: {log:?}", case.kind);
        assert_eq!(cards.load(SeqCst) > 0, case.asks, "{}", case.kind);
    }
}

/// The window follows the pointer while it is held, as windows do.
fn follows(s: &Sees) {
    let screen = s.b.screen.clone();
    s.b.input.on_drag(move |from, now, _| {
        let mut world = screen.world();
        let frame = &mut world.tree.window.as_mut().unwrap().frame;
        (frame.x, frame.y) = (WINDOW.x + now.x - from.x, WINDOW.y + now.y - from.y);
    });
}

#[test]
fn a_window_is_moved_by_its_title_bar_without_a_question() {
    let title = lies(Role::Text, "Window", (360.0, 6.0, 80.0, 16.0));
    for elements in [vec![], vec![title]] {
        let mut s = sees(TEXTEDIT, elements);
        let cards = s.cards(Answer::No, |_, _| ());
        follows(&s);
        // Also to where nothing of the window was before.
        let outcome = s.click(drag((400.0, 14.0), (500.0, 80.0)));
        assert_eq!((outcome.verdict, outcome.line.as_str(), cards.load(SeqCst)), (Verdict::Confirmed, "confirmed: the window has moved", 0));
        assert_eq!(outcome.scene.tree.window.unwrap().frame.x, WINDOW.x + 100.0);
    }
}

#[test]
fn a_user_who_wants_every_step_asked_is_asked_about_a_window_too() {
    let mut s = sees(TEXTEDIT, vec![]);
    s.b.hand.approvals.ask_always_if(|| true);
    let cards = s.cards(Answer::No, |_, _| ());
    follows(&s);
    let outcome = s.click(drag((400.0, 14.0), (500.0, 80.0)));
    assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1));
    nothing_dropped(&s, (400.0, 14.0), "no");
}

/// What only looks like a title bar does not take the window along, so nothing is let go anywhere else.
#[test]
fn a_strip_at_the_top_that_does_not_take_the_window_along_is_put_back() {
    let mut s = sees(TEXTEDIT, vec![]);
    let outcome = s.click(drag((400.0, 14.0), (500.0, 300.0)));
    assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
    nothing_dropped(&s, (400.0, 14.0), "the window stayed");
}

/// A tab at the top is a thing of its own, and there the window ends for a drag as everywhere.
#[test]
fn a_control_at_the_top_is_no_title_bar() {
    let mut s = sees(TEXTEDIT, vec![lies(Role::Tab, "Inbox", (100.0, 4.0, 120.0, 20.0))]);
    follows(&s);
    let cards = s.cards(Answer::No, |_, _| ());
    let outcome = s.click(drag((140.0, 14.0), (500.0, 300.0)));
    assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1), "{}", outcome.line);
    nothing_dropped(&s, (140.0, 14.0), "a tab");
}

/// One file, and what it would be dropped on.
fn file_and(folder: &Folder, onto: Element) -> Sees {
    let mut all = folder.window();
    all.insert(0, onto);
    sees(FINDER, all)
}
const FILE: (f64, f64) = (60.0, 70.0);
const ONTO: (f64, f64) = (60.0, 200.0);
fn trash() -> Element {
    lies(Role::Row, "Trash", (20.0, 190.0, 200.0, 20.0))
}

#[test]
fn a_no_drops_nothing() {
    let folder = Folder::new("no");
    let into = kept(Role::Row, "Other", (20.0, 190.0, 200.0, 20.0), &folder.0.join("Archive"));
    for onto in [into, trash()] {
        let mut s = file_and(&folder, onto);
        let cards = s.cards(Answer::No, |_, _| ());
        let outcome = s.click(drag(FILE, ONTO));
        assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1), "{}", outcome.line);
        nothing_dropped(&s, FILE, "no");
    }
}

#[test]
fn a_yes_is_for_just_these_two_places() {
    type Meanwhile = fn(&FakeScreen, &FakeFeed);
    let cases: [(&str, Meanwhile); 5] = [
        ("what lies at the end is another thing", |screen, _| screen.world().find("Trash").unwrap().label = "Bin of the others".into()),
        ("the end looks different", |_, feed| feed.paint(Rect::new(WINDOW.x + 40.0, WINDOW.y + 180.0, 60.0, 40.0), 250)),
        ("the start looks different", |_, feed| feed.paint(Rect::new(WINDOW.x + 40.0, WINDOW.y + 60.0, 60.0, 20.0), 250)),
        ("the window has moved", |screen, _| screen.world().tree.window.as_mut().unwrap().frame.x += 40.0),
        ("another window lies at the end", |screen, _| {
            let frame = Rect::new(WINDOW.x, WINDOW.y + 150.0, 300.0, 200.0);
            screen.world().window_above = Some(WindowRef { number: 0, title: "Above".into(), frame, is_dialog: false });
        }),
    ];
    let folder = Folder::new("yes");
    for (why, meanwhile) in cases {
        let mut s = file_and(&folder, trash());
        s.cards(Answer::Once, meanwhile);
        let outcome = s.click(drag(FILE, ONTO));
        assert_eq!(outcome.verdict, Verdict::Refused, "{why}: {}", outcome.line);
        nothing_dropped(&s, FILE, why);
    }
}

#[test]
fn what_nobody_can_read_is_asked_about() {
    let folder = Folder::new("unread");
    let mut s = file_and(&folder, trash());
    s.b.screen.world().unreadable_at = Some(Rect::new(WINDOW.x, WINDOW.y + 180.0, 300.0, 60.0));
    let cards = s.cards(Answer::No, |_, _| ());
    let outcome = s.click(drag(FILE, ONTO));
    assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1), "{}", outcome.line);
    nothing_dropped(&s, FILE, "unread");
}

#[test]
fn ends_that_cannot_be_are_refused() {
    let folder = Folder::new("refused");
    let above = WindowRef { number: 0, title: "Above".into(), frame: Rect::new(WINDOW.x, WINDOW.y + 150.0, 300.0, 200.0), is_dialog: false };
    type Before = Box<dyn Fn(&mut World)>;
    let cases: [(&str, (f64, f64), Before); 3] = [
        ("another window lies at the end", ONTO, Box::new(move |world| world.window_above = Some(above.clone()))),
        ("another app lies over the end", ONTO, Box::new(|world| world.covers = Some(Rect::new(WINDOW.x, WINDOW.y + 180.0, 300.0, 60.0)))),
        ("the same place", (61.0, 71.0), Box::new(|_| ())),
    ];
    for (why, to, before) in cases {
        let mut s = file_and(&folder, trash());
        before(&mut s.b.screen.world());
        s.b.is_answered.store(true, SeqCst);
        s.answers(Answer::Once, |_| ());
        let outcome = s.click(drag(FILE, to));
        assert_eq!(outcome.verdict, Verdict::Refused, "{why}: {}", outcome.line);
        nothing_dropped(&s, FILE, why);
    }
    // From a button to the same button is a click, and is judged as none.
    let mut s = sees(TEXTEDIT, vec![lies(Role::Button, "Send", (20.0, 100.0, 200.0, 20.0))]);
    let outcome = s.click(drag((40.0, 110.0), (180.0, 110.0)));
    assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
    nothing_dropped(&s, (40.0, 110.0), "a click");
}

#[test]
fn what_changes_on_the_way_brings_everything_back() {
    let folder = Folder::new("way");
    type Change = fn(&mut World);
    let changes: [(&str, Change); 3] = [
        ("something else comes to lie at the end", |world| world.tree.elements.insert(0, lies(Role::Button, "Empty", (0.0, 150.0, 400.0, 100.0)))),
        ("the window moves", |world| world.tree.window.as_mut().unwrap().frame.x += 40.0),
        ("another app comes up", |world| world.covers = Some(Rect::new(WINDOW.x, WINDOW.y + 180.0, 300.0, 60.0))),
    ];
    for (why, change) in changes {
        let mut s = file_and(&folder, trash());
        s.cards(Answer::Once, |_, _| ());
        s.on_the_way(change);
        let outcome = s.click(drag(FILE, ONTO));
        assert_eq!(outcome.verdict, Verdict::Refused, "{why}: {}", outcome.line);
        nothing_dropped(&s, FILE, why);
    }
    // The user takes the mouse.
    let mut s = file_and(&folder, trash());
    s.cards(Answer::Once, |_, _| ());
    s.b.input.pulls(6, 100, 9.0);
    assert_eq!(s.point(drag(FILE, ONTO), |_| (), |view| view).err().map(|problem| problem.code), Some(helios_core::ErrorCode::Stopped));
    nothing_dropped(&s, FILE, "the user");
}

/// Pressing a row chooses it. That is no sign that anything was dragged, and then the next try presses longer.
#[test]
fn a_drag_that_moves_nothing_is_not_called_done() {
    let mut s = sees(TEXTEDIT, vec![lies(Role::Row, "One", (20.0, 100.0, 200.0, 20.0)), lies(Role::Row, "Two", (20.0, 130.0, 200.0, 20.0))]);
    let screen = s.b.screen.clone();
    screen.world().tree.elements.push(lies(Role::Text, "0:01", (600.0, 500.0, 60.0, 20.0)));
    s.b.input.on_click(move || {
        let mut world = screen.world();
        world.find("One").unwrap().states.push(State::Selected);
        // A clock that runs elsewhere.
        world.find("0:01").unwrap().label = "0:02".into();
    });
    let outcome = s.click(drag((60.0, 110.0), (60.0, 140.0)));
    assert_eq!(outcome.verdict, Verdict::NoEffect, "{}", outcome.line);
    assert!(outcome.line.starts_with("nothing has moved"), "{}", outcome.line);
    assert!(s.b.work.wants_hold.contains(&s.b.work.app.id));
}

/// A place that was read as empty and cannot be read any more while something hangs over it is not that place.
#[test]
fn an_end_that_can_no_longer_be_read_takes_nothing() {
    let mut s = sees(TEXTEDIT, vec![lies(Role::Row, "One", (20.0, 60.0, 200.0, 20.0))]);
    s.cards(Answer::Once, |_, _| ());
    s.on_the_way(|world| world.unreadable_at = Some(Rect::new(WINDOW.x, WINDOW.y + 180.0, 300.0, 60.0)));
    let outcome = s.click(drag(FILE, ONTO));
    assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
    nothing_dropped(&s, FILE, "unread on the way");
}

/// Dragging one of several chosen files takes them all, so a yes is for just those that were chosen when it was asked.
#[test]
fn a_yes_is_for_every_file_that_is_taken_along() {
    let folder = Folder::new("several");
    std::fs::write(folder.0.join("notes.txt"), "x").unwrap();
    std::fs::write(folder.0.join("more.txt"), "x").unwrap();
    let file = |name: &str, y: f64, is_chosen: bool| {
        let states = if is_chosen { vec![State::Selected] } else { vec![] };
        Element { states, ..kept(Role::Row, name, (20.0, y, 200.0, 20.0), &folder.0.join(name)) }
    };
    for is_joined in [false, true] {
        let mut s = sees(FINDER, vec![trash(), file("report.txt", 60.0, true), file("notes.txt", 120.0, true), file("more.txt", 150.0, false)]);
        s.cards(Answer::Once, move |screen, _| {
            if is_joined {
                screen.world().find("more.txt").unwrap().states.push(State::Selected);
            }
        });
        let outcome = s.click(drag(FILE, ONTO));
        if is_joined {
            assert_eq!(outcome.verdict, Verdict::Refused, "{}", outcome.line);
            nothing_dropped(&s, FILE, "one more");
        } else {
            assert!(let_go(&s.b.input.log()).is_some_and(|at| is_near(at, on_screen(ONTO))), "{}", outcome.line);
        }
    }
}

/// The place something goes to has to be known by a name: one that is listed there, or words drawn there that could be read.
#[test]
fn where_nobody_knows_what_lies_at_the_end_it_is_asked() {
    let folder = Folder::new("ends");
    let end = (20.0, 190.0, 200.0, 20.0);
    let file = || kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt"));
    let cases: [(&str, &str, Element, Element, bool); 4] = [
        ("an unnamed image", TEXTEDIT, lies(Role::Image, "Verse", (20.0, 60.0, 200.0, 20.0)), lies(Role::Image, "", end), false),
        ("an unnamed group", TEXTEDIT, lies(Role::Row, "Verse", (20.0, 60.0, 200.0, 20.0)), lies(Role::Group, "", end), false),
        ("an unnamed area of a page", CHROME, on_page(Role::Text, "Verse", (20.0, 60.0, 200.0, 20.0)), on_page(Role::Area, "", end), false),
        ("a folder that could not be read", FINDER, file(), kept(Role::Row, "Archive", end, &folder.0.join("Archive")), true),
    ];
    for (why, app, taken, there, is_unreadable) in cases {
        let mut s = sees(app, vec![taken, there]);
        if is_unreadable {
            s.b.screen.world().unreadable_at = Some(Rect::new(WINDOW.x, WINDOW.y + 180.0, 300.0, 60.0));
        }
        let cards = s.cards(Answer::No, |_, _| ());
        let outcome = s.click(drag(FILE, ONTO));
        assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1), "{why}: {}", outcome.line);
        nothing_dropped(&s, FILE, why);
    }
}

/// A page says what its things are, so what calls itself a slider is let go like everything else.
#[test]
fn what_a_page_calls_a_slider_is_asked_about_anywhere_but_on_itself() {
    for place in ["Bin", "Your attachments"] {
        let elements = vec![on_page(Role::Slider, "Holiday photo", (20.0, 60.0, 200.0, 20.0)), on_page(Role::Group, place, (20.0, 150.0, 300.0, 100.0))];
        let mut s = sees(CHROME, elements);
        let cards = s.cards(Answer::No, |_, _| ());
        let outcome = s.click(drag(FILE, ONTO));
        assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1), "{place}: {}", outcome.line);
        nothing_dropped(&s, FILE, place);
    }
}

/// Two of one name are two: a page may call a draggable thing and the place for it both a slider, and alike.
#[test]
fn a_slider_of_the_same_name_elsewhere_is_not_the_same_slider() {
    let slider = |y: f64| on_page(Role::Slider, "Holiday photo", (20.0, y, 200.0, 20.0));
    let mut s = sees(CHROME, vec![slider(60.0), slider(190.0)]);
    let cards = s.cards(Answer::No, |_, _| ());
    let outcome = s.click(drag(FILE, ONTO));
    assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1), "{}", outcome.line);
    nothing_dropped(&s, FILE, "the other one");
}

/// By number as in a picture: what a page calls a slider is let go without a question only on itself.
#[test]
fn a_slider_of_a_page_dragged_by_number_is_asked_about_anywhere_but_on_itself() {
    let slider = |y: f64| on_page(Role::Slider, "Holiday photo", (20.0, y, 200.0, 20.0));
    let others = [on_page(Role::Button, "Next", (20.0, 190.0, 200.0, 20.0)), on_page(Role::Group, "Your attachments", (20.0, 150.0, 300.0, 100.0))];
    for other in others.into_iter().chain([on_page(Role::Button, "Bin", (20.0, 190.0, 200.0, 20.0)), slider(190.0)]) {
        let why = other.label.clone();
        let mut s = sees(CHROME, vec![slider(60.0), other]);
        let cards = s.cards(Answer::No, |_, _| ());
        let outcome = s.click(Action::Drag { from: "e1".into(), to: "e2".into() });
        assert_eq!((outcome.verdict, cards.load(SeqCst)), (Verdict::Declined, 1), "{why}: {}", outcome.line);
        assert!(!s.has_clicked(), "{why}");
    }
    let mut s = sees(CHROME, vec![slider(60.0)]);
    let cards = s.cards(Answer::No, |_, _| ());
    let outcome = s.click(Action::Drag { from: "e1".into(), to: "e1".into() });
    assert_eq!(cards.load(SeqCst), 0, "{}", outcome.line);
}

/// A place that is called only by signs is judged by nobody, so it is asked about. One with a real second name is not nameless.
#[test]
fn an_end_called_only_by_signs_is_asked_about() {
    let end = (20.0, 190.0, 200.0, 20.0);
    let second = || Element { names: vec!["Drums".into()], ..lies(Role::Image, "", end) };
    let cases = [(lies(Role::Image, "\u{2605}", end), true), (lies(Role::Image, "\u{200b}", end), true), (second(), false)];
    for (there, asks) in cases {
        let why = there.label.clone();
        let mut s = sees(TEXTEDIT, vec![lies(Role::Row, "Verse", (20.0, 60.0, 200.0, 20.0)), there]);
        let cards = s.cards(Answer::No, |_, _| ());
        let outcome = s.click(drag(FILE, ONTO));
        assert_eq!(cards.load(SeqCst), usize::from(asks), "{why:?}: {}", outcome.line);
    }
}

/// Words that are drawn where nothing is listed still say what the place is for.
#[test]
fn words_drawn_where_nothing_is_listed_are_judged() {
    let mut s = sees(TEXTEDIT, vec![lies(Role::Row, "Verse", (20.0, 60.0, 200.0, 20.0))]);
    s.feed.write("Delete", Rect::new(WINDOW.x + 40.0, WINDOW.y + 192.0, 60.0, 16.0));
    let card = Arc::new(std::sync::Mutex::new(None));
    let seen = card.clone();
    s.b.is_answered.store(true, SeqCst);
    s.answers(Answer::No, move |request| *seen.lock().unwrap() = Some(request.assessment.category));
    let outcome = s.click(drag(FILE, ONTO));
    assert_eq!((outcome.verdict, *card.lock().unwrap()), (Verdict::Declined, Some(helios_actions::Category::Delete)), "{}", outcome.line);
}

/// A bare handle on a canvas, with what it is for only drawn beside it: beside where it is taken, or beside where it is let go.
#[test]
fn a_robot_check_that_is_only_drawn_is_not_passed_by_a_drag() {
    for (why, (x, y)) in [("beside the start", FILE), ("beside the end", ONTO)] {
        let mut s = sees(CHROME, vec![on_page(Role::Image, "", (0.0, 40.0, 800.0, 500.0))]);
        s.feed.write("Slide to verify you are human", Rect::new(WINDOW.x + x - 40.0, WINDOW.y + y + 26.0, 180.0, 16.0));
        let count = s.cards(Answer::Once, |_, _| {});
        let outcome = s.click(drag(FILE, ONTO));
        assert_eq!((outcome.verdict, count.load(SeqCst)), (Verdict::Refused, 0), "{why}: {}", outcome.line);
        assert!(outcome.line.contains("only the user may show that they are no robot"), "{why}: {}", outcome.line);
        nothing_dropped(&s, FILE, why);
    }
}

/// What was read where something is to be let go was "Done", and while the card is up it becomes something else.
#[test]
fn words_that_change_where_it_is_let_go_bring_everything_back() {
    let mut s = sees(TEXTEDIT, vec![lies(Role::Row, "Verse", (20.0, 60.0, 200.0, 20.0))]);
    let place = Rect::new(WINDOW.x + 40.0, WINDOW.y + 218.0, 60.0, 16.0);
    s.feed.write("Done", place);
    let count = s.cards(Answer::Once, move |_, feed| {
        feed.write("Delete", place);
        feed.paint(Rect::new(place.x - 20.0, place.y - 10.0, 120.0, 40.0), 30);
    });
    let outcome = s.click(drag(FILE, ONTO));
    assert_eq!(count.load(SeqCst), 1, "{}", outcome.line);
    assert_ne!(outcome.verdict, Verdict::Confirmed, "{}", outcome.line);
    nothing_dropped(&s, FILE, "the words have changed");
}

/// The words stand on the very place where it is let go, and not beside it.
#[test]
fn a_question_drawn_where_it_is_let_go_is_not_answered_by_a_drag() {
    for words in ["Are you human?", "Are you a robot?", "reCAPTCHA challenge", "I'm not a robot"] {
        // On a picture without a name, and on a place where nothing is listed at all.
        for there in [on_page(Role::Image, "", (0.0, 40.0, 800.0, 500.0)), on_page(Role::Image, "Piece", (20.0, 60.0, 200.0, 20.0))] {
            let mut s = sees(CHROME, vec![there]);
            s.feed.write(words, Rect::new(WINDOW.x + ONTO.0 - 40.0, WINDOW.y + ONTO.1 - 8.0, 120.0, 16.0));
            let count = s.cards(Answer::Once, |_, _| {});
            let outcome = s.click(drag(FILE, ONTO));
            assert_eq!((outcome.verdict, count.load(SeqCst)), (Verdict::Refused, 0), "{words}: {}", outcome.line);
            assert!(outcome.line.contains("only the user may show that they are no robot"), "{words}: {}", outcome.line);
        }
    }
}

/// A Mac calls the words and pictures that lie at a place "seen text", and what they are when asked about the thing itself. They are the same things.
#[test]
fn what_is_seen_as_words_is_the_thing_it_is() {
    let card = || on_page(Role::Text, "Water the plants", (20.0, 60.0, 200.0, 20.0));
    let end = (20.0, 190.0, 200.0, 20.0);
    let cases = [
        ("a card onto a heading of a column", CHROME, card(), on_page(Role::Heading, "Done", end)),
        ("a row above another", CHROME, on_page(Role::Text, "Apples", (20.0, 60.0, 200.0, 20.0)), on_page(Role::Text, "Bread", end)),
        ("a picture onto a picture", TEXTEDIT, lies(Role::Image, "", (20.0, 60.0, 200.0, 20.0)), lies(Role::Image, "Square", end)),
    ];
    for (why, app, taken, there) in cases {
        let mut s = sees(app, vec![taken, there]);
        s.b.screen.world().words_are_seen = true;
        s.cards(Answer::Once, |_, _| ());
        let outcome = s.click(drag(FILE, ONTO));
        assert!(let_go(&s.b.input.log()).is_some_and(|at| is_near(at, on_screen(ONTO))), "{why}: {}", outcome.line);
    }
}

/// A drag that is broken off says which look did it, in fixed words, so that it can be found in the journal.
#[test]
fn a_drag_that_is_broken_off_says_why() {
    let folder = Folder::new("why");
    type Change = fn(&mut World);
    let cases: [(&str, Change); 2] = [
        ("check: another app owns the place it goes to", |world| world.covers = Some(Rect::new(WINDOW.x, WINDOW.y + 180.0, 300.0, 60.0))),
        ("check: the window is not the one that was read", |world| world.tree.window.as_mut().unwrap().frame.x += 40.0),
    ];
    for (why, change) in cases {
        let mut s = file_and(&folder, trash());
        s.cards(Answer::Once, |_, _| ());
        s.on_the_way(change);
        let outcome = s.click(drag(FILE, ONTO));
        assert!(outcome.line.ends_with(&format!("({why})")), "{why}: {}", outcome.line);
    }
}

/// A clip with its own name on a timeline, and words drawn on it and on the lane it goes to.
fn timeline(clip_says: &str, lane_says: &str) -> Sees {
    let s = sees(TEXTEDIT, vec![lies(Role::Image, "puzzle", (20.0, 60.0, 200.0, 20.0)), lies(Role::Image, "Drums", (20.0, 190.0, 200.0, 20.0))]);
    s.feed.write(clip_says, Rect::new(WINDOW.x + 40.0, WINDOW.y + 62.0, 60.0, 16.0));
    s.feed.write(lane_says, Rect::new(WINDOW.x + 40.0, WINDOW.y + 192.0, 60.0, 16.0));
    s
}

/// A page may give a picture any harmless name and draw on it what it really is.
#[test]
fn what_is_drawn_on_a_named_picture_is_judged_at_both_ends() {
    use helios_actions::Category;
    for (words, category) in [("Delete", Category::Delete), ("Slide to verify you are human", Category::Security)] {
        for (clip, lane) in [(words, "Lane"), ("Verse", words)] {
            let mut s = timeline(clip, lane);
            let cards = s.cards(Answer::No, |_, _| ());
            let outcome = s.click(drag(FILE, ONTO));
            let is_kept = match category {
                Category::Security => outcome.verdict == Verdict::Refused,
                _ => outcome.verdict == Verdict::Declined && cards.load(SeqCst) == 1,
            };
            assert!(is_kept, "{clip} / {lane}: {}", outcome.line);
            nothing_dropped(&s, FILE, words);
        }
    }
    // Harmless words ask for nothing more.
    let mut s = timeline("Verse", "Lane");
    let cards = s.cards(Answer::No, |_, _| ());
    let outcome = s.click(drag(FILE, ONTO));
    assert_eq!(cards.load(SeqCst), 0, "{}", outcome.line);
}

/// Colours around an end may change, as with a hover, where words say that it is still the same. What is written there may not change. And where nothing
/// is written, only the looks can say: a drawing may have put another sign there, and no element tells one from the other.
#[test]
fn a_change_of_looks_that_leaves_the_words_is_no_change() {
    for (is_written, is_new_word, goes) in [(true, false, true), (true, true, false), (false, false, false)] {
        let folder = Folder::new("hover");
        let mut s = file_and(&folder, trash());
        if is_written {
            s.feed.write("Old drafts", Rect::new(WINDOW.x + 40.0, WINDOW.y + 192.0, 60.0, 16.0));
        }
        s.cards(Answer::Once, move |_, feed| {
            let beside = Rect::new(WINDOW.x + 120.0, WINDOW.y + 215.0, 180.0, 60.0);
            feed.paint(beside, 250);
            if is_new_word {
                feed.write("Send", beside);
            }
        });
        let outcome = s.click(drag(FILE, ONTO));
        let is_dropped = let_go(&s.b.input.log()).is_some_and(|at| is_near(at, on_screen(ONTO)));
        assert_eq!(is_dropped, goes, "{is_written} {is_new_word}: {}", outcome.line);
    }
}

/// In a list only the name in a row says which file it is, and the row with its icon, date and size says nothing. Taken or dropped on anywhere in the row, it is
/// that file all the same. A row with two files in it is none.
#[test]
fn a_row_is_the_one_file_that_is_named_in_it() {
    let folder = Folder::new("rows");
    let row = |label: &str, y: f64| lies(Role::Row, label, (20.0, y, 500.0, 20.0));
    let name = |label: &str, y: f64| kept(Role::Field, label, (60.0, y + 2.0, 60.0, 16.0), &folder.0.join(label));
    let name = |label: &str, y: f64| Element { depth: 1, ..name(label, y) };
    let list = lies(Role::List, "list view", (0.0, 40.0, 600.0, 400.0));
    let window = || vec![row("report.txt · Today", 60.0), name("report.txt", 60.0), row("Archive · Folder", 190.0), name("Archive", 190.0), list.clone()];
    // At the far right of both rows, where neither name lies.
    let (from, to) = ((400.0, 70.0), (400.0, 200.0));
    // What the card says is dragged, and where to. The folder of this test is none of the user's own, so it is asked about in any case.
    let run = |elements: Vec<Element>| {
        let mut s = sees(FINDER, elements);
        let facts = Arc::new(std::sync::Mutex::new(vec![]));
        let seen = facts.clone();
        s.b.is_answered.store(true, SeqCst);
        s.answers(Answer::No, move |request| *seen.lock().unwrap() = request.facts.iter().map(|fact| format!("{}: {}", fact.name, fact.value)).collect());
        s.click(drag(from, to));
        let facts = facts.lock().unwrap().join("\n");
        (facts.contains("report.txt"), facts.contains(&format!("({})", folder.0.join("Archive").canonicalize().unwrap().display())), facts)
    };
    let (is_file, is_folder, facts) = run(window());
    assert!(is_file && is_folder, "{facts}");
    // What lies under the pointer may be a mere picture in the row. The card names the folder that the rules have judged.
    let mut icons = window();
    icons.insert(2, lies(Role::Image, "", (390.0, 192.0, 16.0, 16.0)));
    let (_, is_folder, facts) = run(icons);
    assert!(is_folder, "{facts}");
    let mut two = window();
    two.insert(4, Element { depth: 1, ..kept(Role::Field, "other", (200.0, 192.0, 60.0, 16.0), &folder.0.join("report.txt")) });
    let mut none = window();
    none.retain(|one| one.label != "Archive");
    // It only lies over the row and belongs to something else, or a page says so, where everything is called what the page likes.
    let mut beside = window();
    beside[3].depth = 0;
    let mut paged = window();
    paged.iter_mut().for_each(|one| (one.in_page, one.page) = (true, "https://files.example/".into()));
    for (elements, why) in [
        (two, "nobody knows which of the two is meant"),
        (none, "nobody knows what this row is"),
        (beside, "the name is not in the row"),
        (paged, "a page cannot say which file it is"),
    ] {
        let (_, is_folder, facts) = run(elements);
        assert!(!is_folder && !facts.is_empty(), "{why}: {facts}");
    }
}

/// By number, from one row onto another. A row that stands for a folder takes it in, so it is let go in the middle of that row and not between two of them, which
/// would be the folder around.
#[test]
fn what_goes_into_a_folder_by_number_is_let_go_in_the_middle_of_its_row() {
    let folder = Folder::new("number");
    let row = |label: &str, y: f64| lies(Role::Row, label, (20.0, y, 500.0, 20.0));
    let name = |label: &str, y: f64| Element { depth: 1, ..kept(Role::Field, label, (60.0, y + 2.0, 60.0, 16.0), &folder.0.join(label)) };
    let mut s = sees(FINDER, vec![row("report.txt", 60.0), name("report.txt", 60.0), row("Archive", 190.0), name("Archive", 190.0)]);
    s.cards(Answer::Once, |_, _| ());
    let outcome = s.click(Action::Drag { from: "e1".into(), to: "e3".into() });
    let at = let_go(&s.b.input.log()).unwrap_or_else(|| panic!("{}", outcome.line));
    assert!((at.y - (WINDOW.y + 200.0)).abs() < 2.0, "{at:?}");
}

/// By number onto something that says no folder: the rules take the one that is shown for it, and the card must not say so.
#[test]
fn a_card_names_no_folder_that_was_only_guessed() {
    let folder = Folder::new("guess");
    let window = vec![
        kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt")),
        lies(Role::Button, "Somewhere", (20.0, 190.0, 200.0, 20.0)),
        kept(Role::List, "Files", (0.0, 40.0, 400.0, 500.0), &folder.0),
    ];
    let mut s = sees(FINDER, window);
    let facts = Arc::new(std::sync::Mutex::new(String::new()));
    let seen = facts.clone();
    s.b.is_answered.store(true, SeqCst);
    s.answers(Answer::No, move |request| *seen.lock().unwrap() = request.facts.iter().map(|fact| format!("{}: {}\n", fact.name, fact.value)).collect());
    s.click(Action::Drag { from: "e1".into(), to: "e2".into() });
    let facts = facts.lock().unwrap();
    assert!(facts.contains("Goes to: Somewhere\n"), "{facts}");
}

/// Measured in the Finder: a file is taken only by its name or its icon, and a folder takes something in only there. The empty part of a row begins a frame, and
/// what is let go on it lies in the list and not in the folder.
#[test]
fn a_file_in_a_row_is_taken_by_its_name_and_dropped_on_a_name() {
    let folder = Folder::new("names");
    let row = |label: &str, y: f64| lies(Role::Row, label, (20.0, y, 500.0, 20.0));
    let name = |label: &str, y: f64| Element { depth: 1, ..kept(Role::Field, label, (60.0, y + 2.0, 60.0, 16.0), &folder.0.join(label)) };
    let window = || vec![row("report.txt", 60.0), name("report.txt", 60.0), row("Archive", 190.0), name("Archive", 190.0)];
    let (file, onto) = ((90.0, 70.0), (90.0, 200.0));
    let places = [
        ("empty parts in the picture", drag((400.0, 70.0), (400.0, 200.0))),
        ("the names themselves", drag(file, onto)),
        ("by number", Action::Drag { from: "e1".into(), to: "e3".into() }),
    ];
    for (why, action) in places {
        let mut s = sees(FINDER, window());
        s.cards(Answer::Once, |_, _| ());
        let outcome = s.click(action);
        let log = s.b.input.log();
        let down = log.iter().position(|line| line == "left down").unwrap_or_else(|| panic!("{why}: {}", outcome.line));
        let taken = log[..down].iter().rev().find_map(|line| line.strip_prefix("move ")).unwrap();
        let taken: Vec<f64> = taken.split(' ').map(|number| number.parse().unwrap()).collect();
        assert!(is_near(Point { x: taken[0], y: taken[1] }, on_screen(file)), "{why}: {log:?}");
        assert!(let_go(&log).is_some_and(|at| is_near(at, on_screen(onto))), "{why}: {log:?}");
    }
}

/// Nobody knows what a row is, and the list around it is a folder of the user. The row may be a folder that others see, so the list is no answer.
#[test]
fn a_row_nobody_knows_is_not_taken_for_the_list_around_it() {
    let folder = Folder::new("unknown");
    let window = |is_known: bool| {
        let row = lies(Role::Row, "Team", (20.0, 190.0, 300.0, 20.0));
        vec![
            kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt")),
            if is_known { Element { file: Some(folder.0.join("Archive")), ..row } } else { row },
            kept(Role::List, "Files", (0.0, 40.0, 400.0, 500.0), &folder.0),
        ]
    };
    let card = |is_known| {
        let mut s = sees(FINDER, window(is_known));
        let facts = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = facts.clone();
        s.b.is_answered.store(true, SeqCst);
        s.answers(Answer::No, move |request| *seen.lock().unwrap() = format!("{} {:?}", request.assessment.rule, request.facts));
        s.click(drag(FILE, ONTO));
        facts.lock().unwrap().clone()
    };
    assert!(card(true).contains("Archive"), "{}", card(true));
    let unknown = card(false);
    assert!(unknown.starts_with("lands somewhere") && !unknown.contains(&folder.0.display().to_string()), "{unknown}");
}

/// By number the same holds as in the picture: a row nobody knows is not taken for the folder that is shown.
#[test]
fn by_number_a_row_nobody_knows_is_asked_about_as_well() {
    let folder = Folder::new("number-unknown");
    let run = |onto: Vec<Element>| {
        let first = kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt"));
        let list = kept(Role::List, "Files", (0.0, 40.0, 400.0, 500.0), &folder.0);
        let mut s = sees(FINDER, [vec![first], onto, vec![list]].concat());
        let rule = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = rule.clone();
        s.b.is_answered.store(true, SeqCst);
        s.answers(Answer::No, move |request| *seen.lock().unwrap() = format!("{} {:?}", request.assessment.rule, request.facts));
        s.click(Action::Drag { from: "e1".into(), to: "e2".into() });
        rule.lock().unwrap().clone()
    };
    let row = || lies(Role::Row, "Team", (20.0, 190.0, 300.0, 20.0));
    assert!(run(vec![row()]).starts_with("lands somewhere"), "{}", run(vec![row()]));
}

/// Another window lies over the row. The place is refused as it was given, and not moved to a name that lies free.
#[test]
fn an_end_under_another_window_is_not_moved_to_a_name() {
    let folder = Folder::new("covered");
    let row = |label: &str, y: f64| lies(Role::Row, label, (20.0, y, 500.0, 20.0));
    let name = |label: &str, y: f64| Element { depth: 1, ..kept(Role::Field, label, (60.0, y + 2.0, 60.0, 16.0), &folder.0.join(label)) };
    let mut s = sees(FINDER, vec![row("report.txt", 60.0), name("report.txt", 60.0), row("Archive", 190.0), name("Archive", 190.0)]);
    s.cards(Answer::Once, |_, _| ());
    // Only the empty part of the second row is covered.
    s.b.screen.world().covers = Some(Rect::new(WINDOW.x + 350.0, WINDOW.y + 180.0, 200.0, 40.0));
    let outcome = s.click(drag((90.0, 70.0), (400.0, 200.0)));
    nothing_dropped(&s, (90.0, 70.0), &outcome.line);
}

/// The Finder had moved the file and showed it a moment later. It was told that nothing had moved, and the next step was to look for a file that was gone.
#[test]
fn a_file_that_has_arrived_is_known_by_the_disk() {
    let folder = Folder::new("arrives");
    for by_number in [false, true] {
        let row = |label: &str, y: f64| kept(Role::Row, label, (20.0, y, 200.0, 20.0), &folder.0.join(label));
        let mut s = sees(FINDER, vec![row("report.txt", 60.0), row("Archive", 190.0)]);
        s.cards(Answer::Once, |_, _| ());
        let (from, to) = (folder.0.join("report.txt"), folder.0.join("Archive/report.txt"));
        let (late_from, late_to) = (from.clone(), to.clone());
        // The window shows nothing of it at all.
        s.b.input.on_drag(move |_, _, is_released| {
            if is_released {
                let (from, to) = (late_from.clone(), late_to.clone());
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(300));
                    std::fs::rename(from, to).unwrap();
                });
            }
        });
        let outcome = s.click(if by_number { Action::Drag { from: "e1".into(), to: "e2".into() } } else { drag(FILE, ONTO) });
        assert_eq!((outcome.verdict, outcome.line.as_str()), (Verdict::Confirmed, "confirmed: it lies in \"Archive\" now"));
        std::fs::rename(to, from).unwrap();
    }
}

/// An app that shows a little later what a drag has done.
#[test]
fn a_change_that_shows_a_moment_later_is_waited_for() {
    let mut s = sees(TEXTEDIT, vec![lies(Role::Row, "One", (20.0, 100.0, 200.0, 20.0)), lies(Role::Row, "Two", (20.0, 130.0, 200.0, 20.0))]);
    let screen = s.b.screen.clone();
    s.b.input.on_drag(move |_, _, is_released| {
        if is_released {
            let screen = screen.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(250));
                moves_to(&mut screen.world(), "One", (20.0, 150.0));
            });
        }
    });
    let outcome = s.click(drag((60.0, 110.0), (60.0, 140.0)));
    assert_ne!(outcome.verdict, Verdict::NoEffect, "{}", outcome.line);
}

/// A row nobody knows, in every app that lists files, and whatever part of the row is named. The list around it lies where others see it.
#[test]
fn an_unknown_row_is_asked_about_in_every_app_and_by_every_part_of_it() {
    let folder = Folder::new("parts");
    for app in [FINDER, "com.example.files"] {
        for (part, by_number) in [(Role::Row, true), (Role::Cell, true), (Role::Text, true), (Role::Image, true), (Role::Cell, false)] {
            let window = vec![
                kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt")),
                lies(Role::Row, "Team", (20.0, 190.0, 300.0, 20.0)),
                Element { depth: 1, ..lies(if part == Role::Row { Role::Text } else { part }, "Team", (50.0, 192.0, 60.0, 16.0)) },
                kept(Role::List, "Files", (0.0, 40.0, 400.0, 500.0), &folder.0),
            ];
            let mut s = sees(app, window);
            let count = s.cards(Answer::No, |_, _| ());
            let onto = if part == Role::Row { "e2" } else { "e3" };
            let outcome = s.click(if by_number { Action::Drag { from: "e1".into(), to: onto.into() } } else { drag(FILE, (70.0, 200.0)) });
            assert_eq!((count.load(SeqCst), outcome.verdict), (1, Verdict::Declined), "{app} {part:?} {by_number}: {}", outcome.line);
        }
    }
}

/// The name of the folder is scrolled out of sight. Let go on the rest of its row, the file would land beside it, and not where the card says.
#[test]
fn a_folder_whose_name_is_out_of_sight_takes_nothing() {
    let folder = Folder::new("out-of-sight");
    for action in [drag(FILE, (300.0, 200.0)), Action::Drag { from: "e1".into(), to: "e2".into() }] {
        let window = vec![
            kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt")),
            lies(Role::Row, "Archive", (20.0, 190.0, 400.0, 20.0)),
            Element { depth: 1, visible: None, ..kept(Role::Field, "Archive", (-200.0, 192.0, 60.0, 16.0), &folder.0.join("Archive")) },
        ];
        let mut s = sees(FINDER, window);
        s.cards(Answer::Once, |_, _| ());
        let outcome = s.click(action.clone());
        assert!(outcome.verdict == Verdict::Refused && outcome.line.contains("out of sight"), "{action:?}: {}", outcome.line);
        nothing_dropped(&s, FILE, &outcome.line);
    }
}

/// A picture with a name, with nothing written on it and a label nearby, and what is drawn beside the place changes while the card waits. That the
/// label still stands says nothing about the rest, for a click as for a drag.
#[test]
fn a_change_beside_words_that_stay_is_a_change_where_nothing_is_written() {
    for action in [drag(FILE, ONTO), Action::ClickAt { x: thousandths(ONTO).0, y: thousandths(ONTO).1 }] {
        let folder = Folder::new("sign");
        let mut s = file_and(&folder, on_page(Role::Image, "Trash", (20.0, 190.0, 200.0, 20.0)));
        s.feed.write("Lane", Rect::new(WINDOW.x + 120.0, WINDOW.y + 165.0, 60.0, 16.0));
        let cards = s.cards(Answer::Once, |_, feed| feed.paint(Rect::new(WINDOW.x + 120.0, WINDOW.y + 215.0, 180.0, 60.0), 250));
        let outcome = s.click(action);
        assert_eq!(cards.load(SeqCst), 1, "{}", outcome.line);
        nothing_dropped(&s, FILE, &outcome.line);
        assert!(outcome.line.contains("looks different") || outcome.line.contains("check:"), "{}", outcome.line);
    }
}

/// The app names nothing at the place, so the list around it stands in for it, and that one has a folder. The row under the pointer is still one nobody knows.
#[test]
fn a_list_with_a_folder_does_not_speak_for_an_unknown_row_in_it() {
    let folder = Folder::new("list-speaks");
    let window = vec![
        kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt")),
        lies(Role::Row, "Team", (20.0, 190.0, 300.0, 20.0)),
        kept(Role::List, "Files", (0.0, 40.0, 400.0, 500.0), &folder.0),
    ];
    let mut s = sees(FINDER, window);
    let end = on_screen(ONTO);
    s.b.screen.world().silent_at = Some(Rect::new(end.x - 5.0, end.y - 5.0, 10.0, 10.0));
    let rule = Arc::new(std::sync::Mutex::new(String::new()));
    let seen = rule.clone();
    s.b.is_answered.store(true, SeqCst);
    s.answers(Answer::No, move |request| *seen.lock().unwrap() = format!("{} {:?}", request.assessment.rule, request.facts));
    s.click(drag(FILE, ONTO));
    let rule = rule.lock().unwrap();
    assert!(rule.starts_with("lands somewhere") && !rule.contains(&folder.0.display().to_string()), "{rule}");
}

/// The list is scrolled while the card is up, and the name of the folder goes out of sight.
#[test]
fn a_name_that_goes_out_of_sight_while_the_card_is_up_stops_it() {
    let folder = Folder::new("scrolled");
    for action in [drag(FILE, ONTO), Action::Drag { from: "e1".into(), to: "e2".into() }] {
        let window = vec![
            kept(Role::Row, "report.txt", (20.0, 60.0, 200.0, 20.0), &folder.0.join("report.txt")),
            lies(Role::Row, "Archive", (20.0, 190.0, 400.0, 20.0)),
            Element { depth: 1, ..kept(Role::Field, "Archive name", (30.0, 192.0, 60.0, 16.0), &folder.0.join("Archive")) },
        ];
        let mut s = sees(FINDER, window);
        s.cards(Answer::Once, |screen, _| screen.world().find("Archive name").unwrap().visible = None);
        let outcome = s.click(action.clone());
        assert_eq!(outcome.verdict, Verdict::Refused, "{action:?}: {}", outcome.line);
        nothing_dropped(&s, FILE, &outcome.line);
    }
}
