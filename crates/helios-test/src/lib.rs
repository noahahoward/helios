//! Stand-ins for the operating system. Only tests use them.
#![forbid(unsafe_code)]
mod camera;
#[cfg(unix)]
mod engine;
mod feed;
mod hear;
mod input;
#[cfg(unix)]
mod outside;
mod screen;
mod voice;

pub use camera::FakeCamera;
#[cfg(unix)]
pub use engine::ScriptedEngine;
pub use feed::FakeFeed;
pub use hear::FakeHears;
use helios_core::{ErrorCode, Problem, Result, settings::Keys};
use helios_platform::{
    Allowed, Answer, App, AppId, Apps, Away, Choice, Cursor, Desk, DeskNews, Display, Displays, Overlay, Permission, Permissions, Point, Rect, SessionNews,
    Shortcut, Shortcuts, SystemPage,
};
pub use input::FakeInput;
#[cfg(unix)]
pub use outside::{FakeSecrets, ScriptedServer};
use raw_window_handle::HasWindowHandle;
pub use screen::{FakeScreen, Other, World, control};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};
pub use voice::FakeVoice;

type Pressed = Arc<dyn Fn(bool) + Send + Sync>;

/// The system's list of shortcuts. Like the real one it gives a key only once.
#[derive(Clone, Default)]
pub struct FakeShortcuts {
    active: Rc<RefCell<HashMap<Shortcut, (Keys, Pressed)>>>,
    /// Keys that belong to other apps.
    pub taken: Rc<RefCell<HashSet<Keys>>>,
    /// Another app takes every key the moment Helios gives it back.
    pub grabs: Rc<RefCell<bool>>,
}

impl FakeShortcuts {
    pub fn has(&self, keys: Keys) -> bool {
        self.active.borrow().values().any(|(mine, _)| *mine == keys)
    }

    pub fn press(&self, keys: Keys) {
        self.turn(keys, true);
        self.turn(keys, false);
    }
    /// The key goes down, or comes up again.
    fn turn(&self, keys: Keys, down: bool) {
        let found: Vec<_> = self.active.borrow().values().filter(|(mine, _)| *mine == keys).map(|(_, pressed)| pressed.clone()).collect();
        for pressed in found {
            pressed(down);
        }
    }
}

impl Shortcuts for FakeShortcuts {
    fn take(&mut self, which: Shortcut, keys: Keys, pressed: Pressed) -> Result<()> {
        if self.taken.borrow().contains(&keys) || self.has(keys) {
            return Err(Problem::about(ErrorCode::ShortcutTaken, self.label(keys)));
        }
        self.active.borrow_mut().insert(which, (keys, pressed));
        Ok(())
    }

    fn give(&mut self, which: Shortcut) {
        let given = self.active.borrow_mut().remove(&which);
        if let Some((keys, _)) = given
            && *self.grabs.borrow()
        {
            self.taken.borrow_mut().insert(keys);
        }
    }

    fn label(&self, keys: Keys) -> String {
        format!("key {}", keys.code)
    }
}

#[derive(Default)]
pub struct Granted {
    pub all: bool,
    pub screen: bool,
    pub apps: Vec<String>,
    pub microphone: bool,
    pub dictation: bool,
    pub camera: bool,
    /// What else has been allowed, what has been refused, and the folders whose question is open.
    pub yes: Vec<Permission>,
    pub no: Vec<Permission>,
    pub looking: Vec<Permission>,
    /// A system that does not see before a new start that it was made to forget.
    pub keeps_after_reset: bool,
    /// Where the user's folders are. None: no file lies in one the system asks about.
    pub home: Option<std::path::PathBuf>,
    log: Vec<String>,
}

/// What the user has allowed in the system's settings, and what Helios asked for.
#[derive(Clone, Default)]
pub struct FakePermissions(Arc<Mutex<Granted>>);

impl FakePermissions {
    pub fn set(&self, change: impl FnOnce(&mut Granted)) {
        change(&mut self.0.lock().unwrap());
    }
    pub fn allow(&self, app: &str) {
        self.set(|granted| granted.apps.push(app.into()));
    }
    pub fn log(&self) -> Vec<String> {
        self.0.lock().unwrap().log.clone()
    }
    /// The user answers a question of the system.
    pub fn reply(&self, what: Permission, yes: bool) {
        self.set(|granted| {
            forget(granted, what);
            match what {
                _ if !yes => granted.no.push(what),
                Permission::Control => granted.all = true,
                Permission::Screen => granted.screen = true,
                Permission::Hearing => granted.microphone = true,
                Permission::Speech => granted.dictation = true,
                Permission::Camera => granted.camera = true,
                what => granted.yes.push(what),
            }
        });
    }
}

fn forget(granted: &mut Granted, what: Permission) {
    granted.yes.retain(|one| *one != what);
    granted.no.retain(|one| *one != what);
    granted.looking.retain(|one| *one != what);
    match what {
        Permission::Control => (granted.all, granted.apps) = (false, vec![]),
        Permission::Screen => granted.screen = false,
        Permission::Hearing => granted.microphone = false,
        Permission::Speech => granted.dictation = false,
        Permission::Camera => granted.camera = false,
        _ => {}
    }
}

impl Permissions for FakePermissions {
    fn state(&self, what: Permission) -> Allowed {
        let granted = self.0.lock().unwrap();
        match what {
            Permission::Control if granted.all => Allowed::All,
            Permission::Control if !granted.apps.is_empty() => Allowed::Some,
            Permission::Screen if granted.screen => Allowed::All,
            Permission::Microphone if granted.microphone && granted.dictation => Allowed::All,
            Permission::Microphone if granted.microphone || granted.dictation => Allowed::Some,
            Permission::Hearing if granted.microphone => Allowed::All,
            Permission::Camera if granted.camera => Allowed::All,
            Permission::Speech if granted.dictation => Allowed::All,
            what if granted.yes.contains(&what) => Allowed::All,
            _ => Allowed::No,
        }
    }
    fn may_control(&self, app: &AppId) -> bool {
        let granted = self.0.lock().unwrap();
        granted.all || granted.apps.contains(&app.0)
    }
    fn ask(&self, what: Permission, app: Option<&AppId>) {
        let app = app.map(|app| format!(" {}", app.0)).unwrap_or_default();
        self.set(|granted| granted.log.push(format!("ask {what:?}{app}")));
        self.look_into(what);
    }
    fn open_settings(&self, what: Permission) {
        self.set(|granted| granted.log.push(format!("settings {what:?}")));
    }
    fn folder_of(&self, path: &std::path::Path) -> Option<Permission> {
        helios_platform::files::asks_for(self.0.lock().unwrap().home.as_deref()?, path)
    }
    fn answer(&self, what: Permission) -> Option<Answer> {
        if matches!(what, Permission::Control | Permission::Screen) {
            return None;
        }
        let is_yes = self.state(what) == Allowed::All;
        let granted = self.0.lock().unwrap();
        Some(match () {
            () if is_yes => Answer::Yes,
            () if granted.no.contains(&what) => Answer::No,
            () => Answer::NotAsked,
        })
    }
    fn look_into(&self, what: Permission) {
        if what.folder().is_some() {
            let is_decided = self.answer(what) != Some(Answer::NotAsked);
            self.set(|granted| {
                granted.log.push(format!("look {what:?}"));
                if !is_decided && !granted.looking.contains(&what) {
                    granted.looking.push(what);
                }
            });
        }
    }
    fn is_looking(&self, what: Permission) -> bool {
        self.0.lock().unwrap().looking.contains(&what)
    }
    fn reset(&self, what: Permission) -> bool {
        let can = what != Permission::Notifications;
        if can {
            self.set(|granted| {
                granted.log.push(format!("reset {what:?}"));
                if !granted.keeps_after_reset {
                    forget(granted, what);
                }
            });
        }
        can
    }
}

type Tell = Rc<dyn Fn(DeskNews) -> bool>;
type Then = Box<dyn FnOnce(bool)>;

/// A desktop without windows. Tests say what the user does and read what Helios did.
#[derive(Default)]
pub struct FakeDesk {
    tell: RefCell<Option<Tell>>,
    pub log: RefCell<Vec<String>>,
    /// Whether the window that is asked about has the keyboard.
    pub keyboard: Cell<bool>,
    /// So many times macOS does not let Helios come to the front.
    pub refuses: Cell<u32>,
    pub dock: Cell<Option<Rect>>,
    /// The user's next answers to questions.
    pub answers: RefCell<Vec<bool>>,
    pub files: RefCell<Vec<PathBuf>>,
    pub mouse_at: Cell<Point>,
    pub presses: Cell<u32>,
    /// The system has not finished launching Helios yet. `launched` says how it did.
    pub holds_launch: Cell<bool>,
    then: RefCell<Option<Then>>,
}

impl FakeDesk {
    pub fn launched(&self, at_login: bool) {
        let then = self.then.take().expect("somebody waits for the launch");
        then(at_login);
    }
    pub fn tell(&self, news: DeskNews) -> bool {
        let tell = self.tell.borrow().clone();
        tell.is_some_and(|tell| tell(news))
    }
    pub fn take_log(&self) -> Vec<String> {
        self.log.take()
    }
    fn note(&self, what: impl Into<String>) {
        self.log.borrow_mut().push(what.into());
    }
}

impl Desk for FakeDesk {
    fn listen(&self, tell: Rc<dyn Fn(DeskNews) -> bool>) {
        *self.tell.borrow_mut() = Some(tell);
    }
    fn watch_mouse(&self, on: bool) {
        self.note(format!("watch mouse {on}"));
    }
    fn mouse(&self) -> Point {
        self.mouse_at.get()
    }
    fn displays(&self) -> Displays {
        Displays(vec![Display { id: 1, bounds: Rect::new(0.0, 0.0, 1000.0, 800.0), scale: 2.0, name: String::new(), is_main: true }])
    }
    fn work_area(&self, _: u32) -> Option<Rect> {
        Some(Rect::new(0.0, 25.0, 1000.0, 700.0))
    }
    fn reduces_motion(&self) -> bool {
        false
    }
    fn user_presses(&self) -> u32 {
        self.presses.get()
    }
    fn is_ready(&self, _: &dyn HasWindowHandle) -> bool {
        true
    }
    fn sink(&self, _: &dyn HasWindowHandle) {
        self.note("sink");
    }
    fn float(&self, _: &dyn HasWindowHandle) {
        self.note("float");
    }
    fn hover(&self, _: &dyn HasWindowHandle) {
        self.note("hover");
    }
    fn touchable(&self, _: &dyn HasWindowHandle, on: bool) {
        self.note(format!("touchable {on}"));
    }
    fn dock(&self) -> Option<Rect> {
        self.dock.get()
    }
    fn come_forward(&self, _: &dyn HasWindowHandle) {
        self.note("come forward");
        if self.refuses.get() > 0 {
            return self.refuses.set(self.refuses.get() - 1);
        }
        self.keyboard.set(true);
    }
    fn has_keyboard(&self, _: &dyn HasWindowHandle) -> bool {
        self.keyboard.get()
    }
    fn step_back(&self, to: &App) {
        self.note(format!("back to {}", to.name));
    }
    fn when_launched(&self, then: Box<dyn FnOnce(bool)>) {
        if self.holds_launch.get() {
            *self.then.borrow_mut() = Some(then);
        } else {
            then(false);
        }
    }
    fn show_in_dock(&self, shown: bool) {
        self.note(format!("dock {shown}"));
    }
    /// Into the first folder of `files`.
    fn save_as(&self, name: &str) -> Option<PathBuf> {
        self.files.borrow().first().map(|folder| folder.join(name))
    }
    fn choose(&self, _: Choice) -> Vec<PathBuf> {
        self.tell(DeskNews::KeyboardMoved);
        self.files.take()
    }
    fn confirm(&self, question: &str, _: &str, _: &str) -> bool {
        self.note(question);
        self.answers.borrow_mut().pop().expect("nobody expected a question")
    }
    fn describe_app(&self, path: &Path) -> Option<(AppId, String)> {
        let name = path.file_stem()?.to_string_lossy();
        Some((AppId(name.to_lowercase()), name.into()))
    }
    fn copy(&self, text: &str) {
        self.note(format!("copy {text}"));
    }
    fn browse(&self, address: &str) {
        self.note(address);
    }
    fn restart(&self) -> bool {
        self.log.borrow_mut().push("restart".into());
        true
    }
    fn open_page(&self, page: SystemPage) {
        self.note(format!("page {page:?}"));
    }
    fn chime(&self) {
        self.note("chime");
    }
    fn tap(&self, _: helios_platform::Tap) {
        self.note("tap");
    }
    fn show_about(&self) {}
    fn show_licences(&self) {}
    fn opens_at_login(&self) -> bool {
        false
    }
    fn open_at_login(&self, _: bool) -> Result<()> {
        Err(Problem::new(ErrorCode::Unsupported))
    }
}

/// One app is in front and nothing else runs.
pub struct FakeApps(pub Mutex<App>);

impl Apps for FakeApps {
    fn front(&self) -> Option<App> {
        Some(self.0.lock().unwrap().clone())
    }
    fn running(&self) -> Vec<App> {
        vec![self.0.lock().unwrap().clone()]
    }
    fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
        vec![]
    }
    fn activate(&self, _: &App) -> Result<()> {
        Ok(())
    }
    fn open(&self, id: &AppId) -> Result<App> {
        Err(Problem::about(ErrorCode::AppNotFound, &id.0))
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn open_page(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn is_elevated(&self, _: &App) -> bool {
        false
    }
}

pub struct NoOverlay;
/// Plenty of memory and disk, on one Sunday morning.
pub struct FakeComputer;
impl helios_platform::Computer for FakeComputer {
    fn now(&self) -> helios_platform::Moment {
        helios_platform::Moment { year: 2026, month: 3, day: 1, weekday: 0, hour: 9, minute: 5 }
    }
    fn memory(&self) -> helios_platform::Memory {
        helios_platform::Memory { physical: 64 << 30, used: 0, graphics: 48 << 30 }
    }
    fn free_disk(&self, _: &std::path::Path) -> u64 {
        u64::MAX
    }
}
impl Overlay for NoOverlay {
    fn show(&mut self, _: Cursor) {}
    fn place(&mut self, _: Point) {}
    fn ring(&mut self, _: Option<Rect>) {}
    fn edges(&mut self, _: Option<u32>) {}
    fn with_pointer(&mut self, _: bool) {}
}

pub struct NoSession;
impl SessionNews for NoSession {
    fn listen(&mut self, _: Arc<dyn Fn(Away, bool) + Send + Sync>) {}
}
