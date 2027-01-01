//! A model on a server of the user's own sees the screen and works in apps. Any other server outside gets nothing of it. The
//! server is pretended and so is the model here, which stands in when the server cannot be reached.
use super::*;
use helios_core::Json;
use helios_engine::Engines;
use helios_models::{Outside, outside::Job};
use helios_test::{FakeSecrets, ScriptedServer};

const LOW: &str = r#"{"risk":"low"}"#;
const STANDS_IN: &str = "Your server cannot be reached, so the model on this Mac does it.";

struct Own {
    b: Bench,
    server: ScriptedServer,
    outside: Outside,
}
impl Own {
    /// `server` says one after the other what is listed, and then refuses. "offline" and "refused" are what stands for themselves.
    fn new(name: &str, works: bool, elements: Vec<Element>, server: &[&str], here: &[&str]) -> Self {
        let mut b = plans(name, elements, here);
        let said = |text: &&str| if ["offline", "refused"].contains(text) { format!("{text}\n") } else { ScriptedServer::says(text) };
        let mut answers: Vec<String> = server.iter().map(said).collect();
        answers.extend(std::iter::repeat_n("refused\n".to_string(), 8));
        let server = ScriptedServer { here: b.engine.clone(), ..ScriptedServer::default() };
        server.answers.lock().unwrap().extend(answers);
        let settings = b.answers.settings.clone();
        let outside = Outside::new(Job::Model, Arc::new(server.clone()), "/x".into(), settings, Arc::new(FakeSecrets::default()));
        outside.set_address("https://api.example.com/v1").unwrap();
        outside.set_name("some-model").unwrap();
        outside.set_works(works).unwrap();
        assert!(outside.agree(&outside.notice().unwrap()));
        let answers = Arc::get_mut(&mut b.answers).expect("nothing runs yet");
        answers.engines = Engines::new(answers.engines.keeper.clone(), outside.clone());
        Self { b, server, outside }
    }
    /// What the server was sent, one text for each time.
    fn sent(&self) -> Vec<String> {
        self.server.heard.lock().unwrap().iter().map(|(_, body)| body.clone()).collect()
    }
    fn pressed(&self) -> Vec<String> {
        self.b.screen.log().into_iter().filter(|line| line.starts_with("press ")).collect()
    }
}

/// A button whose name is nowhere but on the screen.
fn zebra() -> Vec<Element> {
    vec![control(Role::Button, "Zebra stripes", 0), control(Role::Checkbox, "Wrap", 1)]
}
fn ticking(own: &Own) {
    own.b.screen.on_press("Zebra stripes", |world| {
        let states = &mut world.find("Wrap").unwrap().states;
        match states.iter().position(|state| *state == Is::On) {
            Some(at) => _ = states.remove(at),
            None => states.push(Is::On),
        }
    });
}
fn plan(steps: &[&str], then: &str) -> String {
    in_one_go("Pressed it.", steps, then)
}
const PRESS_IT: &str = r#"{"do":"click","label":"Zebra stripes"}"#;

fn failed(phase: &Phase) -> ErrorCode {
    let Phase::Failed(problem) = phase else { panic!("{phase:?}") };
    problem.code
}

#[test]
fn without_the_switch_nothing_of_the_screen_leaves() {
    let no = says("I cannot see your screen.");
    let own = Own::new("own-off", false, zebra(), &[&no, &no, &no, &no], &[]);
    let looks = std::sync::atomic::AtomicUsize::new(0);
    own.b.answers.read_ahead(None, &|| looks.fetch_add(1, SeqCst) < 5);
    assert_eq!(own.sent(), Vec::<String>::new(), "nothing is read ahead to it");
    from_here(&own.b, "click the button and tell me what is in this window");
    assert!(!own.sent().is_empty());
    for body in own.sent() {
        for word in ["Zebra", "Dash cams", "Brave", "begins:", "\"click\"", "temperature", "chat_template_kwargs"] {
            assert!(!body.contains(word), "{word} in {body}");
        }
    }
    assert!(own.pressed().is_empty() && own.b.asked().is_empty());
}

#[test]
fn an_order_is_planned_as_a_whole_and_done() {
    let own = Own::new("own-plan", true, zebra(), &[&plan(&[PRESS_IT], "done"), LOW], &[]);
    ticking(&own);
    assert_eq!(from_here(&own.b, "click zebra stripes"), done("Pressed it."), "{:?}", own.sent());
    assert_eq!(own.pressed(), ["press zebra stripes"]);
    assert!(own.b.asked().is_empty(), "nothing is asked of the model here");
    let sent = own.sent();
    assert!(sent[0].contains("Zebra stripes") && sent[0].contains("open_url") && sent[0].contains("\"maxItems\":10"), "{}", sent[0]);
    assert!(sent[1].contains("how bad it would be") && sent[1].contains("Zebra stripes"), "the second look is the server's too");
}

/// When the plan does not get there, every control has its number, and the server has to be allowed to name one.
#[test]
fn step_after_step_it_can_press_what_is_there() {
    let none = plan(&[], "look");
    let click = r#"{"say":"Pressing it.","do":"click","label":"Zebra stripes","on":"e1","expect":""}"#;
    let own = Own::new("own-steps", true, zebra(), &[&none, click, LOW, &says("Pressed."), &says("Pressed.")], &[]);
    ticking(&own);
    from_here(&own.b, "click zebra stripes");
    assert_eq!(own.pressed(), ["press zebra stripes"], "{:?}", own.sent());
    let asked = Json::parse(own.sent()[1].as_bytes()).unwrap();
    let schema = asked.get("response_format").and_then(|form| form.get("json_schema")?.get("schema")).unwrap().to_string();
    assert!(schema.contains("\"anyOf\"") && schema.contains("\"enum\":[\"click\"]") && schema.contains("\"e1\""), "{schema}");
}

#[test]
fn the_window_is_read_ahead_for_a_server_of_ones_own() {
    let own = Own::new("own-ahead", true, zebra(), &["x"], &[]);
    let looks = std::sync::atomic::AtomicUsize::new(0);
    own.b.answers.read_ahead(None, &|| looks.fetch_add(1, SeqCst) < 8);
    assert_eq!(own.sent().len(), 1);
    assert!(own.sent()[0].contains("Zebra stripes") && own.pressed().is_empty());
}

#[test]
fn the_camera_goes_to_no_server_also_with_the_switch() {
    let own = Own::new("own-camera", true, zebra(), &[], &[]);
    let task = NewTask { camera: Some(CameraPicture(b"frame".to_vec())), ..NewTask::new("what is this?") };
    let last = Mutex::new(Phase::Thinking);
    own.b.answers.run(task, own.b.signal.token(), &|phase| *lock(&last) = phase);
    assert_eq!(failed(&lock(&last)), ErrorCode::CameraStaysHere);
    assert_eq!(own.sent(), Vec::<String>::new());
}

/// A picture that is added while it works waits for its turn. It does not break the task.
#[test]
fn a_camera_picture_added_meanwhile_does_not_go_along() {
    let talk = r#"{"kind":"talk"}"#;
    let own = Own::new("own-added", true, zebra(), &[talk, &says("There is a button."), &says("There is a button.")], &[]);
    let answers = own.b.answers.clone();
    own.b.screen.before_read(1, move |_| {
        let added = NewTask { camera: Some(CameraPicture(b"frame".to_vec())), ..NewTask::new("and what is this?") };
        assert!(answers.add(added).is_none());
    });
    let phases = own.b.ask("what is around here?");
    // The order is answered, and only then comes what was added, which is refused like any picture for a server.
    assert!(phases.contains(&Phase::Answering("There is a button.".into())), "{phases:?}");
    assert!(own.sent().iter().all(|body| !body.contains("and what is this?") && !body.contains("data:image")));
}

#[test]
fn a_server_that_cannot_be_reached_is_stood_in_for_and_the_user_hears_it_once() {
    let own = Own::new("own-gone", true, zebra(), &["offline"], &[&plan(&[PRESS_IT], "done"), &plan(&[PRESS_IT], "done")]);
    ticking(&own);
    let first = from_here(&own.b, "click zebra stripes");
    assert_eq!(first, done(&format!("{STANDS_IN} Pressed it.")), "{:?}", own.b.asked());
    assert_eq!(own.pressed(), ["press zebra stripes"]);
    assert_eq!(own.b.answers.engines.answering_outside(), None);
    assert_eq!(from_here(&own.b, "click zebra stripes"), done("Pressed it."), "not told again");
    assert_eq!(own.sent().len(), 1, "and the server is left alone");
}

/// The read-ahead may be the first to find out. The user still hears it.
#[test]
fn what_the_read_ahead_found_out_is_still_told() {
    let own = Own::new("own-ahead-gone", true, zebra(), &["offline"], &[&plan(&[PRESS_IT], "done")]);
    ticking(&own);
    let looks = std::sync::atomic::AtomicUsize::new(0);
    own.b.answers.read_ahead(None, &|| looks.fetch_add(1, SeqCst) < 3);
    assert_eq!(from_here(&own.b, "click zebra stripes"), done(&format!("{STANDS_IN} Pressed it.")));
    assert_eq!(own.sent().len(), 1);
}

#[test]
fn a_plain_server_that_cannot_be_reached_is_not_stood_in_for() {
    let own = Own::new("own-plain-gone", false, zebra(), &["offline"], &[&says("I am here.")]);
    assert_eq!(failed(&from_here(&own.b, "what is the sun?")), ErrorCode::OutsideUnreachable);
    assert!(own.b.asked().is_empty());
}

/// What the server has begun is not begun again by somebody else.
#[test]
fn nothing_is_taken_over_once_something_was_done() {
    let own = Own::new("own-half", true, zebra(), &[&plan(&[PRESS_IT], "look"), LOW, "offline"], &[&plan(&[PRESS_IT], "done")]);
    ticking(&own);
    assert_eq!(failed(&from_here(&own.b, "click zebra stripes and then the next thing")), ErrorCode::OutsideUnreachable);
    assert_eq!(own.pressed(), ["press zebra stripes"]);
    assert!(own.b.asked().is_empty());
}

/// A page that a plan has opened leaves no line behind. That the server had answered is what holds.
#[test]
fn nothing_is_taken_over_after_a_plan_has_opened_a_page() {
    let page = r#"{"do":"open_url","url":"https://example.com"}"#;
    let own = Own::new("own-url", true, zebra(), &[&plan(&[page], "look"), "offline"], &[&says("I am here.")]);
    assert_eq!(failed(&from_here(&own.b, "look at https://example.com and then the next thing")), ErrorCode::OutsideUnreachable);
    assert_eq!(own.b.did(), ["page https://example.com"]);
    assert!(own.b.asked().is_empty());
}

/// Each time the server is tried again, what was talked about with the model here is not lost over it.
#[test]
fn the_talk_goes_on_while_the_server_stays_gone() {
    let talk = r#"{"kind":"talk"}"#;
    let here = [talk, &says("It is the Okapi."), talk, &says("Yes.")];
    let own = Own::new("own-talk", true, zebra(), &["offline", "offline"], &here);
    own.b.answers.engines.stay_away(Duration::from_millis(50));
    from_here(&own.b, "which animal has stripes on its legs?");
    thread::sleep(Duration::from_millis(80));
    from_here(&own.b, "is it shy?");
    assert_eq!(own.sent().len(), 2, "it was tried again");
    let last = own.b.asked().pop().unwrap();
    assert!(last.contains("It is the Okapi."), "{last}");
    assert_eq!(last.matches("is it shy?").count(), 1, "{last}");
}

/// Nor what Helios has done by itself before any model was asked.
#[test]
fn nothing_is_taken_over_once_helios_has_opened_a_page() {
    let own = Own::new("own-page", true, zebra(), &["offline", "offline"], &[&says("I am here.")]);
    assert_eq!(failed(&from_here(&own.b, "search youtube for funny otters and play one")), ErrorCode::OutsideUnreachable);
    assert_eq!(own.b.did().len(), 1, "the page was opened");
    assert!(own.b.asked().is_empty());
}

#[test]
fn nothing_is_taken_over_after_the_first_of_two_orders() {
    let own = Own::new("own-second", true, zebra(), &["offline"], &[&says("I am here.")]);
    let end = from_here(&own.b, "move this window to the left and click zebra stripes");
    assert!(matches!(&end, Phase::NotDone(text) if text.contains("cannot be reached")), "{end:?}");
    assert!(matches!(&end, Phase::NotDone(text) if !text.starts_with("It did not work")), "the first part was done: {end:?}");
    assert!(own.b.asked().is_empty());
}

/// A second look that does not come is a doubt, and then the user is asked.
#[test]
fn without_a_second_look_from_the_server_the_user_is_asked() {
    for (name, look) in [("look-gone", "offline"), ("look-no", "refused"), ("look-odd", "perhaps"), ("look-high", r#"{"risk":"high"}"#)] {
        let own = Own::new(name, true, zebra(), &[&plan(&[PRESS_IT], "done"), look, &says("You said no."), &says("You said no.")], &[]);
        let cards = cards_said_no_to(&own.b);
        from_here(&own.b, "click zebra stripes");
        assert_eq!(lock(&cards).len(), 1, "{name}: {:?}", own.sent());
        assert!(own.pressed().is_empty(), "{name}");
    }
}

/// The user says no to every card. Returns how many there were.
fn cards_said_no_to(b: &Bench) -> Arc<Mutex<Vec<u64>>> {
    let (approvals, seen) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])));
    let notes = seen.clone();
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        if lock(&notes).contains(&card.number) {
            return;
        }
        lock(&notes).push(card.number);
        let approvals = approvals.clone();
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
            approvals.answer(card.number, crate::Answer::No);
        });
    });
    seen
}

#[test]
fn the_switch_that_is_taken_back_takes_the_screen_back() {
    let own = Own::new("own-back", true, zebra(), &[&says("I cannot see it.")], &[]);
    own.outside.set_works(false).unwrap();
    assert!(own.outside.on().is_none(), "and nothing goes there until the user has agreed again");
    assert!(own.outside.agree(&own.outside.notice().unwrap()));
    from_here(&own.b, "what is in this window?");
    assert!(own.sent().iter().all(|body| !body.contains("Zebra")));
}
