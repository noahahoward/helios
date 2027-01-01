//! All permissions in one go, on the pretended system.
use super::*;
use helios_core::settings::{ASKED_SCREEN, ASKING_GOES_ON};
use helios_screens::{AskRow, AskingState};

fn rows(asking: AskingState) -> Vec<AskRow> {
    asking.get_rows().iter().collect()
}

impl Bench {
    fn page(&self) -> helios_screens::MainWindow {
        self.app.windows.borrow().main.as_ref().unwrap().clone_strong()
    }
    fn welcome(&self) -> helios_screens::WelcomeWindow {
        self.app.windows.borrow().welcome.as_ref().unwrap().clone_strong()
    }
    fn state_of(&self, name: &str) -> String {
        let welcome = self.welcome();
        rows(welcome.global::<AskingState>()).into_iter().find(|row| row.name == name).unwrap().state.into()
    }
    fn asks(&self) -> Vec<String> {
        self.permissions.log().into_iter().filter(|line| !line.starts_with("look ")).collect()
    }
    /// As the timer would, each time after the look for a question of the system is back.
    fn tick(&self) {
        for _ in 0..2 {
            self.until("looked", |b| !b.app.is_looking_for_a_question());
            self.app.asking_tick();
        }
    }
    /// The user answers whatever is asked for, until nothing is.
    fn answer_all(&self, yes: bool) {
        for _ in 0..40 {
            let Some(what) = self.current() else { break };
            self.permissions.reply(what, yes);
            self.tick();
        }
    }
    fn current(&self) -> Option<Permission> {
        let welcome = self.welcome();
        let at = rows(welcome.global::<AskingState>()).iter().position(|row| row.now)?;
        Some(crate::asking::EVERYTHING[at])
    }
}

#[test]
fn one_button_asks_for_everything_and_opens_neither_microphone_nor_camera() {
    let camera = helios_test::FakeCamera::new();
    CAMERA_THERE.set(Some(camera.clone()));
    let b = Bench::new("ask-all", false, true);
    b.desk.keyboard.set(true);
    let welcome = b.welcome();
    let asking = welcome.global::<AskingState>();
    assert!(rows(asking).iter().all(|row| row.state == "Not asked yet" && row.chosen), "{:?}", b.asks());
    assert_eq!(b.asks(), Vec::<String>::new(), "looking at the page asks nothing");
    b.voice.take_log();
    b.welcome().global::<AskingState>().invoke_ask_all();
    assert!(b.welcome().global::<AskingState>().get_running());
    assert_eq!((b.current(), b.asks()), (Some(Permission::Desktop), vec!["ask Desktop".into()]));
    // The buttons of the single permissions and the camera's do nothing meanwhile.
    b.app.ask_permission(0);
    b.app.open_bar();
    b.app.bar_window.global::<helios_screens::CameraState>().invoke_toggle();
    assert_eq!(b.asks(), ["ask Desktop"], "never a second question");
    b.app.close_bar(false);
    b.answer_all(true);
    assert!(!b.welcome().global::<AskingState>().get_running());
    assert!(rows(b.welcome().global::<AskingState>()).iter().all(|row| row.state == "Allowed"));
    assert!(!b.welcome().global::<AskingState>().get_missing(), "then the button is gone");
    assert_eq!((camera.starts(), b.voice.is_open()), (0, false), "asking opens nothing");
    assert_eq!(b.voice.take_log(), Vec::<String>::new());
    assert!(b.welcome().global::<AskingState>().get_restart(), "apps and screen need a new start");
}

#[test]
fn a_no_goes_on_and_single_ones_can_be_left_out() {
    let b = Bench::new("ask-no", false, true);
    b.desk.keyboard.set(true);
    let asking = b.welcome();
    asking.global::<AskingState>().invoke_choose(0, false);
    assert!(!rows(asking.global::<AskingState>())[0].chosen);
    asking.global::<AskingState>().invoke_ask_all();
    assert_eq!(b.current(), Some(Permission::Documents), "the Desktop was left out");
    b.permissions.reply(Permission::Documents, false);
    b.tick();
    assert_eq!((b.current(), b.state_of("Documents folder")), (Some(Permission::Downloads), "Not allowed".into()));
    assert_eq!(b.state_of("Desktop folder"), "Not asked yet");
    b.welcome().global::<AskingState>().invoke_stop();
    assert!(!b.welcome().global::<AskingState>().get_running() && b.current().is_none());
}

#[test]
fn going_on_is_offered_only_while_no_question_is_open() {
    let b = Bench::new("ask-go-on", false, true);
    b.desk.keyboard.set(true);
    for _ in 0..3 {
        b.welcome().global::<AskingState>().invoke_choose(0, false);
    }
    b.welcome().global::<AskingState>().invoke_choose(1, false);
    b.welcome().global::<AskingState>().invoke_choose(2, false);
    b.around.asks.store(true, std::sync::atomic::Ordering::SeqCst);
    b.welcome().global::<AskingState>().invoke_ask_all();
    assert_eq!(b.current(), Some(Permission::Hearing));
    assert!(!b.welcome().global::<AskingState>().get_can_go_on());
    b.welcome().global::<AskingState>().invoke_go_on();
    assert_eq!(b.current(), Some(Permission::Hearing));
    b.around.asks.store(false, std::sync::atomic::Ordering::SeqCst);
    b.tick();
    assert!(b.welcome().global::<AskingState>().get_can_go_on());
    b.welcome().global::<AskingState>().invoke_go_on();
    assert_eq!(b.current(), Some(Permission::Speech));
}

#[test]
fn the_page_asks_again_only_for_what_is_missing() {
    let b = Bench::known("ask-again");
    b.desk.keyboard.set(true);
    for what in crate::asking::EVERYTHING {
        b.permissions.reply(what, !matches!(what, Permission::Documents | Permission::Camera));
    }
    b.app.show_main(Some(2));
    let page = b.page();
    assert_eq!(rows(page.global::<AskingState>()).iter().filter(|row| row.also).count(), 6);
    page.global::<AskingState>().invoke_ask_missing();
    assert_eq!(b.asks(), ["reset Documents", "ask Documents"]);
    b.permissions.reply(Permission::Documents, true);
    b.tick();
    assert_eq!(b.asks()[2..], ["reset Camera", "ask Camera"]);
    b.permissions.reply(Permission::Camera, true);
    b.tick();
    assert!(!page.global::<AskingState>().get_running() && !page.global::<AskingState>().get_restart());
}

#[test]
fn a_reset_asks_first_and_offers_a_new_start() {
    let b = Bench::known("reset");
    for what in crate::asking::EVERYTHING {
        b.permissions.reply(what, true);
    }
    b.app.settings.set(&ASKED_SCREEN, &true).unwrap();
    b.app.show_main(Some(2));
    b.desk.take_log();
    b.desk.answers.borrow_mut().push(false);
    b.page().global::<AskingState>().invoke_reset();
    assert_eq!(b.asks(), Vec::<String>::new(), "a no leaves everything as it was");
    assert_eq!(b.desk.take_log().iter().filter(|line| *line == "Reset permissions?").count(), 1);
    // The answers are taken from the end: yes to the reset, no to the new start.
    *b.desk.answers.borrow_mut() = vec![false, true];
    b.page().global::<AskingState>().invoke_reset();
    let resets = b.asks();
    assert_eq!(resets.len(), 10, "all but notifications: {resets:?}");
    assert!(resets.iter().all(|line| line.starts_with("reset ")));
    assert!(!b.app.settings.get(&ASKED_SCREEN));
    assert!(b.page().global::<AskingState>().get_restart() && !b.desk.take_log().contains(&"restart".into()));
    b.page().global::<AskingState>().invoke_start_again();
    assert!(b.desk.take_log().contains(&"restart".into()));
    assert!(!b.app.settings.get(&ASKING_GOES_ON), "not in the middle of the first start");
}

#[test]
fn a_new_start_in_the_first_start_goes_on_there() {
    let b = Bench::new("ask-restart", false, true);
    b.desk.keyboard.set(true);
    b.welcome().global::<AskingState>().invoke_start_again();
    assert!(b.app.settings.get(&ASKING_GOES_ON) && b.desk.take_log().contains(&"restart".into()));
    assert_eq!(b.app.goes_on_at(), Some(2));
    assert_eq!(b.app.goes_on_at(), None, "once");
}

/// Another program at work is as busy as a task: nothing is asked over it, and a reset ends it first.
#[test]
fn another_program_at_work_counts_as_busy() {
    let b = Bench::new("ask-guest", false, true);
    b.desk.keyboard.set(true);
    let shows = b.app.model.borrow().given().guests;
    shows.acting(1, Some("tool is using Helios: looking at Notes".into()));
    b.app.model.borrow_mut().pump();
    assert!(b.app.model.borrow().guest().is_some());
    b.desk.answers.borrow_mut().push(true); // "Helios is busy"
    b.welcome().global::<AskingState>().invoke_ask_all();
    assert!(!b.welcome().global::<AskingState>().get_running());
    assert_eq!(b.asks(), Vec::<String>::new());
    let stops = b.app.model.borrow().arbiter.stops();
    b.app.show_main(Some(2));
    // Taken from the end: yes to the reset, no to the new start.
    *b.desk.answers.borrow_mut() = vec![false, true];
    b.page().global::<AskingState>().invoke_reset();
    assert_eq!(b.app.model.borrow().arbiter.stops(), stops + 1, "stopped before anything is taken from under it");
}
