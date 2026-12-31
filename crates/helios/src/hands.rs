//! `helios --hands STATE REPORT`: the first real presses, only in the practice app (scripts/build-fixture.sh), which writes into
//! STATE what has really happened to it. So nobody has to believe Helios. Debug builds only; start it with `open`.
use helios_actions::{Action, Combo, Role, Side, Step};
use helios_agent::{
    Answer, Approvals,
    act::{Hand, Verdict, Work},
    approval::Asks,
    scene::Scene,
};
use helios_core::{Arbiter, Json, StopSignal, id::TaskId, tunables};
use helios_fast::Fingers;
use helios_mac::{MacApps, MacInput, MacReader, MacSurroundings};
use helios_platform::Apps;
use std::{
    error::Error,
    fs,
    sync::{Arc, Mutex},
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
        if verdict == Verdict::Refused && cards.first().map(String::as_str) == card { Ok(()) } else { Err(format!("{verdict:?}, cards {cards:?}")) }
    }
}

type Task = (&'static str, fn(&mut Try) -> Checked);
const TASKS: [Task; 18] = [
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
    let hand = Hand {
        reader: Arc::new(MacReader::default()),
        apps: Arc::new(MacApps),
        around: Arc::new(MacSurroundings),
        fingers: Arc::new(Fingers::new(input, arbiter.clone())),
        approvals,
        arbiter,
        signal,
        puts_back: true,
        own_pid: std::process::id(),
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
                result.err().map(|why| format!("{why} | {}", all.last)).unwrap_or_default()
            );
            let _ = fs::write(&report, &lines);
            if all.work.app.name != "HeliosFixture" {
                return;
            }
        }
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    Ok(())
}
