//! Talking to Helios as the user meets it. No microphone opens and nothing is heard: `FakeVoice` stands for all of it.
use super::*;
use helios_actions::Category;
use helios_agent::{Answer, Reply, TaskOrigin};
use helios_core::StopSignal;
use helios_core::settings::{PUSH_TO_TALK, VOICE_LANGUAGES};
use helios_engine::{Keeper, Model};
use helios_platform::{Computer, Mic};
use helios_screens::{OrbFace, VoiceSign};
use helios_voice::{OWN_WORDS, Refused, SPOKEN_REPLIES, SpokenReplies};
use std::thread::sleep;

const ESCAPE: Keys = Keys { code: keys::ESCAPE, modifiers: 0 };
/// What is said so soon after Helios has spoken could be Helios itself.
const NO_ECHO: Duration = Duration::from_millis(400);

fn orb_is_shown() -> bool {
    APP.with(|app| app.borrow().upgrade()).is_some_and(|app| app.voice.as_ref().unwrap().orb.window().is_visible())
}

impl Bench {
    pub(super) fn allowed(self) -> Self {
        self.permissions.set(|granted| (granted.microphone, granted.dictation) = (true, true));
        self.voice.watch(|| assert!(orb_is_shown(), "something listens or speaks without the orb"));
        self.desk.take_log();
        self
    }
    /// The user has just begun to talk to Helios.
    fn talking(self) -> Self {
        let b = self.allowed();
        b.app.toggle_voice();
        b.check();
        b.voice.tell(Mic::Open { echo_is_removed: true, device: Default::default() });
        b.hear();
        b
    }
    /// The orb is there exactly as long as something is open or speaks.
    #[track_caller]
    pub(super) fn check(&self) {
        let is_on = self.app.speaks_now() || self.voice.is_open();
        assert_eq!(orb_is_shown(), is_on, "open: {}, speaks: {}", self.voice.is_open(), self.app.speaks_now());
        assert!(is_on || !self.voice.is_playing());
        assert_eq!(self.app.voice.as_ref().unwrap().sign() != VoiceSign::Off, is_on, "the menu bar");
    }
    #[track_caller]
    fn hear(&self) {
        self.turn();
        self.check();
    }
    /// Somebody says this, and the dictation understands it.
    #[track_caller]
    fn says(&self, words: &str) {
        self.voice.talks();
        self.voice.pauses();
        self.hear();
        self.voice.understands(words, true);
        self.hear();
    }
    fn orb(&self) -> (OrbFace, String) {
        let orb = &self.app.voice.as_ref().unwrap().orb;
        (orb.get_face(), orb.get_words().into())
    }
    fn said(&self) -> Vec<String> {
        self.voice.take_log().into_iter().filter_map(|line| line.strip_prefix("say ").map(Into::into)).collect()
    }
    /// Everything that is being said now, to its end.
    #[track_caller]
    fn hears_out(&self) -> String {
        self.hear();
        let mut all = self.said();
        while self.app.speaks_now() {
            self.played();
            all.extend(self.said());
        }
        all.join(" ")
    }
    /// The sentence that plays ends.
    #[track_caller]
    fn played(&self) {
        self.voice.played();
        self.hear();
    }
    fn stops(&self) -> u64 {
        self.app.model.borrow().arbiter.stops()
    }
    fn hold(&self) -> Option<Hold> {
        self.app.model.borrow().arbiter.current()
    }
}

#[test]
fn the_orb_comes_first_and_goes_last() {
    let b = Bench::known("voice-orb").allowed();
    b.check();
    for end in ["corner", "menu", "escape", "microphone"] {
        b.app.command(Command::Talk);
        assert!(b.voice.is_open() && b.orb().0 == OrbFace::Opening, "nobody should speak into a deaf microphone");
        b.check();
        b.voice.tell(Mic::Open { echo_is_removed: true, device: Default::default() });
        b.hear();
        assert_eq!(b.orb(), (OrbFace::Listening, "Listening".into()));
        b.voice.talks();
        b.hear();
        b.voice.understands("Open the", false);
        b.hear();
        assert_eq!(b.orb(), (OrbFace::Hearing, "Open the".into()));
        assert!(b.app.voice.as_ref().unwrap().orb.get_loudness() > 0.5);
        match end {
            "corner" => {
                for at in [Point::new(500.0, 400.0), Point::new(999.0, 799.0)] {
                    b.desk.tell(DeskNews::Mouse { at, dragging: false });
                }
                b.until("closed by the corner", |b| !b.voice.is_open());
            }
            "menu" => b.app.command(Command::Talk),
            "escape" => b.shortcuts.press(ESCAPE),
            _ => b.voice.tell(Mic::Failed(Problem::new(ErrorCode::NoMicrophone))),
        }
        b.hear();
        assert!(!b.voice.is_open() && !orb_is_shown() && !b.shortcuts.has(ESCAPE), "{end}");
        assert_eq!((b.seen().len(), b.stops(), b.hold()), (0, 0, None), "half a sentence is no request, {end}");
    }
}

/// Nobody begins to talk by accident: the mouse has to stay in the corner until the orb has come free, and until then nothing listens.
#[test]
fn the_corner_has_to_be_held_until_the_orb_comes_free() {
    let throw = |b: &Bench| {
        for at in [Point::new(500.0, 400.0), Point::new(999.0, 799.0)] {
            b.desk.mouse_at.set(at);
            b.desk.tell(DeskNews::Mouse { at, dragging: false });
        }
        b.turn();
    };
    let taps = |b: &Bench| b.desk.take_log().iter().filter(|line| *line == "tap").count();
    let b = Bench::known("voice-pull").allowed();
    throw(&b);
    assert!(!b.voice.is_open() && !orb_is_shown(), "not yet");
    sleep(Duration::from_millis(150));
    b.turn();
    assert!(!b.voice.is_open());
    b.until("it has come free", |b| b.voice.is_open());
    assert!(taps(&b) > 2, "felt on the way");
    b.check();
    b.app.end_voice();
    // Somebody was only on the way to something else.
    let b = Bench::known("voice-pull-away").allowed();
    throw(&b);
    sleep(Duration::from_millis(100));
    b.turn();
    b.desk.mouse_at.set(Point::new(900.0, 700.0));
    for _ in 0..40 {
        b.turn();
        sleep(Duration::from_millis(20));
    }
    assert!(!b.voice.is_open() && !orb_is_shown() && taps(&b) < 5);
}

/// The app in front keeps the keyboard, and so does a card that has it.
#[test]
fn the_orb_takes_no_keyboard() {
    let b = Bench::working("voice-keyboard").allowed();
    b.desk.keyboard.set(false); // Safari has it
    b.app.toggle_voice();
    assert_eq!(b.desk.take_log(), ["hover"]);
    b.app.end_voice();
    let asked = b.request(Category::Send);
    b.desk.take_log();
    b.app.toggle_voice();
    assert_eq!(b.desk.take_log(), ["hover", "float", "come forward"], "back to the card");
    b.app.card_window.invoke_refuse();
    assert_eq!(b.answer(asked), Answer::No);
}

#[test]
fn a_spoken_request_goes_to_the_model_and_is_answered_aloud() {
    let b = Bench::known("voice-request").talking();
    b.says("How many files are there?");
    b.until("it runs", |b| b.seen().len() == 1);
    {
        let seen = b.worker.seen.lock().unwrap();
        assert_eq!((seen[0].1.origin, seen[0].1.starting_app.as_ref().unwrap().name.as_str()), (TaskOrigin::Spoken, "Safari"));
        assert_eq!(seen[0].1.request, "How many files are there?", "in the user's own words");
    }
    assert_eq!(b.orb().0, OrbFace::Thinking);
    b.end.send(Phase::Done("There are three. Two are new.".into())).unwrap();
    b.until("the answer", |b| b.status() == "There are three. Two are new.");
    b.hear();
    assert_eq!((b.orb().0, b.said()), (OrbFace::Speaking, vec!["There are three.".to_string(), "Two are new.".into()]));
    b.played();
    b.played();
    assert_eq!((b.orb().0, b.voice.is_open()), (OrbFace::Listening, true));
}

#[test]
fn say_that_again_gives_the_last_answer_once_more() {
    let b = Bench::known("voice-repeat").talking();
    b.says("How many files are there?");
    b.until("it runs", |b| b.seen().len() == 1);
    b.end.send(Phase::Done("There are three.".into())).unwrap();
    b.until("the answer", |b| b.status() == "There are three.");
    assert_eq!(b.hears_out(), "There are three.");
    // The answer is put away meanwhile.
    b.app.dismiss();
    sleep(NO_ECHO);
    b.says("Say that again.");
    assert_eq!(b.status(), "There are three.");
    assert_eq!(b.hears_out(), "There are three.");
    assert_eq!(b.seen().len(), 1, "nobody else is asked");
    // A longer sentence is an order like any other.
    sleep(NO_ECHO);
    b.says("say that again to Anna in the chat");
    b.until("the next", |b| b.seen().last() == Some(&("run", "say that again to Anna in the chat".into())));
    b.end.send(Phase::Done("Sent.".into())).unwrap();
    b.until("its answer", |b| b.status() == "Sent.");
    b.hears_out();
    // Typed, it is still said aloud, because it was said aloud.
    b.send("repeat that");
    b.app.close_bar(true);
    assert_eq!((b.hears_out().as_str(), b.seen().len()), ("Sent.", 2));
}

/// What was typed and answered on the screen is said aloud only to somebody who asks by voice.
#[test]
fn what_was_typed_is_said_again_aloud_only_to_a_voice() {
    let b = Bench::known("voice-repeat-typed").allowed();
    b.send("first");
    b.until("it runs", |b| b.seen().len() == 1);
    b.end.send(Phase::Done("Done it.".into())).unwrap();
    b.until("the end", |b| b.status() == "Done it.");
    b.app.close_bar(true);
    b.send("say that again");
    b.app.close_bar(true);
    b.hear();
    assert_eq!((b.said(), b.seen().len(), b.status().as_str()), (vec![], 1, "Done it."));
    b.app.toggle_voice();
    b.voice.tell(Mic::Open { echo_is_removed: true, device: Default::default() });
    b.hear();
    b.says("what did you say");
    assert_eq!((b.hears_out().as_str(), b.seen().len()), ("Done it.", 1));
}

#[test]
fn say_that_again_when_nothing_was_said() {
    let b = Bench::known("voice-repeat-nothing").talking();
    b.says("come again");
    assert_eq!((b.status().as_str(), b.hears_out().as_str(), b.seen().len()), (words::NOTHING_SAID, words::NOTHING_SAID, 0));
}

/// The task goes on, and the answer before it is given beside it.
#[test]
fn say_that_again_while_a_task_runs() {
    let b = Bench::known("voice-repeat-running").talking();
    b.says("first");
    b.until("it runs", |b| b.seen().len() == 1);
    b.end.send(Phase::Done("There.".into())).unwrap();
    b.until("the end", |b| b.status() == "There.");
    b.hears_out();
    sleep(NO_ECHO);
    b.says("second");
    b.until("it runs", |b| b.seen().len() == 2);
    sleep(NO_ECHO);
    b.says("say that again");
    assert_eq!((b.hears_out().as_str(), b.seen().len(), b.hold()), ("There.", 2, None));
    assert_eq!(b.app.model.borrow().activity().earlier, Some(Phase::Done("There.".into())));
}

#[test]
fn a_question_on_a_card_is_asked_again() {
    let b = Bench::known("voice-repeat-question").talking();
    b.says("open the report");
    b.until("it runs", |b| b.seen().len() == 1);
    let asked = b.question(&["The old one", "The new one"]);
    assert_eq!(b.hears_out(), "Which one? The old one The new one");
    sleep(NO_ECHO);
    b.says("say that again");
    assert_eq!(b.hears_out(), "Which one? The old one The new one");
    sleep(NO_ECHO);
    b.says("the second");
    assert_eq!(b.answer(asked), Reply::Words("the second".into()));
}

#[test]
fn what_is_said_aloud_follows_the_setting() {
    for (setting, expected) in [
        (SpokenReplies::Off, &[][..]),
        (SpokenReplies::Automatic, &[]),
        (SpokenReplies::ResultsAndQuestions, &["Done it."]),
        (SpokenReplies::Everything, &["Opening the folder", "Done it."]),
    ] {
        let b = Bench::working(&format!("voice-setting-{setting:?}")).allowed();
        b.app.settings.set(&SPOKEN_REPLIES, &setting).unwrap();
        b.end.send(Phase::Saying("Opening the folder".into())).unwrap();
        b.until("a step", |b| b.status() == "Opening the folder");
        b.end.send(Phase::Done("Done it.".into())).unwrap();
        b.until("the end", |b| b.status() == "Done it.");
        b.hear();
        while b.voice.is_playing() {
            b.played();
        }
        assert_eq!(b.said(), expected, "{setting:?}, and the request was typed");
        assert!(!orb_is_shown());
    }
}

/// The bar is still open after sending. Only somebody who writes needs quiet.
#[test]
fn speaks_while_the_bar_is_open_but_not_to_somebody_who_writes() {
    for (writes, expected) in [("", vec!["Done it.".to_string()]), ("and then", vec![])] {
        let b = Bench::known(&format!("voice-open-bar-{}", writes.len())).allowed();
        b.app.settings.set(&SPOKEN_REPLIES, &SpokenReplies::Everything).unwrap();
        b.send("first");
        b.until("it runs", |b| b.seen().len() == 1);
        b.app.bar_window.set_words(writes.into());
        b.end.send(Phase::Done("Done it.".into())).unwrap();
        b.until("the end", |b| b.status() == "Done it.");
        assert_eq!((b.said(), b.app.bar_is_open.get()), (expected, true), "{writes}");
    }
}

/// A task ends while Helios still speaks: the result follows, and the orb stays until the last word.
#[test]
fn a_task_that_ends_while_helios_speaks() {
    let b = Bench::working("voice-end").allowed();
    b.app.settings.set(&SPOKEN_REPLIES, &SpokenReplies::Everything).unwrap();
    b.ask("second", true);
    b.end.send(Phase::Saying("Opening the folder".into())).unwrap();
    b.until("it speaks", |b| b.voice.is_playing());
    // The next task begins in the same moment, so this answer is never the newest.
    b.end.send(Phase::Done("The first.".into())).unwrap();
    b.until("the second runs", |b| b.seen().len() == 2);
    b.end.send(Phase::Done("The second.".into())).unwrap();
    b.until("its end", |b| b.status() == "The second.");
    for _ in 0..3 {
        assert!(b.voice.is_playing() && orb_is_shown());
        b.played();
    }
    assert_eq!(b.said(), ["Opening the folder", "The first.", "The second."]);
    assert!(!orb_is_shown());
}

/// Somebody still speaks when the task ends. Helios does not talk over them, and the words become a task of their own.
#[test]
fn a_task_that_ends_while_somebody_speaks() {
    let b = Bench::known("voice-over").talking();
    b.says("first");
    b.until("it runs", |b| b.seen().len() == 1);
    b.voice.talks();
    b.hear();
    assert_eq!(b.hold(), None, "it works on while somebody speaks");
    b.end.send(Phase::Done("There.".into())).unwrap();
    b.until("the end", |b| b.status() == "There.");
    b.voice.pauses();
    b.hear();
    b.voice.understands("and the blue one", true);
    b.hear();
    assert_eq!(b.said(), Vec::<String>::new());
    b.until("the next", |b| b.seen().last() == Some(&("run", "and the blue one".into())));
}

#[test]
fn adds_to_the_task_and_commands_it() {
    let b = Bench::working("voice-commands").talking();
    b.says("the blue one");
    assert_eq!(b.seen().last(), Some(&("add", "the blue one".into())));
    b.says("pause");
    assert_eq!((b.hold(), b.status().as_str(), b.orb().0), (Some(Hold::Button), "Paused. You are in control.", OrbFace::Listening));
    b.says("and the red one");
    assert!(b.hold() == Some(Hold::Button) && b.orb().1.contains("continue"), "words alone do not end a pause");
    b.says("continue");
    b.voice.sound(-60.0, 20);
    b.hear();
    assert_eq!(b.hold(), None);
    b.says("let the helper do it");
    assert_eq!(b.orb().1, "No helper model is set.");
}

#[test]
fn stop_by_voice() {
    let b = Bench::working("voice-stop").talking();
    let reasons = Arc::new(Mutex::new(vec![]));
    let seen = reasons.clone();
    let _listens = b.app.model.borrow().signal.on_trip(move |reason| seen.lock().unwrap().push(reason));
    b.voice.talks();
    b.voice.pauses();
    b.hear();
    b.voice.understands("Stop!", true);
    b.app.hear_news(Instant::now());
    assert_eq!((b.stops(), reasons.lock().unwrap().as_slice()), (1, &[StopReason::Voice][..]), "when the order is carried out, not later");
    b.end.send(Phase::Stopped).unwrap();
    b.until("stopped", |b| b.status() == "Stopped" && b.hold().is_none());
    assert!(b.said().is_empty() && b.seen().len() == 1);
    // Only the task has ended. The talk goes on.
    b.check();
    assert!(b.voice.is_open() && orb_is_shown());
    b.says("How many files are there?");
    b.until("the next one runs", |b| b.seen().len() == 2);
    // Without a task the same word ends voice.
    b.end.send(Phase::Done("Three.".into())).unwrap();
    b.until("done", |b| b.status() == "Three.");
    while b.voice.is_playing() {
        b.played();
    }
    sleep(NO_ECHO);
    b.says("stop");
    assert!(!b.voice.is_open() && !orb_is_shown());
}

/// The task has ended, but not everything that belongs to the stop. What was said meanwhile waits, and "stop" is also for that.
#[test]
fn stop_also_stops_what_waits_for_the_stop() {
    let b = Bench::known("voice-stop-waits").talking();
    let model = || b.app.model.borrow_mut();
    // One part takes its time until `go` is dropped.
    let (go, waits) = mpsc::channel::<()>();
    let waits = Mutex::new(waits);
    model().emergency.register(StopPart::Input, move || _ = waits.lock().unwrap().recv_timeout(Duration::from_secs(1)));
    model().stopping_for_tests();
    b.hear();
    model().send(NewTask { origin: TaskOrigin::Spoken, ..NewTask::new("delete everything") });
    assert!(!model().is_running());
    b.says("stop");
    drop(go);
    b.until("everything has stopped", |b| b.hold().is_none());
    sleep(Duration::from_millis(50));
    b.hear();
    assert_eq!(b.seen().len(), 0, "it never begins");
}

/// Whatever stops the task, the user can go on talking. Words that were only half said before do not count.
#[test]
fn a_talk_goes_on_after_a_stop() {
    let b = Bench::working("voice-goes-on").talking();
    b.voice.talks();
    b.hear();
    b.voice.understands("and then", false);
    b.hear();
    b.app.status.invoke_stop();
    b.end.send(Phase::Stopped).unwrap();
    b.until("stopped", |b| b.status() == "Stopped" && b.hold().is_none());
    b.check();
    assert!(b.voice.is_open() && b.seen().len() == 1);
    // And a message can be put away without ending the talk.
    b.app.status.invoke_dismiss();
    assert!(!b.app.status.window().is_visible() && b.voice.is_open());
    // A screen that is locked ends it, because nobody sees the orb.
    b.app.model.borrow().arbiter.session(true);
    b.hear();
    assert!(!b.voice.is_open());
}

/// "Stop" without a task only ends voice, and the next task runs.
#[test]
fn stop_with_nothing_to_stop() {
    let b = Bench::known("voice-stop-idle").talking();
    b.says("never mind");
    assert!(!b.voice.is_open() && b.hold().is_none() && b.app.model.borrow().activity().phase == Phase::Idle);
    b.ask("first", false);
    b.until("it runs", |b| b.seen().len() == 1);
}

/// The first sentence is broken off, which looks like its end. The second one must not follow.
#[test]
fn nothing_is_said_after_a_stop() {
    let b = Bench::working("voice-sentences").allowed();
    b.app.settings.set(&SPOKEN_REPLIES, &SpokenReplies::Everything).unwrap();
    b.end.send(Phase::Saying("Opening the folder. Then the file. Then the print.".into())).unwrap();
    b.until("it speaks", |b| b.voice.is_playing());
    b.voice.take_log();
    b.shortcuts.press(ESCAPE);
    assert_eq!(b.stops(), 1);
    b.until("silent", |b| !b.voice.is_playing()); // from the thread of the stop
    b.hear();
    b.end.send(Phase::Stopped).unwrap();
    b.until("stopped", |b| b.status() == "Stopped");
    assert_eq!((b.said(), orb_is_shown()), (vec![], false));
}

/// The key stops the task that works. If it is paused or there is none, it ends only voice.
#[test]
fn escape_ends_what_there_is() {
    let b = Bench::working("voice-escape").talking();
    b.app.command(Command::Pause);
    assert!(b.shortcuts.has(ESCAPE));
    b.shortcuts.press(ESCAPE);
    b.hear();
    assert!(!b.voice.is_open() && b.stops() == 0 && b.app.model.borrow().is_running() && !b.shortcuts.has(ESCAPE));
    b.app.toggle_voice();
    b.app.command(Command::Resume);
    b.shortcuts.press(ESCAPE);
    assert_eq!(b.stops(), 1, "a task that goes on is stopped");
    b.hear();
    b.end.send(Phase::Stopped).unwrap();
    b.until("stopped", |b| b.status() == "Stopped" && b.hold().is_none());
    assert!(b.voice.is_open() && b.shortcuts.has(ESCAPE), "first the task");
    b.shortcuts.press(ESCAPE);
    b.hear();
    assert!(!b.voice.is_open() && b.stops() == 1 && !b.shortcuts.has(ESCAPE), "then voice");
    let b = Bench::known("voice-escape-new").talking();
    b.says("first");
    b.shortcuts.press(ESCAPE);
    assert_eq!(b.stops(), 1, "before the task only voice would have ended");
}

/// A talk that was begun by hand is answered by hand: no words allow anything, whether the card can be seen already or not.
#[test]
fn words_are_no_answer_to_a_card() {
    let b = Bench::working("voice-card").talking();
    let asked = b.start(Category::Send);
    while b.app.approvals.card().is_none() {
        sleep(Duration::from_millis(1));
    }
    b.voice.talks();
    b.voice.pauses();
    b.app.hear_news(Instant::now());
    assert!(b.app.card_shown.get().is_none(), "the windows do not know of it yet");
    b.voice.understands("yes, send it", true);
    b.app.hear_news(Instant::now());
    assert_eq!((b.seen().len(), b.orb().1.as_str()), (1, "Please confirm on the screen."), "nor is it an addition");
    b.until_ready();
    for words in ["yes", "allow", "go on", "approve it", "let the helper do it"] {
        b.says(words);
        b.still_asks(&asked, words);
        assert_eq!((b.orb().0, b.orb().1.as_str(), b.seen().len()), (OrbFace::Confirm, "Please confirm on the screen.", 1));
    }
    assert!(b.said().is_empty(), "it is only shown");
    b.says("stop");
    assert_eq!(b.answer(asked), Answer::No);
    assert_eq!((b.stops(), b.voice.is_open()), (1, true));
}

/// Whoever has asked by voice can also say yes by voice. The card is read to them, with what really stands on it.
#[test]
fn a_talk_by_voice_is_allowed_by_voice() {
    let b = Bench::known("voice-yes").talking();
    b.says("write to Anna");
    b.until("it runs", |b| b.seen().len() == 1);
    let asked = b.request(Category::Send);
    b.hear();
    let said = b.hears_out();
    assert!(said.starts_with("Send this message?") && ["Mail", "example.com", "anna@example.com", "Hi Anna"].iter().all(|part| said.contains(part)), "{said}");
    assert_eq!(b.orb().1, "Please say yes or no.");
    sleep(NO_ECHO);
    b.says("what is the weather like");
    b.still_asks(&asked, "that is no answer");
    b.hears_out();
    sleep(NO_ECHO);
    b.says("yes");
    assert_eq!(b.answer(asked), Answer::Once);
    assert_eq!(b.seen().len(), 1, "and it is no new wish");
}

#[test]
fn a_no_and_what_to_do_instead_can_be_said() {
    for (words, answer) in [("no", Answer::No), ("no, send it to Ben", Answer::Instead("send it to Ben".into()))] {
        let b = Bench::known("voice-no").talking();
        b.says("write to Anna");
        b.until("it runs", |b| b.seen().len() == 1);
        let asked = b.request(Category::Send);
        b.hear();
        b.hears_out();
        sleep(NO_ECHO);
        b.says(words);
        assert_eq!(b.answer(asked), answer, "{words}");
    }
}

/// Whoever has not heard what the card is about cannot say yes to it.
#[test]
fn a_card_that_was_not_read_aloud_takes_a_hand() {
    let b = Bench::known("voice-unread").talking();
    b.app.settings.set(&SPOKEN_REPLIES, &SpokenReplies::Off).unwrap();
    b.says("write to Anna");
    b.until("it runs", |b| b.seen().len() == 1);
    let asked = b.request(Category::Send);
    b.until_ready();
    b.says("yes");
    b.still_asks(&asked, "nothing was read");
    assert_eq!(b.orb().1, "Please confirm on the screen.");
    // Now it can be read, a moment late.
    b.app.settings.set(&SPOKEN_REPLIES, &SpokenReplies::Automatic).unwrap();
    b.app.tick_voice(Instant::now());
    assert!(b.app.card_for_voice().is_none(), "it has only just begun");
    assert!(b.hears_out().contains("anna@example.com") && b.app.card_for_voice().is_some());
    sleep(NO_ECHO);
    b.says("yes");
    assert_eq!(b.answer(asked), Answer::Once);
}

/// The task that began by voice is over. What asks now is something else.
#[test]
fn a_finished_talk_by_voice_allows_nothing_any_more() {
    let b = Bench::known("voice-stale").talking();
    b.says("write to Anna");
    b.until("it runs", |b| b.seen().len() == 1);
    assert!(b.app.model.borrow().began_aloud());
    b.end.send(Phase::Done("Done.".into())).unwrap();
    b.until("it is over", |b| !b.app.model.borrow().is_running());
    assert!(!b.app.model.borrow().began_aloud());
}

/// What is said to Helios goes to Helios. Another program that asks at that moment gets none of it.
#[test]
fn the_question_of_another_program_is_not_answered_by_voice() {
    let b = Bench::known("voice-guest-asks").talking();
    let (signal, approvals) = (StopSignal::default(), b.app.approvals.clone());
    let guest = approvals.for_guest("a program".into(), signal.clone());
    let stop = signal.token();
    let asked = std::thread::spawn(move || guest.question(helios_agent::Question { text: "What is your address?".into(), options: vec![] }, stop));
    b.until("a card", |b| b.app.card_shown.get().is_some());
    b.hears_out();
    sleep(NO_ECHO);
    b.says("open my mail");
    b.still_asks(&asked, "that was for Helios");
    assert_eq!(b.orb().1, "Please confirm on the screen.");
    signal.trip(helios_core::StopReason::Button);
    assert_ne!(asked.join().unwrap(), Reply::Words("open my mail".into()));
}

/// Another program asks for something in the middle of a talk. The user says yes to Helios and not to that.
#[test]
fn a_yes_by_voice_is_none_for_another_program() {
    let b = Bench::known("voice-guest").talking();
    b.says("write to Anna");
    b.until("it runs", |b| b.seen().len() == 1);
    b.hears_out();
    let (signal, approvals) = (StopSignal::default(), b.app.approvals.clone());
    let guest = approvals.for_guest("a program".into(), signal.clone());
    let (ask, stop) = (super::card::request(Category::Send), signal.token());
    let asked = std::thread::spawn(move || guest.ask(ask, stop));
    b.until("a card", |b| b.app.card_shown.get().is_some());
    assert_eq!(b.hears_out(), "", "nobody has asked for it, so it is not read out like a wish of the user");
    b.until_ready();
    b.says("yes");
    b.still_asks(&asked, "that was for Helios");
    b.app.card_window.invoke_refuse();
    assert_eq!(b.answer(asked), Answer::No);
}

/// Money and what is gone for good: the button is red, and only a hand presses it.
#[test]
fn what_takes_a_hand_is_never_allowed_by_voice() {
    for category in [Category::Purchase, Category::Delete, Category::Credential] {
        let b = Bench::known("voice-hand").talking();
        b.says("do it for me");
        b.until("it runs", |b| b.seen().len() == 1);
        let asked = b.request(category);
        b.hear();
        assert!(b.app.card_window.get_takes_a_hand());
        assert!(b.hears_out().contains("press the red button on the screen"));
        b.until_ready();
        sleep(NO_ECHO);
        b.says("yes");
        b.still_asks(&asked, "only a hand");
        b.hears_out();
        assert_eq!(b.orb().1, "Please confirm on the screen.");
        sleep(NO_ECHO);
        b.says("no");
        assert_eq!(b.answer(asked), Answer::No, "that can be said");
        assert_eq!(b.stops(), 0);
    }
}

/// The one exception: a login from the password manager, and only in a voice that is certainly the user's.
#[test]
fn a_login_can_be_allowed_by_the_users_own_voice_and_by_no_other() {
    use helios_platform::By;
    use helios_voiceprint::{Known, Voiceprint};
    let yes = "Yes, please do that for me now.";
    // Whose voice, whether Helios knows the user's, whether it is about a login, and whether that is enough.
    for (by, is_known, is_login, is_enough) in [
        (By::CertainlyUser, true, true, true),
        (By::User, true, true, false),
        (By::Unknown, true, true, false),
        (By::SomebodyElse, true, true, false),
        (By::CertainlyUser, false, true, false),
        (By::CertainlyUser, true, false, false),
    ] {
        let b = Bench::known("voice-login").talking();
        if is_known {
            let knows = helios_voice::Acquaintance::default();
            knows.set_user(Known::new(vec![Voiceprint::new(vec![1.0; 256]).unwrap()]));
            b.app.voice.as_ref().unwrap().control.borrow_mut().set_acquaintance(knows);
        }
        b.says("read my new mail");
        b.until("it runs", |b| b.seen().len() == 1);
        let (approvals, token) = {
            let model = b.app.model.borrow();
            (model.approvals.clone(), model.signal.token())
        };
        let mut request = super::card::request(Category::Credential);
        if is_login {
            request.facts = vec![helios_agent::Fact { name: "It comes from", value: "1Password".into() }];
        }
        assert_eq!(request.is_login(), is_login);
        let asked = std::thread::spawn(move || approvals.ask(request, token));
        b.until("a card", |b| b.app.card_shown.get().is_some());
        b.hear();
        assert!(b.app.card_window.get_takes_a_hand(), "the button stays red");
        let read = b.hears_out();
        assert_eq!(read.contains("Only your own voice counts"), is_known && is_login, "{read}");
        b.until_ready();
        sleep(NO_ECHO);
        b.voice.talks();
        b.voice.pauses();
        b.hear();
        b.voice.understands_by(yes, true, by);
        b.hear();
        if is_enough {
            assert_eq!(b.answer(asked), Answer::Once);
            continue;
        }
        b.still_asks(&asked, &format!("{by:?}, known: {is_known}, login: {is_login}"));
        b.hears_out();
        b.app.card_window.invoke_refuse();
        assert_eq!(b.answer(asked), Answer::No);
    }
}

/// A word about a task that was typed does not open the way for a yes.
#[test]
fn an_addition_by_voice_makes_no_talk_by_voice() {
    let b = Bench::working("voice-added").talking();
    b.says("use the blue one");
    let asked = b.request(Category::Send);
    b.until_ready();
    b.says("yes");
    b.still_asks(&asked, "it was begun by hand");
    b.says("stop");
    assert_eq!(b.answer(asked), Answer::No);
}

#[test]
fn asks_twice_more_when_nobody_answers() {
    let b = Bench::known("voice-again").talking();
    b.says("write to Anna");
    b.until("it runs", |b| b.seen().len() == 1);
    let asked = b.request(Category::Send);
    b.hear();
    b.hears_out();
    let mut now = Instant::now();
    let mut times = 0;
    for _ in 0..50 {
        now += Duration::from_secs(1);
        b.app.mind_silent_card(b.app.voice.as_ref().unwrap(), now);
        times += usize::from(b.hears_out() == "Please say yes or no.");
    }
    assert_eq!(times, 2);
    b.still_asks(&asked, "silence is no answer");
    b.says("no");
    assert_eq!(b.answer(asked), Answer::No);
}

#[test]
fn a_question_is_asked_and_answered_aloud() {
    let b = Bench::known("voice-question").talking();
    b.says("open the report");
    b.until("it runs", |b| b.seen().len() == 1);
    let asked = b.question(&["The old one", "The new one"]);
    b.hear();
    for _ in 0..3 {
        b.played();
    }
    assert_eq!(b.said(), ["Which one?", "The old one", "The new one"]);
    assert_eq!(b.orb(), (OrbFace::Listening, "What is your answer?".into()));
    sleep(NO_ECHO);
    b.says("the second");
    assert_eq!(b.answer(asked), Reply::Words("the second".into()));
    assert_eq!(b.seen().len(), 1);
}

/// The sound ends as soon as Helios falls silent, so it was Helios itself. Its answer goes on, and nobody is asked for anything.
#[test]
fn its_own_voice_is_no_order_and_no_reason_to_stop() {
    let b = Bench::known("voice-echo").talking();
    b.app.say(helios_voice::Reply::Result, "There are three files in the folder.", true);
    b.hear();
    b.says("delete all of them");
    assert_eq!((b.seen().len(), b.orb().1.as_str(), b.voice.is_playing()), (0, "", true));
}

#[test]
fn nobody_listens_behind_a_locked_screen() {
    let b = Bench::known("voice-lock").talking();
    let arbiter = b.app.model.borrow().arbiter.clone();
    arbiter.session(true);
    b.hear();
    assert!(!b.voice.is_open());
    b.app.toggle_voice();
    b.app.say(helios_voice::Reply::Result, "Done.", true);
    b.check();
    assert!(!b.voice.is_open() && b.said().is_empty());
    arbiter.session(false);
    b.app.toggle_voice();
    assert!(b.voice.is_open());
    // The pause from the first time still lasts, so nothing else tells of the second.
    arbiter.session(true);
    b.app.tick_voice(Instant::now());
    b.check();
    assert!(!b.voice.is_open());
}

#[test]
fn quitting_closes_the_microphone_first() {
    let b = Bench::known("voice-quit").talking();
    assert!(b.desk.tell(DeskNews::Quit) && !b.voice.is_open());
    b.check();
    let b = Bench::working("voice-quit-task").talking();
    b.desk.answers.borrow_mut().push(true);
    assert!(b.desk.tell(DeskNews::Quit) && !b.voice.is_open());
    b.check();
    let b = Bench::known("voice-drop").talking();
    let voice = b.voice.clone();
    drop(b);
    assert!(!voice.is_open(), "also if Helios just goes");
}

#[test]
fn ends_when_nobody_says_anything() {
    let b = Bench::known("voice-silence").talking();
    b.voice.sound(-60.0, 20);
    b.app.hear_news(Instant::now() + tunables::LISTEN_IDLE);
    b.check();
    assert!(!b.voice.is_open() && b.app.model.borrow().activity().phase == Phase::Idle, "and says nothing about it");
}

/// From talking to typing with a click on the orb, and back with the microphone in the bar.
#[test]
fn talking_and_typing_turn_into_each_other() {
    let b = Bench::known("voice-type").talking();
    b.voice.talks();
    b.hear();
    b.voice.understands("write a letter to", false);
    b.hear();
    b.app.voice.as_ref().unwrap().orb.invoke_pressed();
    b.hear();
    assert!(!b.voice.is_open() && b.app.bar_is_open.get());
    assert_eq!(b.app.bar_words(), "write a letter to ", "what was half said is not lost");
    assert_eq!(b.seen().len(), 0, "nor is it sent");
    b.app.bar_window.invoke_talk();
    b.check();
    assert!(b.voice.is_open() && !b.app.bar_is_open.get());
}

/// The orb holds a click back only if it is meant for the orb, and never one that Helios makes itself.
#[test]
fn clicks_go_through_the_orb_unless_they_are_for_it() {
    let b = Bench::known("voice-touch").talking();
    let clicks = |b: &Bench, at: Point| {
        b.desk.mouse_at.set(at);
        b.desk.take_log();
        b.app.tick_voice(Instant::now());
        b.desk.take_log()
    };
    // The free part of the display is 1000 wide and ends at 725.
    let (middle, beside) = (Point::new(1000.0 - 58.0, 725.0 - 58.0), Point::new(1000.0 - 118.0, 725.0 - 58.0));
    assert_eq!(clicks(&b, middle), ["touchable true"]);
    assert_eq!(clicks(&b, middle), Vec::<String>::new());
    assert_eq!(clicks(&b, beside), ["touchable false"]);
    clicks(&b, middle);
    b.says("How many files are there?");
    b.until("it runs", |b| b.seen().len() == 1);
    b.app.tick_voice(Instant::now());
    assert!(!b.app.voice.as_ref().unwrap().is_touchable.get(), "Helios may click there itself now");
    b.app.command(Command::Pause);
    b.app.tick_voice(Instant::now());
    assert!(b.app.voice.as_ref().unwrap().is_touchable.get(), "the user is in control");
    // It moves up with the Dock, and so does the place where it can be clicked.
    b.desk.dock.set(Some(Rect::new(200.0, 625.0, 600.0, 100.0)));
    b.until("the Dock is noticed", |b| b.app.dock.get().is_some());
    b.app.tick_voice(Instant::now());
    assert!(!b.app.voice.as_ref().unwrap().is_touchable.get());
}

/// From the bottom up: the orb, what Helios is doing, and the card. None of them covers another.
#[test]
fn nothing_covers_anything_else() {
    let b = Bench::known("voice-stack").allowed();
    b.ask("first", false);
    b.until("it runs", |b| b.seen().len() == 1);
    let orb = |b: &Bench| b.app.voice.as_ref().unwrap().takes(b.app.status_area().unwrap());
    let check = |b: &Bench, what: &str| {
        let (floor, status, card) = (b.app.floor(b.app.status_area().unwrap()), b.app.status_frame(), frame(b.app.card_window.window()));
        assert!(status.height > 20.0 && status.y + status.height <= floor - orb(b), "{what}: {status:?} on the orb");
        if b.app.card_shown.get().is_some() {
            assert!(card.height > 20.0 && card.y + card.height < status.y, "{what}: {card:?} on {status:?}");
        }
    };
    check(&b, "alone");
    b.app.toggle_voice();
    assert!(orb(&b) > 0.0);
    check(&b, "the orb has just come");
    b.desk.dock.set(Some(Rect::new(200.0, 625.0, 600.0, 100.0)));
    b.until("the Dock is noticed", |b| b.app.dock.get().is_some());
    check(&b, "with the Dock");
    b.desk.dock.set(None);
    b.until("it has gone again", |b| b.app.dock.get().is_none());
    let asked = b.request(Category::Submit);
    check(&b, "with a card");
    b.app.command(Command::Stop);
    b.answer(asked);
}

/// The hint would stand on what Helios is doing.
#[test]
fn the_orb_gives_its_hint_only_where_there_is_room() {
    let b = Bench::known("voice-hint").talking();
    let has_room = |b: &Bench| {
        b.app.tick_voice(Instant::now());
        b.app.voice.as_ref().unwrap().orb.get_has_room()
    };
    assert!(has_room(&b));
    b.says("How many files are there?");
    b.until("it runs", |b| b.seen().len() == 1);
    assert!(b.app.status.window().is_visible() && !has_room(&b));
}

/// What stands in the bar from the last time is not lost when somebody goes from talking to typing.
#[test]
fn what_was_said_comes_after_the_draft() {
    let b = Bench::known("voice-draft").allowed();
    b.app.open_bar();
    b.app.bar_window.set_words("half a thought".into());
    b.app.close_bar(false);
    let b = b.talking();
    b.voice.talks();
    b.hear();
    b.voice.understands("and the rest", false);
    b.hear();
    b.app.voice.as_ref().unwrap().orb.invoke_pressed();
    assert_eq!(b.app.bar_words(), "half a thought and the rest ");
}

/// "Stop. Open the notes instead." Both count.
#[test]
fn a_new_sentence_right_after_stop_is_heard() {
    let b = Bench::working("voice-stop-then").talking();
    b.voice.talks();
    b.voice.pauses();
    b.voice.talks(); // the next sentence has begun before "stop" was understood
    b.hear();
    b.voice.understands_earlier("stop");
    b.hear();
    assert_eq!(b.stops(), 1);
    b.voice.pauses();
    b.hear();
    b.voice.understands("open the notes instead", true);
    b.hear();
    b.end.send(Phase::Stopped).unwrap();
    b.until("the next one", |b| b.seen().last() == Some(&("run", "open the notes instead".into())));
}

/// The shortcut starts what the user has chosen, and the same one ends it.
#[test]
fn the_shortcut_can_start_voice() {
    let b = Bench::known("voice-shortcut").allowed();
    b.app.show_settings();
    b.app.windows.borrow().settings.as_ref().unwrap().invoke_set_opens(1);
    b.app.close_windows();
    b.app.summon();
    b.check();
    assert!(b.voice.is_open() && !b.app.bar_is_open.get());
    b.app.summon();
    b.check();
    assert!(!b.voice.is_open() && !b.app.bar_is_open.get());
    // From the bar it goes on to voice.
    b.app.open_bar();
    b.app.summon();
    assert!(b.voice.is_open() && !b.app.bar_is_open.get());
    b.app.end_voice();
    b.app.keep(&helios_core::settings::SHORTCUT_OPENS, helios_core::settings::Opens::Typing);
    b.app.summon();
    assert!(!b.voice.is_open() && b.app.bar_is_open.get());
}

/// Whoever types or answers a dialog does not talk to Helios.
#[test]
fn the_bar_and_dialogs_end_voice() {
    let b = Bench::known("voice-bar").talking();
    b.app.open_bar();
    b.check();
    assert!(!b.voice.is_open());
    b.app.bar_window.set_words("half a thought".into());
    b.desk.take_log();
    b.app.bar_window.invoke_talk();
    b.check();
    assert!(b.voice.is_open() && !b.app.bar_is_open.get());
    assert_eq!(b.desk.take_log(), ["back to Safari", "hover"], "and no window of Helios comes in between");
    b.app.ask(|_| assert!(!b.voice.is_open()));
    b.app.ask(|_| {
        b.app.toggle_voice();
        assert!(!b.voice.is_open(), "not in the middle of a dialog");
    });
    b.app.open_bar();
    assert_eq!(b.app.bar_window.get_words(), "half a thought");
    b.app.close_bar(false);
    b.app.say(helios_voice::Reply::Result, "There are three.", true);
    assert!(b.shortcuts.has(ESCAPE));
    b.app.ask(|_| {
        b.app.say(helios_voice::Reply::Result, "Two are new.", true);
        assert!(!b.shortcuts.has(ESCAPE) && !b.app.speaks_now(), "Escape belongs to the dialog");
    });
    b.check();
}

/// Held, the key that opens Helios talks; a short press is what it always was.
#[test]
fn holding_the_shortcut_talks_and_letting_go_sends() {
    let b = Bench::known("voice-hold").allowed();
    // The system tells the main thread through the event loop, which tests do not have.
    let key = |down| b.app.summon_key(down);
    key(true);
    assert!(!b.voice.is_open() && !b.app.bar_is_open.get(), "nobody knows yet which it is");
    key(false);
    assert!(b.app.bar_is_open.get() && !b.voice.is_open(), "a short press opens the bar");
    key(true);
    b.until("it listens", |b| b.voice.is_open());
    assert!(!b.app.bar_is_open.get());
    b.voice.tell(Mic::Open { echo_is_removed: true, device: Default::default() });
    b.voice.talks();
    b.voice.pauses();
    b.hear();
    key(false);
    assert!(!b.voice.is_open() && orb_is_shown(), "closed at once, and the words are still to come");
    b.voice.understands("open the report", true);
    b.until("sent", |b| b.seen().len() == 1);
    b.until("gone", |_| !orb_is_shown());
    assert_eq!(b.seen()[0].1, "open the report");
    // With the switch off the key acts when it goes down, as before.
    b.app.settings.set(&PUSH_TO_TALK, &false).unwrap();
    key(true);
    assert!(b.app.bar_is_open.get());
    key(false);
    assert!(b.app.bar_is_open.get());
}

/// Without the permission there is nothing to talk to, and letting go changes nothing.
#[test]
fn holding_the_shortcut_without_the_microphone_shows_what_is_missing() {
    let b = Bench::known("voice-hold-denied");
    b.app.summon_key(true);
    b.until("the page", |b| b.app.windows.borrow().main.as_ref().unwrap().get_page() == 2);
    b.app.summon_key(false);
    assert!(!b.voice.is_open() && !b.app.bar_is_open.get());
}

/// The languages of the computer are ticked until the user ticks others.
#[test]
fn the_languages_are_chosen_in_the_settings() {
    let b = Bench::known("voice-languages");
    b.app.show_settings();
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    let ticked = || settings.get_languages().iter().filter(|one| one.on).map(|one| one.name.to_string()).collect::<Vec<_>>();
    assert_eq!(ticked(), ["English", "German"]);
    assert_eq!(settings.get_languages_line(), "English, German. Without better listening, only English is heard.");
    let french = settings.get_languages().iter().position(|one| one.name == "French").unwrap();
    settings.invoke_toggle_language(french as i32);
    assert_eq!(ticked(), ["English", "French", "German"]);
    assert_eq!(b.app.settings.get(&VOICE_LANGUAGES), "en\nde\nfr");
    settings.invoke_toggle_language(french as i32);
    assert_eq!(ticked(), ["English", "German"]);
}

#[test]
fn the_words_of_the_user_are_kept_in_the_settings_and_count_for_the_next_sentence() {
    let b = Bench::known("voice-own-words").talking();
    b.app.show_settings();
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    let listed = || settings.get_own_words().iter().map(|one| format!("{} > {}", one.heard, one.meant)).collect::<Vec<_>>();
    let add = |heard: &str, meant: &str| {
        settings.set_own_heard(heard.into());
        settings.set_own_meant(meant.into());
        settings.invoke_add_own_word();
    };
    assert_eq!(listed(), Vec::<String>::new());
    add(" versus code ", "VS Code");
    add("anna", "Ana");
    assert_eq!(listed(), ["versus code > VS Code", "anna > Ana"]);
    assert_eq!((settings.get_own_heard().as_str(), settings.get_own_meant().as_str()), ("", ""), "ready for the next one");
    add("Stop", "go");
    assert_eq!((listed().len(), settings.get_own_words_problem().as_str()), (2, words::refused(Refused::Stops)));
    assert_eq!(settings.get_own_heard(), "Stop", "still there to be changed");
    settings.invoke_remove_own_word(1);
    assert_eq!((listed(), settings.get_own_words_problem().as_str()), (vec!["versus code > VS Code".to_string()], ""));
    assert_eq!(b.app.settings.get(&OWN_WORDS).all(), [("versus code".to_string(), "VS Code".to_string())]);
    // Changed while it listens, it counts from the next sentence.
    b.says("open versus code");
    b.until("it runs", |b| b.seen().len() == 1);
    assert_eq!(b.seen()[0], ("run", "open VS Code".into()));
}

/// The model of better listening, as if it were downloaded: the files have their size and take no room.
fn better_listening(name: &str, on: bool) -> (Shelf, std::path::PathBuf) {
    let folder = std::env::temp_dir().join(format!("helios-ears-{name}-{}", std::process::id()));
    let library = helios_models::Library { own: folder.clone(), shared: None };
    let entry = helios_models::catalog::dictation(FakeComputer.memory());
    for file in &entry.files {
        let place = library.place(file);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        std::fs::File::create(place).unwrap().set_len(file.bytes).unwrap();
    }
    let settings = Settings::open(&folder.join("settings.json"));
    if on {
        settings.set(&shelf::DICTATION, &entry.name).unwrap();
    }
    let cages = Arc::new(ScriptedServer::default());
    let keeper = Keeper::new(cages.clone(), "/engine".into(), folder.join("run"), |_| Ok(1));
    let fetch = Arc::new(helios_models::CagedFetch { cages, program: "/none".into() });
    (Shelf::dictation(library, keeper, Arc::new(FakeComputer), fetch, settings), folder)
}

/// The model that finds places stands below those that talk, and is switched on and off and deleted there.
#[test]
fn the_model_that_finds_places_is_offered_on_the_page_of_the_models() {
    let folder = std::env::temp_dir().join(format!("helios-pointer-{}", std::process::id()));
    let library = helios_models::Library { own: folder.clone(), shared: None };
    let entry = helios_models::catalog::pointing();
    for file in &entry.files {
        let place = library.place(file);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        std::fs::File::create(place).unwrap().set_len(file.bytes).unwrap();
    }
    let cages = Arc::new(ScriptedServer::default());
    let keeper = Keeper::new(cages.clone(), "/engine".into(), folder.join("run"), |_| Ok(1));
    let fetch = Arc::new(helios_models::CagedFetch { cages, program: "/none".into() });
    let settings = Settings::open(&folder.join("settings.json"));
    POINTER.set(Some(Shelf::pointing(library, keeper.clone(), Arc::new(FakeComputer), fetch, settings)));
    let b = Bench::known("pointer");
    b.app.show_main(Some(1));
    let standing = || b.app.windows.borrow().main.as_ref().unwrap().get_pointer().row_data(0).unwrap().standing;
    assert_eq!(standing(), helios_screens::Standing::Here);
    let change = |what| b.app.windows.borrow().main.as_ref().unwrap().invoke_change_pointer(what);
    change(2);
    assert_eq!((standing(), keeper.model().map(|model| model.name)), (helios_screens::Standing::On, Some("Deixis 4B".into())));
    change(3);
    assert!(standing() == helios_screens::Standing::Here && keeper.model().is_none());
    change(4);
    b.until("it is gone", |_| standing() == helios_screens::Standing::Away);
    std::fs::remove_dir_all(folder).unwrap();
}

/// With better listening on, this computer's own dictation has nothing to do, so nobody is asked to allow it.
#[test]
fn with_better_listening_only_the_microphone_is_asked_for() {
    let (ears, folder) = better_listening("only-mic", true);
    EARS.set(Some(ears.clone()));
    let b = Bench::known("voice-own-ears");
    let row = |b: &Bench| slint::Model::row_data(&b.app.windows.borrow().main.as_ref().unwrap().get_rows(), 2).unwrap();
    assert_eq!(row(&b).name, "Microphone");
    b.app.toggle_voice();
    assert!(!b.voice.is_open() && b.permissions.log().is_empty());
    b.app.ask_permission(2);
    assert_eq!(b.permissions.log(), ["ask Hearing"]);
    b.permissions.set(|granted| granted.microphone = true);
    b.desk.tell(DeskNews::CameToFront);
    b.app.access.borrow_mut().tick();
    assert!(!b.app.access.borrow().is_waiting(), "there is no second question");
    assert!(row(&b).good && row(&b).state == "Allowed");
    b.app.toggle_voice();
    assert!(b.voice.is_open());
    // Without the model the dictation of the system is needed again.
    b.app.change_dictation();
    b.turn();
    assert_eq!(row(&b).name, "Microphone and dictation");
    assert!(!b.voice.is_open() && !row(&b).good);
    b.app.toggle_voice();
    assert!(!b.voice.is_open());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn better_listening_takes_away_what_the_old_dictation_complained_about() {
    let (ears, folder) = better_listening("old-complaint", false);
    EARS.set(Some(ears));
    let b = Bench::known("voice-old-complaint").allowed();
    b.voice.refuse(Some(ErrorCode::VoiceFilesMissing));
    b.app.toggle_voice();
    b.check();
    b.app.act();
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    assert!(settings.get_voice_problem().contains("Dictation"));
    settings.invoke_change_dictation();
    assert!(settings.get_voice_problem().is_empty(), "{}", settings.get_voice_problem());
    let _ = std::fs::remove_dir_all(folder);
}

/// The first use shows what the permission is for. Only the button there makes the system ask, and nothing opens by itself.
#[test]
fn the_microphone_is_asked_for_at_the_first_use() {
    let b = Bench::known("voice-permission");
    let row = |b: &Bench| slint::Model::row_data(&b.app.windows.borrow().main.as_ref().unwrap().get_rows(), 2).unwrap();
    b.app.toggle_voice();
    b.check();
    assert!(b.app.windows.borrow().main.as_ref().unwrap().get_page() == 2 && !b.voice.is_open());
    assert!(b.permissions.log().is_empty() && row(&b).button == "Allow…" && !row(&b).good);
    b.app.ask_permission(2);
    assert_eq!(b.permissions.log(), ["ask Microphone"]);
    b.permissions.set(|granted| granted.microphone = true);
    assert!(b.app.access.borrow_mut().tick() && b.app.access.borrow().is_waiting(), "the second question is still open");
    b.app.toggle_voice();
    assert!(!b.voice.is_open() && !row(&b).good && row(&b).state == "Only one of the two is allowed.");
    b.permissions.set(|granted| granted.dictation = true);
    b.desk.tell(DeskNews::CameToFront);
    assert!(row(&b).good && row(&b).button.is_empty() && !b.voice.is_open());
    b.app.toggle_voice();
    assert!(b.voice.is_open());
}

#[test]
fn says_how_to_make_it_work() {
    let b = Bench::known("voice-fix").allowed();
    b.voice.refuse(Some(ErrorCode::VoiceFilesMissing));
    b.app.toggle_voice();
    b.check();
    assert_eq!((b.status().as_str(), b.app.status.get_button().as_str()), ("Voice needs a speech model.", "Set up voice"));
    b.app.act();
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    assert!(settings.get_voice_problem().contains("Dictation"));
    b.desk.take_log();
    settings.invoke_fix_voice();
    settings.invoke_change_voice();
    assert_eq!(b.desk.take_log(), ["page Dictation", "page Voice"]);
    b.voice.refuse(None);
    b.app.toggle_voice();
    assert!(b.voice.is_open() && settings.get_voice_problem().is_empty());
    settings.invoke_set_replies(3);
    assert_eq!(b.app.settings.get(&SPOKEN_REPLIES), SpokenReplies::Everything);
    assert_eq!(settings.get_replies(), 3);
}

/// Neither the task nor an answer that nobody has read yet may vanish behind it.
#[test]
fn a_broken_microphone_hides_nothing() {
    let b = Bench::working("voice-broken").talking();
    b.voice.tell(Mic::Failed(Problem::new(ErrorCode::AudioFailed)));
    b.hear();
    assert_eq!((b.status().as_str(), b.app.status.get_aside().as_str()), ("Thinking…", "The sound device stopped working."));
    b.end.send(Phase::Done("There it is.".into())).unwrap();
    b.until("the answer", |b| b.status() == "There it is.");
    b.app.toggle_voice();
    assert_eq!(b.app.status.get_aside(), "", "it works again");
    b.voice.tell(Mic::Failed(Problem::new(ErrorCode::NoMicrophone)));
    b.hear();
    assert_eq!((b.status().as_str(), b.app.status.get_aside().as_str()), ("There it is.", "No microphone found."));
    let b = Bench::known("voice-broken-twice").allowed();
    for _ in 0..2 {
        b.app.toggle_voice();
        b.voice.tell(Mic::Failed(Problem::new(ErrorCode::NoMicrophone)));
        b.hear();
        assert_eq!((b.status().as_str(), b.app.status.get_aside().as_str()), ("No microphone found.", ""), "said once is enough");
    }
}

// Whether what was said is meant for Helios

/// A model that judges, loaded, whose second slot says these things one after the other.
struct Judge {
    engine: helios_test::ScriptedEngine,
    keeper: Keeper,
    folder: std::path::PathBuf,
}
impl Drop for Judge {
    fn drop(&mut self) {
        self.keeper.end();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}
impl Judge {
    fn of(b: &Bench, name: &str, says: &[&str]) -> Self {
        let engine = helios_test::ScriptedEngine::default();
        engine.beside.lock().unwrap().extend(says.iter().map(|text| text.to_string()));
        let folder = std::env::temp_dir().join(format!("hv-{name}-{}", std::process::id()));
        let keeper = Keeper::new(Arc::new(engine.clone()), "/engine".into(), folder.clone(), |_| Ok(16_384)).with_beside();
        keeper.choose(Some(Model { name: "Holo".into(), weights: "/w".into(), vision: None, drafter: None, repairs: vec![] }));
        keeper.open();
        let signal = StopSignal::default();
        keeper.ready((&signal, signal.token())).unwrap();
        b.app.set_aside(helios_agent::aside::Aside::new(keeper.clone(), b.app.settings.clone()));
        Self { engine, keeper, folder }
    }
    fn asked(&self) -> usize {
        self.engine.asked.lock().unwrap().len()
    }
}

#[test]
fn a_mumble_is_dropped_without_a_word() {
    let b = Bench::working("voice-mumble").talking();
    let judge = Judge::of(&b, "mumble", &[r#"{"heard":"ignore"}"#]);
    b.says("hmm where did I put that");
    b.until("judged", |b| {
        b.hear();
        judge.asked() == 1 && b.hold().is_none() && b.orb().1.is_empty()
    });
    assert_eq!((b.seen().len(), b.orb(), b.app.status.window().is_visible()), (1, (OrbFace::Thinking, String::new()), true));
}

#[test]
fn a_request_goes_and_an_unfinished_one_waits() {
    let b = Bench::known("voice-judged").talking();
    let judge = Judge::of(&b, "judged", &[r#"{"heard":"wait"}"#, r#"{"heard":"go"}"#]);
    b.says("open the");
    b.until("judged", |b| judge.asked() == 1 && b.hold().is_none());
    assert_eq!((b.seen().len(), b.orb().1.as_str()), (0, "open the"), "it keeps listening");
    b.says("browser");
    b.until("it runs", |b| b.seen().last() == Some(&("run", "open the browser".into())));
}

/// Asked in the pause, it is there at the end, and the model is not asked a second time. For other words it is.
#[test]
fn what_was_asked_in_the_pause_is_not_asked_again() {
    for (name, early, asked) in [("early-same", "Open the browser", 1), ("early-other", "open the", 2)] {
        let b = Bench::known(&format!("voice-{name}")).talking();
        let judge = Judge::of(&b, name, &[r#"{"heard":"go"}"#, r#"{"heard":"go"}"#]);
        let beside = b.app.beside.get().unwrap();
        beside.judge_early(early);
        beside.judge_early(early);
        b.until("asked", |_| judge.asked() == 1);
        b.says("open the browser.");
        b.until("it runs", |b| b.seen().last() == Some(&("run", "open the browser.".into())));
        assert_eq!(judge.asked(), asked, "{name}");
    }
}

/// For somebody who only listens: what went wrong in everyday words, and never a long silence.
#[test]
fn with_simple_words_nobody_is_left_in_silence() {
    let simple = |name: &str| {
        let b = Bench::known(name).talking();
        b.app.settings.set(&helios_core::settings::SPEAKS_SIMPLY, &true).unwrap();
        b.says("play some music");
        b.until("it runs", |b| b.seen().len() == 1);
        b.said();
        b
    };
    let b = simple("voice-simple-works");
    let (voice, mut now) = (b.app.voice.as_ref().unwrap(), Instant::now());
    let mut heard = vec![];
    for second in 0..50 {
        b.app.mind_long_work(voice, now);
        if b.hears_out() == "I am still working on it." {
            heard.push(second);
        }
        now += Duration::from_secs(1);
    }
    assert!(heard.len() == 2 && heard[0] == 8 && (38..42).contains(&heard[1]), "{heard:?}");
    let asked = b.request(Category::Send);
    b.hears_out();
    b.app.mind_long_work(voice, now + Duration::from_secs(90));
    assert_eq!(b.hears_out(), "", "a card waits for the user and not the other way round");
    sleep(NO_ECHO);
    b.says("no");
    assert_eq!(b.answer(asked), Answer::No);

    let b = simple("voice-simple-fails");
    b.end.send(Phase::Failed(helios_core::Problem::about(ErrorCode::ControlNotAllowed, "Music"))).unwrap();
    b.until("it is over", |b| !b.app.model.borrow().is_running());
    assert_eq!(b.hears_out(), "I may not use Music yet. Somebody has to help with that on the screen.");
    assert_eq!(b.status(), "Helios is not allowed to use Music yet.", "whoever reads gets the exact words");

    // Without it everything is as before.
    let b = Bench::known("voice-not-simple").talking();
    b.says("play some music");
    b.until("it runs", |b| b.seen().len() == 1);
    b.app.mind_long_work(b.app.voice.as_ref().unwrap(), Instant::now());
    b.app.mind_long_work(b.app.voice.as_ref().unwrap(), Instant::now() + Duration::from_secs(60));
    assert_eq!(b.hears_out(), "");
}

/// "Yes?" is what it says when it is called, and "yes" is what it waits for now.
#[test]
fn called_beside_a_card_it_never_says_yes_itself() {
    let b = Bench::known("voice-called-card").talking();
    b.says("write to Anna");
    b.until("it runs", |b| b.seen().len() == 1);
    let asked = b.request(Category::Send);
    b.hears_out();
    sleep(NO_ECHO);
    b.says("Helios");
    assert_eq!(b.hears_out(), "Please say yes or no.");
    b.still_asks(&asked, "nobody has said anything about it");
    sleep(NO_ECHO);
    b.says("no");
    assert_eq!(b.answer(asked), Answer::No);
}

/// Three ways to change one's mind while a task runs.
#[test]
fn what_is_said_at_work_waits_comes_first_or_ends_it() {
    let b = Bench::working("voice-after").talking();
    let _judge = Judge::of(&b, "after", &[r#"{"heard":"after"}"#]);
    b.says("after that open my mail");
    b.until("it waits", |b| b.orb().1 == "I will do that afterwards.");
    assert_eq!((b.seen().len(), b.stops()), (1, 0), "the task goes on alone");
    b.end.send(Phase::Done("Done.".into())).unwrap();
    b.until("then it is its turn", |b| b.seen().last() == Some(&("run", "after that open my mail".into())));

    let b = Bench::working("voice-first").talking();
    let _judge = Judge::of(&b, "first", &[r#"{"heard":"first"}"#]);
    b.says("wait, first turn off the music");
    b.until("it is handed over", |b| b.seen().last() == Some(&("add", "wait, first turn off the music".into())));
    assert_eq!(b.stops(), 0);
    b.hear();
    b.until("and the task may go on", |b| b.hold().is_none());

    let b = Bench::working("voice-drop-it").talking();
    let _judge = Judge::of(&b, "drop-it", &[r#"{"heard":"drop"}"#]);
    b.says("you know what, don't bother");
    b.until("it is stopped", |b| b.stops() == 1);
    assert!(b.voice.is_open(), "the talk goes on");
}

/// Nothing about it says that the model is missing. The words count.
#[test]
fn without_an_answer_from_the_model_the_words_count() {
    let b = Bench::known("voice-unjudged").talking();
    let judge = Judge::of(&b, "unjudged", &["nonsense"]);
    b.says("open the browser");
    b.until("it runs", |b| b.seen().len() == 1);
    judge.keeper.end();
    b.says("and the mail");
    assert_eq!(b.seen().last(), Some(&("add", "and the mail".into())), "at once");
}

#[test]
fn the_answer_to_a_question_in_words_is_not_judged() {
    let b = Bench::known("voice-asked-back").talking();
    let judge = Judge::of(&b, "asked-back", &[r#"{"heard":"go"}"#]);
    b.says("open it");
    b.until("it runs", |b| b.seen().len() == 1);
    b.end.send(Phase::Done("Which one do you mean?".into())).unwrap();
    b.until("the question", |b| b.status() == "Which one do you mean?");
    while b.voice.is_playing() {
        b.played();
    }
    sleep(NO_ECHO);
    b.says("the blue one");
    b.until("it runs", |b| b.seen().last() == Some(&("run", "the blue one".into())));
    assert_eq!(judge.asked(), 1);
}

// Talking while it works

#[test]
fn a_question_is_answered_while_the_task_goes_on() {
    let b = Bench::working("voice-aside").talking();
    let judge = Judge::of(&b, "aside", &[r#"{"heard":"talk"}"#, r#"{"say":"Yes, I can hear you.","claims":"nothing"}"#]);
    b.says("can you hear me");
    b.until("the answer", |b| b.orb().1 == "Yes, I can hear you.");
    b.hear();
    assert_eq!((b.said(), b.hold(), b.seen().len()), (vec!["Yes, I can hear you.".to_string()], None, 1), "nothing went to the task");
    assert!(b.app.model.borrow().is_running());
    let asked = judge.engine.asked.lock().unwrap().clone();
    assert!(asked[0].contains("first") && asked[1].contains("first"), "it knows what the task is");
}

#[test]
fn an_answer_that_claims_something_is_not_said_and_the_task_gets_the_words() {
    let b = Bench::working("voice-claim").talking();
    let _judge = Judge::of(&b, "claim", &[r#"{"heard":"talk"}"#, r#"{"say":"I've sent it.","claims":"done"}"#]);
    b.says("did you send it");
    b.until("noted", |b| b.seen().last() == Some(&("add", "did you send it".into())));
    assert!(b.said().is_empty());
}

#[test]
fn another_wish_takes_the_place_of_the_task() {
    let b = Bench::working("voice-instead").talking();
    let _judge = Judge::of(&b, "instead", &[r#"{"heard":"instead"}"#]);
    let stops = b.stops();
    b.says("forget that, open my mail");
    b.until("stopping", |b| b.stops() == stops + 1);
    b.end.send(Phase::Stopped).unwrap();
    b.until("the new one", |b| b.seen().last() == Some(&("run", "forget that, open my mail".into())));
    b.check();
    assert!(b.voice.is_open(), "the talk goes on");
}

/// A stop after the question: no answer comes after it.
#[test]
fn no_answer_after_a_stop() {
    let b = Bench::working("voice-late-answer").talking();
    let judge = Judge::of(&b, "late-answer", &[r#"{"heard":"talk"}"#, r#"{"say":"Yes.","claims":"nothing"}"#]);
    b.says("can you hear me");
    b.until("asked", |_| judge.asked() >= 1);
    b.app.model.borrow_mut().stop();
    b.end.send(Phase::Stopped).unwrap();
    b.until("stopped", |b| b.status() == "Stopped" && b.hold().is_none());
    sleep(Duration::from_millis(50));
    b.hear();
    assert!(b.said().is_empty() && b.seen().len() == 1);
}

/// Also a stop that was spoken, which voice does not count as news.
#[test]
fn no_answer_after_a_spoken_stop() {
    let b = Bench::working("voice-stop-answer").talking();
    let judge = Judge::of(&b, "stop-answer", &[r#"{"heard":"talk"}"#, r#"{"say":"Yes.","claims":"nothing"}"#]);
    *judge.engine.slow.lock().unwrap() = Some("what you announced".into());
    b.says("can you hear me");
    b.until("the answer is being written", |_| judge.asked() == 2);
    b.says("stop");
    b.end.send(Phase::Stopped).unwrap();
    b.until("stopped", |b| b.status() == "Stopped" && b.hold().is_none());
    *judge.engine.slow.lock().unwrap() = None;
    sleep(Duration::from_millis(50));
    b.hear();
    assert!(b.said().is_empty() && b.seen().len() == 1 && b.orb().1 != "Yes.");
}

#[test]
fn a_hum_after_a_question_in_words_is_an_answer() {
    let b = Bench::known("voice-hum").talking();
    let judge = Judge::of(&b, "hum", &[r#"{"heard":"go"}"#, r#"{"heard":"ignore"}"#]);
    b.says("open it");
    b.until("it runs", |b| b.seen().len() == 1);
    b.end.send(Phase::Done("Should I open it?".into())).unwrap();
    b.until("the question", |b| b.status() == "Should I open it?");
    while b.voice.is_playing() {
        b.played();
    }
    sleep(NO_ECHO);
    b.says("Mm-hmm.");
    b.until("it runs", |b| b.seen().last() == Some(&("run", "Mm-hmm.".into())));
    assert_eq!(judge.asked(), 1);
}

/// Whoever can press nothing: it is switched on once, and from then on the name begins everything.
#[test]
fn called_by_its_name_it_begins_without_a_key_or_a_click() {
    let b = Bench::known("waits").allowed();
    b.app.show_settings();
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    assert!(!settings.get_waits_for_name(), "off until somebody wants it");
    settings.invoke_set_waits_for_name(true);
    b.voice.tell(Mic::Open { echo_is_removed: true, device: Default::default() });
    b.hear();
    assert_eq!((b.orb(), b.voice.is_open()), ((OrbFace::Waiting, String::new()), true));
    b.says("Could you pass me the salt?");
    assert_eq!((b.seen().len(), b.orb()), (0, (OrbFace::Waiting, String::new())), "nobody spoke to it");
    b.says("Helios!");
    assert_eq!(b.said(), ["Yes?"]);
    b.played();
    sleep(NO_ECHO * 2); // also on a busy computer
    b.says("Open my mail.");
    assert_eq!(b.seen().len(), 1);
}

/// With nobody there who could press anything, it has to come back by itself. But whoever ends it by hand wants it to be off.
#[test]
fn it_listens_for_its_name_again_by_itself() {
    let b = Bench::known("waits-again").allowed();
    b.app.settings.set(&helios_core::settings::WAITS_FOR_NAME, &true).unwrap();
    b.app.listen_again();
    assert!(b.voice.is_open(), "after the start");
    // A word ends the talk, and not the listening for good.
    b.voice.tell(Mic::Open { echo_is_removed: true, device: Default::default() });
    b.hear();
    b.says("Helios, stop.");
    assert_eq!((b.orb().0, b.voice.is_open()), (OrbFace::Waiting, true));
    b.voice.tell(Mic::Failed(Problem::new(ErrorCode::NoMicrophone)));
    b.hear();
    assert!(!b.voice.is_open());
    b.app.listen_again();
    assert!(b.voice.is_open(), "the microphone is back");
    b.app.toggle_voice();
    b.app.listen_again();
    assert!(!b.voice.is_open(), "ended by hand");
    b.app.toggle_voice();
    assert!(b.voice.is_open());
    // The stop key is a hand too.
    b.app.end_voice_by_hand();
    b.app.listen_again();
    assert!(!b.voice.is_open(), "ended with the key");
}

/// Off is off, also in the middle of a talk. It must not go on listening, and then to everything.
#[test]
fn switched_off_it_listens_to_nothing_any_more() {
    let b = Bench::known("waits-off").allowed();
    b.app.show_settings();
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    settings.invoke_set_waits_for_name(true);
    b.voice.tell(Mic::Open { echo_is_removed: true, device: Default::default() });
    b.hear();
    b.says("Helios!");
    assert!(b.voice.is_open());
    settings.invoke_set_waits_for_name(false);
    assert!(!b.voice.is_open());
    b.app.listen_again();
    assert!(!b.voice.is_open());
}

/// Every few seconds a window about a permission would be worse than silence.
#[test]
fn without_the_permission_it_bothers_nobody() {
    let b = Bench::known("waits-not");
    b.app.settings.set(&helios_core::settings::WAITS_FOR_NAME, &true).unwrap();
    b.desk.take_log();
    b.app.listen_again();
    assert!(!b.voice.is_open() && b.desk.take_log().is_empty());
}

/// It is planned while the user still speaks, so every new word goes to whoever plans, and none of them twice.
#[test]
fn half_a_sentence_goes_to_the_plan() {
    let b = Bench::known("early").talking();
    let begun = || b.worker.begun.lock().unwrap().clone();
    b.voice.talks();
    b.hear();
    for words in ["Open", "Open Mail", "Open Mail", "Open Mail and", "Open Mail and write"] {
        b.voice.understands(words, false);
        b.hear();
        sleep(Duration::from_millis(30));
    }
    assert_eq!(begun(), ["Open", "Open Mail", "Open Mail and", "Open Mail and write"]);
    b.voice.pauses();
    b.hear();
    b.voice.understands("Open Mail and write to Anna.", true);
    b.hear();
    b.until("the whole sentence is the order, as always", |b| b.seen().len() == 1);
}
