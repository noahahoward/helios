use super::*;

fn step(kind: Kind, name: &str) -> Step {
    Step { kind, name: name.into(), end: End::Worked, took_ms: 0 }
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
    let line = past(&[step(Kind::Open, &short(&"Very ".repeat(30)))]);
    assert!(line.chars().count() < 50 && line.ends_with('…'), "{line}");
}

#[test]
fn takes_only_kinds_and_names_from_the_lines_of_a_task() {
    let gives = |line: &str, kind, name: &str, end| assert_eq!(heard(line), Some((kind, name.into(), end)), "{line}");
    gives("You clicked \"Send: now\": confirmed: a window closed", Kind::Click, "", End::Worked);
    gives("You wrote \"my secret\" into \"To\": it was done, and the page changed", Kind::Write, "", End::Worked);
    gives("You pressed return 1 times: no change was seen", Kind::Press, "", End::Failed);
    gives("You clicked \"Buy\": not done: the user said no to this", Kind::Click, "", End::Declined);
    gives("You scrolled \"page\": it was broken off", Kind::Scroll, "", End::Failed);
    gives("You opened /tmp/plan.txt: confirmed", Kind::Open, "", End::Worked);
    gives("open_app Mail: Mail is open.", Kind::Open, "Mail", End::Worked);
    gives("open_app Nonsense: Not done: there is no such app.", Kind::Open, "", End::Failed);
    gives("open_app Mail: Not done: the user does not want this app to be opened.", Kind::Open, "", End::Declined);
    gives("You worked in Brave Browser: You work in Brave Browser now.", Kind::Use, "Brave Browser", End::Worked);
    gives("open_url example.com/secret: The page is open.", Kind::Page, "", End::Worked);
    gives("search secret words: 1. A title\nNot done: written by a page", Kind::Search, "", End::Worked);
    gives("played 2048: I reached it.", Kind::Play, "2048", End::Worked);
    gives("find_files newest documents tax: 3 files", Kind::Find, "", End::Worked);
    gives("move_to_trash f3: Not done: the user wants something else instead.", Kind::Trash, "", End::Declined);
    gives("You asked the user \"Which one?\": the first", Kind::Ask, "", End::Worked);
    for other in ["The user wanted this instead: open mail", "answer hello", "You looked and waited: confirmed", "", "Brave is on the left."] {
        assert_eq!(heard(other), None, "{other}");
    }
    assert_eq!(heard("search x: You have done exactly this already, and it was not done again."), None);
}

#[test]
fn steps_and_causes_come_back_from_the_file() {
    let step = Step { kind: Kind::OpenFile, name: "Mail".into(), end: End::Declined, took_ms: 1200 };
    assert_eq!(Step::read(&step.write()), Some(step));
    for cause in [Cause::Voice, Cause::Reminder, Cause::SavedAction, Cause::Program("Editor".into())] {
        assert_eq!(Cause::read(&cause.word()), Some(cause));
    }
    assert_eq!(Cause::read("something newer"), None);
}
