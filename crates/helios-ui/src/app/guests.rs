//! Other agents: the switch in the settings, what is to be pasted into them, and who is connected. The server itself is not part
//! of the interface; whoever puts Helios together gives it in.
use super::*;
use helios_core::settings::OTHER_AGENTS;
use helios_screens::Connected;
use slint::Model as _;

/// So often the list of who is connected is looked at while the settings are open: nothing tells of a connection.
const LOOKS: Duration = Duration::from_secs(1);

/// What the settings do with the server for other agents.
pub trait OtherAgents {
    /// Off ends every connection and every call at once.
    fn switch(&self, on: bool) -> Result<(), String>;
    /// After a stop, a no or an ended connection.
    fn is_blocked(&self) -> bool;
    fn allow_again(&self);
    /// Those that are connected, by number and by what is shown about them.
    fn connected(&self) -> Vec<(u64, String)>;
    fn end(&self, connection: u64);
    /// Those the user has let in for every time, by what was shown about them.
    fn until_quit(&self) -> Vec<String>;
    /// Takes that back for the one at this place of `always`, and ends what it has open.
    fn forget(&self, place: usize);
    /// What is to be pasted into Claude Code, and into Codex.
    fn lines(&self) -> (String, String);
}

#[derive(Default)]
pub(super) struct Guests {
    agents: OnceCell<Rc<dyn OtherAgents>>,
    problem: RefCell<String>,
    looking: Timer,
}

impl App {
    /// Call it once. The switch stays as the user has left it.
    pub fn connect_agents(&self, agents: Rc<dyn OtherAgents>) {
        if self.guests.agents.set(agents).is_ok() && self.settings.get(&OTHER_AGENTS) {
            self.switch_agents(true);
        }
    }

    fn switch_agents(&self, on: bool) {
        let told = self.guests.agents.get().map_or(Ok(()), |agents| agents.switch(on));
        *self.guests.problem.borrow_mut() = told.err().unwrap_or_default();
    }

    fn set_other_agents(&self, on: bool) {
        self.keep(&OTHER_AGENTS, on);
        self.switch_agents(on);
        self.refresh_agents();
    }

    pub(super) fn connect_agent_settings(&self, window: &SettingsWindow) {
        connect!(self, window,
            on_set_agents => |app, on| app.set_other_agents(on);
            on_copy_agent_line => |app, which| app.copy_agent_line(which);
            on_end_agent => |app, connection| { if let Some(agents) = app.guests.agents.get() { agents.end(connection as u64) } app.refresh_agents() };
            on_forget_agent => |app, place| { if let Some(agents) = app.guests.agents.get() { agents.forget(place as usize) } app.refresh_agents() };
            on_allow_agents => |app| { if let Some(agents) = app.guests.agents.get() { agents.allow_again() } app.refresh_agents() };
        );
    }

    fn copy_agent_line(&self, which: i32) {
        if let Some(agents) = self.guests.agents.get() {
            let (claude, codex) = agents.lines();
            self.desk.copy(if which == 0 { &claude } else { &codex });
        }
    }

    /// Fills the section, and goes on looking as long as somebody can see it.
    pub(super) fn refresh_agents(&self) {
        let windows = self.windows.borrow();
        let (Some(window), Some(agents)) = (&windows.settings, self.guests.agents.get()) else { return };
        let on = self.settings.get(&OTHER_AGENTS);
        let (claude, codex) = agents.lines();
        window.set_agents_possible(true);
        window.set_agents_on(on);
        window.set_agents_claude(claude.into());
        window.set_agents_codex(codex.into());
        window.set_agents_blocked(agents.is_blocked());
        window.set_agents_problem(self.guests.problem.borrow().as_str().into());
        let connected: Vec<_> = agents.connected().into_iter().map(|(number, name)| Connected { number: number as i32, name: name.into() }).collect();
        // The same list again would make its rows anew, under the pointer of somebody who wants to press "End".
        if window.get_agents_connected().iter().collect::<Vec<_>>() != connected {
            window.set_agents_connected(list(connected));
        }
        let lasting = agents.until_quit().into_iter().enumerate().map(|(place, name)| Connected { number: place as i32, name: name.into() });
        let lasting: Vec<_> = lasting.collect();
        if window.get_agents_lasting().iter().collect::<Vec<_>>() != lasting {
            window.set_agents_lasting(list(lasting));
        }
        if !self.guests.looking.running() {
            let me = self.me.clone();
            self.guests.looking.start(TimerMode::Repeated, LOOKS, move || {
                let Some(app) = me.upgrade() else { return };
                if app.windows.borrow().open.contains("settings") { app.refresh_agents() } else { app.guests.looking.stop() }
            });
        }
    }
}
