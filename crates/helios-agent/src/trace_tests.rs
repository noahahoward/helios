use super::*;
use helios_core::Json;

fn step(kind: Kind, app: &str) -> Step {
    Step { kind, app: (!app.is_empty()).then(|| app.into()), end: End::Worked, took: Duration::ZERO }
}

fn past(steps: &[Step]) -> String {
    summary(steps, Tense::Past).text()
}

#[test]
fn says_in_one_line_what_was_done() {
    let click = || step(Kind::Click, "");
    for (steps, wanted) in [
        (vec![], ""),
        (vec![step(Kind::Read, "Safari"), click(), click()], "Read a page, clicked 2 things"),
        (vec![step(Kind::Open, "Mail"), step(Kind::Write, "")], "Opened Mail, wrote a text"),
        (vec![step(Kind::Find, "")], "Looked for files"),
        (vec![step(Kind::Play, "2048")], "Played 2048"),
        (vec![step(Kind::Search, "")], "Searched the web"),
        (vec![step(Kind::Use, "Mail"), step(Kind::Read, "Mail"), click()], "Used Mail, clicked a thing"),
        (vec![step(Kind::Button, ""), step(Kind::Tab, ""), step(Kind::Button, "")], "Clicked 2 buttons, chose a tab"),
        (vec![step(Kind::click_on(Some(helios_actions::Role::Link)), "")], "Clicked a link"),
        (vec![step(Kind::Open, "Mail"), step(Kind::Use, "Mail")], "Opened Mail"),
        (vec![step(Kind::Read, "Brave Browser"), step(Kind::Read, "Safari")], "Read 2 pages"),
        (vec![step(Kind::Read, "Notes")], "Read a window"),
    ] {
        assert_eq!(past(&steps), wanted, "{steps:?}");
    }
}

#[test]
fn keeps_the_order_of_the_first_time_and_names_three_kinds() {
    let steps = [step(Kind::Press, ""), step(Kind::Click, ""), step(Kind::Press, ""), step(Kind::Scroll, ""), step(Kind::Write, ""), step(Kind::Note, "")];
    assert_eq!(past(&steps), "Pressed 2 keys, clicked a thing, scrolled, and more");
}

#[test]
fn says_it_in_the_present_while_it_runs() {
    let steps = [step(Kind::Read, "Safari"), step(Kind::Click, ""), step(Kind::Click, "")];
    assert_eq!(summary(&steps[..1], Tense::Present).text(), "Reading the page");
    assert_eq!(summary(&steps, Tense::Present).text(), "Reading the page, clicking 2 things");
}

#[test]
fn counts_apart_what_did_not_work() {
    let with = |end| Step { end, ..step(Kind::Click, "") };
    let all = summary(&[with(End::Worked), with(End::Failed), with(End::Declined)], Tense::Past);
    assert_eq!((all.did.as_str(), all.missed.as_str()), ("Clicked a thing", "1 did not work, you said no once"));
    assert_eq!(past(&[with(End::Failed)]), "1 step did not work");
    assert_eq!(past(&[with(End::Failed), with(End::Failed)]), "2 steps did not work");
    assert_eq!(past(&[with(End::Declined), with(End::Declined)]), "You said no 2 times");
}

#[test]
fn a_long_name_is_cut() {
    let line = past(&[step(Kind::Open, &"Very ".repeat(30))]);
    assert!(line.chars().count() < 50 && line.ends_with('…'), "{line}");
}

#[test]
fn a_name_is_kept_without_secrets_on_one_line_and_short() {
    let kept = step(Kind::Open, &format!("Mail ghp_abcdefghijkl1234\n{}", "x".repeat(100))).kept().app.unwrap();
    assert!(!kept.contains("ghp_") && !kept.contains('\n') && kept.chars().count() <= 60, "{kept}");
    assert_eq!(step(Kind::Open, "  ").kept().app, None);
}

#[test]
fn steps_and_causes_come_back_from_the_file() {
    let step = Step { kind: Kind::OpenFile, app: Some("Mail".into()), end: End::Declined, took: Duration::from_millis(1200) };
    assert_eq!(Step::read(&step.write()), Some(step.clone()));
    // A result nobody can read did not work.
    let unknown = step.write().to_string().replace("\"no\"", "\"maybe\"");
    let read = Json::parse(unknown.as_bytes()).ok().and_then(|json| Step::read(&json));
    assert_eq!(read.map(|step| step.end), Some(End::Failed));
    for cause in [Cause::Voice, Cause::Reminder, Cause::SavedAction, Cause::Program("Editor".into())] {
        assert_eq!(Cause::read(&cause.word()), Some(cause));
    }
    assert_eq!(Cause::read("something newer"), None);
}
