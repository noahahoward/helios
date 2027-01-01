//! The grey lines, in the whole app.
use super::*;
use crate::Reminders;
use helios_agent::{
    progress::Progress,
    trace::{End, Kind, Step},
};
use helios_screens::{Doings, Running};

#[test]
fn says_what_was_done_and_keeps_it_with_the_task() {
    let b = Bench::known("lines");
    let (trace, reminders) = (Progress::default(), Reminders::default());
    b.app.follow_steps(trace.clone());
    b.app.follow_reminders(reminders);
    b.app.show_main(None);
    b.ask("Write to Anna", false);
    b.until("it runs", |b| b.seen().len() == 1);
    // As whoever works on a task says it.
    let did = |kind, app: Option<&str>| trace.did(Step { kind, app: app.map(Into::into), end: End::Worked, took: Duration::from_secs(2) });
    did(Kind::Write, None);
    did(Kind::Read, Some("Mail"));
    b.end.send(Phase::Reading("Mail".into())).unwrap();
    let line = |b: &Bench| b.app.status.global::<Doings>().get_did().to_string();
    b.until("the line in the present", |b| line(b) == "Writing a text, reading the window");
    b.end.send(Phase::Done("Sent.".into())).unwrap();
    b.until("the line in the past", |b| line(b) == "Wrote a text, read a window");
    let main = b.app.windows.borrow().main.as_ref().unwrap().clone_strong();
    let row = || main.get_history().iter().find(|row| row.request == "Write to Anna").unwrap();
    assert_eq!((row().did.as_str(), row().cause.as_str(), row().steps_open), ("Wrote a text, read a window", "", false));
    assert_eq!(row().steps.iter().map(|step| step.words.to_string()).collect::<Vec<_>>(), ["Wrote a text", "Read a window"]);
    main.global::<Doings>().invoke_toggle_steps(row().id);
    assert!(row().steps_open);
    // The next task begins with none of them.
    b.ask("And another", false);
    b.until("it runs", |b| b.seen().len() == 2);
    b.until("no line", |b| line(b).is_empty());
}

#[test]
fn lists_what_runs_and_stops_one_thing_at_a_time() {
    let b = Bench::known("running");
    let reminders = Reminders::default();
    b.app.follow_reminders(reminders.clone());
    b.app.show_main(None);
    let main = b.app.windows.borrow().main.as_ref().unwrap().clone_strong();
    let running = main.global::<Running>();
    assert_eq!(running.get_title(), "");
    b.ask("first", false);
    b.ask("second", true);
    reminders.add("tea", std::time::SystemTime::now() + Duration::from_secs(600));
    b.until("all three", |b| {
        b.app.refresh_running();
        running.get_title() == "3 running tasks"
    });
    let rows = || running.get_rows().iter().map(|row| (row.id, row.words.to_string())).collect::<Vec<_>>();
    let words: Vec<_> = rows().into_iter().map(|(_, words)| words).collect();
    assert_eq!(words, ["Working: first", "Waiting: second", "Reminder: tea"]);
    running.invoke_stop(rows()[1].0);
    assert_eq!(rows().len(), 2);
    running.invoke_stop(rows()[1].0);
    assert!(reminders.list().is_empty(), "it will not ring");
    b.app.stop_running(running.get_rows().row_data(0).unwrap().id);
    b.end.send(Phase::Stopped).unwrap(); // this worker only ends when it is told to
    b.until("nothing runs", |b| {
        b.app.refresh_running();
        running.get_title() == ""
    });
}
