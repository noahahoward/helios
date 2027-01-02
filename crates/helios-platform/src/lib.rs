//! helios-platform: what the shared code needs from a system. No implementation here.
#![forbid(unsafe_code)]
pub mod caller;
pub mod camera;
pub mod changes;
pub mod desk;
pub mod diary;
pub mod displays;
pub mod feed;
pub mod files;
pub mod film;
pub mod folders;
pub mod hear;
pub mod marks;
pub mod permissions;
pub mod picture;
pub mod table;
pub mod tree;
pub mod voice;
pub mod when;
pub mod window;

pub use camera::{CAMERA_PIXELS, Camera, CameraDevice};
pub use desk::{Choice, Desk, DeskNews, SystemPage, Tap};
pub use displays::{Display, Displays, edge_strips, from_bottom_left};
pub use feed::Feed;
pub use film::{Films, Reel};
pub use hear::{Hearing, Hears};
pub use helios_core::{Point, Problem, Rect, Result, session::Away, settings::Keys};
pub use permissions::{Announced, QUIET};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
pub use voice::{By, Clip, Device, Listener, Mic, Sound, Speaker, Words};
/// Bundle identifier on the Mac, program path or package name on Windows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppId(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct App {
    pub pid: u32,
    pub id: AppId,
    pub name: String,
}
/// One item of a menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuCommand {
    /// From the title in the bar down to the item.
    pub path: Vec<String>,
    /// As a person would press it, such as "cmd+shift+k". Empty if there is none.
    pub keys: String,
    pub is_enabled: bool,
    /// It has a tick, so it is on.
    pub is_on: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub struct WindowRef {
    pub number: u64,
    pub title: String,
    pub frame: Rect,
    pub is_dialog: bool,
}
/// Tells one window from every other for as long as Helios runs, also from one of the same name at the same place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowMark(pub u64);

impl WindowMark {
    /// For windows of which nobody knows which they are, or how many. No reader gives it to a window.
    pub const UNLISTED: Self = Self(0);
}
#[derive(Debug, Clone, PartialEq)]
pub struct WindowThere {
    pub mark: WindowMark,
    pub window: WindowRef,
    /// Where it is, or whether it asks something, could not be read. Then only the mark counts.
    pub is_unsure: bool,
}
pub use helios_actions::{Role, vaults};

/// Whether a password vault is open in one of an app's windows. Only `No` lets a picture show the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Vault {
    #[default]
    No,
    /// In a window that is not the one in front, or in a frame of a page. What is in front can be read, without that frame.
    NoPicture,
    InFront,
    /// Not everything could be asked.
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Disabled,
    Focused,
    Selected,
    On,
    Off,
    Mixed,
    Expanded,
    Collapsed,
}
/// A control of the running system. Only the system crate that made it can look inside.
pub trait NativeElement: Send + Sync {
    fn as_any(&self) -> &dyn std::any::Any;
}
#[derive(Clone)]
pub struct Element {
    pub role: Role,
    pub label: String,
    /// Everything else it is called, and the words on its face. The rules look at all of them.
    pub names: Vec<String>,
    pub value: Option<String>,
    pub frame: Rect,
    pub visible: Option<Rect>,
    pub states: Vec<State>,
    pub actions: Vec<Action>,
    pub identifier: Option<String>,
    pub depth: u16,
    pub hidden_rows: u32,
    /// A field for searching.
    pub is_search: bool,
    /// It belongs to a web page and not to the app around it.
    pub in_page: bool,
    /// The address of that page. Empty if there is none, or if nobody knows.
    pub page: String,
    /// Whether `in_page` and `around` could be found out. If not, the rules ask.
    pub is_sure: bool,
    /// Kinds and names of what is around it, from the window inwards.
    pub around: String,
    /// The file it stands for, as the system says and not as it is written there.
    pub file: Option<PathBuf>,
    /// Where a link leads. Empty if it is none, or if nobody knows.
    pub leads_to: String,
    pub native: Arc<dyn NativeElement>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Press,
    Open,
    ShowMenu,
    Pick,
    Cancel,
    ScrollPageUp,
    ScrollPageDown,
}
#[derive(Clone)]
pub struct Tree {
    pub app: App,
    pub window: Option<WindowRef>,
    pub menu: Vec<String>,
    pub elements: Vec<Element>,
    /// Empty if there is one whose name nobody can find out.
    pub default_button: Option<String>,
    /// A menu is open. It takes every key, and its items are among the controls.
    pub menu_is_open: bool,
    pub truncated: bool,
    /// Something of it was not listed because it is not on the screen: scrolled away, or rows that are out of sight. Not seeing a
    /// thing then is no proof that it is not there.
    pub skipped: bool,
    /// Whether it is a dialog, or whether a menu is open, could not be found out. The rules have to ask.
    pub is_unsure: bool,
    /// A vault in a frame of a page was left out. No picture may show this window.
    pub has_vault: bool,
    /// The other windows of the app. `window` and everything above is about the active one alone, so that nothing which is judged by it can be about another.
    pub beside: Vec<Beside>,
}
/// How much is known of a window beside the active one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shown {
    /// Its controls are listed.
    #[default]
    Read,
    /// It can be seen, and there was no room or time left to read it.
    Unread,
    /// Minimised or put away: it is only named.
    PutAway,
    /// A vault, a sign-in or a window that wants to be left alone, or one of which nobody can tell. Nothing of it is known here, not even its title.
    Closed,
}
/// A window of the app that is not the active one, with what the rules need to know about what is in it.
#[derive(Clone)]
pub struct Beside {
    pub mark: WindowMark,
    pub window: WindowRef,
    pub shown: Shown,
    pub elements: Vec<Element>,
    /// See `Tree`.
    pub default_button: Option<String>,
    pub truncated: bool,
    pub skipped: bool,
    pub is_unsure: bool,
    pub has_vault: bool,
}
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub visited: u32,
    pub listed: u32,
    pub depth: u16,
    pub children: u32,
    pub total: Duration,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Recheck {
    Same,
    Moved(Rect),
    Changed,
    Gone,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Flag(bool),
    Number(f64),
}
pub trait ScreenReader: Send + Sync {
    fn read(&self, app: &App, limits: Limits) -> Result<Tree>;
    /// The file that is shown in the window in front of this app, if it is one of the user's disk. None if the app does not say.
    fn document(&self, _app: &App) -> Option<std::path::PathBuf> {
        None
    }
    /// How many windows it has open. None if it does not say.
    fn windows(&self, _app: &App) -> Option<usize> {
        None
    }
    /// Whether the app answers questions at all. One that hangs does not, and takes no clicks and keys either. The system has a sign of its own for that, but
    /// tells it to nobody. Takes a quarter of a second at most.
    fn answers(&self, _app: &App) -> bool {
        true
    }
    /// All the text of the web page that is shown in front in this app, also what is not in sight: a line for each line, headlines with "#" before
    /// them, and the cells of a table with " | " between them. None if there is no page.
    fn page_text(&self, _app: &App) -> Result<Option<String>> {
        Ok(None)
    }
    fn recheck(&self, element: &Element) -> Recheck;
    /// How this control is now, with its value and states. None if it is gone.
    fn look_again(&self, element: &Element) -> Option<Element>;
    /// All that stands in this field, as it is: `Element::value` is one cut line, which nobody may ever write back. None for a password
    /// field, for what is no field, and whenever it could not be read whole.
    fn whole_text(&self, _element: &Element) -> Option<String> {
        None
    }
    fn perform(&self, element: &Element, action: Action) -> Result<()>;
    fn set(&self, element: &Element, value: Value) -> Result<()>;
    /// Everything the menu bar of this app offers, without opening a menu. That is what the app can do, in its own words.
    fn menu_list(&self, _app: &App) -> Result<Vec<MenuCommand>> {
        Ok(vec![])
    }
    /// What is in the window of this app with this title, or one that begins with it and a dash, also if it is a small one beside the others. None if there is none, or if it wants to be left
    /// alone.
    fn window_named(&self, _app: &App, _title: &str) -> Option<Vec<Element>> {
        None
    }
    /// The item of the menu bar with this path, whether the menu is open or not. None if there is none.
    fn menu_item(&self, app: &App, path: &[String]) -> Result<Option<Element>>;
    /// After a right click: remembers the menu that has opened there, so that `read` finds it. False if there is none.
    fn notice_menu(&self, app: &App, near: Point) -> bool;
    /// The control of this app that lies there.
    fn at(&self, app: &App, point: Point) -> Result<Option<Element>>;
    /// The same, and no guess: a browser may need a moment to look it up.
    fn at_surely(&self, app: &App, point: Point) -> Result<Option<Element>> {
        self.at(app, point)
    }
    /// The window that `read` has read last in this app. None if there was none.
    fn window_read(&self, app: &App) -> Option<WindowMark>;
    /// The window of this app that lies uppermost there, as it is now. A sheet belongs to its window. None if nobody knows.
    fn window_at(&self, app: &App, point: Point) -> Option<WindowThere>;
    /// Whether a window with this mark can still be told from others. One that the reader has let go gets a new mark when it is met again.
    fn knows_window(&self, _window: WindowMark) -> bool {
        true
    }
    /// Makes exactly this window the active one and brings it above the others. False if it is not there.
    fn raise_window(&self, _app: &App, _window: WindowMark) -> bool {
        false
    }
    /// Brings the window of this app that lies uppermost there in front of its other windows. False if there is none.
    fn raise(&self, _app: &App, _point: Point) -> bool {
        false
    }
    /// What these apps of the system show at the edges of the screen: the icons of the Dock, the symbols of the menu bar, and the
    /// controls of a panel they have open. Each with its process.
    fn bars(&self, _pids: &[u32]) -> Vec<(u32, Element)> {
        vec![]
    }
    /// The symbols that other apps have at the right of the menu bar, each with its process. An app is asked for them and for
    /// nothing else, all apps together take no longer than `budget`, and no more than `most` come back.
    fn symbols(&self, _pids: &[u32], _budget: Duration, _most: usize) -> Vec<(u32, Element)> {
        vec![]
    }
    /// Browsers and apps made like them show what is in their pages only to whoever asks for it once. True if that was done just
    /// now: then it takes them a moment.
    fn wake(&self, app: &App) -> bool;
    /// Lets every app that was woken and not read for this long stop again. What somebody else woke stays as it is.
    fn rest(&self, _unused_for: std::time::Duration) {}
    /// Looks at the addresses of the pages only, never at what is in them.
    fn vault(&self, _app: &App) -> Vault {
        Vault::No
    }
    /// The same, asked anew. `vault` may answer with what it has just found, and a page can change within that time. A picture
    /// that has been made is only used after this.
    fn vault_now(&self, app: &App) -> Vault {
        self.vault(app)
    }
    /// The processes with a window on this display. None if nobody can say.
    fn shown_on(&self, _display: Rect) -> Option<Vec<u32>> {
        None
    }
}
/// What else the safety rules have to know, asked anew before every action.
pub trait Surroundings: Send + Sync {
    /// None if there is something that is no text, or if nobody knows.
    fn clipboard(&self) -> Option<String>;
    /// Some app is reading a password right now.
    fn is_secret_typed(&self) -> bool;
    /// The app that would get a click there, whatever Helios believes to lie there. None if nobody knows.
    fn owner_at(&self, point: Point) -> Option<u32>;
    /// Whether this is the part of the system that draws the windows in which files are chosen, for every app. Nothing but that very program of the system.
    fn draws_file_pickers(&self, _pid: u32) -> bool {
        false
    }
    /// Whether the names of controls are in English.
    fn is_english(&self) -> bool;
    /// The display on which this place lies.
    fn display_at(&self, point: Point) -> Option<Rect>;
    /// Whether a window in which the system asks the user something is on the screen, whoever caused it. It may wait, so it
    /// is not asked on the thread of the interface.
    fn system_asks(&self) -> bool {
        false
    }
}
#[derive(Clone)]
pub struct Picture {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub captured: Rect,
}
pub enum Shot {
    Window(App, WindowRef),
    Display(u32),
    Region(Rect, Option<App>),
}
pub trait Capture: Send + Sync {
    fn take(&self, shot: Shot, max_pixels: u32) -> Result<Picture>;
    fn read_text(&self, picture: &Picture) -> Result<Vec<(String, f32, Rect)>>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Held {
    Key(u16),
    Left,
    Right,
}
/// One physical event each. Order, pauses, checks and letting go are shared code above this.
pub trait Input: Send + Sync {
    fn pointer(&self) -> Point;
    fn move_to(&self, to: Point) -> Result<()>;
    fn press(&self, what: Held, down: bool) -> Result<()>;
    fn text(&self, unit: char) -> Result<()>;
    fn wheel(&self, x: i32, y: i32) -> Result<()>;
    fn key_code(&self, key: &str) -> Option<u16>;
    fn user_events(&self) -> UserEvents;
}
/// Counts of what real devices did. Helios' own events must not count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UserEvents {
    pub keys: u32,
    pub buttons: u32,
    pub wheel: u32,
    pub moves: u32,
}
pub trait Apps: Send + Sync {
    fn front(&self) -> Option<App>;
    fn running(&self) -> Vec<App>;
    /// Whether just this one still runs, asked anew. A list may be a little behind.
    fn runs(&self, app: &App) -> bool {
        self.running().iter().any(|other| other.pid == app.pid)
    }
    fn installed(&self) -> Vec<(AppId, String, PathBuf)>;
    fn activate(&self, app: &App) -> Result<()>;
    /// Asks it to quit, as its own menu does. It may ask the user first.
    fn quit(&self, _app: &App) -> Result<()> {
        Err(Problem::new(helios_core::ErrorCode::Unsupported))
    }
    /// Ends it at once, without asking it. What was not saved there is lost, so only after a yes of the user to just that.
    fn force_quit(&self, _app: &App) -> Result<()> {
        Err(Problem::new(helios_core::ErrorCode::Unsupported))
    }
    fn open(&self, id: &AppId) -> Result<App>;
    /// Puts the front window of the app there. False if it has not become as large or as small as that.
    fn arrange(&self, app: &App, _: window::Area) -> Result<bool> {
        Err(Problem::about(helios_core::ErrorCode::Unsupported, &app.name))
    }
    fn open_file(&self, path: &Path) -> Result<()>;
    /// In the user's own browser. Helios itself does not go online for it.
    fn open_page(&self, address: &str) -> Result<()>;
    /// In this browser, which runs, also if the user normally takes another one.
    fn open_page_in(&self, _browser: &App, address: &str) -> Result<()> {
        self.open_page(address)
    }
    /// The browser that `open_page` takes.
    fn usual_browser(&self) -> Option<AppId> {
        None
    }
    fn is_elevated(&self, app: &App) -> bool;
    /// It hands passwords to other apps, as the system knows it. So it is a password manager, whatever its name.
    fn keeps_passwords(&self, _app: &App) -> bool {
        false
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    Control,
    Screen,
    Microphone,
    /// The microphone alone, for when Helios writes down speech itself.
    Hearing,
    Camera,
    /// Turning speech into text with the dictation of the system, alone.
    Speech,
    Desktop,
    Documents,
    Downloads,
}
impl Permission {
    /// The folder in the user's own that is meant, if this is one. Only these does a system ask about.
    pub fn folder(self) -> Option<&'static str> {
        match self {
            Permission::Desktop => Some("Desktop"),
            Permission::Documents => Some("Documents"),
            Permission::Downloads => Some("Downloads"),
            _ => None,
        }
    }
}
/// What the user has answered, where the system tells that apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    NotAsked,
    Yes,
    No,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowed {
    All,
    Some,
    No,
    NotNeeded,
}
pub trait Permissions: Send + Sync {
    fn state(&self, what: Permission) -> Allowed;
    fn may_control(&self, app: &AppId) -> bool;
    fn ask(&self, what: Permission, app: Option<&AppId>);
    fn open_settings(&self, what: Permission);
    /// What the user has answered. Looking never asks. None where the system only says "yes" or "not yet".
    fn answer(&self, _what: Permission) -> Option<Answer> {
        None
    }
    /// The folder the system asks about in which this file lies, if it lies in one.
    fn folder_of(&self, path: &std::path::Path) -> Option<Permission> {
        std::env::home_dir().and_then(|home| files::asks_for(&home, path))
    }
    /// Looks into a folder on a thread of its own and returns at once. The system may ask the user with it.
    fn look_into(&self, _what: Permission) {}
    /// A look into a folder has not come back, so its question may be on the screen.
    fn is_looking(&self, _what: Permission) -> bool {
        false
    }
    /// Has the system forget what was answered for this one, for Helios alone. False if it cannot.
    fn reset(&self, _what: Permission) -> bool {
        false
    }
    /// Says that the system is about to be made to ask the user something. `ask` does so itself.
    fn about_to_ask(&self) {}
    /// True for a moment after that: until the question is there to be seen on the screen.
    fn has_just_asked(&self) -> bool {
        false
    }
    /// `tell` runs before the system is made to ask, on the thread that asks. It must not wait. Only the last one is told.
    fn on_asking(&self, _tell: Box<dyn Fn() + Send + Sync>) {}
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shortcut {
    Summon,
    Pause,
    Stop,
}
impl Shortcut {
    pub const ALL: [Shortcut; 3] = [Shortcut::Summon, Shortcut::Pause, Shortcut::Stop];
}
/// `pressed` runs on whatever thread the system uses. It must not wait.
pub trait Shortcuts {
    /// `ShortcutTaken` if another app has the keys. The system gives them only once, also to Helios itself.
    fn take(&mut self, which: Shortcut, keys: Keys, pressed: Arc<dyn Fn(bool) + Send + Sync>) -> Result<()>;
    fn give(&mut self, which: Shortcut);
    /// As people read it on this system and keyboard: ⌃⌥Space
    fn label(&self, keys: Keys) -> String;
}
/// Says what it hears about the session, first what is true now. `helios_core::session` decides what it means.
pub trait SessionNews {
    fn listen(&mut self, tell: Arc<dyn Fn(Away, bool) + Send + Sync>);
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cursor {
    Hidden,
    Thinking,
    Observing,
    Moving,
    Clicking,
    Typing,
    Waiting,
    Delegating,
    Receiving,
    Approval,
    Paused,
    Done,
    Failed,
}
pub trait Overlay {
    fn show(&mut self, state: Cursor);
    fn place(&mut self, at: Point);
    fn ring(&mut self, around: Option<Rect>);
    fn edges(&mut self, display: Option<u32>);
    /// The real pointer stands in the middle of the cursor, so none is drawn there, only what surrounds it.
    fn with_pointer(&mut self, on: bool);
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cage {
    Engine,
    Download,
    /// Unpacks and prepares: no network, reads what is named, writes only its own folder.
    Build,
    Search,
    Connect,
    /// Runs a script a model wrote. Nothing but its input and output.
    Controller,
    /// A browser of the user with an empty profile in `own`, which goes with it. Input and output are its private pipe.
    Browser,
}
/// Which browser the user normally opens pages with, and the program inside an app.
pub trait Browsers: Send + Sync {
    fn usual(&self) -> Option<AppId>;
    fn program(&self, app: &Path) -> Option<PathBuf>;
}
/// Starts a program locked into its cage. Dropping the child ends it and everything it started.
pub trait Cages: Send + Sync {
    fn start(&self, cage: Cage, program: &Path, arguments: &[String], readable: &[PathBuf], own: &Path) -> Result<Box<dyn Child>>;
}
pub trait Child: Send {
    fn id(&self) -> u32;
    fn input(&mut self) -> Option<Box<dyn std::io::Write + Send>>;
    fn output(&mut self) -> Option<Box<dyn std::io::Read + Send>>;
    fn end(&mut self, grace: Duration);
    fn is_running(&mut self) -> bool;
    /// Waits for the end. True if the program itself says that all went well.
    fn went_well(&mut self) -> bool;
    fn memory(&self) -> u64;
}
pub trait Secrets: Send + Sync {
    fn save(&self, name: &str, secret: &str) -> Result<()>;
    fn load(&self, name: &str) -> Result<Option<String>>;
    fn delete(&self, name: &str) -> Result<()>;
}
impl<T: Overlay + ?Sized> Overlay for Box<T> {
    fn show(&mut self, state: Cursor) {
        (**self).show(state);
    }
    fn place(&mut self, at: Point) {
        (**self).place(at);
    }
    fn ring(&mut self, around: Option<Rect>) {
        (**self).ring(around);
    }
    fn edges(&mut self, display: Option<u32>) {
        (**self).edges(display);
    }
    fn with_pointer(&mut self, on: bool) {
        (**self).with_pointer(on);
    }
}
/// Bytes, as the system counts them right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Memory {
    pub physical: u64,
    /// What programs really hold. Files the system only keeps at hand do not count.
    pub used: u64,
    /// How much of it the graphics part may use.
    pub graphics: u64,
}
/// The clock on the wall, where the computer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Moment {
    pub year: i32,
    /// 1 to 12.
    pub month: u8,
    pub day: u8,
    /// 0 is Sunday.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
}
impl std::fmt::Display for Moment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let (day, month) = (DAYS[usize::from(self.weekday % 7)], MONTHS[usize::from(self.month.clamp(1, 12)) - 1]);
        write!(f, "{day}, {} {month} {}, {:02}:{:02}", self.day, self.year, self.hour, self.minute)
    }
}
pub trait Computer: Send + Sync {
    fn now(&self) -> Moment;
    fn memory(&self) -> Memory;
    /// Bytes free on the disk this folder is or will be on.
    fn free_disk(&self, folder: &Path) -> u64;
    /// How loud it is, from 0 to 1, and whether the sound is switched off.
    fn volume(&self) -> Result<(f32, bool)> {
        Err(Problem::new(helios_core::ErrorCode::Unsupported))
    }
    fn set_volume(&self, _to: f32, _is_mute: bool) -> Result<()> {
        Err(Problem::new(helios_core::ErrorCode::Unsupported))
    }
}
