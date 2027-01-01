//! The card as the user meets it: real keys and clicks in the window, and a task thread that waits.
use super::*;
use helios_actions::{Assessment, Category, Level};
use helios_agent::{Answer, Question, Reply, Request};
use helios_core::id::TaskId;
use slint::{
    PhysicalSize, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::thread::{JoinHandle, sleep};

const RETURN: &str = "\n";

pub(super) fn request(category: Category) -> Request {
    Request {
        task: TaskId::new(),
        assessment: Assessment { level: Level::Ask, category, rule: "R00", always_asks: false, takes_a_hand: false },
        app: AppId("mail".into()),
        app_name: "Mail".into(),
        in_web_page: true,
        host: Some("example.com".into()),
        facts: vec![helios_agent::Fact { name: "To", value: "anna@example.com".into() }],
        typed: Some("Hi Anna\n\n".into()),
    }
}

impl Bench {
    /// With a task that is being worked on.
    pub(super) fn working(name: &str) -> Self {
        let b = Self::known(name);
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        b.desk.take_log();
        b
    }
    pub(super) fn start(&self, category: Category) -> JoinHandle<Answer> {
        let (approvals, token) = (self.app.approvals.clone(), self.app.model.borrow().signal.token());
        std::thread::spawn(move || approvals.ask(request(category), token))
    }
    pub(super) fn request(&self, category: Category) -> JoinHandle<Answer> {
        let asked = self.start(category);
        self.until("a card", |b| b.app.card_shown.get().is_some());
        asked
    }
    pub(super) fn question(&self, options: &[&str]) -> JoinHandle<Reply> {
        let model = self.app.model.borrow();
        let (approvals, token) = (model.approvals.clone(), model.signal.token());
        let question = Question { text: "Which one?".into(), options: options.iter().map(|option| option.to_string()).collect() };
        let asked = std::thread::spawn(move || approvals.question(question, token));
        drop(model);
        self.until("a card", |b| b.app.card_shown.get().is_some());
        asked
    }
    pub(super) fn until_ready(&self) {
        self.until("Allow can be pressed", |b| b.app.card_window.get_ready());
    }
    #[track_caller]
    pub(super) fn answer<T>(&self, asked: JoinHandle<T>) -> T {
        self.until("the card goes", |b| asked.is_finished() && b.app.card_shown.get().is_none());
        asked.join().unwrap()
    }
    fn window(&self) -> &slint::Window {
        let window = self.app.card_window.window();
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        window
    }
    fn press(&self, key: impl Into<SharedString>) {
        let key = key.into();
        self.window().dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
        self.window().dispatch_event(WindowEvent::KeyReleased { text: key });
    }
    fn with_command(&self, event: WindowEvent) {
        self.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Control.into() });
        self.window().dispatch_event(event);
        self.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Control.into() });
    }
    fn command_return(&self) {
        self.with_command(WindowEvent::KeyPressed { text: RETURN.into() });
    }
    /// Clicks where Allow once stands: at the right end of the last row, if there is no button for the whole task.
    fn click_allow(&self) {
        self.app.card_window.window().set_size(PhysicalSize::new(520, 600));
        self.click(440.0, 565.0);
    }
    fn click(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.window().dispatch_event(WindowEvent::PointerMoved { position });
        self.window().dispatch_event(WindowEvent::PointerPressed { position, button });
        self.window().dispatch_event(WindowEvent::PointerReleased { position, button });
    }
    /// Nothing the user did so far was an answer.
    #[track_caller]
    pub(super) fn still_asks<T>(&self, asked: &JoinHandle<T>, why: &str) {
        for _ in 0..20 {
            self.turn();
            sleep(Duration::from_millis(1));
        }
        assert!(!asked.is_finished() && self.app.card_shown.get().is_some(), "{why}");
    }
}

#[test]
fn shows_what_it_is_about_and_gives_the_keyboard_back() {
    let b = Bench::working("card-shows");
    let asked = b.request(Category::Send);
    let card = &b.app.card_window;
    assert_eq!((card.get_headline().as_str(), card.get_for_task().as_str()), ("Send this message?", ""));
    let typed: Vec<_> = slint::Model::iter(&card.get_typed()).collect();
    assert_eq!(typed, [helios_screens::TypedPart { text: "Hi Anna".into(), sign: helios_screens::KeySign::Return, count: 2 }]);
    let facts: Vec<_> = slint::Model::iter(&card.get_facts()).map(|fact| format!("{}: {}", fact.name, fact.value)).collect();
    assert_eq!(facts, ["App: Mail", "Site: example.com", "To: anna@example.com"]);
    assert_eq!(b.status(), "Waiting for you");
    assert!(b.desk.take_log().ends_with(&["float".into(), "come forward".into()]));
    b.until_ready();
    b.click_allow();
    assert_eq!(b.answer(asked), Answer::Once);
    assert!(b.desk.take_log().contains(&"back to Safari".into()), "the action needs its app in front");
    assert_ne!(b.status(), "Waiting for you");
}

#[test]
fn allow_pressed_too_early_does_nothing() {
    let b = Bench::working("card-early");
    let asked = b.request(Category::Send);
    assert!(!b.app.card_window.get_ready());
    b.click_allow();
    b.command_return();
    b.app.card_window.invoke_allow(false); // even if the window had let it through
    b.still_asks(&asked, "too early");
    b.until_ready();
    b.click_allow();
    assert_eq!(b.answer(asked), Answer::Once);
    let asked = b.request(Category::Send);
    b.until_ready();
    b.command_return();
    assert_eq!(b.answer(asked), Answer::Once);
}

/// Somebody types in another app when the card comes. None of that may be a yes.
#[test]
fn return_alone_allows_nothing() {
    let b = Bench::working("card-return");
    let asked = b.request(Category::Submit);
    b.until_ready();
    b.press(RETURN);
    b.press(" ");
    b.press("y");
    b.still_asks(&asked, "nothing is chosen at the start");
    b.with_command(WindowEvent::KeyPressRepeated { text: RETURN.into() });
    b.still_asks(&asked, "a key held down since before");
    assert_eq!(b.app.card_window.get_for_task(), "Allow on example.com for this task");
    // Field, Stop task, Don't allow, Allow once, Allow for this task.
    for _ in 0..4 {
        b.press(Key::Tab);
    }
    b.press(RETURN);
    b.press(Key::Tab);
    b.press(RETURN);
    b.still_asks(&asked, "not even with one of the two buttons chosen");
    b.press(" ");
    assert_eq!(b.answer(asked), Answer::ForTask, "the space bar presses what was chosen on purpose");
}

#[test]
fn escape_and_stop_task_stop_the_task() {
    for by_button in [false, true] {
        let b = Bench::working(&format!("card-escape-{by_button}"));
        let asked = b.request(Category::Send);
        if by_button {
            b.app.card_window.invoke_stop()
        } else {
            b.press(Key::Escape)
        }
        assert_eq!(b.answer(asked), Answer::No);
        assert_eq!(b.app.model.borrow().arbiter.stops(), 1);
    }
}

#[test]
fn something_else_instead() {
    let b = Bench::working("card-instead");
    let asked = b.request(Category::Send);
    b.until_ready();
    b.press(Key::Tab);
    for letter in ["B", "e", "n"] {
        b.press(letter);
    }
    b.command_return();
    b.click_allow();
    b.app.card_window.invoke_allow(false);
    b.still_asks(&asked, "whoever writes something else does not mean yes");
    b.press(RETURN);
    assert_eq!(b.answer(asked), Answer::Instead("Ben".into()));
}

#[test]
fn every_card_begins_anew() {
    let b = Bench::working("card-anew");
    let first = b.request(Category::Submit);
    b.until_ready();
    let front = b.app.card_shown.get();
    let second = b.start(Category::Delete);
    b.app.card_window.set_words("half a thought".into());
    b.app.card_window.invoke_refuse();
    b.until("the next card", |b| b.app.card_shown.get() > front);
    assert_eq!(first.join().unwrap(), Answer::No);
    let card = &b.app.card_window;
    assert!(!card.get_ready() && card.get_words().is_empty() && card.get_for_task().is_empty() && card.get_headline() == "Delete this?");
    b.click_allow();
    b.still_asks(&second, "the second half of a double click");
    b.app.card_window.invoke_refuse();
    assert_eq!(b.answer(second), Answer::No);
    let log = b.desk.take_log();
    // The second question may come a moment after the first was answered. Then the window has gone and come again, which is no harm.
    assert!(log.last().is_some_and(|line| line == "back to Safari"), "when the last one has gone: {log:?}");
}

#[test]
fn a_question_is_answered_with_an_option_or_in_words() {
    let b = Bench::working("card-question");
    let asked = b.question(&["Allow once", "The other"]);
    assert_eq!(b.app.card_window.get_headline(), "Helios has a question", "the words of the model are no title");
    b.press(RETURN);
    b.app.card_window.invoke_allow(false);
    b.still_asks(&asked, "nothing was chosen");
    b.press(Key::Tab);
    b.press(Key::DownArrow);
    b.press(Key::DownArrow);
    b.press(RETURN);
    assert_eq!(b.answer(asked), Reply::Option(1));
    let asked = b.question(&[]);
    assert_eq!(b.app.card_window.get_chosen(), -1);
    b.press(Key::Tab);
    b.press("7");
    b.press(RETURN);
    assert_eq!(b.answer(asked), Reply::Words("7".into()));
}

/// The user writes in the bar when the card comes. It must not take the keyboard away in the middle of a word.
#[test]
fn a_card_waits_until_the_bar_is_gone() {
    let b = Bench::working("card-bar");
    b.app.open_bar();
    *b.front.0.lock().unwrap() = other("Helios", std::process::id()); // the bar has the keyboard
    b.desk.take_log();
    let asked = b.start(Category::Send);
    b.until("it is asked", |b| b.app.model.borrow().card().is_some());
    sleep(tunables::ALLOW_WAITS);
    b.turn();
    assert!(b.app.card_shown.get().is_none() && b.app.bar_is_open.get() && b.desk.take_log().is_empty());
    b.app.close_bar(false);
    let log = b.desk.take_log();
    assert!(b.app.card_shown.get().is_some() && log.contains(&"come forward".into()) && !log.contains(&"back to Safari".into()), "{log:?}");
    b.app.card_window.invoke_allow(false);
    b.still_asks(&asked, "its time begins only now");
    b.until_ready();
    b.command_return();
    assert_eq!(b.answer(asked), Answer::Once);
    assert!(b.desk.take_log().contains(&"back to Safari".into()), "where the user was before the bar");
}

/// Whoever closes the bar or a dialog with a key or a click may press once more. That must not hit Allow behind it.
#[test]
fn allow_waits_again_after_the_bar_and_after_a_dialog() {
    let b = Bench::working("card-again");
    let asked = b.request(Category::Send);
    *b.front.0.lock().unwrap() = other("Helios", std::process::id());
    for with_bar in [true, false] {
        b.until_ready();
        b.desk.take_log();
        let is_covered = |b: &Bench| {
            b.app.card_window.invoke_allow(false);
            assert!(!b.app.card_window.get_ready() && b.app.approvals.card().is_some(), "with bar: {with_bar}");
        };
        if with_bar {
            b.app.open_bar();
            sleep(tunables::ALLOW_WAITS);
            is_covered(&b);
            b.app.close_bar(false);
        } else {
            b.app.ask(|_| {
                sleep(tunables::ALLOW_WAITS);
                is_covered(&b);
            });
        }
        assert!(b.desk.take_log().contains(&"come forward".into()));
        is_covered(&b);
        b.still_asks(&asked, "it has only just come back");
    }
    b.until_ready();
    b.command_return();
    assert_eq!(b.answer(asked), Answer::Once);
    assert!(b.desk.take_log().contains(&"back to Safari".into()));
}

/// The user goes to another window and types there. The card stays, but it has not been seen until it has the keyboard again.
#[test]
fn a_card_without_the_keyboard_cannot_be_allowed() {
    let b = Bench::working("card-keyboard");
    let asked = b.request(Category::Send);
    b.until_ready();
    b.desk.keyboard.set(false);
    b.desk.tell(DeskNews::KeyboardMoved);
    assert!(!b.app.card_window.get_ready(), "at once");
    b.turn();
    sleep(tunables::ALLOW_WAITS);
    b.app.card_window.invoke_allow(false);
    b.still_asks(&asked, "something else has the keyboard");
    assert!(!b.app.card_window.get_ready());
    b.desk.keyboard.set(true);
    b.desk.tell(DeskNews::KeyboardMoved);
    b.turn();
    b.app.card_window.invoke_allow(false);
    b.still_asks(&asked, "it has only just come back");
    b.until_ready();
    // There and back so fast that nobody could look in between.
    b.desk.tell(DeskNews::KeyboardMoved);
    b.desk.tell(DeskNews::KeyboardMoved);
    b.app.card_window.invoke_allow(false);
    b.still_asks(&asked, "it begins anew");
    b.until_ready();
    b.click_allow();
    assert_eq!(b.answer(asked), Answer::Once);
}

#[test]
fn a_card_waits_until_a_dialog_is_gone() {
    let b = Bench::working("card-after-dialog");
    let asked = b.app.ask(|_| {
        let asked = b.start(Category::Send);
        b.until("it is asked", |b| b.app.model.borrow().card().is_some());
        assert!(b.app.card_shown.get().is_none());
        asked
    });
    assert!(b.app.card_shown.get().is_some());
    b.app.card_window.invoke_refuse();
    assert_eq!(b.answer(asked), Answer::No);
}

#[test]
fn an_option_can_be_clicked() {
    let b = Bench::working("card-option");
    let asked = b.question(&["one", "two", "three"]);
    b.app.card_window.window().set_size(PhysicalSize::new(520, 328));
    b.click(150.0, 157.0);
    assert_eq!(b.app.card_window.get_chosen(), 1);
    b.click(475.0, 293.0);
    assert_eq!(b.answer(asked), Reply::Option(1));
}

/// The question "Quit anyway?" has to stand in front, and only a yes to it closes the card.
#[test]
fn quitting_closes_the_card_with_no() {
    let b = Bench::working("card-quit");
    let asked = b.request(Category::Send);
    b.desk.take_log();
    b.desk.answers.borrow_mut().push(false);
    assert!(!b.desk.tell(DeskNews::Quit));
    let log = b.desk.take_log();
    let place = |what: &str| log.iter().position(|line| line == what).unwrap_or_else(|| panic!("{what} is missing in {log:?}"));
    assert!(place("sink") < place("Helios is still working. Quit anyway?") && place("Helios is still working. Quit anyway?") < place("come forward"));
    b.still_asks(&asked, "the user stays");
    b.desk.answers.borrow_mut().push(true);
    assert!(b.desk.tell(DeskNews::Quit));
    assert_eq!(b.answer(asked), Answer::No);
}

/// A dialog that has nothing to do with the card still holds the task, and Escape belongs to the dialog.
#[test]
fn a_dialog_over_a_card_holds_the_task() {
    let b = Bench::working("card-dialog");
    let asked = b.request(Category::Send);
    let escape = Keys { code: keys::ESCAPE, modifiers: 0 };
    assert!(b.shortcuts.has(escape));
    assert!(b.app.ask(|_| b.app.model.borrow().arbiter.current().is_some() && !b.shortcuts.has(escape)));
    assert!(b.shortcuts.has(escape));
    b.app.card_window.invoke_refuse();
    assert_eq!(b.answer(asked), Answer::No);
}
