//! The history on the page with the tasks, how long it is kept, and the report for a bug.
use super::*;
use crate::report;
use helios_agent::history::{Entry, History, Outcome, When};
use helios_core::settings::{KEEP_HISTORY, KeepHistory};
use helios_platform::{Computer, Moment};
use helios_screens::HistoryRow;
use slint::Model as _;
use std::{
    fs,
    io::Write as _,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// How often Helios looks whether a day has passed. A timer of a whole day would stand still while the computer sleeps.
const SWEEP_LOOK: Duration = Duration::from_secs(60 * 60);
const DAY: i64 = 86_400;
/// So many letters of an answer are shown until the user asks for all of it.
const SHORT_ANSWER: usize = 280;
const SHORT_LINES: usize = 4;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

#[derive(Default)]
pub(super) struct Past {
    history: RefCell<History>,
    /// The rows of the page. Changed in place, so the list stays where the user has scrolled to.
    rows: Rc<VecModel<HistoryRow>>,
    computer: OnceCell<Arc<dyn Computer>>,
    /// Lines about this computer, for the report.
    about: OnceCell<Vec<String>>,
    logs: OnceCell<PathBuf>,
    query: RefCell<String>,
    /// The task whose answer is shown in full.
    unfolded: Cell<Option<i32>>,
    /// The version of the tasks of the model that the page shows.
    shown: Cell<u64>,
    /// The report while it is on the screen. It is saved exactly as it was shown.
    report: RefCell<String>,
    report_note: RefCell<String>,
    swept: Cell<i64>,
    sweeping: Timer,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs().try_into().unwrap_or(0))
}

fn day(moment: &Moment) -> String {
    format!("{:04}-{:02}-{:02}", moment.year, moment.month, moment.day)
}

/// Days since 1970, after Howard Hinnant's "days_from_civil".
fn number(day: &str) -> Option<i64> {
    let mut parts = day.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let year = year - i64::from(month <= 2);
    let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    Some(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
}

/// "Today", "Yesterday", "29 December", or with the year if that is another one.
fn heading(of: &str, today: &str) -> String {
    match number(today).zip(number(of)).map(|(today, of)| today - of) {
        Some(0) => return "Today".into(),
        Some(1) => return "Yesterday".into(),
        _ => {}
    }
    let mut parts = of.split('-');
    let (year, month, date) = (parts.next(), parts.next().and_then(|m| m.parse::<usize>().ok()), parts.next().and_then(|d| d.parse::<u8>().ok()));
    let (Some(year), Some(month @ 1..=12), Some(date)) = (year, month, date) else { return of.into() };
    if today.starts_with(year) { format!("{date} {}", MONTHS[month - 1]) } else { format!("{date} {} {year}", MONTHS[month - 1]) }
}

fn took(ms: u64) -> String {
    match ms / 1000 {
        0 => String::new(),
        seconds @ 1..60 => format!("{seconds} s"),
        seconds @ 60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        seconds => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
    }
}

/// The start of a long answer. None if it is short.
fn short(answer: &str) -> Option<String> {
    let lines = answer.match_indices('\n').nth(SHORT_LINES - 1).map(|(at, _)| at);
    let letters = answer.char_indices().nth(SHORT_ANSWER).map(|(at, _)| at);
    let end = lines.into_iter().chain(letters).min()?;
    Some(format!("{}…", answer[..end].trim_end()))
}

fn problem(history: &History) -> &'static str {
    if history.is_stuck() {
        "Helios could not change the file of the history. What you deleted may come back, and new tasks may be gone when you quit."
    } else {
        ""
    }
}

/// Changes only what differs: the list keeps its place as long as the rows around it stay.
fn update(model: &VecModel<HistoryRow>, rows: Vec<HistoryRow>) {
    let old: Vec<HistoryRow> = model.iter().collect();
    let start = old.iter().zip(&rows).take_while(|(one, other)| one == other).count();
    let end = old[start..].iter().rev().zip(rows[start..].iter().rev()).take_while(|(one, other)| one == other).count();
    let (before, after) = (old.len() - start - end, rows.len() - start - end);
    let mut new = rows.into_iter().skip(start).take(after);
    for (at, row) in (start..).zip(new.by_ref().take(before)) {
        model.set_row_data(at, row);
    }
    for _ in after..before {
        model.remove(start + after);
    }
    for (at, row) in (start + before..).zip(new) {
        model.insert(at, row);
    }
}

/// `pending` says how a task that is not over is doing.
fn row(task: &Entry, pending: Option<&str>, unfolded: bool) -> HistoryRow {
    let (state, tone) = match (pending, task.outcome) {
        (Some(state), _) => (state, 2),
        (None, Outcome::Done) => ("Done", 1),
        (None, Outcome::NotSure) => ("Not sure", 2),
        (None, Outcome::NotDone) => ("Not done", 3),
        (None, Outcome::Stopped) => ("Stopped", 0),
        (None, Outcome::Failed) => ("Failed", 3),
    };
    let spoken = if task.spoken { "spoken".into() } else { String::new() };
    let detail = [task.when.time.clone(), task.app.clone(), took(task.took_ms), spoken];
    let answer = task.answer.trim(); // empty lines around it would only tear the row apart
    let short = short(answer);
    HistoryRow {
        id: task.id,
        heading: "".into(),
        request: task.request.as_str().into(),
        can_unfold: short.is_some(),
        unfolded: unfolded && short.is_some(),
        answer: short.filter(|_| !unfolded).unwrap_or_else(|| answer.into()).into(),
        detail: detail.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ").into(),
        state: state.into(),
        tone,
        can_copy: !answer.is_empty(),
        over: pending.is_none(),
    }
}

impl App {
    /// The history that stays. `about` are lines about this computer and `logs` the folder of Helios' log, both for the report.
    pub fn keep_history(&self, history: History, computer: Arc<dyn Computer>, about: Vec<String>, logs: PathBuf) {
        *self.past.history.borrow_mut() = history;
        let _ = self.past.about.set(about);
        let _ = self.past.logs.set(logs);
        let _ = self.past.computer.set(computer.clone());
        self.model.borrow_mut().set_clock(move || {
            let moment = computer.now();
            When { at: now(), day: day(&moment), time: format!("{:02}:{:02}", moment.hour, moment.minute) }
        });
        self.sweep_history(now());
        let me = self.me.clone();
        self.past.sweeping.start(TimerMode::Repeated, SWEEP_LOOK, move || {
            if let Some(app) = me.upgrade().filter(|app| now() - app.past.swept.get() >= DAY) {
                app.sweep_history(now());
            }
        });
    }

    fn sweep_history(&self, now: i64) {
        self.past.swept.set(now);
        self.past.history.borrow_mut().sweep(self.settings.get(&KEEP_HISTORY), now);
        self.refresh_history();
    }

    /// Takes in what is over, and shows what has changed.
    pub(super) fn record_history(&self) {
        // A dialog of the system may be open in the middle of something. Then the next look does it.
        let Ok(mut model) = self.model.try_borrow_mut() else { return };
        let (finished, version) = (model.take_finished(), model.tasks_version());
        drop(model);
        if finished.is_empty() && version == self.past.shown.get() {
            return;
        }
        let keep = self.settings.get(&KEEP_HISTORY);
        for task in finished {
            self.past.history.borrow_mut().add(task, keep);
        }
        self.refresh_history();
    }

    /// Before the program ends.
    pub(super) fn end_history(&self) {
        self.model.borrow_mut().end_tasks();
        self.record_history();
    }

    pub(super) fn refresh_history(&self) {
        let windows = self.windows.borrow();
        let Some(main) = &windows.main else { return };
        let model = self.model.borrow();
        self.past.shown.set(model.tasks_version());
        let history = self.past.history.borrow();
        let query = self.past.query.borrow();
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(Into::into).collect();
        let running = usize::from(model.is_running());
        // Those that are not over, the newest first, and then what the history has.
        let open: Vec<_> = model.open_tasks().enumerate().map(|(at, task)| (task, Some(if at < running { "Working…" } else { "Waiting" }))).collect();
        let open_matches = |task: &Entry| words.iter().all(|word| task.request.to_lowercase().contains(word));
        let mut tasks: Vec<(&Entry, Option<&str>)> =
            open.iter().rev().copied().filter(|(task, _)| open_matches(task)).chain(history.search(&query).map(|task| (task, None))).collect();
        tasks.sort_by(|(one, _), (other, _)| other.when.day.cmp(&one.when.day).then(other.when.at.cmp(&one.when.at)));
        let today = self.past.computer.get().map(|computer| day(&computer.now())).unwrap_or_default();
        let mut rows = Vec::with_capacity(tasks.len() + 16);
        let mut last = None;
        for (task, pending) in tasks {
            if last != Some(&task.when.day) {
                last = Some(&task.when.day);
                rows.push(HistoryRow { heading: heading(&task.when.day, &today).into(), ..HistoryRow::default() });
            }
            rows.push(row(task, pending, self.past.unfolded.get() == Some(task.id) && pending.is_none()));
        }
        let problem = problem(&history);
        // With a problem the page shows itself even without tasks, or nobody would hear of it.
        main.set_has_history(!history.entries().is_empty() || !open.is_empty() || !problem.is_empty());
        update(&self.past.rows, rows);
        main.set_history(self.past.rows.clone().into()); // the same one again changes nothing
        main.set_history_query(query.as_str().into());
        main.set_history_problem(problem.into());
    }

    pub(super) fn search_history(&self, words: String) {
        *self.past.query.borrow_mut() = words;
        self.refresh_history();
    }

    pub(super) fn unfold_task(&self, id: i32) {
        self.past.unfolded.set(Some(id).filter(|id| self.past.unfolded.get() != Some(*id)));
        self.refresh_history();
    }

    pub(super) fn copy_answer(&self, id: i32) {
        if let Some(task) = self.past.history.borrow().find(id) {
            self.desk.copy(&task.answer);
        }
    }

    /// The request stands in the bar, and the user decides whether to send it.
    pub(super) fn ask_again(&self, id: i32) {
        let Some(request) = self.past.history.borrow().find(id).map(|task| task.request.replace('\n', " ")) else { return };
        let was_open = self.bar_is_open.get();
        self.open_bar();
        if !self.bar_is_open.get() {
            return;
        }
        let words = {
            let mut bar = self.bar.borrow_mut();
            bar.text = self.bar_window.get_words().into();
            bar.put(&request);
            bar.text.clone()
        };
        self.bar_window.set_words(words.into());
        if was_open {
            self.desk.come_forward(&self.bar_window.window().window_handle());
            self.bar_window.invoke_take_focus();
        }
    }

    pub(super) fn delete_task(&self, id: i32) {
        let Some(request) = self.past.history.borrow().find(id).map(|task| task.request.clone()) else { return };
        self.past.history.borrow_mut().remove(id);
        // Also from what the arrow keys of the bar bring back.
        self.model.borrow_mut().forget_request(|old| {
            let old = helios_actions::text::hidden(old);
            request == old || request.starts_with(&format!("{old}\n"))
        });
        self.refresh_history();
    }

    pub(super) fn delete_tasks(&self) {
        let detail = "They are gone for good. Tasks that are not over stay.";
        if self.ask(|desk| desk.confirm("Delete all tasks?", detail, "Delete all")) {
            self.past.history.borrow_mut().clear();
            self.model.borrow_mut().forget_requests();
            self.past.query.borrow_mut().clear();
        }
        self.refresh_history();
    }

    // Settings

    pub(super) fn kept_for(&self) -> i32 {
        let keep = self.settings.get(&KEEP_HISTORY);
        KeepHistory::ALL.iter().position(|one| *one == keep).map_or(2, |at| at as i32)
    }

    /// Whatever takes tasks away asks first.
    pub(super) fn set_keep_history(&self, index: i32) {
        let keep = KeepHistory::ALL[index.clamp(0, 4) as usize];
        if keep == self.settings.get(&KEEP_HISTORY) {
            return;
        }
        let question = {
            let history = self.past.history.borrow();
            let older = history.older_than(keep, now());
            if keep == KeepHistory::Never {
                (!history.entries().is_empty() || history.has_files()).then(|| {
                    let detail = "What Helios kept is removed now and cannot be brought back. From now on the list is gone when you quit.";
                    ("Delete the history of your tasks?".to_string(), detail)
                })
            } else {
                (older > 0).then(|| {
                    let tasks = if older == 1 { "1 older task".into() } else { format!("{older} older tasks") };
                    (format!("Delete {tasks}?"), "They are older than what you chose to keep, and cannot be brought back.")
                })
            }
        };
        if question.is_none_or(|(question, detail)| self.ask(|desk| desk.confirm(&question, detail, "Delete"))) {
            self.keep(&KEEP_HISTORY, keep);
            self.past.history.borrow_mut().sweep(keep, now());
            if keep == KeepHistory::Never {
                self.model.borrow_mut().forget_requests();
            }
            self.refresh_history();
        }
        self.refresh_settings(); // the choice goes back if the answer was no
    }

    pub(super) fn history_problem(&self) -> &'static str {
        problem(&self.past.history.borrow())
    }

    // The report for a bug

    fn refresh_report(&self) {
        if let Some(window) = &self.windows.borrow().settings {
            window.set_report(self.past.report.borrow().as_str().into());
            window.set_report_note(self.past.report_note.borrow().as_str().into());
        }
    }

    pub(super) fn show_report(&self) {
        let history = self.past.history.borrow();
        let tasks: Vec<&Entry> = history.search("").collect();
        let text = report::report(&report::Sources {
            about: self.past.about.get().map_or(&[], Vec::as_slice),
            memory: self.past.computer.get().map_or(0, |computer| computer.memory().physical),
            settings: &self.settings,
            logs: self.past.logs.get().map(PathBuf::as_path),
            tasks: &tasks,
        });
        *self.past.report.borrow_mut() = text;
        self.past.report_note.borrow_mut().clear();
        self.refresh_report();
        // Into sight, when the window has made room for it.
        later_here(self, |app| {
            if let Some(window) = &app.windows.borrow().settings {
                window.invoke_show_privacy();
            }
        });
    }

    pub(super) fn close_report(&self) {
        self.past.report.borrow_mut().clear();
        self.past.report_note.borrow_mut().clear();
        self.refresh_report();
    }

    pub(super) fn save_report(&self) {
        let text = self.past.report.borrow().clone();
        if text.is_empty() {
            return;
        }
        // The dialog of the system chooses folders and files. A file stands for the folder it is in.
        let Some(chosen) = self.ask(|desk| desk.choose(Choice::Files)).into_iter().next() else { return };
        let folder = if chosen.is_dir() { chosen.as_path() } else { chosen.parent().unwrap_or(Path::new("/")) };
        let today = self.past.computer.get().map(|computer| format!(" {}", day(&computer.now()))).unwrap_or_default();
        *self.past.report_note.borrow_mut() = match write_new(folder, &format!("Helios report{today}"), &text) {
            Ok(name) => format!("Saved as “{name}”."),
            Err(_) => "The report could not be saved there. Choose another folder.".into(),
        };
        self.refresh_report();
    }
}

/// Never over a file that is there already. Gives the name it got.
fn write_new(folder: &Path, name: &str, text: &str) -> std::io::Result<String> {
    for number in 1..100 {
        let name = if number == 1 { format!("{name}.txt") } else { format!("{name} {number}.txt") };
        match fs::OpenOptions::new().write(true).create_new(true).open(folder.join(&name)) {
            Ok(mut file) => return file.write_all(text.as_bytes()).map(|()| name),
            Err(problem) if problem.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(problem) => return Err(problem),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_changed_in_place() {
        let rows = |ids: &[i32]| ids.iter().map(|id| HistoryRow { id: *id, ..HistoryRow::default() }).collect::<Vec<_>>();
        let model = VecModel::default();
        for wanted in [&[1, 2, 3, 4][..], &[1, 9, 3, 4], &[1, 3, 4], &[0, 1, 3, 4], &[0, 7, 8, 4], &[], &[5, 5], &[5, 5, 5], &[5]] {
            update(&model, rows(wanted));
            assert_eq!(model.iter().collect::<Vec<_>>(), rows(wanted), "{wanted:?}");
        }
    }

    #[test]
    fn days_have_headings() {
        assert_eq!(number("1970-01-01"), Some(0));
        assert_eq!(number("2000-03-01").zip(number("2000-02-28")).map(|(a, b)| a - b), Some(2));
        for (of, words) in [("2027-01-01", "Today"), ("2026-12-31", "Yesterday"), ("2026-12-29", "29 December 2026"), ("2027-01-02", "2 January"), ("", "")] {
            assert_eq!(heading(of, "2027-01-01"), words);
        }
    }

    #[test]
    fn long_answers_are_cut() {
        assert_eq!(short("short\nanswer"), None);
        assert_eq!(short("1\n2\n3\n4\n5").as_deref(), Some("1\n2\n3\n4…"));
        assert_eq!(short(&"é".repeat(400)).map(|short| short.chars().count()), Some(281));
        assert_eq!((took(900), took(12_000), took(125_000), took(3_700_000)), (String::new(), "12 s".into(), "2 min 5 s".into(), "1 h 1 min".into()));
    }

    #[test]
    fn a_report_never_replaces_a_file() {
        let folder = std::env::temp_dir().join(helios_core::id::TaskId::new().0);
        fs::create_dir_all(&folder).unwrap();
        assert_eq!(write_new(&folder, "r", "one").unwrap(), "r.txt");
        assert_eq!(write_new(&folder, "r", "two").unwrap(), "r 2.txt");
        assert_eq!(fs::read_to_string(folder.join("r.txt")).unwrap(), "one");
        fs::remove_dir_all(folder).unwrap();
    }
}
