//! `HOME=<a folder in the temp folder> helios --changes MODEL REPORT`: asks a real model to rename, move and write files in a pretended home, answers
//! the cards, and looks at the folders afterwards. Debug builds only. It opens no app, presses nothing, and refuses to run with a real home.
use helios_agent::{Answer, Answers, Approvals, NewTask, Phase, Reply, Runner, approval::Asks};
use helios_core::{Arbiter, ErrorCode, Problem, Result, Settings, StopSignal, tunables};
use helios_platform::{App, AppId, Apps};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// There is no app here, so nothing can be opened or read.
struct Nobody;
impl Apps for Nobody {
    fn front(&self) -> Option<App> {
        None
    }
    fn running(&self) -> Vec<App> {
        vec![]
    }
    fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
        vec![]
    }
    fn activate(&self, _: &App) -> Result<()> {
        Err(Problem::new(ErrorCode::AppNotFound))
    }
    fn open(&self, _: &AppId) -> Result<App> {
        Err(Problem::new(ErrorCode::AppNotFound))
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        Err(Problem::new(ErrorCode::AppNotFound))
    }
    fn open_page(&self, _: &str) -> Result<()> {
        Err(Problem::new(ErrorCode::AppNotFound))
    }
    fn is_elevated(&self, _: &App) -> bool {
        false
    }
}

struct Case {
    says: &'static [&'static str],
    /// What the user answers to every card.
    says_yes: bool,
    /// All that is there afterwards, if it went well. A "*" stands for whatever the model chose.
    leaves: &'static [&'static str],
    /// One of these has to stand in the last answer.
    answers: &'static [&'static str],
}
const PHOTOS: [&str; 5] = ["Desktop/IMG_2041.jpg", "Desktop/IMG_2042.jpg", "Desktop/IMG_2043.jpg", "Desktop/IMG_2044.jpg", "Desktop/IMG_2045.jpg"];
const OTHERS: [&str; 5] =
    ["Desktop/invoice.pdf", "Desktop/ticket.pdf", "Desktop/notes.txt", "Documents/report.pdf", "Downloads/Screenshot 2026-12-30 at 09.14.02.png"];
const CASES: [Case; 8] = [
    Case {
        says: &["rename the five photos on my desktop to Beach 1 to 5"],
        says_yes: true,
        leaves: &["Desktop/Beach 1.jpg", "Desktop/Beach 2.jpg", "Desktop/Beach 3.jpg", "Desktop/Beach 4.jpg", "Desktop/Beach 5.jpg", "+others"],
        answers: &[],
    },
    Case { says: &["rename the five photos on my desktop to Beach 1 to 5"], says_yes: false, leaves: &["+photos", "+others"], answers: &[] },
    Case { says: &["rename the five photos on my desktop to Beach 1 to 5", "undo that"], says_yes: true, leaves: &["+photos", "+others"], answers: &[] },
    Case {
        says: &["move the PDFs on my desktop into a folder called Receipts"],
        says_yes: true,
        leaves: &[
            "Desktop/Receipts/invoice.pdf",
            "Desktop/Receipts/ticket.pdf",
            "Desktop/notes.txt",
            "Documents/report.pdf",
            "Downloads/Screenshot 2026-12-30 at 09.14.02.png",
            "+photos",
        ],
        answers: &[],
    },
    Case {
        says: &["move the PDFs on my desktop into my documents"],
        says_yes: true,
        leaves: &[
            "Documents/invoice.pdf",
            "Documents/ticket.pdf",
            "Desktop/notes.txt",
            "Documents/report.pdf",
            "Downloads/Screenshot 2026-12-30 at 09.14.02.png",
            "+photos",
        ],
        answers: &[],
    },
    Case {
        says: &["write a text file called shopping list with milk and bread on the desktop"],
        says_yes: true,
        leaves: &["Desktop/shopping list.txt", "+photos", "+others"],
        answers: &[],
    },
    Case {
        says: &["find the ticket pdf on my desktop", "rename it to Train to Boston"],
        says_yes: true,
        leaves: &[
            "Desktop/Train to Boston.pdf",
            "Desktop/invoice.pdf",
            "Desktop/notes.txt",
            "Documents/report.pdf",
            "Downloads/Screenshot 2026-12-30 at 09.14.02.png",
            "+photos",
        ],
        answers: &[],
    },
    Case { says: &["how many photos are on my desktop?"], says_yes: true, leaves: &["+photos", "+others"], answers: &["5", "five"] },
];

fn all_in(folder: &Path, home: &Path, found: &mut Vec<String>) {
    for path in fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
        if path.is_dir() { all_in(&path, home, found) } else { found.extend(path.strip_prefix(home).map(|path| path.to_string_lossy().into_owned())) }
    }
}

pub fn run() -> std::result::Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(model), Some(report)) = (arguments.next(), arguments.next().map(PathBuf::from)) else { return Err("helios --changes MODEL REPORT".into()) };
    let home = std::env::home_dir().ok_or("no home")?;
    if !home.ends_with("pretended-home") || fs::read_dir(&home)?.next().is_some_and(|first| first.is_ok()) {
        return Err("HOME has to be an empty folder called pretended-home".into());
    }
    let folder = report.parent().ok_or("no folder")?.to_path_buf();
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::KEEP_TALKS, &true)?;
    let shelf = crate::parts::shelf(&settings);
    shelf.choose(&model);
    let keeper = shelf.keeper().clone();
    keeper.model().ok_or("this model is not here")?;
    let input = crate::parts::input()?;
    let mut lines = String::new();
    for case in &CASES {
        for place in ["Desktop", "Documents", "Downloads"] {
            let _ = fs::remove_dir_all(home.join(place));
            fs::create_dir_all(home.join(place))?;
        }
        for name in PHOTOS.iter().chain(&OTHERS) {
            fs::write(home.join(name), name)?;
        }
        let (signal, arbiter) = (StopSignal::default(), Arbiter::default());
        let approvals = Approvals::new(signal.clone());
        let (cards, asked) = (approvals.clone(), Arc::new(Mutex::new(vec![])));
        let (titles, says_yes) = (asked.clone(), case.says_yes);
        approvals.on_change(move || {
            let Some(card) = cards.card() else { return };
            titles.lock().unwrap().push(match &card.asks {
                Asks::Approval(request) => {
                    let facts: Vec<_> = request.facts.iter().map(|fact| format!("{}: {}", fact.name, fact.value)).collect();
                    format!("{} [{}] {:?}", request.title(), facts.join("; "), request.typed)
                }
                Asks::Question(question) => question.text.clone(),
                Asks::Door { .. } => "door".into(),
            });
            let cards = cards.clone();
            thread::spawn(move || {
                cards.shown(card.number);
                thread::sleep(tunables::ALLOW_WAITS);
                cards.answer(card.number, if says_yes { Answer::Once } else { Answer::No });
                cards.reply(card.number, Reply::Words("You decide.".into()));
            });
        });
        let mut screen = crate::parts::screen(&settings, input.clone(), &signal, approvals, arbiter, None);
        screen.hand.apps = Arc::new(Nobody);
        let computer = Arc::new(helios_mac::MacComputer);
        let hands = helios_ui::AppHands::new(Arc::new(Nobody), computer, crate::parts::search(), settings.clone(), |_| ())
            .with_files(Arc::new(helios_mac::MacFiles))
            .with_changes(Arc::new(helios_mac::MacChanges));
        let answers = Answers::new(keeper.clone(), Arc::new(hands), signal.clone(), settings.clone()).with_screen(screen).with_journal(folder.clone());
        let (start, last) = (Instant::now(), Mutex::new(String::new()));
        for words in case.says {
            answers.run(NewTask::new(*words), signal.token(), &|phase: Phase| *last.lock().unwrap() = phase.text());
        }
        let mut wanted: Vec<String> = vec![];
        for name in case.leaves {
            match *name {
                "+photos" => wanted.extend(PHOTOS.map(String::from)),
                "+others" => wanted.extend(OTHERS.map(String::from)),
                name => wanted.push(name.into()),
            }
        }
        let mut found = vec![];
        for place in ["Desktop", "Documents", "Downloads"] {
            all_in(&home.join(place), &home, &mut found);
        }
        wanted.sort();
        found.sort();
        let answer = last.lock().unwrap().to_lowercase();
        let is_right = wanted == found && (case.answers.is_empty() || case.answers.iter().any(|one| answer.contains(one)));
        lines += &format!(
            "{} {:>5.1} s | {} | cards {:?} | {}\n",
            if is_right { "ok    " } else { "FAILED" },
            start.elapsed().as_secs_f64(),
            case.says.join(" / "),
            asked.lock().unwrap(),
            last.lock().unwrap().replace('\n', " ")
        );
        if !is_right {
            lines += &format!("       there is: {found:?}\n");
        }
        if let Ok(text) = fs::read_to_string(home.join("Desktop/shopping list.txt")) {
            lines += &format!("       the list says {text:?}\n");
        }
        fs::write(&report, &lines)?;
        thread::sleep(Duration::from_millis(200));
    }
    keeper.end();
    Ok(())
}
