//! When Helios looks for a newer version, when it puts it in place, and what it shows meanwhile. How is in `update.rs`.
use super::*;
use crate::update::{News, State, Updater};
use helios_core::settings::{AUTO_UPDATE, UPDATE_ASKED, UPDATE_FAILED};

/// Not in the first moments, when somebody has opened Helios to use it. After that once a day.
const FIRST_LOOK: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const FOLLOW: Duration = Duration::from_millis(250);
/// The question whether Helios may do this by itself comes when its window has been there for a moment.
const ASK_AFTER: Duration = Duration::from_secs(2);

pub(super) struct Update {
    updater: Option<RefCell<Updater>>,
    pub(super) window: UpdateWindow,
    looks: Timer,
    follows: Timer,
    /// The user has pressed the button, so this one is installed whatever the setting says.
    is_wanted: Cell<bool>,
}

impl Update {
    pub(super) fn new(updater: Option<Updater>) -> Result<Self, slint::PlatformError> {
        let window = UpdateWindow::new()?;
        Ok(Self { updater: updater.map(RefCell::new), window, looks: Timer::default(), follows: Timer::default(), is_wanted: Cell::new(false) })
    }
}

/// What the settings say, and the button beside it.
fn words(state: &State, waits: bool) -> (String, &'static str) {
    match state {
        State::Unknown => (String::new(), "Check for updates"),
        State::Looking => ("Looking for a new version…".into(), ""),
        State::Current => ("This is the newest version.".into(), "Check for updates"),
        State::Ready(news) => (format!("Version {} is there. {}", news.version, news.note).trim().into(), "Update now"),
        State::Updating(news, progress) => (format!("Updating to {}. {}", news.version, progress.stage.words()), ""),
        State::Built(news) if waits => (format!("Version {} is ready. Helios restarts with it as soon as it has nothing to do.", news.version), ""),
        State::Built(news) => (format!("Version {} is ready.", news.version), "Restart now"),
        State::Replaced(version) if waits => (format!("Version {version} is installed already. Helios restarts with it as soon as it has nothing to do."), ""),
        State::Replaced(version) => (format!("Version {version} is installed already. Helios only has to restart."), "Restart now"),
        State::Failed(_, why) => (why.clone(), "Try again"),
    }
}

impl App {
    /// A new version is being fetched and built.
    pub(super) fn is_updating(&self) -> bool {
        self.update.updater.as_ref().is_some_and(|updater| matches!(updater.borrow().state(), State::Updating(..)))
    }

    pub(super) fn updates_itself(&self) -> bool {
        self.update.updater.is_some()
    }

    pub(super) fn connect_update(&self) {
        connect!(self, self.update.window,
            on_show_log => |app| app.show_update_log();
            on_dismiss => |app| { let _ = app.update.window.hide(); };
            on_resized => |app| app.place_update();
        );
        if self.update.updater.is_none() {
            return;
        }
        self.watch_for_updates();
        if self.settings.get(&KNOWS_HELIOS) && !self.settings.get(&UPDATE_ASKED) {
            let me = self.me.clone();
            Timer::single_shot(ASK_AFTER, move || {
                if let Some(app) = me.upgrade() {
                    app.offer_updates();
                }
            });
        }
    }

    /// Once. "Not now" is an answer too, and the switch stays in the settings.
    pub(super) fn offer_updates(&self) {
        if self.settings.get(&UPDATE_ASKED) || !self.is_free() || !self.windows.borrow().open.contains("main") {
            return;
        }
        self.keep(&UPDATE_ASKED, true);
        let detail = "Once a day Helios looks on its page on GitHub whether there is a new version. It gets the source, builds it on this Mac, and restarts \
                      when you are not using it. Nothing about you is sent. You can change this in the settings.";
        if self.ask(|desk| desk.confirm("Keep Helios up to date by itself?", detail, "Keep it up to date")) {
            self.set_auto_update(true);
        }
    }

    pub(super) fn set_auto_update(&self, on: bool) {
        self.keep(&UPDATE_ASKED, true);
        self.keep(&AUTO_UPDATE, on);
        self.watch_for_updates();
        self.refresh_update();
    }

    fn watch_for_updates(&self) {
        self.update.looks.stop();
        if !self.settings.get(&AUTO_UPDATE) {
            return; // then nothing goes online unless somebody presses the button
        }
        let look = |me: &Weak<App>| {
            if let Some(app) = me.upgrade().filter(|app| app.settings.get(&AUTO_UPDATE)) {
                app.look_for_updates();
            }
        };
        let (soon, daily) = (self.me.clone(), self.me.clone());
        Timer::single_shot(FIRST_LOOK, move || look(&soon));
        self.update.looks.start(TimerMode::Repeated, LOOK_EVERY, move || look(&daily));
    }

    #[cfg(test)]
    pub(super) fn update_state(&self) -> State {
        self.update.updater.as_ref().map(|updater| updater.borrow().state().clone()).unwrap_or_default()
    }

    pub(super) fn look_for_updates(&self) {
        let Some(updater) = &self.update.updater else { return };
        if !matches!(updater.borrow().state(), State::Built(_)) {
            updater.borrow_mut().look();
        }
        self.follow_updates();
    }

    /// The button in the settings: it does what stands on it.
    pub(super) fn press_update(&self) {
        let Some(updater) = &self.update.updater else { return };
        let state = updater.borrow().state().clone();
        match state {
            State::Ready(_) | State::Failed(Some(_), _) => {
                self.update.is_wanted.set(true);
                self.build_update();
            }
            State::Built(_) | State::Replaced(_) => {
                self.update.is_wanted.set(true);
                self.follow_updates();
            }
            _ => self.look_for_updates(),
        }
    }

    fn follow_updates(&self) {
        self.refresh_update();
        let me = self.me.clone();
        self.update.follows.start(TimerMode::Repeated, FOLLOW, move || {
            if let Some(app) = me.upgrade() {
                app.follow_update();
            }
        });
    }

    pub(super) fn follow_update(&self) {
        let Some(updater) = &self.update.updater else { return };
        if updater.borrow_mut().follow() {
            self.refresh_update();
        }
        let (state, is_busy) = (updater.borrow().state().clone(), updater.borrow().is_busy());
        let may = self.update.is_wanted.get() || self.settings.get(&AUTO_UPDATE);
        match state {
            _ if is_busy => {}
            // One that did not work is not tried again by itself. The next version is.
            State::Ready(news) if may && self.settings.get(&UPDATE_FAILED) != news.version => self.build_update(),
            State::Built(_) if may => {
                if self.is_free() {
                    self.install_update();
                }
            }
            // By itself only once for each version: if it does not come up as the new one, it would start again and again.
            State::Replaced(version) if self.update.is_wanted.get() || may && self.settings.get(&UPDATE_FAILED) != version => {
                if self.is_free() {
                    self.update.is_wanted.set(false);
                    self.keep(&UPDATE_FAILED, version);
                    self.update.follows.stop();
                    self.start_again();
                }
            }
            State::Failed(Some(News { version, .. }), _) => {
                self.update.is_wanted.set(false);
                self.keep(&UPDATE_FAILED, version);
                self.update.follows.stop();
            }
            _ => self.update.follows.stop(),
        }
    }

    /// In the background. Whoever uses Helios meanwhile notices nothing.
    fn build_update(&self) {
        if let Some(updater) = &self.update.updater {
            updater.borrow_mut().update();
            self.show_update();
            self.follow_updates();
        }
    }

    fn install_update(&self) {
        if let Some(updater) = &self.update.updater {
            updater.borrow_mut().install();
            self.show_update();
            self.follow_updates();
        }
    }

    /// Nothing is going on that a restart would cut off.
    fn is_free(&self) -> bool {
        let model = self.model.borrow();
        let talks = self.voice.as_ref().is_some_and(Voice::is_in_use);
        !self.is_asking_all()
            && !model.is_running()
            && !model.can_stop()
            && !talks
            && !self.bar_is_open.get()
            && !self.asks.get()
            && self.card_shown.get().is_none()
    }

    fn show_update(&self) {
        let window = &self.update.window;
        window.global::<Theme>().set_still(self.desk.reduces_motion());
        self.refresh_update();
        if window.window().is_visible() {
            return;
        }
        self.place_update();
        let typing_in = self.window_with_keyboard();
        let front = self.apps.front().map(|app| app.pid);
        let _ = window.show();
        self.when_ready(window, move |app, window| {
            app.desk.float(&window.window().window_handle());
            app.place_update();
            if let Some(name) = typing_in {
                app.bring_back(name, front);
            }
        });
    }

    fn place_update(&self) {
        if let Some(area) = self.area_with_mouse() {
            let size = frame(self.update.window.window());
            let place = LogicalPosition::new((area.x + (area.width - size.width) / 2.0) as f32, (area.y + (area.height - size.height) / 3.0) as f32);
            self.update.window.window().set_position(place);
        }
    }

    pub(super) fn refresh_update(&self) {
        let Some(updater) = &self.update.updater else { return };
        let state = updater.borrow().state().clone();
        if let Some(settings) = &self.windows.borrow().settings {
            let waits = self.update.is_wanted.get() || self.settings.get(&AUTO_UPDATE);
            let (detail, button) = words(&state, waits);
            settings.set_can_update(true);
            settings.set_version(format!("Helios {}", env!("CARGO_PKG_VERSION")).into());
            settings.set_update_detail(detail.into());
            settings.set_update_button(button.into());
            settings.set_auto_update(self.settings.get(&AUTO_UPDATE));
        }
        let window = &self.update.window;
        match state {
            State::Updating(news, progress) => {
                window.set_failed(false);
                window.set_headline(format!("Updating to Helios {}…", news.version).into());
                window.set_note(news.note.into());
                window.set_part(progress.part);
                window.set_detail(format!("{} Helios will reopen on version {}.", progress.stage.words(), news.version).into());
            }
            State::Built(news) => {
                window.set_part(0.94);
                window.set_detail(format!("Ready. Helios will reopen on version {} as soon as it has nothing to do.", news.version).into());
            }
            State::Failed(_, why) if window.window().is_visible() => {
                window.set_failed(true);
                window.set_headline("Helios could not update itself".into());
                window.set_detail(format!("{why} Helios is still version {}.", env!("CARGO_PKG_VERSION")).into());
            }
            _ => {}
        }
    }

    fn show_update_log(&self) {
        if let Some(updater) = &self.update.updater {
            self.desk.browse(&format!("file://{}", updater.borrow().log().display()).replace(' ', "%20"));
        }
    }
}
