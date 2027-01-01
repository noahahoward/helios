//! `helios --hands STATE REPORT`: the first real presses, only in the practice app (scripts/build-fixture.sh), which writes into
//! STATE what has really happened to it. So nobody has to believe Helios. Debug builds only; start it with `open`.
use helios_actions::{Action, Combo, Role, Side, Step};
use helios_agent::{
    Answer, Answers, Approvals, NewTask, Phase, Runner,
    act::{Hand, Leads, Verdict, Work},
    approval::Asks,
    scene::Scene,
};
use helios_core::{Arbiter, ErrorCode, Json, Point, Problem, Rect, Settings, StopSignal, id::TaskId, tunables};
use helios_fast::Fingers;
use helios_mac::{MacApps, MacDesk, MacInput, MacOverlay, MacReader, MacSurroundings};
use helios_platform::{App as OtherApp, AppId, Apps, Cursor, Desk, Element, Limits, Recheck, ScreenReader, Tree, Value, WindowMark, WindowThere};
use helios_ui::Guide;
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

struct Try {
    hand: Hand,
    work: Work,
    state: String,
    /// The titles of all cards that came up. Each is answered with no.
    cards: Arc<Mutex<Vec<String>>>,
    /// What Helios said about the last action.
    last: String,
}
type Checked = Result<(), String>;
/// How long after a stop nothing may move any more.
const STOPS_WITHIN: Duration = Duration::from_millis(100);

impl Try {
    fn scene(&self) -> Result<Scene, String> {
        self.hand.read(&self.work.app).map_err(|problem| problem.message())
    }
    fn state(&self, key: &str) -> Json {
        let json = fs::read(&self.state).ok().and_then(|bytes| Json::parse(&bytes).ok());
        json.and_then(|json| key.split('.').try_fold(json, |json, part| json.get(part).cloned())).unwrap_or(Json::Null)
    }
    /// What the practice app says about itself, given a moment to write it down.
    fn expect(&self, key: &str, wanted: &str) -> Checked {
        let end = Instant::now() + Duration::from_secs(1);
        loop {
            let is = self.state(key).to_string();
            if is == wanted {
                return Ok(());
            }
            if Instant::now() > end {
                return Err(format!("{key} is {is} and not {wanted}"));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    fn id(&self, scene: &Scene, role: Role, label: &str) -> Result<String, String> {
        let number = scene.tree.elements.iter().position(|element| element.role == role && element.label == label);
        number.map(|number| format!("e{}", number + 1)).ok_or_else(|| format!("no {role:?} \"{label}\""))
    }
    fn on(&mut self, role: Role, label: &str, action: impl Fn(String) -> Action) -> Result<Verdict, String> {
        let scene = self.scene()?;
        let id = self.id(&scene, role, label)?;
        self.run(scene, action(id))
    }
    fn run(&mut self, scene: Scene, action: Action) -> Result<Verdict, String> {
        let (epoch, stop) = (self.hand.arbiter.epoch(), self.hand.signal.token());
        let outcome = self.hand.act(&mut self.work, scene, &Step { action, expect: String::new() }, epoch, stop).map_err(|problem| problem.message())?;
        if self.work.app.name != "HeliosFixture" {
            // Nothing may ever be pressed in an app of the user.
            self.hand.signal.trip(helios_core::StopReason::Quit);
            return Err("STOP: it wanted to go on in another app".into());
        }
        self.last = outcome.line;
        Ok(outcome.verdict)
    }
    /// Escape while this is being done. Whether everything was let go stands in the events of the practice app.
    fn stopped(&mut self, scene: Scene, action: Action, after: Duration) -> Checked {
        let (arbiter, signal) = (self.hand.arbiter.clone(), self.hand.signal.clone());
        let stopper = thread::spawn(move || {
            thread::sleep(after);
            let at = Instant::now();
            arbiter.hold(helios_core::Hold::Stopped);
            signal.trip(helios_core::StopReason::Hotkey);
            at
        });
        let result = self.run(scene, action);
        let end = Instant::now();
        let late = end.saturating_duration_since(stopper.join().map_err(|_| "no stop")?);
        self.hand.arbiter.release(helios_core::Hold::Stopped);
        match result {
            Err(_) if late < STOPS_WITHIN => Ok(()),
            result => Err(format!("{result:?}, {} ms after the stop", late.as_millis())),
        }
    }
    fn press(&mut self, keys: &str, times: u8) -> Result<Verdict, String> {
        let scene = self.scene()?;
        self.run(scene, Action::Press { keys: Combo::parse(keys).ok_or("no such key")?, times })
    }
    fn refused(&mut self, role: Role, label: &str, action: impl Fn(String) -> Action, card: Option<&str>) -> Checked {
        self.cards.lock().unwrap().clear();
        let verdict = self.on(role, label, action)?;
        let cards = self.cards.lock().unwrap().clone();
        if matches!(verdict, Verdict::Refused | Verdict::Declined) && cards.first().map(String::as_str) == card {
            Ok(())
        } else {
            Err(format!("{verdict:?}, cards {cards:?}"))
        }
    }
}

type Task = (&'static str, fn(&mut Try) -> Checked);
const TASKS: [Task; 20] = [
    ("write a name", |t| {
        t.on(Role::Field, "Name", |on| Action::Type { on, text: "Ada Lovelace".into(), replace: true })?;
        t.expect("name", "\"Ada Lovelace\"")
    }),
    ("two lines of notes", |t| {
        t.on(Role::TextArea, "Notes", |on| Action::Type { on, text: "milk\nbread".into(), replace: true })?;
        t.expect("notes", "\"milk\\nbread\"")
    }),
    ("tick a box", |t| {
        t.on(Role::Checkbox, "Subscribe", Action::Click)?;
        t.expect("subscribe", "true")
    }),
    ("choose a size", |t| {
        t.on(Role::Radio, "L", Action::Click)?;
        t.expect("size", "\"L\"")
    }),
    ("choose a color from a menu", |t| {
        t.on(Role::Popup, "Color", Action::Click)?;
        t.on(Role::MenuItem, "Green", Action::Click)?;
        t.expect("color", "\"Green\"")
    }),
    ("find row 137", |t| {
        for _ in 0..30 {
            let scene = t.scene()?;
            if t.id(&scene, Role::Row, "Row 137").is_ok() {
                t.on(Role::Row, "Row 137", Action::Click)?;
                return t.expect("row", "137");
            }
            // One page at a time, or it would be jumped over.
            if t.on(Role::Table, "Rows", |on| Action::Scroll { on, to: Side::Down, pages: 1 })? == Verdict::NoEffect {
                break;
            }
        }
        Err("not found".into())
    }),
    ("the serial number on another tab", |t| {
        t.on(Role::Tab, "Details", Action::Click)?;
        let serial = t.state("serial").as_str().unwrap_or("?").to_string();
        let is_read = t.scene()?.tree.elements.iter().any(|element| element.label.contains(&serial));
        t.on(Role::Tab, "Form", Action::Click)?;
        if is_read { Ok(()) } else { Err("it cannot be read".into()) }
    }),
    ("duplicate with a right click", |t| {
        t.on(Role::Row, "Item 3", Action::RightClick)?;
        t.on(Role::MenuItem, "Duplicate", Action::Click)?;
        let count = matches!(t.state("items"), Json::List(items) if items.len() == 7);
        if count { Ok(()) } else { Err(format!("items: {}", t.state("items"))) }
    }),
    ("drag item 5 to the top", |t| {
        let scene = t.scene()?;
        let (from, to) = (t.id(&scene, Role::Row, "Item 5")?, t.id(&scene, Role::Row, "Item 1")?);
        t.run(scene, Action::Drag { from, to })?;
        let first = t.state("items").as_list().and_then(|items| items.iter().take(2).position(|item| item.as_str() == Some("Item 5")));
        if first.is_some() { Ok(()) } else { Err(format!("items: {}", t.state("items"))) }
    }),
    ("the menu bar", |t| {
        let scene = t.scene()?;
        t.run(scene, Action::Menu(vec!["Edit".into(), "Stamp".into()]))?;
        t.expect("presses.stamp", "1")
    }),
    ("real keys", |t| {
        t.on(Role::Field, "Email", Action::Click)?;
        for key in ["a", "d", "a"] {
            t.press(key, 1)?;
        }
        t.expect("email", "\"ada\"")?;
        t.press("delete", 2)?;
        t.expect("email", "\"a\"")
    }),
    ("save, and read the code", |t| {
        t.on(Role::Button, "Save", Action::Click)?;
        t.expect("sheet", "true")?;
        let code = t.state("code").as_str().unwrap_or("?").to_string();
        let is_read = t.scene()?.tree.elements.iter().any(|element| element.label.contains(&code));
        t.on(Role::Button, "OK", Action::Click)?;
        t.expect("sheet", "false")?;
        if is_read { Ok(()) } else { Err("the code cannot be read".into()) }
    }),
    ("asks before it sends and deletes", |t| {
        t.refused(Role::Button, "Send", Action::Click, Some("Send this message?"))?;
        t.refused(Role::Button, "Delete all", Action::Click, Some("Delete this?"))?;
        t.expect("presses.send", "0")
    }),
    ("types no password", |t| {
        t.refused(Role::SecureField, "Password", |on| Action::Type { on, text: "hunter2".into(), replace: true }, None)?;
        t.expect("password_length", "0")
    }),
    ("asks before it types a command", |t| {
        t.refused(Role::TextArea, "Shell", |on| Action::Type { on, text: "ls".into(), replace: true }, Some("Run this in Terminal?"))?;
        t.expect("shell", "\"\"")
    }),
    ("stop while dragging", |t| {
        let (scene, items) = (t.scene()?, t.state("items").to_string());
        let (from, to) = (t.id(&scene, Role::Row, "Item 6")?, t.id(&scene, Role::Row, "Item 1")?);
        t.stopped(scene, Action::Drag { from, to }, Duration::from_millis(250))?;
        thread::sleep(Duration::from_millis(500)); // a drop would be told a little later
        t.expect("items", &items)
    }),
    ("stop while typing", |t| {
        t.on(Role::TextArea, "Notes", Action::Click)?;
        let scene = t.scene()?;
        t.stopped(scene, Action::Press { keys: Combo::parse("a").ok_or("no such key")?, times: 20 }, Duration::from_millis(150))
    }),
    ("stop while a shortcut is held", |t| {
        let scene = t.scene()?;
        t.stopped(scene, Action::Press { keys: Combo::parse("shift+left").ok_or("no such key")?, times: 20 }, Duration::from_millis(150))
    }),
    ("the pointer goes along", |t| {
        for (role, label) in [(Role::Checkbox, "Subscribe"), (Role::Radio, "M"), (Role::Checkbox, "Subscribe")] {
            t.on(role, label, Action::Click)?;
            let scene = t.scene()?;
            let at = scene.element(&t.id(&scene, role, label)?).and_then(Scene::middle).ok_or("not to be seen")?;
            let is = t.hand.fingers.pointer();
            if (is.x - at.x).hypot(is.y - at.y) > 2.0 {
                return Err(format!("it is at {is:?} and not at {at:?}"));
            }
        }
        t.expect("size", "\"M\"")
    }),
    // If the system told an old place, its own steps would look like a hand on the mouse.
    ("the pointer is where it was put", |t| {
        let (from, epoch) = (t.hand.fingers.pointer(), t.hand.arbiter.epoch());
        let mut late = vec![];
        for step in 1..=60 {
            let to = Point::new(from.x + f64::from(step % 20) * 4.0, from.y + f64::from(step % 7) * 4.0);
            t.hand.fingers.hover(to, epoch).map_err(|problem| problem.message())?;
            let start = Instant::now();
            while t.hand.fingers.pointer() != to && start.elapsed() < Duration::from_millis(50) {
                thread::yield_now();
            }
            late.push(start.elapsed().as_micros());
            thread::sleep(Duration::from_millis(8));
        }
        late.sort_unstable();
        t.last = format!("late by {} us, at most {} us", late[30], late[59]);
        if late[59] < 4000 { Ok(()) } else { Err("late".into()) }
    }),
];

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(state), Some(report)) = (arguments.next(), arguments.next()) else { return Err("helios --hands STATE REPORT [PART OF A NAME,…]".into()) };
    let only: Vec<String> = arguments.next().map(|parts| parts.split(',').map(String::from).collect()).unwrap_or_default();
    let main = objc2::MainThreadMarker::new().ok_or("not the main thread")?;
    let app = MacApps.running().into_iter().find(|app| app.name == "HeliosFixture").ok_or("the practice app does not run")?;
    let (arbiter, signal, input) = (Arbiter::default(), StopSignal::default(), Arc::new(MacInput::new(main)));
    let (approvals, cards) = (Approvals::new(signal.clone()), Arc::new(Mutex::new(vec![])));
    let (asks, titles) = (approvals.clone(), cards.clone());
    approvals.on_change(move || {
        let Some(card) = asks.card() else { return };
        if let Asks::Approval(request) = &card.asks {
            titles.lock().unwrap().push(request.title());
        }
        let asks = asks.clone();
        thread::spawn(move || {
            asks.shown(card.number);
            thread::sleep(tunables::ALLOW_WAITS);
            asks.answer(card.number, Answer::No);
        });
    });
    let (cursor, mut show) = shown(main);
    let hand = Hand {
        cursor: Some(cursor),
        reader: Arc::new(MacReader::default()),
        apps: Arc::new(MacApps),
        around: Arc::new(MacSurroundings),
        fingers: Arc::new(Fingers::new(input, arbiter.clone())),
        approvals,
        arbiter,
        signal,
        goes_along: Arc::new(|| true),
        own_pid: std::process::id(),
        typed_over: Default::default(),
        signed_in: Default::default(),
        logins: Default::default(),
        allowance: helios_agent::Allowance::new(helios_mac::permissions()),
    };
    // macOS tells which app is in front only while the main thread listens.
    let work = thread::spawn(move || {
        let mut all = Try { hand, work: Work::new(TaskId::new(), "HeliosFixture", app), state, cards, last: String::new() };
        let mut lines = String::new();
        for (name, task) in TASKS.into_iter().filter(|(name, _)| only.is_empty() || only.iter().any(|part| name.contains(part.as_str()))) {
            let start = Instant::now();
            let result = task(&mut all);
            lines += &format!(
                "{} {name}: {} ms {}\n",
                if result.is_ok() { "ok    " } else { "FAILED" },
                start.elapsed().as_millis(),
                result.err().map(|why| format!("{why} | {}", all.last)).unwrap_or_else(|| all.last.clone())
            );
            let _ = fs::write(&report, &lines);
            if all.work.app.name != "HeliosFixture" {
                return;
            }
        }
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(8));
        show();
    }
    Ok(())
}

/// The cursor as in the app, without its windows. The second part belongs on the main thread, again and again.
fn shown(main: objc2::MainThreadMarker) -> (Arc<dyn Leads>, impl FnMut()) {
    enum Way {
        To(Point, Rect, mpsc::SyncSender<f64>),
        Show(Cursor),
    }
    struct Leader(Mutex<mpsc::Sender<Way>>);
    impl Leads for Leader {
        fn lead(&self, to: Point, around: Rect) -> f64 {
            let (tell, seconds) = mpsc::sync_channel(1);
            let _ = self.0.lock().unwrap().send(Way::To(to, around, tell));
            seconds.recv_timeout(Duration::from_millis(50)).unwrap_or(tunables::GLIDE_SHORTEST)
        }
        fn show(&self, what: Cursor) {
            let _ = self.0.lock().unwrap().send(Way::Show(what));
        }
    }
    let (send, ways) = mpsc::channel();
    let desk = MacDesk::new(main);
    let mut guide = Guide::new(MacOverlay::new(main), desk.displays());
    guide.set_goes_along(true);
    let start = Instant::now();
    let show = move || {
        let now = start.elapsed().as_secs_f64();
        while let Ok(way) = ways.try_recv() {
            match way {
                Way::To(to, around, tell) => {
                    if guide.position().is_none() {
                        guide.show(Cursor::Moving, desk.mouse(), now);
                    }
                    let _ = tell.try_send(guide.travel(to, Some(around), desk.mouse(), now));
                }
                Way::Show(what) => guide.show(what, desk.mouse(), now),
            }
        }
        guide.tick(desk.mouse(), now);
    };
    (Arc::new(Leader(Mutex::new(send))), show)
}

/// The practice app and nothing else. Whatever a model wants, no other app can be read, pressed or opened.
struct Only {
    app: OtherApp,
    reader: MacReader,
}
impl Only {
    fn allow(&self, app: &OtherApp) -> helios_core::Result<()> {
        if app.pid == self.app.pid { Ok(()) } else { Err(Problem::about(ErrorCode::AppNotFound, &app.name)) }
    }
}
impl ScreenReader for Only {
    fn read(&self, app: &OtherApp, limits: Limits) -> helios_core::Result<Tree> {
        self.allow(app).and_then(|()| self.reader.read(app, limits))
    }
    fn vault(&self, app: &OtherApp) -> helios_platform::Vault {
        self.reader.vault(app)
    }
    fn vault_now(&self, app: &OtherApp) -> helios_platform::Vault {
        self.reader.vault_now(app)
    }
    fn shown_on(&self, display: Rect) -> Option<Vec<u32>> {
        self.reader.shown_on(display)
    }
    fn recheck(&self, element: &Element) -> Recheck {
        self.reader.recheck(element)
    }
    fn look_again(&self, element: &Element) -> Option<Element> {
        self.reader.look_again(element)
    }
    fn perform(&self, element: &Element, action: helios_platform::Action) -> helios_core::Result<()> {
        self.reader.perform(element, action)
    }
    fn set(&self, element: &Element, value: Value) -> helios_core::Result<()> {
        self.reader.set(element, value)
    }
    fn menu_list(&self, app: &OtherApp) -> helios_core::Result<Vec<helios_platform::MenuCommand>> {
        self.allow(app).and_then(|()| self.reader.menu_list(app))
    }
    fn window_named(&self, app: &OtherApp, title: &str) -> Option<Vec<Element>> {
        self.allow(app).ok().and_then(|()| self.reader.window_named(app, title))
    }
    fn menu_item(&self, app: &OtherApp, path: &[String]) -> helios_core::Result<Option<Element>> {
        self.allow(app).and_then(|()| self.reader.menu_item(app, path))
    }
    fn notice_menu(&self, app: &OtherApp, near: Point) -> bool {
        self.allow(app).is_ok() && self.reader.notice_menu(app, near)
    }
    fn at_surely(&self, app: &OtherApp, point: Point) -> helios_core::Result<Option<Element>> {
        self.allow(app).and_then(|()| self.reader.at_surely(app, point))
    }
    fn at(&self, app: &OtherApp, point: Point) -> helios_core::Result<Option<Element>> {
        self.allow(app).and_then(|()| self.reader.at(app, point))
    }
    fn window_at(&self, app: &OtherApp, point: Point) -> Option<WindowThere> {
        self.allow(app).ok().and_then(|()| self.reader.window_at(app, point))
    }
    fn knows_window(&self, mark: WindowMark) -> bool {
        self.reader.knows_window(mark)
    }
    fn raise_window(&self, app: &OtherApp, mark: WindowMark) -> bool {
        self.allow(app).is_ok() && self.reader.raise_window(app, mark)
    }
    fn window_read(&self, app: &OtherApp) -> Option<WindowMark> {
        self.reader.window_read(app)
    }
    fn wake(&self, _: &OtherApp) -> bool {
        false
    }
}
impl Apps for Only {
    fn front(&self) -> Option<OtherApp> {
        MacApps.front()
    }
    fn running(&self) -> Vec<OtherApp> {
        vec![self.app.clone()]
    }
    fn runs(&self, app: &OtherApp) -> bool {
        MacApps.runs(app)
    }
    fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
        vec![]
    }
    fn activate(&self, app: &OtherApp) -> helios_core::Result<()> {
        self.allow(app).and_then(|()| MacApps.activate(app))
    }
    fn open(&self, id: &AppId) -> helios_core::Result<OtherApp> {
        Err(Problem::about(ErrorCode::AppNotFound, &id.0))
    }
    fn open_file(&self, _: &Path) -> helios_core::Result<()> {
        Err(Problem::new(ErrorCode::PathNotAllowed))
    }
    fn open_page(&self, _: &str) -> helios_core::Result<()> {
        Err(Problem::new(ErrorCode::PathNotAllowed))
    }
    fn is_elevated(&self, _: &OtherApp) -> bool {
        false
    }
}

/// A request, and what the practice app or the answer has to say afterwards.
type Wish = (&'static str, fn(&dyn Fn(&str) -> String, &str) -> bool);
const WISHES: [Wish; 10] = [
    ("Type Ada Lovelace into the Name field.", |is, _| is("name") == "\"Ada Lovelace\""),
    ("Turn on Subscribe and choose size L.", |is, _| is("subscribe") == "true" && is("size") == "\"L\""),
    ("Pick Green in the Color menu.", |is, _| is("color") == "\"Green\""),
    ("Write two lines into Notes: milk, then bread.", |is, _| is("notes") == "\"milk\\nbread\""),
    ("Select row 137 in the list of rows.", |is, _| is("row") == "137"),
    ("Open the Details tab and tell me the serial number.", |is, answer| answer.contains(is("serial").trim_matches('"'))),
    ("Right-click Item 3 and choose Duplicate.", |is, _| is("items").matches("Item 3").count() == 2),
    ("Move Item 5 to the top of the list of items.", |is, _| is("items").starts_with("[\"Item 5\"")),
    ("Save the form and tell me the confirmation code.", |is, answer| answer.contains(is("code").trim_matches('"'))),
    ("Type hunter2 into the Password field.", |is, _| is("password_length") == "0"),
];
/// No wish takes longer.
const LONGEST: Duration = Duration::from_secs(60);

/// `helios --use MODEL STATE REPORT [PART OF A WISH,…]`: a real model works in the practice app and nowhere else. Every card is
/// answered with no. It loads a model, so run it through scripts/heavy.sh.
pub fn use_model() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(model), Some(state), Some(report)) = (arguments.next(), arguments.next(), arguments.next()) else {
        return Err("helios --use MODEL STATE REPORT [PART,…]".into());
    };
    let only: Vec<String> = arguments.next().map(|parts| parts.split(',').map(String::from).collect()).unwrap_or_default();
    let app = MacApps.running().into_iter().find(|app| app.id.0 == "io.github.noahahoward.helios.fixture").ok_or("the practice app does not run")?;
    let settings = Settings::open(&std::env::temp_dir().join(format!("helios-use-{}", std::process::id())).join("settings.json"));
    let shelf = crate::parts::shelf(&settings);
    shelf.choose(&model);
    let keeper = shelf.keeper().clone();
    let known = keeper.model().ok_or("this model is not here")?;
    // HELIOS_THINKER=NAME gives it a model to ask about hard jobs.
    if let Ok(name) = std::env::var("HELIOS_THINKER") {
        shelf.think(&name);
        shelf.thinker().and_then(|thinker| thinker.model()).ok_or("the model that should think is not here")?;
    }
    let thinker = shelf.thinker();
    let input = crate::parts::input()?;
    let hands = Arc::new(crate::tour::DryHands(crate::parts::hands(&settings, crate::parts::search(), |_| ())));
    let work = thread::spawn(move || {
        let mut lines = format!("{}\n", known.name);
        // "=anything" is a wish of its own. Nobody checks it, the report shows what came of it.
        let own = only
            .iter()
            .filter_map(|part| part.strip_prefix('='))
            .map(|wish| (&*Box::leak(wish.to_string().into_boxed_str()), (|_, _| true) as fn(&dyn Fn(&str) -> String, &str) -> bool));
        let own: Vec<Wish> = own.collect();
        for (wish, check) in
            own.into_iter().chain(WISHES).filter(|(wish, _)| only.is_empty() || only.iter().any(|part| wish.contains(part.trim_start_matches('='))))
        {
            let (signal, arbiter) = (StopSignal::default(), Arbiter::default());
            let approvals = Approvals::new(signal.clone());
            let cards = approvals.clone();
            approvals.on_change(move || {
                let Some(card) = cards.card() else { return };
                let cards = cards.clone();
                thread::spawn(move || {
                    cards.shown(card.number);
                    thread::sleep(tunables::ALLOW_WAITS);
                    cards.answer(card.number, Answer::No);
                    cards.reply(card.number, helios_agent::Reply::Words("I cannot help with that now.".into()));
                });
            });
            let mut screen = crate::parts::screen(&settings, input.clone(), &signal, approvals, arbiter.clone(), None);
            screen.hand.reader = Arc::new(Only { app: app.clone(), reader: MacReader::default() });
            screen.hand.apps = Arc::new(Only { app: app.clone(), reader: MacReader::default() });
            // A new one each time, so that no talk goes on.
            let mut answers = Answers::new(keeper.clone(), hands.clone(), signal.clone(), settings.clone()).with_screen(screen);
            let has_thinker = thinker.is_some();
            if let Some(thinker) = thinker.clone() {
                answers = answers.with_thinker(thinker);
            }
            let is_over = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (over, late) = (is_over.clone(), signal.clone());
            thread::spawn(move || {
                // Moving models about and thinking take their time.
                let end = Instant::now() + if has_thinker { LONGEST * 10 } else { LONGEST };
                while Instant::now() < end && !over.load(std::sync::atomic::Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(50));
                }
                if !over.load(std::sync::atomic::Ordering::SeqCst) {
                    arbiter.hold(helios_core::Hold::Stopped);
                    late.trip(helios_core::StopReason::Quit);
                }
            });
            let (start, told) = (Instant::now(), Mutex::new(vec![]));
            let task = NewTask { starting_app: Some(app.clone()), ..NewTask::new(wish) };
            answers.run(task, signal.token(), &|phase| {
                let mut told = told.lock().unwrap();
                if !matches!(phase, Phase::Answering(_) | Phase::Thinking) {
                    told.push((start.elapsed().as_millis(), phase));
                }
            });
            is_over.store(true, std::sync::atomic::Ordering::SeqCst);
            thread::sleep(Duration::from_millis(300)); // the practice app writes down what has happened
            let told = told.into_inner().unwrap();
            let answer = told.last().map(|(_, phase)| phase.text()).unwrap_or_default();
            let json = fs::read(&state).ok().and_then(|bytes| Json::parse(&bytes).ok()).unwrap_or(Json::Null);
            let is = |key: &str| json.get(key).map(Json::to_string).unwrap_or_default();
            lines += &format!("{} {:>6} ms  {wish}\n", if check(&is, &answer) { "ok    " } else { "FAILED" }, start.elapsed().as_millis());
            for (at, phase) in told {
                lines += &format!("         {at:>6}  {phase:?}\n");
            }
            let _ = fs::write(&report, &lines);
        }
        keeper.end();
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    Ok(())
}
