//! A window in which a secret stands, or may stand, is closed to every model and every guest, as one with a password vault is. Whoever
//! reads it gets no list, no title, no picture and no page text, and does nothing there. That is decided where a window is read, in one
//! place, so nothing that comes later has to remember it.
use crate::{needs_user, scene::Scene};
use helios_actions::Group;
use helios_platform::{App, Element, Role, WindowMark};
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, Ordering::SeqCst},
};

/// All that is told of such a window.
pub(crate) const CLOSED: &str = "A sign-in is open in this app. Only the user can go on there.\n";

/// A window that has been closed, or in which the user was to sign in.
#[derive(Clone)]
struct Place {
    app: App,
    window: Option<WindowMark>,
    /// The address of the page in front there. Empty if there is none, or none could be read.
    page: String,
}

impl Place {
    fn of(app: &App, scene: &Scene) -> Self {
        Self { app: app.clone(), window: scene.window, page: scene.page_in_front().into() }
    }

    /// By the address where both have one, and else by the window. One that cannot be told from it counts as the same.
    fn is(&self, other: &Self) -> bool {
        let is_same_window = self.window.is_none() || other.window.is_none() || self.window == other.window;
        self.app.pid == other.app.pid && if self.page.is_empty() || other.page.is_empty() { is_same_window } else { self.page == other.page }
    }

    /// The reader has let go of its mark, so it may be any window of that app.
    fn is_lost(&self, app: &App, knows: &impl Fn(WindowMark) -> bool) -> bool {
        self.app.pid == app.pid && self.window.is_some_and(|mark| !knows(mark))
    }
}

/// Kept as long as Helios runs: which windows and pages, and nothing of what stands in them.
#[derive(Clone, Default)]
pub struct SignIns {
    places: Arc<Mutex<Vec<Place>>>,
    /// The task has waited for the user or met a closed window. A picture of the whole screen might show it, so it gets none.
    /// This holds to the end of the task, also once the window is open again.
    is_narrow: Arc<AtomicBool>,
}

/// A window of which this look says too little to tell what is on it.
pub(crate) fn is_unread(scene: &Scene) -> bool {
    let tree = &scene.tree;
    // A browser without anything of a page is on its way, or shows what cannot be read.
    let is_blind = Group::of(&tree.app.id.0) == Some(Group::Browser) && !tree.elements.iter().any(|element| element.in_page);
    tree.window.is_none() || tree.is_unsure || tree.has_vault || tree.elements.is_empty() || is_blind || scene.is_loading()
}

/// Of a field for a secret: it can be seen and holds something. One whose value cannot be read counts, but for a password field: that
/// one is never read, and nobody can tell an empty one from another.
fn holds_a_secret(element: &Element) -> bool {
    let holds = element.value.as_deref().map_or(element.role != Role::SecureField, |value| !value.trim().is_empty());
    element.visible.is_some() && holds
}

/// What is left of a closed window: which one it is, where its tabs stand, and that it has fields for secrets. No word of it.
fn close(scene: &mut Scene) {
    scene.is_closed = true;
    let tree = &mut scene.tree;
    (tree.menu, tree.default_button) = (vec![], None);
    if let Some(window) = &mut tree.window {
        window.title.clear();
    }
    let mut secrets = needs_user::secrets(&tree.elements).into_iter();
    tree.elements.retain(|element| secrets.next() == Some(true) || element.role == Role::Tab);
    for element in &mut tree.elements {
        let name = match needs_user::of_kind(element, true) {
            _ if element.role == Role::Tab => "",
            Some(needs_user::Need::Code) => "verification code",
            _ => "password",
        };
        element.label = name.into();
        (element.names, element.value, element.identifier) = (vec![], None, None);
    }
}

impl SignIns {
    /// Also for later tasks, as long as one of these windows may still be there: its app runs, and no rule has taken it off the list.
    pub(crate) fn is_narrow(&self, running: &[App]) -> bool {
        let mut places = self.all();
        places.retain(|place| running.iter().any(|app| app.pid == place.app.pid));
        self.is_narrow.load(SeqCst) || !places.is_empty()
    }

    pub(crate) fn next_task(&self) {
        self.is_narrow.store(false, SeqCst);
    }

    fn all(&self) -> MutexGuard<'_, Vec<Place>> {
        self.places.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, place: Place) {
        self.is_narrow.store(true, SeqCst);
        let mut all = self.all();
        all.retain(|one| !(one.is(&place) && one.window == place.window));
        all.push(place);
    }

    /// Whether this window, of which nothing has been read, may be one that was closed. Nobody knows its page, so the window itself has to do. And once
    /// the reader has let go of the mark of one that was closed, it may be any window of that app.
    pub(crate) fn remembers(&self, app: &App, window: WindowMark, knows: impl Fn(WindowMark) -> bool) -> bool {
        let here = Place { app: app.clone(), window: Some(window), page: String::new() };
        self.all().iter().any(|one| one.is(&here) || one.is_lost(app, &knows))
    }

    /// The user is to sign in here.
    pub(crate) fn waited(&self, app: &App, scene: &Scene) {
        self.note(Place::of(app, scene));
    }

    /// Closes the window that was just read, if it is one to close. Once it was closed, or waited at, not seeing the field is no
    /// proof that it is gone: it opens only on another page, or when all of it has been read and there is no such field.
    pub(crate) fn judge(&self, app: &App, scene: &mut Scene, knows: impl Fn(WindowMark) -> bool) {
        let here = Place::of(app, scene);
        let secrets = needs_user::secrets(&scene.tree.elements);
        let is_filled = scene.tree.elements.iter().zip(secrets).any(|(element, is_secret)| is_secret && holds_a_secret(element));
        let has_field = needs_user::lingers(&scene.tree.elements);
        let is_all = !is_unread(scene) && !scene.tree.truncated && !scene.tree.skipped;
        let was = {
            let mut all = self.all();
            if is_all && !has_field {
                all.retain(|one| !one.is(&here));
            }
            // One whose mark is gone may be this one, and a reading in part does not tell.
            all.iter().any(|one| one.is(&here) || !is_all && one.is_lost(app, &knows) && (one.page.is_empty() || here.page.is_empty()))
        };
        if is_filled || was {
            self.note(here);
            close(scene);
        }
    }
}
