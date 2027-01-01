//! What was typed into a search field and not yet sent off: a click that means "search" is the return key there, and nobody calls it done before.
use super::*;

const OLD: &str = "https://docs.example.org/search?q=asyncio";

fn page(role: Role, label: &str, place: u16, is_search: bool) -> Element {
    Element { in_page: true, page: OLD.into(), is_search, ..control(role, label, place) }
}
fn search_page(more: &[Element]) -> Vec<Element> {
    [&[page(Role::Field, "Search", 0, false)], more].concat()
}
const TYPE: &str = r#"{"do":"type","into":"Search","text":"pathlib"}"#;
fn click(label: &str) -> String {
    format!(r#"{{"do":"click","label":"{label}"}}"#)
}
fn plan(label: &str) -> String {
    in_one_go("Searched.", &[TYPE, &click(label)], "done")
}
fn sent(b: &Bench) -> bool {
    b.input.log().iter().any(|line| line == "return down")
}
fn run(name: &str, elements: Vec<Element>, script: &[&str], wish: &str) -> (Bench, Phase) {
    let b = plans(name, elements, script);
    agrees(&b);
    let end = from_here(&b, wish);
    (b, end)
}
fn agrees(b: &Bench) {
    let approvals = b.approvals.clone();
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        let approvals = approvals.clone();
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
            approvals.answer(card.number, crate::Answer::Once)
        });
    });
}
const WISH: &str = "search this site for pathlib";

#[test]
fn a_button_called_like_the_field_is_pressed_when_there_is_one_and_return_when_nobody_can_tell() {
    let two = [page(Role::Button, "Search", 1, false), page(Role::Button, "Search", 2, false)];
    let (b, _) = run("submit-two", search_page(&two), &[&plan("search"), &says("Searched."), &says("Searched.")], WISH);
    assert!(sent(&b), "{:?}", b.asked());
    let (b, _) = run("submit-one", search_page(&two[..1]), &[&plan("Search"), &says("Searched."), &says("Searched.")], WISH);
    assert!(!sent(&b) && b.screen.log().iter().any(|line| line == "press search"));
}

#[test]
fn a_button_that_has_gone_is_the_return_key() {
    for (name, label) in [("submit-gone", "Go"), ("submit-results", "See results")] {
        let (b, _) = run(name, search_page(&[]), &[&plan(label), &says("Searched."), &says("Searched.")], WISH);
        assert!(sent(&b), "{label}: {:?}", b.asked());
    }
}

#[test]
fn the_search_field_of_an_app_takes_the_return_key_too() {
    let mut b = Bench::new("submit-native", vec![Element { is_search: true, ..control(Role::Field, "Search", 0) }], &[&plan("Search"), &says("Searched.")]);
    Arc::get_mut(&mut b.answers).expect("nothing runs yet").plans_ahead = true;
    agrees(&b);
    from_here(&b, WISH);
    assert!(sent(&b), "{:?}", b.asked());
}

#[test]
fn a_comment_is_not_sent_off_this_way() {
    let field = Element { in_page: true, page: OLD.into(), ..control(Role::Field, "Add a comment", 0) };
    let comment = in_one_go("Posted.", &[r#"{"do":"type","into":"Add a comment","text":"pathlib"}"#, &click("Go")], "done");
    let (b, _) = run("submit-comment", vec![field], &[&comment, &says("Not posted."), &says("Not posted.")], "put pathlib into the comment box");
    assert!(!sent(&b));
}

#[test]
fn a_buy_button_beside_the_search_field_is_left_alone() {
    let buy = page(Role::Button, "Buy now", 1, false);
    let (b, _) = run("submit-buy", search_page(&[buy]), &[&plan("Search"), &says("Searched."), &says("Searched.")], WISH);
    assert!(sent(&b) && !b.screen.log().iter().any(|line| line.contains("press buy")));
}

/// Return was pressed with the text, and then the plan clicked "Go": a second submission, with a card of its own.
#[test]
fn what_return_has_sent_off_is_not_sent_again() {
    let field = page(Role::Field, "Quick search", 0, true);
    let steps = [r#"{"do":"type","into":"Quick search","text":"pathlib"}"#, &click("Go")];
    let (b, _) = run(
        "submit-again",
        vec![field, page(Role::Button, "Go", 1, false)],
        &[&in_one_go("Searched.", &steps, "done"), &says("Searched."), &says("Searched.")],
        WISH,
    );
    assert!(sent(&b));
    assert!(!b.screen.log().iter().any(|line| line.contains("press go")), "Go was pressed");
}

/// The field had the words, the list below was still that of the search before, and "I searched for it" went through as done.
#[test]
fn a_search_that_was_never_started_is_not_done() {
    let typed = r#"{"say":"","do":"type","on":"e1","text":"pathlib","replace":true,"expect":""}"#;
    let claim = claims("I searched for pathlib and found 423 pages.", "done");
    let b = browser("submit-claimed", "Search", search_page(&[]), &[typed, &claim, &claim, &claim]);
    agrees(&b);
    let end = from_here(&b, WISH);
    let Phase::NotDone(words) = end else { panic!("{end:?}") };
    assert!(words.contains("the search was not started") && words.contains("asyncio"), "{words}");
    assert!(b.asked().iter().any(|asked| asked.contains("the search was not started")), "it is told once");
}

/// With no earlier search in the address nobody can tell, so it is only not said to be done.
#[test]
fn a_search_that_nobody_saw_start_is_not_confirmed() {
    let home = |element: Element| Element { page: "https://docs.example.org/".into(), ..element };
    let typed = r#"{"say":"","do":"type","on":"e1","text":"pathlib","replace":true,"expect":""}"#;
    let claim = claims("I searched for pathlib.", "done");
    let b = browser("submit-unseen", "Docs", vec![home(page(Role::Field, "Search", 0, false))], &[typed, &claim, &claim, &claim]);
    agrees(&b);
    let end = from_here(&b, WISH);
    assert!(matches!(&end, Phase::Unconfirmed(words) if words.contains("the search was not started")), "{end:?}");
}

#[test]
fn writing_into_a_search_field_may_be_all_that_was_asked_for() {
    let typed = r#"{"say":"","do":"type","on":"e1","text":"pathlib","replace":true,"expect":""}"#;
    let b = browser("submit-type-only", "Search", search_page(&[]), &[typed, &claims("It is written.", "done")]);
    agrees(&b);
    assert_eq!(from_here(&b, "type pathlib into the search field"), done("It is written."));
}

/// Many apps narrow their list while one types, and then there is nothing to send off.
#[test]
fn a_list_that_narrows_in_an_app_has_been_searched() {
    for (name, narrows) in [("submit-narrows", true), ("submit-stays", false)] {
        let typed = r#"{"say":"","do":"type","on":"e1","text":"pathlib","replace":true,"expect":""}"#;
        let claim = claims("I searched for pathlib.", "done");
        let field = Element { is_search: true, ..control(Role::Field, "Search", 0) };
        let b = Bench::new(name, vec![field, control(Role::Row, "asyncio", 1), control(Role::Row, "pathlib", 2)], &[typed, &claim, &claim, &claim]);
        if narrows {
            b.screen.before_read(3, |world| world.tree.elements.retain(|element| element.label != "asyncio"));
        }
        agrees(&b);
        let end = from_here(&b, WISH);
        assert_eq!(matches!(end, Phase::Done(_)), narrows, "{name}: {end:?}");
    }
}
