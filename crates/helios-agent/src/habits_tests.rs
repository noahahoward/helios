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
    let b = taught("habit-two", &[not, not]);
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
    let click = does(r#""do":"click","on":"e1""#);
    let b = taught("habit-late", &[&click, &says_done()]);
    b.screen.world().on_press.clear();
    let slider = control(Role::Slider, "Seek", 2);
    b.screen.world().tree.elements.push(slider);
    b.screen.on_press("Pause (k)", |world| world.find("Seek").unwrap().value = Some("0:02".into()));
    let asked = b.asked().len();
    b.ask("pause the video");
    let after = b.asked();
    assert!(after[asked].contains("saved action") && after[asked].contains("clicked"), "{}", after[asked]);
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
    b.screen.world().tree.app.name = "Brave Browser".into();
    b.screen.world().front.name = "Brave Browser".into();
    // Four events make cmd+t.
    let tab = |b: &Bench, events: usize, title: &'static str| {
        let screen = b.screen.clone();
        b.input.then_after(events, move || screen.world().tree.window.as_mut().unwrap().title = title.into());
    };
    tab(&b, 4, "New Tab");
    assert_eq!(b.last("open a new brave tab"), done("Done."));
    let asked = b.asked().len();
    b.input.log();
    tab(&b, 8, "Another New Tab");
    assert_eq!(b.last("Open new Brave tab!"), done("Done."));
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
    let b = taught("habit-site", &[not, not, not]);
    b.screen.world().tree.elements[0] = Element { page: "https://example.org/".into(), ..player("Pause (k)") };
    for _ in 0..2 {
        assert_eq!(b.last("pause the video"), done("I cannot."));
    }
    assert!(b.screen.log().is_empty() && saved(&b).contains(r#""failed":0"#), "{}", saved(&b));
}
