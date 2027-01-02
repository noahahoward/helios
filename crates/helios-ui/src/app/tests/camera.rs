//! The camera in the bar: off until a click, off again at once, and only for a model here that can see.
use super::*;
use helios_engine::{Engines, Keeper, Model};
use helios_models::{Library, Outside, outside::Job};
use helios_screens::CameraState;
use helios_test::FakeCamera;
use slint::platform::{Key, WindowEvent};

pub(super) struct Seen {
    pub(super) bench: Bench,
    pub(super) camera: Arc<FakeCamera>,
    engines: Engines,
    run: std::path::PathBuf,
}

impl Drop for Seen {
    fn drop(&mut self) {
        self.engines.keeper.end();
        let _ = std::fs::remove_dir_all(&self.run);
    }
}

fn model(sees: bool) -> Option<Model> {
    Some(Model { name: "Holo".into(), weights: "/w".into(), vision: sees.then(|| "/v".into()), drafter: None, repairs: vec![] })
}

impl Seen {
    /// With a camera, a model here that sees, and a worker who does what the test says.
    pub(super) fn new(name: &str) -> Self {
        let (server, camera) = (ScriptedServer::default(), FakeCamera::new());
        let run = std::env::temp_dir().join(format!("hc-{name}-{}", std::process::id()));
        CAMERA_THERE.set(Some(camera.clone()));
        let mut made = None;
        let bench = Bench::with(name, true, true, |folder, settings| {
            let cages = Arc::new(server.clone());
            let keeper = Keeper::new(cages.clone(), "/engine".into(), run.clone(), |_| Ok(1));
            let fetch = Arc::new(helios_models::CagedFetch { cages: cages.clone(), program: "/none".into() });
            let library = Library { own: folder.join("own"), shared: None };
            let shelf = Shelf::new(library, keeper.clone(), Arc::new(FakeComputer), fetch, settings.clone());
            keeper.choose(model(true));
            let outside = Outside::new(Job::Model, cages.clone(), "/helios-connect".into(), settings.clone(), Arc::new(FakeSecrets::default()));
            made = Some(Engines::new(keeper, outside));
            (Some(shelf), None)
        });
        let engines = made.unwrap();
        let search = Outside::new(Job::Search, Arc::new(server), "/x".into(), bench.app.settings.clone(), Arc::new(FakeSecrets::default()));
        bench.app.connect_outside(engines.clone(), search);
        Self { bench, camera, engines, run }
    }
    fn state(&self) -> CameraState<'_> {
        self.bench.app.bar_window.global::<CameraState>()
    }
    pub(super) fn click(&self) {
        self.state().invoke_toggle();
    }
    /// Opens the bar, clicks, and says yes to the system's question.
    fn on(&self) {
        self.bench.app.open_bar();
        self.click();
        self.camera.answer(true);
        self.bench.turn();
        assert!(self.camera.on().is_some() && self.state().get_on());
    }
    fn is_off(&self) -> bool {
        self.camera.on().is_none() && !self.state().get_on() && !self.state().get_has_picture() && self.state().get_picture().size().width == 0
    }
    fn send(&self, words: &str) {
        self.bench.app.bar_window.set_words(words.into());
        self.bench.app.submit(false);
    }
    /// The camera picture of each task the worker got.
    fn got(&self) -> Vec<Option<u8>> {
        let seen = self.bench.worker.seen.lock().unwrap();
        seen.iter().map(|(_, task)| task.camera.as_ref().map(|picture| picture.0[2])).collect()
    }
    fn answered(&self, count: usize) {
        self.bench.until("the task runs", |b| b.seen().len() == count);
        self.bench.end.send(Phase::Done("Yes.".into())).unwrap();
        self.bench.until("the answer", |b| b.status() == "Yes.");
    }
    fn key(&self, event: fn(slint::SharedString) -> WindowEvent) {
        self.bench.app.bar_window.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
        self.bench.app.bar_window.window().dispatch_event(event(Key::Escape.into()));
    }
}

#[test]
fn off_until_a_click_and_a_yes() {
    let s = Seen::new("cam-off");
    s.bench.turn();
    assert_eq!((s.camera.starts(), s.camera.asked()), (0, 0), "not at the start");
    s.bench.app.open_bar();
    s.bench.turn();
    assert!(s.state().get_offered() && s.is_off());
    assert_eq!((s.camera.starts(), s.camera.asked()), (0, 0), "not with the bar");
    s.click();
    assert_eq!((s.camera.starts(), s.camera.asked()), (0, 1), "first the system asks");
    // Its question takes the keyboard, and the bar stays.
    s.bench.desk.keyboard.set(false);
    s.bench.desk.tell(DeskNews::KeyboardMoved);
    s.bench.turn();
    assert!(s.bench.app.bar_is_open.get());
    s.camera.answer(true);
    s.bench.turn();
    assert_eq!(s.camera.starts(), 1);
    assert!(s.state().get_on() && s.bench.app.status.global::<CameraState>().get_on(), "the status display says it too");
    s.bench.until("the preview", |_| s.state().get_has_picture());
    let settings = std::fs::read_to_string(s.bench.folder.join("settings.json")).unwrap();
    assert!(!settings.contains("camera"), "nothing that would switch it on again after a restart: {settings}");
}

#[test]
fn a_no_starts_nothing() {
    let s = Seen::new("cam-no");
    s.bench.app.open_bar();
    s.click();
    s.camera.answer(false);
    s.bench.turn();
    assert_eq!(s.camera.starts(), 0);
    assert!(s.is_off() && s.bench.status().contains("not allowed"), "{}", s.bench.status());
}

#[test]
fn a_second_click_escape_closing_and_quitting_switch_it_off() {
    let s = Seen::new("cam-ways");
    s.on();
    s.click();
    assert!(s.is_off() && s.camera.stops() == 1);
    s.on();
    s.bench.app.bar_window.invoke_take_focus();
    s.key(|text| WindowEvent::KeyPressed { text });
    assert!(s.is_off() && s.camera.stops() == 2, "as the key goes down");
    s.key(|text| WindowEvent::KeyReleased { text });
    assert!(!s.bench.app.bar_is_open.get());
    s.on();
    s.bench.app.leave_bar();
    assert!(s.is_off() && s.camera.stops() == 3);
    s.on();
    assert!(s.bench.app.may_quit());
    assert!(s.is_off() && s.camera.stops() >= 4);
    assert_eq!(s.camera.starts(), 4);
}

#[test]
fn the_emergency_stop_switches_it_off() {
    let s = Seen::new("cam-stop");
    s.on();
    s.bench.app.model.borrow().emergency.trigger(StopReason::Hotkey);
    assert!(s.bench.app.model.borrow().emergency.confirmed(Duration::from_millis(150)));
    assert!(s.camera.on().is_none(), "without the main thread");
    s.bench.app.model.borrow().mailbox().stopped();
    s.bench.until("the bar knows", |_| s.is_off());
    s.bench.turn();
    assert!(!s.bench.status().contains("No camera"), "{}", s.bench.status());
}

#[test]
fn a_locked_screen_switches_it_off() {
    let s = Seen::new("cam-locked");
    s.on();
    s.bench.app.model.borrow().arbiter.session(true);
    s.bench.until("off", |_| s.is_off());
}

#[test]
fn a_yes_that_comes_too_late_starts_nothing() {
    let s = Seen::new("cam-late");
    s.bench.app.open_bar();
    s.click();
    s.bench.app.leave_bar();
    s.bench.app.open_bar();
    s.camera.answer(true);
    s.bench.turn();
    assert_eq!(s.camera.starts(), 0);
    // And a second click takes the first one back.
    s.click();
    s.click();
    s.camera.answer(true);
    s.bench.turn();
    assert!(s.camera.starts() == 0 && s.is_off());
}

#[test]
fn only_for_a_model_here_that_sees() {
    let s = Seen::new("cam-blind");
    s.engines.keeper.choose(model(false));
    s.bench.app.open_bar();
    s.bench.turn();
    assert!(!s.state().get_offered());
    s.click();
    assert_eq!((s.camera.asked(), s.camera.starts()), (0, 0));
    s.bench.app.leave_bar();
    s.engines.keeper.choose(model(true));
    s.on();
    // Another model, which cannot see: off.
    s.engines.keeper.choose(model(false));
    s.bench.until("off", |_| s.is_off() && !s.state().get_offered());
    s.engines.keeper.choose(model(true));
    s.on();
    let outside = s.engines.outside.as_ref().unwrap();
    outside.set_address("https://api.example.com/v1").unwrap();
    outside.set_name("some-model").unwrap();
    outside.set_sees(true).unwrap();
    assert!(outside.agree(&outside.notice().unwrap()));
    s.send("what is this?");
    assert!(s.is_off() && !s.state().get_offered(), "a model on another server gets none, also if it sees");
    s.bench.until("it was sent", |b| b.seen().len() == 1);
    assert_eq!(s.got(), [None]);
}

#[test]
fn every_question_brings_the_frame_of_its_moment() {
    let s = Seen::new("cam-frames");
    s.on();
    s.send("what is this?");
    s.answered(1);
    s.camera.show(Some(200));
    s.send("and this?");
    s.answered(2);
    assert_eq!(s.got(), [Some(100), Some(200)]);
    // Before the first picture is there, the words wait in the bar.
    s.camera.show(None);
    s.send("too early");
    s.bench.turn();
    assert_eq!((s.got().len(), s.bench.app.bar_window.get_words().as_str()), (2, "too early"));
    s.click();
    s.send("too early");
    s.bench.until("it runs", |b| b.seen().len() == 3);
    assert_eq!(s.got()[2], None, "off, so nothing goes along");
}

#[test]
fn work_in_an_app_switches_it_off_and_coming_back_leaves_it_off() {
    let s = Seen::new("cam-aside");
    s.on();
    s.send("make it bold");
    s.bench.until("it runs", |b| b.seen().len() == 1);
    s.bench.end.send(Phase::Reading("Safari".into())).unwrap();
    s.bench.until("it steps aside", |b| !b.app.bar_is_open.get());
    assert!(s.is_off());
    s.bench.end.send(Phase::Done("Yes.".into())).unwrap();
    s.bench.until("it is back", |b| b.app.bar_is_open.get());
    assert!(s.is_off() && s.camera.starts() == 1);
}

#[test]
fn the_chosen_camera_stays_chosen_and_a_gone_one_falls_back() {
    let s = Seen::new("cam-device");
    s.bench.app.show_settings();
    let window = s.bench.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    let state = window.global::<CameraState>();
    let names = |state: &CameraState| state.get_devices().iter().map(String::from).collect::<Vec<_>>();
    assert_eq!(names(&state), ["System's default", "Built-in camera", "Desk camera"]);
    assert_eq!(state.get_chosen(), 0);
    state.invoke_choose(2);
    assert_eq!((state.get_chosen(), s.camera.starts()), (2, 0), "choosing switches nothing on");
    assert_eq!(Settings::open(&s.bench.folder.join("settings.json")).get(&CAMERA), "Desk camera");
    s.on();
    assert_eq!(s.camera.on().as_deref(), Some("Desk camera"));
    // It is unplugged while it is on: off, and it says so. Nothing else is switched on by itself.
    s.camera.unplug("Desk camera");
    s.bench.until("off", |_| s.is_off());
    assert!(s.bench.status().contains("No camera"), "{}", s.bench.status());
    assert_eq!(s.camera.starts(), 1);
    // The next click takes the default.
    s.on();
    assert_eq!(s.camera.on().as_deref(), Some("Built-in camera"));
    s.bench.app.show_settings();
    assert_eq!(state.get_chosen(), 0);
}

#[test]
fn a_choice_means_the_camera_that_was_shown() {
    let s = Seen::new("cam-shown");
    s.bench.app.show_settings();
    let window = s.bench.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    // One goes away while the settings are open. The row the user picks still says "Desk camera".
    s.camera.unplug("Built-in camera");
    window.global::<CameraState>().invoke_choose(2);
    assert_eq!(Settings::open(&s.bench.folder.join("settings.json")).get(&CAMERA), "Desk camera");
}
