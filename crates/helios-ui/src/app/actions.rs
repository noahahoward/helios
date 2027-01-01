//! The page with the saved actions, and with what Helios has learned about where things belong and how sites are searched.
use super::*;
use helios_agent::{Habits, Net, Saved, Shortcut, Shortcuts, net::Tie};
use helios_core::settings::SAVE_ACTIONS;
use helios_screens::ActionRow;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub(super) struct Actions {
    habits: OnceCell<Habits>,
    net: OnceCell<Net>,
    shortcuts: OnceCell<Shortcuts>,
    /// Those the page shows, in its order.
    shown: RefCell<Vec<Saved>>,
    ties: RefCell<Vec<Tie>>,
    ways: RefCell<Vec<Shortcut>>,
    /// The last change could not be written.
    is_stuck: Cell<bool>,
}

fn when(last: i64, now: i64) -> String {
    match (now - last) / 86_400 {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        days => format!("{days} days ago"),
    }
}

fn times(uses: i64) -> String {
    if uses == 1 { "once".into() } else { format!("{uses} times") }
}

fn row(one: &Saved, now: i64) -> ActionRow {
    let page = if one.host.is_empty() { String::new() } else { format!(" on {}", one.host) };
    let words = one.wish.replace("{}", "…");
    ActionRow { words: words.into(), detail: format!("In {}{page}. Used {}, last {}.", one.app_name, times(one.uses), when(one.last, now)).into() }
}

fn tie_row(one: &Tie, now: i64) -> ActionRow {
    let words = format!("“{}” belongs to {}", one.word, one.place.name);
    ActionRow { words: words.into(), detail: format!("Last {}.", when(one.last, now)).into() }
}

fn way_row(one: &Shortcut, now: i64) -> ActionRow {
    let kinds: Vec<&str> = one.kinds.iter().map(|(kind, _)| kind.as_str()).collect();
    let kinds = if kinds.is_empty() { String::new() } else { format!("For {}. ", kinds.join(", ")) };
    let failed = if one.is_out { "It did not work the last time. " } else { "" };
    let detail = format!("{kinds}{failed}Used {}, last {}.", times(one.good.into()), when(one.last, now));
    ActionRow { words: format!("Searches {} directly", one.host()).into(), detail: detail.into() }
}

impl App {
    /// The saved actions of whoever does the tasks.
    pub fn keep_actions(&self, habits: Habits, net: Net, shortcuts: Shortcuts) {
        let _ = self.actions.shortcuts.set(shortcuts);
        let _ = self.actions.habits.set(habits);
        let _ = self.actions.net.set(net);
        self.refresh_actions();
    }

    pub(super) fn set_saves_actions(&self, on: bool) {
        self.keep(&SAVE_ACTIONS, on);
        self.refresh_actions();
    }

    pub(super) fn forget_action(&self, number: i32) {
        let one = usize::try_from(number).ok().and_then(|at| self.actions.shown.borrow().get(at).cloned());
        if let (Some(habits), Some(one)) = (self.actions.habits.get(), one) {
            self.actions.is_stuck.set(habits.forget(&one).is_err());
        }
        self.refresh_actions();
    }

    pub(super) fn forget_tie(&self, number: i32) {
        let one = usize::try_from(number).ok().and_then(|at| self.actions.ties.borrow().get(at).cloned());
        if let (Some(net), Some(one)) = (self.actions.net.get(), one) {
            self.actions.is_stuck.set(net.forget(&one).is_err());
        }
        self.refresh_actions();
    }

    pub(super) fn forget_shortcut(&self, number: i32) {
        let one = usize::try_from(number).ok().and_then(|at| self.actions.ways.borrow().get(at).cloned());
        if let (Some(shortcuts), Some(one)) = (self.actions.shortcuts.get(), one) {
            self.actions.is_stuck.set(shortcuts.forget(&one).is_err());
        }
        self.refresh_actions();
    }

    pub(super) fn forget_actions(&self) {
        let question = "Delete everything Helios has learned?";
        if let Some(habits) = self.actions.habits.get()
            && self.ask(|desk| desk.confirm(question, "Helios learns them anew as you use it.", "Delete"))
        {
            let net = self.actions.net.get().is_some_and(|net| net.clear().is_err());
            let ways = self.actions.shortcuts.get().is_some_and(|shortcuts| shortcuts.clear().is_err());
            self.actions.is_stuck.set(habits.clear().is_err() || net || ways);
        }
        self.refresh_actions();
    }

    pub(super) fn refresh_actions(&self) {
        let windows = self.windows.borrow();
        let Some(main) = &windows.main else { return };
        let shown = self.actions.habits.get().map(Habits::list).unwrap_or_default();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(0));
        main.set_actions(list(shown.iter().map(|one| row(one, now))));
        *self.actions.shown.borrow_mut() = shown;
        let ties = self.actions.net.get().map(Net::list).unwrap_or_default();
        main.set_ties(list(ties.iter().map(|one| tie_row(one, now))));
        *self.actions.ties.borrow_mut() = ties;
        let ways = self.actions.shortcuts.get().map(Shortcuts::list).unwrap_or_default();
        main.set_shortcuts(list(ways.iter().map(|one| way_row(one, now))));
        *self.actions.ways.borrow_mut() = ways;
        main.set_saves_actions(self.settings.get(&SAVE_ACTIONS));
        main.set_actions_problem(if self.actions.is_stuck.get() { "The file of saved actions could not be written." } else { "" }.into());
    }
}
