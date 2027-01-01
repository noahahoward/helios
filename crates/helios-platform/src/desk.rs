//! Windows, displays and the mouse, as far as the app itself needs them.
use crate::{App, Displays, Keys, Point, Rect, Result};
use raw_window_handle::HasWindowHandle;
use std::{path::PathBuf, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Any number of files and folders.
    Files,
    /// One app.
    App,
}

/// A page in the settings of the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemPage {
    /// Turning speech into text, and in which languages.
    Dictation,
    /// Microphones and loudspeakers.
    Sound,
    /// The voice the system speaks with.
    Voice,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DeskNews {
    /// By the user's hand, not by Helios. Only while `watch_mouse` is on.
    Mouse {
        at: Point,
        dragging: bool,
    },
    /// A key pressed in a window of Helios. Answer true if it is dealt with; then nobody else gets it.
    Key(Keys),
    /// Another window has the keyboard now, or none of Helios'.
    KeyboardMoved,
    /// Some app came to the front, maybe Helios.
    AppChanged,
    /// The user came back to Helios, for example from the system's settings.
    CameToFront,
    /// The app's icon was clicked although it runs already. Answer true if Helios has dealt with it; otherwise the system does
    /// what is usual, such as bringing back a window that was put into the Dock.
    Reopened,
    DisplaysChanged,
    /// The system or the user wants Helios to quit. Answer true if it may.
    Quit,
}

/// Everything here belongs to the main thread.
/// A tap of the trackpad under the finger of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tap {
    Light,
    Middle,
    Strong,
}

pub trait Desk {
    fn listen(&self, tell: Rc<dyn Fn(DeskNews) -> bool>);
    fn watch_mouse(&self, on: bool);
    fn mouse(&self) -> Point;
    fn displays(&self) -> Displays;
    /// The display without menu bar, Dock or taskbar.
    fn work_area(&self, display: u32) -> Option<Rect>;
    fn reduces_motion(&self) -> bool;
    /// How many keys and buttons the user has pressed so far, in any app. Only for finding out whether there were more.
    fn user_presses(&self) -> u32;

    /// The system makes a window only a moment after it was shown for the first time.
    fn is_ready(&self, window: &dyn HasWindowHandle) -> bool;
    /// Down to the usual windows again, so that a dialog can stand in front of it.
    fn sink(&self, window: &dyn HasWindowHandle);
    /// Over other apps, on every desktop and next to full-screen apps.
    fn float(&self, window: &dyn HasWindowHandle);
    /// Over other apps as well, for something that only shows: every click goes through it to what lies behind. Without a shadow,
    /// because its shape changes all the time.
    fn hover(&self, window: &dyn HasWindowHandle);
    /// Whether clicks reach a window that hovers, or go through it.
    fn touchable(&self, window: &dyn HasWindowHandle, on: bool);
    /// The Dock or the taskbar as it stands on the screen in this moment. None if it is hidden or nobody knows.
    fn dock(&self) -> Option<Rect>;
    /// Gives this window the keyboard, whatever app has it now.
    fn come_forward(&self, window: &dyn HasWindowHandle);
    fn has_keyboard(&self, window: &dyn HasWindowHandle) -> bool;
    /// Gives the keyboard back to the app the user came from. Does not wait for it.
    fn step_back(&self, to: &App);
    /// Whether Helios shows up in the Dock or taskbar like an app with windows.
    fn show_in_dock(&self, shown: bool);

    /// Waits for the user. Meanwhile news go on arriving.
    fn choose(&self, what: Choice) -> Vec<PathBuf>;
    /// Asks where to save something, with this name to begin with. The system asks before a file is replaced. Waits for the user.
    fn save_as(&self, name: &str) -> Option<PathBuf>;
    /// Waits for the user. Escape means no.
    fn confirm(&self, question: &str, detail: &str, yes: &str) -> bool;
    /// Bundle identifier or program path, and the name.
    fn describe_app(&self, path: &std::path::Path) -> Option<(crate::AppId, String)>;
    fn copy(&self, text: &str);
    /// Opens a page in the user's browser. Helios itself does not go online for it.
    fn browse(&self, address: &str);
    fn open_page(&self, page: SystemPage);
    /// Has Helios opened again as soon as it has quit. False if that cannot be done here.
    fn restart(&self) -> bool {
        false
    }
    /// A short sound, so that a reminder is noticed.
    fn chime(&self);
    /// Nothing happens on a computer without such a trackpad.
    fn tap(&self, _how: Tap) {}
    fn show_about(&self);
    fn show_licences(&self);
    /// Calls `then` once, on the main thread, as soon as it is known whether the system started Helios because somebody
    /// logged in. A system that cannot tell says no at once.
    fn when_launched(&self, then: Box<dyn FnOnce(bool)>) {
        then(false)
    }
    fn opens_at_login(&self) -> bool;
    fn open_at_login(&self, on: bool) -> Result<()>;
}
