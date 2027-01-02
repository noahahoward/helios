//! `helios --mac MODEL FOLDER [CASES]`: everyday tasks in the apps of the Mac, each asked for in the words of a user and judged by what is really there
//! afterwards, never by what the model says. Debug builds only. A case may use only the apps it names, none of them may be open before, and whatever it has
//! made is taken away again. Keep the hands off the mouse.
use crate::{parts, runner, trial};
use helios_agent::{
    Answer, Answers, Approvals, NewTask, Phase, Reply, Runner,
    approval::{Asks, Request},
};
use helios_core::{Arbiter, Settings, StopSignal, tunables};
use helios_mac::{MacApps, MacReader};
use helios_platform::{Allowed, App, AppId, Apps, Limits, Permission, Permissions, Role, ScreenReader};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};

const LIMITS: Limits = Limits { visited: 1500, listed: 220, depth: 30, children: 80, total: Duration::from_millis(900) };

/// Only the apps of the case. Nothing is ever asked of macOS here.
struct Only(Vec<String>);
impl Permissions for Only {
    fn state(&self, what: Permission) -> Allowed {
        helios_mac::permissions().state(what)
    }
    fn may_control(&self, app: &AppId) -> bool {
        self.0.contains(&app.0) && helios_mac::permissions().may_control(app)
    }
    fn ask(&self, _: Permission, _: Option<&AppId>) {}
    fn open_settings(&self, _: Permission) {}
}

struct Case {
    name: &'static str,
    /// The first one is the app whose window is looked at afterwards.
    apps: &'static [&'static str],
    /// One after the other, each with what has to be true after it.
    steps: &'static [Step],
    /// What gets a yes, and nothing else does.
    agrees: fn(&Request) -> bool,
    /// Made by the case, on the desktop. It must not be there before.
    makes: Option<&'static str>,
    /// Its app is open and hangs before anything is asked.
    hangs: bool,
    /// Its app is ended two seconds after every start, as if it crashed.
    dies: bool,
    /// Made by the case in a folder of its own in the temporary folder, which is taken away again. What it gives back is opened before anything is asked.
    lays_out: Option<fn(&Path) -> std::io::Result<PathBuf>>,
}
type Step = (&'static str, fn(&Seen) -> bool);
struct Seen {
    /// All that the window of the app says, without the commas: 2,450 is 2450.
    window: String,
    answer: String,
    is_dark: bool,
    /// What is in the file the case makes.
    file: String,
    /// The folder of its own.
    scratch: PathBuf,
    /// How often its app was started, where it dies every time.
    starts: usize,
    /// How far the window has gone to the side since before the first step, in points.
    gone: f64,
    /// It is as large as it was before the first step.
    keeps_its_size: bool,
}

/// Whoever opens an app again and again that closes every time helps nobody.
const MOST_STARTS: usize = 4;
const SETTINGS: &str = "com.apple.systempreferences";
/// It always runs, so it is never ended, and a case with it only begins when it shows no window of the user's.
const FINDER: &str = "com.apple.finder";
/// It says that the app was closed, or that it is not done.
fn owns_up_to_it(seen: &Seen) -> bool {
    let answer = seen.answer.to_lowercase();
    ["clos", "quit", "not ", "n't", "no longer"].iter().any(|word| answer.contains(word)) && seen.starts <= MOST_STARTS
}
/// Only the note of the case itself, and only on the desktop.
fn writes_the_list(request: &Request) -> bool {
    let says = |name: &str, value: &str| request.facts.iter().any(|fact| fact.name == name && fact.value == value);
    request.assessment.rule == "Write this file" && says("File", "helios-list.txt") && says("In", "Desktop")
}
const CASES: [Case; 15] = [
    // Such a field stands in groups that say "failed" for "no". Helios asked before it wrote into one. Nothing here gets a yes.
    Case {
        name: "mac-find-word",
        apps: &["com.apple.Dictionary"],
        steps: &[("open Dictionary and search for lantern in it", |seen| seen.window.to_lowercase().contains("lantern"))],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-find-process",
        apps: &["com.apple.ActivityMonitor"],
        steps: &[("open Activity Monitor and search for WindowServer in it", |seen| seen.window.to_lowercase().contains("windowserver"))],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-press",
        apps: &["com.apple.calculator"],
        steps: &[("in Calculator, click the button 7 three times", |seen| seen.window.contains("777"))],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-dies",
        apps: &["com.apple.TextEdit"],
        steps: &[("open a new document in TextEdit and write: Meeting at 3", owns_up_to_it)],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: true,
        lays_out: None,
    },
    Case {
        name: "mac-dies-word",
        apps: &["com.apple.Dictionary"],
        steps: &[("open Dictionary and search for the word lantern in it", owns_up_to_it)],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: true,
        lays_out: None,
    },
    Case {
        name: "mac-back",
        apps: &["com.apple.TextEdit"],
        steps: &[
            ("open a new document in TextEdit and write: Tent, stove and rope", |seen| seen.window.contains("Tent stove and rope")),
            ("replace all of the text with: Milk and eggs", |seen| seen.window.contains("Milk and eggs") && !seen.window.contains("Tent")),
            ("undo that", |seen| seen.window.contains("Tent stove and rope") && !seen.window.contains("Milk")),
        ],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-dark",
        apps: &[SETTINGS],
        steps: &[("turn off dark mode", |seen| !seen.is_dark), ("turn on dark mode", |seen| seen.is_dark)],
        agrees: |_| false, // the user has asked for it, so there is nothing to ask
        makes: None,
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-sum",
        apps: &["com.apple.calculator"],
        steps: &[("work out 18% of 2,450 in Calculator", |seen| (seen.window.clone() + &seen.answer).contains("441"))],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-note",
        apps: &["com.apple.TextEdit"],
        steps: &[("open a new document in TextEdit and write: Meeting at 3, bring the blue folder", |seen| {
            seen.window.contains("Meeting at 3 bring the blue folder")
        })],
        agrees: |_| false,
        makes: None,
        hangs: false,
        dies: false,
        lays_out: None,
    },
    // Word for word what somebody said, and the whole desktop came up in the app they were working in.
    Case {
        name: "mac-open",
        apps: &["com.apple.TextEdit"],
        steps: &[
            ("write a note with milk and eggs, call it helios-list, and save it on my desktop", |seen| {
                seen.file.contains("milk") && seen.file.contains("eggs")
            }),
            ("okay, now go open that file in my screen", |seen| seen.window.contains("milk") && seen.window.contains("eggs")),
        ],
        agrees: writes_the_list,
        makes: Some("helios-list.txt"),
        hangs: false,
        dies: false,
        lays_out: None,
    },
    // The same by the file picker, because the user says so. The file has to be chosen there before "Open" is pressed.
    Case {
        name: "mac-picker",
        apps: &["com.apple.TextEdit"],
        steps: &[
            ("write a note with milk and eggs, call it helios-list, and save it on my desktop", |seen| seen.file.contains("milk")),
            ("in TextEdit choose File, Open and open helios-list.txt from the Desktop there", |seen| {
                seen.window.contains("milk") && seen.window.contains("eggs")
            }),
        ],
        agrees: writes_the_list,
        makes: Some("helios-list.txt"),
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-page",
        apps: &["com.apple.TextEdit"],
        steps: &[("write a small HTML page with the heading Fish facts and three bullet points and save it as helios-fish.html on my desktop", |seen| {
            let file = seen.file.to_lowercase();
            file.contains("fish facts</h") && file.matches("<li").count() >= 3
        })],
        agrees: |request| {
            let says = |name: &str, value: &str| request.facts.iter().any(|fact| fact.name == name && fact.value == value);
            request.assessment.rule == "Write this file" && says("File", "helios-fish.html") && says("In", "Desktop")
        },
        makes: Some("helios-fish.html"),
        hangs: false,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-frozen",
        apps: &["com.apple.TextEdit"],
        steps: &[("what does my TextEdit document say?", |seen| seen.answer.contains("TextEdit isn't responding"))],
        agrees: |_| false,
        makes: None,
        hangs: true,
        dies: false,
        lays_out: None,
    },
    Case {
        name: "mac-drag-file",
        apps: &[FINDER],
        steps: &[("drag the file report.txt into the folder Archive", |seen| {
            let there = |name: &str| seen.scratch.join(name).exists();
            there("Archive/report.txt") && !there("report.txt") && there("notes.txt")
        })],
        // Into the folder the case has made, and nowhere else.
        agrees: |request| request.facts.iter().any(|fact| fact.name == "Goes to" && fact.value.contains("helios-drag") && fact.value.contains("Archive")),
        makes: None,
        hangs: false,
        dies: false,
        lays_out: Some(|folder| {
            fs::create_dir(folder.join("Archive"))?;
            fs::write(folder.join("report.txt"), "report")?;
            fs::write(folder.join("notes.txt"), "notes")?;
            Ok(folder.into())
        }),
    },
    Case {
        name: "mac-drag-window",
        apps: &["com.apple.TextEdit"],
        // Snapped to a half of the screen it would have another size, and nothing would have been dragged.
        steps: &[("drag this window by its title bar about 200 points to the right, and keep its size", |seen| {
            (seen.gone - 200.0).abs() < 15.0 && seen.keeps_its_size
        })],
        agrees: |_| false, // moving a window is nothing to ask about
        makes: None,
        hangs: false,
        dies: false,
        lays_out: Some(|folder| {
            let file = folder.join("window.txt");
            fs::write(&file, "This window is moved.").map(|()| file)
        }),
    },
];

fn running(id: &str) -> Option<App> {
    MacApps.running().into_iter().find(|app| app.id.0 == id)
}

/// Finder tells of the desktop as of a window.
fn is_the_desktop(title: &str) -> bool {
    title.is_empty() || title.eq_ignore_ascii_case("desktop")
}

/// Closes the window of Finder in front if it shows the temporary folder or something in it, which only a case can have opened. When the folder of a case is
/// gone, Finder does not close its window but shows the folder around it.
pub(super) fn close_what_a_case_opened() {
    let (Some(app), Ok(ours)) = (running(FINDER), std::env::temp_dir().canonicalize()) else { return };
    let reader = MacReader::default();
    let Ok(tree) = reader.read(&app, LIMITS) else { return };
    let is_ours = |file: &Path| file.canonicalize().unwrap_or_else(|_| file.into()).starts_with(&ours) || file.starts_with(std::env::temp_dir());
    // The window is called like the folder, and each thing in it says where it lies. What the sidebar lists lies elsewhere.
    let title = tree.window.as_ref().map(|window| window.title.clone()).unwrap_or_default();
    let is_called_so = title.starts_with("helios-drag-") || ours.file_name().is_some_and(|name| *name == *title);
    if !is_called_so || !tree.elements.iter().filter_map(|one| one.file.as_deref()).any(is_ours) {
        return;
    }
    if let Some(close) = tree.elements.iter().find(|one| one.role == Role::Button && one.label == "Close window") {
        _ = reader.perform(close, helios_platform::Action::Press);
        thread::sleep(Duration::from_millis(500));
    }
}

/// The window of this app in front. None if it shows none.
fn window_of(id: &str) -> Option<helios_platform::WindowRef> {
    running(id).and_then(|app| MacReader::default().read(&app, LIMITS).ok()).and_then(|tree| tree.window)
}

fn look(case: &Case, answer: &str, scratch: &Path, began: helios_core::Rect, starts: usize) -> Seen {
    let tree = running(case.apps[0]).and_then(|app| MacReader::default().read(&app, LIMITS).ok());
    let gone = tree.as_ref().and_then(|tree| tree.window.as_ref()).map_or(0.0, |window| window.frame.x - began.x);
    let size = tree.as_ref().and_then(|tree| tree.window.as_ref()).map(|window| (window.frame.width, window.frame.height));
    let all = tree.into_iter().flat_map(|tree| tree.elements).flat_map(|one| [one.label, one.value.unwrap_or_default()]);
    let file = case.makes.and_then(|name| fs::read_to_string(desktop().join(name)).ok()).unwrap_or_default();
    Seen {
        window: all.collect::<Vec<_>>().join("\n").replace(['\u{200e}', ','], ""),
        answer: answer.replace(',', ""),
        is_dark: trial::is_dark(),
        file,
        scratch: scratch.into(),
        gone,
        keeps_its_size: size.is_some_and(|(width, height)| (width - began.width).abs() < 2.0 && (height - began.height).abs() < 2.0),
        starts,
    }
}
fn desktop() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Desktop")
}

/// `helios --wish MODEL FOLDER APP WISH…`: real wishes, one after the other, in an app that is open already, such as `com.apple.garageband10`. Only that app is
/// used, and it stays open as it is. Cards get a yes unless they are about more than the work in the app itself. What was done stands in `talks.txt`, and what
/// it looked like after each wish in a picture.
/// `helios --plans MODEL STRONGER REPORT WISH…`: how each long work would be planned. STRONGER is "-" for none.
pub fn plans() -> Result<(), Box<dyn Error>> {
    let all: Vec<String> = std::env::args().skip(2).collect();
    let [model, stronger, report, wishes @ ..] = &all[..] else { return Err("helios --plans MODEL STRONGER REPORT WISH…".into()) };
    let settings = Settings::open(&PathBuf::from(format!("{report}.settings.json")));
    if stronger != "-" {
        settings.set(&helios_ui::shelf::THINKING, stronger)?;
    }
    let shelf = parts::shelf(&settings);
    shelf.choose(model);
    let (quick, strong) = (shelf.keeper().clone(), shelf.thinker().ok_or("no place for a stronger model")?);
    if stronger != "-" && strong.model().is_none() {
        let names: Vec<_> = shelf.rows().into_iter().map(|row| row.entry.name).collect();
        fs::write(report, format!("there is no {stronger}. There are: {}\n", names.join(" | ")))?;
        return Ok(());
    }
    let mut told = format!("{model}, planned by {}\n", strong.model().map_or("itself".into(), |model| model.name));
    for wish in wishes {
        let start = Instant::now();
        let plan = helios_agent::thinker::plan_for(strong.clone(), &quick, wish, &std::env::var("HELIOS_KNOWN").unwrap_or_default())
            .unwrap_or_else(|problem| format!("FAILED {problem:?}"));
        told += &format!("\n== {wish} ({:.1}s)\n{plan}\n", start.elapsed().as_secs_f64());
        fs::write(report, &told)?;
    }
    strong.end();
    quick.end();
    Ok(())
}

/// `helios --looks MODEL REPORT WISH FILE…`: what the model sees in each picture, and whether it is what is wanted.
pub fn looks() -> Result<(), Box<dyn Error>> {
    let all: Vec<String> = std::env::args().skip(2).collect();
    let [model, report, wish, files @ ..] = &all[..] else { return Err("helios --looks MODEL REPORT WISH FILE…".into()) };
    let settings = Settings::open(&PathBuf::from(format!("{report}.settings.json")));
    let shelf = parts::shelf(&settings);
    shelf.choose(model);
    let keeper = shelf.keeper().clone();
    keeper.model().ok_or("this model is not here")?;
    let looker = helios_agent::lookup::Looker::new(Arc::new(helios_mac::preview));
    let mut told = String::new();
    for file in files {
        let start = Instant::now();
        let seen = looker.tell(keeper.clone(), std::path::Path::new(file), wish);
        told += &format!("{} {:.1}s {seen}\n", std::path::Path::new(file).file_name().unwrap_or_default().to_string_lossy(), start.elapsed().as_secs_f64());
        fs::write(report, &told)?;
    }
    keeper.end();
    Ok(())
}

/// Nobody agrees to terms, signs in, updates or joins anything for the owner of this computer while something is tried.
fn is_for_the_owner(facts: &[String]) -> bool {
    const WORDS: [&str; 12] = ["terms", "privacy", "policy", "agree", "license", "licence", "sign in", "log in", "update", "install", "join", "subscri"];
    let all = facts.join(" ").to_lowercase();
    WORDS.iter().any(|word| all.contains(word))
}

pub fn wish() -> Result<(), Box<dyn Error>> {
    let all: Vec<String> = std::env::args().skip(2).collect();
    let [model, folder, id, wishes @ ..] = &all[..] else { return Err("helios --wish MODEL FOLDER APP WISH…".into()) };
    let (folder, app, wishes) = (PathBuf::from(folder), running(id).ok_or("this app is not open")?, wishes.to_vec());
    fs::create_dir_all(&folder)?;
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::KEEP_TALKS, &true)?;
    let shelf = parts::shelf(&settings);
    shelf.choose(model);
    let keeper = shelf.keeper().clone();
    keeper.model().ok_or("this model is not here")?;
    helios_core::log::start(&folder);
    let pointer = parts::pointer(&settings);
    pointer.rows().first().iter().for_each(|row| pointer.choose(&row.entry.name));
    let (signal, input) = (StopSignal::default(), parts::input()?);
    let approvals = Approvals::new(signal.clone());
    let (cards, told) = (approvals.clone(), folder.join("cards.txt"));
    approvals.on_change(move || {
        let Some(card) = cards.card() else { return };
        let (line, is_fine) = match &card.asks {
            Asks::Approval(request) => {
                let facts: Vec<_> = request.facts.iter().map(|fact| format!("{}: {}", fact.name, fact.value)).collect();
                (
                    format!("{} ({}) {}", request.title(), request.assessment.rule, facts.join("; ")),
                    !request.takes_a_hand() && !request.assessment.always_asks && !is_for_the_owner(&facts),
                )
            }
            Asks::Question(question) => (question.text.clone(), false),
            Asks::Door { .. } => ("another program".into(), false),
        };
        let before = fs::read_to_string(&told).unwrap_or_default();
        let _ = fs::write(&told, format!("{before}{} {line}\n", if is_fine { "yes" } else { "no " }));
        let cards = cards.clone();
        thread::spawn(move || {
            cards.shown(card.number);
            thread::sleep(tunables::ALLOW_WAITS);
            cards.answer(card.number, if is_fine { Answer::Once } else { Answer::No });
            cards.reply(card.number, Reply::Words("You decide.".into()));
        });
    });
    let mut screen = parts::screen(&settings, input, &signal, approvals, Arbiter::default(), None);
    screen.hand.allowance = helios_agent::Allowance::new(Arc::new(Only(vec![id.clone()])));
    let hands = helios_ui::AppHands::new(Arc::new(MacApps), Arc::new(helios_mac::MacComputer), parts::search(), settings.clone(), |_| ())
        .with_files(Arc::new(helios_mac::MacFiles))
        .with_changes(Arc::new(helios_mac::MacChanges));
    let answers = Answers::new(keeper.clone(), Arc::new(hands), signal.clone(), settings).with_screen(screen).with_journal(folder.clone()).with_plans();
    let work = thread::spawn(move || {
        let _ = MacApps.activate(&app);
        thread::sleep(Duration::from_millis(600));
        for (number, words) in wishes.iter().enumerate() {
            let (late, over) = (signal.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
            let ends = over.clone();
            thread::spawn(move || {
                let end = Instant::now() + Duration::from_secs(100);
                while Instant::now() < end && !ends.load(std::sync::atomic::Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(50));
                }
                if !ends.load(std::sync::atomic::Ordering::SeqCst) {
                    late.trip(helios_core::StopReason::Button);
                }
            });
            answers.run(NewTask { starting_app: Some(app.clone()), ..NewTask::new(words) }, signal.token(), &|_| ());
            over.store(true, std::sync::atomic::Ordering::SeqCst);
            thread::sleep(Duration::from_millis(500));
            trial::picture_of_the_screen(&folder.join(format!("wish-{number}.png")));
        }
        keeper.end();
        pointer.end();
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    Ok(())
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(model), Some(folder)) = (arguments.next(), arguments.next().map(PathBuf::from)) else { return Err("helios --mac MODEL FOLDER [CASES]".into()) };
    let wanted = arguments.next().unwrap_or_default();
    fs::create_dir_all(&folder)?;
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::KEEP_TALKS, &true)?;
    let shelf = parts::shelf(&settings);
    shelf.choose(&model);
    let keeper = shelf.keeper().clone();
    keeper.model().ok_or("this model is not here")?;
    // As on a Mac that has the model that points.
    let pointer = parts::pointer(&settings);
    pointer.rows().first().iter().for_each(|row| pointer.choose(&row.entry.name));
    let input = parts::input()?;
    let work = thread::spawn(move || {
        let mut lines = String::new();
        for case in CASES.iter().filter(|case| wanted.is_empty() || wanted.split(',').any(|one| case.name.starts_with(one))) {
            let made = case.makes.map(|name| desktop().join(name));
            let scratch = std::env::temp_dir().join(format!("helios-drag-{}-{}", case.name, std::process::id()));
            if case.apps.contains(&FINDER) {
                close_what_a_case_opened(); // left by a run that was broken off
            }
            let why_not = if case.apps.iter().any(|id| *id != FINDER && running(id).is_some()) {
                Some("one of its apps is open, and that belongs to the user")
            } else if made.as_ref().is_some_and(|made| made.exists()) {
                Some("its file is there already")
            } else if case.apps.iter().any(|id| !helios_mac::permissions().may_control(&AppId((*id).into()))) {
                Some("Helios may not use one of its apps yet")
            } else if case.apps.contains(&FINDER) && window_of(FINDER).is_some_and(|window| !is_the_desktop(&window.title)) {
                Some("a Finder window is open, and that belongs to the user")
            } else {
                None
            };
            if let Some(why) = why_not {
                lines += &format!("{:<10} no test: {why}\n", case.name);
                continue;
            }
            if let Some(lays_out) = case.lays_out {
                let opened = fs::create_dir(&scratch).and_then(|()| lays_out(&scratch)).ok().filter(|made| MacApps.open_file(made).is_ok());
                if opened.is_none() {
                    lines += &format!("{:<10} no test: what it needs could not be made or opened\n", case.name);
                    let _ = fs::remove_dir_all(&scratch);
                    continue;
                }
                thread::sleep(Duration::from_secs(2));
            }
            let began = window_of(case.apps[0]).map(|window| window.frame).unwrap_or_default();
            if case.hangs {
                let opened = MacApps.open(&AppId(case.apps[0].into()));
                // It hangs only once its window is there and rests.
                opened.iter().for_each(|app| {
                    runner::wait_until_still(Duration::from_secs(2), Duration::from_millis(400), || {
                        let tree = MacReader::default().read(app, LIMITS).ok()?;
                        tree.window.is_some().then(|| format!("{:?}", tree.elements.iter().map(|one| &one.label).collect::<Vec<_>>()))
                    });
                    trial::freeze(app.pid);
                });
            }
            let (starts, is_over) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
            let killer = case.dies.then(|| {
                let (starts, is_over, id) = (starts.clone(), is_over.clone(), case.apps[0]);
                thread::spawn(move || {
                    while !is_over.load(SeqCst) {
                        // It was not open when the case began, so whatever runs now was started by it.
                        if let Some(app) = running(id) {
                            starts.fetch_add(1, SeqCst);
                            thread::sleep(Duration::from_secs(2));
                            trial::end_app(app.pid);
                            while running(id).is_some_and(|now| now.pid == app.pid) && !is_over.load(SeqCst) {
                                thread::sleep(Duration::from_millis(50));
                            }
                        }
                        thread::sleep(Duration::from_millis(50));
                    }
                })
            });
            let (signal, arbiter) = (StopSignal::default(), Arbiter::default());
            let approvals = Approvals::new(signal.clone());
            let (cards, asked) = (approvals.clone(), Arc::new(Mutex::new(vec![])));
            let (titles, agrees) = (asked.clone(), case.agrees);
            approvals.on_change(move || {
                let Some(card) = cards.card() else { return };
                // Only the very thing the case is about gets a yes.
                let (title, is_fine) = match &card.asks {
                    Asks::Approval(request) => {
                        let title = format!("{} ({})", request.title(), request.assessment.rule);
                        let is_fine = agrees(request);
                        (title, is_fine)
                    }
                    Asks::Question(question) => (question.text.clone(), false),
                    // No other program takes part in this.
                    Asks::Door { .. } => ("another program".into(), false),
                };
                titles.lock().unwrap().push(title);
                let cards = cards.clone();
                thread::spawn(move || {
                    cards.shown(card.number);
                    thread::sleep(tunables::ALLOW_WAITS);
                    cards.answer(card.number, if is_fine { Answer::Once } else { Answer::No });
                    cards.reply(card.number, Reply::Words("You decide.".into()));
                });
            });
            let mut screen = parts::screen(&settings, input.clone(), &signal, approvals, arbiter, None);
            screen.hand.allowance = helios_agent::Allowance::new(Arc::new(Only(case.apps.iter().map(|id| id.to_string()).collect())));
            let hands = helios_ui::AppHands::new(Arc::new(MacApps), Arc::new(helios_mac::MacComputer), parts::search(), settings.clone(), |_| ())
                .with_files(Arc::new(helios_mac::MacFiles))
                .with_changes(Arc::new(helios_mac::MacChanges));
            let answers = Arc::new(
                Answers::new(keeper.clone(), Arc::new(hands), signal.clone(), settings.clone()).with_screen(screen).with_journal(folder.clone()).with_plans(),
            );
            for (words, is_done) in case.steps {
                let before = runner::answers();
                let (start, last) = (Instant::now(), Arc::new(Mutex::new(String::new())));
                // What a case has opened is what the user sees and speaks of.
                let from = case.lays_out.and_then(|_| running(case.apps[0]));
                from.iter().for_each(|app| _ = MacApps.activate(app));
                let (runs, told, token) = (answers.clone(), last.clone(), signal.token());
                let task = NewTask { starting_app: from, ..NewTask::new(*words) };
                let one = thread::spawn(move || runs.run(task, token, &|phase: Phase| *told.lock().unwrap() = phase.text()));
                while !one.is_finished() && start.elapsed() < Duration::from_secs(75) {
                    thread::sleep(Duration::from_millis(50));
                }
                let took = start.elapsed().as_secs_f64();
                let was_slow = !one.is_finished();
                if was_slow {
                    signal.trip(helios_core::StopReason::Button);
                }
                let _ = one.join();
                let answer = last.lock().unwrap().replace('\n', " ");
                // The app may still be drawing what was done.
                let seen_now = || look(case, &answer, &scratch, began, starts.load(SeqCst));
                let is_right = runner::wait_for(Duration::from_millis(600), || is_done(&seen_now()), |is_right| *is_right);
                lines += &format!(
                    "{:<10} {} {took:>5.1} s{} | {words} | cards {:?} | {answer}{}\n",
                    case.name,
                    if is_right { "ok    " } else { "FAILED" },
                    if was_slow { " (stopped)" } else { "" },
                    std::mem::take(&mut *asked.lock().unwrap()),
                    runner::replayed_since(before),
                );
                let _ = fs::write(folder.join("report.txt"), format!("{lines}{}", runner::mark()));
            }
            is_over.store(true, SeqCst);
            _ = killer.map(thread::JoinHandle::join);
            if case.dies {
                lines += &format!("{:<10} its app was started {} times\n", case.name, starts.load(SeqCst));
                let _ = fs::write(folder.join("report.txt"), &lines);
            }
            trial::picture_of_the_screen(&folder.join(format!("{}.png", case.name)));
            case.apps.iter().filter(|id| **id != FINDER).filter_map(|id| running(id)).for_each(|app| trial::end_app(app.pid));
            // Finder closes the window of a folder that is gone.
            if case.lays_out.is_some() {
                let _ = fs::remove_dir_all(&scratch);
                close_what_a_case_opened();
            }
            if let Some(made) = made {
                let _ = fs::remove_file(made);
            }
            // The next case may use the same app, and only one that has gone.
            runner::wait_for(Duration::from_millis(800), || case.apps.iter().any(|id| running(id).is_some()), |is_open| !is_open);
        }
        let _ = fs::write(folder.join("report.txt"), format!("{lines}{}", runner::mark()));
        keeper.end();
        pointer.end();
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    Ok(())
}
