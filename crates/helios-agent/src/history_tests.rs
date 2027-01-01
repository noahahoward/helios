use super::*;
use helios_core::id::TaskId;

const NOW: i64 = 1_800_000_000;
const MONTH: KeepHistory = KeepHistory::Month;

struct Place(PathBuf);
impl Place {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("helios-history-{}", TaskId::new().0)))
    }
    fn file(&self) -> PathBuf {
        self.0.join("history.jsonl")
    }
    fn open(&self) -> History {
        History::open(&self.file(), NOW)
    }
    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
    fn text(&self) -> String {
        fs::read_to_string(self.file()).unwrap_or_default()
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        restrict(&self.0, 0o700);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(request: &str, at: i64) -> Entry {
    Entry {
        when: When { at, day: "2027-01-15".into(), time: "09:05".into() },
        request: request.into(),
        answer: format!("Answer to {request}"),
        app: "Safari".into(),
        took_ms: 1500,
        ..Entry::default()
    }
}

fn requests(history: &History) -> Vec<&str> {
    history.entries().iter().map(|entry| entry.request.as_str()).collect()
}

#[test]
fn is_there_after_the_next_start() {
    let place = Place::new();
    let mut history = place.open();
    assert!(history.entries().is_empty() && !place.file().exists(), "nothing is made before there is something to keep");
    let failed = Entry { outcome: Outcome::Failed, code: "stuck".into(), spoken: true, ..entry("two\nlines \"and\" 😀", NOW) };
    history.add(entry("first", NOW), MONTH);
    history.add(failed.clone(), MONTH);
    let again = place.open();
    assert_eq!(again.entries(), history.entries());
    assert_eq!((again.entries()[1].id, again.entries()[1].outcome, again.entries()[1].code.as_str()), (2, Outcome::Failed, "stuck"));
    assert_eq!(place.text().lines().count(), 2, "one line for each");
    assert!(!history.is_stuck());
}

#[test]
fn nothing_is_written_with_do_not_keep() {
    let place = Place::new();
    let mut history = place.open();
    history.add(entry("quiet", NOW), KeepHistory::Never);
    history.sweep(KeepHistory::Never, NOW);
    assert_eq!(requests(&history), ["quiet"], "it is shown until Helios quits");
    assert!(!place.0.exists(), "not even the folder");
    // Keeping again later does not write what was asked in between.
    history.add(entry("loud", NOW), MONTH);
    assert!(place.text().contains("loud") && !place.text().contains("quiet"));
    assert_eq!(requests(&place.open()), ["loud"]);
}

#[test]
fn do_not_keep_removes_what_is_there() {
    let place = Place::new();
    let mut history = place.open();
    history.add(entry("old", NOW), MONTH);
    fs::write(place.0.join("history.jsonl.broken-5"), "old").unwrap();
    fs::write(place.0.join("settings.json"), "{}").unwrap();
    assert!(history.has_files());
    history.sweep(KeepHistory::Never, NOW);
    assert!(history.entries().is_empty() && !history.has_files());
    assert_eq!(place.names(), ["settings.json"], "and nothing else is touched");
    // Also at a start, if Helios ended before it could.
    fs::write(place.file(), "anything").unwrap();
    let mut history = place.open();
    history.sweep(KeepHistory::Never, NOW);
    assert_eq!(place.names(), ["settings.json"]);
}

#[test]
fn secrets_are_hidden_before_anything_is_written() {
    let place = Place::new();
    let mut history = place.open();
    let card = "4111 1111 1111 1111";
    let secret = Entry { answer: format!("It was {card}."), ..entry("use ghp_abcdefghijkl1234 please", NOW) };
    history.add(secret, MONTH);
    assert_eq!((history.entries()[0].request.as_str(), history.entries()[0].answer.as_str()), ("use ••• please", "It was •••."));
    assert!(!place.text().contains("4111") && !place.text().contains("ghp_"), "{}", place.text());
}

#[test]
fn a_crash_in_the_middle_of_writing_loses_nothing() {
    let place = Place::new();
    place.open().add(entry("safe", NOW), MONTH);
    fs::write(place.0.join("history.jsonl.new"), "{\"v\":1,\"id\":2,").unwrap();
    let history = place.open();
    assert_eq!(requests(&history), ["safe"]);
    assert_eq!(place.names(), ["history.jsonl"]);
}

#[test]
fn a_broken_file_is_kept_beside_and_a_new_one_begun() {
    let place = Place::new();
    place.open().add(entry("good", NOW), MONTH);
    let damaged = format!("{}not json\n{{\"v\":2}}\n{{\"v\":1,\"id\":", place.text());
    fs::write(place.file(), &damaged).unwrap();
    let mut history = place.open();
    assert_eq!(requests(&history), ["good"], "what can be read is still there");
    assert_eq!(place.names(), ["history.jsonl".to_string(), format!("history.jsonl.broken-{NOW}")]);
    assert_eq!(fs::read_to_string(place.0.join(format!("history.jsonl.broken-{NOW}"))).unwrap(), damaged);
    assert_eq!(place.text().lines().count(), 1);
    history.add(entry("next", NOW), MONTH);
    assert_eq!(requests(&place.open()), ["good", "next"]);
    // Not text at all.
    fs::write(place.file(), [0xff, 0xfe, 0]).unwrap();
    assert!(History::open(&place.file(), NOW + 1).entries().is_empty());
    assert!(place.names().contains(&format!("history.jsonl.broken-{}", NOW + 1)));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_written_over() {
    let place = Place::new();
    place.open().add(entry("precious", NOW), MONTH);
    restrict(&place.file(), 0o000);
    let mut history = place.open();
    history.add(entry("new", NOW), MONTH);
    assert!(history.is_stuck());
    restrict(&place.file(), 0o600);
    assert_eq!(requests(&place.open()), ["precious"]);
}

#[cfg(unix)]
#[test]
fn a_write_that_fails_leaves_the_old_file() {
    let place = Place::new();
    let mut history = place.open();
    history.add(entry("before", NOW), MONTH);
    let before = place.text();
    // A folder in the way of the new file stands for a disk that takes nothing more.
    fs::create_dir_all(place.0.join("history.jsonl.new/full")).unwrap();
    history.add(entry("after", NOW), MONTH);
    assert!(history.is_stuck());
    assert_eq!(place.text(), before);
    assert_eq!(requests(&history), ["before", "after"], "it is still shown");
    fs::remove_dir_all(place.0.join("history.jsonl.new")).unwrap();
    history.add(entry("later", NOW), MONTH);
    assert!(!history.is_stuck());
    assert_eq!(requests(&place.open()), ["before", "after", "later"]);
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_it() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let place = Place::new();
    fs::create_dir_all(&place.0).unwrap();
    restrict(&place.0, 0o755);
    place.open().add(entry("private", NOW), MONTH);
    assert_eq!((mode(&place.file()), mode(&place.0)), (0o600, 0o700));
    restrict(&place.file(), 0o644);
    place.open();
    assert_eq!(mode(&place.file()), 0o600);
}

#[test]
fn days_are_kept_exactly() {
    let place = Place::new();
    for (keep, days) in [(KeepHistory::Week, 7), (KeepHistory::Month, 30), (KeepHistory::Quarter, 90)] {
        let mut history = place.open();
        history.clear();
        history.add(entry("on the last second", NOW - days * DAY), keep);
        history.add(entry("a second too old", NOW - days * DAY - 1), keep);
        assert_eq!(history.older_than(keep, NOW), 1);
        history.sweep(keep, NOW);
        assert_eq!(requests(&history), ["on the last second"], "{days}");
        assert_eq!(requests(&place.open()), ["on the last second"]);
    }
    let mut history = place.open();
    history.add(entry("ancient", 0), KeepHistory::Forever);
    history.sweep(KeepHistory::Forever, NOW);
    assert_eq!(history.entries().len(), 2);
    // A broken file goes when a task of its age would.
    fs::write(place.0.join(format!("history.jsonl.broken-{}", NOW - 7 * DAY)), "x").unwrap();
    fs::write(place.0.join(format!("history.jsonl.broken-{}", NOW - 7 * DAY - 1)), "x").unwrap();
    history.sweep(KeepHistory::Week, NOW);
    assert_eq!(place.names(), ["history.jsonl".to_string(), format!("history.jsonl.broken-{}", NOW - 7 * DAY)]);
}

#[test]
fn search_finds_words_in_request_answer_and_app() {
    let mut history = History::default();
    history.add(entry("Open the Invoices folder", NOW), MONTH);
    history.add(Entry { answer: "It is 441.".into(), app: "Calculator".into(), ..entry("What is 18% of 2,450?", NOW) }, MONTH);
    let found = |words: &str| history.search(words).map(|entry| entry.id).collect::<Vec<_>>();
    assert_eq!(found(""), [2, 1], "newest first");
    assert_eq!(found("  invoices OPEN "), [1]);
    assert_eq!(found("441"), [2]);
    assert_eq!(found("calculator 18%"), [2]);
    assert_eq!(found("invoices 441"), [0_i32; 0], "every word");
}

#[test]
fn one_and_all_can_be_deleted() {
    let place = Place::new();
    let mut history = place.open();
    for request in ["one", "two", "three"] {
        history.add(entry(request, NOW), MONTH);
    }
    fs::write(place.0.join("history.jsonl.broken-5"), "two").unwrap();
    history.remove(2);
    assert_eq!(requests(&history), ["one", "three"]);
    assert!(!place.text().contains("two"));
    assert_eq!(place.names(), ["history.jsonl"]);
    history.add(entry("four", NOW), MONTH);
    assert_eq!(history.entries().iter().map(|entry| entry.id).collect::<Vec<_>>(), [1, 3, 4]);
    history.clear();
    assert!(history.entries().is_empty() && place.names().is_empty() && place.open().entries().is_empty());
}

/// Five thousand tasks are read at every start.
#[test]
fn many_are_read_quickly() {
    let place = Place::new();
    fs::create_dir_all(&place.0).unwrap();
    let lines: String = (1..=5000).map(|id| format!("{}\n", Entry { id, ..entry("a request of a usual length, about like this", NOW) }.write())).collect();
    fs::write(place.file(), lines).unwrap();
    let began = std::time::Instant::now();
    let history = place.open();
    assert_eq!(history.entries().len(), 5000);
    let took = began.elapsed();
    eprintln!("5000 tasks read in {took:?}");
    assert!(took.as_secs() < 2, "{took:?}");
}

#[test]
fn a_line_of_an_earlier_version_is_read_and_steps_come_back() {
    let old =
        r#"{"v":1,"id":3,"at":5,"day":"2026-12-30","time":"09:00","spoken":true,"request":"a","answer":"b","outcome":"done","code":"","app":"","tookMs":1}"#;
    let read = Entry::read(old).expect("an old line");
    assert!(read.steps.is_empty() && read.cause() == Some(crate::trace::Cause::Voice));
    let took = std::time::Duration::from_millis(7);
    let step = crate::trace::Step { kind: crate::trace::Kind::Click, app: None, end: crate::trace::End::Failed, took };
    let new = Entry { steps: vec![step], started_by: Some(crate::trace::Cause::Reminder), ..read };
    assert_eq!(Entry::read(&new.write().to_string()), Some(new.clone()));
    // A kind of a later version is left out, and the task stays.
    let later = new.write().to_string().replace("\"click\"", "\"fly\"");
    assert_eq!(Entry::read(&later), Some(Entry { steps: vec![], ..new }));
}
