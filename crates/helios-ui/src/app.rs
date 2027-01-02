//! Connects the parts of Helios: shortcuts, corners, windows, menu bar and stop. Everything here lives on the main thread.
use crate::{
    Access, Bar, Corner, Corners, Given, Guide, Model, Shelf, ShortcutKeys, keys,
    model::Lead,
    shelf::{self, Standing},
    words,
};
use helios_actions::Group;
use helios_agent::{Approvals, Phase, Runner};
use helios_core::{
    ErrorCode, Hold, Point, Problem, Rect, Settings, StopReason,
    emergency::StopPart,
    error::ErrorAction,
    log,
    session::Session,
    settings::{
        ASKS_ALWAYS, AnswerLength, CURSOR_MOVEMENT, CursorMovement, FILLS_LOGINS, FULL_ACCESS, FULL_AUTONOMY, HOT_CORNERS, KEEP_IN_MENU_BAR, KEEP_TALKS,
        KNOWS_HELIOS, LOGIN_KEYS, OPEN_AT_LOGIN, Opens, POINTER_GOES_ALONG, PUSH_TO_TALK, SHORTCUT_OPENS, USER_ANSWERS, USER_INSTRUCTIONS, USER_NAME,
        USER_NOTES,
    },
    tunables,
    watchdog::Watchdog,
};
use helios_models::{Fit, Progress, Search, search};
use helios_platform::{
    Allowed, App as OtherApp, AppId, Apps, Camera, Choice, Cursor, Desk, DeskNews, Overlay, Permission, Permissions, ScreenReader, SessionNews, Shortcut,
    Shortcuts, Surroundings,
    marks::{Measure, Slate},
    window::is_own,
};
use helios_screens::{
    Advanced, AppRow, BarWindow, CardWindow, Command, FileChip, KeyRow, MainWindow, ModelRow, SearchState, SettingsWindow, StatusWindow, Theme, Tray,
    UpdateWindow, WelcomeWindow,
};
use slint::{CloseRequestResponse, ComponentHandle, LogicalPosition, ModelRc, Timer, TimerMode, VecModel};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeSet,
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

const PROJECT: &str = "https://github.com/noahahoward/helios";
/// Between the status display and the lower edge of the screen, in points.
const STATUS_GAP: f64 = 14.0;
/// Between the bar and what Helios is doing, if both are there.
const ABOVE_BAR: f64 = 10.0;
/// How often Helios looks whether the bar has got the keyboard, and gets it again if not.
const KEYBOARD_TRIES: u32 = 12;
/// How often Helios looks where the Dock is.
/// So long after the start the model is loaded ahead.
const LOADS_AFTER: Duration = Duration::from_secs(3);
const DOCK_EVERY: Duration = Duration::from_millis(50);
const KEYBOARD_EVERY: Duration = Duration::from_millis(50);
const UNSAVED: &str = "Helios could not save this. It holds until you quit.";
const FRAME: Duration = Duration::from_millis(8);

/// What marks need: the windows that show them, how wide words are on them, and what tells of a question of the system.
pub type Drawing = (Box<dyn Slate>, Measure, Arc<dyn Surroundings>);

/// What the running system provides.
pub struct System {
    pub desk: Rc<dyn Desk>,
    pub permissions: Arc<dyn Permissions>,
    pub apps: Arc<dyn Apps>,
    pub overlay: Box<dyn Overlay>,
    pub session: Box<dyn SessionNews>,
    pub shortcuts: Box<dyn Shortcuts>,
    /// The app that shows files. It runs everywhere, so it is offered from the start.
    pub files: Option<(AppId, String)>,
    /// For asking a browser for its page before a task needs it.
    pub reader: Option<Arc<dyn ScreenReader>>,
    /// None where nobody can talk to Helios.
    pub voice: Option<VoiceParts>,
    /// The model that finds places in a picture, to get and to switch on. None where it is not offered.
    pub pointer: Option<Shelf>,
    /// None where there is no camera to offer.
    pub camera: Option<Arc<dyn Camera>>,
    /// None if this copy cannot renew itself.
    pub updater: Option<crate::update::Updater>,
    /// None if this copy cannot take itself off this computer.
    pub leaver: Option<Leaver>,
    /// The windows that show marks, and how wide words are on them. None where nothing can be drawn on the screen.
    pub marks: Option<Drawing>,
}

#[derive(Default)]
struct Windows {
    main: Option<MainWindow>,
    settings: Option<SettingsWindow>,
    welcome: Option<WelcomeWindow>,
    /// Those the user has not closed.
    open: BTreeSet<&'static str>,
}

pub struct App {
    me: Weak<App>,
    reader: Option<Arc<dyn ScreenReader>>,
    /// Looks now and then for browsers that were woken and are not used any more.
    resting: Timer,
    /// Brings the listening for the name back.
    listening_again: Timer,
    desk: Rc<dyn Desk>,
    apps: Arc<dyn Apps>,
    /// For the camera, whose question is not asked through them, and for asking everything at once.
    permissions: Arc<dyn Permissions>,
    all: ask_all::All,
    /// Whether a question of the system is on the screen. None where nobody can tell.
    around: Option<Arc<dyn Surroundings>>,
    settings: Settings,
    shelf: Option<Shelf>,
    pointer: Option<Shelf>,
    search: Option<Search>,
    talks: OnceCell<PathBuf>,
    actions: actions::Actions,
    past: history::Past,
    sources: OnceCell<outside::Sources>,
    model: RefCell<Model>,
    approvals: Approvals,
    bar: RefCell<Bar>,
    access: RefCell<Access>,
    corners: RefCell<Corners>,
    guide: RefCell<Guide<Box<dyn Overlay>>>,
    session: RefCell<Box<dyn SessionNews>>,
    watchdog: Watchdog,
    bar_window: BarWindow,
    /// Where the Dock is right now, as long as anybody has to know.
    dock: Cell<Option<Rect>>,
    following: Timer,
    /// The part of the display where the bar was opened.
    bar_area: Cell<Option<Rect>>,
    status: StatusWindow,
    card_window: CardWindow,
    /// The number of the card on the screen.
    card_shown: Cell<Option<u64>>,
    /// The app the card took the keyboard from.
    card_front: RefCell<Option<OtherApp>>,
    /// None where nobody can talk to Helios.
    voice: Option<Voice>,
    lines: lines::Lines,
    guests: guests::Guests,
    camera: Option<Cameras>,
    beside: OnceCell<Beside>,
    update: Update,
    leaver: Option<Leaver>,
    pointers: Option<Pointers>,
    tray: RefCell<Option<Tray>>,
    windows: RefCell<Windows>,
    bar_is_open: Cell<bool>,
    /// The screen is being read for an order that is not finished yet.
    reads_ahead: RefCell<Arc<std::sync::atomic::AtomicBool>>,
    /// Something was sent from the bar, which stays for the answer.
    bar_stays: Cell<bool>,
    /// The bar has stepped aside for work in an app. How much the user had pressed by then.
    bar_returns: Cell<Option<u32>>,
    /// The open bar holds the model that is here.
    holds_model: Cell<bool>,
    /// A question or a file dialog is on the screen. The bar loses the keyboard and must stay.
    asks: Cell<bool>,
    /// The app the user opened the bar from. It gets the keyboard back.
    front: RefCell<Option<OtherApp>>,
    /// The last app in front that was not Helios, and when Helios took its place.
    last: RefCell<Option<OtherApp>>,
    in_front_since: Cell<Option<Instant>>,
    recording: Cell<Option<Shortcut>>,
    key_hint: RefCell<Option<(Shortcut, String)>>,
    settings_problem: RefCell<String>,
    /// What was written as the shortcut of the password manager is none.
    login_keys_are_wrong: Cell<bool>,
    shown: RefCell<Option<Phase>>,
    hiding: Timer,
    /// Runs from the press of the key that opens Helios until it counts as held.
    holding: Timer,
    asking: Timer,
    allowing: Timer,
    gliding: Timer,
    began: Instant,
}

thread_local!(static APP: RefCell<Weak<App>> = RefCell::default());

/// Runs on the main thread, soon. From any thread.
fn later(run: impl FnOnce(&App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = APP.with(|app| app.borrow().upgrade()) {
            run(&app);
        }
    });
}

fn list<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(items))
}

/// Connects the callbacks of a window to the methods of the app.
macro_rules! connect {
    ($app:expr, $window:expr, $($on:ident => |$self:ident $(, $argument:ident)*| $run:expr;)+) => {$(
        let me = $app.me.clone();
        $window.$on(move |$($argument),*| if let Some($self) = me.upgrade() { $run; });
    )+};
}

mod actions;
mod aside;
mod ask_all;
mod camera;
mod card;
mod guests;
mod history;
mod know;
mod leave;
mod lines;
mod marks;
mod mouth;
mod outside;
mod pull;
mod update;
mod voice;

pub use guests::OtherAgents;
pub use know::Knows;
pub use leave::Leaver;
pub use mouth::tone;

use aside::Beside;
use camera::Cameras;
use marks::Pointers;
use update::Update;
use voice::Voice;
pub use voice::VoiceParts;

fn needs_no_window(starts_quietly: bool, is_in_menu_bar: bool) -> bool {
    starts_quietly && is_in_menu_bar
}

impl App {
    /// `runner` works on the tasks. It is made here, because it has to hear every stop and to ask for the user's yes.
    pub fn new(
        system: System,
        settings: Settings,
        shelf: Option<Shelf>,
        search: Option<Search>,
        runner: impl FnOnce(Given) -> Option<Arc<dyn Runner>>,
    ) -> Result<Rc<Self>, slint::PlatformError> {
        let mut model = Model::new(None);
        model.set_runner(runner(model.given()));
        if let Some(shelf) = &shelf {
            // A download tells of itself several times a second. One look at a time is enough.
            let waits = Arc::new(AtomicBool::new(false));
            shelf.on_news(move || {
                if !waits.swap(true, SeqCst) {
                    let waits = waits.clone();
                    later(move |app| {
                        waits.store(false, SeqCst);
                        app.refresh_models();
                    });
                }
            });
        }
        if let Some(pointer) = &system.pointer {
            pointer.on_news(|| later(App::refresh_models));
        }
        if let Some(search) = &search {
            search.on_news(|| later(App::refresh_search));
        }
        model.on_news(|| later(App::pump));
        let (mailbox, emergency) = (model.mailbox(), model.emergency.clone());
        let (keys_mailbox, keys_emergency) = (mailbox.clone(), emergency.clone());
        model.keys = Some(ShortcutKeys::new(system.shortcuts, settings.clone(), move |which, down| {
            if down { keys_mailbox.pressed(which, &keys_emergency) } else { keys_mailbox.released(which) }
        }));
        model.on_summon = Some(Box::new(|down| later(move |app| app.summon_key(down))));
        let guide = Guide::new(system.overlay, system.desk.displays());
        let freezer = guide.freezer();
        emergency.register(StopPart::Cursor, move || freezer.freeze());
        let voice = system.voice.map(|parts| Voice::new(parts, model.arbiter.clone(), &emergency)).transpose()?;
        if let Some(voice) = &voice
            && settings.get(&helios_core::settings::BUILT_IN_MICROPHONE)
        {
            voice.sound.use_built_in(true);
        }
        let camera = system.camera.map(|camera| Cameras::new(camera, &emergency));
        let watchdog = Watchdog::new(
            tunables::WATCHDOG_LIMIT,
            |answer| _ = slint::invoke_from_event_loop(answer),
            move || {
                emergency.trigger(StopReason::UiHang);
                mailbox.stopped();
            },
        );
        let (bar_window, status, card_window) = (BarWindow::new()?, StatusWindow::new()?, CardWindow::new()?);
        // Whoever is about to make macOS ask something, also a task: the marks go first.
        let unmarked = model.given().marks;
        system.permissions.on_asking(Box::new(move || unmarked.clear()));
        let update = Update::new(system.updater)?;
        let around = system.marks.as_ref().map(|(_, _, around)| around.clone());
        let pointers = system.marks.map(|(slate, measure, around)| Pointers::new(slate, measure, around));
        let app = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            desk: system.desk,
            reader: system.reader,
            resting: Timer::default(),
            listening_again: Timer::default(),
            apps: system.apps,
            permissions: system.permissions.clone(),
            all: ask_all::All::default(),
            around,
            settings,
            shelf,
            pointer: system.pointer,
            search,
            sources: OnceCell::new(),
            talks: OnceCell::new(),
            actions: actions::Actions::default(),
            past: history::Past::default(),
            approvals: model.approvals.clone(),
            model: RefCell::new(model),
            bar: RefCell::default(),
            access: RefCell::new(Access::new(system.permissions, system.files)),
            corners: RefCell::default(),
            guide: RefCell::new(guide),
            session: RefCell::new(system.session),
            watchdog,
            bar_window,
            bar_area: Cell::default(),
            dock: Cell::default(),
            following: Timer::default(),
            status,
            card_window,
            card_shown: Cell::new(None),
            card_front: RefCell::default(),
            voice,
            lines: lines::Lines::default(),
            guests: guests::Guests::default(),
            camera,
            beside: OnceCell::new(),
            update,
            leaver: system.leaver,
            tray: RefCell::default(),
            windows: RefCell::default(),
            bar_is_open: Cell::new(false),
            reads_ahead: RefCell::default(),
            bar_stays: Cell::new(false),
            bar_returns: Cell::new(None),
            holds_model: Cell::new(false),
            asks: Cell::new(false),
            front: RefCell::default(),
            last: RefCell::default(),
            in_front_since: Cell::new(None),
            recording: Cell::new(None),
            key_hint: RefCell::default(),
            settings_problem: RefCell::default(),
            login_keys_are_wrong: Cell::default(),
            shown: RefCell::default(),
            hiding: Timer::default(),
            holding: Timer::default(),
            asking: Timer::default(),
            allowing: Timer::default(),
            gliding: Timer::default(),
            began: Instant::now(),
            pointers,
        });
        APP.with(|current| *current.borrow_mut() = app.me.clone());
        app.connect();
        app.ears_changed();
        Ok(app)
    }

    fn connect(&self) {
        connect!(self, self.bar_window,
            on_submit => |app, next| app.submit(next);
            on_typed => |app, words| app.hear_typed(&words);
            on_cancel => |app| app.leave_bar();
            on_earlier => |app| app.browse_history(Bar::earlier);
            on_later => |app| app.browse_history(Bar::later);
            on_choose_file => |app| app.choose_files();
            on_talk => |app| app.toggle_voice();
            on_resized => |app| app.place_bar();
            on_remove_file => |app, index| { app.bar.borrow_mut().remove(index as usize); app.show_files() };
        );
        connect!(self, self.status,
            on_pause => |app| { app.command(Command::Pause); app.give_back() };
            on_resume => |app| { app.command(Command::Resume); app.give_back() };
            on_stop => |app| { app.command(Command::Stop); app.give_back() };
            on_copy => |app, text| { app.desk.copy(&text); app.give_back() };
            on_act => |app| app.act();
            on_dismiss => |app| app.dismiss();
            on_resized => |app| app.place_status();
        );
        self.connect_card();
        self.connect_camera();
    }

    /// Call it once, when the windows can be made.
    /// `quietly`: only the sun in the menu bar, as after an update. A start at login is as quiet.
    pub fn start(&self, quietly: bool) {
        let me = self.me.clone();
        self.desk.listen(Rc::new(move |news| me.upgrade().is_some_and(|app| app.news(news))));
        let session = Mutex::new(Session::new(self.model.borrow().arbiter.clone()));
        self.session.borrow_mut().listen(Arc::new(move |cause, active| session.lock().unwrap_or_else(|broken| broken.into_inner()).changed(cause, active)));
        let problem = {
            let mut model = self.model.borrow_mut();
            let keys = model.keys.as_mut().expect("made in new");
            keys.start();
            keys.worst().cloned()
        };
        self.watch_corners();
        let me = self.me.clone();
        self.resting.start(TimerMode::Repeated, tunables::PAGES_CHECK, move || {
            if let Some(app) = me.upgrade() {
                app.let_browsers_rest();
            }
        });
        let me = self.me.clone();
        self.listening_again.start(TimerMode::Repeated, tunables::LISTENS_AGAIN, move || {
            if let Some(app) = me.upgrade() {
                app.listen_again();
            }
        });
        // When the app stands there. The first wish then meets a model that is ready, if the computer has the memory for it.
        let me = self.me.clone();
        Timer::single_shot(LOADS_AFTER, move || {
            if let Some(shelf) = me.upgrade().and_then(|app| app.shelf.clone()) {
                std::thread::spawn(move || shelf.load_if_plenty());
            }
        });
        self.connect_orb();
        self.connect_update();
        self.guide.borrow_mut().movement = self.settings.get(&CURSOR_MOVEMENT);
        self.show_tray();
        if !self.settings.get(&KNOWS_HELIOS) {
            self.show_welcome()
        } else if quietly {
            self.come_up(true)
        } else {
            let me = self.me.clone();
            self.desk.when_launched(Box::new(move |at_login| {
                if let Some(app) = me.upgrade() {
                    app.come_up(at_login);
                }
            }));
        }
        if let Some(problem) = problem {
            self.model.borrow_mut().tell(problem);
        }
        self.refresh();
    }

    /// The window, unless nobody has asked for one.
    fn come_up(&self, quietly: bool) {
        if needs_no_window(quietly, self.settings.get(&KEEP_IN_MENU_BAR)) { self.desk.show_in_dock(false) } else { self.show_main(None) }
    }

    // News

    fn pump(&self) {
        // A dialog of the system may be open in the middle of something. Whoever opened it looks again afterwards.
        let (any, ends_voice) = self.model.try_borrow_mut().map_or((false, false), |mut model| (model.pump(), model.take_voice_end()));
        if ends_voice {
            self.end_voice_by_hand();
        }
        if any {
            self.lead();
            self.refresh();
        }
    }

    /// Where the task that works sends the cursor.
    fn lead(&self) {
        let leads = self.model.try_borrow_mut().map_or(vec![], |mut model| model.take_leads());
        for lead in leads {
            // In a pause the pointer is the user's. A task that has not noticed yet must not bring the colour back.
            if self.model.try_borrow().is_ok_and(|model| model.arbiter.current().is_some_and(|hold| hold != Hold::Voice)) {
                continue;
            }
            match lead {
                Lead::To(to, around, tell) => self.guide(|guide, mouse, now| {
                    if guide.position().is_none() {
                        guide.show(Cursor::Moving, mouse, now);
                    }
                    let _ = tell.try_send(guide.travel(to, Some(around), mouse, now));
                }),
                Lead::Show(what) => self.guide(|guide, mouse, now| {
                    if !guide.freezer().is_frozen() {
                        guide.show(what, mouse, now);
                    }
                }),
            }
        }
    }

    /// True if the news is dealt with, or if Helios may quit.
    fn news(&self, news: DeskNews) -> bool {
        match news {
            DeskNews::Mouse { at, dragging } => {
                let displays = &self.guide.borrow().displays;
                let corner = self.corners.borrow_mut().moved(at, self.now(), dragging, displays);
                if let Some(corner) = corner.filter(|corner| self.may_use_corner(*corner)) {
                    later_here(self, if corner == Corner::BottomLeft { App::open_bar } else { App::thrown_for_voice });
                }
                false
            }
            DeskNews::Key(pressed) => self.record(pressed),
            DeskNews::KeyboardMoved => {
                self.card_keyboard_moved();
                // The system's question for the camera takes the keyboard, and the bar waits for the answer.
                if self.bar_is_open.get() && !self.asks.get() && !self.camera_asks() {
                    later_here(self, |app| {
                        if app.bar_is_open.get() && !app.asks.get() && !app.camera_asks() && !app.desk.has_keyboard(&app.bar_window.window().window_handle()) {
                            app.close_bar_only();
                        }
                    });
                }
                if self.recording.get().is_some() && !self.settings_have_keyboard() {
                    self.stop_recording();
                    self.refresh_settings();
                }
                false
            }
            DeskNews::AppChanged => {
                match self.apps.front() {
                    Some(app) if app.pid != std::process::id() => {
                        *self.last.borrow_mut() = Some(app);
                        self.in_front_since.set(None);
                    }
                    Some(_) => self.in_front_since.set(Some(Instant::now())),
                    None => {}
                }
                false
            }
            DeskNews::CameToFront => {
                let changed = self.access.borrow_mut().refresh();
                if changed {
                    self.refresh_permissions();
                } else {
                    self.refresh_asking(); // what has no row of its own may have changed
                }
                false
            }
            DeskNews::Reopened => {
                let nothing_open = self.windows.borrow().open.is_empty();
                if nothing_open {
                    self.show_main(None);
                }
                nothing_open
            }
            DeskNews::DisplaysChanged => {
                self.guide.borrow_mut().displays_changed(self.desk.displays());
                self.move_marks_to(self.desk.displays());
                self.place_status();
                if let Some(voice) = &self.voice {
                    self.place_orb(voice);
                }
                false
            }
            DeskNews::Quit => {
                let may = self.may_quit();
                log::event("system_quit", &[("allowed", log::Value::Flag(may))]);
                may
            }
        }
    }

    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    // Commands

    pub fn command(&self, command: Command) {
        match command {
            Command::Ask => self.open_bar(),
            Command::Talk => self.toggle_voice(),
            Command::Open => self.show_main(None),
            Command::Settings => self.show_settings(),
            Command::About => self.desk.show_about(),
            Command::Licences => self.desk.show_licences(),
            Command::Updates if self.updates_itself() => {
                self.show_settings();
                if let Some(settings) = &self.windows.borrow().settings {
                    settings.invoke_show_updates();
                }
                self.look_for_updates();
            }
            Command::Updates => self.desk.browse(&format!("{PROJECT}/releases")),
            Command::Project => self.desk.browse(PROJECT),
            Command::Pause => self.model.borrow_mut().pause(),
            Command::Resume => self.model.borrow_mut().resume(),
            Command::Stop => self.model.borrow_mut().stop(),
            Command::Quit => {
                if self.may_quit() {
                    let _ = slint::quit_event_loop();
                }
            }
        }
        self.refresh();
    }

    /// The button of a problem in the status display.
    fn act(&self) {
        if matches!(self.model.borrow().activity().phase, Phase::Reminder(_)) {
            self.model.borrow_mut().clear();
            self.refresh();
            self.give_back();
            return;
        }
        let action = words::button(&self.model.borrow().activity().phase, self.misses_search()).map(|(_, action)| action);
        match action {
            Some(ErrorAction::Quit) => self.command(Command::Quit),
            Some(ErrorAction::OpenModels) => self.show_main(Some(1)),
            Some(ErrorAction::OpenOwnSettings) => self.show_advanced(),
            Some(ErrorAction::InstallSearch) => {
                self.show_settings(); // how far it is, how large, and a button to cancel
                if let Some(window) = &self.windows.borrow().settings {
                    window.invoke_show_search();
                }
                if let Some(search) = &self.search {
                    search.install();
                }
            }
            Some(ErrorAction::SetUpVoice) => self.show_voice_settings(),
            Some(ErrorAction::UseBuiltInMicrophone) => {
                self.use_built_in_microphone(true);
                self.model.borrow_mut().clear();
                self.refresh();
            }
            Some(ErrorAction::ChooseDevice) if self.misses_camera() => self.show_settings(),
            Some(_) => self.show_main(Some(2)),
            None => {}
        }
    }

    fn may_quit(&self) -> bool {
        if self.asks.get() {
            return false; // the question is on the screen already
        }
        // Held first, then the bar goes: the task must not run for a moment in between.
        let asks = self.model.borrow_mut().asks_before_quitting();
        if self.bar_is_open.get() {
            self.put_bar_away();
        }
        if !asks {
            self.model.borrow_mut().bar_closed(false);
            self.end_history();
            self.let_go_of_everything();
            return true;
        }
        let quits = self.ask(|desk| desk.confirm("Helios is still working. Quit anyway?", "The task is stopped where it is.", "Quit"));
        if !quits {
            self.model.borrow_mut().bar_closed(false);
            self.refresh();
            return false;
        }
        let emergency = self.model.borrow().emergency.clone();
        emergency.trigger(StopReason::Quit);
        emergency.confirmed(tunables::QUIT_LIMIT);
        self.end_history();
        self.let_go_of_everything();
        true
    }

    /// Before the program ends. The microphone and the camera first.
    fn let_go_of_everything(&self) {
        self.end_voice();
        self.camera_off();
        self.drop_marks();
        if let Some(reader) = &self.reader {
            reader.rest(Duration::ZERO);
        }
        for shelf in self.shelf.iter().chain(&self.pointer) {
            shelf.end();
        }
        if let Some(dictation) = self.voice.as_ref().and_then(|voice| voice.dictation.as_ref()) {
            dictation.end();
        }
        if let Some(mouth) = self.voice.as_ref().and_then(|voice| voice.mouth.as_ref()) {
            mouth.end();
        }
        if let Some(know) = self.voice.as_ref().and_then(|voice| voice.know.as_ref()) {
            know.end();
        }
        if let Some(search) = &self.search {
            search.end();
        }
    }

    /// Something of the system that waits for the user. The main thread is busy with it, which is not the same as hanging. The
    /// task waits as well, so that Escape belongs to the question.
    fn ask<T>(&self, question: impl FnOnce(&dyn Desk) -> T) -> T {
        self.end_voice(); // Escape belongs to the question
        let holds = !self.model.borrow().is_talking();
        if holds {
            self.model.borrow_mut().bar_opened();
            self.refresh();
        }
        self.asks.set(true);
        self.hold_marks();
        if self.card_shown.get().is_some() {
            self.desk.sink(&self.card_window.window().window_handle()); // it would stand in front of the dialog
            self.cover_card();
        }
        self.watchdog.stop();
        let answer = question(&*self.desk);
        self.asks.set(false);
        if holds {
            self.model.borrow_mut().bar_closed(false);
        }
        *self.shown.borrow_mut() = None; // so that the watchdog starts again if there is something to watch
        self.pump();
        self.refresh();
        self.raise_card();
        answer
    }

    // The bar

    /// A short press does what the shortcut always did, once the key is up. Held, it talks until it is let go.
    pub fn summon_key(&self, down: bool) {
        if !down {
            if self.holding.running() {
                self.holding.stop();
                self.summon();
            } else {
                self.release_to_send();
            }
        } else if self.voice.is_some() && self.settings.get(&PUSH_TO_TALK) {
            let me = self.me.clone();
            self.holding.start(TimerMode::SingleShot, tunables::HOLD_TO_TALK, move || {
                if let Some(app) = me.upgrade() {
                    app.hold_to_talk();
                }
            });
        } else {
            self.summon();
        }
    }

    /// Helios as an app, if its main window is what the user has in front of them.
    fn itself(&self) -> Option<helios_platform::App> {
        let is_open = self.windows.borrow().main.as_ref().is_some_and(|main| main.window().is_visible());
        self.apps.front().filter(|app| app.pid == std::process::id() && is_open && !self.is_here_by_a_click())
    }

    /// The user has begun to speak or to type: the window they are at is read while they do. It ends with `reads_ahead`, or when a task begins.
    fn read_ahead(&self, from: Option<helios_platform::App>) {
        let Some(reader) = self.model.borrow().reader() else { return };
        if self.reads_ahead.borrow().load(SeqCst) {
            return;
        }
        // One of its own for each, so that the end of an earlier one does not end this one.
        let is_wanted = Arc::new(std::sync::atomic::AtomicBool::new(true));
        *self.reads_ahead.borrow_mut() = is_wanted.clone();
        std::thread::spawn(move || {
            reader.read_ahead(from.as_ref(), &|| is_wanted.load(SeqCst));
            is_wanted.store(false, SeqCst);
        });
    }

    /// What stands in the bar so far is planned for while the user still types.
    fn hear_typed(&self, words: &str) {
        if let Some(runner) = self.model.borrow().reader() {
            runner.hears(words);
        }
    }

    /// The shortcut. The user decides what it starts.
    pub fn summon(&self) {
        if self.settings.get(&SHORTCUT_OPENS) == Opens::Voice && self.voice.is_some() { self.toggle_voice() } else { self.toggle_bar() }
    }

    pub fn toggle_bar(&self) {
        if self.bar_is_open.get() { self.leave_bar() } else { self.open_bar() }
    }

    pub fn open_bar(&self) {
        if self.bar_is_open.get() || self.asks.get() {
            return;
        }
        self.end_voice(); // whoever types does not talk
        // Before the bar takes the keyboard. Afterwards the system would name Helios.
        // A click on the orb has made Helios the app in front. What counts is the one from before.
        let front = self
            .apps
            .front()
            .filter(|app| app.pid != std::process::id() && !is_own(app.pid))
            .or_else(|| self.last.borrow().clone().filter(|_| self.is_here_by_a_click()));
        if let Some(app) = &front {
            self.access.borrow_mut().remember(app.id.clone(), app.name.clone());
        }
        *self.front.borrow_mut() = front.clone();
        if let Some(app) = &front {
            self.wake_browser(app);
        }
        self.bar_is_open.set(true);
        self.bar_returns.set(None);
        self.cover_card();
        if let Some(shelf) = self.shelf.as_ref().filter(|_| !self.asks_outside()) {
            shelf.keeper().open(); // it loads while the user is still typing
            self.holds_model.set(true);
        }
        self.model.borrow_mut().bar_opened();
        // Whoever is in Helios' own window means that one. Nothing is given back to it, so `front` stays empty.
        let at = front.or_else(|| self.itself());
        self.read_ahead(at.clone());
        self.bar.borrow_mut().open(at, self.model.borrow().requests(), None);
        self.bar_window.set_words(self.bar.borrow().text.as_str().into());
        self.show_files();
        self.refresh();
        self.bar_area.set(self.area_with_mouse());
        self.follow_dock();
        self.place_bar();
        self.bar_window.global::<Theme>().set_still(self.desk.reduces_motion());
        let _ = self.bar_window.show();
        self.when_ready(&self.bar_window, |app, bar| {
            if app.bar_is_open.get() {
                app.desk.float(&bar.window().window_handle());
                app.place_bar(); // now its height is known
                app.desk.come_forward(&bar.window().window_handle());
                bar.invoke_take_focus();
                app.keep_keyboard(KEYBOARD_TRIES);
            }
        });
    }

    /// The first look at the page of a browser takes about two seconds, so it is asked while the user still types. Beside the
    /// windows, because a browser that is busy answers late.
    fn wake_browser(&self, app: &OtherApp) {
        if let Some(reader) = self.reader.clone()
            && Group::of(&app.id.0) == Some(Group::Browser)
        {
            let app = app.clone();
            std::thread::spawn(move || reader.wake(&app));
        }
    }

    /// Not during a task, which may wait a long time for the user and then read on.
    fn let_browsers_rest(&self) {
        if let Some(reader) = &self.reader
            && !self.model.borrow().is_running()
            && self.model.borrow().guest().is_none()
        {
            reader.rest(tunables::PAGES_UNUSED);
        }
    }

    /// Whoever opens the bar wants to type at once. macOS does not always let an app come to the front at the first try.
    fn keep_keyboard(&self, tries: u32) {
        let me = self.me.clone();
        Timer::single_shot(KEYBOARD_EVERY, move || {
            let Some(app) = me.upgrade().filter(|app| app.bar_is_open.get() && !app.asks.get()) else { return };
            let bar = app.bar_window.window().window_handle();
            app.bar_window.invoke_take_focus();
            if app.desk.has_keyboard(&bar) {
                return;
            }
            app.desk.come_forward(&bar);
            if tries > 1 {
                app.keep_keyboard(tries - 1);
            }
        });
    }

    /// At the bottom of the display, where it stays when it grows. What Helios is doing stands above it.
    fn place_bar(&self) {
        if let Some(area) = self.bar_area.get() {
            let size = frame(self.bar_window.window());
            let place = LogicalPosition::new((area.x + (area.width - size.width) / 2.0) as f32, (self.floor(area) - STATUS_GAP - size.height) as f32);
            self.bar_window.window().set_position(place);
        }
        self.place_status();
    }

    /// Closes the bar and gives the keyboard back.
    fn close_bar(&self, sent: bool) {
        if self.bar_is_open.get() {
            if let Some(app) = &*self.front.borrow() {
                *self.card_front.borrow_mut() = Some(app.clone()); // for a card that has waited for this
            }
            self.hide_bar(sent);
            if self.card_shown.get().is_some() {
                self.raise_card();
                return;
            }
            self.card_front.take();
            if let Some(app) = &*self.front.borrow() {
                self.back_to(app);
            }
        }
    }

    /// The user is somewhere else already.
    fn close_bar_only(&self) {
        self.hide_bar(false);
    }

    fn hide_bar(&self, sent: bool) {
        self.put_bar_away();
        self.model.borrow_mut().bar_closed(sent);
        self.refresh();
    }

    fn put_bar_away(&self) {
        self.camera_off(); // it is on only for the talk in the open bar
        self.bar_stays.set(false);
        self.bar.borrow_mut().text = self.bar_window.get_words().into();
        self.bar_is_open.set(false);
        self.reads_ahead.borrow().store(false, SeqCst);
        if let Some(shelf) = self.shelf.as_ref().filter(|_| self.holds_model.take()) {
            shelf.keeper().close(tunables::MODEL_UNUSED);
        }
        let _ = self.bar_window.hide();
        self.place_status(); // there is room again
    }

    /// After a click on the status display, which made Helios the app in front. Whoever was in Helios before stays there.
    fn is_here_by_a_click(&self) -> bool {
        self.in_front_since.get().is_some_and(|since| since.elapsed() < Duration::from_secs(2))
    }

    fn give_back(&self) {
        if let Some(app) = self.last.borrow().as_ref().filter(|_| self.is_here_by_a_click()) {
            self.back_to(app);
        }
    }

    /// Whether an app is in front that is neither Helios nor this one: Helios has just opened it, or the user went there.
    fn is_elsewhere(&self, than: Option<u32>) -> bool {
        self.apps.front().is_some_and(|front| front.pid != std::process::id() && Some(front.pid) != than)
    }

    /// Gives the keyboard back to the app that had it, but never pushes it over the one that is wanted now.
    fn back_to(&self, app: &OtherApp) {
        if !self.is_elsewhere(Some(app.pid)) {
            self.desk.step_back(app);
        }
    }

    /// `next` is true if the request should wait for its turn instead of joining the running task.
    pub fn submit(&self, next: bool) {
        // With the camera on, the words wait until there is a picture to go with them.
        let Ok(camera) = self.camera_picture() else { return };
        let task = {
            let mut bar = self.bar.borrow_mut();
            bar.text = self.bar_window.get_words().into();
            bar.submit()
        };
        let Some(mut task) = task else { return };
        task.camera = camera;
        self.bar_window.set_words("".into());
        // "Say that again" is no task, and needs nobody to work on it.
        if task.attachments.is_empty() && task.camera.is_none() && helios_voice::command(&task.request) == Some(helios_voice::Command::Repeat) {
            self.model.borrow_mut().say_again(false);
        } else {
            let mut model = self.model.borrow_mut();
            // Asked now and not when the bar opened: the task may have ended meanwhile.
            if !next && model.takes_additions() { model.add(task) } else { model.send(task) }
        }
        self.bar_sent();
    }

    /// The bar stays for the answer and for what comes next. What was sent goes on meanwhile.
    fn bar_sent(&self) {
        self.bar.borrow_mut().open(self.front.borrow().clone(), self.model.borrow().requests(), None);
        self.show_files();
        self.bar_stays.set(true);
        self.model.borrow_mut().bar_closed(true);
        self.refresh();
        self.place_bar();
    }

    /// Work in an app needs the keyboard and all of the window. If the user is just writing, the work waits instead.
    fn step_aside(&self) {
        if !self.bar_window.get_words().trim().is_empty() {
            self.model.borrow_mut().bar_opened();
            return later_here(self, App::refresh);
        }
        self.bar_returns.set(Some(self.desk.user_presses()));
        self.put_bar_away();
        if let Some(app) = &*self.front.borrow() {
            *self.card_front.borrow_mut() = Some(app.clone());
            self.back_to(app);
        }
    }

    /// The user is done with the bar and with the answer above it.
    fn leave_bar(&self) {
        self.close_bar(false);
        let is_read = self.model.borrow().activity().phase.is_over();
        if is_read {
            self.model.borrow_mut().clear();
            self.refresh();
        }
    }

    fn browse_history(&self, go: fn(&mut Bar)) {
        let mut bar = self.bar.borrow_mut();
        bar.text = self.bar_window.get_words().into();
        go(&mut bar);
        self.bar_window.set_words(bar.text.as_str().into());
    }

    fn choose_files(&self) {
        // The dialog is a usual window and would stand behind the bar.
        self.desk.sink(&self.bar_window.window().window_handle());
        let files = self.ask(|desk| desk.choose(Choice::Files));
        self.bar.borrow_mut().attach(files);
        self.show_files();
        if self.bar_is_open.get() {
            self.desk.float(&self.bar_window.window().window_handle());
            self.desk.come_forward(&self.bar_window.window().window_handle());
            self.bar_window.invoke_take_focus();
        }
    }

    fn show_files(&self) {
        let name = |path: &std::path::Path| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().as_ref().into();
        self.bar_window.set_files(list(self.bar.borrow().files().iter().map(|file| FileChip { name: name(&file.path) })));
    }

    fn area_with_mouse(&self) -> Option<Rect> {
        let displays = self.desk.displays();
        let mouse = self.desk.mouse();
        let display = displays.containing(mouse).or(displays.0.first())?;
        self.desk.work_area(display.id).or(Some(display.bounds))
    }

    /// Windows of the system exist only a moment after they were shown.
    fn when_ready<T: ComponentHandle + 'static>(&self, window: &T, run: impl FnOnce(&App, &T) + 'static) {
        fn wait<T: ComponentHandle + 'static>(me: Weak<App>, window: slint::Weak<T>, tries: u32, run: impl FnOnce(&App, &T) + 'static) {
            let (Some(app), Some(there)) = (me.upgrade(), window.upgrade()) else { return };
            if app.desk.is_ready(&there.window().window_handle()) {
                run(&app, &there);
            } else if tries > 0 {
                Timer::single_shot(Duration::from_millis(2), move || wait(me, window, tries - 1, run));
            }
        }
        wait(self.me.clone(), window.as_weak(), 1000, run);
    }

    // What Helios is doing

    /// Brings everything on the screen in line with the model.
    fn refresh(&self) {
        self.record_history();
        self.refresh_voice(); // first, because voice has to know of a card before anybody sees it
        self.check_camera();
        let model = self.model.borrow();
        let (activity, running) = (model.activity(), model.activity().phase.is_running());
        let phase = &activity.phase;
        self.bar_window.set_adds(model.takes_additions());
        if let Some(tray) = &*self.tray.borrow() {
            tray.set_running(running);
            tray.set_paused(*phase == Phase::Paused);
            tray.set_doing(phase.text().into());
        }
        if let Some(main) = &self.windows.borrow().main {
            main.set_has_model(self.has_model());
        }
        self.status.set_now(words::line(phase));
        self.status.set_has_earlier(activity.earlier.is_some());
        if let Some(earlier) = &activity.earlier {
            self.status.set_earlier(words::line(earlier));
        }
        self.status.set_aside(activity.aside.as_ref().map(Problem::message).unwrap_or_default().into());
        self.status.set_running(running);
        self.status.set_paused(*phase == Phase::Paused);
        self.status.set_stopping(*phase == Phase::Stopping);
        self.status.set_long(words::needs_room(phase));
        self.status.global::<Advanced>().set_answering(self.answering_outside(phase).into());
        let button = if matches!(phase, Phase::Reminder(_)) {
            "OK".into()
        } else {
            words::button(phase, self.misses_search()).map(|(title, _)| title).unwrap_or_default()
        };
        self.status.set_button(button.into());
        self.status.set_recent(list(activity.recent.iter().map(|line| line.as_str().into())));
        let phase = phase.clone();
        drop(model);
        let before = self.shown.borrow_mut().replace(phase.clone());
        if before.as_ref() != Some(&phase) {
            self.phase_changed(before.as_ref(), &phase);
        }
        self.refresh_card();
        self.update_marks();
        self.say_replies();
        self.refresh_lines();
    }

    fn phase_changed(&self, before: Option<&Phase>, phase: &Phase) {
        if let (Some(search), false, true) = (&self.search, before.is_some_and(Phase::is_running), phase.is_running()) {
            search.forget_miss(); // a new question
        }
        match (before.is_some_and(Phase::is_running), phase.is_running()) {
            (false, true) => self.watchdog.start(),
            (_, false) => self.watchdog.stop(),
            _ => {}
        }
        if matches!(phase, Phase::Reading(_) | Phase::WaitingForUser) && self.bar_is_open.get() && self.bar_stays.get() {
            self.step_aside();
        } else if !phase.is_running() && phase.is_over() && self.bar_returns.take() == Some(self.desk.user_presses()) {
            later_here(self, App::open_bar); // nobody has done anything else meanwhile
        }
        // Something starts or goes on, so the cursor may move again. Not earlier: a stopped task may still be ending.
        if phase.is_running() && self.model.borrow().arbiter.current() != Some(Hold::Stopped) {
            self.guide.borrow().freezer().thaw();
        }
        // It is there only while Helios works in an app, and then it shows how that goes.
        if self.guide.borrow().position().is_some()
            && let Some(cursor) = words::cursor(phase)
        {
            self.guide(|guide, mouse, now| guide.show(cursor, mouse, now));
        }
        self.hiding.stop();
        if *phase == Phase::Idle {
            self.status.set_open(false);
            let _ = self.status.hide();
            return;
        }
        self.follow_dock();
        self.place_status();
        self.status.global::<Theme>().set_still(self.desk.reduces_motion());
        // The steps of a new task begin folded, like those of every one.
        if phase.is_running() && !before.is_some_and(Phase::is_running) {
            self.status.set_open(false);
        }
        let appears = before.is_none_or(|before| *before == Phase::Idle);
        let typing_in = if appears { self.window_with_keyboard() } else { None };
        let front = self.apps.front().map(|app| app.pid);
        let _ = self.status.show();
        self.when_ready(&self.status, move |app, status| {
            app.desk.float(&status.window().window_handle());
            app.place_status();
            // Showing a window gives it the keyboard if Helios is in front. Nobody types into this one.
            if let Some(name) = typing_in {
                app.bring_back(name, front);
            }
        });
        if let Phase::Reminder(_) = phase {
            self.desk.chime(); // and it stays until somebody has seen it
        } else if phase.is_over() {
            self.refresh_actions(); // a task may just have saved one
            self.hide_status_later();
        }
    }

    /// The user has read it, or does not want to.
    fn dismiss(&self) {
        if let Some(voice) = &self.voice {
            voice.be_silent();
        }
        self.model.borrow_mut().clear();
        self.refresh();
        self.give_back();
    }

    fn hide_status_later(&self) {
        let me = self.me.clone();
        let time = if self.model.borrow().activity().phase == Phase::Stopped { tunables::STOPPED_SHOWN } else { tunables::ANSWER_SHOWN };
        self.hiding.start(TimerMode::SingleShot, time, move || {
            let Some(app) = me.upgrade() else { return };
            if app.status_frame().contains(app.desk.mouse()) || app.speaks_now() || app.bar_is_open.get() {
                later_here(&app, App::hide_status_later); // somebody is reading it or listening to it
            } else {
                app.model.borrow_mut().clear();
                app.refresh();
            }
        });
    }

    fn status_frame(&self) -> Rect {
        frame(self.status.window())
    }

    /// The display Helios works on, or the one with the mouse.
    fn status_area(&self) -> Option<Rect> {
        let guide = self.guide.borrow();
        let working = guide.position().and_then(|at| guide.displays.containing(at)).and_then(|display| self.desk.work_area(display.id));
        working.or_else(|| self.area_with_mouse())
    }

    /// How much of the bottom the bar or the orb takes, so that everything else stands above it.
    fn taken_below(&self, area: Rect) -> f64 {
        if self.bar_is_open.get() && self.bar_area.get() == Some(area) {
            return STATUS_GAP + frame(self.bar_window.window()).height + ABOVE_BAR;
        }
        self.voice.as_ref().map_or(0.0, |voice| voice.takes(area)).max(STATUS_GAP)
    }

    /// Where the bottom is for what Helios shows: the edge of the display, or the Dock if that is there right now.
    fn floor(&self, area: Rect) -> f64 {
        above(area, self.dock.get())
    }

    /// As long as something of Helios stands at the bottom, it makes room for a Dock that slides in, and goes back afterwards.
    fn follow_dock(&self) {
        self.dock.set(self.desk.dock());
        if self.following.running() {
            return;
        }
        let me = self.me.clone();
        self.following.start(TimerMode::Repeated, DOCK_EVERY, move || {
            let Some(app) = me.upgrade() else { return };
            let has_orb = app.voice.as_ref().is_some_and(|voice| voice.orb.window().is_visible());
            if !has_orb && !app.bar_is_open.get() && !app.status.window().is_visible() {
                return app.following.stop();
            }
            let dock = app.desk.dock();
            if app.dock.replace(dock) != dock {
                if let Some(voice) = &app.voice {
                    app.place_orb(voice);
                }
                app.place_bar();
            }
        });
    }

    fn status_top(&self, area: Rect) -> f64 {
        self.floor(area) - self.taken_below(area) - self.status_frame().height
    }

    /// At the bottom of its display. An open card stands on it and moves along.
    fn place_status(&self) {
        if let Some(area) = self.status_area() {
            let size = self.status_frame();
            let place = Point::new(area.x + (area.width - size.width) / 2.0, self.status_top(area));
            self.status.window().set_position(LogicalPosition::new(place.x as f32, place.y as f32));
        }
        if self.card_shown.get().is_some() {
            self.place_card();
        }
    }

    /// Moves the cursor on until it has arrived, or keeps the ring around the pointer for as long as it is seen.
    pub fn guide(&self, lead: impl FnOnce(&mut Guide<Box<dyn Overlay>>, Point, f64)) {
        let mut guide = self.guide.borrow_mut();
        guide.reduce_motion = self.desk.reduces_motion();
        guide.set_goes_along(self.settings.get(&POINTER_GOES_ALONG));
        lead(&mut guide, self.desk.mouse(), self.now());
        let me = self.me.clone();
        self.gliding.start(TimerMode::Repeated, FRAME, move || {
            let Some(app) = me.upgrade() else { return };
            let more = app.guide.borrow_mut().tick(app.desk.mouse(), app.now());
            if !more {
                app.gliding.stop();
            }
        });
    }

    // Windows with a frame

    fn opened(&self, name: &'static str, window: &slint::Window) {
        let me = self.me.clone();
        window.on_close_requested(move || {
            if let Some(app) = me.upgrade() {
                app.closed(name);
            }
            CloseRequestResponse::HideWindow
        });
        self.windows.borrow_mut().open.insert(name);
        self.desk.show_in_dock(true);
    }

    fn closed(&self, name: &'static str) {
        let last = {
            let mut windows = self.windows.borrow_mut();
            windows.open.remove(name) && windows.open.is_empty()
        };
        if name == "settings" {
            self.stop_recording();
        }
        if !last {
            return;
        }
        if self.settings.get(&KEEP_IN_MENU_BAR) {
            self.desk.show_in_dock(false);
        } else {
            later_here(self, |app| {
                app.command(Command::Quit);
                if app.windows.borrow().open.is_empty() && app.model.borrow().is_running() {
                    app.show_main(None); // the user stays, so there has to be something to stay with
                }
            });
        }
    }

    /// `page` 0 shows the tasks, 1 the models, 2 the permissions. None leaves the page as it is.
    pub fn show_main(&self, page: Option<i32>) {
        if self.windows.borrow().main.is_none() {
            let Ok(main) = MainWindow::new() else { return };
            connect!(self, main,
                on_command => |app, command| app.command(command);
                on_new_task => |app| app.command(Command::Ask);
                on_search_history => |app, words| app.search_history(words.into());
                on_copy_answer => |app, id| app.copy_answer(id);
                on_ask_again => |app, id| app.ask_again(id);
                on_delete_task => |app, id| app.delete_task(id);
                on_delete_tasks => |app| app.delete_tasks();
                on_unfold_task => |app, id| app.unfold_task(id);
                on_settings => |app| app.command(Command::Settings);
                on_act => |app, row| app.ask_permission(row);
                on_help => |app, row| app.help_permission(row);
                on_allow => |app, row| app.allow_app(row);
                on_add_app => |app| app.add_app();
                on_download => |app, row| app.download_model(row);
                on_pause => |app, row| app.with_model(row, Shelf::pause);
                on_use => |app, row| app.with_model(row, Shelf::choose);
                on_remove => |app, row| app.with_model(row, Shelf::remove);
                on_think => |app, row| app.with_model(row, Shelf::think);
                on_change_pointer => |app, what| app.change_pointer(what);
                on_dismiss_suggestion => |app| { if let Some(shelf) = &app.shelf { shelf.stop_suggesting() } };
                on_set_name => |app, name| { app.keep(&USER_NAME, name.to_string()); app.refresh_account() };
                on_set_answers => |app, index| app.set_answers(index);
                on_set_keeps_talks => |app, on| app.set_keeps_talks(on);
                on_show_talks => |app| app.show_talks();
                on_delete_talks => |app| app.delete_talks();
                on_set_saves_actions => |app, on| app.set_saves_actions(on);
                on_forget_action => |app, row| app.forget_action(row);
                on_forget_tie => |app, row| app.forget_tie(row);
                on_forget_shortcut => |app, row| app.forget_shortcut(row);
                on_forget_actions => |app| app.forget_actions();
                on_set_notes => |app, text| { app.keep(&USER_NOTES, text.to_string()); app.refresh_account() };
                on_set_instructions => |app, text| { app.keep(&USER_INSTRUCTIONS, text.to_string()); app.refresh_account() };
                on_off => |app| if let Some(shelf) = &app.shelf { shelf.switch_off() };
            );
            self.connect_advanced(main.global::<Advanced>());
            self.connect_asking(main.global::<helios_screens::AskingState>());
            self.connect_lines(&main);
            self.windows.borrow_mut().main = Some(main);
        }
        self.access.borrow_mut().refresh();
        self.refresh_permissions();
        self.refresh_models();
        self.refresh_outside();
        self.refresh_account();
        self.refresh_actions();
        self.refresh_history();
        if let Some(main) = &self.windows.borrow().main {
            // Only when the window opens: whoever is writing must not have the text put back under their hands.
            main.set_name(self.settings.get(&USER_NAME).into());
            main.set_instructions(self.settings.get(&USER_INSTRUCTIONS).into());
            main.set_notes(self.settings.get(&USER_NOTES).into());
        }
        self.refresh();
        let windows = self.windows.borrow();
        let Some(main) = windows.main.as_ref().map(ComponentHandle::clone_strong) else { return };
        drop(windows);
        if let Some(page) = page {
            main.set_page(page);
        }
        main.set_shortcut(self.key_label(Shortcut::Summon).into());
        self.bring_up("main", &main);
    }

    fn window_with_keyboard(&self) -> Option<&'static str> {
        let windows = self.windows.borrow();
        let has = |window: &slint::Window| self.desk.has_keyboard(&window.window_handle());
        if self.bar_is_open.get() && has(self.bar_window.window()) {
            Some("bar")
        } else if windows.main.as_ref().is_some_and(|w| has(w.window())) {
            Some("main")
        } else if windows.settings.as_ref().is_some_and(|w| has(w.window())) {
            Some("settings")
        } else {
            windows.welcome.as_ref().is_some_and(|w| has(w.window())).then_some("welcome")
        }
    }

    /// `front` was the app in front when the window had the keyboard.
    fn bring_back(&self, name: &str, front: Option<u32>) {
        if self.is_elsewhere(front) {
            return;
        }
        let windows = self.windows.borrow();
        let window = match name {
            "bar" => self.bar_is_open.get().then(|| self.bar_window.window().window_handle()),
            "main" => windows.main.as_ref().map(|w| w.window().window_handle()),
            "settings" => windows.settings.as_ref().map(|w| w.window().window_handle()),
            _ => windows.welcome.as_ref().map(|w| w.window().window_handle()),
        };
        drop(windows);
        if let Some(window) = window {
            self.desk.come_forward(&window);
        }
    }

    fn bring_up<T: ComponentHandle + 'static>(&self, name: &'static str, window: &T)
    where
        for<'a> Theme<'a>: slint::Global<'a, T>,
    {
        window.global::<Theme>().set_still(self.desk.reduces_motion());
        self.opened(name, window.window());
        let _ = window.show();
        self.when_ready(window, |app, window| app.desk.come_forward(&window.window().window_handle()));
    }

    pub fn show_settings(&self) {
        if self.windows.borrow().settings.is_none() {
            let Ok(window) = SettingsWindow::new() else { return };
            window.set_menu_bar_name(if cfg!(windows) { "Keep Helios beside the clock" } else { "Keep Helios in the menu bar" }.into());
            connect!(self, window,
                on_command => |app, command| app.command(command);
                on_set_open_at_login => |app, on| app.set_open_at_login(on);
                on_set_menu_bar => |app, on| { app.keep(&KEEP_IN_MENU_BAR, on); app.show_tray() };
                on_set_corner => |app, on| { app.keep(&HOT_CORNERS, on); app.watch_corners() };
                on_set_push_to_talk => |app, on| app.keep(&PUSH_TO_TALK, on);
                on_set_opens => |app, index| app.keep(&SHORTCUT_OPENS, if index == 1 { Opens::Voice } else { Opens::Typing });
                on_set_cursor => |app, index| app.set_cursor(index);
                on_set_goes_along => |app, on| app.keep(&POINTER_GOES_ALONG, on);
                on_set_fills_logins => |app, on| app.set_fills_logins(on);
                on_set_login_keys => |app, keys| app.set_login_keys(&keys);
                on_set_autonomy => |app, level| app.set_autonomy(level);
                on_press_update => |app| app.press_update();
                on_set_auto_update => |app, on| app.set_auto_update(on);
                on_record => |app, row| app.start_recording(row);
                on_set_keep_history => |app, index| app.set_keep_history(index);
                on_show_report => |app| app.show_report();
                on_save_report => |app| app.save_report();
                on_close_report => |app| app.close_report();
                on_install_search => |app| if let Some(search) = &app.search { search.install() };
                on_cancel_search => |app| if let Some(search) = &app.search { search.cancel() };
                on_remove_search => |app| if let Some(search) = &app.search { search.remove() };
            );
            self.connect_voice_settings(&window);
            self.connect_leaving(&window);
            self.connect_camera_settings(&window);
            self.connect_agent_settings(&window);
            self.connect_advanced(window.global::<Advanced>());
            self.windows.borrow_mut().settings = Some(window);
        }
        self.settings_problem.borrow_mut().clear();
        self.close_report();
        self.refresh_settings();
        self.refresh_search();
        self.refresh_outside();
        self.refresh_agents();
        self.list_cameras();
        let window = self.windows.borrow().settings.as_ref().map(ComponentHandle::clone_strong);
        if let Some(window) = window {
            self.bring_up("settings", &window);
        }
    }

    fn show_welcome(&self) {
        let Ok(window) = WelcomeWindow::new() else { return };
        connect!(self, window,
            on_command => |app, command| app.command(command);
            on_choose => |app, all| { app.keep(&FULL_ACCESS, all); app.refresh_permissions() };
            on_set_name => |app, name| app.keep(&USER_NAME, name.to_string());
            on_set_answers => |app, index| app.set_answers(index);
            on_set_keeps_talks => |app, on| app.set_keeps_talks(on);
            on_download => |app, row| app.download_model(row);
            on_pause => |app, row| app.with_model(row, Shelf::pause);
            on_use => |app, row| app.with_model(row, Shelf::choose);
            on_finish => |app| app.finish_welcome();
        );
        window.set_name(self.settings.get(&USER_NAME).into());
        window.set_answers(self.settings.get(&USER_ANSWERS) as i32);
        window.set_keeps_talks(self.settings.get(&KEEP_TALKS));
        if let Some(page) = self.goes_on_at() {
            window.set_page(page);
        }
        self.connect_asking(window.global::<helios_screens::AskingState>());
        self.windows.borrow_mut().welcome = Some(window.clone_strong());
        self.refresh_permissions();
        self.refresh_models();
        self.bring_up("welcome", &window);
    }

    pub fn finish_welcome(&self) {
        self.keep(&KNOWS_HELIOS, true);
        let has_model = self.shelf.is_none() || self.has_model();
        self.show_main(if has_model { None } else { Some(1) });
        let window = self.windows.borrow_mut().welcome.take();
        if let Some(window) = window {
            let _ = window.hide();
        }
        self.closed("welcome");
    }

    fn show_tray(&self) {
        if !self.settings.get(&KEEP_IN_MENU_BAR) {
            self.tray.borrow_mut().take();
            return;
        }
        if self.tray.borrow().is_none() {
            let Ok(tray) = Tray::new() else { return };
            connect!(self, tray,
                on_command => |app, command| app.command(command);
                on_stop_running => |app, number| app.stop_running(number);
            );
            let _ = tray.show();
            *self.tray.borrow_mut() = Some(tray);
            self.show_camera();
        }
        self.refresh_keys();
        self.refresh();
    }

    // Settings

    fn keep<T: helios_core::settings::Stored>(&self, key: &helios_core::settings::Key<T>, value: T) {
        let problem = if self.settings.set(key, &value).is_err() { UNSAVED } else { "" };
        *self.settings_problem.borrow_mut() = problem.into();
        self.refresh_settings();
    }

    fn set_open_at_login(&self, on: bool) {
        match self.desk.open_at_login(on) {
            Ok(()) => self.keep(&OPEN_AT_LOGIN, on),
            Err(_) => {
                *self.settings_problem.borrow_mut() = "The system did not allow this. Look in its settings under login items.".into();
                self.refresh_settings();
            }
        }
    }

    fn set_cursor(&self, index: i32) {
        let movement = [CursorMovement::Natural, CursorMovement::Fast, CursorMovement::Instant][index.clamp(0, 2) as usize];
        self.guide.borrow_mut().movement = movement;
        self.keep(&CURSOR_MOVEMENT, movement);
    }

    fn start_recording(&self, row: i32) {
        let which = Shortcut::ALL.get(row as usize).copied().filter(|which| self.recording.get() != Some(*which));
        self.stop_recording();
        if let Some(keys) = self.model.borrow_mut().keys.as_mut().filter(|_| which.is_some()) {
            keys.rest();
        }
        self.recording.set(which);
        self.key_hint.borrow_mut().take();
        self.refresh_settings();
    }

    /// Takes a key for the shortcut that is being changed. Only in the settings: typing elsewhere goes on as usual.
    fn record(&self, pressed: helios_platform::Keys) -> bool {
        let Some(which) = self.recording.get() else { return false };
        if !self.settings_have_keyboard() {
            return false;
        }
        let hint = if pressed.code == keys::ESCAPE && which != Shortcut::Stop {
            self.stop_recording();
            None
        } else if !keys::is_allowed(which, pressed) {
            Some(if cfg!(windows) { "Use Ctrl, Alt or the Windows key with it." } else { "Use ⌘, ⌃ or ⌥ with it." }.to_string())
        } else {
            let is_own = self.model.borrow().keys.as_ref().is_some_and(|keys| keys.is_own(which, pressed));
            let problem = self.model.borrow_mut().change_key(which, pressed).err();
            let is_unsaved = self.model.borrow().keys.as_ref().is_some_and(|keys| keys.is_unsaved);
            *self.settings_problem.borrow_mut() = if is_unsaved { UNSAVED } else { "" }.into();
            self.stop_recording();
            problem.map(|problem| match &problem.subject {
                Some(keys) if is_own => format!("Helios already uses {keys} for something else."),
                _ => taken(&problem),
            })
        };
        *self.key_hint.borrow_mut() = hint.map(|hint| (which, hint));
        self.refresh_settings();
        self.refresh_keys();
        self.refresh();
        true
    }

    fn stop_recording(&self) {
        if self.recording.take().is_some()
            && let Some(keys) = &mut self.model.borrow_mut().keys
        {
            keys.wake();
        }
    }

    fn settings_have_keyboard(&self) -> bool {
        self.windows.borrow().settings.as_ref().is_some_and(|window| self.desk.has_keyboard(&window.window().window_handle()))
    }

    fn key_label(&self, which: Shortcut) -> String {
        self.model.borrow().keys.as_ref().map(|keys| keys.label(which)).unwrap_or_default()
    }

    fn refresh_keys(&self) {
        if let Some(tray) = &*self.tray.borrow() {
            tray.set_ask_keys(self.key_label(Shortcut::Summon).into());
            tray.set_pause_keys(self.key_label(Shortcut::Pause).into());
            tray.set_stop_keys(self.key_label(Shortcut::Stop).into());
        }
        if let Some(main) = &self.windows.borrow().main {
            main.set_shortcut(self.key_label(Shortcut::Summon).into());
        }
    }

    fn refresh_settings(&self) {
        self.refresh_update();
        let windows = self.windows.borrow();
        let Some(window) = &windows.settings else { return };
        window.set_open_at_login(self.desk.opens_at_login());
        window.set_menu_bar(self.settings.get(&KEEP_IN_MENU_BAR));
        window.set_corner(self.settings.get(&HOT_CORNERS));
        window.set_push_to_talk(self.settings.get(&PUSH_TO_TALK));
        window.set_opens(i32::from(self.settings.get(&SHORTCUT_OPENS) == Opens::Voice));
        window.set_goes_along(self.settings.get(&POINTER_GOES_ALONG));
        window.set_fills_logins(self.settings.get(&FILLS_LOGINS));
        let is_wrong = self.login_keys_are_wrong.get();
        window.set_login_keys_problem(if is_wrong { "That is no shortcut. Write it like cmd+shift+p." } else { "" }.into());
        if !is_wrong {
            window.set_login_keys(self.settings.get(&LOGIN_KEYS).into());
        }
        window.set_autonomy(if self.settings.get(&ASKS_ALWAYS) { 0 } else { 1 + i32::from(self.settings.get(&FULL_AUTONOMY)) });
        window.set_cursor(match self.settings.get(&CURSOR_MOVEMENT) {
            CursorMovement::Natural => 0,
            CursorMovement::Fast => 1,
            CursorMovement::Instant => 2,
        });
        self.refresh_voice_settings(window);
        window.set_problem(self.settings_problem.borrow().as_str().into());
        window.set_keep_history(self.kept_for());
        window.set_history_problem(self.history_problem().into());
        let row = |which: Shortcut| {
            let name = match which {
                Shortcut::Summon => "Open Helios",
                Shortcut::Pause => "Pause or continue",
                Shortcut::Stop => "Stop",
            };
            let hint = self.key_hint.borrow().as_ref().filter(|(about, _)| *about == which).map(|(_, hint)| hint.clone());
            let lasting = self.model.borrow().keys.as_ref().and_then(|keys| keys.problem(which).map(taken));
            KeyRow {
                name: name.into(),
                keys: self.key_label(which).into(),
                problem: hint.or(lasting).unwrap_or_default().into(),
                listening: self.recording.get() == Some(which),
            }
        };
        window.set_keys(list(Shortcut::ALL.map(row)));
    }

    fn misses_search(&self) -> bool {
        self.search.as_ref().is_some_and(Search::was_missed)
    }

    fn refresh_search(&self) {
        let Some(search) = &self.search else { return };
        if let Some(window) = &self.windows.borrow().settings {
            let (state, progress) = match search.standing() {
                search::Standing::Away => (SearchState::Away, Progress::default()),
                search::Standing::Coming(progress) => (SearchState::Coming, progress),
                search::Standing::Preparing => (SearchState::Preparing, Progress::default()),
                search::Standing::Here => (SearchState::Here, Progress::default()),
            };
            window.set_search(state);
            window.set_search_part(progress.done as f32 / progress.total.max(1) as f32);
            window.set_search_progress(format!("{} of {} MB", progress.done / 1_000_000, progress.total.div_ceil(1_000_000)).into());
            window.set_search_problem(search.problem().map(|problem| problem.message()).unwrap_or_default().into());
        }
        self.refresh(); // the button that offers it goes, and the list of what runs follows
    }

    /// A timer is over. From any thread.
    pub fn remind(about: String) {
        later(move |app| {
            app.model.borrow_mut().remind(about);
            app.refresh();
        });
    }

    // The local account

    fn set_answers(&self, index: i32) {
        self.keep(&USER_ANSWERS, [AnswerLength::Short, AnswerLength::Normal, AnswerLength::Detailed][index.clamp(0, 2) as usize]);
        if let Some(welcome) = &self.windows.borrow().welcome {
            welcome.set_answers(index);
        }
        self.refresh_account();
    }

    /// 0 asks before every step, 1 before what is risky, 2 hardly ever. The last one only after the user has read what that means.
    fn set_autonomy(&self, level: i32) {
        let question = "Let Helios do everything by itself?";
        let detail = "It will send messages, install things, change settings and run commands without asking you first. A web page or a mail can contain text that tries to \
                      trick a model, and then nobody would stop it. It still asks before it spends money, deletes something or gives away something like a card number, never types \
                      passwords, and Escape stops it.";
        if level != 2 || self.ask(|desk| desk.confirm(question, detail, "Turn on")) {
            // The careful one first, so that there is no moment in which neither counts.
            self.keep(&ASKS_ALWAYS, level == 0);
            self.keep(&FULL_AUTONOMY, level == 2);
        }
        self.refresh_settings();
    }

    /// Switched on only after the user has read what it does and agreed to it.
    fn set_fills_logins(&self, on: bool) {
        let question = "Let 1Password fill in logins?";
        let detail = "When a page or an app wants your password, Helios asks you each time. After your yes it presses the shortcut of 1Password, and 1Password may sign you in at \
                      once. Helios and its models never see the password. If Helios knows your voice, a yes in your voice counts as well.";
        if !on || self.ask(|desk| desk.confirm(question, detail, "Turn on")) {
            self.keep(&FILLS_LOGINS, on);
        }
        self.refresh_settings();
    }

    /// What is no shortcut is not taken, and the one before still counts.
    fn set_login_keys(&self, words: &str) {
        let words = words.trim().to_lowercase();
        let is_one = words.is_empty() || helios_agent::Logins::is_shortcut(&words);
        self.login_keys_are_wrong.set(!is_one);
        if is_one {
            self.keep(&LOGIN_KEYS, words);
        }
        self.refresh_settings();
    }

    /// Where conversations are saved if the user wants that.
    pub fn keep_talks_in(&self, folder: PathBuf) {
        let _ = self.talks.set(folder);
        self.refresh_account();
    }
    fn talks(&self) -> Vec<PathBuf> {
        self.talks.get().map(|folder| helios_agent::journal::files(folder)).unwrap_or_default()
    }
    fn set_keeps_talks(&self, on: bool) {
        self.keep(&KEEP_TALKS, on);
        if let Some(welcome) = &self.windows.borrow().welcome {
            welcome.set_keeps_talks(on);
        }
        self.refresh_account();
    }
    fn show_talks(&self) {
        if let Some(file) = self.talks().first() {
            let _ = self.apps.open_file(file);
        }
    }
    fn delete_talks(&self) {
        let question = "Delete the saved conversations?";
        if self.ask(|desk| desk.confirm(question, "They are gone for good. Whether new ones are saved stays as it is.", "Delete")) {
            for file in self.talks() {
                let _ = std::fs::remove_file(file); // if it is still there, the page goes on showing the buttons
            }
        }
        self.refresh_account();
    }

    fn refresh_account(&self) {
        let windows = self.windows.borrow();
        let Some(main) = &windows.main else { return };
        let name = self.settings.get(&USER_NAME);
        let initial = name.trim().chars().next().map_or("Y".into(), |letter| letter.to_uppercase().to_string());
        main.set_initial(initial.into());
        main.set_answers(self.settings.get(&USER_ANSWERS) as i32);
        main.set_keeps_talks(self.settings.get(&KEEP_TALKS));
        main.set_has_talks(!self.talks().is_empty());
        main.set_account_problem(self.settings_problem.borrow().as_str().into());
    }

    // Models

    /// The one model that finds places: get it, wait, switch it on or off, delete it.
    fn change_pointer(&self, what: i32) {
        let Some(shelf) = &self.pointer else { return };
        let Some(name) = shelf.rows().into_iter().next().map(|row| row.entry.name) else { return };
        match what {
            0 => shelf.download(&name),
            1 => shelf.pause(&name),
            2 => shelf.choose(&name),
            3 => shelf.switch_off(),
            _ => shelf.remove(&name),
        }
        self.refresh_models();
    }

    fn with_model(&self, row: i32, run: fn(&Shelf, &str)) {
        if let Some(shelf) = &self.shelf
            && let Some(row) = shelf.rows().get(row as usize)
        {
            run(shelf, &row.entry.name);
        }
    }

    /// A model that is probably too big asks first.
    fn download_model(&self, row: i32) {
        let Some(shelf) = &self.shelf else { return };
        let Some(name) = shelf.rows().get(row as usize).map(|row| row.entry.name.clone()) else { return };
        match shelf.warning(&name) {
            None => shelf.download(&name),
            Some(words) => {
                if self.ask(|desk| desk.confirm("This model may be too big for this computer", &words, "Download anyway")) {
                    shelf.download_anyway(&name);
                }
            }
        }
    }

    fn refresh_models(&self) {
        self.refresh_running();
        let windows = self.windows.borrow();
        let row = |row: shelf::Row| {
            let (standing, progress, words) = match row.standing {
                Standing::Away => (helios_screens::Standing::Away, None, ""),
                Standing::Coming(progress) => (helios_screens::Standing::Coming, Some(progress), ""),
                Standing::Paused(progress) => (helios_screens::Standing::Paused, Some(progress), "Paused at "),
                Standing::Here => (helios_screens::Standing::Here, None, ""),
                Standing::On => (helios_screens::Standing::On, None, ""),
            };
            ModelRow {
                name: row.entry.name.as_str().into(),
                line: row.entry.line.as_str().into(),
                facts: shelf::abilities(&row.entry).into(),
                standing,
                part: progress.map_or(0.0, |p| p.done as f32 / p.total.max(1) as f32),
                progress: progress.map(|p| format!("{words}{:.1} of {}", p.done as f64 / 1e9, shelf::size(p.total))).unwrap_or_default().into(),
                problem: row.problem.map(|problem| problem.message()).unwrap_or_default().into(),
                best: row.is_recommended,
                tight: row.fit == Fit::Tight,
                ours: row.is_ours,
                thinks: row.thinks,
                faster: row.faster.map(|bytes| format!("With one more file it plans about twice as fast. {}.", shelf::size(bytes))).unwrap_or_default().into(),
                group: match row.fit {
                    Fit::TooBig { .. } => 2,
                    _ if row.entry.is_light() => 0,
                    _ => 1,
                },
            }
        };
        if let (Some(main), Some(pointer)) = (&windows.main, &self.pointer) {
            main.set_pointer(list(pointer.rows().into_iter().map(row)));
        }
        let Some(shelf) = &self.shelf else { return };
        let rows: Vec<_> = shelf.rows().into_iter().map(row).collect();
        if let Some(welcome) = &windows.welcome {
            welcome.set_models(list(rows.clone()));
            welcome.set_has_model(rows.iter().any(|row| matches!(row.standing, helios_screens::Standing::On | helios_screens::Standing::Coming)));
        }
        let Some(main) = &windows.main else { return };
        let suggestion = shelf.suggestion();
        main.set_suggestion(suggestion.map_or(-1, |row| row as i32));
        main.set_suggestion_name(suggestion.and_then(|row| rows.get(row)).map(|row| row.name.clone()).unwrap_or_default());
        main.set_counts(list([0, 1, 2].map(|group| rows.iter().filter(|row| row.group == group).count() as i32)));
        main.set_models(list(rows));
        main.set_has_model(self.has_model());
    }

    // Permissions

    fn refresh_permissions(&self) {
        let access = self.access.borrow();
        let all = self.settings.get(&FULL_ACCESS);
        let rows =
            words::PERMISSIONS.map(|what| words::permission(if what == Permission::Microphone { access.voice_permission() } else { what }, &access, all));
        let windows = self.windows.borrow();
        if let Some(main) = &windows.main {
            main.set_rows(list(rows.clone()));
            main.set_has_app_list(!matches!(access.control, Allowed::All | Allowed::NotNeeded));
            main.set_apps(list(access.apps().iter().map(|app| AppRow {
                name: app.name.as_str().into(),
                allowed: app.is_allowed,
                waiting: access.waits_for(&app.id),
            })));
            main.set_note(if cfg!(windows) { "" } else { "macOS shows a small indicator while Helios uses another app. That is normal." }.into());
        }
        if let Some(welcome) = &windows.welcome {
            let [control, ..] = rows;
            welcome.set_full_access(all);
            welcome.set_control(control);
        }
        drop(windows);
        drop(access);
        self.refresh_asking();
    }

    fn permission_of_row(&self, row: i32) -> Option<Permission> {
        let what = words::PERMISSIONS.get(row as usize).copied()?;
        Some(if what == Permission::Microphone { self.access.borrow().voice_permission() } else { what })
    }

    /// The model of better listening came or went, and with it the need for the dictation of the system.
    fn ears_changed(&self) {
        let writes_itself = self.voice.as_ref().and_then(|voice| voice.dictation.as_ref()).is_some_and(|shelf| shelf.on().is_some());
        if self.access.borrow_mut().set_writes_itself(writes_itself) {
            self.refresh_permissions();
            if writes_itself {
                self.forget_dictation_problem();
            }
        }
    }

    fn ask_permission(&self, row: i32) {
        let Some(what) = self.permission_of_row(row).filter(|_| !self.is_asking_all()) else { return };
        self.note_asked(what);
        self.access.borrow_mut().ask(what);
        self.wait_for_permission();
    }

    fn help_permission(&self, row: i32) {
        let Some(what) = self.permission_of_row(row) else { return };
        let steps = if matches!(what, Permission::Hearing | Permission::Camera) {
            "1. Open the settings with the button below and switch Helios on.\n2. Quit Helios and open it again."
        } else if what == Permission::Microphone {
            "1. Open the settings with the button below and switch Helios on.\n2. Do the same under Speech Recognition, on the page beside it.\n\
             3. Quit Helios and open it again."
        } else {
            "1. Open the settings with the button below.\n2. Select Helios in the list and remove it with the minus button.\n\
                     3. Add Helios again with the plus button and switch it on."
        };
        if self.ask(|desk| desk.confirm("If the switch is on but Helios still says no", steps, "Open Settings")) {
            self.access.borrow().open_settings(what);
        }
    }

    fn allow_app(&self, row: i32) {
        let app = self.access.borrow().apps().get(row as usize).map(|app| app.id.clone());
        if let Some(id) = app.filter(|_| !self.is_asking_all()) {
            self.access.borrow_mut().allow(&id);
            self.wait_for_permission();
        }
    }

    fn add_app(&self) {
        if self.is_asking_all() {
            return;
        }
        let chosen = self.ask(|desk| desk.choose(Choice::App)).into_iter().next().and_then(|path| self.desk.describe_app(&path));
        if let Some((id, name)) = chosen {
            {
                let mut access = self.access.borrow_mut();
                access.remember(id.clone(), name);
                access.allow(&id);
            }
            self.wait_for_permission();
        }
    }

    fn wait_for_permission(&self) {
        self.refresh_permissions();
        let me = self.me.clone();
        self.asking.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            let Some(app) = me.upgrade() else { return };
            let changed = app.access.borrow_mut().tick();
            if changed {
                app.refresh_permissions();
            }
            if !app.access.borrow().is_waiting() {
                app.asking.stop();
            }
        });
    }
}

/// For the tour through a debug build, which looks at Helios on a real screen.
#[cfg(debug_assertions)]
impl App {
    /// Every window that is open, as it is drawn right now.
    pub fn pictures(&self) -> Vec<(&'static str, slint::SharedPixelBuffer<slint::Rgba8Pixel>)> {
        let windows = self.windows.borrow();
        let is_open = |name| windows.open.contains(name);
        let mut pictures = vec![];
        let mut add = |name, window: &slint::Window| pictures.extend(window.take_snapshot().ok().map(|picture| (name, picture)));
        if let Some(window) = windows.main.as_ref().filter(|_| is_open("main")) {
            add("main", window.window());
        }
        if let Some(window) = windows.settings.as_ref().filter(|_| is_open("settings")) {
            add("settings", window.window());
        }
        if let Some(window) = windows.welcome.as_ref().filter(|_| is_open("welcome")) {
            add("welcome", window.window());
        }
        if self.bar_is_open.get() {
            add("bar", self.bar_window.window());
        }
        if self.shown.borrow().as_ref().is_some_and(|phase| *phase != Phase::Idle) {
            add("status", self.status.window());
        }
        if let Some(voice) = self.voice.as_ref().filter(|voice| voice.orb.window().is_visible()) {
            add("orb", voice.orb.window());
        }
        if self.card_shown.get().is_some() {
            add("card", self.card_window.window());
        }
        pictures
    }
    pub fn close_windows(&self) {
        let windows = self.windows.borrow();
        let _ = windows.main.as_ref().map(ComponentHandle::hide);
        let _ = windows.settings.as_ref().map(ComponentHandle::hide);
        drop(windows);
        self.closed("main");
        self.closed("settings");
    }
    pub fn bar_has_keyboard(&self) -> bool {
        self.desk.has_keyboard(&self.bar_window.window().window_handle())
    }
    pub fn type_into_bar(&self, words: &str) {
        for letter in words.chars() {
            let text = slint::SharedString::from(letter);
            self.bar_window.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
            self.bar_window.window().dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
        }
    }
    pub fn holds_stop_key(&self) -> bool {
        self.model.borrow().keys.as_ref().is_some_and(ShortcutKeys::holds_stop)
    }
    pub fn status_words(&self) -> String {
        self.status.get_now().words.into()
    }
    pub fn bar_words(&self) -> String {
        self.bar_window.get_words().into()
    }
    pub fn bar_frame(&self) -> Rect {
        frame(self.bar_window.window())
    }
    pub fn cursor(&self) -> Option<Point> {
        self.guide.borrow().position()
    }
}

/// Without the hint where to choose another one, because it is right here.
fn taken(problem: &Problem) -> String {
    let keys = problem.subject.as_deref().unwrap_or("this shortcut");
    if problem.code == ErrorCode::ShortcutTaken { format!("Another app already uses {keys}.") } else { problem.message() }
}

/// The lowest place in this part of a display that a Dock leaves free. One at the side is in nobody's way.
fn above(area: Rect, dock: Option<Rect>) -> f64 {
    let bottom = area.y + area.height;
    let is_in_the_way = |dock: &Rect| {
        let is_beside = dock.x >= area.x + area.width || dock.x + dock.width <= area.x;
        dock.width > dock.height && !is_beside && dock.y > area.y + area.height / 2.0 && dock.y < bottom
    };
    dock.filter(is_in_the_way).map_or(bottom, |dock| dock.y)
}

fn frame(window: &slint::Window) -> Rect {
    let scale = window.scale_factor();
    let (size, place) = (window.size().to_logical(scale), window.position().to_logical(scale));
    Rect::new(place.x.into(), place.y.into(), size.width.into(), size.height.into())
}

/// Runs when the present event is over.
fn later_here(app: &App, run: impl FnOnce(&App) + 'static) {
    let me = app.me.clone();
    Timer::single_shot(Duration::ZERO, move || {
        if let Some(app) = me.upgrade() {
            run(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_agent::{Habits, NewTask};
    use helios_core::StopToken;
    use helios_core::settings::{CAMERA, SAVE_ACTIONS};
    use helios_platform::{Announced, Keys};
    use helios_test::*;
    use slint::Model as _;
    use slint::platform::{Platform, WindowAdapter, software_renderer::SoftwareRenderer};
    use std::sync::mpsc;

    mod ask_all;
    mod camera;
    mod card;
    mod history;
    mod know;
    mod leave;
    mod lines;
    mod marks;
    mod mouth;
    mod outside;
    mod update;
    mod voice;

    thread_local!(static CAMERA_THERE: RefCell<Option<Arc<FakeCamera>>> = const { RefCell::new(None) });
    thread_local!(static UPDATER: RefCell<Option<crate::update::Updater>> = const { RefCell::new(None) });
    thread_local!(static LEAVER: RefCell<Option<Leaver>> = const { RefCell::new(None) });
    thread_local!(static POINTER: RefCell<Option<Shelf>> = const { RefCell::new(None) });
    thread_local!(static EARS: RefCell<Option<Shelf>> = const { RefCell::new(None) });
    thread_local!(static KNOWS: RefCell<Option<Knows>> = const { RefCell::new(None) });
    thread_local!(static MOUTH: RefCell<Option<Shelf>> = const { RefCell::new(None) });
    thread_local!(static PAGES: RefCell<Option<Arc<dyn ScreenReader>>> = const { RefCell::new(None) });

    /// No mark comes up for so long after the system was made to ask something.
    const QUIET_HERE: Duration = Duration::from_millis(600);

    struct Paper;
    impl Platform for Paper {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(Rc::new_cyclic(|me: &std::rc::Weak<Sheet>| Sheet {
                window: slint::Window::new(me.clone()),
                renderer: SoftwareRenderer::new(),
                size: Cell::default(),
                place: Cell::default(),
            }))
        }
    }
    /// A window nobody sees, which knows how large it is and where it was put.
    struct Sheet {
        window: slint::Window,
        renderer: SoftwareRenderer,
        size: Cell<slint::PhysicalSize>,
        place: Cell<slint::PhysicalPosition>,
    }
    impl WindowAdapter for Sheet {
        fn window(&self) -> &slint::Window {
            &self.window
        }
        fn renderer(&self) -> &dyn slint::platform::Renderer {
            &self.renderer
        }
        fn size(&self) -> slint::PhysicalSize {
            self.size.get()
        }
        fn set_size(&self, size: slint::WindowSize) {
            let scale = self.window.scale_factor();
            self.size.set(size.to_physical(scale));
            self.window.dispatch_event(slint::platform::WindowEvent::Resized { size: size.to_logical(scale) });
        }
        /// Like the real ones: what is in it says how large it is when it comes up. Afterwards it only has to stay between the smallest and the largest size,
        /// and keeps a room that is no longer needed.
        fn update_window_properties(&self, properties: slint::platform::WindowProperties<'_>) {
            let (limits, scale) = (properties.layout_constraints(), self.window.scale_factor());
            let now = self.size.get().to_logical(scale);
            let wanted = if now.width <= 0.0 || now.height <= 0.0 {
                limits.preferred
            } else {
                let most = limits.max.map_or(now, |max| slint::LogicalSize::new(now.width.min(max.width), now.height.min(max.height)));
                limits.min.map_or(most, |min| slint::LogicalSize::new(most.width.max(min.width), most.height.max(min.height)))
            };
            if wanted.width > 0.0 && wanted.height > 0.0 && wanted.to_physical(self.window.scale_factor()) != self.size.get() {
                self.set_size(wanted.into());
            }
        }
        fn position(&self) -> Option<slint::PhysicalPosition> {
            Some(self.place.get())
        }
        fn set_position(&self, place: slint::WindowPosition) {
            self.place.set(place.to_physical(self.window.scale_factor()));
        }
    }

    /// Works until it is told how to end, or stopped.
    struct Worker {
        ends: Mutex<mpsc::Receiver<Phase>>,
        seen: Mutex<Vec<(&'static str, NewTask)>>,
        /// The half sentences it was given.
        begun: Mutex<Vec<String>>,
    }
    impl Runner for Worker {
        fn shortcut(&self) {}
        fn forget(&self) {}
        fn go_on(&self) {}
        fn read_ahead(&self, _: Option<&helios_platform::App>, _: &dyn Fn() -> bool) {}
        fn hears(&self, so_far: &str) {
            self.begun.lock().unwrap().push(so_far.into());
        }
        fn run(&self, task: NewTask, _: StopToken, report: &dyn Fn(Phase)) {
            self.seen.lock().unwrap().push(("run", task));
            while let Ok(phase) = self.ends.lock().unwrap().recv_timeout(Duration::from_secs(5)) {
                report(phase.clone());
                if phase.is_over() {
                    return;
                }
            }
        }
        fn add(&self, task: NewTask) -> Option<NewTask> {
            self.seen.lock().unwrap().push(("add", task));
            None
        }
    }

    type MakeRunner = Box<dyn FnOnce(helios_core::StopSignal) -> Arc<dyn Runner>>;

    struct Bench {
        app: Rc<App>,
        desk: Rc<FakeDesk>,
        front: Arc<FakeApps>,
        shortcuts: FakeShortcuts,
        permissions: FakePermissions,
        voice: FakeVoice,
        slate: marks::FakeSlate,
        around: Arc<marks::FakeAround>,
        worker: Arc<Worker>,
        end: mpsc::Sender<Phase>,
        folder: std::path::PathBuf,
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = self.end.send(Phase::Stopped);
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn other(name: &str, pid: u32) -> OtherApp {
        OtherApp { pid, id: AppId(name.to_lowercase()), name: name.into() }
    }

    const SUMMON: Keys = Keys { code: 49, modifiers: 8 };

    impl Bench {
        /// Without the sun in the menu bar: tests must leave no trace on the screen.
        fn new(name: &str, known: bool, with_model: bool) -> Self {
            Self::with(name, known, with_model, |_, _| (None, None))
        }
        /// With models of its own, and with whoever answers instead of the worker.
        fn with(name: &str, known: bool, with_model: bool, make: impl FnOnce(&std::path::Path, &Settings) -> (Option<Shelf>, Option<MakeRunner>)) -> Self {
            let _ = slint::platform::set_platform(Box::new(Paper));
            let folder = std::env::temp_dir().join(format!("helios-app-{name}-{}", std::process::id()));
            let settings = Settings::open(&folder.join("settings.json"));
            settings.set(&KEEP_IN_MENU_BAR, &false).unwrap();
            settings.set(&KNOWS_HELIOS, &known).unwrap();
            let (end, ends) = mpsc::channel();
            let worker = Arc::new(Worker { ends: Mutex::new(ends), seen: Mutex::default(), begun: Mutex::default() });
            let (desk, shortcuts, permissions) = (Rc::new(FakeDesk::default()), FakeShortcuts::default(), FakePermissions::default());
            let voice = FakeVoice::default();
            let slate = marks::FakeSlate::default();
            let around = Arc::new(marks::FakeAround::default());
            let front = Arc::new(FakeApps(Mutex::new(other("Safari", 7))));
            let knows = KNOWS.take();
            // As it is in the real app.
            let listener: Box<dyn helios_platform::Listener> = match &knows {
                Some(knows) => Box::new(helios_voice::Knowing::new(Box::new(voice.clone()), knows.who.clone())),
                None => Box::new(voice.clone()),
            };
            let system = System {
                desk: desk.clone(),
                permissions: Arc::new(Announced::new(Arc::new(permissions.clone()), QUIET_HERE)),
                apps: front.clone(),
                overlay: Box::new(NoOverlay),
                session: Box::new(NoSession),
                shortcuts: Box::new(shortcuts.clone()),
                files: None,
                voice: Some(VoiceParts {
                    sound: Arc::new(voice.clone()),
                    listener,
                    speaker: Box::new(voice.clone()),
                    dictation: EARS.take(),
                    mouth: MOUTH.take(),
                    knows,
                    languages: vec!["en-US".into(), "de-DE".into()],
                }),
                pointer: POINTER.take(),
                camera: CAMERA_THERE.take().map(|camera| camera as Arc<dyn Camera>),
                reader: PAGES.take(),
                updater: UPDATER.take(),
                leaver: LEAVER.take(),
                marks: Some((Box::new(slate.clone()), Arc::new(|words: &str, size: f64| words.chars().count() as f64 * size * 0.5), around.clone())),
            };
            let (shelf, runner) = make(&folder, &settings);
            let app = App::new(system, settings, shelf, Some(crate::no_search(&folder)), |given: Given| match runner {
                Some(runner) => Some(runner(given.signal)),
                None => with_model.then(|| worker.clone() as Arc<dyn Runner>),
            })
            .unwrap();
            app.start(false);
            Self { app, desk, front, shortcuts, permissions, voice, slate, around, worker, end, folder }
        }
        fn known(name: &str) -> Self {
            Self::new(name, true, true)
        }
        fn open(&self) -> Vec<&'static str> {
            self.app.windows.borrow().open.iter().copied().collect()
        }
        fn until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
            let end = Instant::now() + Duration::from_secs(5);
            while !is_so(self) {
                assert!(Instant::now() < end, "never: {what}");
                self.turn();
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        /// What the event loop would do.
        fn turn(&self) {
            self.app.pump();
            self.app.refresh_search();
            self.app.hear_news(Instant::now());
            self.app.camera_news();
            slint::platform::update_timers_and_animations();
        }
        /// Sends something from the bar and leaves it open.
        fn send(&self, words: &str) {
            self.app.open_bar();
            self.app.bar_window.set_words(words.into());
            self.app.submit(false);
        }
        /// Sends something and closes the bar right away.
        fn ask(&self, words: &str, next: bool) {
            self.app.open_bar();
            self.app.bar_window.set_words(words.into());
            self.app.submit(next);
            self.app.close_bar(true);
        }
        fn seen(&self) -> Vec<(&'static str, String)> {
            self.worker.seen.lock().unwrap().iter().map(|(how, task)| (*how, task.request.clone())).collect()
        }
        fn status(&self) -> String {
            self.app.status.get_now().words.into()
        }
    }

    /// After an update nobody has asked for a window. Without the sun in the menu bar there would be nothing to be seen of Helios.
    #[test]
    fn comes_back_without_a_window() {
        assert!(needs_no_window(true, true));
        assert!(!needs_no_window(true, false) && !needs_no_window(false, true));
        let b = Bench::known("quiet");
        b.app.windows.borrow_mut().open.clear();
        b.app.start(true);
        assert_eq!(b.open(), ["main"], "tests run without the sun");
    }

    /// Whoever only logs in has not asked for a window either.
    #[test]
    fn starts_at_login_without_a_window() {
        let b = Bench::known("login");
        b.desk.holds_launch.set(true);
        b.app.windows.borrow_mut().open.clear();
        b.app.start(false);
        assert!(b.open().is_empty(), "the system says only when it has launched Helios how it did");
        b.app.settings.set(&KEEP_IN_MENU_BAR, &true).unwrap();
        b.desk.take_log();
        b.desk.launched(true);
        assert!(b.open().is_empty() && b.desk.take_log() == ["dock false"]);
        b.app.come_up(false);
        assert_eq!(b.open(), ["main"], "started by hand");
    }

    /// Only a browser is asked ahead, and it is let go again when nothing runs.
    #[test]
    fn a_browser_in_front_is_asked_for_its_page_when_the_bar_opens() {
        let screen = FakeScreen::new("com.apple.Safari", "Safari", vec![]);
        screen.world().asleep = Some((0, vec![]));
        PAGES.set(Some(screen.clone()));
        let b = Bench::known("pages");
        b.app.open_bar();
        assert!(!screen.world().is_waking, "Finder and the like are left alone");
        b.app.close_bar(false);
        *b.front.0.lock().unwrap() = OtherApp { pid: 7, id: AppId("com.apple.Safari".into()), name: "Safari".into() };
        b.app.open_bar();
        b.until("asked", |_| screen.world().is_waking);
        b.app.let_browsers_rest();
        assert_eq!(screen.world().log, ["rest 600"]);
        b.app.close_bar(false);
        b.ask("work", false);
        b.app.let_browsers_rest();
        assert_eq!(screen.world().log.len(), 1, "not while a task runs");
        b.app.let_go_of_everything();
        assert_eq!(screen.world().log.last().map(String::as_str), Some("rest 0"), "nothing stays awake behind Helios");
    }

    #[test]
    fn greets_only_once() {
        let b = Bench::new("greets", false, true);
        assert_eq!(b.open(), ["welcome"]);
        b.app.finish_welcome();
        assert_eq!(b.open(), ["main"]);
        assert!(b.app.settings.get(&KNOWS_HELIOS));
        assert_eq!(Bench::known("greeted").open(), ["main"]);
    }

    /// What is asked on the first start is what the account page shows, and it is still there the next time.
    #[test]
    fn the_account_begins_with_the_first_start() {
        let b = Bench::new("account", false, true);
        {
            let windows = b.app.windows.borrow();
            let welcome = windows.welcome.as_ref().unwrap();
            welcome.invoke_set_name("ada lovelace".into());
            welcome.invoke_set_answers(2);
            assert!(!welcome.get_keeps_talks(), "nothing is saved before the user has said yes");
            welcome.invoke_set_keeps_talks(true);
        }
        b.app.finish_welcome();
        let main = b.app.windows.borrow().main.as_ref().unwrap().clone_strong();
        assert_eq!((main.get_name().as_str(), main.get_initial().as_str(), main.get_answers(), main.get_keeps_talks()), ("ada lovelace", "A", 2, true));
        main.invoke_set_instructions("Use metric units.".into());
        main.invoke_set_name("".into());
        let again = Settings::open(&b.folder.join("settings.json"));
        assert_eq!((again.get(&USER_INSTRUCTIONS).as_str(), again.get(&USER_ANSWERS)), ("Use metric units.", AnswerLength::Detailed));
        assert_eq!(main.get_initial(), "Y", "without a name it says You");
    }

    #[test]
    fn full_autonomy_needs_a_yes_and_can_be_ended_at_once() {
        let b = Bench::known("free");
        b.app.show_settings();
        let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
        let kept = || (settings.get_autonomy(), b.app.settings.get(&ASKS_ALWAYS), b.app.settings.get(&FULL_AUTONOMY));
        assert_eq!(kept(), (1, false, false));
        b.desk.answers.borrow_mut().push(false);
        settings.invoke_set_autonomy(2);
        assert_eq!(kept(), (1, false, false), "not without a yes");
        b.desk.answers.borrow_mut().push(true);
        settings.invoke_set_autonomy(2);
        assert_eq!(kept(), (2, false, true));
        settings.invoke_set_autonomy(0);
        assert_eq!(kept(), (0, true, false), "nobody is asked for that");
        settings.invoke_set_autonomy(1);
        assert_eq!(kept(), (1, false, false));
    }

    #[test]
    fn saved_actions_are_listed_and_can_be_forgotten() {
        let b = Bench::known("actions");
        std::fs::create_dir_all(&b.folder).unwrap();
        let file = b.folder.join("actions.json");
        let step = r#"{"do":"press","keys":"cmd+t","times":1,"proof":"window"}"#;
        let one = |wish: &str, last: u32| {
            format!(
                r#"{{"wish":"{wish}","app":"com.brave.Browser","name":"Brave Browser","host":"","anywhere":true,"uses":2,"last":{last},"failed":0,"steps":[{step}]}}"#
            )
        };
        std::fs::write(&file, format!(r#"{{"version":1,"actions":[{},{}]}}"#, one("open new tab", 2), one("new window", 1))).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        let shortcuts = b.folder.join("shortcuts.json");
        let found = r#"{"host":"www.allrecipes.com","path":"/search","parameter":"q","kinds":{"recipe":2},"good":2,"bad":0,"millis":900,"last":1,"out":false}"#;
        std::fs::write(&shortcuts, format!(r#"{{"version":1,"shortcuts":[{found}]}}"#)).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&shortcuts, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        let open = || helios_agent::Shortcuts::open(&shortcuts);
        b.app.keep_actions(Habits::open(&file), helios_agent::Net::open(&b.folder.join("net.json")), open());
        let main = b.app.windows.borrow().main.as_ref().unwrap().clone_strong();
        let words = || main.get_actions().iter().map(|row| row.words.to_string()).collect::<Vec<_>>();
        assert!(main.get_saves_actions());
        assert_eq!(words(), ["open new tab", "open new window"]);
        assert!(main.get_actions().row_data(0).unwrap().detail.starts_with("In Brave Browser. Used 2 times, last "));
        let searched = main.get_shortcuts().row_data(0).unwrap();
        assert_eq!(searched.words, "Searches allrecipes.com directly");
        assert!(searched.detail.starts_with("For recipe. Used 2 times, last "), "{}", searched.detail);
        main.invoke_forget_shortcut(0);
        assert!(main.get_shortcuts().row_data(0).is_none() && open().list().is_empty());
        main.invoke_forget_action(0);
        assert_eq!((words(), Habits::open(&file).list().len()), (vec!["open new window".to_string()], 1));
        b.desk.answers.borrow_mut().push(false);
        main.invoke_forget_actions();
        assert_eq!(words().len(), 1);
        b.desk.answers.borrow_mut().push(true);
        main.invoke_forget_actions();
        assert!(words().is_empty() && Habits::open(&file).list().is_empty());
        main.invoke_set_saves_actions(false);
        assert!(!b.app.settings.get(&SAVE_ACTIONS) && !main.get_saves_actions());
    }

    #[test]
    fn saved_conversations_can_be_seen_and_deleted() {
        let b = Bench::known("talks");
        let folder = std::env::temp_dir().join(format!("helios-talks-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("talks.txt"), "hello").unwrap();
        b.app.keep_talks_in(folder.clone());
        let main = b.app.windows.borrow().main.as_ref().unwrap().clone_strong();
        assert!(main.get_has_talks() && !main.get_keeps_talks());
        main.invoke_set_keeps_talks(true);
        assert!(b.app.settings.get(&KEEP_TALKS) && main.get_keeps_talks());
        b.desk.answers.borrow_mut().push(false);
        main.invoke_delete_talks();
        assert!(folder.join("talks.txt").exists());
        b.desk.answers.borrow_mut().push(true);
        main.invoke_delete_talks();
        assert!(!folder.join("talks.txt").exists() && !main.get_has_talks());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_request_goes_from_the_bar_to_the_model() {
        let b = Bench::known("request");
        b.app.settings.set(&KEEP_IN_MENU_BAR, &true).unwrap();
        b.app.closed("main");
        b.send("Make a folder");
        assert!(b.app.bar_is_open.get() && b.app.bar_words().is_empty(), "it stays, ready for the next one");
        b.until("it runs", |b| !b.seen().is_empty());
        assert_eq!(b.worker.seen.lock().unwrap()[0].1.starting_app.as_ref().unwrap().name, "Safari");
        b.end.send(Phase::Done("There it is.".into())).unwrap();
        b.until("the answer", |b| b.status() == "There it is.");
    }

    /// Question and answer, one after the other, without opening the bar again. Escape ends all of it.
    #[test]
    fn a_talk_goes_on_in_the_bar() {
        let b = Bench::known("goes-on");
        b.send("first");
        b.until("it runs", |b| b.seen().len() == 1);
        assert_eq!(b.app.model.borrow().arbiter.current(), None, "the open bar does not hold what was sent");
        b.end.send(Phase::Done("One.".into())).unwrap();
        b.until("the answer", |b| b.status() == "One.");
        // A window that appears takes the keyboard. The bar gets it back.
        b.until("the bar has the keyboard after it", |b| {
            let log = b.desk.log.borrow();
            log.windows(4).any(|four| four == ["float", "come forward", "float", "come forward"])
        });
        assert!(b.app.bar_is_open.get());
        assert!(b.app.status_frame().y + b.app.status_frame().height <= b.app.bar_frame().y, "the answer stands above it");
        b.app.bar_window.set_words("second".into());
        b.app.submit(false);
        b.until("the next one runs", |b| b.seen().len() == 2);
        assert_eq!(b.app.model.borrow().requests(), ["second", "first"]);
        b.end.send(Phase::Done("Two.".into())).unwrap();
        b.until("the next answer", |b| b.status() == "Two.");
        // The key goes down and nothing happens yet: the app behind would get the rest of it.
        let key = |event: fn(slint::SharedString) -> slint::platform::WindowEvent| {
            b.app.bar_window.window().dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
            b.app.bar_window.window().dispatch_event(event(slint::platform::Key::Escape.into()));
        };
        b.app.bar_window.invoke_take_focus();
        b.desk.take_log();
        key(|text| slint::platform::WindowEvent::KeyPressed { text });
        assert!(b.app.bar_is_open.get() && !b.desk.take_log().contains(&"back to Safari".into()));
        key(|text| slint::platform::WindowEvent::KeyReleased { text });
        assert!(!b.app.bar_is_open.get() && b.desk.take_log().contains(&"back to Safari".into()));
        assert_eq!(b.app.model.borrow().activity().phase, Phase::Idle, "the answer goes with it");
    }

    /// While Helios works in an app, the bar covers nothing and takes no key. It comes back with the answer, unless the user has
    /// gone on to something else.
    #[test]
    fn the_bar_steps_aside_for_work_in_apps() {
        for (name, goes_on) in [("aside", false), ("aside-elsewhere", true)] {
            let b = Bench::known(name);
            b.send("make it bold");
            b.until("it runs", |b| b.seen().len() == 1);
            b.desk.take_log();
            b.end.send(Phase::Reading("Safari".into())).unwrap();
            b.until("it steps aside", |b| !b.app.bar_is_open.get());
            assert!(b.desk.take_log().contains(&"back to Safari".into()));
            b.desk.presses.set(u32::from(goes_on));
            b.end.send(Phase::Done("It is bold.".into())).unwrap();
            b.until("the answer", |b| b.status() == "It is bold.");
            assert_eq!(b.app.bar_is_open.get(), !goes_on);
        }
        // Somebody is just writing the next thing. Their keys must not go into the app.
        let b = Bench::known("aside-writes");
        b.send("make it bold");
        b.until("it runs", |b| b.seen().len() == 1);
        b.app.bar_window.set_words("and al".into());
        b.end.send(Phase::Reading("Safari".into())).unwrap();
        b.until("it waits", |b| b.app.model.borrow().activity().phase == Phase::Paused);
        assert!(b.app.bar_is_open.get());
        b.app.bar_window.set_words("and also red".into());
        b.app.submit(false);
        b.until("it goes on", |b| !b.app.bar_is_open.get() && b.app.model.borrow().arbiter.current().is_none());
        assert_eq!(b.seen()[1], ("add", "and also red".to_string()));
    }

    /// Helios' own window may stand open in the background all day.
    #[test]
    fn the_keyboard_goes_back_although_a_window_of_helios_is_open() {
        let b = Bench::known("back");
        assert_eq!(b.open(), ["main"]);
        for sent in [false, true] {
            b.app.open_bar();
            b.desk.take_log();
            if sent {
                b.app.bar_window.set_words("Make a folder".into());
                b.app.submit(false);
            }
            b.app.close_bar(false);
            assert!(b.desk.take_log().contains(&"back to Safari".into()), "sent: {sent}");
        }
        *b.front.0.lock().unwrap() = other("Helios", std::process::id());
        b.app.open_bar();
        b.desk.take_log();
        b.app.close_bar(false);
        assert!(!b.desk.take_log().iter().any(|line| line.starts_with("back")), "it came from Helios itself");
    }

    /// The owner asked for the browser. It came, and the app from before was pushed over it again.
    #[test]
    fn what_helios_has_brought_to_the_front_stays_there() {
        for (name, phase) in [("stays-works", Phase::Reading("Brave Browser".into())), ("stays-opened", Phase::Done("It is open.".into()))] {
            let b = Bench::known(name);
            b.send("open the browser");
            b.until("it runs", |b| b.seen().len() == 1);
            *b.front.0.lock().unwrap() = other("Brave Browser", 12);
            b.desk.take_log();
            let works = matches!(phase, Phase::Reading(_));
            b.end.send(phase.clone()).unwrap();
            b.until("the phase", |b| b.app.model.borrow().activity().phase == phase);
            if works {
                b.until("it steps aside", |b| !b.app.bar_is_open.get());
            } else {
                b.app.close_bar(false);
            }
            assert!(!b.desk.take_log().iter().any(|line| line.starts_with("back")), "{name}");
        }
    }

    /// The status display appears a moment after the app that Helios has opened.
    #[test]
    fn the_bar_does_not_come_over_an_app_that_was_just_opened() {
        let b = Bench::known("no-return");
        b.app.open_bar();
        b.until("the bar is there", |b| b.desk.take_log().contains(&"come forward".into()));
        b.app.bar_window.window().dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
        b.app.bar_window.set_words("open the browser".into());
        b.app.submit(false);
        *b.front.0.lock().unwrap() = other("Brave Browser", 12);
        b.desk.take_log();
        b.app.bring_back("bar", Some(7));
        assert!(!b.desk.take_log().contains(&"come forward".into()));
    }

    /// Without this the bar would stand there and the typing would go somewhere else.
    #[test]
    fn the_bar_floats_and_gets_the_keyboard() {
        let b = Bench::known("floats");
        b.desk.take_log();
        b.app.open_bar();
        assert_eq!(b.desk.take_log(), ["float", "come forward"]);
        b.app.bar_window.window().dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
        b.app.type_into_bar("hi");
        assert_eq!(b.app.bar_window.get_words(), "hi");
    }

    /// A click on Pause makes Helios the app in front. The user wants to go on where they were.
    #[test]
    fn buttons_of_the_status_display_keep_nothing() {
        let b = Bench::known("buttons");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        *b.front.0.lock().unwrap() = other("Mail", 9);
        b.desk.tell(DeskNews::AppChanged);
        *b.front.0.lock().unwrap() = other("Helios", std::process::id());
        b.desk.tell(DeskNews::AppChanged);
        for press in [StatusWindow::invoke_pause, StatusWindow::invoke_resume] {
            b.desk.take_log();
            press(&b.app.status);
            assert!(b.desk.take_log().contains(&"back to Mail".into()), "the one the user was in last");
        }
    }

    /// The answer stays, and one press sets the search up.
    #[test]
    fn an_answer_without_search_offers_to_install_it() {
        let b = Bench::known("search");
        let search = b.app.search.clone().unwrap();
        b.ask("what is the weather?", false);
        b.until("it runs", |b| b.seen().len() == 1);
        assert_eq!(search.search("weather", &|| false).unwrap_err().code, ErrorCode::SearchNotInstalled);
        b.end.send(Phase::Done("Probably sunny.".into())).unwrap();
        b.until("the offer", |b| b.app.status.get_button() == "Install web search");
        assert_eq!(b.app.status_words(), "Probably sunny.");
        b.app.act();
        assert!(b.open().contains(&"settings"));
        // Nothing can be fetched in a test, and the page says so.
        b.until("the reason", |b| b.app.windows.borrow().settings.as_ref().unwrap().get_search_problem().contains("internet"));
        assert_eq!(b.app.windows.borrow().settings.as_ref().unwrap().get_search(), SearchState::Away);
        b.ask("thanks", false);
        b.until("the next", |b| b.seen().len() == 2);
        b.end.send(Phase::Done("Gladly.".into())).unwrap();
        b.until("its end", |b| b.app.status_words() == "Gladly.");
        assert_eq!(b.app.status.get_button(), "");
    }

    /// While a dialog is open, Escape belongs to it, and nothing goes on behind the user's back.
    #[test]
    fn every_dialog_holds_the_task() {
        let b = Bench::known("dialog");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        let held = |b: &Bench| b.app.model.borrow().arbiter.current().is_some();
        let during = b.app.ask(|_| (held(&b), b.shortcuts.has(Keys { code: keys::ESCAPE, modifiers: 0 })));
        assert_eq!((during, held(&b)), ((true, false), false));
        b.app.open_bar();
        b.app.ask(|_| ());
        assert!(held(&b), "the bar is still open");
        b.app.close_bar(false);
        assert!(!held(&b));
    }

    #[test]
    fn the_task_stays_held_from_the_bar_to_the_question() {
        let b = Bench::known("held");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        b.app.open_bar();
        let was_free = Arc::new(Mutex::new(false));
        let seen = was_free.clone();
        b.app.model.borrow().arbiter.on_change(move |hold| *seen.lock().unwrap() |= hold.is_none());
        b.desk.answers.borrow_mut().push(true);
        assert!(b.desk.tell(DeskNews::Quit) && !b.app.bar_is_open.get());
        assert!(!*was_free.lock().unwrap());
    }

    #[test]
    fn a_window_in_the_dock_is_left_to_the_system() {
        let b = Bench::known("dock");
        assert!(!b.desk.tell(DeskNews::Reopened), "the system brings it back");
    }

    #[test]
    fn single_apps_are_enough_for_whoever_wants_that() {
        let b = Bench::new("single", false, true);
        let control = |b: &Bench| b.app.windows.borrow().welcome.as_ref().unwrap().get_control();
        b.permissions.allow("notes");
        b.desk.tell(DeskNews::CameToFront);
        assert!(!control(&b).good, "all apps were wanted");
        b.app.windows.borrow().welcome.as_ref().unwrap().invoke_choose(false);
        assert!(control(&b).good && control(&b).button.is_empty());
        b.permissions.set(|granted| granted.all = true);
        b.desk.tell(DeskNews::CameToFront);
        assert!(!control(&b).good, "more than wanted is not what was wanted");
    }

    #[test]
    fn says_what_is_missing_without_a_model() {
        let b = Bench::new("no-model", true, false);
        b.ask("Make a folder", false);
        assert_eq!(b.status(), "Choose a model first.");
    }

    #[test]
    fn adds_to_the_running_task_or_waits() {
        let b = Bench::known("adds");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        b.ask("the blue one", false);
        b.ask("then this", true);
        assert_eq!(b.seen(), [("run", "first".into()), ("add", "the blue one".into())]);
        b.end.send(Phase::Done(String::new())).unwrap();
        b.until("the next one", |b| b.seen().last() == Some(&("run", "then this".into())));
    }

    /// Clicking somewhere else closes the bar, and what was typed is still there the next time.
    #[test]
    fn closes_when_the_user_goes_elsewhere() {
        let b = Bench::known("elsewhere");
        b.app.open_bar();
        b.app.bar_window.set_words("half a thought".into());
        b.desk.take_log();
        b.desk.keyboard.set(false);
        b.desk.tell(DeskNews::KeyboardMoved);
        b.until("closed", |b| !b.app.bar_is_open.get());
        assert!(!b.desk.take_log().iter().any(|line| line.starts_with("back to")), "the user has chosen another app already");
        b.app.open_bar();
        assert_eq!(b.app.bar_window.get_words(), "half a thought");
    }

    #[test]
    fn stays_while_a_file_is_chosen() {
        let b = Bench::known("file");
        let file = b.folder.join("note.txt");
        std::fs::write(&file, "hello").unwrap();
        *b.desk.files.borrow_mut() = vec![file];
        b.app.open_bar();
        b.app.choose_files();
        b.turn();
        assert!(b.app.bar_is_open.get());
        b.app.bar_window.set_words("read this".into());
        b.app.submit(false);
        b.until("it runs", |b| !b.seen().is_empty());
        assert_eq!(b.worker.seen.lock().unwrap()[0].1.attachments.len(), 1);
    }

    #[test]
    fn bottom_left_corner_opens_the_bar() {
        let b = Bench::known("corner");
        assert!(b.desk.take_log().contains(&"watch mouse true".into()));
        // Off unless somebody wants it.
        b.app.show_settings();
        b.app.windows.borrow().settings.as_ref().unwrap().clone_strong().invoke_set_corner(true);
        let throw = |x| {
            for at in [Point::new(500.0, 400.0), Point::new(x, 799.0)] {
                b.desk.tell(DeskNews::Mouse { at, dragging: false });
            }
            b.turn();
        };
        throw(999.0);
        assert!(!b.app.bar_is_open.get(), "the other one is for voice");
        throw(0.0);
        b.until("open", |b| b.app.bar_is_open.get());
        b.app.close_bar(false);
        b.app.show_settings();
        let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
        settings.invoke_set_corner(false);
        assert!(!b.desk.take_log().contains(&"watch mouse false".into()), "the other corner still needs it");
        throw(0.0);
        assert!(!b.app.bar_is_open.get());
        settings.invoke_set_voice_corner(false);
        assert!(b.desk.take_log().contains(&"watch mouse false".into()) && !b.app.settings.get(&HOT_CORNERS));
    }

    #[test]
    fn a_new_shortcut_is_recorded_only_in_the_settings() {
        let b = Bench::known("record");
        let row = |b: &Bench| slint::Model::row_data(&b.app.windows.borrow().settings.as_ref().unwrap().get_keys(), 0).unwrap();
        b.app.show_settings();
        assert!(!b.desk.tell(DeskNews::Key(SUMMON)), "nobody asked for a key");
        b.app.start_recording(0);
        assert!(!b.shortcuts.has(SUMMON), "the present one can be pressed too");
        b.desk.keyboard.set(false);
        assert!(!b.desk.tell(DeskNews::Key(SUMMON)), "typed in another window");
        b.desk.keyboard.set(true);
        assert!(b.desk.tell(DeskNews::Key(Keys { code: 0, modifiers: 0 })) && row(&b).listening && row(&b).problem.starts_with("Use "));
        let taken = Keys { code: 5, modifiers: 8 };
        b.shortcuts.taken.borrow_mut().insert(taken);
        assert!(b.desk.tell(DeskNews::Key(taken)) && row(&b).problem == "Another app already uses key 5." && b.shortcuts.has(SUMMON));
        b.app.start_recording(0);
        let pause = Keys { code: 35, modifiers: 12 };
        assert!(b.desk.tell(DeskNews::Key(pause)) && row(&b).problem == "Helios already uses key 35 for something else.");
        b.app.start_recording(0);
        let new = Keys { code: 6, modifiers: 8 };
        assert!(b.desk.tell(DeskNews::Key(new)) && b.shortcuts.has(new) && !b.shortcuts.has(SUMMON));
        assert!(row(&b).problem.is_empty() && !row(&b).listening);
        b.app.start_recording(0);
        assert!(b.desk.tell(DeskNews::Key(Keys { code: keys::ESCAPE, modifiers: 0 })) && !row(&b).listening && b.shortcuts.has(new), "Escape leaves it");
        b.app.start_recording(0);
        b.desk.keyboard.set(false);
        b.desk.tell(DeskNews::KeyboardMoved);
        assert!(!row(&b).listening && b.shortcuts.has(new) && b.shortcuts.has(pause), "they work again");
    }

    #[test]
    fn quitting_during_a_task_asks() {
        let b = Bench::known("quit");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        b.desk.take_log();
        b.desk.answers.borrow_mut().push(false);
        assert!(!b.desk.tell(DeskNews::Quit));
        assert!(b.desk.take_log().contains(&"Helios is still working. Quit anyway?".into()));
        assert!(b.app.model.borrow().is_running() && b.app.model.borrow().arbiter.current().is_none(), "it goes on");
        b.desk.answers.borrow_mut().push(true);
        assert!(b.desk.tell(DeskNews::Quit) && b.app.model.borrow().arbiter.stops() == 1);
        assert!(Bench::known("quit-idle").desk.tell(DeskNews::Quit), "nothing to ask");
    }

    #[test]
    fn opening_the_app_again_shows_its_window() {
        let b = Bench::known("again");
        b.app.settings.set(&KEEP_IN_MENU_BAR, &true).unwrap();
        b.desk.take_log();
        b.app.closed("main");
        assert_eq!((b.desk.take_log(), b.open()), (vec!["dock false".to_string()], vec![]));
        b.desk.tell(DeskNews::Reopened);
        assert_eq!((b.desk.take_log().first().map(String::as_str), b.open()), (Some("dock true"), vec!["main"]));
    }

    #[test]
    fn chosen_apps_appear_and_become_allowed() {
        let b = Bench::known("apps");
        *b.desk.files.borrow_mut() = vec!["/Applications/Notes.app".into()];
        b.app.add_app();
        let row = |b: &Bench| slint::Model::row_data(&b.app.windows.borrow().main.as_ref().unwrap().get_apps(), 0).unwrap();
        assert!(row(&b).name == "Notes" && row(&b).waiting && !row(&b).allowed);
        assert_eq!(b.permissions.log(), ["ask Control notes", "settings Control"]);
        b.permissions.allow("notes");
        b.desk.tell(DeskNews::CameToFront);
        assert!(row(&b).allowed);
    }

    /// The task hears at once how long the way takes. A pause and a stop give the pointer back to the user, without the ring.
    #[test]
    fn a_task_leads_the_cursor() {
        let b = Bench::known("leads");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        let (cursor, button) = (b.app.model.borrow().given().cursor, Rect::new(300.0, 200.0, 80.0, 20.0));
        let to = Point::new(340.0, 210.0);
        let go = || {
            let cursor = cursor.clone();
            let way = std::thread::spawn(move || cursor.lead(to, button));
            b.until("it has heard", |_| way.is_finished());
            way.join().unwrap()
        };
        assert!(go() > tunables::GLIDE_SHORTEST);
        b.desk.mouse_at.set(to); // the task has moved it
        b.until("arrived", |b| b.app.cursor() == Some(to) && !b.app.guide.borrow().is_travelling());
        b.desk.mouse_at.set(Point::new(350.0, 220.0));
        b.until("it stays with the pointer", |b| b.app.cursor() == Some(Point::new(350.0, 220.0)));
        b.app.command(Command::Pause);
        b.until("the pointer is the user's", |b| b.app.cursor().is_none());
        go();
        cursor.show(Cursor::Thinking);
        b.turn();
        assert_eq!(b.app.cursor(), None, "a task that has not noticed the pause");
        b.app.command(Command::Resume);
        b.until("it goes on", |b| b.app.model.borrow().activity().phase != Phase::Paused);
        go();
        assert!(b.app.cursor().is_some());
        b.app.command(Command::Stop);
        b.until("it is gone", |b| b.app.cursor().is_none());
        b.end.send(Phase::Stopped).unwrap();
        b.until("it has ended", |b| !b.app.model.borrow().is_running());
        assert_eq!(b.app.cursor(), None);
    }

    /// Nobody switches it on without having read what it does.
    #[test]
    fn filling_in_logins_takes_an_agreement_and_a_shortcut_that_is_one() {
        let b = Bench::known("fills-logins");
        b.app.show_settings();
        let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
        assert!(!settings.get_fills_logins(), "off until the user says so");
        b.desk.answers.borrow_mut().push(false);
        settings.invoke_set_fills_logins(true);
        assert!(!b.app.settings.get(&FILLS_LOGINS) && !settings.get_fills_logins());
        b.desk.answers.borrow_mut().push(true);
        settings.invoke_set_fills_logins(true);
        assert!(b.app.settings.get(&FILLS_LOGINS) && settings.get_fills_logins());
        settings.invoke_set_login_keys(" Cmd+Shift+P ".into());
        assert_eq!((b.app.settings.get(&LOGIN_KEYS).as_str(), settings.get_login_keys_problem().as_str()), ("cmd+shift+p", ""));
        for wrong in ["p", "return", "nonsense", "cmd+"] {
            settings.invoke_set_login_keys(wrong.into());
            assert!(b.app.settings.get(&LOGIN_KEYS) == "cmd+shift+p" && !settings.get_login_keys_problem().is_empty(), "{wrong}");
        }
        settings.invoke_set_login_keys("".into());
        assert_eq!((b.app.settings.get(&LOGIN_KEYS).as_str(), settings.get_login_keys_problem().as_str()), ("", ""), "the usual one");
        settings.invoke_set_fills_logins(false);
        assert!(!b.app.settings.get(&FILLS_LOGINS), "off needs no question");
    }

    #[test]
    fn the_pointer_can_be_told_to_stay() {
        let b = Bench::known("goes-along");
        b.app.show_settings();
        let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
        assert!(settings.get_goes_along(), "until the user says no");
        settings.invoke_set_goes_along(false);
        b.app.refresh_settings();
        assert!(!b.app.settings.get(&POINTER_GOES_ALONG) && !settings.get_goes_along());
    }

    #[test]
    fn everything_stands_above_the_dock() {
        let area = Rect::new(0.0, 25.0, 1000.0, 700.0);
        let dock = |x: f64, y: f64, width: f64, height: f64| Some(Rect::new(x, y, width, height));
        assert_eq!(above(area, None), 725.0);
        assert_eq!(above(area, dock(200.0, 640.0, 600.0, 80.0)), 640.0);
        assert_eq!(above(area, dock(200.0, 700.0, 600.0, 80.0)), 700.0, "it is just sliding in");
        for (what, dock) in [
            ("hidden", dock(200.0, 800.0, 600.0, 80.0)),
            ("at the side", dock(0.0, 100.0, 80.0, 500.0)),
            ("on another display", dock(1200.0, 640.0, 600.0, 80.0)),
        ] {
            assert_eq!(above(area, dock), 725.0, "{what}");
        }
    }

    /// The owner opened the bar, and what they typed went somewhere else.
    #[test]
    fn the_bar_gets_the_keyboard_even_if_macos_refuses_at_first() {
        let b = Bench::known("keyboard");
        b.desk.keyboard.set(false);
        b.desk.refuses.set(3);
        b.app.open_bar();
        b.until("it has the keyboard", |b| b.desk.has_keyboard(&b.app.bar_window.window().window_handle()));
        assert_eq!(b.desk.refuses.get(), 0);
        // Whoever goes to another app meanwhile is left alone.
        b.app.close_bar(false);
        b.desk.keyboard.set(false);
        b.desk.refuses.set(1000);
        b.app.open_bar();
        b.until("it tries", |b| b.desk.refuses.get() < 999);
        b.app.close_bar(false);
        let left = b.desk.refuses.get();
        let end = std::time::Instant::now() + KEYBOARD_EVERY * 4;
        b.until("some time later", |_| std::time::Instant::now() > end);
        assert_eq!(b.desk.refuses.get(), left);
    }

    /// The owner had to wait until the message went away by itself.
    #[test]
    fn a_message_can_be_put_away() {
        let b = Bench::known("dismiss");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        b.app.status.invoke_dismiss();
        assert!(b.app.status.window().is_visible(), "not while something is going on");
        b.app.status.set_open(true);
        b.end.send(Phase::Done("There are 3 files.".into())).unwrap();
        b.until("done", |b| b.status() == "There are 3 files.");
        b.app.status.invoke_dismiss();
        assert!(!b.app.status.window().is_visible() && !b.app.status.get_open(), "the steps are folded in again for the next time");
        assert!(tunables::STOPPED_SHOWN < tunables::ANSWER_SHOWN, "there is nothing to read");
    }

    /// Seen by the owner: after a long answer the next short line stood in a card as tall as that answer.
    #[test]
    fn a_card_is_only_as_tall_as_what_is_in_it() {
        use helios_screens::{Glow, Line};
        let b = Bench::known("tall");
        let (status, bar, card, update) = (&b.app.status, &b.app.bar_window, &b.app.card_window, UpdateWindow::new().unwrap());
        let tall = |window: &slint::Window| {
            // Only what the toolkit does by itself. A turn of the app would put its own words there.
            for _ in 0..3 {
                window.take_snapshot().unwrap(); // what is drawn for the first time is there only then
                slint::platform::update_timers_and_animations();
            }
            window.size().to_logical(window.scale_factor()).height
        };
        let long = "Each of the 14 invoices names a customer, an amount and a date. ".repeat(6);
        status.show().unwrap();
        status.set_now(Line { words: "Reading Safari".into(), glow: Glow::Working });
        let short = tall(status.window());
        for is_long in [true, false] {
            status.set_now(Line { words: long.clone().into(), glow: Glow::Done });
            status.set_long(is_long);
            let now = tall(status.window());
            assert!(now > short + 40.0, "it grows with a long one: {short} {now} {is_long}");
            status.set_long(false);
            status.set_now(Line { words: "Reading Safari".into(), glow: Glow::Working });
            assert_eq!(tall(status.window()), short, "and is as small as before with a short one");
        }
        bar.show().unwrap();
        let empty = tall(bar.window());
        bar.set_words(long.clone().into());
        assert!(tall(bar.window()) > empty);
        bar.set_words("".into());
        assert_eq!(tall(bar.window()), empty);
        card.show().unwrap();
        let none = tall(card.window());
        card.set_reason(long.clone().into());
        assert!(tall(card.window()) > none);
        card.set_reason("".into());
        assert_eq!(tall(card.window()), none);
        update.show().unwrap();
        let none = tall(update.window());
        update.set_note(long.into());
        assert!(tall(update.window()) > none);
        update.set_note("".into());
        assert_eq!(tall(update.window()), none);
    }

    /// After a stop the cursor stands still until the user starts or continues something.
    #[test]
    fn stop_freezes_the_cursor() {
        let b = Bench::known("freeze");
        b.ask("first", false);
        b.until("it runs", |b| b.seen().len() == 1);
        let freezer = b.app.guide.borrow().freezer();
        assert!(!freezer.is_frozen());
        b.app.command(Command::Stop);
        b.until("frozen", |_| freezer.is_frozen());
        b.ask("second", false);
        assert!(freezer.is_frozen(), "the first one is still ending");
        b.end.send(Phase::Stopped).unwrap();
        b.until("the second one runs", |b| b.seen().len() == 2);
        b.until("it may move again", |_| !freezer.is_frozen());
    }
}
