//! Servers outside, as the user meets them in the settings.
use super::*;
use helios_engine::{Engines, Keeper};
use helios_models::{Library, Outside, outside::Job};
use helios_screens::{Source, SourceState, Trial};
use slint::platform::WindowEvent;

struct Place {
    bench: Bench,
    server: ScriptedServer,
    secrets: FakeSecrets,
    engines: Engines,
    search: Outside,
    run: std::path::PathBuf,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.engines.keeper.end();
        let _ = std::fs::remove_dir_all(&self.run);
    }
}

impl Place {
    /// With a model that is here and switched on.
    fn new(name: &str) -> Self {
        Self::with(name, false)
    }
    /// `really` with the one who answers in the app, instead of a worker who does what the test says.
    fn with(name: &str, really: bool) -> Self {
        let (server, secrets) = (ScriptedServer::default(), FakeSecrets::default());
        // A socket needs a short path.
        let run = std::env::temp_dir().join(format!("hu-{name}-{}", std::process::id()));
        let mut made = None;
        let bench = Bench::with(name, true, true, |folder, settings| {
            let cages = Arc::new(server.clone());
            let keeper = Keeper::new(cages.clone(), "/engine".into(), run.clone(), |_| Ok(1));
            let outside = |job| Outside::new(job, cages.clone(), "/helios-connect".into(), settings.clone(), Arc::new(secrets.clone()));
            let fetch = Arc::new(helios_models::CagedFetch { cages: cages.clone(), program: "/none".into() });
            let library = Library { own: folder.join("own"), shared: None };
            let shelf = Shelf::new(library, keeper.clone(), Arc::new(FakeComputer), fetch, settings.clone());
            keeper.choose(Some(helios_engine::Model { name: "Holo".into(), weights: "/w".into(), vision: None, drafter: None, repairs: vec![] }));
            let engines = Engines::new(keeper, outside(Job::Model));
            made = Some((engines.clone(), outside(Job::Search)));
            let apps = Arc::new(FakeApps(Mutex::new(other("Safari", 7))));
            let hands = Arc::new(crate::AppHands::new(apps, Arc::new(FakeComputer), crate::no_search(folder), settings.clone(), |_| ()));
            let settings = settings.clone();
            let answers: MakeRunner = Box::new(move |signal| Arc::new(helios_agent::Answers::new(engines, hands, signal, settings)));
            (Some(shelf), really.then_some(answers))
        });
        let (engines, search) = made.unwrap();
        bench.app.connect_outside(engines.clone(), search.clone());
        bench.app.show_settings();
        Self { bench, server, secrets, engines, search, run }
    }
    fn settings(&self) -> SettingsWindow {
        self.bench.app.windows.borrow().settings.as_ref().unwrap().clone_strong()
    }
    fn main(&self) -> MainWindow {
        self.bench.app.windows.borrow().main.as_ref().unwrap().clone_strong()
    }
    fn model(&self) -> SourceState {
        self.settings().global::<Advanced>().get_model()
    }
    fn enter(&self) {
        let window = self.settings();
        window.global::<Advanced>().invoke_set_address(Source::Model, "https://api.example.com/v1".into());
        window.global::<Advanced>().invoke_set_name("some-model".into());
    }
    fn agree(&self) {
        let window = self.settings();
        window.global::<Advanced>().invoke_turn(Source::Model, true);
        window.global::<Advanced>().invoke_agree(Source::Model, self.model().notice);
        assert!(self.model().on && self.model().notice.is_empty());
    }
    fn starts_here(&self) -> u32 {
        self.server.starts_here.load(SeqCst)
    }
}

#[test]
fn nothing_is_used_before_the_user_has_said_use_it() {
    let p = Place::new("consent");
    let window = p.settings();
    let advanced = || window.global::<Advanced>();
    assert!(!p.model().on && !advanced().get_search().on && !advanced().get_open(), "off and folded away");
    advanced().invoke_turn(Source::Model, true);
    assert!(!p.model().on && p.model().line.contains("https://") && p.model().notice.is_empty());
    p.enter();
    advanced().invoke_turn(Source::Model, true);
    assert!(!p.model().on && p.model().notice.contains("https://api.example.com"), "first it says what is sent where");
    advanced().invoke_cancel(Source::Model);
    assert!(!p.model().on && p.model().notice.is_empty() && p.engines.outside.as_ref().unwrap().on().is_none());

    // It says something else by now than what the user has read.
    advanced().invoke_turn(Source::Model, true);
    let read = p.model().notice;
    p.engines.outside.as_ref().unwrap().set_sees(true).unwrap();
    advanced().invoke_agree(Source::Model, read);
    assert!(!p.model().on && p.model().notice.contains("Pictures are sent too."));
    advanced().invoke_agree(Source::Model, p.model().notice);
    assert!(p.model().on && p.main().global::<Advanced>().get_model().on, "the models page knows it too");
    advanced().invoke_set_address(Source::Model, "https://api.example.org/v1".into());
    assert!(!p.model().on && p.model().line.starts_with("Switched off"), "another place, another question");
    advanced().invoke_set_address(Source::Model, "https://api.example.com/v1".into());
    assert!(!p.model().on && p.engines.outside.as_ref().unwrap().on().is_none(), "nobody has pressed the switch");
    advanced().invoke_turn(Source::Model, true);
    assert!(p.model().on, "this sentence has been read");
    advanced().invoke_set_sees(false);
    assert!(!p.model().on && p.model().line.starts_with("Switched off"));
    advanced().invoke_set_sees(true);
    assert!(!p.model().on);
    assert_eq!(p.server.count(), 0);
}

/// The switch changes what is sent, so it counts only once the user has read that and said yes.
#[test]
fn a_server_of_ones_own_is_switched_on_only_after_its_sentence() {
    let p = Place::new("own");
    let window = p.settings();
    let advanced = || window.global::<Advanced>();
    p.enter();
    p.agree();
    assert!(!p.model().works, "off by default");
    advanced().invoke_set_works(true);
    assert!(p.model().works && !p.model().on && p.model().line.starts_with("Switched off"));
    advanced().invoke_turn(Source::Model, true);
    assert!(!p.model().on && p.model().notice.contains("the text in your windows") && p.model().notice.contains("your own"));
    advanced().invoke_agree(Source::Model, p.model().notice);
    assert!(p.model().on && p.engines.choose().unwrap().works());
    advanced().invoke_set_works(false);
    assert!(!p.model().works && !p.model().on);
    assert_eq!(p.server.count(), 0);
}

/// Typed letter by letter into the real field.
#[test]
fn the_key_goes_from_the_field_to_the_keychain_and_never_back() {
    let p = Place::new("key-field");
    let window = p.settings();
    p.enter();
    window.global::<Advanced>().set_open(true);
    window.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
    let press = |text: slint::SharedString| {
        window.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.window().dispatch_event(WindowEvent::KeyReleased { text });
    };
    // The way of the keyboard: through everything until something takes the letters as a key. Going on to the next one is enough.
    for _ in 0..80 {
        press(slint::platform::Key::Tab.into());
        p.bench.turn();
        if p.model().has_key {
            break;
        }
        "made-up-key".chars().for_each(|letter| press(letter.to_string().into()));
        p.enter(); // the letters have landed in another field
    }
    assert_eq!(p.secrets.0.lock().unwrap().values().collect::<Vec<_>>(), ["made-up-key"]);
    let state = format!("{:?}", p.model());
    assert!(!state.contains("made-up-key"), "{state}");
    let kept = std::fs::read_to_string(p.bench.folder.join("settings.json")).unwrap();
    assert!(!kept.contains("made-up-key"), "{kept}");
    window.global::<Advanced>().invoke_forget_key(Source::Model);
    assert!(!p.model().has_key && p.secrets.0.lock().unwrap().is_empty());
    assert!(!window.global::<Advanced>().invoke_set_key(Source::Search, "made-up-key".into()), "no address, so nobody knows whose key it is");
}

#[test]
fn says_all_the_time_that_an_outside_model_answers() {
    let p = Place::new("label");
    let label = || p.bench.app.status.global::<Advanced>().get_answering().to_string();
    p.enter();
    p.agree();
    p.bench.ask("first", false);
    p.engines.choose().unwrap(); // what whoever answers does first
    p.bench.until("the label", |b| {
        b.app.refresh();
        label() == "some-model"
    });
    p.settings().global::<Advanced>().invoke_turn(Source::Model, false);
    assert_eq!(label(), "some-model", "this question was still answered there");
    p.bench.end.send(Phase::Done("441".into())).unwrap();
    p.bench.until("the answer", |b| b.status() == "441");
    assert_eq!(label(), "some-model", "and so was its answer");
    p.bench.ask("second", false);
    p.engines.choose().unwrap();
    p.bench.app.refresh();
    assert_eq!(label(), "");
}

/// With everything as in the app. The server has the question and says nothing yet.
#[test]
fn it_says_so_while_the_question_is_on_its_way() {
    let p = Place::with("on-its-way", true);
    p.enter();
    p.agree();
    let label = || p.bench.app.status.global::<Advanced>().get_answering().to_string();
    assert_eq!(label(), "");
    p.bench.ask("what is the sun?", false);
    let end = Instant::now() + Duration::from_secs(5);
    while p.server.count() == 0 || label().is_empty() {
        assert!(Instant::now() < end, "never said, with {} on its way", p.server.count());
        p.bench.app.pump(); // only what the news themselves bring
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!((label().as_str(), p.bench.status().as_str(), p.starts_here()), ("some-model", "Thinking…", 0));
    p.bench.app.command(Command::Stop);
    p.bench.until("it has ended", |b| b.status() == "Stopped");
    p.bench.until("the connection too", |_| p.server.open.load(SeqCst) == 0);
}

/// Many GB for a model that is not going to be asked.
#[test]
fn no_model_is_loaded_here_while_one_outside_answers() {
    let p = Place::new("no-load");
    p.enter();
    p.agree();
    p.bench.app.open_bar();
    p.bench.app.close_bar(false);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(p.starts_here(), 0);
    p.engines.keeper.choose(None);
    p.bench.app.refresh();
    assert!(p.main().get_has_model(), "somebody can answer");
    p.settings().global::<Advanced>().invoke_turn(Source::Model, false);
    assert!(!p.main().get_has_model());
    p.engines.keeper.choose(Some(helios_engine::Model { name: "Holo".into(), weights: "/w".into(), vision: None, drafter: None, repairs: vec![] }));
    p.bench.app.open_bar();
    p.bench.until("it loads", |_| p.starts_here() == 1);
}

#[test]
fn tests_the_connection_and_says_how_it_went() {
    let p = Place::new("test");
    let window = p.settings();
    let test = |source, answer: &str| {
        p.server.answers.lock().unwrap().push_back(answer.into());
        window.global::<Advanced>().invoke_test(source);
    };
    let search = || window.global::<Advanced>().get_search();
    p.enter();
    test(Source::Model, &ScriptedServer::says("{\"say\":\"hello\",\"ok\":true}"));
    assert_eq!(p.model().trial, Trial::Running);
    // There is no event loop in a test that would bring the result.
    p.bench.until("it was asked", |_| p.server.count() == 1);
    p.bench.app.tested(Source::Model, 0, None);
    assert_eq!(p.model().trial, Trial::Running, "the result of an older test");
    let run = p.bench.app.sources.get().unwrap().runs[0].load(SeqCst);
    p.bench.app.tested(Source::Model, run, None);
    assert_eq!((p.model().trial, p.model().line.as_str(), p.model().on), (Trial::Good, "It works.", false));
    window.global::<Advanced>().invoke_test(Source::Search);
    assert!(search().trial == Trial::Bad && search().line.contains("https://"));
    window.global::<Advanced>().invoke_set_address(Source::Search, "http://192.168.1.5:8080".into());
    assert_eq!(search().trial, Trial::None);
    let run = p.bench.app.sources.get().unwrap().runs[1].load(SeqCst);
    p.bench.app.tested(Source::Search, run, Some(Problem::about(ErrorCode::OutsideUnreachable, "192.168.1.5")));
    assert_eq!(search().line, "192.168.1.5 cannot be reached.");
    assert!(p.search.on().is_none());
}

#[test]
fn a_problem_outside_leads_to_the_place_where_it_can_be_solved() {
    let p = Place::new("leads");
    p.bench.ask("first", false);
    p.bench.end.send(Phase::Failed(Problem::about(ErrorCode::OutsideKey, "api.example.com"))).unwrap();
    p.bench.until("the reason", |b| b.status() == "api.example.com did not accept the key.");
    assert_eq!(p.bench.app.status.get_button(), "Open Settings");
    p.bench.app.act();
    assert!(p.settings().global::<Advanced>().get_open());
}
