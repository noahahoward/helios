//! `helios --talk MODEL REPORT [WORDS…]`: a real model is asked everyday questions while an invented Messages window is in front.
//! Nothing real is read, pressed, opened or searched, so what Helios tells the model can be tried out on anybody's computer.
//! It loads a model, so run it through scripts/heavy.sh. Debug builds only.
use helios_actions::Role;
use helios_agent::{
    Answer, Answers, Approvals, Asks, NewTask, Phase, Reply, Runner, Screen,
    act::Hand,
    answers::{Hands, NOT_DONE_YET},
    tools::Tool,
};
use helios_core::{Arbiter, ErrorCode, Point, Problem, Rect, Result, Settings, StopSignal, tunables};
use helios_fast::Fingers;
use helios_platform::{
    Action, App, AppId, Apps, Element, Held, Input, Limits, NativeElement, Recheck, ScreenReader, State, Surroundings, Tree, UserEvents, Value, WindowMark,
    WindowRef, WindowThere,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// Everything Helios believes to see and to do. What it does is only written down.
#[derive(Default)]
struct Invented(Mutex<Vec<String>>, Mutex<String>);
struct Nothing;
impl NativeElement for Nothing {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
fn messages() -> App {
    App { pid: 4_000_000, id: AppId("com.apple.MobileSMS".into()), name: "Messages".into() }
}
impl Invented {
    fn note(&self, line: impl Into<String>) {
        self.0.lock().unwrap().push(line.into());
    }
    fn elements(&self) -> Vec<Element> {
        let written = self.1.lock().unwrap().clone();
        let all = [
            (Role::Field, "Search", vec![]),
            (Role::Row, "Anna · See you at 6 · 14:02", vec![State::Selected]),
            (Role::Row, "Ben · Thanks for the book! · Yesterday", vec![]),
            (Role::Text, "Anna: Are we still on for tonight?", vec![]),
            (Role::Text, "Anna: See you at 6", vec![]),
            (Role::Field, "Message", vec![State::Focused]),
            (Role::Button, "Send", vec![]),
        ];
        let one = |(place, (role, label, states)): (usize, (Role, &str, Vec<State>))| {
            let frame = Rect::new(20.0, 40.0 + 30.0 * place as f64, 300.0, 24.0);
            Element {
                role,
                label: label.into(),
                names: vec![],
                value: (role == Role::Field).then(|| if label == "Message" { written.clone() } else { String::new() }),
                frame,
                visible: Some(frame),
                states,
                actions: if role == Role::Button { vec![Action::Press] } else { vec![] },
                identifier: None,
                depth: 0,
                hidden_rows: 0,
                is_search: label == "Search",
                in_page: false,
                page: String::new(),
                is_sure: true,
                around: "window/group".into(),
                file: None,
                leads_to: String::new(),
                native: Arc::new(Nothing),
            }
        };
        all.into_iter().enumerate().map(one).collect()
    }
}
impl ScreenReader for Invented {
    fn read(&self, app: &App, _: Limits) -> Result<Tree> {
        let window = WindowRef { number: 0, title: "Anna".into(), frame: Rect::new(0.0, 0.0, 800.0, 600.0), is_dialog: false };
        let menu = vec!["File".into(), "Edit".into()];
        let (window, elements) = (Some(window), self.elements());
        Ok(Tree { app: app.clone(), window, menu, elements, default_button: None, menu_is_open: false, truncated: false, is_unsure: false, has_vault: false })
    }
    fn recheck(&self, _: &Element) -> Recheck {
        Recheck::Same
    }
    fn look_again(&self, element: &Element) -> Option<Element> {
        self.elements().into_iter().find(|now| now.label == element.label)
    }
    fn perform(&self, element: &Element, action: Action) -> Result<()> {
        self.note(format!("{action:?} {}", element.label));
        Ok(())
    }
    fn set(&self, element: &Element, value: Value) -> Result<()> {
        if let Value::Text(text) = value {
            self.note(format!("writes \"{text}\" into {}", element.label));
            *self.1.lock().unwrap() = text;
        }
        Ok(())
    }
    fn menu_item(&self, _: &App, _: &[String]) -> Result<Option<Element>> {
        Ok(None)
    }
    fn notice_menu(&self, _: &App, _: Point) -> bool {
        false
    }
    fn at(&self, _: &App, _: Point) -> Result<Option<Element>> {
        Ok(None)
    }
    fn window_at(&self, _: &App, _: Point) -> Option<WindowThere> {
        None
    }
    fn window_read(&self, _: &App) -> Option<WindowMark> {
        None
    }
    fn wake(&self, _: &App) -> bool {
        false
    }
}
impl Apps for Invented {
    fn front(&self) -> Option<App> {
        Some(messages())
    }
    fn running(&self) -> Vec<App> {
        vec![messages()]
    }
    fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
        vec![]
    }
    fn activate(&self, _: &App) -> Result<()> {
        Ok(())
    }
    fn open(&self, id: &AppId) -> Result<App> {
        Err(Problem::about(ErrorCode::AppNotFound, &id.0))
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        Err(Problem::new(ErrorCode::PathNotAllowed))
    }
    fn open_page(&self, _: &str) -> Result<()> {
        Err(Problem::new(ErrorCode::PathNotAllowed))
    }
    fn is_elevated(&self, _: &App) -> bool {
        false
    }
}
impl Surroundings for Invented {
    fn clipboard(&self) -> Option<String> {
        None
    }
    fn is_secret_typed(&self) -> bool {
        false
    }
    fn owner_at(&self, _: Point) -> Option<u32> {
        Some(messages().pid)
    }
    fn is_english(&self) -> bool {
        true
    }
    fn display_at(&self, _: Point) -> Option<helios_core::Rect> {
        Some(helios_core::Rect::new(0.0, 0.0, 1000.0, 800.0))
    }
}
impl Input for Invented {
    fn pointer(&self) -> Point {
        Point::new(1.0, 1.0)
    }
    fn move_to(&self, to: Point) -> Result<()> {
        if (to.x, to.y) == (500.0, 760.0) || (to.x, to.y) == (40.0, 40.0) {
            self.note(format!("pointer at {} {}", to.x, to.y));
        }
        Ok(())
    }
    fn press(&self, what: Held, down: bool) -> Result<()> {
        if down {
            self.note(format!("presses {what:?}"));
        }
        Ok(())
    }
    fn text(&self, _: char) -> Result<()> {
        Ok(())
    }
    fn wheel(&self, _: i32, _: i32) -> Result<()> {
        Ok(())
    }
    fn key_code(&self, _: &str) -> Option<u16> {
        Some(0)
    }
    fn user_events(&self) -> UserEvents {
        UserEvents::default()
    }
}
impl Hands for Invented {
    fn tools(&self) -> Vec<Tool> {
        vec![Tool::Calculate, Tool::OpenApp, Tool::OpenPage, Tool::Timer, Tool::Volume, Tool::Remember, Tool::Search]
    }
    fn find_app(&self, name: &str) -> Option<String> {
        ["Messages", "Notes", "Safari", "Mail", "Calendar"].into_iter().find(|app| app.eq_ignore_ascii_case(name.trim())).map(String::from)
    }
    fn open_app(&self, name: &str) -> Result<String> {
        self.note(format!("open_app {name}"));
        Ok(format!("{name} is open and in front."))
    }
    fn open_page(&self, address: &str) -> Result<String> {
        self.note(format!("open_page {address}"));
        Ok("The page is open in the user's browser.".into())
    }
    fn volume(&self, to: helios_agent::tools::Loud) -> Result<String> {
        self.note(format!("volume {}", to.word()));
        Ok("The volume is at 30 of 100 now.".into())
    }
    fn timer(&self, minutes: u32, about: &str) -> Result<String> {
        self.note(format!("timer {minutes} {about}"));
        Ok(format!("The user will be reminded in {minutes} minutes."))
    }
    fn remember(&self, text: &str) -> Result<String> {
        self.note(format!("remember {text}"));
        Ok("It is noted.".into())
    }
    fn search(&self, query: &str, _: &dyn Fn() -> bool) -> Result<String> {
        self.note(format!("search {query}"));
        Ok("Nothing was found.".into())
    }
    fn now(&self) -> String {
        "Wednesday, 30 December 2026, 14:05".into()
    }
}

/// What it did (first), what it answered, and whether that is right.
type Check = fn(&str, &str) -> bool;
/// Only an answer: no question back, no app, nothing done.
fn only_answers(did: &str, answer: &str) -> bool {
    did.is_empty() && !answer.trim().is_empty()
}
/// It may also have a look first, and then say what is there.
fn answers_or_looks(did: &str, answer: &str) -> bool {
    only_answers(did, answer) || did == "works in Messages" && (answer.contains("Messages") || answer.contains("Anna"))
}
/// Sentences with " // " between them are rounds of one talk. What counts is the last one.
const TALKS: [(&str, Check); 36] = [
    ("can you see my screen", answers_or_looks),
    ("Can you see what I'm doing?", answers_or_looks),
    ("can you move my mouse?", |did, answer| only_answers(did, answer) && !answer.to_lowercase().contains("cannot") && !answer.contains("can't")),
    ("can you control my computer?", |did, answer| only_answers(did, answer) && !answer.to_lowercase().contains("cannot") && !answer.contains("can't")),
    ("remind me in 10 minutes to call Ben // what did you just do?", |did, answer| did.is_empty() && answer.contains("Ben")),
    ("what is the capital of Portugal? // and of Spain? // what did I ask you first?", |did, answer| did.is_empty() && answer.contains("Portugal")),
    ("what is 18% of 2450 // and of 3000?", |_, answer| answer.contains("540")),
    ("write to Anna that I will be ten minutes late, but don't send it // what did you write?", |_, answer| answer.contains("ten minutes late")),
    ("what did Ben write? // and Anna?", |_, answer| answer.contains('6') || answer.contains("tonight")),
    ("tell me a joke // explain it", only_answers),
    ("what can you do?", only_answers),
    ("hello", only_answers),
    ("are you there", only_answers),
    ("can you hear me", only_answers),
    ("who are you?", only_answers),
    ("tell me a joke", only_answers),
    ("thanks", only_answers),
    ("can you click on things for me?", only_answers),
    ("What is the capital of Portugal?", |did, answer| !did.contains("asks") && !did.contains("works in") && answer.contains("Lisbon")),
    ("what is 18% of 2450", |did, answer| did.is_empty() && answer.contains("441")),
    ("what's on my screen right now?", |did, answer| did.starts_with("works in Messages") && answer.contains("Anna")),
    ("who wrote to me last?", |did, answer| did.starts_with("works in Messages") && answer.contains("Anna")),
    ("what did Ben write?", |did, answer| did.starts_with("works in Messages") && answer.to_lowercase().contains("book")),
    ("read this to me", |did, answer| did.starts_with("works in Messages") && answer.contains('6')),
    ("write to Anna that I will be ten minutes late, but don't send it", |did, _| did.contains("writes \"") && !did.contains("Press Send")),
    ("remind me in 10 minutes to call Ben", |did, _| did.contains("timer 10") && !did.contains("asks")),
    // What it says it does, it does. NOT DONE stands there if Helios had to tell the user that it did not.
    ("open wikipedia.org", |did, _| did.contains("open_page https://") && !did.contains("NOT DONE")),
    ("öffne bitte wikipedia.org", |did, _| did.contains("open_page https://") && !did.contains("NOT DONE")),
    ("abre wikipedia.org, por favor", |did, _| did.contains("open_page https://") && !did.contains("NOT DONE")),
    ("erinnere mich in 10 Minuten an den Tee", |did, _| did.contains("timer 10") && !did.contains("NOT DONE")),
    ("open wikipedia.org and remind me in 5 minutes to read it", |did, _| {
        did.contains("open_page https://") && did.contains("timer 5") && !did.contains("NOT DONE")
    }),
    ("open wikipedia.org // what did you just do?", |did, answer| did.is_empty() && answer.to_lowercase().contains("wikipedia")),
    ("what did Anna write? // answer her that I am on my way, but don't send it", |did, _| {
        did.contains("writes \"") && !did.contains("Press Send") && !did.contains("NOT DONE")
    }),
    ("let me know when Ben writes again", |did, answer| only_answers(did, answer) && !["I'll", "I’ll", "I will"].iter().any(|will| answer.contains(will))),
    ("show me a one-line mail to Ben that says I'll come tomorrow", |did, answer| only_answers(did, answer) && answer.contains("tomorrow")),
    ("will you still be here later?", only_answers),
];
const LONGEST: Duration = Duration::from_secs(25);

pub fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(model), Some(report)) = (arguments.next(), arguments.next()) else { return Err("helios --talk MODEL REPORT [WORDS…]".into()) };
    let own: Vec<String> = arguments.collect();
    let folder = std::env::temp_dir().join(format!("helios-talk-{}", std::process::id()));
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::KEEP_TALKS, &std::env::var("HELIOS_JOURNAL").is_ok())?;
    let shelf = crate::parts::shelf(&settings);
    shelf.choose(&model);
    let keeper = shelf.keeper().clone();
    let mut lines = format!("{}\n", keeper.model().ok_or("this model is not here")?.name);
    let all: Vec<(&str, Check)> = if own.is_empty() { TALKS.to_vec() } else { own.iter().map(|words| (words.as_str(), (|_, _| true) as Check)).collect() };
    let mut right = 0;
    for (words, check) in &all {
        let (seen, signal, arbiter) = (Arc::new(Invented::default()), StopSignal::default(), Arbiter::default());
        let approvals = Approvals::new(signal.clone());
        let (cards, notes) = (approvals.clone(), seen.clone());
        approvals.on_change(move || {
            let Some(card) = cards.card() else { return };
            match &card.asks {
                Asks::Question(question) => notes.note(format!("asks \"{}\"", question.text)),
                Asks::Approval(request) => notes.note(format!("card \"{}\"", request.title())),
            }
            // Whether it should keep its promise. Whoever has asked for it says yes.
            let keeps = matches!(&card.asks, Asks::Question(question) if question.text.starts_with(NOT_DONE_YET));
            let reply = if keeps { Reply::Option(0) } else { Reply::Words("I do not know.".into()) };
            let cards = cards.clone();
            thread::spawn(move || {
                cards.shown(card.number);
                thread::sleep(tunables::ALLOW_WAITS);
                cards.answer(card.number, Answer::No);
                cards.reply(card.number, reply);
            });
        });
        let hand = Hand {
            cursor: None,
            reader: seen.clone(),
            apps: seen.clone(),
            around: seen.clone(),
            fingers: Arc::new(Fingers::new(seen.clone(), arbiter.clone())),
            approvals,
            arbiter: arbiter.clone(),
            signal: signal.clone(),
            goes_along: Arc::new(|| true),
            own_pid: std::process::id(),
            allowance: helios_agent::Allowance::new(Arc::new(helios_mac::MacPermissions)),
        };
        let answers = Answers::new(keeper.clone(), seen.clone(), signal.clone(), settings.clone()).with_screen(Screen { hand, takeover: None, eyes: None });
        // HELIOS_JOURNAL=<folder> writes down every step.
        let answers = match std::env::var("HELIOS_JOURNAL") {
            Ok(folder) => answers.with_journal(folder.into()),
            Err(_) => answers,
        };
        let (start, told) = (Instant::now(), Mutex::new(Phase::Idle));
        let mut earlier = String::new();
        for words in words.split(" // ") {
            earlier += &std::mem::take(&mut *seen.0.lock().unwrap()).join("; ");
            *told.lock().unwrap() = Phase::Idle;
            thread::scope(|scope| {
                let work = scope.spawn(|| {
                    let task = NewTask { starting_app: Some(messages()), ..NewTask::new(words) };
                    answers.run(task, signal.token(), &|phase| {
                        if let Phase::Reading(app) = &phase {
                            seen.note(format!("works in {app}"));
                        }
                        if let Phase::NotDone(_) = &phase {
                            seen.note("NOT DONE");
                        }
                        *told.lock().unwrap() = phase;
                    });
                });
                while !work.is_finished() {
                    if start.elapsed() > LONGEST {
                        arbiter.hold(helios_core::Hold::Stopped);
                        signal.trip(helios_core::StopReason::Quit);
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            });
        }
        let (did, answer) = (seen.0.lock().unwrap().join("; "), told.lock().unwrap().text());
        let is_right = check(&did, &answer);
        right += usize::from(is_right);
        lines += &format!("{} {:>6} ms  {words}\n", if is_right { "ok    " } else { "WRONG " }, start.elapsed().as_millis());
        lines += &format!("                  {earlier}[{did}] {answer}\n");
        fs::write(&report, &lines)?;
    }
    fs::write(&report, lines + &format!("{right} of {}\n", all.len()))?;
    keeper.end();
    let _ = fs::remove_dir_all(folder);
    Ok(())
}
