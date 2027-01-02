//! `helios --tour <folder>`: Helios shows itself on the real screen without anybody pressing anything, writes what happened and
//! a picture of every window into the folder, and quits. Its settings are in that folder too, so the user's stay as they are.
//! Only in debug builds.
use helios_agent::{NewTask, Phase, Runner};
use helios_core::{Point, Rect, Settings, StopToken, log};
use helios_mac::{MacApps, MacDesk, MacOverlay, MacSession, MacShortcuts};
use helios_platform::{App as OtherApp, AppId, Apps, Cursor, Desk};
use helios_ui::{App, System};
use slint::Timer;
use std::{
    cell::RefCell,
    collections::VecDeque,
    error::Error,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

pub fn asked_for() -> Option<PathBuf> {
    let mut arguments = std::env::args_os().skip(1);
    (arguments.next()? == "--tour").then(|| arguments.next().map(PathBuf::from))?
}

/// Goes through what a task can look like. Does nothing to the computer.
struct Actor;
impl Runner for Actor {
    fn shortcut(&self) {}
    fn forget(&self) {}
    fn go_on(&self) {}
    fn hears(&self, _: &str) {}
    fn read_ahead(&self, _: Option<&helios_platform::App>, _: &dyn Fn() -> bool) {}
    fn run(&self, _: NewTask, _: StopToken, report: &dyn Fn(Phase)) {
        for phase in [Phase::Starting("the model".into()), Phase::Reading("Finder".into()), Phase::Saying("Opening the folder".into())] {
            report(phase);
            sleep(Duration::from_millis(500));
        }
        sleep(Duration::from_millis(1500));
        report(Phase::Done("There are 3 files in it.".into()));
    }
    fn add(&self, addition: NewTask) -> Option<NewTask> {
        Some(addition)
    }
}

type Step = (u64, Box<dyn FnOnce(&Tour)>);

struct Tour {
    app: Rc<App>,
    desk: Rc<MacDesk>,
    folder: PathBuf,
    notes: RefCell<String>,
    before: Option<OtherApp>,
}

impl Tour {
    fn note(&self, what: &str, fine: bool) {
        let line = format!("{} {what}\n", if fine { "ok  " } else { "BAD " });
        self.notes.borrow_mut().push_str(&line);
        print!("{line}");
    }
    fn picture(&self, name: &str) {
        for (window, picture) in self.app.pictures() {
            let (width, height) = (picture.width(), picture.height());
            let mut file = format!("P7\nWIDTH {width}\nHEIGHT {height}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
            file.extend(picture.as_bytes());
            let _ = fs::write(self.folder.join(format!("{name}-{window}.pam")), file);
        }
    }
    fn write(&self) {
        let _ = fs::write(self.folder.join("tour.txt"), self.notes.borrow().as_str());
    }
    fn front(&self) -> String {
        MacApps.front().map(|app| app.name).unwrap_or_default()
    }
}

pub fn run(folder: &Path) -> Result<(), Box<dyn Error>> {
    if std::env::args().nth(3).as_deref() == Some("bar") { with(folder, bar_steps) } else { with(folder, steps) }
}

/// The bar as somebody opens it: with the real shortcut, from another app, and then typing at once.
fn bar_steps(_: &Rc<Tour>) -> Vec<Step> {
    let (space, h, i, escape) = (49, 4, 34, 53);
    let press = helios_mac::press_like_the_user;
    let state = |t: &Tour, when: &str| t.note(&format!("{when}: the bar has the keyboard, in front is {}", t.front()), t.app.bar_has_keyboard());
    let mut steps: Vec<Step> = vec![(1500, Box::new(|t| t.app.close_windows())), (100, Box::new(|t| t.before.iter().for_each(|app| t.desk.step_back(app))))];
    // Twice from another app, and then with the main window of Helios open behind it.
    for (round, wanted) in [("first", "hi"), ("second, with the words of before", "hihi"), ("with a window open", "hihihi")] {
        steps.extend([
            (900, Box::new(move |t: &Tour| t.note(&format!("== {round}, in front before: {}", t.front()), true)) as Box<dyn FnOnce(&Tour)>),
            (10, Box::new(move |_| press(space, true))),
            (250, Box::new(move |t| state(t, "250 ms"))),
            // Never into an app of the user.
            (
                10,
                Box::new(move |t| {
                    if t.app.bar_has_keyboard() {
                        press(h, false);
                        press(i, false)
                    }
                }),
            ),
            (300, Box::new(move |t| t.note(&format!("typed at once: {:?}", t.app.bar_words()), t.app.bar_words() == wanted))),
            (
                10,
                Box::new(|t| {
                    let (bar, area) = (t.app.bar_frame(), t.desk.work_area(t.desk.displays().containing(t.desk.mouse()).map_or(0, |display| display.id)));
                    let gap = area.map(|area| area.y + area.height - bar.y - bar.height);
                    t.note(&format!("it stands {gap:?} above the bottom: {bar:?}"), gap.is_some_and(|gap| (10.0..20.0).contains(&gap)));
                }),
            ),
            (
                10,
                Box::new(move |t| {
                    if t.app.bar_has_keyboard() {
                        press(escape, false)
                    }
                }),
            ),
            (500, Box::new(|t| t.note(&format!("in front afterwards: {}", t.front()), t.before.as_ref().is_some_and(|app| app.name == t.front())))),
            (
                10,
                Box::new(move |t| {
                    if wanted == "hihi" {
                        t.app.show_main(Some(1))
                    }
                }),
            ),
            (
                700,
                Box::new(move |t| {
                    if wanted == "hihi" {
                        t.before.iter().for_each(|app| t.desk.step_back(app))
                    }
                }),
            ),
        ]);
    }
    // Whether the Dock stays free can be tried only where it comes at once. Put the pointer to the bottom edge for that.
    steps.extend([
        (500, Box::new(move |_: &Tour| press(space, true)) as Box<dyn FnOnce(&Tour)>),
        (
            600,
            Box::new(|t| {
                let (bar, dock) = (t.app.bar_frame(), t.desk.dock());
                let is_free = dock.is_some_and(|dock| bar.y + bar.height <= dock.y);
                t.note(&format!("the bar ends at {}, the Dock is {dock:?}", bar.y + bar.height), is_free);
            }),
        ),
        (
            10,
            Box::new(move |t| {
                if t.app.bar_has_keyboard() {
                    press(escape, false)
                }
            }),
        ),
        (300, Box::new(|t| t.note(&format!("in front afterwards: {}", t.front()), true))),
    ]);
    steps
}

fn with(folder: &Path, steps: fn(&Rc<Tour>) -> Vec<Step>) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    let main = objc2::MainThreadMarker::new().ok_or("not the main thread")?;
    log::start(folder);
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::POINTER_GOES_ALONG, &false)?; // a look around moves nobody's pointer
    let before = MacApps.front();
    let desk = Rc::new(MacDesk::new(main));
    let system = System {
        pointer: Some(crate::parts::pointer(&settings)),
        camera: None, // the tour writes pictures of the windows to files, so it has none
        desk: desk.clone(),
        permissions: helios_mac::permissions(),
        apps: Arc::new(MacApps),
        overlay: Box::new(MacOverlay::new(main)),
        session: Box::new(MacSession::default()),
        shortcuts: Box::new(MacShortcuts::new(main)),
        files: Some((AppId("com.apple.finder".into()), "Finder".into())),
        reader: None,
        voice: None, // nobody has asked for the microphone here
        updater: None,
        leaver: None,
        marks: None,
    };
    let shelf = crate::parts::shelf(&settings);
    let app = App::new(system, settings, Some(shelf), None, |_| Some(Arc::new(Actor)))?;
    app.start(false);
    let tour = Rc::new(Tour { app, desk, folder: folder.into(), notes: RefCell::default(), before });
    let steps = steps(&tour);
    next(tour, steps.into());
    slint::run_event_loop_until_quit()?;
    Ok(())
}

fn steps(_: &Rc<Tour>) -> Vec<Step> {
    let start = Rc::new(RefCell::new(Instant::now()));
    vec![
        (1800, Box::new(|t| t.picture("1-welcome"))),
        (100, Box::new(|t| t.app.finish_welcome())),
        (700, Box::new(|t| t.picture("2-models"))),
        (100, Box::new(|t| t.app.show_main(Some(2)))),
        (500, Box::new(|t| t.picture("3-permissions"))),
        (100, Box::new(|t| t.app.show_settings())),
        (700, Box::new(|t| t.picture("4-settings"))),
        (100, Box::new(|t| t.app.close_windows())),
        (100, Box::new(|t| t.before.iter().for_each(|app| t.desk.step_back(app)))),
        (
            700,
            Box::new(move |t| {
                let name = t.before.as_ref().map(|app| app.name.clone()).unwrap_or_default();
                t.note(&format!("the app from before is in front again: {name}"), t.front() == name);
                *start.borrow_mut() = Instant::now();
                t.app.toggle_bar();
                t.note(&format!("the bar is made in {:?}", start.borrow().elapsed()), start.borrow().elapsed() < Duration::from_millis(80));
            }),
        ),
        (400, Box::new(|t| t.note("the bar has the keyboard", t.app.bar_has_keyboard()))),
        (50, Box::new(|t| t.app.type_into_bar("How many files are in it?"))),
        (200, Box::new(|t| t.picture("5-bar"))),
        (50, Box::new(|t| t.app.submit(false))),
        (
            300,
            Box::new(|t| {
                let name = t.before.as_ref().map(|app| app.name.clone()).unwrap_or_default();
                t.note("the keyboard went back", t.front() == name);
                t.note("the stop key is armed while it works", t.app.holds_stop_key());
                t.app.guide(|guide, mouse, now| guide.show(Cursor::Thinking, mouse, now));
            }),
        ),
        (
            300,
            Box::new(|t| {
                let button = Rect::new(500.0, 400.0, 120.0, 32.0);
                t.app.guide(|guide, mouse, now| _ = guide.travel(button.center(), Some(button), mouse, now));
            }),
        ),
        (300, Box::new(|t| t.picture("6-status"))),
        (300, Box::new(|t| t.note("the cursor arrived", t.app.cursor() == Some(Point::new(560.0, 416.0))))),
        (100, Box::new(|t| t.app.guide(|guide, mouse, now| guide.show(Cursor::Clicking, mouse, now)))),
        (500, Box::new(|t| t.app.guide(|guide, mouse, now| guide.show(Cursor::Done, mouse, now)))),
        (2500, Box::new(|t| t.note("the answer is shown", t.app.status_words() == "There are 3 files in it."))),
        (100, Box::new(|t| t.picture("7-answer"))),
        (100, Box::new(|t| t.note("the cursor went away by itself", t.app.cursor().is_none()))),
        (50, Box::new(|t| t.note("the stop key is free again", !t.app.holds_stop_key()))),
        // The main window stands open in the background, as it does most of the day.
        (100, Box::new(|t| t.app.show_main(Some(0)))),
        (500, Box::new(|t| t.before.iter().for_each(|app| t.desk.step_back(app)))),
        (500, Box::new(|t| t.app.toggle_bar())),
        (400, Box::new(|t| t.note("the bar has the keyboard, with a window behind it", t.app.bar_has_keyboard()))),
        (50, Box::new(|t| t.app.toggle_bar())),
        (
            400,
            Box::new(|t| {
                let name = t.before.as_ref().map(|app| app.name.clone()).unwrap_or_default();
                t.note("the keyboard goes back although Helios has a window open", t.front() == name);
            }),
        ),
    ]
}

fn next(tour: Rc<Tour>, mut steps: VecDeque<Step>) {
    let Some((wait, step)) = steps.pop_front() else {
        // macOS ends the program right after Helios said yes, so the notes are written before.
        tour.write();
        tour.desk.quit_like_the_system();
        Timer::single_shot(Duration::from_secs(3), move || {
            tour.note("macOS did not quit Helios", false);
            tour.write();
            let _ = slint::quit_event_loop();
        });
        return;
    };
    Timer::single_shot(Duration::from_millis(wait), move || {
        step(&tour);
        next(tour, steps);
    });
}

/// Says what the model wants to do and does only what nobody can see: a test must not open anything on somebody's computer.
pub struct DryHands(pub Arc<helios_ui::AppHands>);
impl helios_agent::answers::Hands for DryHands {
    fn tools(&self) -> Vec<helios_agent::tools::Tool> {
        self.0.tools()
    }
    fn find_app(&self, name: &str) -> Option<String> {
        self.0.find_app(name)
    }
    fn open_app(&self, name: &str) -> helios_core::Result<String> {
        println!("  tool: open_app {name}");
        Ok(format!("{name} is open and in front."))
    }
    fn open_page(&self, address: &str) -> helios_core::Result<String> {
        println!("  tool: open_page {address}");
        Ok("The page is open in the user's browser.".into())
    }
    fn timer(&self, minutes: u32, about: &str) -> helios_core::Result<String> {
        println!("  tool: timer {minutes} {about}");
        Ok(format!("The user will be reminded in {minutes} minutes."))
    }
    fn remember(&self, text: &str) -> helios_core::Result<String> {
        println!("  tool: remember {text}");
        Ok("It is noted.".into())
    }
    fn search(&self, query: &str, is_stopped: &dyn Fn() -> bool) -> helios_core::Result<String> {
        let start = Instant::now();
        let found = self.0.search(query, is_stopped);
        let what = found.as_ref().map_or_else(|problem| problem.message(), |found| format!("{} letters", found.chars().count()));
        println!("  tool: search {query} -> {what}, {} ms", start.elapsed().as_millis());
        found
    }
    fn look_up(&self, query: &str, is_stopped: &dyn Fn() -> bool) -> helios_core::Result<Vec<helios_agent::Page>> {
        let start = Instant::now();
        let found = self.0.look_up(query, is_stopped);
        let what = found.as_ref().map_or_else(|problem| problem.message(), |found| format!("{} pages", found.len()));
        println!("  tool: search {query} -> {what}, {} ms", start.elapsed().as_millis());
        found
    }
    fn now(&self) -> String {
        self.0.now()
    }
}

/// `helios --ask MODEL QUESTION [FILE]`: loads this model as the app does, asks, and says how long everything took. Without
/// windows. It loads a model, so run it through scripts/heavy.sh.
pub fn ask() -> Result<(), Box<dyn Error>> {
    use helios_agent::{Answers, Attachment, AttachmentKind};
    use helios_core::StopSignal;
    use helios_engine::State;

    let mut arguments = std::env::args().skip(2);
    let (Some(name), Some(question)) = (arguments.next(), arguments.next()) else { return Err("helios --ask MODEL QUESTION [FILE]".into()) };
    let folder = std::env::temp_dir().join(format!("helios-ask-{}", std::process::id()));
    let settings = Settings::open(&folder.join("settings.json"));
    let shelf = crate::parts::shelf(&settings);
    shelf.choose(&name);
    let model = shelf.keeper().model().ok_or("this model is not here")?;
    let files = arguments.map(PathBuf::from).map(|path| {
        let bytes = path.metadata().map_or(0, |facts| facts.len());
        let is_picture = path.extension().is_some_and(|kind| kind == "png" || kind == "jpg");
        Attachment { path, kind: if is_picture { AttachmentKind::Picture } else { AttachmentKind::File }, bytes }
    });
    let signal = StopSignal::default();
    let hands = Arc::new(DryHands(crate::parts::hands(&settings, crate::parts::search(), |_| ())));
    let answers = Answers::new(shelf.keeper().clone(), hands, signal.clone(), settings);
    let attachments: Vec<_> = files.collect();
    for turn in ["first", "second"] {
        let (start, times) = (Instant::now(), RefCell::new(vec![]));
        let task = NewTask {
            attachments: if turn == "first" { attachments.clone() } else { vec![] },
            ..NewTask::new(if turn == "first" { &question } else { "Say that again in five words." })
        };
        answers.run(task, signal.token(), &|phase| {
            let what = match &phase {
                Phase::Answering(_) if times.borrow().iter().any(|(what, _)| *what == "first words") => return,
                Phase::Answering(_) => "first words",
                Phase::Thinking => "loaded",
                Phase::Done(_) => "done",
                Phase::Failed(_) => "failed",
                _ => "begun",
            };
            times.borrow_mut().push((what, start.elapsed().as_millis()));
            if phase.is_over() {
                println!("{turn}: {}", phase.text());
            }
        });
        println!("{turn}: {:?} ms, {:.1} GB", times.borrow(), shelf.keeper().memory() as f64 / 1e9);
    }
    let start = Instant::now();
    shelf.end();
    println!("ended in {} ms, state {:?}", start.elapsed().as_millis(), shelf.keeper().state());
    let _ = fs::remove_dir_all(folder);
    if shelf.keeper().state() != State::Off || model.name != name { Err("it did not end".into()) } else { Ok(()) }
}

/// `helios --get MODEL…`: downloads these models as the app does. More than 2 GB, so run it through scripts/heavy.sh.
pub fn get() -> Result<(), Box<dyn Error>> {
    use helios_ui::shelf::Standing;

    let folder = std::env::temp_dir().join(format!("helios-get-{}", std::process::id()));
    let shelf = crate::parts::shelf(&Settings::open(&folder.join("settings.json")));
    let mut failed = false;
    for name in std::env::args().skip(2) {
        let row = || shelf.rows().into_iter().find(|row| row.entry.name == name).ok_or("there is no such model");
        let (start, before) = (Instant::now(), row()?.standing);
        shelf.download(&name);
        while matches!(row()?.standing, Standing::Coming(_)) {
            sleep(Duration::from_millis(200));
        }
        let row = row()?;
        failed |= row.problem.is_some();
        println!(
            "{name}: {before:?} -> {:?} in {} s {}",
            row.standing,
            start.elapsed().as_secs(),
            row.problem.map(|problem| problem.message()).unwrap_or_default()
        );
    }
    let _ = fs::remove_dir_all(folder);
    if failed { Err("not everything is here".into()) } else { Ok(()) }
}

/// `helios --search QUESTION…`: installs the web search as the app does if it is not here, and asks. `HELIOS_SUPPORT` says where.
pub fn search() -> Result<(), Box<dyn Error>> {
    use helios_models::search::Standing;

    let search = crate::parts::search();
    if search.standing() != Standing::Here {
        let (start, mut last) = (Instant::now(), None);
        search.install();
        while matches!(search.standing(), Standing::Coming(_) | Standing::Preparing) {
            let now = std::mem::discriminant(&search.standing());
            if last.replace(now) != Some(now) {
                println!("{:.1} s: {:?}", start.elapsed().as_secs_f32(), search.standing());
            }
            sleep(Duration::from_millis(50));
        }
        println!("{:.1} s: {:?} {:?}", start.elapsed().as_secs_f32(), search.standing(), search.problem());
    }
    for question in std::env::args().skip(2) {
        let start = Instant::now();
        let hits = search.search(&question, &|| false)?;
        println!("\n{question}: {} hits in {:.1} s", hits.len(), start.elapsed().as_secs_f32());
        for hit in hits {
            println!("- {} | {} | {} letters", hit.title, hit.address, hit.text.chars().count());
        }
    }
    search.end();
    Ok(())
}

/// `helios --read FILE APP…`: writes what Helios sees of these running apps into the file. Presses nothing. Started with `open`,
/// so that macOS asks for the permission of Helios and not of the terminal.
pub fn read() -> Result<(), Box<dyn Error>> {
    use helios_platform::{Apps, Limits, ScreenReader};

    let reader = helios_mac::MacReader::default();
    let mut arguments = std::env::args().skip(2);
    let file = arguments.next().ok_or("helios --read FILE APP…")?;
    let limits = Limits { visited: 1500, listed: 220, depth: 30, children: 80, total: Duration::from_millis(600) };
    let mut report = String::new();
    for name in arguments {
        let Some(app) = MacApps.running().into_iter().find(|app| app.name == name) else {
            report += &format!("## {name}: does not run\n");
            continue;
        };
        let count = || reader.read(&app, limits).map_or(0, |tree| tree.elements.len());
        let (before, start) = (count(), Instant::now());
        if reader.wake(&app) {
            report += &format!("## {name}: asleep with {before} controls. Awake");
            while start.elapsed() < Duration::from_secs(4) {
                report += &format!(", {} ms: {}", start.elapsed().as_millis(), count());
                std::thread::sleep(Duration::from_millis(100));
            }
            report += "\n";
        }
        let start = Instant::now();
        let menus = reader.menu_list(&app).unwrap_or_default();
        report += &format!("## {name}: {} menu items in {} ms\n", menus.len(), start.elapsed().as_millis());
        for one in &menus {
            let (off, on) = (if one.is_enabled { "" } else { " (off)" }, if one.is_on { " (on)" } else { "" });
            report += &format!("{}  [{}]{off}{on}\n", one.path.join(" > "), one.keys);
        }
        let mut times = vec![];
        let tree = loop {
            let start = Instant::now();
            let tree = reader.read(&app, limits);
            times.push(start.elapsed().as_millis());
            if times.len() == 5 {
                break tree;
            }
        };
        times.sort();
        match tree {
            Err(problem) => report += &format!("## {name}: {}\n", problem.message()),
            Ok(tree) => {
                let words = helios_platform::tree::outline(&tree.menu, &tree.elements, 12_000, &helios_actions::text::clean);
                let same = tree.elements.iter().filter(|element| reader.recheck(element) == helios_platform::Recheck::Same).count();
                // What else a control is called is not in the list of the model, but the rules go by it.
                let other = |element: &&helios_platform::Element| element.names.iter().any(|name| *name != element.label);
                report += &format!("window: {:?}\n", tree.window);
                for other in &tree.beside {
                    let names: Vec<_> = other.elements.iter().map(|one| format!("{:?} {:?}", one.role, one.label)).collect();
                    report += &format!("  beside it: {:?} with {}\n", other.window.title, names.join(", "));
                }
                for element in tree.elements.iter().filter(other) {
                    report += &format!("  {:?} {:?} is also called {:?}\n", element.role, element.label, element.names);
                }
                let agree = tree.elements.iter().filter(|element| reader.agrees(element)).count();
                use helios_platform::Role::{Field, TextArea};
                for field in tree.elements.iter().filter(|element| matches!(element.role, Field | TextArea)) {
                    report += &format!("field {:?} {:?} in a page {}: {}\n", field.role, field.label, field.in_page, helios_mac::attributes(field).join(" "));
                }
                for one in tree.elements.iter().filter(|one| one.file.is_some()).take(6) {
                    report += &format!("file {:?} {:?} {:?}\n", one.role, one.label, one.file);
                    // Whose the place is: what the system draws for an app, such as the window in which files are chosen, belongs to another program.
                    use helios_platform::Surroundings;
                    let at = one.visible.unwrap_or(one.frame).center();
                    let owner = helios_mac::MacSurroundings.owner_at(at);
                    let hit = |pid| {
                        let app = helios_platform::App { pid, id: helios_platform::AppId(String::new()), name: String::new() };
                        reader.at_surely(&app, at).map(|hit| hit.map(|hit| (hit.role, hit.label, hit.frame)))
                    };
                    report += &format!(
                        "  at {at:?} in {:?}: owner {owner:?} of {}, draws pickers {:?}, it has {:?}, the app has {:?}\n",
                        one.frame,
                        app.pid,
                        owner.map(|owner| helios_mac::MacSurroundings.draws_file_pickers(owner)),
                        owner.map(hit),
                        hit(app.pid)
                    );
                }
                // Whose window lies along its title bar, from the left to the right.
                if let Some(window) = &tree.window {
                    let at = |part: f64| helios_core::Point { x: window.frame.x + window.frame.width * part, y: window.frame.y + 12.0 };
                    let looks = [0.2, 0.4, 0.5, 0.6, 0.8].map(|part| {
                        let hit = reader.at_surely(&app, at(part)).ok().flatten().map(|hit| (hit.role, hit.label, hit.frame));
                        (reader.window_at(&app, at(part)).map(|there| there.window.frame), hit)
                    });
                    report += &format!("title bar {looks:?}\n");
                }
                // What lies in the middle of each control: it, something else, only words, nothing, a problem.
                let mut hits = [0; 5];
                for element in &tree.elements {
                    let place = element.visible.unwrap_or(element.frame).center();
                    let hit = match reader.at(&app, place) {
                        Ok(Some(hit)) if hit.label == element.label && hit.frame == element.frame => 0,
                        Ok(Some(hit)) if hit.role == helios_platform::Role::SeenText => 2,
                        Ok(Some(_)) => 1,
                        Ok(None) => 3,
                        Err(_) => 4,
                    };
                    hits[hit] += 1;
                }
                report += &format!(
                    "## {name}: hits {hits:?}, {} controls, {} letters, {} ms (longest {}), cut {}, found again {same}, same surroundings {agree}, default {:?}, window {:?}\n{words}\n",
                    tree.elements.len(),
                    words.chars().count(),
                    times[2],
                    times[4],
                    tree.truncated,
                    tree.default_button,
                    tree.window
                );
            }
        }
    }
    fs::write(file, report)?;
    Ok(())
}

/// `helios --look FILE APP…`: takes pictures of the front window of these running apps and of the main display, and writes only
/// numbers about them into the file, never what is in them. Presses nothing. Started with `open`, like `--read`.
pub fn look() -> Result<(), Box<dyn Error>> {
    use helios_platform::{Limits, ScreenReader, Shot};

    let reader = helios_mac::MacReader::default();
    let mut arguments = std::env::args().skip(2);
    let file = arguments.next().ok_or("helios --look FILE APP…")?;
    let main = objc2::MainThreadMarker::new().ok_or("not the main thread")?;
    let limits = Limits { visited: 1500, listed: 220, depth: 30, children: 80, total: Duration::from_millis(600) };
    let mut report = String::new();
    for name in arguments {
        let Some(app) = MacApps.running().into_iter().find(|app| app.name == name) else {
            report += &format!("## {name}: does not run\n");
            continue;
        };
        match reader.read(&app, limits) {
            Err(problem) => report += &format!("## {name}: not read, {:?}\n", problem.code),
            Ok(helios_platform::Tree { window: None, .. }) => report += &format!("## {name}: no window\n"),
            Ok(helios_platform::Tree { window: Some(window), elements, .. }) => {
                report += &format!("## {name}: {}\n", numbers(&|| Shot::Window(app.clone(), window.clone()), elements));
            }
        }
    }
    for display in helios_mac::displays(main).0.iter().filter(|display| display.is_main) {
        report += &format!("## main display: {}\n", numbers(&|| Shot::Display(display.id), vec![]));
    }
    fs::write(file, report)?;
    Ok(())
}

fn numbers(shot: &dyn Fn() -> helios_platform::Shot, mut elements: Vec<helios_platform::Element>) -> String {
    use helios_mac::{MacCapture, jpeg};
    use helios_platform::{Capture, picture};

    let since = |start: Instant| start.elapsed().as_millis();
    let (mut times, mut pictures) = (vec![], vec![]);
    for _ in 0..11 {
        let start = Instant::now();
        match MacCapture.take(shot(), 1_806_336) {
            Ok(picture) => pictures.push(picture),
            Err(problem) => return format!("no picture, {:?} {} after {} ms", problem.code, problem.detail, since(start)),
        }
        times.push(since(start));
        pictures.drain(..pictures.len().saturating_sub(2));
    }
    let first = times[0];
    times.sort();
    let start = Instant::now();
    let prints: Vec<_> = pictures.iter().map(picture::Fingerprint::of).collect();
    let print_time = since(start) / 2;
    let picture = &pictures[1];
    let (width, height) = (picture.width as usize, picture.height as usize);
    // Rows and columns at the edges that are all black: top, bottom, left, right. The menu bar of a display may be black, a
    // window rarely is.
    let is_black = |x: usize, y: usize| picture.rgba[(y * width + x) * 4..][..3] == [0; 3];
    let (row, column) = (|y: &usize| (0..width).all(|x| is_black(x, *y)), |x: &usize| (0..height).all(|y| is_black(*x, y)));
    let (top, bottom) = ((0..height).take_while(row).count(), (0..height).rev().take_while(row).count());
    let (left, right) = ((0..width).take_while(column).count(), (0..width).rev().take_while(column).count());
    let start = Instant::now();
    let bytes = jpeg(picture).map_or(0, |bytes| bytes.len());
    let jpeg_time = since(start);
    let read = || {
        let start = Instant::now();
        (MacCapture.read_text(picture), since(start))
    };
    let ((_, first_read), (lines, second_read)) = (read(), read());
    let lines = lines.unwrap_or_default();
    let (count, sure, before) = (lines.len(), lines.iter().filter(|line| line.1 >= 0.4).count(), elements.len());
    let (same, on_it) = places(&lines, &elements);
    picture::add_seen(&mut elements, lines);
    format!(
        "{width} x {height} pixels of {} x {} points | picture: first {first} ms, median {} ms, longest {} ms | two in a row the same: {}, {print_time} ms \
         each | black edges {top} {bottom} {left} {right} | JPEG {bytes} bytes, {jpeg_time} ms | {count} lines read, {sure} of them sure, first time {first_read} ms, \
         then {second_read} ms | {before} controls, {same} lines with the words of one of them, \
         {on_it} of these lie on it, {} lines new to them",
        picture.captured.width,
        picture.captured.height,
        times[5],
        times[10],
        prints[0].is_some() && !prints[0].as_ref().zip(prints[1].as_ref()).is_some_and(|(one, other)| one.differs(other)),
        elements.len() - before,
    )
}

/// Whether places in the picture are places on the screen: how many words only one control has, and how many of these lie on it.
fn places(lines: &[(String, f32, helios_core::Rect)], elements: &[helios_platform::Element]) -> (usize, usize) {
    let says = |line: &str| elements.iter().filter(|one| one.label == line || one.value.as_deref() == Some(line)).map(|one| one.frame).collect::<Vec<_>>();
    let pairs: Vec<_> = lines.iter().filter_map(|(text, _, at)| if let [frame] = says(text)[..] { Some((frame, at.center())) } else { None }).collect();
    (pairs.len(), pairs.iter().filter(|(frame, at)| frame.contains(*at)).count())
}

/// `helios --feed FILE screen`: the picture of the whole main display for five seconds, and what the Dock and the menu bar say
/// about themselves. Only numbers, as below. Presses nothing.
fn whole_screen(file: &str) -> Result<(), Box<dyn Error>> {
    use helios_actions::{Group, Role};
    use helios_mac::{MacFeed, MacSurroundings, busy};
    use helios_platform::{Feed, ScreenReader, Surroundings};

    let since = |start: Instant| start.elapsed().as_millis();
    let around = MacSurroundings;
    let display = around.display_at(Point { x: 1.0, y: 1.0 }).ok_or("no display")?;
    let own = std::process::id();
    let hides: helios_platform::feed::Hides = Arc::new(move |pid, id| {
        let app = helios_platform::App { pid, id: helios_platform::AppId(id.into()), name: String::new() };
        pid == own || matches!(Group::of(id), Some(Group::Passwords | Group::SystemPrompt)) || MacApps.keeps_passwords(&app)
    });
    let hidden = MacApps.running().iter().filter(|app| hides(app.pid, &app.id.0)).count();
    let mut report = format!("display {} x {} points | {hidden} running apps are never shown\n", display.width, display.height);
    let feed = MacFeed::default();
    let start = Instant::now();
    let begun = feed.watch_screen(display, hides.clone()).map(|()| since(start));
    match begun.and_then(|begun| Ok((begun, feed.newest(start)?))) {
        Err(problem) => report += &format!("no picture: {:?} {} after {} ms\n", problem.code, problem.detail, since(start)),
        Ok((begun, picture)) => {
            let first = since(start);
            let (before, work) = (feed.counted(), busy());
            std::thread::sleep(Duration::from_secs(5));
            let (after, work) = (feed.counted(), busy().saturating_sub(work));
            // Each also looks whether an app has come up that may not be seen.
            let wait = |_| {
                let start = Instant::now();
                let is_there = feed.newest(start).is_ok();
                (since(start), is_there)
            };
            let mut waits: Vec<_> = (0..11).map(wait).collect();
            waits.sort_unstable();
            let start = Instant::now();
            let bytes = feed.jpeg(&picture).map_or(0, |bytes| bytes.len());
            report += &format!(
                "{} x {} pixels | begins after {begun} ms, first frame after {first} ms | in 5 s {} frames, {} times \"the same\", Helios itself worked {} ms | \
                 newest frame: median {} ms, longest {} ms, {} of 11 | JPEG {bytes} bytes, {} ms\n",
                picture.width,
                picture.height,
                after.0 - before.0,
                after.1 - before.1,
                work.as_millis(),
                waits[5].0,
                waits[10].0,
                waits.iter().filter(|(_, ok)| *ok).count(),
                since(start),
            );
        }
    }
    feed.stop();
    let reader = helios_mac::MacReader::default();
    let installed: Vec<_> = MacApps.installed().into_iter().filter_map(|(_, _, path)| path.canonicalize().ok()).collect();
    const PARTS: [&str; 4] = ["com.apple.dock", "com.apple.MenuBarAgent", "com.apple.controlcenter", "com.apple.systemuiserver"];
    // All at once, as for a model.
    let running = MacApps.running();
    let apps: Vec<_> = PARTS.iter().filter_map(|part| running.iter().find(|app| app.id.0.eq_ignore_ascii_case(part))).collect();
    let pids: Vec<_> = apps.iter().map(|app| app.pid).collect();
    let start = Instant::now();
    let all = reader.bars(&pids);
    let counts: Vec<_> = apps.iter().map(|app| format!("{} {}", all.iter().filter(|(pid, _)| *pid == app.pid).count(), app.id.0)).collect();
    report += &format!("all together in {} ms: {}\n", since(start), counts.join(", "));
    for part in PARTS {
        let Some(app) = MacApps.running().into_iter().find(|app| app.id.0.eq_ignore_ascii_case(part)) else { continue };
        let start = Instant::now();
        let elements: Vec<_> = reader.bars(&[app.pid]).into_iter().map(|(_, element)| element).collect();
        let read = since(start);
        let count = |fits: &dyn Fn(&helios_platform::Element) -> bool| elements.iter().filter(|element| fits(element)).count();
        // What a click in the picture would find there.
        let found = |element: &helios_platform::Element| {
            let at = element.frame.center();
            around.owner_at(at) == Some(app.pid) && reader.at(&app, at).ok().flatten().is_some_and(|hit| hit.role == element.role)
        };
        let apps = |element: &helios_platform::Element| element.file.as_ref().is_some_and(|file| file.extension().is_some_and(|end| end == "app"));
        let listed = |element: &helios_platform::Element| {
            apps(element) && element.file.as_ref().and_then(|file| file.canonicalize().ok()).is_some_and(|file| installed.contains(&file))
        };
        report += &format!(
            "{part}: {} controls in {read} ms, {} with a name, {} are found again at their place | {} buttons, {} lists that open, {} symbols that \
             always ask, {} sliders | {} stand for an app, {} of these are known as installed\n",
            elements.len(),
            count(&|element| !element.label.trim().is_empty()),
            count(&found),
            count(&|element| element.role == Role::Button),
            count(&|element| element.role == Role::Popup),
            count(&|element| element.role == Role::Symbol),
            count(&|element| element.role == Role::Slider),
            count(&apps),
            count(&listed),
        );
    }
    fs::write(file, report)?;
    Ok(())
}

/// `helios --feed FILE APP…`: runs the picture of the front window of each of these running apps for five seconds, and writes only
/// numbers about it into the file, never what is in it. Presses nothing and asks for no permission; at the very first start macOS
/// itself may ask. Started with `open`, like `--read`.
pub fn feed() -> Result<(), Box<dyn Error>> {
    use helios_mac::{MacCapture, MacFeed, busy};
    use helios_platform::{Capture, Feed, Limits, ScreenReader};

    const RUNS: Duration = Duration::from_secs(5);
    let reader = helios_mac::MacReader::default();
    let mut arguments = std::env::args().skip(2);
    let file = arguments.next().ok_or("helios --feed FILE APP…")?;
    if std::env::args().nth(3).as_deref() == Some("screen") {
        return whole_screen(&file);
    }
    let limits = Limits { visited: 1500, listed: 220, depth: 30, children: 80, total: Duration::from_millis(600) };
    let since = |start: Instant| start.elapsed().as_millis();
    let mut report = String::new();
    for name in arguments {
        let Some(app) = MacApps.running().into_iter().find(|app| app.name == name) else {
            report += &format!("## {name}: does not run\n");
            continue;
        };
        let tree = reader.read(&app, limits);
        let Some((window, elements)) = tree.ok().and_then(|tree| Some((tree.window?, tree.elements))) else {
            report += &format!("## {name}: no window that can be read\n");
            continue;
        };
        // A click on a place counts only if the uppermost window there is the one that was read.
        let middles: Vec<_> = elements.iter().filter_map(|element| element.visible).map(|part| part.center()).take(40).collect();
        let read = reader.window_read(&app);
        let is_this = |at: &helios_core::Point| {
            reader.window_at(&app, *at).is_some_and(|there| Some(there.mark) == read && !there.is_unsure && there.window.frame == window.frame)
        };
        let start = Instant::now();
        let (all, ours) = (middles.len(), middles.iter().filter(|at| is_this(at)).count());
        let asked = since(start);
        let feed = MacFeed::default();
        let start = Instant::now();
        if let Err(problem) = feed.watch(&app, &window) {
            report += &format!("## {name}: does not begin, {:?} {} after {} ms\n", problem.code, problem.detail, since(start));
            continue;
        }
        let begun = since(start);
        let picture = match feed.newest(start) {
            Ok(picture) => picture,
            Err(problem) => {
                report += &format!("## {name}: begins after {begun} ms, no frame, {:?} {} after {} ms\n", problem.code, problem.detail, since(start));
                continue;
            }
        };
        let first = since(start);
        // Only running, as while a model thinks.
        let (before, work) = (feed.counted(), busy());
        std::thread::sleep(RUNS);
        let (after, work) = (feed.counted(), busy().saturating_sub(work));
        // What every step of a model costs.
        let wait = |_| {
            let start = Instant::now();
            let is_there = feed.newest(start).is_ok();
            (since(start), is_there)
        };
        let mut waits: Vec<_> = (0..11).map(wait).collect();
        waits.sort_unstable();
        let start = Instant::now();
        let bytes = feed.jpeg(&picture).map_or(0, |bytes| bytes.len());
        let packed = since(start);
        let (same, on_it) = places(&MacCapture.read_text(&picture).unwrap_or_default(), &elements);
        let start = Instant::now();
        feed.stop();
        let (stopped, is_gone) = (since(start), feed.newest(Instant::now()).is_err());
        std::thread::sleep(Duration::from_millis(500));
        let left = feed.counted();
        std::thread::sleep(Duration::from_millis(500));
        report += &format!(
            "## {name}: {} x {} pixels of {} x {} points | begins after {begun} ms, first frame after {first} ms | in {} s {} frames, {} times \"the same\", \
             Helios itself worked {} ms | newest frame: median {} ms, longest {} ms, {} of 11 | JPEG {bytes} bytes, {packed} ms | {same} lines with the words of \
             one control, {on_it} of these lie on it | stop: {stopped} ms, frame gone: {is_gone}, more frames half a second later: {} | window: {ours} of {all} places are in it, asked in {asked} ms\n",
            picture.width,
            picture.height,
            picture.captured.width,
            picture.captured.height,
            RUNS.as_secs(),
            after.0 - before.0,
            after.1 - before.1,
            work.as_millis(),
            waits[5].0,
            waits[10].0,
            waits.iter().filter(|(_, ok)| *ok).count(),
            feed.counted().0 - left.0,
        );
    }
    fs::write(file, report)?;
    Ok(())
}

/// `helios --hear FILE`: the voice of the system speaks ten sentences into memory and the dictation of the system writes them down,
/// through the same parts as in the app. Opens no microphone, plays nothing and never asks for a permission. The file gets
/// numbers only. Start it with `open`, so that the permission of Helios counts and not that of the terminal.
///
/// With `RECORDINGS…` after it, WAV files (16 bits, one channel) with a text file of the same name beside each, those are
/// heard, and the file also gets what was understood.
pub fn hear() -> Result<(), Box<dyn Error>> {
    use helios_mac::{MacListener, MacSpeaker, run_main_loop};
    use helios_platform::{Clip, Listener, Permission, Speaker};
    use helios_voice::wrong_words;
    use std::sync::mpsc::{Receiver, channel};

    const SENTENCES: [&str; 10] = [
        "Open the report about the new kitchen.",
        "Which of these letters came from the bank?",
        "Make a folder for the pictures of our holiday.",
        "Write to my sister that the train is late.",
        "Close every window except the calendar.",
        "Please read me the last message again.",
        "Move the old invoices into the archive.",
        "How much space is left on this computer?",
        "Play something quiet while I am cooking.",
        "Remind me tomorrow morning to water the plants.",
    ];
    /// The system answers on the main thread, so its loop has to run meanwhile.
    fn wait<T>(told: &Receiver<T>) -> Option<T> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            run_main_loop(Duration::from_millis(2));
            if let Ok(answer) = told.try_recv() {
                return Some(answer);
            }
        }
        None
    }

    let file = std::env::args().nth(2).ok_or("helios --hear FILE")?;
    let (speaker, system) = (MacSpeaker::default(), MacListener::new("en-US"));
    let works_here = system.works_here();
    let mut recordings: Vec<_> = std::env::args().skip(3).collect();
    // `model` instead of the first recording: the model that is on this computer listens, and not the system.
    let listener: Box<dyn Listener> = if recordings.first().is_some_and(|word| word == "model") {
        recordings.remove(0);
        let settings = Settings::open(&std::env::temp_dir().join(format!("helios-hear-{}.json", std::process::id())));
        settings.set(&helios_ui::shelf::DICTATION, &helios_models::catalog::dictation(helios_platform::Computer::memory(&helios_mac::MacComputer)).name)?;
        crate::parts::voice(&settings).listener
    } else {
        Box::new(system)
    };
    let ready = listener.ready();
    let state = |code: Option<&'static str>| code.unwrap_or("yes");
    let mut report = format!(
        "microphone and dictation allowed: {:?}\nworks without the internet: {:?}\nready: {}\n",
        helios_mac::permissions().state(Permission::Microphone),
        works_here,
        state(ready.as_ref().err().map(|problem| problem.code.word()))
    );
    let (mut wrong, mut total, mut times) = (0, 0, vec![]);
    let recorded = |file: &String| -> Result<(String, Clip), Box<dyn Error>> {
        let bytes = fs::read(file)?;
        let rate = u32::from_le_bytes(bytes.get(24..28).ok_or("no WAV file")?.try_into()?);
        let samples = bytes[44..].as_chunks::<2>().0.iter().map(|two| f32::from(i16::from_le_bytes(*two)) / 32768.0).collect();
        Ok((fs::read_to_string(std::path::Path::new(file).with_extension("txt"))?, Clip { rate, samples }))
    };
    let count = if recordings.is_empty() { SENTENCES.len() } else { recordings.len() };
    for (number, at) in (1u32..).zip(0..count) {
        let start = Instant::now();
        let (sentence, clip) = if let Some(file) = recordings.get(at) {
            recorded(file)?
        } else {
            let (tell, told) = channel();
            speaker.speak(SENTENCES[at], Box::new(move |clip| _ = tell.send(clip)));
            (SENTENCES[at].to_string(), wait(&told).ok_or("the voice did not answer")??)
        };
        report += &format!("{number}: {} ms of speech made in {} ms", clip.lasts().as_millis(), start.elapsed().as_millis());
        if ready.is_ok() {
            let (tell, told) = channel();
            listener.begin(number, Arc::new(move |_, words| _ = tell.send(words)))?;
            // As fast as from a microphone, with the pause after which an utterance is over.
            let pause = helios_core::tunables::UTTERANCE_PAUSE.as_secs_f64();
            let silence = vec![0.0; (f64::from(clip.rate) * pause) as usize];
            for piece in [clip.samples, silence].concat().chunks(clip.rate as usize / 10) {
                let piece = Clip { rate: clip.rate, samples: piece.to_vec() };
                listener.hear(&piece);
                run_main_loop(piece.lasts());
            }
            let end = Instant::now();
            listener.finish(Duration::ZERO);
            let heard = loop {
                match wait(&told) {
                    Some(Ok(words)) if !words.is_final => {}
                    Some(Ok(words)) => break Ok(words.text),
                    Some(Err(problem)) => break Err(problem.code.word()),
                    None => break Err("no answer"),
                }
            };
            let time = end.elapsed().as_millis();
            let (bad, all) = wrong_words(&sentence, heard.as_deref().unwrap_or_default());
            (wrong, total) = (wrong + bad, total + all);
            times.push(time);
            if !recordings.is_empty() {
                report += &format!(", heard: {}", heard.as_deref().unwrap_or_default());
            }
            report += &format!(", {bad} of {all} words wrong, final after {time} ms, {}", state(heard.err()));
        }
        report += "\n";
    }
    times.sort();
    if let (Some(middle), Some(longest)) = (times.get(times.len() / 2), times.last()) {
        report += &format!("all: {wrong} of {total} words wrong, final after {middle} ms, longest {longest} ms\n");
    }
    fs::write(file, report)?;
    Ok(())
}
