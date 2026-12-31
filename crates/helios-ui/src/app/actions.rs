//! The page with the saved actions, and with what Helios has learned about where things belong.
use super::*;
use helios_agent::{Habits, Net, Saved, net::Tie};
use helios_core::settings::SAVE_ACTIONS;
use helios_screens::ActionRow;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub(super) struct Actions {
    habits: OnceCell<Habits>,
    net: OnceCell<Net>,
    /// Those the page shows, in its order.
    shown: RefCell<Vec<Saved>>,
    ties: RefCell<Vec<Tie>>,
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

fn row(one: &Saved, now: i64) -> ActionRow {
    let page = if one.host.is_empty() { String::new() } else { format!(" on {}", one.host) };
    let times = if one.uses == 1 { "once".into() } else { format!("{} times", one.uses) };
    let words = one.wish.replace("{}", "…");
    ActionRow { words: words.into(), detail: format!("In {}{page}. Used {times}, last {}.", one.app_name, when(one.last, now)).into() }
}

fn tie_row(one: &Tie, now: i64) -> ActionRow {
    let page = if one.place.host.is_empty() { String::new() } else { format!(", on {}", one.place.host) };
    let words = format!("“{}” belongs to {}{page}", one.word, one.place.name);
    ActionRow { words: words.into(), detail: format!("Last {}.", when(one.last, now)).into() }
}

impl App {
    /// The saved actions of whoever does the tasks.
    pub fn keep_actions(&self, habits: Habits, net: Net) {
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

    pub(super) fn forget_actions(&self) {
        let question = "Delete everything Helios has learned?";
        if let Some(habits) = self.actions.habits.get()
            && self.ask(|desk| desk.confirm(question, "Helios learns them anew as you use it.", "Delete"))
        {
            let net = self.actions.net.get().is_some_and(|net| net.clear().is_err());
            self.actions.is_stuck.set(habits.clear().is_err() || net);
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
        main.set_saves_actions(self.settings.get(&SAVE_ACTIONS));
        main.set_actions_problem(if self.actions.is_stuck.get() { "The file of saved actions could not be written." } else { "" }.into());
    }
}
