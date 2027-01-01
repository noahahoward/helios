//! What has worked once is done again without the model.
use super::*;
use crate::habits::Habits;

fn file(b: &Bench) -> PathBuf {
    b.folder.join("actions.json")
}
fn saved(b: &Bench) -> String {
    fs::read_to_string(file(b)).unwrap_or_default()
}
/// As after a new start of Helios.
fn restart(b: &mut Bench) {
    let habits = Habits::open(&file(b));
    Arc::get_mut(&mut b.answers).unwrap().habits = Some(habits);
}
fn does(action: &str) -> String {
    format!(r#"{{"say":"",{action},"expect":""}}"#)
}
fn says_done() -> String {
    r#"{"say":"","do":"answer","text":"Done.","claims":"done"}"#.into()
}
/// A film on a page: its one button is "Pause" while it runs, and the time goes on.
fn player(label: &str) -> Element {
    let button = control(Role::Button, label, 0);
    Element { in_page: true, page: "https://www.youtube.com/watch?v=secretvideo".into(), around: "window/group A film of Anna Smith".into(), ..button }
}
fn film(b: &Bench) {
    let mut world = b.screen.world();
    world.tree.window.as_mut().unwrap().title = "Holiday with Anna - YouTube".into();
    world.tree.elements = vec![player("Pause (k)"), control(Role::Text, "anna@example.com", 3)];
    drop(world);
    for (from, to) in [("Pause (k)", "Play (k)"), ("Play (k)", "Pause (k)")] {
        b.screen.on_press(from, move |world| *world.find(from).unwrap() = player(to));
    }
}
/// Teaches "pause the video" and leaves the film running again.
fn taught(name: &str, more: &[&str]) -> Bench {
    let click = does(r#""do":"click","on":"e1""#);
    let script: Vec<String> = [click, says_done()].into_iter().chain(more.iter().map(|one| one.to_string())).collect();
    let b = Bench::new(name, vec![], &script.iter().map(String::as_str).collect::<Vec<_>>());
    film(&b);
    assert_eq!(b.last("Pause the video, please."), done("Done."));
    assert_eq!(b.screen.log(), ["press pause (k)"]);
    b.screen.world().tree.elements[0] = player("Pause (k)");
    b
}

#[test]
fn the_second_time_no_model_is_asked_and_nothing_private_is_kept() {
    let b = taught("habit", &[]);
    let text = saved(&b);
    assert!(text.contains(r#""wish":"pause video""#) && text.contains(r#""host":"youtube.com""#) && text.contains(r#""after":"Play""#), "{text}");
    for private in ["Anna", "anna", "Holiday", "secretvideo", "watch", "example"] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(file(&b)).unwrap().permissions()) & 0o777, 0o600);
    let asked = b.asked().len();
    assert_eq!(b.last("can you pause my video"), done("Done."));
    assert_eq!((b.screen.log(), b.asked().len()), (vec!["press pause (k)".to_string()], asked));
    assert!(saved(&b).contains(r#""uses":2"#));
}

#[test]
fn it_is_there_after_a_restart_and_needs_no_engine() {
    let b = taught("habit-restart", &[]);
    let other = Bench::new("habit-restarted", vec![], &[]);
    fs::copy(file(&b), file(&other)).unwrap();
    let mut other = other;
    restart(&mut other);
    film(&other);
    assert_eq!(other.last("pause the video"), done("Done."));
    assert_eq!((other.screen.log(), other.asked().len()), (vec!["press pause (k)".to_string()], 0));
}

#[test]
fn what_is_so_already_is_not_undone() {
    let b = taught("habit-already", &[]);
    b.screen.world().tree.elements[0] = player("Play (k)");
    let asked = b.asked().len();
    assert_eq!(b.last("pause the video"), done("It is so already."));
    assert_eq!((b.screen.log(), b.asked().len()), (vec![], asked));
}

#[test]
fn two_that_could_be_meant_press_nothing_and_after_two_failures_it_is_forgotten() {
    let not = r#"{"say":"","do":"answer","text":"I cannot.","claims":"not done"}"#;
    let b = taught("habit-two", &[not; 4]);
    let second = Element { frame: helios_core::Rect::new(300.0, 20.0, 100.0, 20.0), ..player("Pause (k)") };
    b.screen.world().tree.elements.push(second);
    assert_eq!(b.last("pause the video"), done("I cannot."));
    assert!(saved(&b).contains("pause video"));
    assert_eq!(b.last("pause the video"), done("I cannot."));
    assert!(b.screen.log().is_empty() && !saved(&b).contains("pause video"), "{}", saved(&b));
}

/// A time that goes on is no proof that the film has stopped.
#[test]
fn what_only_seems_to_have_worked_is_neither_saved_nor_believed() {
    let click = does(r#""do":"click","on":"e1""#);
    let b = Bench::new("habit-tick", vec![], &[&click, &says_done()]);
    let slider = |at: &str| Element { value: Some(at.into()), ..control(Role::Slider, "Seek", 2) };
    b.screen.world().tree.elements = vec![player("Pause"), slider("0:01")];
    b.screen.on_press("Pause", move |world| *world.find("Seek").unwrap() = slider("0:02"));
    assert_eq!(b.last("pause the video"), done("Done."));
    assert_eq!(saved(&b), "");
}

/// The button changes only after the replay has given up on it: the model must not press it back.
#[test]
fn after_giving_up_the_model_knows_what_was_done_and_does_not_press_again() {
    let click = does(r#""do":"click","on":"e4""#); // "Play" is new, so it has a number of its own
    let b = taught("habit-late", &[&click, &says_done()]);
    b.screen.world().on_press.clear();
    b.screen.world().tree.elements.push(control(Role::Slider, "Seek", 2));
    b.screen.on_press("Pause (k)", |world| world.find("Seek").unwrap().value = Some("0:02".into()));
    let asked = b.asked().len();
    let task = NewTask { starting_app: Some(b.screen.world().tree.app.clone()), ..NewTask::new("pause the video") };
    b.answers.run(task, b.signal.token(), &|phase| {
        // The first thing after giving up, before the model looks.
        if phase == Phase::Thinking {
            b.screen.world().tree.elements[0] = player("Play (k)");
        }
    });
    let after = b.asked();
    assert!(after[asked].contains("saved action") && after[asked].contains("clicked"), "{}", after[asked]);
    assert!(after[asked + 1].contains("you have just pressed this"), "{}", after[asked + 1]);
    assert_eq!(b.screen.log(), ["press pause (k)"]);
}

#[test]
fn an_approval_is_asked_every_time_also_for_a_file_edited_by_hand() {
    let mut b = taught("habit-send", &[]);
    let text = saved(&b).replace("Pause", "Send").replace("Play", "Sent").replace("pause video", "send video");
    fs::write(file(&b), text).unwrap();
    restart(&mut b);
    b.screen.world().tree.elements[0] = player("Send");
    let (approvals, signal) = (b.approvals.clone(), b.signal.clone());
    let asked = Arc::new(AtomicBool::new(false));
    let was = asked.clone();
    let answering = thread::spawn(move || {
        for _ in 0..400 {
            if approvals.is_open() {
                was.store(true, SeqCst);
                signal.trip(StopReason::Button);
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
    b.ask("send the video");
    answering.join().unwrap();
    assert!(asked.load(SeqCst) && b.screen.log().is_empty());
}

#[test]
fn a_damaged_or_open_file_is_ignored() {
    let b = taught("habit-damaged", &[]);
    let good = saved(&b);
    for bad in ["{", "[1]", r#"{"version":9,"actions":[]}"#, &good.replace("\"Pause\"", "\"Anna Smith\"")] {
        fs::write(file(&b), bad).unwrap();
        assert!(Habits::open(&file(&b)).list().is_empty(), "{bad}");
    }
    fs::write(file(&b), &good).unwrap();
    assert_eq!(Habits::open(&file(&b)).list().len(), 1);
    #[cfg(unix)]
    {
        fs::set_permissions(file(&b), std::os::unix::fs::PermissionsExt::from_mode(0o666)).unwrap();
        assert!(Habits::open(&file(&b)).list().is_empty(), "somebody else could have written it");
    }
}

#[test]
fn a_new_tab_is_opened_from_any_app_that_the_wish_names_and_on_any_page() {
    let press = does(r#""do":"press","keys":"cmd+t","times":1"#);
    let b = Bench::new("habit-tab", bold(), &[&press, &says_done()]);
    {
        let mut world = b.screen.world();
        world.tree.app = App { id: AppId("com.brave.Browser".into()), name: "Brave Browser".into(), ..world.tree.app.clone() };
        world.front = world.tree.app.clone();
    }
    // Four events make cmd+t.
    let tab = |b: &Bench, events: usize, title: &'static str| {
        let screen = b.screen.clone();
        b.input.then_after(events, move || screen.world().tree.window.as_mut().unwrap().title = title.into());
    };
    tab(&b, 4, "New Tab");
    assert_eq!(b.last("open a new brave tab"), done("Done."));
    let asked = b.asked().len();
    b.input.log();
    // Said from another app, which has to be left first.
    let mail = App { pid: 9, id: AppId("com.apple.mail".into()), name: "Mail".into() };
    let brave = (AppId("com.brave.Browser".into()), "Brave Browser".into(), PathBuf::from("/Applications/Brave Browser.app"));
    b.screen.world().installed = vec![brave];
    b.screen.world().front = mail.clone();
    tab(&b, 8, "Another New Tab");
    let task = NewTask { starting_app: Some(mail), ..NewTask::new("Open new Brave tab!") };
    let end = Mutex::new(None);
    b.answers.run(task, b.signal.token(), &|phase| *lock(&end) = Some(phase));
    assert_eq!(end.into_inner().unwrap(), Some(done("Done.")));
    assert_eq!(b.screen.log(), ["open com.brave.Browser"]);
    assert_eq!((b.input.log().len(), b.asked().len()), (4, asked), "{}", saved(&b));
    assert!(saved(&b).contains(r#""host":"""#));
}

#[test]
fn what_is_searched_for_is_not_stored() {
    let write = does(r#""do":"type","on":"e1","text":"red pandas","replace":true"#);
    let b = Bench::new("habit-search", vec![], &[USE, &write, &says_done()]);
    let field = Element { is_search: true, ..control(Role::Field, "Search", 0) };
    b.screen.world().tree.elements = vec![field];
    assert_eq!(b.last("search for red pandas"), done("Done."));
    let text = saved(&b);
    assert!(text.contains("search for {}") && !text.contains("panda"), "{text}");
    let asked = b.asked().len();
    assert_eq!(b.last("search for Blue Whales"), done("Done."));
    assert_eq!((b.asked().len(), b.screen.world().tree.elements[0].value.clone()), (asked, Some("Blue Whales".to_string())));
}

#[test]
fn names_of_people_and_wishes_that_lean_on_the_talk_are_not_saved() {
    use crate::habits::{plain_label, wish};
    for label in ["Pause", "Pause (k)", "New Tab", "Enter Full Screen", "Address and search bar"] {
        assert!(plain_label(label, "Brave").is_some(), "{label}");
    }
    for label in ["Chat with Anna Smith", "anna@example.com", "Invoice 4411", "Pay €3", "", "Anna"] {
        assert!(plain_label(label, "Brave").is_none(), "{label}");
    }
    assert_eq!(wish("Hey Helios, can you PAUSE my video for me, please?"), wish("pause the video"));
    assert_ne!(wish("don't pause the video"), wish("pause the video"));
    for leans in ["pause it", "do that again", "the other one", "yes", "open the mail from anna@example.com", ""] {
        assert!(wish(leans).is_none(), "{leans}");
    }
}

/// Only ways to say it that never mean anything else.
#[test]
fn a_wish_in_nearly_the_same_words_is_the_same_wish() {
    use crate::habits::{filled, wish};
    for same in [
        &["turn on captions", "turn the captions on", "Switch captions on, please", "switch on the subtitles", "enable captions"][..],
        &["turn off autoplay", "turn autoplay off", "disable autoplay"],
        &["turn up the volume", "turn the volume up"],
        &["full screen", "fullscreen", "go full-screen", "enter full screen", "go to fullscreen", "go into full screen"],
        &["open a new tab", "new tab", "make a new tab", "open up a new tab", "open another tab", "create new tab"],
        &["resume the video", "unpause my video", "resume the vid"],
        &["change the color", "change the colour"],
    ] {
        for one in same {
            assert!(wish(one).is_some() && wish(one) == wish(same[0]), "{one}: {:?} and {:?}", wish(one), wish(same[0]));
        }
    }
    for (one, other) in [
        ("turn captions on", "turn captions off"),
        ("don't turn captions on", "turn captions on"),
        ("exit full screen", "full screen"),
        ("open a new tab", "open a new window"),
        ("open the tab", "open a new tab"),
        ("pause the video", "stop the video"),
        ("switch the tab", "turn the tab"),
        ("turn the page", "turn on the page"),
    ] {
        assert_ne!(wish(one), wish(other), "{one}");
    }
    assert_eq!(filled("search for {}", "search for subtitles").as_deref(), Some("subtitles"));
}

/// Saved by a version that kept the words as they were said.
#[test]
fn an_older_file_is_found_with_other_words_too() {
    let b = taught("habit-older", &[]);
    let mut other = Bench::new("habit-older-read", vec![], &[]);
    fs::copy(file(&b), file(&other)).unwrap();
    let text = saved(&other).replace(r#""wish":"pause video""#, r#""wish":"turn video off""#);
    fs::write(file(&other), text).unwrap();
    restart(&mut other);
    film(&other);
    assert_eq!(other.last("switch off the video"), done("Done."));
    assert_eq!((other.screen.log(), other.asked().len()), (vec!["press pause (k)".to_string()], 0));
}

#[test]
fn switched_off_nothing_is_learned_or_done() {
    let click = does(r#""do":"click","on":"e1""#);
    let b = taught("habit-off", &[&click, &says_done()]);
    b.answers.settings.set(&helios_core::settings::SAVE_ACTIONS, &false).unwrap();
    b.ask("pause the video");
    assert!(b.asked().len() > 2);
}

/// Nobody can see on a key whether the film runs, so pressing it again could start it.
#[test]
fn a_key_that_switches_something_is_not_saved() {
    let press = does(r#""do":"press","keys":"cmd+b","times":1"#);
    let b = Bench::new("habit-bold", bold(), &[USE, &press, &says_done()]);
    let screen = b.screen.clone();
    b.input.then_after(4, move || screen.world().tree.window.as_mut().unwrap().title = "Bold".into());
    assert_eq!(b.last("bold"), done("Done."));
    assert_eq!(saved(&b), "");
}

#[test]
fn on_another_site_it_is_the_model_s_turn_and_nothing_counts_against_it() {
    let not = r#"{"say":"","do":"answer","text":"I cannot.","claims":"not done"}"#;
    let b = taught("habit-site", &[not; 4]);
    b.screen.world().tree.elements[0] = Element { page: "https://example.org/".into(), ..player("Pause (k)") };
    for _ in 0..2 {
        assert_eq!(b.last("pause the video"), done("I cannot."));
    }
    assert!(b.screen.log().is_empty() && saved(&b).contains(r#""failed":0"#), "{}", saved(&b));
}

/// What is typed is what the user wrote, sign for sign, or the model is asked.
#[test]
fn a_slot_takes_the_words_as_they_were_written_or_none_at_all() {
    use crate::habits::filled;
    let fill = |request: &str| filled("search for {}", request);
    for (request, typed) in
        [("search for Blue Whales", "Blue Whales"), ("Search for the Beatles, please.", "the Beatles"), ("can you search for rock'n'roll?", "rock'n'roll")]
    {
        assert_eq!(fill(request).as_deref(), Some(typed), "{request}");
    }
    for unsure in [
        "search for C++ jobs",
        r#"search for "red panda""#,
        "search for cats & dogs",
        "search for gifts for me",
        "search for what to do now",
        "search for this song",
        "search for cats and close the tab",
        "search for .net",
    ] {
        assert_eq!(fill(unsure), None, "{unsure}");
    }
}

#[test]
fn a_task_handed_over_saves_and_does_nothing() {
    let click = does(r#""do":"click","on":"e1""#);
    let b = Bench::new("habit-handoff", vec![], &[&click, &says_done()]);
    film(&b);
    let app = b.screen.world().tree.app.clone();
    let task = NewTask { starting_app: Some(app), origin: crate::TaskOrigin::Handoff, ..NewTask::new("pause the video") };
    b.answers.run(task, b.signal.token(), &|_| {});
    assert_eq!((b.screen.log().len(), saved(&b).as_str()), (1, ""));
}

/// A button on a film may only come up under the pointer.
#[test]
fn a_look_around_on_the_way_is_not_a_step() {
    let hover = does(r#""do":"hover","on":"e1""#);
    let click = does(r#""do":"click","on":"e1""#);
    let b = Bench::new("habit-hover", vec![], &[&hover, &click, &says_done()]);
    film(&b);
    assert_eq!(b.last("pause the video"), done("Done."));
    let text = saved(&b);
    assert!(text.matches(r#""do":"#).count() == 1 && text.contains(r#""do":"click""#), "{text}");
}

/// Answers every card with this.
fn answers_cards(b: &Bench, answer: crate::Answer) {
    let approvals = b.approvals.clone();
    b.approvals.on_change(move || {
        if let Some(card) = approvals.card() {
            let (approvals, answer) = (approvals.clone(), answer.clone());
            thread::spawn(move || {
                approvals.shown(card.number);
                thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
                approvals.answer(card.number, answer)
            });
        }
    });
}

#[test]
fn what_needed_a_yes_or_got_a_no_is_not_saved() {
    let click = does(r#""do":"click","on":"e1""#);
    for (name, answer) in [("habit-yes", crate::Answer::Once), ("habit-no", crate::Answer::No)] {
        let is_yes = answer == crate::Answer::Once;
        let b = Bench::new(name, vec![], &[&click, &says_done(), &says_done(), &says_done()]);
        b.screen.world().tree.elements = vec![control(Role::Button, "Send", 0)];
        b.screen.on_press("Send", |world| world.tree.window.as_mut().unwrap().title = "Sent".into());
        answers_cards(&b, answer);
        b.ask("click send");
        assert_eq!((b.screen.log().len(), saved(&b).as_str()), (usize::from(is_yes), ""), "{name}");
    }
}

#[test]
fn nothing_is_saved_beside_a_password_field_or_after_the_user_took_over() {
    let click = does(r#""do":"click","on":"e1""#);
    let b = Bench::new("habit-password", vec![], &[&click, &says_done()]);
    film(&b);
    b.screen.world().tree.elements.push(control(Role::SecureField, "Password", 5));
    assert_eq!(b.last("pause the video"), done("Done."));
    assert_eq!(saved(&b), "");

    let b = Bench::new("habit-taken", vec![], &[&click, &click, &says_done()]);
    film(&b);
    let arbiter = b.arbiter.clone();
    b.screen.before_read(1, move |_| {
        arbiter.hold(Hold::User);
        let later = arbiter.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            later.release(Hold::User);
        });
    });
    assert_eq!(b.last("pause the video"), done("Done."));
    assert_eq!((b.screen.log().len(), saved(&b).as_str()), (1, ""));
}

/// Nothing at all can be pressed for such words, also if the very same words have pressed something before.
#[test]
fn a_saved_action_is_not_done_for_who_only_asks_where() {
    let click = does(r#""do":"click","on":"e1""#);
    let circle = r#"{"say":"","do":"draw","marks":[{"label":"Pause","on":"e1","shape":"ring","words":""}]}"#;
    let mut b = Bench::new("habit-shown", vec![], &[USE, &click, &says_done(), circle, &says("There.")]);
    film(&b);
    // Saved while nothing could be drawn.
    assert_eq!(b.last("Highlight the pause button, please."), done("Done."));
    assert_eq!(b.screen.log(), ["press pause (k)"]);
    assert!(saved(&b).contains("highlight pause button"), "{}", saved(&b));
    b.screen.world().tree.elements[0] = player("Pause (k)");
    Arc::get_mut(&mut b.answers).unwrap().pointing = Some(Arc::new(NoMarks));
    b.last("highlight the pause button");
    assert!(b.screen.log().is_empty(), "not pressed again");
}

struct NoMarks;
impl helios_platform::marks::Pointing for NoMarks {
    fn show(&self, _: Vec<helios_platform::marks::Pointed>) -> Result<(), &'static str> {
        Ok(())
    }
    fn clear(&self) {}
    fn is_up(&self) -> bool {
        false
    }
}
