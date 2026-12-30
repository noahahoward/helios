//! `helios --tour <folder>`: Helios shows itself on the real screen without anybody pressing anything, writes what happened and
//! a picture of every window into the folder, and quits. Its settings are in that folder too, so the user's stay as they are.
//! Only in debug builds.
use helios_agent::{NewTask, Phase, Runner};
use helios_core::{Point, Rect, Settings, StopToken, log};
use helios_mac::{MacApps, MacDesk, MacOverlay, MacPermissions, MacSession, MacShortcuts};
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
    fn run(&self, _: NewTask, _: StopToken, report: &dyn Fn(Phase)) {
        for phase in [Phase::Starting("the model".into()), Phase::Reading("Finder".into()), Phase::Saying("Opening the folder".into())] {
            report(phase);
            sleep(Duration::from_millis(500));
        }
        sleep(Duration::from_millis(1500));
        report(Phase::Done("There are 3 files in it.".into()));
    }
    fn add(&self, _: NewTask) {}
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
    fs::create_dir_all(folder)?;
    let main = objc2::MainThreadMarker::new().ok_or("not the main thread")?;
    log::start(folder);
    let settings = Settings::open(&folder.join("settings.json"));
    let before = MacApps.front();
    let desk = Rc::new(MacDesk::new(main));
    let system = System {
        desk: desk.clone(),
        permissions: Arc::new(MacPermissions),
        apps: Arc::new(MacApps),
        overlay: Box::new(MacOverlay::new(main)),
        session: Box::new(MacSession::default()),
        shortcuts: Box::new(MacShortcuts::new(main)),
        files: Some((AppId("com.apple.finder".into()), "Finder".into())),
    };
    let app = App::new(system, settings, None, |_| Some(Arc::new(Actor)))?;
    app.start();
    let tour = Rc::new(Tour { app, desk, folder: folder.into(), notes: RefCell::default(), before });
    let opened = Rc::new(RefCell::new(Instant::now()));
    let start = opened.clone();
    let steps: Vec<Step> = vec![
        (1800, Box::new(|t| t.picture("1-welcome"))),
        (100, Box::new(|t| t.app.finish_welcome())),
        (700, Box::new(|t| t.picture("2-main"))),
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
                t.app.guide(|guide, _, now| guide.travel(button.center(), Some(button), now));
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
    ];
    next(tour.clone(), steps.into());
    slint::run_event_loop_until_quit()?;
    Ok(())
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
