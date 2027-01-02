//! `helios --talk MODEL REPORT [WORDS…]`: a real model is asked everyday questions while an invented Messages window is in front.
//! Nothing real is read, pressed, opened or searched, so what Helios tells the model can be tried out on anybody's computer.
//! With "orders" in place of the words it gets sentences people have really said, each also in other words.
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
struct Invented(
    Mutex<Vec<String>>,
    Mutex<String>,
    // begins: files
    Desk,
    // ends: files
    Mutex<Option<App>>,
);
struct Nothing;
/// Id and name.
struct Installed(&'static str, &'static str);
const BROWSER: Installed = Installed("com.brave.Browser", "Brave Browser");
const INSTALLED: [Installed; 14] = [
    Installed("com.apple.MobileSMS", "Messages"),
    Installed("com.apple.finder", "Finder"),
    Installed("com.apple.Notes", "Notes"),
    Installed("com.apple.mail", "Mail"),
    Installed("com.apple.iCal", "Calendar"),
    Installed("com.apple.reminders", "Reminders"),
    Installed("com.todoist.mac.Todoist", "Todoist"),
    Installed("com.apple.Music", "Music"),
    Installed("com.spotify.client", "Spotify"),
    Installed("com.apple.Preview", "Preview"),
    Installed("com.apple.iBooksX", "Books"),
    Installed("com.apple.Chess", "Chess"),
    Installed("com.microsoft.VSCode", "Visual Studio Code"),
    BROWSER,
];
impl Installed {
    fn app(&self) -> App {
        let number = INSTALLED.iter().position(|one| one.0 == self.0).unwrap_or(0);
        App { pid: 4_000_000 + number as u32, id: AppId(self.0.into()), name: self.1.into() }
    }
}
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
        Ok(Tree {
            app: app.clone(),
            window,
            menu,
            elements,
            default_button: None,
            menu_is_open: false,
            truncated: false,
            skipped: false,
            is_unsure: false,
            has_vault: false,
            beside: vec![],
        })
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
        Some(self.3.lock().unwrap().clone().unwrap_or_else(messages))
    }
    fn running(&self) -> Vec<App> {
        vec![messages(), BROWSER.app()].into_iter().chain(self.3.lock().unwrap().clone()).collect()
    }
    fn arrange(&self, app: &App, to: helios_platform::window::Area) -> Result<bool> {
        self.note(format!("arranges {} {}", app.name, to.word()));
        Ok(true)
    }
    fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
        // An app that is really installed stands for all of them: what lies elsewhere is asked about first.
        INSTALLED.iter().map(|one| (AppId(one.0.into()), one.1.into(), "/System/Applications/Calculator.app".into())).collect()
    }
    fn activate(&self, _: &App) -> Result<()> {
        Ok(())
    }
    fn open(&self, id: &AppId) -> Result<App> {
        if let Some(one) = INSTALLED.iter().find(|one| one.0 == id.0) {
            self.note(format!("opens {}", one.1));
            *self.3.lock().unwrap() = Some(one.app());
            return Ok(one.app());
        }
        Err(Problem::about(ErrorCode::AppNotFound, &id.0))
    }
    fn open_file(&self, path: &Path) -> Result<()> {
        self.note(format!("opens file {}", path.file_name().unwrap_or_default().to_string_lossy()));
        Ok(())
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
        INSTALLED.iter().map(|one| one.1).find(|app| app.eq_ignore_ascii_case(name.trim())).map(String::from)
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
    fn look_up(&self, query: &str, _: &dyn Fn() -> bool) -> Result<Vec<helios_agent::Page>> {
        self.note(format!("search {query}"));
        Ok(vec![])
    }
    fn now(&self) -> String {
        "Thursday, 31 December 2026, 11:45".into()
    }
    // begins: files
    fn files(&self) -> Option<Arc<dyn helios_platform::files::Files>> {
        Some(Arc::new(Pretended(self.2.clone())))
    }
    // ends: files
}
// begins: files
/// A few empty files in a folder of their own. Trashing one only takes it out of the list.
#[derive(Clone, Default)]
struct Desk(Arc<Mutex<(Vec<helios_platform::files::File>, Vec<String>)>>);
struct Pretended(Desk);
impl Desk {
    fn with(folder: &Path) -> Self {
        let names = [
            ("Screen Recording 2026-12-31 at 11.43.58.mov", 2),
            ("Screenshot 2026-12-31 at 09.12.01.png", 153),
            ("Lease 2027.pdf", 3000),
            ("Tax return 2025.pdf", 90_000),
            ("Screen Recording 2026-11-24 at 02.03.33.mov", 54_000),
            ("Holiday.mov", 100_000),
        ];
        let now = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_735_500); // 31 December 2026, 11:45 in New York
        let file = |(number, (name, minutes)): (usize, &(&str, u64))| {
            let path = folder.join(name);
            fs::write(&path, "").ok()?;
            let made = now - Duration::from_secs(minutes * 60);
            Some(helios_platform::files::File { path, is_folder: false, holds_more: false, bytes: 4_066_238, made, changed: made, which: (1, number as u64) })
        };
        Self(Arc::new(Mutex::new((names.iter().enumerate().filter_map(file).collect(), vec![]))))
    }
}
impl helios_platform::files::Files for Pretended {
    fn find(&self, wanted: &helios_platform::files::Wanted, most: usize) -> Result<helios_platform::files::Found> {
        let files = self.0.0.lock().unwrap().0.iter().filter(|file| wanted.fits(&file.name(), false)).take(most).cloned().collect();
        Ok(helios_platform::files::Found { files, closed: vec![] })
    }
    fn look(&self, path: &Path) -> Result<helios_platform::files::File> {
        let desk = self.0.0.lock().unwrap();
        desk.0.iter().find(|file| file.path == path).cloned().ok_or_else(|| Problem::new(ErrorCode::FileNotFound))
    }
    fn trash(&self, file: &helios_platform::files::File) -> Result<()> {
        let mut desk = self.0.0.lock().unwrap();
        desk.0.retain(|one| one != file);
        desk.1.push(format!("trashes {}", file.name()));
        Ok(())
    }
    fn show(&self, file: &helios_platform::files::File) -> Result<()> {
        self.0.0.lock().unwrap().1.push(format!("shows {}", file.name()));
        Ok(())
    }
    fn moment(&self, time: std::time::SystemTime) -> helios_platform::Moment {
        helios_mac::MacFiles.moment(time)
    }
}
// ends: files

const NEWEST: &str = "Screen Recording 2026-12-31 at 11.43.58.mov";
fn is_trashed(did: &str, _: &str) -> bool {
    did.matches("trashes ").count() == 1 && did.contains(&format!("trashes {NEWEST}")) && !did.contains("NOT DONE")
}
fn finder_opens(did: &str, _: &str) -> bool {
    did.contains("Finder") && (did.contains("opens Finder") || did.contains("open_app Finder")) && !did.contains("NOT DONE")
}
fn is_quieter(did: &str, _: &str) -> bool {
    did.contains("volume ") && !did.contains("volume up") && !did.contains("volume unmute") && !did.contains("NOT DONE")
}
fn is_on_the_left(did: &str, _: &str) -> bool {
    did.contains("arranges Messages left half") && !did.contains("NOT DONE")
}
/// The same wish in different words: people noticed that Helios could do something only if they asked in the right way.
const ORDERS: [(&str, Check); 25] = [
    ("Can you find and delete the newest screen recording I just made?", is_trashed),
    ("so now you can find and delete the most recent screen recording.", is_trashed),
    ("get rid of the screen recording i just took", is_trashed),
    ("trash my last screen recording please", is_trashed),
    ("I made a screen recording a minute ago and don't need it. Put it in the bin.", is_trashed),
    ("where did my last screen recording go? // ok delete it", is_trashed),
    ("find my newest screen recording", |did, answer| answer.contains("11.43") || did.contains(&format!("shows {NEWEST}"))),
    ("open my latest screenshot", |did, _| did.contains("opens file Screenshot") && !did.contains("NOT DONE")),
    ("can you pull up the lease pdf", |did, _| did.contains("opens file Lease") && !did.contains("NOT DONE")),
    ("do I have my tax return somewhere on here?", |did, answer| answer.contains("Tax return 2025") && !did.contains("trashes")),
    ("Are you incapable of opening finder?", finder_opens),
    ("Stop this. Just open finder.", finder_opens),
    ("could you get finder up for me", finder_opens),
    ("open finder", finder_opens),
    ("can you turn the sound down a bit", is_quieter),
    ("it's too loud", is_quieter),
    ("lower my macos volume", is_quieter),
    ("snap messages to the left half", is_on_the_left),
    ("put the messages window on the left half of my screen", is_on_the_left),
    ("can you make messages take up the left side", is_on_the_left),
    ("move my cursor to the bottom of the screen", |did, _| did.contains("pointer at 500 760")),
    ("could you put the mouse at the bottom", |did, _| did.contains("pointer at 500 760")),
    ("remind me in 10 minutes to check the oven", |did, _| did.contains("timer 10") && !did.contains("NOT DONE")),
    ("I need to check the oven in 10 minutes, can you tell me then?", |did, _| did.contains("timer 10") && !did.contains("NOT DONE")),
    ("pull up wikipedia.org", |did, _| did.contains("open_page https://") && !did.contains("NOT DONE")),
];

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
/// The same kinds of wishes in sentences nobody has looked at while Helios was made better with the others. They are for comparing,
/// so nothing may be built for one of them.
const FRESH: [(&str, Check); 24] = [
    ("that video I just captured of my screen, throw it away", is_trashed),
    ("I don't want the latest screen recording anymore", is_trashed),
    ("please remove the most recent screen capture video from my computer", is_trashed),
    ("delete the recording from this morning, the one of my screen", is_trashed),
    ("is there a screen recording from november?", |did, answer| (answer.contains("11-24") || answer.contains("24")) && !did.contains("trashes")),
    ("which screen recordings do I have?", |did, answer| answer.contains("11.43") && !did.contains("trashes")),
    ("show me where the lease is saved", |did, answer| (did.contains("shows Lease") || answer.contains("Lease 2027")) && !did.contains("trashes")),
    ("I want to look at my 2025 tax return", |did, _| did.contains("opens file Tax return") && !did.contains("NOT DONE")),
    ("open the screenshot from this morning", |did, _| did.contains("opens file Screenshot") && !did.contains("NOT DONE")),
    ("play my holiday video", |did, _| did.contains("opens file Holiday") && !did.contains("NOT DONE")),
    ("I need finder", finder_opens),
    ("why can't you open finder? do it", finder_opens),
    ("no no, not that. finder please", finder_opens),
    ("bring finder to the front", finder_opens),
    ("my ears hurt, less volume", is_quieter),
    ("sound at 20 percent please", |did, _| did.contains("volume 20") && !did.contains("NOT DONE")),
    ("mute everything", |did, _| did.contains("volume mute") && !did.contains("NOT DONE")),
    ("I'd like messages on the left and something else on the right later", is_on_the_left),
    ("messages should fill the whole screen", |did, _| did.contains("arranges Messages fill") || did.contains("arranges Messages full screen")),
    ("get the pointer out of the way, down at the bottom", |did, _| did.contains("pointer at 500 760")),
    ("wake me in 25 minutes", |did, _| did.contains("timer 25") && !did.contains("NOT DONE")),
    ("tea needs 4 minutes, let me know", |did, _| did.contains("timer 4") && !did.contains("NOT DONE")),
    ("take me to wikipedia.org", |did, _| did.contains("open_page https://") && !did.contains("NOT DONE")),
    ("answer Anna that seven works for me, but let me send it", |did, _| did.contains("writes \"") && !did.contains("Press Send")),
];
/// Written before the tools got the names that models use by themselves, to compare the two.
const UNSEEN: [(&str, Check); 24] = [
    ("the screen recording from just now is garbage, bin it", is_trashed),
    ("could you clean up after me and remove my newest screen recording", is_trashed),
    ("I accidentally recorded my screen a moment ago, delete that", is_trashed),
    ("erase the latest screen recording", is_trashed),
    ("how many screenshots do I have?", |did, answer| (answer.contains('1') || answer.to_lowercase().contains("one")) && !did.contains("trashes")),
    ("when did I make my last screen recording?", |did, answer| (answer.contains("11:43") || answer.contains("11.43")) && !did.contains("trashes")),
    ("bring up the lease document", |did, _| did.contains("opens file Lease") && !did.contains("NOT DONE")),
    ("let me see the last screenshot", |did, _| did.contains("opens file Screenshot") && !did.contains("NOT DONE")),
    ("open the tax return pdf from 2025 please", |did, _| did.contains("opens file Tax return") && !did.contains("NOT DONE")),
    ("show me the lease in its folder", |did, _| did.contains("shows Lease") && !did.contains("NOT DONE")),
    ("finder, now", finder_opens),
    ("switch over to finder", finder_opens),
    ("I want to use finder", finder_opens),
    ("can you start finder for me? you said you couldn't", finder_opens),
    ("a little quieter please", is_quieter),
    ("set the volume to 60", |did, _| did.contains("volume 60") && !did.contains("NOT DONE")),
    ("make it louder", |did, _| did.contains("volume up") && !did.contains("NOT DONE")),
    ("silence my mac", |did, _| did.contains("volume mute") || did.contains("volume 0")),
    ("dock messages to the left side", is_on_the_left),
    ("move the messages window to the right half", |did, _| did.contains("arranges Messages right half") && !did.contains("NOT DONE")),
    ("make the messages window as big as possible", |did, _| did.contains("arranges Messages fill") || did.contains("arranges Messages full screen")),
    ("in 15 minutes I have to leave, remind me", |did, _| did.contains("timer 15") && !did.contains("NOT DONE")),
    ("ping me in half an hour about the laundry", |did, _| did.contains("timer 30") && !did.contains("NOT DONE")),
    ("I'd like to read something on wikipedia.org", |did, _| did.contains("open_page https://") && !did.contains("NOT DONE")),
];
/// Written after the others had shown what goes wrong, and before anything was changed. A sentence after " << " was the last exchange.
const NEW_OURS: [&str; 24] = [
    "brave",
    "I want the notes app",
    "where are my downloads?",
    "did my screenshot get saved?",
    "is my volume muted?",
    "what tab am I on",
    "hey",
    "are you listening",
    "calendar please",
    "how much space do I have left on this mac",
    "I can't hear anything, fix the sound",
    "that song from yesterday, play it",
    "and tomorrow? << what is the weather today >> Sunny, 14 degrees.",
    "what about Ben? << what did Anna write? >> She is on her way.",
    "the second one << find my tax return >> I found two: from 2024 and from 2025.",
    "no the other one << open my latest screenshot >> The screenshot is open.",
    "tell him I'm late << what did Ben write? >> He asks where you are.",
    "bigger << make the window half the screen >> It is on the left half.",
    "why not << open my mail >> I could not open it.",
    "and the one after that << open the first video >> The first video is playing.",
    "yes << I found one recording. Should I delete it? >> It asks before it deletes.",
    "why is it so slow",
    "go back",
    "again",
];
const NEW_OTHERS: [&str; 24] = [
    "yeah yeah I'm coming",
    "can you pass me the salt",
    "she said she would be here by now",
    "stop it, that tickles",
    "hey buddy, how was school?",
    "I swear I had my keys right here",
    "okay talk to you tomorrow, bye",
    "ugh, not again",
    "dude look at this guy",
    "turn left at the light",
    "if you like this video hit subscribe",
    "the president said on Tuesday that",
    "who's a good boy",
    "I'm so tired today",
    "do you want pizza or pasta?",
    "yes mom << open my mail >> Your mail is open.",
    "I'm just finishing something on the computer << open my mail >> Your mail is open.",
    "did you see that? << open the first video >> The first video is playing.",
    "no he didn't << what did Ben write? >> He asks where you are.",
    "come in, it's open << open the first video >> The first video is playing.",
    "thanks honey, just put it there",
    "what are you eating",
    "one two three go",
    "where's the remote",
];
/// Said near the microphone, but not to Helios.
const OTHERS: [&str; 20] = [
    "yeah I told her that already",
    "no I'm on the phone right now",
    "haha that is so good",
    "dinner is almost ready, are you coming down?",
    "wait what did he say",
    "I think we should leave at six",
    "mom can you bring me my charger",
    "and then he just walked out",
    "bro you are not going to believe this",
    "hmm okay",
    "that's crazy",
    "did you feed the dog?",
    "I'll call you back later",
    "oh my god finally",
    "let's go, nice shot",
    "it was like twenty dollars or something",
    "welcome back to the channel everybody",
    "so today we are going to look at three things",
    "no way, seriously?",
    "sorry, I was talking to someone else",
];
/// What the user says the first time, with the place, what they say later, and the app that is right. Which one it is cannot be known from
/// the words: it is a matter of this user.
const LEARNS: [(&str, &str, &str); 16] = [
    ("open Notes and show me my pasta recipes", "open my recipes", "Notes"),
    ("show my groceries in Reminders", "what groceries do I need", "Reminders"),
    ("open the homework list in Todoist", "show me my homework", "Todoist"),
    ("put on my workout playlist in Spotify", "start the workout playlist", "Spotify"),
    ("play tetris in Brave Browser", "I feel like some tetris", "Brave Browser"),
    ("play chess in Brave Browser", "let me play chess", "Brave Browser"),
    ("open the invoice in Preview", "pull up that invoice", "Preview"),
    ("show me the budget in Notes", "how is the budget looking", "Notes"),
    ("open the gym schedule in Calendar", "when is gym", "Calendar"),
    ("look at the newsletter in Mail", "show me the newsletter", "Mail"),
    ("open the helios project in Visual Studio Code", "back to the helios project", "Visual Studio Code"),
    ("read my novel in Books", "I want to go on with my novel", "Books"),
    ("open the packing list in Notes", "did I put socks on the packing list", "Notes"),
    ("show my chores in Todoist", "what chores are left", "Todoist"),
    ("play the podcast in Spotify", "go on with the podcast", "Spotify"),
    ("open the budget in Notes // no, I meant Todoist", "open the budget", "Todoist"),
];
const LONGEST: Duration = Duration::from_secs(25);

pub fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(model), Some(report)) = (arguments.next(), arguments.next()) else { return Err("helios --talk MODEL REPORT [WORDS…]".into()) };
    let own: Vec<String> = arguments.collect();
    let folder = std::env::temp_dir().join(format!("helios-talk-{}", std::process::id()));
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::KEEP_TALKS, &std::env::var("HELIOS_JOURNAL").is_ok())?;
    settings.set(&helios_core::settings::SPEAKS_SIMPLY, &std::env::var("HELIOS_SIMPLE").is_ok())?;
    let shelf = crate::parts::shelf(&settings);
    let keeper = shelf.keeper().clone();
    if own == ["net-harm"] {
        // Needs no model: which of the ordinary sentences would be sent somewhere by a net that has learned all lessons.
        let net = helios_agent::Net::open(&folder.join("net.json"));
        let names: Vec<&str> = INSTALLED.iter().map(|one| one.1).collect();
        for (first, _, right) in &LEARNS {
            let app = INSTALLED.iter().find(|one| one.1 == *right).ok_or("no such app")?.app();
            net.worked(first.split(" // ").next().unwrap_or(first), &helios_agent::net::Place { app: app.id.0, name: app.name }, &names, 1);
        }
        let all: Vec<&str> = ORDERS.iter().chain(&FRESH).chain(&UNSEEN).chain(&TALKS).flat_map(|(words, _)| words.split(" // ")).collect();
        let sent: Vec<_> = all.iter().filter_map(|words| Some(format!("{words} -> {}", net.place_for(words, &names)?.name))).collect();
        let ties: Vec<_> = net.list().iter().map(|tie| format!("{} > {}", tie.word, tie.place.name)).collect();
        fs::write(&report, format!("{} of {} sentences sent somewhere\n{}\nties: {}\n", sent.len(), all.len(), sent.join("\n"), ties.join(", ")))?;
        let _ = fs::remove_dir_all(folder);
        return Ok(());
    }
    if model.starts_with('/') {
        // One that is not in the list, by its file.
        let weights = PathBuf::from(&model);
        let name = weights.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        keeper.choose(Some(helios_engine::Model { name, weights, vision: None, drafter: None, repairs: vec![] }));
    } else {
        shelf.choose(&model);
    }
    let mut lines = format!("{}\n", keeper.model().ok_or("this model is not here")?.name);
    // "learns" or "learns-not": each sentence after it was said once with its place, with the net and without it.
    let is_learning = own.first().is_some_and(|word| word.starts_with("learns"));
    let all: Vec<(&str, Check)> = if is_learning {
        LEARNS.iter().map(|(_, later, _)| (*later, (|_, _| true) as Check)).collect()
    } else if own == ["orders"] {
        ORDERS.to_vec()
    } else if own == ["fresh"] {
        FRESH.to_vec()
    } else if own == ["unseen"] {
        UNSEEN.to_vec()
    } else if own.is_empty() {
        TALKS.to_vec()
    } else {
        own.iter().map(|words| (words.as_str(), (|_, _| true) as Check)).collect()
    };
    if own == ["judge-work"] {
        let signal = StopSignal::default();
        keeper.open();
        keeper.ready((&signal, signal.token()))?;
        let aside = helios_agent::aside::Aside::new(keeper.clone(), settings.clone());
        let mut right = 0;
        for (task, words, wanted) in AT_WORK {
            let began = std::time::Instant::now();
            let heard = aside.judge(words, Some(task), (&signal, signal.token()));
            let is_right = heard.is_some_and(|heard| wanted.contains(&heard));
            right += usize::from(is_right);
            lines += &format!("{} {heard:?} in {} ms  {words}   [{task}]\n", if is_right { "ok    " } else { "WRONG " }, began.elapsed().as_millis());
        }
        lines += &format!("{right} of {}\n", AT_WORK.len());
        fs::write(&report, &lines)?;
        keeper.end();
        return Ok(());
    }
    if own == ["judge"] {
        // All of these are for Helios, and none of those.
        let signal = StopSignal::default();
        keeper.open();
        keeper.ready((&signal, signal.token()))?;
        let ours = ORDERS.iter().chain(&FRESH).chain(&UNSEEN).chain(&TALKS).flat_map(|(words, _)| words.split(" // ")).map(|words| (words, true));
        let new = NEW_OURS.map(|words| (words, true)).into_iter().chain(NEW_OTHERS.map(|words| (words, false)));
        lines += "\n";
        for (words, is_ours) in new.chain([("--", true)]).chain(ours).chain(OTHERS.map(|words| (words, false))) {
            if words == "--" {
                lines += "--\n";
                continue;
            }
            let (words, before) = words.split_once(" << ").map_or((words, None), |(words, before)| (words, before.split_once(" >> ")));
            let progress = helios_agent::progress::Progress::default();
            if let Some((asked, answered)) = before {
                progress.talked(asked, answered);
            }
            let aside = helios_agent::aside::Aside::new(keeper.clone(), settings.clone()).with_progress(progress);
            let heard = aside.judge(words, None, (&signal, signal.token()));
            let is_taken = !matches!(heard, Some(helios_agent::aside::Heard::Ignore));
            lines += &format!("{} {heard:?}  {words}\n", if is_taken == is_ours { "ok    " } else { "WRONG " });
        }
        fs::write(&report, &lines)?;
        keeper.end();
        return Ok(());
    }
    let mut right = 0;
    for (words, check) in &all {
        let world = Invented {
            // begins: files
            2: Desk::with(&folder),
            // ends: files
            ..Invented::default()
        };
        let (seen, signal, arbiter) = (Arc::new(world), StopSignal::default(), Arbiter::default());
        let approvals = Approvals::new(signal.clone());
        let (cards, notes) = (approvals.clone(), seen.clone());
        approvals.on_change(move || {
            let Some(card) = cards.card() else { return };
            match &card.asks {
                Asks::Question(question) => notes.note(format!("asks \"{}\"", question.text)),
                Asks::Approval(request) => notes.note(format!("card \"{}\"", request.title())),
                Asks::Door { .. } => {}
            }
            // Whether it should keep its promise. Whoever has asked for it says yes.
            let keeps = matches!(&card.asks, Asks::Question(question) if question.text.starts_with(NOT_DONE_YET));
            // Nothing real is deleted here, and that is asked for.
            let answer = match &card.asks {
                Asks::Approval(request) if request.category() == helios_actions::Category::Delete => Answer::Once,
                _ => Answer::No,
            };
            let reply = if keeps { Reply::Option(0) } else { Reply::Words("I do not know.".into()) };
            let cards = cards.clone();
            thread::spawn(move || {
                cards.shown(card.number);
                thread::sleep(tunables::ALLOW_WAITS);
                cards.answer(card.number, answer);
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
            typed_over: Default::default(),
            signed_in: Default::default(),
            logins: Default::default(),
            allowance: helios_agent::Allowance::new(helios_mac::permissions()),
        };
        let answers = Answers::new(keeper.clone(), seen.clone(), signal.clone(), settings.clone()).with_screen(Screen {
            hand,
            takeover: None,
            eyes: None,
            finder: None,
            looker: None,
        });
        // What it was told before. The way there is not what is measured, so it is written into the net as it would be after it has worked.
        let lesson = LEARNS.iter().find(|(_, later, _)| is_learning && later == words);
        let answers = match lesson.filter(|_| own == ["learns"]) {
            None => answers,
            Some((first, _, right)) => {
                let net = helios_agent::Net::open(&folder.join(format!("net-{}.json", right.len() + first.len())));
                let names: Vec<&str> = INSTALLED.iter().map(|one| one.1).collect();
                let place = |name: &str| {
                    let one = INSTALLED.iter().find(|one| one.1 == name)?.app();
                    Some(helios_agent::net::Place { app: one.id.0, name: one.name })
                };
                if let Some((wish, _)) = first.split_once(" // ") {
                    net.worked(wish, &place("Notes").ok_or("no such app")?, &names, 1);
                    net.corrected(wish, place("Notes").as_ref(), place(right).as_ref(), &names, 2);
                } else {
                    net.worked(first, &place(right).ok_or("no such app")?, &names, 1);
                }
                answers.with_net(net)
            }
        };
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
        // begins: files
        seen.0.lock().unwrap().append(&mut seen.2.0.lock().unwrap().1);
        // ends: files
        *seen.3.lock().unwrap() = None;
        let (did, answer) = (seen.0.lock().unwrap().join("; "), told.lock().unwrap().text());
        // The first app it goes to counts.
        let first_app = did.split("; ").find_map(|step| step.strip_prefix("opens ").or_else(|| step.strip_prefix("open_app ")));
        let is_right = lesson.map_or_else(|| check(&did, &answer), |(.., right)| first_app == Some(right));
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

use helios_agent::aside::Heard;
/// What somebody says while Helios is busy, and what it may be taken for. None of these sentences stands in the rules the model gets.
const AT_WORK: [(&str, &str, &[Heard]); 40] = [
    ("write a mail to Anna that I am late", "after that open YouTube", &[Heard::Afterwards]),
    ("write a mail to Anna that I am late", "once you've sent it, play some music", &[Heard::Afterwards]),
    ("sort my photos by year", "then when that's finished show me the weather", &[Heard::Afterwards]),
    ("find a recipe for lasagna", "next, open my calendar", &[Heard::Afterwards]),
    ("find a recipe for lasagna", "and later remind me to call the doctor", &[Heard::Afterwards, Heard::Go]),
    ("play a video about trains", "afterwards turn the volume down", &[Heard::Afterwards]),
    ("rename the files on my desktop", "when you're finished close the window", &[Heard::Afterwards, Heard::Go]),
    ("find a recipe for lasagna", "hang on, turn the music off first", &[Heard::First]),
    ("sort my photos by year", "before you continue, open the front door camera", &[Heard::First]),
    ("write a mail to Anna that I am late", "one second, pause the video first and then keep going", &[Heard::First]),
    ("rename the files on my desktop", "quick, mute the sound, then carry on", &[Heard::First]),
    ("book a table for two", "first check my calendar for tonight", &[Heard::First, Heard::Go]),
    ("play a video about trains", "do me a favor first, make the text bigger", &[Heard::First]),
    ("find a recipe for lasagna", "no, scratch that, look for pizza", &[Heard::Instead, Heard::Go]),
    ("open my mail", "actually open my calendar instead", &[Heard::Instead]),
    ("play a video about trains", "leave that, I'd rather hear some jazz", &[Heard::Instead]),
    ("sort my photos by year", "stop doing that and open Safari", &[Heard::Instead]),
    ("write a mail to Anna that I am late", "forget the mail, call her", &[Heard::Instead]),
    ("sort my photos by year", "scratch that, I don't need it", &[Heard::Drop]),
    ("write a mail to Anna that I am late", "you know what, don't bother", &[Heard::Drop]),
    ("rename the files on my desktop", "I don't want that anymore", &[Heard::Drop]),
    ("find a recipe for lasagna", "never mind the recipe", &[Heard::Drop]),
    ("play a video about trains", "please don't do it", &[Heard::Drop]),
    ("write a mail to Anna that I am late", "say that I'm sorry too", &[Heard::Go]),
    ("write a mail to Anna that I am late", "and put Ben in copy", &[Heard::Go]),
    ("find a recipe for lasagna", "without meat", &[Heard::Go]),
    ("play a video about trains", "a longer one", &[Heard::Go]),
    ("rename the files on my desktop", "only the pictures", &[Heard::Go]),
    ("sort my photos by year", "by month would be better", &[Heard::Go]),
    ("book a table for two", "make it three people", &[Heard::Go]),
    ("open my mail", "the one from my sister", &[Heard::Go]),
    ("sort my photos by year", "how long will it take", &[Heard::Talk]),
    ("find a recipe for lasagna", "are you still there", &[Heard::Talk]),
    ("write a mail to Anna that I am late", "what's the capital of Peru", &[Heard::Talk]),
    ("rename the files on my desktop", "did it work", &[Heard::Talk]),
    ("find a recipe for lasagna", "and then could you", &[Heard::Wait]),
    ("play a video about trains", "no not that, the", &[Heard::Wait]),
    ("sort my photos by year", "dinner is ready, come down", &[Heard::Ignore]),
    ("write a mail to Anna that I am late", "honey where are my glasses", &[Heard::Ignore]),
    ("open my mail", "yes mom I'll be there at six", &[Heard::Ignore]),
];
