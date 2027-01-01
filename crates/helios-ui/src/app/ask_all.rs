//! Every permission in one go, at the first start and from the page Permissions, and forgetting them again. The order and the
//! waiting are in `crate::asking`, this is what the user sees of it and does with it.
use super::*;
use crate::asking::{EVERY, EVERYTHING, Run, Seen, Standing, standing};
use helios_core::settings::{ASKED_CONTROL, ASKED_SCREEN, ASKING_GOES_ON};
use helios_screens::{AskRow, AskingState};

#[derive(Default)]
pub(super) struct All {
    run: RefCell<Option<Run>>,
    timer: Timer,
    left_out: RefCell<BTreeSet<&'static str>>,
    /// Something was asked for, or forgotten, that holds only after a new start.
    restart: Cell<bool>,
    /// Whether a question of the system is on the screen. Looking for it can take as long as the system likes, so it is done
    /// on a thread of its own.
    look: Arc<Mutex<Look>>,
}

#[derive(Default)]
struct Look {
    is_open: Option<bool>,
    is_on_its_way: bool,
}

/// The page of the first start that is about permissions.
const ASKING_PAGE: i32 = 2;

fn words(what: Permission) -> (&'static str, &'static str) {
    match what {
        Permission::Desktop => ("Desktop folder", "To find the files you ask for."),
        Permission::Documents => ("Documents folder", "To find and save files you ask for."),
        Permission::Downloads => ("Downloads folder", "To find the files you ask for."),
        Permission::Hearing | Permission::Microphone => ("Microphone", "So you can talk to Helios."),
        Permission::Speech => ("Speech", "To turn what you say into text, on this computer."),
        Permission::Camera => ("Camera", "Only while you switch it on."),
        Permission::Notifications => ("Notifications", "Helios does not send any yet."),
        Permission::Calendars => ("Calendar", "Helios does not use it yet."),
        Permission::Reminders => ("Reminders", "Helios does not use them yet. Its alarms work without."),
        Permission::Control => ("Use apps", "To click and type for you."),
        Permission::Screen => ("See windows", "To see the window it works in."),
    }
}

impl App {
    pub(super) fn connect_asking(&self, asking: AskingState) {
        connect!(self, asking,
            on_choose => |app, row, on| app.choose_to_ask(row, on);
            on_ask_all => |app| app.ask_all();
            on_ask_missing => |app| app.ask_missing();
            on_reset => |app| app.reset_permissions();
            on_go_on => |app| app.go_on_without();
            on_stop => |app| app.stop_asking();
            on_start_again => |app| app.start_again();
        );
    }

    /// While it does, nothing else makes the system ask: never two questions at once.
    pub(super) fn is_asking_all(&self) -> bool {
        self.all.run.borrow().is_some()
    }

    /// Those Helios has asked for, of which the system does not say whether it was asked.
    fn noted(&self) -> Vec<Permission> {
        let noted = [(Permission::Control, &ASKED_CONTROL), (Permission::Screen, &ASKED_SCREEN)];
        noted.into_iter().filter(|(_, key)| self.settings.get(key)).map(|(what, _)| what).collect()
    }

    pub(super) fn note_asked(&self, what: Permission) {
        match what {
            Permission::Control if !self.settings.get(&ASKED_CONTROL) => self.keep(&ASKED_CONTROL, true),
            Permission::Screen if !self.settings.get(&ASKED_SCREEN) => self.keep(&ASKED_SCREEN, true),
            _ => {}
        }
    }

    /// What the last look saw. None before the first one is back.
    fn question_is_open(&self) -> Option<bool> {
        self.all.look.lock().unwrap_or_else(|broken| broken.into_inner()).is_open
    }

    fn look_for_question(&self) {
        let look = self.all.look.clone();
        let mut last = look.lock().unwrap_or_else(|broken| broken.into_inner());
        let Some(around) = self.around.clone() else {
            last.is_open = Some(false);
            return;
        };
        if std::mem::replace(&mut last.is_on_its_way, true) {
            return;
        }
        drop(last);
        let look = self.all.look.clone();
        let thread = std::thread::Builder::new().name("system-question".into()).spawn(move || {
            let is_open = around.system_asks();
            *look.lock().unwrap_or_else(|broken| broken.into_inner()) = Look { is_open: Some(is_open), is_on_its_way: false };
        });
        if thread.is_err() {
            self.all.look.lock().unwrap_or_else(|broken| broken.into_inner()).is_on_its_way = false;
        }
    }

    #[cfg(test)]
    pub(super) fn is_looking_for_a_question(&self) -> bool {
        self.all.look.lock().unwrap_or_else(|broken| broken.into_inner()).is_on_its_way
    }

    fn choose_to_ask(&self, row: i32, on: bool) {
        let Some(what) = EVERYTHING.get(row as usize).copied() else { return };
        let name = words(what).0;
        if on {
            self.all.left_out.borrow_mut().remove(name);
        } else {
            self.all.left_out.borrow_mut().insert(name);
        }
        self.refresh_asking();
    }

    /// At the first start: everything the user has not left out.
    fn ask_all(&self) {
        let left_out = self.all.left_out.borrow();
        let wanted: Vec<_> = EVERYTHING.into_iter().filter(|what| !left_out.contains(words(*what).0)).collect();
        drop(left_out);
        self.start_asking(&wanted);
    }

    fn ask_missing(&self) {
        self.start_asking(&EVERYTHING);
    }

    fn start_asking(&self, wanted: &[Permission]) {
        if self.is_asking_all() {
            return;
        }
        // A task, another program at work, or the camera may be waiting for a question of its own.
        let works = self.model.borrow().is_running() || self.model.borrow().guest().is_some();
        if works || self.camera_asks() {
            self.ask(|desk| desk.confirm("Helios is busy", "Stop what it is doing first, then try again.", "OK"));
            return;
        }
        *self.all.run.borrow_mut() = Some(Run::new(wanted, self.settings.get(&FULL_ACCESS)));
        self.all.restart.set(false);
        self.all.look.lock().unwrap_or_else(|broken| broken.into_inner()).is_open = None;
        let me = self.me.clone();
        self.all.timer.start(TimerMode::Repeated, EVERY, move || {
            if let Some(app) = me.upgrade() {
                app.asking_tick();
            }
        });
        self.asking_tick();
    }

    /// Twice a second while it asks.
    pub(super) fn asking_tick(&self) {
        let noted = self.noted();
        let looked = self.question_is_open();
        self.look_for_question();
        // Not held while anything else runs: a question of the system may let other news in.
        let Some(mut run) = self.all.run.borrow_mut().take() else { return };
        // Whether one is done with is only judged once it has been looked for a question on the screen.
        if run.current().is_none() || looked.is_some() {
            let seen = Seen { question_is_open: looked.unwrap_or(false), has_keyboard: self.window_with_keyboard().is_some() };
            run.tick(&*self.permissions, &noted, seen);
        }
        for what in run.asked() {
            self.note_asked(*what);
        }
        if run.is_over() {
            self.asking_is_over(&run);
        } else {
            *self.all.run.borrow_mut() = Some(run);
        }
        self.access.borrow_mut().refresh();
        self.refresh_permissions();
    }

    fn asking_is_over(&self, run: &Run) {
        self.all.timer.stop();
        let needs_start = run.asked().iter().any(|what| matches!(what, Permission::Control | Permission::Screen));
        self.all.restart.set(needs_start);
    }

    fn go_on_without(&self) {
        let seen = Seen { question_is_open: self.question_is_open() != Some(false), has_keyboard: self.window_with_keyboard().is_some() };
        if let Some(run) = self.all.run.borrow_mut().as_mut() {
            run.go_on(&*self.permissions, seen);
        }
        self.asking_tick();
    }

    fn stop_asking(&self) {
        let run = self.all.run.borrow_mut().take();
        if let Some(mut run) = run {
            run.stop();
            self.asking_is_over(&run);
        }
        self.refresh_permissions();
    }

    /// Only Helios' own entries, and only after a yes here: it stops working until they are given anew.
    fn reset_permissions(&self) {
        let detail = "Helios forgets what you have allowed it, and stops working until you allow it again. Other apps are not touched.";
        if self.is_asking_all() || !self.ask(|desk| desk.confirm("Reset permissions?", detail, "Reset")) {
            return;
        }
        let works = self.model.borrow().can_stop();
        if works {
            self.model.borrow_mut().stop();
        }
        self.camera_off();
        self.end_voice();
        for what in EVERYTHING {
            self.permissions.reset(what);
        }
        self.keep(&ASKED_CONTROL, false);
        self.keep(&ASKED_SCREEN, false);
        self.all.restart.set(true);
        self.access.borrow_mut().refresh();
        self.refresh_permissions();
        self.refresh();
        if self.ask(|desk| desk.confirm("Start Helios again?", "Some of this takes effect only after a new start.", "Start again")) {
            self.start_again();
        }
    }

    fn start_again(&self) {
        if !self.may_quit() {
            return;
        }
        if self.windows.borrow().welcome.is_some() {
            self.keep(&ASKING_GOES_ON, true);
        }
        if self.desk.restart() {
            let _ = slint::quit_event_loop();
        } else {
            self.ask(|desk| desk.confirm("Helios could not start itself again", "Quit it and open it again.", "OK"));
        }
    }

    /// The page of the first start that was left for a new start, if there is one.
    pub(super) fn goes_on_at(&self) -> Option<i32> {
        let goes_on = self.settings.get(&ASKING_GOES_ON);
        if goes_on {
            self.keep(&ASKING_GOES_ON, false);
        }
        goes_on.then_some(ASKING_PAGE)
    }

    fn ask_rows(&self) -> Vec<AskRow> {
        let (noted, all_wanted) = (self.noted(), self.settings.get(&FULL_ACCESS));
        let run = self.all.run.borrow();
        let current = run.as_ref().and_then(Run::current);
        let left_out = self.all.left_out.borrow();
        EVERYTHING
            .into_iter()
            .map(|what| {
                let (name, why) = words(what);
                let stands = standing(&*self.permissions, what, all_wanted, noted.contains(&what));
                let is_some = self.permissions.state(what) == Allowed::Some;
                let state = match stands {
                    _ if current == Some(what) => "Asking now",
                    Standing::Allowed => "Allowed",
                    _ if is_some => "Allowed for some apps",
                    Standing::NotAllowed => "Not allowed",
                    Standing::NotAsked => "Not asked yet",
                };
                let is_allowed = stands == Standing::Allowed;
                AskRow {
                    name: name.into(),
                    why: why.into(),
                    state: state.into(),
                    good: is_allowed,
                    chosen: !left_out.contains(name),
                    choosable: !is_allowed,
                    now: current == Some(what),
                    // These have no row of their own on the page Permissions.
                    also: !matches!(what, Permission::Control | Permission::Screen | Permission::Hearing | Permission::Speech | Permission::Camera),
                }
            })
            .collect()
    }

    pub(super) fn refresh_asking(&self) {
        let rows = self.ask_rows();
        let missing = rows.iter().any(|row| row.choosable && row.chosen);
        let rows = list(rows);
        let is_free = self.question_is_open() == Some(false);
        let (running, can_go_on, hint) = {
            let run = self.all.run.borrow();
            let current = run.as_ref().and_then(Run::current);
            let choose = if self.settings.get(&FULL_ACCESS) { "choose all apps" } else { "add the apps you want" };
            let hint = match current {
                Some(what) if run.as_ref().is_some_and(Run::is_in_settings) => match what {
                    Permission::Notifications => "In the System Settings: allow notifications for Helios. Then come back here.".to_string(),
                    Permission::Control => format!("In the System Settings: switch Helios on and {choose}. Then come back here."),
                    _ => "In the System Settings: switch Helios on. Then come back here.".to_string(),
                },
                Some(_) => "Answer the question of macOS.".to_string(),
                None => String::new(),
            };
            let can_go_on = is_free && current.is_some_and(|what| !self.permissions.is_looking(what));
            (run.is_some(), can_go_on, hint)
        };
        let fill = |asking: AskingState| {
            asking.set_rows(rows.clone());
            asking.set_running(running);
            asking.set_missing(missing);
            asking.set_can_go_on(can_go_on);
            asking.set_hint(hint.as_str().into());
            asking.set_restart(self.all.restart.get());
        };
        let windows = self.windows.borrow();
        if let Some(main) = &windows.main {
            fill(main.global::<AskingState>());
        }
        if let Some(welcome) = &windows.welcome {
            fill(welcome.global::<AskingState>());
        }
    }
}
