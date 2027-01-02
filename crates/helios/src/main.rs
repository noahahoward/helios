//! Helios. Puts the parts for this system together and runs until somebody quits.
#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(all(debug_assertions, target_os = "macos"))]
mod apart;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod changes;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod draw;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod files;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod from_file;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod guest_trial;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod hands;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod heard;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod mac;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod marks;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod moment;
#[cfg(debug_assertions)]
mod music;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod pull;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod risks;
#[cfg(all(target_os = "macos", debug_assertions))]
mod runner;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod talk;
#[cfg(all(debug_assertions, target_os = "macos"))]
mod tour;
#[cfg(all(target_os = "macos", debug_assertions))]
mod trial;
#[cfg(all(target_os = "macos", debug_assertions))]
mod voices;

#[cfg(target_os = "macos")]
mod guests;
#[cfg(target_os = "macos")]
mod parts;

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use helios_core::{Settings, log, paths};

    #[cfg(debug_assertions)]
    if let Some(folder) = tour::asked_for() {
        return tour::run(&folder);
    }
    #[cfg(debug_assertions)]
    if let Some(folder) = marks::asked_for() {
        return marks::run(&folder);
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--ask") {
        return tour::ask();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--get") {
        return tour::get();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--hands") {
        return hands::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--use") {
        return hands::use_model();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--moment") {
        return moment::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--wish") {
        return mac::wish();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--looks") {
        return mac::looks();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--plans") {
        return mac::plans();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--mac") {
        return mac::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--draw") {
        return draw::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--changes") {
        return changes::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--pull") {
        return pull::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--trial") {
        return trial::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--guest-trial") {
        return guest_trial::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--hear-both") {
        return heard::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--tell-apart") {
        return apart::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--voices") {
        return voices::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--risks") {
        return risks::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--files") {
        return files::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--talk") {
        return talk::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--music") {
        return music::run();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--read") {
        return tour::read();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--look") {
        return tour::look();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--feed") {
        return tour::feed();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--search") {
        return tour::search();
    }
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--hear") {
        return tour::hear();
    }

    // What another agent starts to use the tools of Helios. It only passes messages on to the Helios that runs.
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        helios_mcp::relay_stdio(&helios_mcp::socket(&paths::run()), &helios_mcp::tools());
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--leave-login") {
        helios_mac::leave_login();
        return Ok(());
    }
    let is_quiet = std::env::args().any(|word| word == "--quiet");
    let Some(_only) = paths::only_one(&paths::support()) else {
        if !is_quiet {
            helios_mac::show_the_first();
        }
        return Ok(());
    };
    log::start(&paths::logs());
    let settings = Settings::open(&paths::support().join("settings.json"));
    let shelf = parts::shelf(&settings);
    let engines = parts::engines(&settings, shelf.keeper().clone());
    let thinker = shelf.thinker();
    let outside_search = parts::outside_search(&settings);
    let kept = settings.clone();
    let search = parts::search().with_outside(outside_search.clone());
    let known = engines.clone();
    let hands = parts::hands(&settings, search.clone(), helios_ui::App::remind);
    let reminders = hands.reminders();
    let keeps = hands.clone();
    let screen = parts::input()?;
    let arcade = parts::arcade(screen.clone());
    let habits = helios_agent::Habits::open(&paths::support().join("actions.json"));
    let learns = habits.clone();
    let net = helios_agent::Net::open(&paths::support().join("net.json"));
    let ties = net.clone();
    let shortcuts = helios_agent::Shortcuts::open(&paths::support().join("shortcuts.json"));
    let ways = shortcuts.clone();
    // What comes of the steps of a task, for the answer beside it.
    let progress = helios_agent::progress::Progress::default();
    let told = progress.clone();
    let traced = progress.clone();
    let system = parts::system(&settings)?;
    // A film is written down by the model of dictation, the same one, so that the user's choice counts for both.
    let ear = system.voice.as_ref().and_then(|voice| voice.dictation.as_ref()).map(|shelf| shelf.keeper().clone());
    // For other agents. It listens only while the switch of the settings is on.
    let bridge = std::sync::Arc::new(guests::Bridge::default());
    let server = guests::server(bridge.clone(), &paths::run());
    let others = server.clone();
    let mut stops_others = None;
    let remembered = guests::Remembered::default();
    let lent = remembered.clone();
    let looks_again = shelf.keeper().clone();
    let answers = |given: helios_ui::Given| {
        let arbiter = given.arbiter.clone();
        let screen = parts::screen(&kept, screen, &given.signal, given.approvals, given.arbiter, Some(given.cursor));
        // Escape and every other stop end what other agents do, until the user allows them again.
        let (signal, ends) = (given.signal.clone(), others.clone());
        stops_others = Some(given.signal.on_trip(move |_| ends.stop()));
        let (files, keys) = (helios_agent::answers::Hands::files(hands.as_ref()), kept.clone());
        let same_hands = hands.clone();
        let remembered = lent.clone();
        let lends = screen.clone();
        let mut answers = helios_agent::Answers::new(engines, hands, given.signal, kept)
            .with_screen(screen)
            .with_journal(paths::logs())
            .with_progress(told)
            .with_habits(learns)
            .with_net(ties)
            .with_shortcuts(ways)
            .with_arcade(arcade)
            .with_cinema(parts::cinema())
            .with_marks(given.marks)
            .with_plans();
        if let Some(ear) = ear {
            answers = answers.with_ears(std::sync::Arc::new(helios_mac::MacHears), ear, &arbiter);
        }
        if let Some(thinker) = thinker {
            answers = answers.with_thinker(thinker);
        }
        let answers = std::sync::Arc::new(answers);
        bridge.open(helios_agent::guests::Guests::new(helios_agent::guests::Parts {
            screen: lends,
            files,
            moments: Some(answers.clone()),
            hands: Some(same_hands),
            shows: given.guests,
            remembers: std::sync::Arc::new(remembered),
            is_ours: std::sync::Arc::new(move |combo| guests::is_ours(&keys, combo)),
            doubts: Some(std::sync::Arc::new(move |control, stop| helios_agent::doubt::has_doubts_for_a_guest(&looks_again, control, stop))),
        }));
        Some(std::sync::Arc::new(guests::GivesWay { tasks: answers, server: others, signal }) as _)
    };
    let beside = helios_agent::aside::Aside::new(shelf.keeper().clone(), settings.clone()).with_journal(paths::logs()).with_progress(progress);
    let app = helios_ui::App::new(system, settings, Some(shelf), Some(search), answers)?;
    app.connect_agents(std::rc::Rc::new(guests::Switch(server.clone(), remembered)));
    app.set_aside(beside);
    app.follow_steps(traced);
    app.follow_reminders(reminders);
    app.keep_talks_in(paths::logs());
    app.keep_actions(habits, net, shortcuts);
    app.keep_history(parts::history(), parts::computer(), parts::about(), paths::logs());
    app.connect_outside(known, outside_search);
    // Those of before. One whose time is over is told now, so the app has to be there.
    keeps.keep_reminders_in(&paths::support().join("reminders.json"));
    app.start(is_quiet);
    #[cfg(debug_assertions)]
    if from_file::FromFile::wanted().is_some() {
        // Once the models are there.
        let listens = app.clone();
        slint::Timer::single_shot(std::time::Duration::from_secs(15), move || listens.toggle_voice());
    }
    slint::run_event_loop_until_quit()?;
    // Takes the socket away and ends whatever another agent still has open.
    let _ = server.switch(false);
    drop(stops_others);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Helios does not run on this system yet.");
    std::process::exit(1);
}
