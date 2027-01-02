//! Answers that are kept and given again, with an engine that says what the test has prepared.
#![cfg(all(unix, debug_assertions))]
use helios_core::{StopSignal, id::TaskId};
use helios_engine::{Form, Keeper, Message, Model, Part, Speaker, State, replay::Replay};
use helios_platform::{Cage, Cages, Child};
use helios_test::ScriptedEngine;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
};

/// Counts how often a model is loaded.
struct Counted(ScriptedEngine, Arc<AtomicU32>);
impl Cages for Counted {
    fn start(&self, cage: Cage, program: &Path, arguments: &[String], readable: &[PathBuf], own: &Path) -> helios_core::Result<Box<dyn Child>> {
        self.1.fetch_add(1, SeqCst);
        self.0.start(cage, program, arguments, readable, own)
    }
}

/// Removed when the test is over. Its path is short, because a socket's has to be.
struct Place(PathBuf);
impl Place {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("hr-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

/// One run of a program: a keeper of its own, and an engine that says these things.
struct Run {
    keeper: Keeper,
    engine: ScriptedEngine,
    loads: Arc<AtomicU32>,
    replay: Arc<Replay>,
    signal: StopSignal,
}
impl Run {
    fn new(place: &Place, answers: &[&str]) -> Self {
        Self::of(place, "a model", answers)
    }

    fn of(place: &Place, model: &str, answers: &[&str]) -> Self {
        let (engine, loads) = (ScriptedEngine::new(answers), Arc::new(AtomicU32::new(0)));
        let replay = Replay::at(&place.0.join("kept")).expect("a folder outside a repository");
        let cages = Counted(engine.clone(), loads.clone());
        let keeper = Keeper::new(Arc::new(cages), "/engine".into(), place.0.join("run"), |_| Ok(8192)).with_replay(replay.clone());
        keeper.choose(Some(Model { name: model.into(), weights: "/weights.gguf".into(), vision: None, drafter: None, repairs: vec![] }));
        Self { keeper, engine, loads, replay, signal: StopSignal::default() }
    }

    fn ask(&self, messages: &[Message]) -> String {
        let mut told = String::new();
        let answer = self.keeper.ask(messages, 100, None, (&self.signal, self.signal.token()), &mut |so_far| told = so_far.into()).unwrap();
        assert_eq!(told, answer.text, "whoever listens gets it as well");
        answer.text
    }

    fn asked(&self) -> usize {
        self.engine.asked.lock().unwrap().len()
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.keeper.end();
    }
}

/// A question as Helios asks it: with the time, and with marks around what is not from the user.
fn question(time: &str, mark: &str, seen: &str) -> Vec<Message> {
    vec![Message::new(Speaker::User, format!("[It is {time}.]\nread it\n[{mark} begins: result]\n{seen}\n[{mark} ends]"))]
}

#[test]
fn the_same_request_gets_the_kept_answer_and_nothing_is_loaded() {
    let place = Place::new("same");
    let (first, second) = (TaskId::new().0, TaskId::new().0);
    let run = Run::new(&place, &[&format!("it stands between [{first} begins] and its end")]);
    run.ask(&question("Sunday, 1 March 2026, 09:05", &first, "a page"));
    assert_eq!((run.loads.load(SeqCst), run.asked(), run.replay.counts()), (1, 1, (0, 1)));
    drop(run);

    // Another day, other marks: the answer comes with the marks of today.
    let run = Run::new(&place, &[]);
    assert_eq!(run.keeper.state(), State::Ready, "as far as anybody can tell");
    run.keeper.open();
    let answer = run.ask(&question("Friday, 12 November 2027, 23:59", &second, "a page"));
    assert_eq!(answer, format!("it stands between [{second} begins] and its end"));
    assert_eq!((run.loads.load(SeqCst), run.asked(), run.replay.counts()), (0, 0, (1, 0)));
}

#[test]
fn anything_else_goes_to_the_model_which_is_loaded_only_then() {
    let place = Place::new("else");
    let picture = |dot: u8, seen: &str| {
        let mut question = question("Sunday, 1 March 2026, 09:05", &TaskId::new().0, seen);
        question[0].parts.push(Part::Jpeg(vec![0xFF, 0xD8, dot]));
        question
    };
    let run = Run::new(&place, &["one"]);
    assert_eq!(run.ask(&picture(1, "playing 1:20")), "one");
    drop(run);

    let run = Run::new(&place, &["another dot", "another time in the film"]);
    assert_eq!(run.ask(&picture(1, "playing 1:20")), "one");
    assert_eq!(run.loads.load(SeqCst), 0);
    assert_eq!(run.ask(&picture(2, "playing 1:20")), "another dot");
    assert_eq!(run.ask(&picture(1, "playing 1:21")), "another time in the film", "only the time of the question is made equal");
    assert_eq!((run.loads.load(SeqCst), run.replay.counts()), (1, (1, 2)));
    drop(run);

    // What was new has been added.
    let run = Run::new(&place, &[]);
    assert_eq!(run.ask(&picture(2, "playing 1:20")), "another dot");
    assert_eq!(run.loads.load(SeqCst), 0);
    drop(run);

    let run = Run::of(&place, "another model", &["its own"]);
    assert_eq!(run.ask(&picture(1, "playing 1:20")), "its own", "the request does not name the model, and still it counts");
}

#[test]
fn reading_ahead_loads_nothing_and_a_question_beside_is_really_asked() {
    let place = Place::new("ahead");
    let run = Run::new(&place, &[]);
    let stop = || (&run.signal, run.signal.token());
    let form = Form { start: "{\"a\":".into(), rules: "root ::= \"1}\"\n".into(), schema: String::new() };
    let words = [Message::new(Speaker::User, "warm up")];
    run.keeper.ask(&words, 1, None, stop(), &mut |_| ()).unwrap();
    assert_eq!((run.loads.load(SeqCst), run.replay.counts()), (0, (0, 0)), "what is read ahead is thrown away");
    run.engine.beside.lock().unwrap().push_back("{\"a\":1}".into());
    let keeper = Keeper::new(Arc::new(Counted(run.engine.clone(), run.loads.clone())), "/engine".into(), place.0.join("two"), |_| Ok(8192))
        .with_beside()
        .with_replay(run.replay.clone());
    keeper.choose(run.keeper.model());
    let answer = keeper.ask_beside(&words, 16, &form, stop(), &mut |_| ()).unwrap();
    assert_eq!((answer.text.as_str(), run.loads.load(SeqCst)), ("{\"a\":1}", 1), "no answer would change what Helios does");
    keeper.end();
}

#[test]
fn a_folder_in_a_repository_is_refused() {
    let place = Place::new("repository");
    fs::create_dir_all(place.0.join(".git")).unwrap();
    assert!(Replay::at(&place.0.join("deeper/kept")).is_none());
    assert!(!place.0.join("deeper").exists(), "and nothing is made there");
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(Replay::at(&here.join("kept-by-mistake")).is_none() && !here.join("kept-by-mistake").exists());
}
