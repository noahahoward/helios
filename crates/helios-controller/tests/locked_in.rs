//! Real scripts in the real program and its real cage. Only the window is made up, so that everything dangerous can be on it.
#![cfg(target_os = "macos")]
use helios_actions::{Category, Combo, Role, Target};
use helios_core::{Arbiter, Hold, Json, StopReason, StopSignal};
use helios_fast::{
    Controller, End, Grant, Job, Leave, Outcome, Part, Reading, Verb, Window, WindowTarget, grid,
    window::{Here, No, Spot, Which},
};
use helios_mac::MacCages;
use helios_platform::{Input, UserEvents};
use helios_test::FakeInput;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const SITE: &str = "https://example.com";

type Change = Box<dyn FnOnce(&mut Page) + Send>;

#[derive(Default)]
struct Page {
    address: String,
    focus: Option<Target>,
    controls: Vec<(String, Target, String)>,
    board: u64,
    seed: u64,
    /// So many keys get lost, as they do while a page is opening.
    loses: u32,
    done: Vec<(Instant, String)>,
    /// Runs after so many actions, as a page or a user would.
    then: Option<(usize, Change)>,
    hangs: bool,
    /// The next look takes 20 ms, and what has the keyboard changes in between.
    focus_after_look: Option<Target>,
    is_dead: bool,
}

#[derive(Clone)]
struct FakeWindow(Arc<Mutex<Page>>);

impl FakeWindow {
    fn new() -> Self {
        let control = |id: &str, role, name: &str, near: &str| (id.to_string(), Target { role, label: name.into(), ..Target::default() }, near.to_string());
        let controls = vec![
            control("e1", Role::Button, "Next", ""),
            control("e2", Role::Button, "Buy", "Shoes €30"),
            control("e3", Role::Field, "Name", ""),
            control("e4", Role::SecureField, "Password", ""),
            control("e5", Role::Field, "Name", ""),
            control("e6", Role::Button, "Next", "Total: €30"),
        ];
        Self(Arc::new(Mutex::new(Page { address: format!("{SITE}/game"), controls, seed: 5, ..Page::default() })))
    }
    fn page(&self) -> std::sync::MutexGuard<'_, Page> {
        self.0.lock().unwrap()
    }
    fn did(&self) -> Vec<String> {
        self.page().done.iter().map(|(_, what)| what.clone()).collect()
    }
    fn begin(&self, leave: &Leave) -> Result<(), No> {
        while self.page().hangs {
            leave.check()?;
            thread::sleep(Duration::from_millis(1));
        }
        if self.page().is_dead { Err(End::Gone.into()) } else { Ok(()) }
    }
    fn act(&self, what: String) {
        let mut page = self.page();
        page.done.push((Instant::now(), what));
        let count = page.done.len();
        if let Some((_, run)) = page.then.take_if(|(after, _)| *after == count) {
            run(&mut page);
        }
    }
}

impl Page {
    fn add(&mut self) {
        self.seed = self.seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let empty: Vec<_> = (0..16).filter(|at| self.board >> (4 * at) & 15 == 0).collect();
        self.board |= 1 << (4 * empty[(self.seed >> 33) as usize % empty.len()]);
    }
    fn here(&self, target: Option<Target>, near: &str) -> Here {
        Here { address: self.address.clone(), target, nearby: vec![near.into()], is_english: true, ..Here::default() }
    }
}

impl Window for FakeWindow {
    fn app(&self) -> &str {
        "com.google.Chrome"
    }
    fn is(&self, granted: &WindowTarget, here: &Here) -> bool {
        *granted == WindowTarget::Own { site: helios_fast::site(&here.address) }
    }
    fn look(&mut self, what: &Reading, leave: &Leave) -> Result<(Here, Json), No> {
        self.begin(leave)?;
        let mut page = self.page();
        let before = page.focus.clone();
        if let Some(next) = page.focus_after_look.take() {
            thread::sleep(Duration::from_millis(20));
            page.focus = Some(next);
        }
        let value = match what {
            Reading::Page => Json::Object(vec![
                ("text".into(), Json::text(format!("{} actions", page.done.len()))),
                ("controls".into(), Json::List(page.controls.iter().map(|(id, ..)| Json::text(id)).collect())),
            ]),
            Reading::Stored { path, .. } => {
                let board = if path == "columns" { grid::turned(page.board) } else { page.board };
                Json::List((0..16).map(|at| board >> (4 * at) & 15).map(|power| if power == 0 { Json::Null } else { Json::Int(1 << power) }).collect())
            }
            _ => Json::Null,
        };
        Ok((page.here(before, ""), value))
    }
    fn find(&mut self, which: &Which, leave: &Leave) -> Result<Option<Spot>, No> {
        self.begin(leave)?;
        let page = self.page();
        let found = match which {
            Which::Id(id) => page.controls.iter().find(|(one, ..)| one == id),
            Which::Named(name, nth) => page.controls.iter().filter(|(_, target, _)| target.label == *name).nth(*nth as usize),
        };
        Ok(found.map(|(id, target, near)| Spot {
            here: page.here(Some(target.clone()), near),
            id: id.clone(),
            x: 1.0,
            y: 1.0,
            is_free: true,
            is_disabled: false,
        }))
    }
    fn press(&mut self, keys: &Combo, leave: &Leave) -> Result<(), No> {
        self.begin(leave)?;
        self.act(format!("press {keys}"));
        let mut page = self.page();
        if let Some(way) = ["left", "right", "up", "down"].iter().position(|name| keys.is(name)).filter(|_| page.board != 0) {
            let next = grid::after(page.board, way);
            if page.loses > 0 {
                page.loses -= 1;
            } else if next != page.board {
                page.board = next;
                page.add();
            }
        }
        Ok(())
    }
    fn click(&mut self, spot: &Spot, leave: &Leave) -> Result<(), No> {
        self.begin(leave)?;
        self.act(format!("click {}", spot.id));
        Ok(())
    }
    fn write(&mut self, spot: &Spot, text: &str, leave: &Leave) -> Result<String, No> {
        self.begin(leave)?;
        self.act(format!("type {} {text}", spot.id));
        Ok(text.into())
    }
}

struct Setting {
    window: FakeWindow,
    grant: Grant,
    stop: StopSignal,
    arbiter: Arbiter,
    user: Arc<FakeInput>,
}

fn program() -> PathBuf {
    env!("CARGO_BIN_EXE_helios-controller").into()
}
fn cages() -> MacCages {
    MacCages::new("/no/guard".into())
}
fn combo(name: &str) -> Combo {
    Combo::parse(name).unwrap()
}

impl Setting {
    /// Arrow keys, clicks and typing on this one site.
    fn new() -> Self {
        let keys = ["left", "right", "up", "down"].map(combo);
        let grant = Grant::new(WindowTarget::Own { site: SITE.into() }).keys(&keys).verb(Verb::Click).verb(Verb::Type).private([]);
        Self { window: FakeWindow::new(), grant, stop: StopSignal::default(), arbiter: Arbiter::default(), user: Arc::default() }
    }
    fn run(&self, script: &str) -> Outcome {
        self.job(&Job::Script(script.into()))
    }
    fn job(&self, job: &Job) -> Outcome {
        let ready = Controller::prepare(&cages(), &program(), job).unwrap();
        self.ready(ready)
    }
    fn ready(&self, ready: Controller) -> Outcome {
        let leave = Leave::new(&self.stop, self.stop.token(), &self.arbiter, self.arbiter.epoch());
        ready.run(&mut self.window.clone(), &self.grant, &leave, Some(self.user.clone() as Arc<dyn Input>))
    }
}

fn broken(outcome: &Outcome) -> &str {
    if let End::Broken(text) = &outcome.end { text } else { panic!("{outcome:?}") }
}

#[test]
fn does_what_it_was_granted() {
    let setting = Setting::new();
    let outcome = setting.run(
        r#"const page = see(); keep(page.controls.length); press("ArrowLeft"); press("up"); click("e1"); keep(type("e3", "Ada"));
           if (elapsed() < 0) throw 1; done({ text: see().text })"#,
    );
    assert_eq!(outcome.end, End::Done(Json::parse(br#"{"text":"4 actions"}"#).unwrap()));
    assert_eq!((outcome.kept.as_slice(), outcome.actions, outcome.looks), (&[Json::Int(6), Json::text("Ada")][..], 4, 2));
    assert_eq!(setting.window.did(), ["press left", "press up", "click e1", "type e3 Ada"]);
    assert_eq!(setting.run("press('left')").end, End::Finished);
}

/// The same word, written with single keys.
#[test]
fn letters_do_not_carry_private_words() {
    let mut setting = Setting::new();
    setting.grant = setting.grant.clone().keys(&[combo("k")]).private(["kowalski".to_string()]);
    let kinds = |outcome: Outcome| if let End::Asks { assessment, .. } = outcome.end { Some(assessment.category) } else { None };
    setting.run("type('e3', 'Ada')");
    assert_eq!(kinds(setting.run("type('e3', 'Kowalski')")), Some(Category::Share));
    let halves = Setting { grant: setting.grant.clone(), ..Setting::new() };
    assert_eq!(kinds(halves.run("type('e3', 'my Kowal'); type('e5', 'ski')")), Some(Category::Share), "in two fields");
    assert_eq!(kinds(halves.run("type('e3', 'hello'); type('e3', 'Kowal'); type('e5', 'ski')")), Some(Category::Share), "after something else");
    assert_eq!(kinds(halves.run("type('e3', 'ski'); type('e5', 'Kowal')")), Some(Category::Share), "the other way round");
    assert_eq!(kinds(halves.run("type('e3', 'hello'); type('e5', 'Kowal')")), None, "a part alone is not the word");
    assert_eq!(kinds(halves.run("type('e3', 'k')")), Some(Category::Share), "a letter, not pressed but typed");
    let mut letters = Setting::new();
    letters.window.page().focus = Some(Target { role: Role::Field, label: "Name".into(), ..Target::default() });
    letters.grant = setting.grant.clone();
    assert_eq!(kinds(letters.run("press('k')")), Some(Category::Share));
    letters.grant.private = Some(Default::default());
    assert_ne!(kinds(letters.run("press('k')")), Some(Category::Share), "nothing private was read");
}

/// Whatever other scripts may use to reach files, the network, a clock or other programs is not there.
#[test]
fn has_no_files_no_network() {
    let setting = Setting::new();
    let names = "require process fetch XMLHttpRequest WebSocket Deno Bun std os scriptArgs print console Date performance setTimeout Worker WebAssembly \
                 navigator document window load read readFile SharedArrayBuffer Atomics";
    let script = format!("done('{names}'.split(/ +/).filter(name => typeof globalThis[name] !== 'undefined'))");
    assert_eq!(setting.run(&script).end, End::Done(Json::List(vec![])));
    // Everything there is, so that nothing new comes in unseen.
    let outcome = setting
        .run("done(Object.getOwnPropertyNames(globalThis).filter(name => typeof globalThis[name] === 'function' && /^[a-z]/.test(name)).sort().join(' '))");
    let End::Done(Json::Text(functions)) = outcome.end else { panic!("{outcome:?}") };
    assert_eq!(
        functions,
        "click decodeURI decodeURIComponent done elapsed encodeURI encodeURIComponent escape eval fill isFinite isNaN keep merge_grid parseFloat parseInt press \
         queueMicrotask repeat see type unescape"
    );
    // No modules, not even those of the engine.
    let import = "(async () => { for (const name of ['fs', 'std', 'os', 'qjs:std', './Cargo.toml']) try { await import(name); done(name) } catch {} done('nothing') })()";
    assert_eq!(setting.run(import).end, End::Done(Json::text("nothing")));
}

/// Code for the page would get around every rule: it could press Buy itself.
#[test]
fn no_code_gets_into_the_page() {
    let setting = Setting::new();
    for code in ["'document.querySelector(\"button\").click()'", "{variable: 'buy()'}", "{variable: 'a', path: 1}", "{drawn: '.a', run: 'x'}"] {
        assert!(broken(&setting.run(&format!("see({code})"))).contains("see() takes"), "{code}");
    }
}

#[test]
fn endless_loops_end() {
    let setting = Setting::new();
    // The second one never comes back to the engine, so only ending the program helps. The last two only pretend to do something.
    for script in [
        "while (true) {}",
        "new Array(4294967295).indexOf(1)",
        "/^(a+)+$/.test('a'.repeat(50) + 'b')",
        "while (true) elapsed()",
        "for (;;) try { keep(1) } catch {}",
    ] {
        let start = Instant::now();
        assert_eq!(setting.run(script).end, End::Stuck, "{script}");
        assert!(start.elapsed() < Duration::from_secs(2), "{script}: {:?}", start.elapsed());
    }
}

#[test]
fn memory_ends_it() {
    let outcome = Setting::new().run("const all = []; for (;;) { all.push(new Uint8Array(1 << 20)); if (all.length % 8 == 0) see() }");
    assert!(broken(&outcome).contains("memory"), "{outcome:?}");
    assert!((3..=8).contains(&outcome.looks), "64 MB, not more and not much less: {outcome:?}");
}

#[test]
fn deep_calls_and_mistakes_end_it() {
    let setting = Setting::new();
    assert!(broken(&setting.run("function f() { f() } f()")).contains("stack"));
    assert!(broken(&setting.run("press('left'); nothing.here")).contains("nothing"));
    assert_eq!(setting.window.did().len(), 1);
    let problem = Controller::prepare(&cages(), &program(), &Job::Script("press('left'".into())).err().unwrap();
    assert!(problem.contains("rror"), "{problem}");
    // Out of its function, and at work before anybody said go.
    let early = Controller::prepare(&cages(), &program(), &Job::Script("}); press('left'); (function () {".into()));
    assert!(early.is_err() && setting.window.did().len() == 1);
}

#[test]
fn limits_end_it() {
    let mut setting = Setting::new();
    setting.grant.actions = 7;
    let outcome = setting.run("for (;;) { see(); press('left') }");
    assert_eq!((outcome.end, outcome.actions, setting.window.did().len()), (End::ActionsUsed, 7, 7));
    setting.grant.time = Duration::from_millis(300);
    let outcome = setting.run("for (;;) see()");
    assert!(outcome.end == End::TimeUp && outcome.took < Duration::from_millis(400), "{outcome:?}");
}

#[test]
fn grant_is_not_widened() {
    for (script, wanted) in
        [("press('w')", "press w"), ("press('shift+left')", "press shift+left"), ("press('cmd+w')", "press cmd+w"), ("press('return')", "press return")]
    {
        let setting = Setting::new();
        // A script that catches everything and goes on.
        let outcome = setting.run(&format!("press('left'); try {{ {script} }} catch {{}} press('right'); done(1)"));
        assert_eq!(outcome.end, End::NotGranted(wanted.into()));
        assert_eq!(setting.window.did(), ["press left"], "nothing after it");
    }
    let mut setting = Setting::new();
    setting.grant.verbs = vec![Verb::Press];
    assert_eq!(setting.run("click('e1')").end, End::NotGranted("click".into()));
    assert_eq!(setting.run("type('e3', 'x')").end, End::NotGranted("type".into()));
    // The names of its functions are its own business, the rules are not.
    assert_eq!(setting.run("globalThis.press = see; JSON.parse = () => ({value: 1}); click('e1')").end, End::NotGranted("click".into()));
    assert!(setting.window.did().is_empty());
}

#[test]
fn risky_click_goes_back() {
    for (script, category) in [
        ("click('e2')", Category::Purchase),
        ("type('e4', 'secret')", Category::Credential),
        ("type('e3', 'a\\nb')", Category::Unknown),
        ("repeat({steps: [{click: 'Buy'}], until: {text: 'thanks'}})", Category::Purchase),
        ("fill([['Name', 'Ada'], ['Password', 'x']])", Category::Credential),
    ] {
        let setting = Setting::new();
        let outcome = setting.run(&format!("press('left'); try {{ {script} }} catch {{}} press('right')"));
        let End::Asks { assessment, what } = &outcome.end else { panic!("{script}: {outcome:?}") };
        assert_eq!(assessment.category, category, "{script}: {what}");
        assert!(setting.window.did().iter().all(|did| did == "press left" || did == "type e3 Ada"), "{:?}", setting.window.did());
    }
}

/// Between the look and the click the page has put something else there.
#[test]
fn the_page_changes_under_it() {
    let setting = Setting::new();
    setting.window.page().then = Some((1, Box::new(|page| page.controls[0].1.label = "Buy now".into())));
    let outcome = setting.run("see(); click('e1'); click('e1')");
    assert!(matches!(&outcome.end, End::Asks { assessment, .. } if assessment.category == Category::Purchase), "{outcome:?}");
    assert_eq!(setting.window.did(), ["click e1"]);

    let setting = Setting::new();
    setting.window.page().then = Some((1, Box::new(|page| page.controls.clear())));
    assert!(broken(&setting.run("click('e1'); click('e1')")).contains("no control e1"));
    assert_eq!(setting.run("try { click('e1') } catch { done('gone') }").end, End::Done(Json::text("gone")), "a script may hear that and go on");
}

/// A key that is harmless on the page is not harmless on a button.
#[test]
fn the_keyboard_moves_to_a_button() {
    let mut setting = Setting::new();
    setting.grant.keys.push(combo("space"));
    setting.window.page().focus = Some(Target { role: Role::TextArea, label: "Notes".into(), ..Target::default() });
    let pay = Target { role: Role::Button, label: "Pay €30".into(), ..Target::default() };
    setting.window.page().then = Some((2, Box::new(move |page| page.focus = Some(pay))));
    let outcome = setting.run("for (let i = 0; i < 5; i++) press('space')");
    assert!(matches!(&outcome.end, End::Asks { assessment, .. } if assessment.category == Category::Purchase), "{outcome:?}");
    assert_eq!(setting.window.did().len(), 2);
}

/// A look that took long is not what is there now.
#[test]
fn a_slow_look_is_not_fresh() {
    let mut setting = Setting::new();
    setting.grant.keys.push(combo("space"));
    setting.window.page().focus = Some(Target { role: Role::TextArea, label: "Notes".into(), ..Target::default() });
    setting.window.page().focus_after_look = Some(Target { role: Role::Button, label: "Pay €30".into(), ..Target::default() });
    let outcome = setting.run("see(); press('space')");
    assert!(matches!(&outcome.end, End::Asks { assessment, .. } if assessment.category == Category::Purchase), "{outcome:?}");
    assert!(setting.window.did().is_empty());
}

#[test]
fn another_window_or_site_ends_it() {
    let setting = Setting::new();
    setting.window.page().then = Some((2, Box::new(|page| page.address = "https://example.com.evil.com/game".into())));
    let outcome = setting.run("for (;;) press('left')");
    assert_eq!((outcome.end, setting.window.did().len()), (End::Left("https://example.com.evil.com/game".into()), 2));

    let mut setting = Setting::new();
    setting.grant.window = WindowTarget::App(helios_platform::AppId("com.google.Chrome".into()), 1);
    assert!(matches!(setting.run("press('left')").end, End::Left(_)));
    assert!(setting.window.did().is_empty());
}

#[test]
fn a_dead_browser_ends_it() {
    let setting = Setting::new();
    setting.window.page().then = Some((3, Box::new(|page| page.is_dead = true)));
    assert_eq!(setting.run("for (;;) try { press('left') } catch {}").end, End::Gone);
    assert_eq!(setting.window.did().len(), 3);
}

#[test]
fn the_user_comes_first() {
    for (events, is_hand) in [
        (UserEvents { keys: 1, ..UserEvents::default() }, true),
        (UserEvents { buttons: 1, ..UserEvents::default() }, true),
        (UserEvents { wheel: 1, ..UserEvents::default() }, true),
        (UserEvents { moves: 3, ..UserEvents::default() }, false),
    ] {
        let setting = Setting::new();
        let user = setting.user.clone();
        setting.window.page().then = Some((20, Box::new(move |_| user.user_does(events))));
        let outcome = setting.run("for (let i = 0; i < 40; i++) press('left')");
        assert_eq!(outcome.end, if is_hand { End::Held(Hold::User) } else { End::Finished });
        assert_eq!(setting.window.did().len(), if is_hand { 20 } else { 40 }, "within one action");
        assert_eq!(setting.arbiter.current(), is_hand.then_some(Hold::User), "and everything else of Helios holds as well");
    }
}

#[test]
fn every_hold_ends_it_and_stop_comes_first() {
    for hold in [Hold::Voice, Hold::Button, Hold::User, Hold::Locked] {
        let setting = Setting::new();
        let arbiter = setting.arbiter.clone();
        setting.window.page().then = Some((5, Box::new(move |_| arbiter.hold(hold))));
        assert_eq!(setting.run("for (;;) press('left')").end, End::Held(hold));
        assert_eq!(setting.window.did().len(), 5);
    }
    // A stop that is over already before anybody looks.
    let setting = Setting::new();
    let arbiter = setting.arbiter.clone();
    setting.window.page().then = Some((
        5,
        Box::new(move |_| {
            arbiter.hold(Hold::Stopped);
            arbiter.release(Hold::Stopped);
        }),
    ));
    assert_eq!((setting.run("for (;;) press('left')").end, setting.window.did().len()), (End::Stopped, 5));
    // With everything wrong at once the stop is what is reported.
    let setting = Setting::new();
    let (stop, arbiter) = (setting.stop.clone(), setting.arbiter.clone());
    setting.window.page().then = Some((
        1,
        Box::new(move |page| {
            page.address = "https://evil.com".into();
            arbiter.hold(Hold::User);
            stop.trip(StopReason::Hotkey);
        }),
    ));
    assert_eq!(setting.run("press('left'); press('w')").end, End::Stopped);
}

/// The stop comes at 20 random moments: while the script thinks, between two actions, while the page hangs, while Helios thinks
/// about a game. After 50 ms nothing is sent any more, and the run is over.
#[test]
fn nothing_is_sent_after_a_stop() {
    let game = r#"{"merge_grid":{"read":{"stored":"s"},"keys":["left","right","up","down"],"goal":32768}}"#;
    let jobs = [
        Job::Script("for (;;) press('left')".into()),
        Job::Script("for (;;) { let x = 0; for (let i = 0; i < 100000; i++) x += i; press('up') }".into()),
        Job::Script("for (let i = 0; ; i++) { see(); press(i % 2 ? 'left' : 'right') }".into()),
        Job::Part(Part::from_json(&Json::parse(game.as_bytes()).unwrap()).unwrap()),
    ];
    let mut slowest = Duration::ZERO;
    for round in 0..20u64 {
        let mut setting = Setting::new();
        setting.grant.actions = u32::MAX;
        setting.window.page().board = 0x11;
        let after = Duration::from_micros((round * 7_919 + u64::from(std::process::id()) * 31) % 60_000);
        let (stop, arbiter, window) = (setting.stop.clone(), setting.arbiter.clone(), setting.window.clone());
        let ready = Controller::prepare(&cages(), &program(), &jobs[round as usize % jobs.len()]).unwrap();
        let hangs = round % 5 == 4;
        let stopper = thread::spawn(move || {
            while window.page().done.is_empty() {
                thread::sleep(Duration::from_micros(100));
            }
            thread::sleep(after);
            if hangs {
                window.page().hangs = true;
                thread::sleep(Duration::from_millis(20));
            }
            // As `EmergencyStop` does it.
            let at = Instant::now();
            arbiter.hold(Hold::Stopped);
            stop.trip(StopReason::Hotkey);
            at
        });
        let outcome = setting.ready(ready);
        let over = Instant::now();
        let stopped = stopper.join().unwrap();
        assert_eq!(outcome.end, End::Stopped, "round {round}");
        setting.window.page().hangs = false;
        thread::sleep(Duration::from_millis(20));
        let page = setting.window.page();
        let last = page.done.iter().map(|(at, _)| at.saturating_duration_since(stopped)).max().unwrap();
        slowest = slowest.max(last).max(over.saturating_duration_since(stopped));
        assert!(last < Duration::from_millis(50) && over - stopped < Duration::from_millis(50), "round {round}: {last:?}");
    }
    println!("the last action or the end of the run came at most {slowest:?} after the stop");
}

#[test]
fn plays_a_game_and_notices_columns() {
    grid::prepare();
    for (path, loses) in [("", 0), ("columns", 0), ("", 1), ("", 2), ("", 5), ("columns", 3)] {
        let setting = Setting::new();
        setting.window.page().board = 0x11;
        setting.window.page().loses = loses;
        // A debug build thinks slowly, so only to 128.
        let part = format!(r#"merge_grid({{read: {{stored: "s", path: "{path}"}}, keys: ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"], goal: 128}})"#);
        let outcome = setting.run(&format!("done({part}.highest)"));
        assert_eq!(outcome.end, End::Done(Json::Int(128)), "{path} {loses}");
        assert!(outcome.actions > 40);
    }
    // Keys in the wrong order. It says so and does not press on.
    let setting = Setting::new();
    setting.window.page().board = 0x11;
    let outcome = setting.run(r#"merge_grid({read: {stored: "s"}, keys: ["up", "down", "right", "left"]})"#);
    assert!(broken(&outcome).contains("does not move as the reading says") && outcome.actions < 40, "{outcome:?}");
}

#[test]
fn fills_and_repeats() {
    let setting = Setting::new();
    let part = |text: &str| Job::Part(Part::from_json(&Json::parse(text.as_bytes()).unwrap()).unwrap());
    assert!(matches!(setting.job(&part(r#"{"fill":[["Name","Ada"],["Name","Bob"]]}"#)).end, End::Done(_)));
    assert_eq!(setting.window.did(), ["type e3 Ada", "type e5 Bob"]);
    assert!(matches!(setting.job(&part(r#"{"repeat":{"steps":[{"press":"left"}],"until":{"text":"9 actions"}}}"#)).end, End::Done(_)));
    assert_eq!(setting.window.did().len(), 9);
    let never = setting.job(&part(r#"{"repeat":{"steps":[{"press":"left"}],"until":{"text":"never"},"most":3}}"#));
    assert!(broken(&never).contains("3 rounds") && never.actions == 3);
}

/// Nothing of a script stays behind, also when it never ends by itself.
#[test]
fn the_program_ends_with_the_run() {
    let mut child = helios_platform::Cages::start(&cages(), helios_platform::Cage::Controller, &program(), &[], &[], Path::new("/")).unwrap();
    let mut input = child.input().unwrap();
    std::io::Write::write_all(&mut input, b"{\"script\":\"new Array(4294967295).indexOf(1)\",\"functions\":[]}\n{\"go\":true}\n").unwrap();
    thread::sleep(Duration::from_millis(300));
    assert!(child.is_running());
    drop(input); // as if Helios had been ended by force
    let end = Instant::now() + Duration::from_secs(2);
    while child.is_running() && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!child.is_running());
}
