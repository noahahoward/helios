//! `helios --draw MODEL FOLDER [PAGE]`: the whole app with a real model and a throwaway browser. Asks to be shown where something is, and takes a picture of the
//! screen each time: with the marks, after the window has moved, and after they were taken away. Debug builds only.
//! A question of macOS that stands on the screen keeps every mark away. Here alone that check is left out, so that somebody can look at the marks at all;
//! with `HELIOS_GATED=1` it stays, and nothing may be seen.
use crate::{parts, trial};
use helios_core::{Point, Rect, Settings, log};
use helios_mac::{MacApps, MacSurroundings};
use helios_platform::{Apps, Limits, ScreenReader, Surroundings, window::Area};
use helios_ui::App;
use std::{cell::RefCell, collections::VecDeque, error::Error, fs, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

struct Ungated;
impl Surroundings for Ungated {
    fn clipboard(&self) -> Option<String> {
        MacSurroundings.clipboard()
    }
    fn is_secret_typed(&self) -> bool {
        MacSurroundings.is_secret_typed()
    }
    fn draws_file_pickers(&self, pid: u32) -> bool {
        MacSurroundings.draws_file_pickers(pid)
    }
    fn owner_at(&self, point: Point) -> Option<u32> {
        MacSurroundings.owner_at(point)
    }
    fn is_english(&self) -> bool {
        MacSurroundings.is_english()
    }
    fn display_at(&self, point: Point) -> Option<Rect> {
        MacSurroundings.display_at(point)
    }
}

type Step = (u64, Box<dyn FnOnce()>);

fn next(mut steps: VecDeque<Step>) {
    let Some((wait, step)) = steps.pop_front() else {
        _ = slint::quit_event_loop();
        return;
    };
    slint::Timer::single_shot(Duration::from_millis(wait), move || {
        step();
        next(steps);
    });
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(model), Some(folder)) = (arguments.next(), arguments.next().map(PathBuf::from)) else { return Err("helios --draw MODEL FOLDER".into()) };
    let page = arguments.next().unwrap_or_else(|| "kinds:report".into());
    fs::create_dir_all(&folder)?;
    log::start(&folder);
    // macOS tells of new apps only while the main loop runs.
    let begins = std::thread::spawn(move || trial::begin(&[&page], 0));
    while !begins.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    let (browser, chrome) = begins.join().map_err(|_| "the browser did not start")??;
    let fence = trial::Fence::new(chrome.clone(), browser.profile.clone());
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::KEEP_TALKS, &true)?;
    settings.set(&helios_core::settings::POINTER_GOES_ALONG, &false)?;
    let around: Arc<dyn Surroundings> = if std::env::var_os("HELIOS_GATED").is_some() { Arc::new(MacSurroundings) } else { Arc::new(Ungated) };
    let shelf = parts::shelf(&settings);
    shelf.choose(&model);
    let keeper = shelf.keeper().clone();
    let mut system = parts::system(&settings)?;
    (system.voice, system.camera, system.updater, system.leaver) = (None, None, None, None);
    if let Some(marks) = &mut system.marks {
        marks.2 = around.clone();
    }
    let (input, hands, kept, notes) = (parts::input()?, trial::the_hands(&fence, &settings), settings.clone(), folder.clone());
    let answers = move |given: helios_ui::Given| {
        let mut screen = parts::screen(&kept, input, &given.signal, given.approvals, given.arbiter, Some(given.cursor));
        (screen.hand.reader, screen.hand.apps, screen.hand.around) = (Arc::new(fence.clone()), Arc::new(fence), around);
        let answers =
            helios_agent::Answers::new(keeper, hands, given.signal, kept).with_screen(screen).with_journal(notes).with_marks(given.marks).with_plans();
        Some(Arc::new(answers) as _)
    };
    let app = App::new(system, settings, Some(shelf), None, answers)?;
    app.start(true);
    app.finish_welcome();
    app.close_windows();
    let report = Rc::new(RefCell::new(String::new()));
    let mut steps: VecDeque<Step> = VecDeque::new();
    let picture = |steps: &mut VecDeque<Step>, wait: u64, name: &str| {
        let (file, app, report, name, chrome) = (folder.join(format!("{name}.png")), app.clone(), report.clone(), name.to_string(), chrome.clone());
        steps.push_back((
            wait,
            Box::new(move || {
                trial::picture_of_the_screen(&file);
                let limits = Limits { visited: 200, listed: 20, depth: 6, children: 20, total: Duration::from_millis(300) };
                let title = helios_mac::MacReader::default().read(&chrome, limits).ok().and_then(|tree| tree.window).map(|window| window.title);
                report.borrow_mut().push_str(&format!("{name}: {} | the page is called {title:?}\n", app.status_words().replace('\n', " ")));
            }),
        ));
    };
    let ask = |steps: &mut VecDeque<Step>, words: &'static str| {
        let (one, two, three, chrome) = (app.clone(), app.clone(), app.clone(), chrome.clone());
        steps.push_back((400, Box::new(move || _ = MacApps.activate(&chrome))));
        steps.push_back((700, Box::new(move || one.toggle_bar())));
        steps.push_back((400, Box::new(move || two.type_into_bar(words))));
        steps.push_back((200, Box::new(move || three.submit(false))));
    };
    steps.push_back((1500, Box::new(|| ())));
    ask(&mut steps, "where do I click to share this?");
    picture(&mut steps, 14_000, "1-share"); // the model is loaded first
    let moved = chrome.clone();
    steps.push_back((10, Box::new(move || _ = MacApps.arrange(&moved, Area::Right))));
    picture(&mut steps, 900, "2-after-the-window-moved");
    ask(&mut steps, "circle the total");
    picture(&mut steps, 6000, "3-total");
    ask(&mut steps, "show me how to search this report and then print it, step by step");
    picture(&mut steps, 7000, "4-steps");
    ask(&mut steps, "remove the marks");
    picture(&mut steps, 1500, "5-gone");
    next(steps);
    slint::run_event_loop_until_quit()?;
    fs::write(folder.join("report.txt"), report.borrow().as_str())?;
    drop(browser);
    Ok(())
}
