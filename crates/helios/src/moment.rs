//! `helios --moment MODEL FILM REPORT WISH…`: opens this film in the player that is set for it, and asks for one moment after the other, in the words
//! of a user. Writes what was answered, how long it took, and a picture of the player at the end. Debug builds only; start it with `open`, and keep the
//! hands off the mouse. Nothing else is pressed: every card is answered with no.
use helios_agent::{Answer, Answers, Approvals, NewTask, Phase, Runner};
use helios_core::{Arbiter, Settings, StopSignal, tunables};
use helios_mac::MacApps;
use helios_platform::{App, Apps, ScreenReader};
use std::{
    error::Error,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(model), Some(film), Some(report)) = (arguments.next(), arguments.next(), arguments.next()) else {
        return Err("helios --moment MODEL FILM REPORT WISH…".into());
    };
    let (film, report, wishes) = (PathBuf::from(film), PathBuf::from(report), arguments.collect::<Vec<_>>());
    let folder = report.parent().ok_or("no folder")?.to_path_buf();
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::KEEP_TALKS, &true)?;
    let shelf = crate::parts::shelf(&settings);
    shelf.choose(&model);
    let keeper = shelf.keeper().clone();
    keeper.model().ok_or("this model is not here")?;
    let input = crate::parts::input()?;
    let work = thread::spawn(move || {
        let mut lines = String::new();
        let _ = MacApps.open_file(&film);
        thread::sleep(Duration::from_secs(3));
        // Only in the player that really shows this film. Whatever else is in front belongs to the user.
        let shows = |app: &App| helios_mac::MacReader::default().document(app).and_then(|path| path.canonicalize().ok()) == film.canonicalize().ok();
        let Some(player) = MacApps.front().filter(shows) else {
            let _ = fs::write(&report, "the film is not in front\n");
            return;
        };
        lines += &format!("{} is in front\n", player.name);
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
                cards.reply(card.number, helios_agent::Reply::Words("No.".into()));
            });
        });
        let screen = crate::parts::screen(&settings, input.clone(), &signal, approvals, arbiter, None);
        let computer = Arc::new(helios_mac::MacComputer);
        let hands = Arc::new(helios_ui::AppHands::new(Arc::new(MacApps), computer, crate::parts::search(), settings.clone(), |_| ()));
        let answers =
            Answers::new(keeper.clone(), hands, signal.clone(), settings.clone()).with_screen(screen).with_journal(folder).with_cinema(crate::parts::cinema());
        for wish in &wishes {
            let (start, last) = (Instant::now(), Mutex::new(String::new()));
            let task = NewTask { starting_app: Some(player.clone()), ..NewTask::new(wish) };
            answers.run(task, signal.token(), &|phase: Phase| *last.lock().unwrap() = phase.text());
            lines += &format!("{:>5.1} s | {wish} | {}\n", start.elapsed().as_secs_f64(), last.into_inner().unwrap().replace('\n', " "));
            let _ = fs::write(&report, &lines);
            thread::sleep(Duration::from_secs(1));
        }
        keeper.end();
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    Ok(())
}
