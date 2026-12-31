//! The page with the saved actions.
use super::*;
use helios_agent::{Habits, Saved};
use helios_core::settings::SAVE_ACTIONS;
use helios_screens::ActionRow;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub(super) struct Actions {
    habits: OnceCell<Habits>,
    /// Those the page shows, in its order.
    shown: RefCell<Vec<Saved>>,
    /// The last change could not be written.
    is_stuck: Cell<bool>,
}

fn row(one: &Saved, now: i64) -> ActionRow {
    let page = if one.host.is_empty() { String::new() } else { format!(" on {}", one.host) };
    let times = if one.uses == 1 { "once".into() } else { format!("{} times", one.uses) };
    let when = match (now - one.last) / 86_400 {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        days => format!("{days} days ago"),
    };
    let words = one.wish.replace("{}", "…");
    ActionRow { words: words.into(), detail: format!("In {}{page}. Used {times}, last {when}.", one.app_name).into() }
}

impl App {
    /// The saved actions of whoever does the tasks.
    pub fn keep_actions(&self, habits: Habits) {
        let _ = self.actions.habits.set(habits);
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

    pub(super) fn forget_actions(&self) {
        let question = "Delete all saved actions?";
        if let Some(habits) = self.actions.habits.get()
            && self.ask(|desk| desk.confirm(question, "Helios learns them anew as you use it.", "Delete"))
        {
            self.actions.is_stuck.set(habits.clear().is_err());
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
        main.set_saves_actions(self.settings.get(&SAVE_ACTIONS));
        main.set_actions_problem(if self.actions.is_stuck.get() { "The file of saved actions could not be written." } else { "" }.into());
    }
}
