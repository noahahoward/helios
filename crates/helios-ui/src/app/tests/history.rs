//! The history on the page with the tasks, how long it is kept, and the report for a bug.
use super::*;
use helios_agent::history::{History, Outcome};
use helios_core::settings::{KEEP_HISTORY, KeepHistory, USER_NOTES};
use helios_screens::{HistoryRow, MainWindow};

impl Bench {
    fn keeping(name: &str) -> Self {
        let b = Bench::known(name);
        b.start_history();
        b
    }
    /// As at a start of Helios.
    fn start_history(&self) {
        let history = History::open(&self.folder.join("history.jsonl"), 0);
        let about = vec!["macOS 27.3".into()];
        self.app.keep_history(history, Arc::new(FakeComputer), about, self.folder.join("logs"));
    }
    fn done(&self, words: &str, answer: &str) {
        self.ask(words, false);
        self.end.send(Phase::Done(answer.into())).unwrap();
        self.until("it is over", |b| !b.app.model.borrow().is_running());
    }
    fn main(&self) -> MainWindow {
        self.app.windows.borrow().main.as_ref().unwrap().clone_strong()
    }
    fn rows(&self) -> Vec<HistoryRow> {
        self.main().get_history().iter().collect()
    }
    /// The headings and requests on the page.
    fn lines(&self) -> Vec<String> {
        self.rows().iter().map(|row| if row.heading.is_empty() { row.request.to_string() } else { format!("# {}", row.heading) }).collect()
    }
    fn id(&self, request: &str) -> i32 {
        self.rows().iter().find(|row| row.request == request).unwrap().id
    }
    fn file(&self) -> String {
        std::fs::read_to_string(self.folder.join("history.jsonl")).unwrap_or_default()
    }
    fn will_say(&self, yes: bool) {
        self.desk.answers.borrow_mut().push(yes);
    }
}

#[test]
fn tasks_are_on_the_page_and_there_after_the_next_start() {
    let b = Bench::keeping("history");
    b.app.show_main(None);
    assert!(!b.main().get_has_history());
    b.ask("first", false);
    b.turn();
    assert_eq!(b.lines(), ["# Today", "first"]);
    assert_eq!((b.rows()[1].state.as_str(), b.rows()[1].over), ("Working…", false));
    b.end.send(Phase::Done("One.".into())).unwrap();
    b.until("done", |b| b.rows().get(1).is_some_and(|row| row.over));
    b.done("second ghp_abcdefghijkl1234", "Two.");
    assert_eq!(b.lines(), ["# Today", "second •••", "first"]);
    assert!(b.file().contains("\"answer\":\"One.\"") && !b.file().contains("ghp_"));
    b.start_history();
    assert_eq!(b.lines(), ["# Today", "second •••", "first"], "read from the file");
    assert_eq!((b.rows()[2].state.as_str(), b.rows()[2].answer.as_str()), ("Done", "One."));
    assert!(b.rows()[2].detail.starts_with("09:05 · Safari"), "{}", b.rows()[2].detail);

    b.app.search_history("ONE".into());
    assert_eq!(b.lines(), ["# Today", "first"]);
    b.app.search_history("nowhere".into());
    assert!(b.lines().is_empty() && b.main().get_has_history());
    b.app.search_history(String::new());

    b.desk.take_log();
    b.app.copy_answer(b.id("first"));
    assert_eq!(b.desk.take_log(), ["copy One."]);
}

#[test]
fn ask_again_puts_the_request_into_the_bar_without_sending_it() {
    let b = Bench::keeping("again");
    b.app.show_main(None);
    b.done("open the browser", "Open.");
    b.app.ask_again(b.id("open the browser"));
    assert!(b.app.bar_is_open.get());
    assert_eq!(b.app.bar_window.get_words(), "open the browser");
    assert_eq!(b.seen().len(), 1, "not sent");
    // A draft in the open bar is one step away.
    b.app.bar_window.set_words("half a thought".into());
    b.app.ask_again(b.id("open the browser"));
    assert_eq!(b.app.bar_window.get_words(), "open the browser");
    b.app.browse_history(Bar::later);
    assert_eq!(b.app.bar_window.get_words(), "half a thought");
}

#[test]
fn one_and_all_are_deleted() {
    let b = Bench::keeping("delete");
    b.app.show_main(None);
    b.done("one", "1");
    b.done("two", "2");
    b.done("three", "3");
    b.app.delete_task(b.id("two"));
    assert_eq!(b.lines(), ["# Today", "three", "one"]);
    assert!(!b.file().contains("two"));
    assert_eq!(b.app.model.borrow().requests(), ["three", "one"], "and not behind the arrow keys");
    b.will_say(false);
    b.app.delete_tasks();
    assert_eq!(b.lines().len(), 3);
    b.will_say(true);
    b.app.delete_tasks();
    assert!(b.lines().is_empty() && !b.main().get_has_history() && !b.folder.join("history.jsonl").exists());
    assert!(b.app.model.borrow().requests().is_empty());
}

/// "Say that again" must not bring back the answer of a task that was deleted.
#[test]
fn what_was_deleted_is_not_said_again() {
    let b = Bench::keeping("delete-again");
    b.app.show_main(None);
    let again = |b: &Bench| {
        b.ask("say that again", false);
        b.turn();
        b.status()
    };
    b.done("one", "The first.");
    assert_eq!(again(&b), "The first.");
    b.app.delete_task(b.id("one"));
    assert_eq!(again(&b), words::NOTHING_SAID);
    // By age, when the user chooses to keep less, and by itself once a day.
    let later = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 + 100 * 86_400;
    b.done("two", "The second.");
    b.app.sweep_history(later);
    assert_eq!(b.lines(), Vec::<String>::new());
    assert_eq!(again(&b), words::NOTHING_SAID);
    // Nothing removed, nothing forgotten.
    b.done("three", "The third.");
    b.app.set_keep_history(3);
    assert_eq!(again(&b), "The third.");
}

#[test]
fn do_not_keep_asks_and_removes_at_once() {
    let b = Bench::keeping("never");
    b.app.show_main(None);
    b.app.show_settings();
    b.done("before", "1");
    let chosen = || b.app.windows.borrow().settings.as_ref().unwrap().get_keep_history();
    assert_eq!(chosen(), 2, "30 days unless the user says otherwise");
    b.desk.take_log();
    b.will_say(false);
    b.app.set_keep_history(0);
    assert!(b.desk.take_log().contains(&"Delete the history of your tasks?".into()));
    assert!(chosen() == 2 && b.file().contains("before"));
    b.will_say(true);
    b.app.set_keep_history(0);
    assert!(chosen() == 0 && b.app.settings.get(&KEEP_HISTORY) == KeepHistory::Never);
    assert!(b.lines().is_empty() && !b.folder.join("history.jsonl").exists());
    b.done("after", "2");
    assert_eq!(b.lines(), ["# Today", "after"], "until Helios quits");
    assert!(!b.folder.join("history.jsonl").exists(), "nothing is written");
    // Longer again: nothing to ask, and what was asked meanwhile stays unwritten.
    b.app.set_keep_history(4);
    b.done("later", "3");
    assert!(b.file().contains("later") && !b.file().contains("after"));
}

#[test]
fn a_task_that_runs_when_helios_quits_is_kept_as_stopped() {
    let b = Bench::keeping("quits");
    b.ask("long work", false);
    b.ask("next", true);
    b.will_say(true);
    assert!(b.app.may_quit());
    let history = History::open(&b.folder.join("history.jsonl"), 0);
    let tasks: Vec<_> = history.entries().iter().map(|task| (task.request.as_str(), task.outcome)).collect();
    assert_eq!(tasks, [("long work", Outcome::Stopped), ("next", Outcome::Stopped)]);
}

#[test]
fn the_report_is_shown_before_it_is_saved() {
    let b = Bench::keeping("report");
    b.app.settings.set(&USER_NOTES, &"xylophone".to_string()).unwrap();
    std::fs::create_dir_all(b.folder.join("logs")).unwrap();
    std::fs::write(b.folder.join("logs/talks.txt"), "xylophone").unwrap();
    b.done("read xylophone.pdf", "It says xylophone.");
    b.app.show_settings();
    let window = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    assert_eq!(window.get_report(), "");
    b.app.show_report();
    let shown = window.get_report().to_string();
    assert!(shown.contains("macOS 27.3\nMemory 64 GB") && shown.contains("2026-03-01 09:05  done") && !shown.contains("xylophone"), "{shown}");
    let place = b.folder.join("chosen");
    std::fs::create_dir_all(&place).unwrap();
    b.app.save_report(); // nothing chosen
    assert_eq!(window.get_report_note(), "");
    b.desk.files.borrow_mut().push(place.clone());
    b.app.save_report();
    assert_eq!(std::fs::read_to_string(place.join("Helios report 2026-03-01.txt")).unwrap(), shown);
    assert_eq!(window.get_report_note(), "Saved as “Helios report 2026-03-01.txt”.");
    b.desk.files.borrow_mut()[0] = b.folder.join("not there");
    b.app.save_report();
    assert_eq!(window.get_report_note(), "The report could not be saved there. Choose another place.");
    b.app.close_report();
    assert_eq!(window.get_report(), "");
}

/// File names are never kept, and a file that cannot be read or changed is said, also with an empty list.
#[test]
fn file_names_stay_out_and_problems_are_said() {
    let b = Bench::keeping("files");
    std::fs::write(b.folder.join("xylophone.pdf"), "xylophone").unwrap();
    b.app.open_bar();
    b.app.bar.borrow_mut().attach([b.folder.join("xylophone.pdf")]);
    b.app.bar_window.set_words("what is this?".into());
    b.app.submit(false);
    b.end.send(Phase::Done("A letter.".into())).unwrap();
    b.until("it is over", |b| !b.app.model.borrow().is_running());
    assert!(b.file().contains("A letter.") && !b.file().contains("xylophone"), "{}", b.file());
    b.app.show_settings();
    b.app.show_report();
    let window = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    assert!(!window.get_report().contains("xylophone"));

    std::fs::remove_file(b.folder.join("history.jsonl")).unwrap();
    std::fs::create_dir_all(b.folder.join("history.jsonl/in the way")).unwrap();
    b.start_history();
    b.app.show_main(None);
    b.app.refresh_settings();
    assert!(b.rows().is_empty() && b.main().get_has_history());
    assert!(b.main().get_history_problem().contains("could not"));
    assert!(window.get_history_problem().contains("could not"));
}

/// Opening the page and taking in one more, with five thousand tasks in the file.
#[test]
fn five_thousand_do_not_slow_the_page() {
    let b = Bench::known("many");
    let line = |id: u32| {
        format!(
            "{{\"v\":1,\"id\":{id},\"at\":{},\"day\":\"2026-03-01\",\"time\":\"09:05\",\"spoken\":false,\"request\":\"a request of a usual length\",\"answer\":\"an answer of a usual length, about like this one\",\"outcome\":\"done\",\"code\":\"\",\"app\":\"Safari\",\"tookMs\":1500}}\n",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
        )
    };
    std::fs::write(b.folder.join("history.jsonl"), (1..=5000).map(line).collect::<String>()).unwrap();
    let began = Instant::now();
    b.start_history();
    b.app.show_main(None);
    let opened = began.elapsed();
    assert_eq!(b.rows().len(), 5001);
    let began = Instant::now();
    b.done("one more", "Done.");
    let added = began.elapsed();
    assert_eq!(b.rows().len(), 5002);
    eprintln!("5000 tasks: read and shown in {opened:?}, one more in {added:?}");
    assert!(opened.as_secs() < 3 && added.as_secs() < 2, "{opened:?} {added:?}");
}
