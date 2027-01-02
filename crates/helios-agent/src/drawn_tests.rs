//! Apps that draw themselves: their buttons have no name, or only one for programmers. A person reads what stands there, and so does Helios.
use super::*;
use helios_core::Rect;
use helios_platform::MenuCommand;
use helios_test::{FakeFeed, FakePermissions};

const BUTTON: Rect = Rect { x: 300.0, y: 200.0, width: 120.0, height: 20.0 };

/// An editor for videos as it is: two buttons with names for themselves, and everything else drawn.
fn draws_itself(name: &str, script: &[&str]) -> (Bench, Arc<FakeFeed>) {
    let (feed, permissions) = (FakeFeed::new(), FakePermissions::default());
    permissions.set(|granted| granted.screen = true);
    let (gives, allows) = (feed.clone(), Arc::new(permissions.clone()));
    let eyes = |arbiter: &Arbiter, signal: &StopSignal| Some(crate::Eyes::new(gives, allows, arbiter, signal));
    let own = vec![control(Role::Button, "automationrecycleBinBtn", 0), control(Role::Text, "HomePageStartProjectName", 1)];
    let mut b = Bench::allowed(permissions, name, own, script, Some("/v".into()), eyes);
    Arc::get_mut(&mut b.answers).expect("nothing runs yet").plans_ahead = true;
    {
        let mut world = b.screen.world();
        world.tree.app = App { id: AppId("com.example.video".into()), name: "Cutter".into(), ..world.tree.app.clone() };
        world.front = world.tree.app.clone();
        world.tree.window.as_mut().unwrap().frame = Rect::new(0.0, 0.0, 900.0, 600.0);
    }
    (b, feed)
}
fn clicks(b: &Bench) -> Vec<String> {
    let log = b.input.log();
    log.iter().zip(log.iter().skip(1)).filter(|(_, next)| *next == "left down").map(|(at, _)| at.clone()).collect()
}
fn counts_cards(b: &Bench) -> Arc<Mutex<Vec<String>>> {
    let (approvals, seen) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])));
    let notes = seen.clone();
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        if let crate::Asks::Approval(request) = &card.asks {
            let facts: Vec<_> = request.facts.iter().map(|fact| format!("{}: {}", fact.name, fact.value)).collect();
            lock(&notes).push(format!("{} ({}) {}", request.title(), request.assessment.rule, facts.join("; ")));
        }
        let approvals = approvals.clone();
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS);
            approvals.answer(card.number, crate::Answer::No);
        });
    });
    seen
}
fn plan(label: &str) -> String {
    in_one_go("Starting.", &[&format!(r#"{{"do":"click","label":"{label}"}}"#)], "done")
}

/// Eleven seconds went by in such an app, and not even a new project was open.
#[test]
fn what_is_only_drawn_is_clicked_by_its_words_at_once_and_without_a_card() {
    let (b, feed) = draws_itself("drawn", &[&plan("Create project")]);
    feed.write("Create project", BUTTON);
    feed.write("Templates", Rect::new(20.0, 200.0, 80.0, 20.0));
    let cards = counts_cards(&b);
    let start = Instant::now();
    from_here(&b, "start a new project");
    assert_eq!((clicks(&b), lock(&cards).clone()), (vec!["move 360 210.4".to_string()], vec![]));
    assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    // The plan is made with the words that stand there.
    assert!(b.asked()[0].contains(r#"\"Create project\", \"Templates\""#) || b.asked()[0].contains(r#"\"Templates\", \"Create project\""#), "{}", b.asked()[0]);
}

#[test]
fn what_a_drawn_word_says_still_asks() {
    for word in ["Purchase", "Delete", "Sign in", "Install"] {
        let (b, feed) = draws_itself("drawn-asks", &[&plan(word), &says("All right."), &says("All right.")]);
        feed.write(word, BUTTON);
        let cards = counts_cards(&b);
        from_here(&b, &format!("click {word}"));
        assert_eq!((clicks(&b).len(), lock(&cards).len()), (0, 1), "{word}: {:?}", lock(&cards));
    }
    // "OK" below the terms.
    let (b, feed) = draws_itself("drawn-terms", &[&plan("OK"), &says("All right."), &says("All right.")]);
    feed.write("OK", BUTTON);
    feed.write("By clicking below, you agree to our Terms of Service.", Rect::new(250.0, 150.0, 220.0, 20.0));
    let cards = counts_cards(&b);
    from_here(&b, "close that");
    assert_eq!((clicks(&b).len(), lock(&cards).len()), (0, 1));
}

#[test]
fn a_command_of_the_menus_needs_no_look_at_the_picture() {
    let (b, feed) = draws_itself("drawn-menu", &[&plan("New Project")]);
    b.screen.world().commands = vec![MenuCommand { path: vec!["File".into(), "New Project".into()], keys: "cmd+n".into(), is_enabled: true, is_on: false }];
    feed.write("Something else", BUTTON);
    from_here(&b, "start a new project");
    let log = b.screen.log();
    assert!(clicks(&b).is_empty() && log.iter().any(|line| line.to_lowercase().contains("new project")), "{log:?}");
}

#[test]
fn words_twice_or_written_by_somebody_are_no_button() {
    let (b, feed) = draws_itself("drawn-twice", &[&plan("Effects"), &says("Which one?"), &says("Which one?")]);
    feed.write("Effects", BUTTON);
    feed.write("Effects", Rect::new(20.0, 400.0, 80.0, 20.0));
    from_here(&b, "open the effects");
    assert!(clicks(&b).is_empty(), "nobody knows which one");
    let (b, feed) = draws_itself("drawn-text", &[&plan("Effects"), &says("I see none."), &says("I see none.")]);
    b.screen.world().tree.elements.push(Element { frame: BUTTON, visible: Some(BUTTON), ..control(Role::TextArea, "Script", 5) });
    feed.write("Effects", BUTTON);
    from_here(&b, "open the effects");
    assert!(clicks(&b).is_empty(), "it is a word in a text");
}
