//! The small grey lines: what was done for an answer and why a task began, beside the answer, and what is still going on, at the
//! bottom of the main window and in the menu of the menu bar symbol.
use super::*;
use crate::Reminders;
use helios_agent::{
    history::Entry,
    progress::Progress as Trace,
    trace::{self, Cause, Doing, End, Step, Tense},
};
use helios_screens::{Doings, HistoryRow, MenuLine, Running, RunningRow, StepRow};
use slint::Model as _;
use std::collections::{HashMap, HashSet};

/// So often the times in the list of what runs move on while somebody can see it, and otherwise, for the menu. A reminder may be
/// hours away, and Helios should not wake up every second for that long.
const TICK: Duration = Duration::from_secs(1);
const SLOW_TICK: Duration = Duration::from_secs(60);
/// In letters. More of a request does not fit into a line or a menu.
const LONGEST_WORDS: usize = 60;

/// The steps of a task and the list made of them.
type Listed = (Vec<Step>, ModelRc<StepRow>);

#[derive(Default)]
pub(super) struct Lines {
    reminders: OnceCell<Reminders>,
    /// The tasks of the history whose steps are shown.
    opened: RefCell<HashSet<i32>>,
    /// The lists of steps as they are on the screen. The same one again, so that a row of the history changes only if its steps do.
    lists: RefCell<HashMap<i32, Listed>>,
    /// The steps of the running task as the history shows them.
    traced: RefCell<Vec<Step>>,
    /// Since when each thing has been seen to go on, and the number it has in the list.
    seen: RefCell<HashMap<Goes, (i32, Instant)>>,
    numbered: Cell<i32>,
    rows: Rc<VecModel<RunningRow>>,
    /// What the menu of the symbol says.
    menu: RefCell<Vec<(i32, String, bool)>>,
    ticking: Timer,
    every: Cell<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Store {
    Models,
    Dictation,
    Voices,
    VoicePrint,
    Pointer,
}

/// Something that goes on and, mostly, can be stopped.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Goes {
    Task(i32),
    /// Another program that uses Helios right now.
    Guest,
    Waiting(i32),
    Reminder(u64),
    Download(Store, String),
    Search,
    Update,
}

struct Item {
    goes: Goes,
    words: String,
    /// Said in place of how long it has been going on.
    time: Option<String>,
}

fn brief(words: &str) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.char_indices().nth(LONGEST_WORDS) {
        Some((end, _)) => format!("{}…", words[..end].trim_end()),
        None => words,
    }
}

fn so_long(time: Duration) -> String {
    match time.as_secs() {
        seconds @ 0..60 => format!("{seconds} s"),
        seconds @ 60..3600 => format!("{} min", seconds / 60),
        seconds => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
    }
}

fn due_in(left: Duration) -> String {
    match left.as_secs().div_ceil(60) {
        0 | 1 => "in under a minute".into(),
        minutes @ 2..60 => format!("in {minutes} min"),
        minutes => format!("in {} h {} min", minutes / 60, minutes % 60),
    }
}

fn title(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "1 running task".into(),
        count => format!("{count} running tasks"),
    }
}

/// The line of the menu. Choosing it stops the thing, so it says so. Seconds would be old at once.
fn menu_words(row: &RunningRow) -> String {
    let stop = if row.can_stop { "Stop: " } else { "" };
    let time = Some(row.time.as_str()).filter(|time| !time.ends_with(" s")).map(|time| format!(" · {time}")).unwrap_or_default();
    format!("{stop}{}{time}", row.words)
}

fn step_row(step: &Step) -> StepRow {
    let seconds = step.took.as_secs();
    StepRow {
        words: trace::one(step).into(),
        sign: match step.end {
            End::Worked => 0,
            End::Failed => 1,
            End::Declined => 2,
        },
        took: if seconds == 0 { "".into() } else { so_long(Duration::from_secs(seconds)).into() },
    }
}

fn step_rows(steps: &[Step]) -> ModelRc<StepRow> {
    list(steps.iter().map(step_row))
}

impl App {
    /// Where whoever works on the tasks writes down their steps.
    pub fn follow_steps(&self, trace: Trace) {
        self.model.borrow_mut().set_progress(trace);
    }

    /// The reminders that are set, so that they can be shown and taken back.
    pub fn follow_reminders(&self, reminders: Reminders) {
        let _ = self.lines.reminders.set(reminders);
    }

    pub(super) fn connect_lines(&self, main: &MainWindow) {
        connect!(self, main.global::<Doings>(), on_toggle_steps => |app, id| app.toggle_steps(id););
        connect!(self, main.global::<Running>(),
            on_stop => |app, id| app.stop_running(id);
            on_toggled => |app| app.refresh_running();
        );
    }

    /// Fills in why a task of the history began and what was done. `running` are its steps while it goes on.
    pub(super) fn say_about(&self, row: &mut HistoryRow, task: &Entry, running: Option<&[Step]>) {
        let steps = running.unwrap_or(&task.steps);
        let line = trace::summary(steps, if running.is_some() { Tense::Present } else { Tense::Past });
        row.cause = task.cause().map(|cause| cause.words()).unwrap_or_default().into();
        (row.did, row.missed) = (line.did.into(), line.missed.into());
        if row.did.is_empty() && row.missed.is_empty() {
            return;
        }
        row.steps_open = self.lines.opened.borrow().contains(&task.id);
        let mut lists = self.lines.lists.borrow_mut();
        let list = lists.entry(task.id).or_insert_with(|| (steps.to_vec(), step_rows(steps)));
        if list.0 != steps {
            *list = (steps.to_vec(), step_rows(steps));
        }
        row.steps = list.1.clone();
    }

    /// Tasks that are gone take their open lists along, because a later one may get the same number.
    pub(super) fn keep_lines_of(&self, is_there: impl Fn(i32) -> bool) {
        self.lines.opened.borrow_mut().retain(|id| is_there(*id));
        self.lines.lists.borrow_mut().retain(|id, _| is_there(*id));
    }

    fn toggle_steps(&self, id: i32) {
        let mut opened = self.lines.opened.borrow_mut();
        if !opened.remove(&id) {
            opened.insert(id);
        }
        drop(opened);
        self.refresh_history();
    }

    /// The lines of the status display, and everything that goes on.
    pub(super) fn refresh_lines(&self) {
        let Ok(model) = self.model.try_borrow() else { return };
        let (about, running) = (model.about(), model.activity().phase.is_running());
        drop(model);
        let line = trace::summary(&about.steps, if running { Tense::Present } else { Tense::Past });
        let doings = self.status.global::<Doings>();
        doings.set_cause(about.cause.as_ref().map(Cause::words).unwrap_or_default().into());
        doings.set_did(line.did.into());
        doings.set_missed(line.missed.into());
        let old = doings.get_steps();
        let new: Vec<StepRow> = about.steps.iter().map(step_row).collect();
        if old.iter().collect::<Vec<_>>() != new {
            doings.set_steps(list(new));
        }
        // The history has the task that runs on top, and its line moves on with it.
        if running && *self.lines.traced.borrow() != about.steps {
            *self.lines.traced.borrow_mut() = about.steps;
            self.refresh_history();
        }
        self.refresh_running();
    }

    /// The downloads that are under way, of every kind.
    fn downloads(&self) -> Vec<(Store, &Shelf)> {
        let voice = self.voice.as_ref();
        [
            (Store::Models, self.shelf.as_ref()),
            (Store::Dictation, voice.and_then(|voice| voice.dictation.as_ref())),
            (Store::Voices, voice.and_then(|voice| voice.mouth.as_ref())),
            (Store::Pointer, self.pointer.as_ref()),
            (Store::VoicePrint, voice.and_then(|voice| voice.know.as_ref()).map(|know| know.shelf())),
        ]
        .into_iter()
        .filter_map(|(store, shelf)| Some((store, shelf?)))
        .collect()
    }

    fn goes_on(&self) -> Vec<Item> {
        let mut all = vec![];
        let item = |goes, words: String| Item { goes, words, time: None };
        if let Ok(model) = self.model.try_borrow() {
            if let Some((task, _, doing)) = model.current_task() {
                let what = match doing {
                    Doing::Task => "Working",
                    Doing::Film => "Watching",
                    Doing::Game => "Playing",
                };
                all.push(item(Goes::Task(task.id), format!("{what}: {}", brief(&task.request))));
            }
            all.extend(model.guest().map(|line| item(Goes::Guest, brief(line))));
            all.extend(model.waiting_tasks().map(|task| item(Goes::Waiting(task.id), format!("Waiting: {}", brief(&task.request)))));
        }
        all.extend(self.lines.reminders.get().map(Reminders::list).unwrap_or_default().into_iter().map(|one| {
            let words = if one.about.is_empty() { "Reminder".into() } else { format!("Reminder: {}", brief(&one.about)) };
            Item { goes: Goes::Reminder(one.number), words, time: Some(due_in(one.due.duration_since(std::time::SystemTime::now()).unwrap_or_default())) }
        }));
        for (store, shelf) in self.downloads() {
            all.extend(shelf.downloading().into_iter().map(|name| item(Goes::Download(store, name.clone()), format!("Downloading {name}"))));
        }
        if let Some(search) = &self.search
            && matches!(search.standing(), search::Standing::Coming(_) | search::Standing::Preparing)
        {
            all.push(item(Goes::Search, "Installing web search".into()));
        }
        if self.is_updating() {
            all.push(item(Goes::Update, "Updating Helios".into()));
        }
        all
    }

    pub(super) fn refresh_running(&self) {
        let items = self.goes_on();
        let now = Instant::now();
        let mut seen = self.lines.seen.borrow_mut();
        seen.retain(|goes, _| items.iter().any(|item| item.goes == *goes));
        // A task says itself since when it works. The rest counts from when it was first seen.
        let began = self.model.try_borrow().ok().and_then(|model| model.current_task().map(|(task, began, _)| (task.id, began)));
        let rows: Vec<RunningRow> = items
            .into_iter()
            .map(|item| {
                let (number, since) = *seen.entry(item.goes.clone()).or_insert_with(|| {
                    self.lines.numbered.set(self.lines.numbered.get() + 1);
                    (self.lines.numbered.get(), now)
                });
                let since = began.filter(|(id, _)| item.goes == Goes::Task(*id)).map_or(since, |(_, began)| began);
                let time = item.time.unwrap_or_else(|| so_long(now.saturating_duration_since(since)));
                RunningRow { id: number, words: item.words.into(), time: time.into(), can_stop: item.goes != Goes::Update }
            })
            .collect();
        drop(seen);
        let model = &self.lines.rows;
        if model.row_count() == rows.len() {
            for (at, row) in rows.iter().enumerate() {
                if model.row_data(at).as_ref() != Some(row) {
                    model.set_row_data(at, row.clone());
                }
            }
        } else {
            model.set_vec(rows.clone());
        }
        let title = title(rows.len());
        if let Some(main) = &self.windows.borrow().main {
            let running = main.global::<Running>();
            running.set_rows(self.lines.rows.clone().into()); // the same one again changes nothing
            running.set_title(title.as_str().into());
            if rows.is_empty() {
                running.set_open(false);
            }
        }
        if let Some(tray) = &*self.tray.borrow() {
            let menu: Vec<_> = rows.iter().map(|row| (row.id, menu_words(row), row.can_stop)).collect();
            // A menu that is rebuilt every second cannot be used.
            if *self.lines.menu.borrow() != menu || tray.get_running_title() != title.as_str() {
                tray.set_running_title(title.as_str().into());
                tray.set_running_tasks(list(menu.iter().map(|(id, words, can_stop)| MenuLine { id: *id, words: words.as_str().into(), can_stop: *can_stop })));
                *self.lines.menu.borrow_mut() = menu;
            }
        }
        let is_seen = {
            let windows = self.windows.borrow();
            windows.open.contains("main") && windows.main.as_ref().is_some_and(|main| main.global::<Running>().get_open())
        };
        let every = if is_seen { TICK } else { SLOW_TICK };
        if rows.is_empty() {
            self.lines.ticking.stop();
        } else if !self.lines.ticking.running() || self.lines.every.get() != every {
            self.lines.every.set(every);
            let me = self.me.clone();
            self.lines.ticking.start(TimerMode::Repeated, every, move || {
                if let Some(app) = me.upgrade() {
                    app.refresh_running();
                }
            });
        }
    }

    /// From the list or from the menu, by the number of the line.
    pub(super) fn stop_running(&self, number: i32) {
        let goes = self.lines.seen.borrow().iter().find(|(_, (one, _))| *one == number).map(|(goes, _)| goes.clone());
        match goes {
            // As the stop button does, which also ends those that wait for their turn.
            Some(Goes::Task(id)) if self.model.borrow().current_task().is_some_and(|(task, ..)| task.id == id) => self.command(Command::Stop),
            Some(Goes::Guest) => self.command(Command::Stop),
            Some(Goes::Waiting(id)) => self.model.borrow_mut().drop_waiting_task(id),
            Some(Goes::Reminder(number)) => _ = self.lines.reminders.get().is_some_and(|reminders| reminders.cancel(number)),
            Some(Goes::Download(store, name)) => {
                if let Some((_, shelf)) = self.downloads().into_iter().find(|(one, _)| *one == store) {
                    shelf.pause(&name);
                }
            }
            Some(Goes::Search) => {
                if let Some(search) = &self.search {
                    search.cancel();
                }
            }
            Some(Goes::Task(_) | Goes::Update) | None => return,
        }
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long() {
        let s = Duration::from_secs;
        assert_eq!((so_long(s(5)), so_long(s(200)), so_long(s(3900))), ("5 s".into(), "3 min".into(), "1 h 5 min".into()));
        assert_eq!((due_in(s(20)), due_in(s(200)), due_in(s(3660))), ("in under a minute".into(), "in 4 min".into(), "in 1 h 1 min".into()));
        assert_eq!((title(0), title(1), title(6)), (String::new(), "1 running task".into(), "6 running tasks".into()));
    }

    #[test]
    fn a_line_of_the_menu_says_that_it_stops() {
        let row = |time: &str, can_stop| RunningRow { id: 1, words: "Downloading Holo".into(), time: time.into(), can_stop };
        assert_eq!(menu_words(&row("3 min", true)), "Stop: Downloading Holo · 3 min");
        assert_eq!(menu_words(&row("12 s", false)), "Downloading Holo");
    }
}
