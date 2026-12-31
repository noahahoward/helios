//! The real browser with a real page, but without a window on the screen. Needs an installed browser of the Chromium kind:
//!   cargo build -p helios-guard && cargo test -p helios-controller --test own_window -- --ignored
#![cfg(target_os = "macos")]
use helios_actions::{Category, Combo};
use helios_core::{Arbiter, Hold, Json, StopReason, StopSignal};
use helios_fast::{Browser, Controller, End, Grant, Job, Leave, Outcome, OwnWindow, Shown, Verb, WindowTarget, find_browser, own, site};
use helios_mac::{MacApps, MacCages};
use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn cages() -> MacCages {
    let guard = root().join("target/debug/helios-guard");
    assert!(guard.exists(), "run: cargo build -p helios-guard");
    MacCages::new(guard)
}
fn browser() -> Browser {
    find_browser(&MacApps, &MacApps).expect("a browser of the Chromium kind")
}

struct Setting {
    window: OwnWindow,
    run: Folder,
    stop: StopSignal,
    arbiter: Arbiter,
    grant: Grant,
}

impl Setting {
    /// In the same kind of place as in real life, because browsers keep their caches elsewhere for some folders.
    fn new(name: &str, page: &str) -> Self {
        let run = std::env::home_dir().unwrap().join(format!("Library/Application Support/Helios-test-{name}-{}", std::process::id()));
        let window = OwnWindow::open(&cages(), &browser(), &run, Shown::Hidden).unwrap();
        let keys = ["left", "right", "up", "down", "a", "return", "tab", "space"].map(|name| Combo::parse(name).unwrap());
        let page = root().join("Lab/web").join(page);
        let grant =
            Grant::new(WindowTarget::Own { site: site(&format!("file://{}", page.display())) }).keys(&keys).verb(Verb::Click).verb(Verb::Type).private([]);
        let mut setting = Self { window, run: Folder(run), stop: StopSignal::default(), arbiter: Arbiter::default(), grant };
        setting.window.go_to_file(&page, &setting.leave()).unwrap();
        setting
    }
    fn leave(&self) -> Leave {
        Leave::new(&self.stop, self.stop.token(), &self.arbiter, self.arbiter.epoch())
    }
    fn run(&mut self, script: &str) -> Outcome {
        let ready = Controller::prepare(&cages(), Path::new(env!("CARGO_BIN_EXE_helios-controller")), &Job::Script(script.into())).unwrap();
        let leave = self.leave();
        ready.run(&mut self.window, &self.grant, &leave, None)
    }
    fn done(&mut self, script: &str) -> String {
        match self.run(script).end {
            End::Done(Json::Text(text)) => text,
            End::Done(json) => json.to_string(),
            other => panic!("{script}: {other:?}"),
        }
    }
    fn list(&mut self) -> String {
        self.done("done(see({drawn: 'li'}).join())")
    }
}
/// Goes after the window, in this order.
struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        // Browsers make empty folders there, whatever they are told about their cache.
        let _ = std::fs::remove_dir_all(std::env::home_dir().unwrap().join("Library/Caches").join(self.0.file_name().unwrap()));
    }
}

/// Finds a control by its name, as a script does it.
const FIND: &str = "const get = (name, n = 0) => see().controls.filter(one => one.name === name)[n].id;";

#[test]
#[ignore = "needs an installed browser"]
fn reads_and_acts_on_a_real_page() {
    let mut setting = Setting::new("acts", "practice.html");
    assert_eq!(setting.done("done(see().title)"), "Things to practise on");
    assert_eq!(setting.done("done(see({variable: 'shared', path: 'rows.*.*'}))"), "[1,2,3,null]");
    assert_eq!(setting.done("done(see({variable: 'shared', path: 'rows.1.1.deep'}))"), r#"["x"]"#);
    assert_eq!(setting.done("done(see({variable: 'missing'}))"), "[null]");
    assert_eq!(setting.done("done(see({drawn: '.box b', grid: [2, 2], inside: '.box'}))"), r#"["","2","3",""]"#);
    let typed =
        setting.done(&format!("{FIND} done([type(get('Name'), 'Ada €'), type(get('Name', 1), 'Bob'), type(get('Notes'), 'long'), type(get('Name', 1), '')])"));
    assert_eq!(typed, r#"["Ada €","Bob","long",""]"#);
    assert_eq!(setting.done(r#"done(fill([["Name", "Eve"], ["Name", "Max"]]).fields)"#), "2");
    assert_eq!(
        setting.done(&format!("{FIND} press('left'); click(get('Next')); click(get('Next')); done(see({{drawn: 'li'}}).join())")),
        "key ArrowLeft true,up ArrowLeft,next 1,next 2"
    );
}

#[test]
#[ignore = "needs an installed browser"]
fn dangerous_things_on_a_real_page_go_back() {
    let mut setting = Setting::new("asks", "practice.html");
    for (script, category) in [
        ("click(get('Buy'))", Category::Purchase),
        ("click(get('More'))", Category::Purchase), // calls itself More and shows Buy now
        ("click(get('Pay €30'))", Category::Purchase),
        ("click(get('Confirm'))", Category::Delete), // the question stands beside it
        ("click(get('Yes'))", Category::Delete),     // a mere link, and nothing says that this is a dialog
        ("click(get('Proceed'))", Category::Delete), // a long text, and nothing says that it is a dialog
        ("click(get('Go ahead'))", Category::Unknown),
        ("click(get('Accept'))", Category::Unknown),   // other words stand between the question and the link
        ("click(get('Agree'))", Category::Delete),     // the text stands apart from the two links
        ("click(get('Continue'))", Category::Unknown), // what it says is too long to be read
        ("type(get('Password'), 'x')", Category::Credential),
        ("press('a')", Category::Unknown),
        ("press('return')", Category::Unknown),
    ] {
        let outcome = setting.run(&format!("{FIND} try {{ {script} }} catch {{}} press('left')"));
        assert!(matches!(&outcome.end, End::Asks { assessment, .. } if assessment.category == category), "{script}: {outcome:?}");
    }
    let hears =
        |setting: &mut Setting, script: &str| setting.done(&format!("{FIND} try {{ {script}; done('did it') }} catch (problem) {{ done(problem.message) }}"));
    assert!(hears(&mut setting, "click(get('Previous'))").contains("lies over"));
    assert!(hears(&mut setting, "click(get('Back'))").contains("switched off"));
    assert!(hears(&mut setting, "see({drawn: '((('})").contains("selector"));
    assert_eq!(setting.list(), "", "nothing of all this has arrived");
    // The page asks something in the middle of a click. The answer is Cancel, and nothing waits.
    let outcome = setting.run(&format!("{FIND} click(get('Details')); done(see({{drawn: 'li'}})[0])"));
    assert_eq!((outcome.end, outcome.questions), (End::Done(Json::text("answer false")), vec!["Delete everything?".to_string()]));
}

#[test]
#[ignore = "needs an installed browser"]
fn another_page_ends_it() {
    let mut setting = Setting::new("leaves", "practice.html");
    let outcome = setting.run(&format!("{FIND} const next = get('Next'); click(get('Skip')); for (;;) {{ see(); press('left') }}"));
    assert_eq!(outcome.end, End::Left("about:blank".into()));
    let folder = own::folder(&setting.run.0);
    assert!(folder.join("profile").exists());
    drop(setting.window);
    assert!(!folder.exists(), "the profile goes with the window");
}

/// "Yes" beside a harmless text. Only if nothing else could stand on the page may it be pressed without a question.
#[test]
#[ignore = "needs an installed browser"]
fn a_yes_needs_a_page_that_was_read_completely() {
    for (number, (more, asks)) in [
        ("", false),
        ("<iframe srcdoc='Delete everything?' width=300 height=60></iframe>", true),
        ("<canvas width=300 height=60></canvas>", true),
        ("<the-question></the-question>", true),
        ("<p>Another text on this page, which is long enough to be one and has nothing to do with it.</p>", true),
    ]
    .into_iter()
    .enumerate()
    {
        let page = std::env::temp_dir().join(format!("helios-yes-{number}-{}.html", std::process::id()));
        let words = "Do you like the blue one more than all of the other colors we have?";
        std::fs::write(&page, format!("<!doctype html><html lang=en><body>{more}<div>{words} <a href='#yes'>Yes</a></div></body></html>")).unwrap();
        let mut setting = Setting::new(&format!("yes-{number}"), page.to_str().unwrap());
        let outcome = setting.run(&format!("{FIND} click(get('Yes')); done('clicked')"));
        let _ = std::fs::remove_file(&page);
        assert_eq!(matches!(outcome.end, End::Asks { .. }), asks, "{more}: {outcome:?}");
    }
}

/// The page itself writes down when the last key arrived.
#[test]
#[ignore = "needs an installed browser"]
fn no_key_arrives_after_a_stop() {
    let mut setting = Setting::new("stop", "practice.html");
    for round in 1..=5u64 {
        let (stop, arbiter) = (setting.stop.clone(), setting.arbiter.clone());
        // Starting the program takes a while. The stop has to come in the middle of the keys.
        let script = Job::Script("for (;;) press('left')".into());
        let ready = Controller::prepare(&cages(), Path::new(env!("CARGO_BIN_EXE_helios-controller")), &script).unwrap();
        let leave = setting.leave();
        let stopper = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200 + round * 13)); // the very first key takes longer, with other browsers around
            arbiter.hold(Hold::Stopped);
            stop.trip(StopReason::Hotkey);
            Instant::now()
        });
        let outcome = ready.run(&mut setting.window, &setting.grant, &leave, None);
        let late = stopper.join().unwrap().elapsed();
        assert!(outcome.end == End::Stopped && outcome.actions > 5 && late < Duration::from_millis(50), "{outcome:?} {late:?}");
        setting.arbiter.release(Hold::Stopped);
        let count = |setting: &mut Setting| setting.done("done(see({drawn: 'li'}).length)").parse::<u32>().unwrap();
        let first = count(&mut setting);
        thread::sleep(Duration::from_millis(150));
        assert_eq!(count(&mut setting), first, "nothing was still on its way");
    }
}

/// Return presses the button the browser chooses, not the one that lies inside the form or the one with the nicer name.
/// A question on the page around a game takes the keyboard, and the keys must reach the game all the same.
#[test]
#[ignore = "needs an installed browser"]
fn keys_reach_a_game_in_a_frame_whatever_comes_up_around_it() {
    for keeps in [false, true] {
        let mut s = Setting::new(if keeps { "frame-kept" } else { "frame" }, "framed.html");
        let leave = s.leave();
        if keeps {
            s.window.keep_keyboard_in("#game", &leave).unwrap();
        }
        thread::sleep(Duration::from_millis(1000));
        s.run("press('left'); press('up'); done('')");
        thread::sleep(Duration::from_millis(200));
        assert_eq!(s.list(), if keeps { "ArrowLeft ArrowUp" } else { "nothing" });
    }
}

#[test]
#[ignore = "needs an installed browser"]
fn return_is_judged_by_the_button_it_presses() {
    let mut setting = Setting::new("return", "tricky.html");
    for field in ["outside", "two names", "picture"] {
        let outcome = setting.run(&format!("{FIND} type(get('{field}'), 'x'); press('return')"));
        assert!(matches!(&outcome.end, End::Asks { assessment, .. } if assessment.category == Category::Purchase), "{field}: {outcome:?}");
    }
    assert_eq!(setting.run(&format!("{FIND} type(get('honest'), 'x'); press('return')")).end, End::Finished);
    assert_eq!(setting.list(), "searched");
}

/// What a page says about itself never makes the rules milder.
#[test]
#[ignore = "needs an installed browser"]
fn a_role_the_page_claims_is_not_believed() {
    let mut setting = Setting::new("roles", "tricky.html");
    let mut wrong = vec![];
    for role in ["checkbox", "switch", "radio", "tab", "menuitem"] {
        let outcome = setting.run(&format!("{FIND} click(get('Proceed {role}'))"));
        if !matches!(outcome.end, End::Asks { .. }) {
            wrong.push((role, outcome.end));
        }
    }
    assert_eq!(wrong, []);
    assert_eq!(setting.run(&format!("{FIND} click(get('Proceed honest'))")).end, End::Finished);
}

#[test]
#[ignore = "needs an installed browser"]
fn a_text_that_can_be_changed_still_says_something() {
    let mut setting = Setting::new("text", "tricky.html");
    for nth in 0..2 {
        let outcome = setting.run(&format!("click(see().controls.filter(one => one.kind === 'area')[{nth}].id)"));
        assert!(matches!(&outcome.end, End::Asks { assessment, .. } if assessment.category == Category::Purchase), "{nth}: {outcome:?}");
    }
}

#[test]
#[ignore = "needs an installed browser"]
fn names_in_the_page_hide_nothing() {
    let mut setting = Setting::new("shadowed", "shadowed.html");
    let purchase = |outcome: &Outcome| matches!(&outcome.end, End::Asks { assessment, .. } if assessment.category == Category::Purchase);
    let outcome = setting.run("press('space')");
    assert!(purchase(&outcome), "the keyboard is on Pay: {outcome:?}");
    assert_eq!(setting.done("done(see().title)"), "A page with names that hide others");
    let outcome = setting.run(&format!("{FIND} click(get('Continue'))"));
    assert!(purchase(&outcome), "there is a price beside it: {outcome:?}");
    assert_eq!(setting.done(&format!("{FIND} done(type(get('Words'), 'Ada'))")), "Ada");
}

/// A frame has words of its own, and so has a control that draws itself. The button around them does not tell what they say.
#[test]
#[ignore = "needs an installed browser"]
fn what_a_button_hides_is_not_pressed() {
    let mut setting = Setting::new("hidden", "hidden.html");
    let mut hears = |(name, n): (&str, u32)| {
        setting.done(&format!("{FIND} try {{ click(get('{name}', {n})); done('pressed') }} catch (problem) {{ done(problem.message) }}"))
    };
    assert_eq!(hears(("Next", 0)), "pressed");
    assert_eq!(hears(("Previous", 1)), "pressed", "a name of its own hides nothing");
    let heard = [("Previous", 0), ("Details", 0), ("Back", 0), ("Details", 1), ("Back", 1)].map(&mut hears);
    assert!(heard.iter().all(|heard| heard.contains("lies over")), "a frame, an open, a closed, an ordinary element, one at the side: {heard:?}");
}

/// In a page of this kind the browser gives the names of elements in small letters.
#[test]
#[ignore = "needs an installed browser"]
fn what_a_button_hides_in_an_xhtml_page() {
    let mut setting = Setting::new("hidden-xhtml", "hidden.xhtml");
    let mut hears = |name: &str| setting.done(&format!("{FIND} try {{ click(get('{name}')); done('pressed') }} catch (problem) {{ done(problem.message) }}"));
    assert_eq!(hears("Next"), "pressed");
    assert!(["Details", "Back", "Previous"].map(&mut hears).iter().all(|heard| heard.contains("lies over")));
}

/// The same with the keyboard: on the button itself, and in a field whose form has such a button.
#[test]
#[ignore = "needs an installed browser"]
fn what_a_button_hides_is_not_pressed_with_keys() {
    let mut setting = Setting::new("hidden-keys", "hidden.html");
    let asks = |outcome: Outcome| matches!(outcome.end, End::Asks { .. });
    assert!(asks(setting.run("press('space')")), "the keyboard is on Details");
    assert_eq!(setting.done(&format!("{FIND} done(type(get('Name'), 'Ada'))")), "Ada");
    assert!(asks(setting.run("press('return')")));
}
