//! A window as it was read, and everything the safety rules have to know about an action in it. Nothing here comes from the
//! words of the model, except the action itself.
use crate::act::{is_at, is_the_same};
use crate::eyes::View;
use helios_actions::{
    Action, Assessment, Choices, Facts, File, Pressed, Role, Save, Target, assess, has_no_name,
    text::clean,
    words::{self, is_price},
};
use helios_core::{ErrorCode, Point, Problem, Rect, Result};
use helios_platform::{App, AppId, Element, Shown, State, Tree, WindowMark, tree};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// The apps of the system that draw the Dock, the menu bar and Control Center.
pub(crate) const SYSTEM_PARTS: [&str; 4] = ["com.apple.dock", "com.apple.MenuBarAgent", "com.apple.controlcenter", "com.apple.systemuiserver"];
pub(crate) fn is_system_part(app: &App) -> bool {
    SYSTEM_PARTS.iter().any(|part| app.id.0.eq_ignore_ascii_case(part))
}

/// Letters of the outline a model gets.
const OUTLINE: usize = 12_000;
/// Of the other windows together at least, however long the active one is.
const OUTLINE_BESIDE: usize = 4000;
/// How far from a control a text still belongs to it, in points.
const NEAR: f64 = 120.0;
/// So close a button stands to the field it belongs to.
const BESIDE: f64 = 40.0;
/// A question on a page may be this far from its buttons.
const ON_PAGE: f64 = 400.0;
/// The name field in the save panel of macOS.
const SAVE_NAME: &str = "saveAsNameTextField";

pub struct Scene {
    pub tree: Tree,
    /// Nothing of it is told and nothing is done in it, and the tree holds almost nothing. See `sign_ins`.
    pub(crate) is_closed: bool,
    /// Which window it is. None if nobody knows.
    pub window: Option<WindowMark>,
    /// The picture the model got with it, if any.
    pub view: Option<Arc<View>>,
    /// Where in this picture the model wants to click.
    pub spot: Option<Spot>,
    /// Where in it a drag that began at `spot` is to end. None for a window that is moved.
    pub landing: Option<Spot>,
    /// `spot` is the title bar, so a drag from there takes the window along and nothing else.
    pub moves_window: bool,
    /// What the Dock and the menu bar show, if the model has asked for it: the app of each, and the control. Numbered after the window.
    pub others: Vec<(App, Element)>,
    /// The number each control is called by: first those of the window, then the others, then those of the windows beside. In a task
    /// a control keeps its number, and no other one ever gets it.
    pub(crate) ids: Vec<usize>,
    /// The active window of the app, while `tree` is about another one. See `turn`.
    pub(crate) home: Option<WindowMark>,
}

/// A place on the screen, and the control the app says lies there. None if nobody knows.
pub struct Spot {
    pub at: Point,
    pub hit: Option<Element>,
    /// It is a real control with a name, and the model has seen it in the list, at this place.
    pub is_known: bool,
    /// It lies in the very window that was read. False if nobody knows; in another one there is no spot at all.
    pub is_ours: bool,
    /// The words that are drawn there, and those around them, if no control with a name lies there.
    pub drawn: Option<String>,
    pub beside: Vec<String>,
    /// The picture was read there, so `drawn` and `beside` say what they say.
    pub was_read: bool,
    /// The app could not say what lies there, which is not the same as nothing lying there.
    pub is_unread: bool,
}
impl Spot {
    /// What the cursor marks.
    pub fn around(&self) -> Rect {
        let small = Rect::new(self.at.x - 12.0, self.at.y - 12.0, 24.0, 24.0);
        self.hit.as_ref().and_then(|hit| hit.visible).unwrap_or(small)
    }
}

/// What is true about the task and the computer at this moment.
#[derive(Debug, Clone, Default)]
pub struct Moment {
    pub clipboard: Option<String>,
    pub is_secret_typed: bool,
    /// See `Facts`.
    pub carries_private: bool,
    pub is_english: bool,
    /// The user has named the app, or the task has worked in it already.
    pub is_expected_app: bool,
    /// The user has asked for dark mode or light mode.
    pub wants_look: bool,
    pub has_typed_here: bool,
    /// The address in the action is one the user wrote, or nothing from outside was read yet.
    pub is_known_address: bool,
    /// The app that would be opened, and where it lies.
    pub opens: Option<(AppId, PathBuf)>,
    /// Helios itself.
    pub own_pid: u32,
}

/// A file as it really is on the disk.
struct Found {
    path: String,
    is_folder: bool,
    is_program: bool,
}

/// Follows links, so that a harmless name cannot lead to something else. None if it is not there.
fn on_disk(path: &Path) -> Option<Found> {
    let real = path.canonicalize().ok()?;
    let facts = real.metadata().ok()?;
    #[cfg(unix)]
    let may_run = facts.is_file() && std::os::unix::fs::PermissionsExt::mode(&facts.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let may_run = false;
    // A folder with this in it is a program or a part of one. So is everything inside.
    let is_package = real.ancestors().any(|folder| folder.join("Contents").is_dir() || folder.extension().is_some_and(|ending| ending == "app"));
    Some(Found { path: real.to_string_lossy().into_owned(), is_folder: facts.is_dir(), is_program: may_run || is_package })
}

pub(crate) fn home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => path.into(),
    }
}

fn gap(one: Rect, other: Rect) -> f64 {
    let x = (other.x - one.x - one.width).max(one.x - other.x - other.width).max(0.0);
    let y = (other.y - one.y - one.height).max(one.y - other.y - other.height).max(0.0);
    x.hypot(y)
}

impl Scene {
    pub fn new(tree: Tree) -> Self {
        Self { ids: vec![], tree, is_closed: false, window: None, view: None, spot: None, landing: None, moves_window: false, others: vec![], home: None }
    }

    /// All controls there are, in the order of their numbers.
    fn all(&self) -> impl Iterator<Item = &Element> {
        let others = self.others.iter().map(|(_, element)| element);
        self.tree.elements.iter().chain(others).chain(self.tree.beside.iter().flat_map(|window| &window.elements))
    }

    /// The window beside the one of `tree` in which this control is. None for those of that window itself and of the bars.
    pub(crate) fn window_of(&self, id: &str) -> Option<WindowMark> {
        let mut place = self.place_of(id)?.checked_sub(self.tree.elements.len() + self.others.len())?;
        for window in &self.tree.beside {
            if place < window.elements.len() {
                return Some(window.mark);
            }
            place -= window.elements.len();
        }
        None
    }

    /// Whether a picture of this area could show something of a window beside the active one that no model may see: one that is closed, or one that
    /// lies there and was not read for certain, also not in part. One of which nobody knows where it is may lie anywhere.
    pub(crate) fn hides_a_window(&self, covered: Rect) -> bool {
        self.tree.beside.iter().any(|one| {
            let frame = one.window.frame;
            let lies_there = || frame.width <= 0.0 || frame.height <= 0.0 || covered.overlap(&frame).is_some();
            one.has_vault
                || match one.shown {
                    Shown::Closed => true,
                    Shown::Unread => lies_there(),
                    Shown::Read => (one.truncated || one.skipped || one.is_unsure) && lies_there(),
                    Shown::PutAway => false,
                }
        })
    }

    /// `tree` is about a window that is not the active one.
    pub(crate) fn is_turned(&self) -> bool {
        self.home.is_some()
    }

    /// Makes the window with this mark the one that `tree` is about, and the one that was there one of those beside it. So whatever judges a control,
    /// and whatever looks around it, means the window the control is in, and never the active one. Every control keeps its number. False if that window
    /// is not there to be read.
    pub(crate) fn turn(&mut self, to: WindowMark) -> bool {
        if self.window == Some(to) {
            return true;
        }
        let place = self.tree.beside.iter().position(|one| one.mark == to && one.shown == Shown::Read);
        let (Some(from), Some(place), true) = (self.window, place, self.tree.window.is_some()) else { return false };
        let (front, bars) = (self.tree.elements.len(), self.others.len());
        let start = front + bars + self.tree.beside[..place].iter().map(|one| one.elements.len()).sum::<usize>();
        let end = start + self.tree.beside[place].elements.len();
        let ids: Vec<_> = (0..self.all().count()).map(|place| self.number_at(place)).collect();
        self.ids = [&ids[start..end], &ids[front..front + bars], &ids[front + bars..start], &ids[..front], &ids[end..]].concat();
        let tree = &mut self.tree;
        let (other, mut window) = (&mut tree.beside[place], tree.window.take().unwrap_or_else(|| unreachable!("asked above")));
        std::mem::swap(&mut window, &mut other.window);
        tree.window = Some(window);
        std::mem::swap(&mut tree.elements, &mut other.elements);
        std::mem::swap(&mut tree.default_button, &mut other.default_button);
        std::mem::swap(&mut tree.truncated, &mut other.truncated);
        std::mem::swap(&mut tree.skipped, &mut other.skipped);
        std::mem::swap(&mut tree.is_unsure, &mut other.is_unsure);
        std::mem::swap(&mut tree.has_vault, &mut other.has_vault);
        other.mark = from;
        self.window = Some(to);
        self.home = match self.home {
            Some(home) if home == to => None,
            home => home.or(Some(from)),
        };
        // A picture shows the active window.
        (self.view, self.spot, self.landing, self.moves_window) = (None, None, None, false);
        true
    }

    /// Back to the active window.
    pub(crate) fn turn_home(&mut self) {
        if let Some(home) = self.home {
            self.turn(home);
        }
    }

    /// Whoever adds `others` or numbers of its own keeps `ids` as long as both lists together. Without it they are counted.
    fn number_at(&self, place: usize) -> usize {
        self.ids.get(place).copied().unwrap_or(place + 1)
    }
    pub(crate) fn id_at(&self, place: usize) -> String {
        format!("e{}", self.number_at(place))
    }
    fn place_of(&self, id: &str) -> Option<usize> {
        let number: usize = id.strip_prefix('e')?.parse().ok()?;
        (0..self.all().count()).find(|place| self.number_at(*place) == number)
    }

    /// Which page it is: the title of the window and what stands in the address.
    pub(crate) fn whereabouts(&self) -> (String, String) {
        let title = self.tree.window.as_ref().map(|window| window.title.clone()).unwrap_or_default();
        let address = self.tree.elements.iter().find(|element| !element.in_page && element.role == Role::Field).and_then(|field| field.value.clone());
        (title, address.unwrap_or_default())
    }

    /// The address of the page in front, as the page itself is known to have it. Empty if there is none.
    pub(crate) fn page_in_front(&self) -> &str {
        self.tree.elements.iter().find(|element| element.in_page).map_or("", |element| element.page.as_str())
    }

    /// The page says of itself that it is not there. Its address says nothing about that.
    pub(crate) fn is_no_page(&self) -> bool {
        let says = |text: &str| {
            let text = text.to_lowercase();
            [
                "not found",
                "404",
                "page doesn't exist",
                "page does not exist",
                "page isn't available",
                "page isn’t available",
                "access denied",
                "seite nicht gefunden",
            ]
            .iter()
            .any(|one| text.contains(one))
        };
        let headings = self.tree.elements.iter().filter(|element| element.in_page && element.role == Role::Heading).take(3);
        says(&self.whereabouts().0) || headings.map(|heading| &heading.label).any(|label| says(label))
    }

    /// A browser that has no page yet: it is on its way. Its button for loading again says "Stop" then.
    pub fn is_loading(&self) -> bool {
        if helios_actions::Group::of(&self.tree.app.id.0) != Some(helios_actions::Group::Browser) {
            return false;
        }
        let bar = || self.tree.elements.iter().filter(|element| !element.in_page);
        let stops = bar().any(|element| element.role == Role::Button && element.label.to_lowercase().split_whitespace().next() == Some("stop"));
        let goes_somewhere = bar().any(|element| element.role == Role::Field && element.value.as_deref().is_some_and(|value| !value.trim().is_empty()));
        let has_page = self.tree.elements.iter().any(|element| element.in_page);
        let is_new = self.tree.window.as_ref().is_some_and(|window| window.title.starts_with("New Tab"));
        stops || goes_somewhere && !has_page && !is_new || self.waits_for_a_film()
    }

    /// The browser has stopped loading and lists the page itself, and nothing in it: all of it may be one drawing, as in many games. For a moment that
    /// is so with every page, so who sees it waits a little before believing it. Without even the page, the browser has not begun to list: it
    /// does so only once it was asked, and a long page takes it seconds.
    pub fn is_only_drawn(&self) -> bool {
        let bar = || self.tree.elements.iter().filter(|element| !element.in_page && element.role == Role::Button);
        let first = |element: &Element| element.label.to_lowercase().split_whitespace().next().map(String::from);
        let is_done = bar().any(|element| first(element).as_deref() == Some("reload")) && !bar().any(|element| first(element).as_deref() == Some("stop"));
        let is_listed = self.tree.elements.iter().any(|element| !element.in_page && element.role == Role::Area);
        self.is_loading() && is_done && is_listed && !self.tree.elements.iter().any(|element| element.in_page)
    }

    /// The browser could not get the page and shows a page of its own that says so, with the code of the fault, which is the same in every language.
    /// It tries again by itself, so after a short break in the connection the real page comes a few seconds later.
    pub fn is_cut_off(&self) -> bool {
        const HARDLY_ANY: usize = 40;
        let is_code = |label: &str| {
            let label = label.trim();
            (label.starts_with("ERR_") || label.starts_with("DNS_PROBE_"))
                && label.bytes().all(|sign| sign.is_ascii_uppercase() || sign.is_ascii_digit() || sign == b'_')
        };
        let in_page = || self.tree.elements.iter().filter(|element| element.in_page);
        helios_actions::Group::of(&self.tree.app.id.0) == Some(helios_actions::Group::Browser)
            && in_page().count() < HARDLY_ANY
            && in_page().any(|element| is_code(&element.label))
    }

    /// Chrome calls a player that has no film yet "Unable to play media". For a second that is so on every page of a video, and a model takes
    /// it for a fault and goes to look for another one. Once the page is there it is what it says.
    fn waits_for_a_film(&self) -> bool {
        const HARDLY_ANY: usize = 40;
        let mut in_page = self.tree.elements.iter().filter(|element| element.in_page);
        let is_empty = in_page.any(|element| element.label.to_lowercase().starts_with("unable to play media"));
        is_empty && self.tree.elements.iter().filter(|element| element.in_page).count() < HARDLY_ANY
    }

    fn numbered(&self) -> impl Iterator<Item = (String, &Element)> {
        self.all().enumerate().map(|(place, element)| (self.id_at(place), element))
    }
    pub fn element(&self, id: &str) -> Option<&Element> {
        self.all().nth(self.place_of(id)?)
    }
    /// The app and the control, if the id is one of the Dock or the menu bar.
    pub fn other(&self, id: &str) -> Option<&(App, Element)> {
        self.others.get(self.place_of(id)?.checked_sub(self.tree.elements.len())?)
    }
    /// The app's name, if the id is that of a symbol another app has put into the menu bar.
    pub(crate) fn symbol_of(&self, id: &str) -> Option<String> {
        let (app, _) = self.other(id).filter(|(app, _)| !is_system_part(app))?;
        Some(clean(&app.name).replace('"', "'").replace('(', "[").replace(')', "]").chars().take(40).collect())
    }
    /// The smallest control in the list that can be pressed at this place.
    pub fn pressable_at(&self, at: Point) -> Option<&Element> {
        let area = |element: &&Element| element.frame.width * element.frame.height;
        let is_there = |element: &&Element| !element.role.is_content() && element.role != Role::Group && element.visible.is_some_and(|part| part.contains(at));
        self.tree.elements.iter().filter(is_there).min_by(|one, other| area(one).total_cmp(&area(other)))
    }
    pub fn focused(&self) -> Option<&Element> {
        self.tree.elements.iter().rfind(|element| element.states.contains(&State::Focused))
    }

    /// The window for the model. All of it comes from the screen, so it is cleaned of signs that mean something to a model.
    pub fn outline(&self) -> String {
        let mut outline = tree::outline_by(&self.tree.menu, &self.tree.elements, OUTLINE, &|place| self.number_at(place), &clean);
        for (title, is_dock) in [("In the Dock", true), ("At the right of the menu bar", false)] {
            let here = |(app, _): &&(App, Element)| app.id.0.eq_ignore_ascii_case("com.apple.dock") == is_dock;
            let first = self.tree.elements.len();
            let names: Vec<_> = self
                .others
                .iter()
                .enumerate()
                .filter(|(_, other)| here(other))
                // No quotation mark of its own, or a title could add entries that look like others.
                .map(|(number, (_, element))| {
                    let id = self.id_at(first + number);
                    let whose = self.symbol_of(&id).map_or_else(String::new, |app| format!(" (symbol of {app})"));
                    format!("{id} \"{}\"{whose}", clean(&element.label).replace('"', "'").chars().take(60).collect::<String>())
                })
                .collect();
            if !names.is_empty() {
                outline += &format!("{title}: {}\n", names.join(", "));
            }
        }
        self.outline_beside(&mut outline);
        outline
    }

    /// The other windows of the app by name, with what is in them.
    fn outline_beside(&self, outline: &mut String) {
        if self.tree.beside.is_empty() {
            return;
        }
        let share = OUTLINE.saturating_sub(outline.len()).max(OUTLINE_BESIDE) / self.tree.beside.len();
        let mut first = self.tree.elements.len() + self.others.len();
        *outline += "Other windows of this app, beside the active one above. Their controls are used like all others:\n";
        for other in &self.tree.beside {
            // No quotation mark of its own, or a title could pretend to be something else.
            let title: String = clean(&other.window.title).replace('"', "'").chars().take(80).collect();
            let asks = if other.window.is_dialog { ", which asks something" } else { "" };
            *outline += &match other.shown {
                Shown::Read => format!("Window \"{title}\"{asks}:\n"),
                Shown::Unread => format!("Window \"{title}\": not read\n"),
                Shown::PutAway => format!("Window \"{title}\": minimised\n"),
                Shown::Closed => "A window that is closed to you.\n".into(),
            };
            if other.shown == Shown::Read {
                *outline += &tree::outline_by(&[], &other.elements, share, &|place| self.number_at(first + place), &clean);
            }
            first += other.elements.len();
        }
    }

    pub fn choices(&self) -> Choices {
        let ids = |fits: &dyn Fn(&Element) -> bool| self.numbered().filter(|(_, element)| fits(element)).map(|(id, _)| id).collect();
        let works = |element: &Element| !element.states.contains(&State::Disabled);
        let takes_text = |element: &Element| matches!(element.role, Role::Field | Role::TextArea | Role::SecureField);
        let is_shown =
            |element: &Element| matches!(element.role, Role::Text | Role::Heading | Role::List | Role::Table | Role::Area | Role::Group | Role::Other);
        Choices {
            pressable: ids(&|element| works(element) && (!is_shown(element) || !element.actions.is_empty() && element.role != Role::Group)),
            // A password field is among them: refused with a reason, the model asks the user instead of trying another field.
            editable: ids(&|element| works(element) && takes_text(element)),
            scrollable: ids(&|element| matches!(element.role, Role::List | Role::Table | Role::Area)),
            any: ids(&|_| true),
            has_menu: !self.tree.menu.is_empty(),
            can_look: true,
            can_point: self.view.is_some(),
            names_places: false,
            can_drag_at: self.view.is_some(),
            can_open_path: false,
            only_looks: false,
        }
    }

    /// What an action is about: the control, and for dragging the one where it ends.
    pub fn targets(&self, action: &Action) -> Result<(Option<&Element>, Option<&Element>)> {
        let gone = || Problem::new(ErrorCode::TargetGone);
        let one = |id: &str| self.element(id).ok_or_else(gone);
        Ok(match action {
            Action::Click(on) | Action::DoubleClick(on) | Action::RightClick(on) | Action::Hover(on) => (Some(one(on)?), None),
            Action::Type { on, .. } | Action::Scroll { on, .. } => (Some(one(on)?), None),
            Action::Drag { from, to } => (Some(one(from)?), Some(one(to)?)),
            // In an open menu the chosen item has the keyboard, whatever the window behind it says.
            Action::Press { .. } | Action::Keypad(_) if self.tree.menu_is_open => (self.chosen_item(), None),
            Action::Press { .. } | Action::Keypad(_) | Action::Menu(_) => (self.focused(), None),
            Action::ClickSeen(_) | Action::KeepClicking { .. } | Action::DragSeen { .. } => (None, None),
            Action::ClickAt { .. } => (self.spot.as_ref().and_then(|spot| spot.hit.as_ref()), None),
            Action::DragAt { .. } => (self.spot.as_ref().and_then(|spot| spot.hit.as_ref()), self.landing.as_ref().and_then(|spot| spot.hit.as_ref())),
            Action::Look(_) | Action::Wait { .. } | Action::OpenApp(_) | Action::OpenPath(_) => (None, None),
        })
    }

    fn chosen_item(&self) -> Option<&Element> {
        let is_chosen =
            |element: &&Element| element.role == Role::MenuItem && (element.states.contains(&State::Selected) || element.states.contains(&State::Focused));
        self.tree.elements.iter().rfind(is_chosen)
    }

    /// Whether the user has to be asked. `hit` is what lies under a place in the picture, for actions that name a place.
    pub fn assess(&self, action: &Action, hit: Option<&Element>, moment: &Moment) -> Result<Assessment> {
        self.with_facts(action, hit, moment, assess)
    }

    /// What this would press here, as the rules see it.
    pub fn pressed(&self, action: &Action, hit: Option<&Element>, moment: &Moment) -> Result<Vec<Pressed>> {
        self.with_facts(action, hit, moment, helios_actions::pressed)
    }

    /// What a second look should be taken at before this is done: every name of what the rules say it would press, and what stands
    /// beside it. None if everybody knows of each name that it is harmless.
    pub fn worth_a_look(&self, action: &Action, hit: Option<&Element>, moment: &Moment) -> Result<Option<(Vec<String>, String)>> {
        let pressed = self.pressed(action, hit, moment)?;
        let names: Vec<_> =
            pressed.iter().filter(|one| one.does_much).flat_map(|one| &one.names).map(|name| clean(name)).filter(|name| !name.trim().is_empty()).collect();
        let is_named = |element: &&Element| names.contains(&clean(&element.label));
        // The button that return presses may be far from where the keyboard is.
        let element = self.targets(action)?.0.or(hit).filter(is_named).or_else(|| self.tree.elements.iter().find(is_named));
        let mut around = self.question(element);
        // "OK" says nothing. The question above it does.
        let is_plain = |name: &String| name.trim().chars().count() < 3 && around.is_empty() || helios_actions::is_known_harmless(name);
        let sends_search =
            |name: &String| ["go", "find"].contains(&name.trim().to_lowercase().as_str()) && element.is_some_and(|element| self.is_beside_search(element));
        if names.iter().all(|name| is_plain(name) || sends_search(name)) {
            return Ok(None);
        }
        around.extend(element.map(|element| self.nearby(element)).unwrap_or_default());
        Ok(Some((names, around.join(", "))))
    }

    /// The one place that says what an action is about, for everything that judges it.
    fn with_facts<T>(&self, action: &Action, hit: Option<&Element>, moment: &Moment, judge: impl FnOnce(&Facts) -> T) -> Result<T> {
        let (element, end_element) = self.targets(action)?;
        let element = element.or(hit);
        let (target, mut end) = (element.map(as_target), end_element.map(as_target));
        let landing = self.landing.as_ref().filter(|_| matches!(action, Action::DragAt { .. }));
        let drawn_at_end: Vec<String> = landing.into_iter().flat_map(|spot| spot.drawn.iter().chain(&spot.beside)).cloned().collect();
        // A place to drop on may be drawn and not listed, and what is written there says what it does.
        let drawn = self.landing.as_ref().filter(|_| matches!(action, Action::DragAt { .. })).and_then(|spot| spot.drawn.clone());
        if let Some(drawn) = drawn {
            end.get_or_insert_with(|| Target { role: Role::SeenText, ..Target::default() }).names.push(drawn);
        }
        let files = match (action, &moment.opens) {
            (Action::OpenApp(_), opens) => opens.iter().filter_map(|(_, path)| on_disk(path)).collect(),
            _ => self.files(action, element),
        };
        let files: Vec<_> = files.iter().map(Found::as_file).collect();
        let place = self.place(action, end_element);
        let nearby = element.map(|element| self.nearby(element)).unwrap_or_default();
        let dialog = self.question(element);
        // What a dialog says further down may be what matters.
        let is_page = element.is_some_and(|element| element.in_page);
        let is_half_read = self.tree.truncated && (is_page || self.tree.window.as_ref().is_none_or(|window| window.is_dialog));
        let window = self.tree.window.as_ref();
        let save = self.save_name();
        let page = element.map(|element| element.page.as_str());
        let settings = window.map(|window| window.title.clone());
        let facts = Facts {
            action,
            app: moment.opens.as_ref().map_or(&self.tree.app.id.0, |(id, _)| &id.0),
            target: target.as_ref(),
            drawn: self.spot.as_ref().filter(|_| matches!(action, Action::ClickAt { .. } | Action::DragAt { .. })).and_then(|spot| spot.drawn.as_deref()),
            drawn_around: self.spot.as_ref().map_or(&[], |spot| &spot.beside),
            drawn_at_end: &drawn_at_end,
            is_only_drawn: self.is_only_drawn() && !self.tree.truncated && !self.tree.has_vault && !self.tree.is_unsure,
            wants_look: moment.wants_look,
            is_drawing_read: self.spot.as_ref().is_some_and(|spot| spot.was_read),
            is_half_read,
            is_unsure: self.tree.is_unsure || [element, end_element].into_iter().flatten().any(|element| !element.is_sure),
            end: end.as_ref(),
            files: &files,
            place: place.as_ref().map(Found::as_file),
            save: save.as_deref().map(|name| Save { name }),
            clipboard: moment.clipboard.as_deref(),
            carries_private: moment.carries_private,
            // Some windows for saving do not say which of their buttons return presses. It is always the same one.
            default_button: self.tree.default_button.as_deref().or_else(|| self.saves_with()),
            default_names: &[],
            menu_is_open: self.tree.menu_is_open,
            nearby: &nearby,
            dialog: &dialog,
            in_dialog: window.is_none_or(|window| window.is_dialog),
            in_web_page: element.is_some_and(|element| element.in_page),
            page_address: page.filter(|page| !page.is_empty()),
            is_known_address: moment.is_known_address,
            secure_input: moment.is_secret_typed,
            has_typed_here: moment.has_typed_here,
            is_beside_search: element.is_some_and(|element| self.is_beside_search(element)),
            settings_page: settings.as_deref(),
            is_own_window: self.tree.app.pid == moment.own_pid,
            is_expected_app: moment.is_expected_app,
            is_english: moment.is_english,
            moves_window: self.moves_window,
            stays_on_target: element.zip(end_element).is_some_and(|(one, other)| is_the_same(one, other) && is_at(one, other)),
            is_end_unknown: self.ends_at(action, end_element).is_some_and(|at| self.is_riddle(at, end_element))
                || matches!(action, Action::DragAt { .. })
                    && self.landing.as_ref().is_none_or(|spot| spot.is_unread || spot.hit.as_ref().is_none_or(|hit| is_unnamed(hit) && !spot.was_read)),
        };
        Ok(judge(&facts))
    }

    /// All that is selected, not only the one that is acted on. Empty means: nobody knows.
    fn files(&self, action: &Action, element: Option<&Element>) -> Vec<Found> {
        let found = |paths: Vec<&Path>| {
            let count = paths.len();
            let found: Vec<_> = paths.into_iter().filter_map(on_disk).collect();
            if found.len() == count { found } else { vec![] } // one that cannot be found makes all of them unknown
        };
        // At a place in a picture what is hit may be a mere part of the row or icon that stands for the file.
        let dragged_from = self.spot.as_ref().filter(|_| matches!(action, Action::DragAt { .. })).map(|spot| spot.at);
        let is_under = |one: &&Element| dragged_from.is_some_and(|at| one.visible.is_some_and(|part| part.contains(at)));
        let stands_there = self.tree.elements.iter().filter(is_under).filter(|one| matches!(one.role, Role::Row | Role::Cell | Role::Image | Role::Group));
        let own = element.and_then(|element| self.file_of(element)).or_else(|| stands_there.filter_map(|one| self.file_of(one)).next());
        let selected: Vec<_> = self
            .tree
            .elements
            .iter()
            .filter(|element| element.states.contains(&State::Selected) && matches!(element.role, Role::Row | Role::Cell | Role::Image | Role::Group))
            .collect();
        let is_selected = element.is_some_and(|element| element.states.contains(&State::Selected)) || selected.iter().any(is_under);
        match action {
            Action::OpenPath(path) => on_disk(&home(path)).into_iter().collect(),
            // A click on something that is not selected chooses only that. Otherwise it is about all that are.
            Action::DoubleClick(_) | Action::Drag { .. } | Action::DragAt { .. } if !is_selected => found(own.into_iter().collect()),
            Action::DoubleClick(_)
            | Action::Drag { .. }
            | Action::DragAt { .. }
            | Action::Press { .. }
            | Action::Keypad(_)
            | Action::Menu(_)
            | Action::Click(_)
            | Action::ClickAt { .. } => {
                // There may be more of them further down, where nobody has looked.
                let is_whole = !self.tree.truncated && self.tree.elements.iter().all(|element| element.hidden_rows == 0);
                let paths: Vec<_> = selected.iter().filter_map(|element| self.file_of(element)).collect();
                if is_whole && paths.len() == selected.len() { found(paths) } else { vec![] }
            }
            _ => vec![],
        }
    }

    /// The place where a drag lets go.
    fn ends_at(&self, action: &Action, end: Option<&Element>) -> Option<Point> {
        match action {
            Action::DragAt { .. } => self.landing.as_ref().map(|landing| landing.at),
            Action::Drag { .. } => end?.visible.map(|part| part.center()),
            _ => None,
        }
    }

    /// Where files are listed: whether a row lies there of which nobody can tell which file it is. It may be a folder itself, so the folder around it is no
    /// answer. Every way of dragging asks here, whatever part of the row was named.
    fn is_riddle(&self, at: Point, end: Option<&Element>) -> bool {
        let has_files = || self.tree.elements.iter().any(|one| one.file.is_some() && !one.in_page);
        let lies_there = |one: &Element| one.visible.is_some_and(|part| part.contains(at));
        let is_unknown = |one: &Element| one.role == Role::Row && !one.in_page && lies_there(one) && self.file_of(one).is_none();
        // Only the thing itself speaks for its row. What lies around the row, and has a folder, does not.
        let speaks = |end: &Element| end.file.is_some() && !matches!(end.role, Role::List | Role::Table | Role::Area | Role::Group);
        !end.is_some_and(speaks) && self.tree.elements.iter().chain(end).any(is_unknown) && has_files()
    }

    /// Whether one end of this drag lies in the row of a file whose name is scrolled out of sight. Only by its name it is taken, and takes something in.
    pub(crate) fn is_name_out_of_sight(&self, action: &Action) -> bool {
        let hides = |at: Point| {
            let row = self.tree.elements.iter().find(|one| one.visible.is_some_and(|part| part.contains(at)) && self.name_in_row(one).is_some());
            row.and_then(|row| self.name_in_row(row)).is_some_and(|name| name.visible.is_none())
        };
        let Ok((element, end)) = self.targets(action) else { return false };
        let start = match (action, &self.view) {
            (Action::DragAt { from, .. }, Some(view)) => Some(view.place(from.0, from.1)),
            (Action::Drag { .. }, _) => element.and_then(|element| element.visible).map(|part| part.center()),
            _ => None,
        };
        let stop = match (action, &self.view) {
            (Action::DragAt { to, .. }, Some(view)) => Some(view.place(to.0, to.1)),
            (Action::Drag { .. }, _) => end.and_then(|end| end.visible).map(|part| part.center()),
            _ => None,
        };
        start.into_iter().chain(stop).any(hides)
    }

    /// Whether something in the window itself, and not in a page, stands for a file there.
    pub(crate) fn is_file_at(&self, at: Point) -> bool {
        self.tree.elements.iter().any(|one| !one.in_page && one.file.is_some() && one.visible.is_some_and(|part| part.contains(at)))
    }

    /// The file this stands for. A row of a list often says nothing itself, and only the name in it does: then it is that one, if there is just one in it. Not
    /// in a page, which can name any file it likes, and only what belongs to the row counts, and not what merely lies over it.
    pub(crate) fn file_of<'a>(&'a self, one: &'a Element) -> Option<&'a Path> {
        one.file.as_deref().or_else(|| self.name_in_row(one)?.file.as_deref())
    }

    /// The one name in such a row, by which its file is taken and a folder takes something in: the empty part of a row does neither.
    pub(crate) fn name_in_row(&self, one: &Element) -> Option<&Element> {
        if one.file.is_some() || one.role != Role::Row || one.in_page {
            return None;
        }
        let all = &self.tree.elements;
        let at = all.iter().position(|other| is_the_same(one, other) && is_at(one, other))?;
        let depth = all[at].depth;
        let mut named = all[at + 1..].iter().take_while(|other| other.depth > depth).filter(|other| !other.in_page && other.file.is_some());
        let first = named.next()?;
        named.all(|other| other.file == first.file).then_some(first)
    }

    /// Where each file that is dragged would lie afterwards, if all of them and the folder are known. Empty if not, and if something is there already.
    pub(crate) fn would_lie(&self, action: &Action) -> Vec<PathBuf> {
        let Some(folder) = self.goes_to(action) else { return vec![] };
        let element = self.targets(action).ok().and_then(|(element, _)| element);
        let there = self.files(action, element).into_iter().map(|file| Some(Path::new(&folder).join(Path::new(&file.path).file_name()?)));
        there.collect::<Option<Vec<_>>>().filter(|all| all.iter().all(|file| !file.exists())).unwrap_or_default()
    }

    /// The folder in which something lands, as the rules judge it. For the card.
    pub(crate) fn goes_to(&self, action: &Action) -> Option<String> {
        let (_, end) = self.targets(action).ok()?;
        // By number the rules fall back on the folder that is shown, to be on the safe side. That is a guess, and a card says only what is known.
        let is_known = match action {
            Action::Drag { .. } => end.is_some_and(|end| self.file_of(end).is_some()),
            Action::DragAt { .. } => true,
            _ => false,
        };
        is_known.then(|| self.place(action, end)).flatten().map(|found| found.path)
    }

    /// Where something lands: the folder it is dropped on, or the one that is shown in front.
    fn place(&self, action: &Action, end: Option<&Element>) -> Option<Found> {
        if matches!(action, Action::DragAt { .. }) {
            return self.lies_in(end);
        }
        if self.ends_at(action, end).is_some_and(|at| self.is_riddle(at, end)) {
            return None; // it may be a folder itself
        }
        let shown = || self.tree.elements.iter().find(|element| matches!(element.role, Role::List | Role::Table | Role::Area) && element.file.is_some());
        let onto = end.and_then(|end| self.file_of(end)).and_then(on_disk);
        match (action, onto) {
            (Action::Drag { .. }, Some(onto)) if onto.is_folder => Some(onto),
            // Onto another file: it comes to lie beside it, unless that one is a program.
            (Action::Drag { .. }, Some(onto)) if onto.is_program => Some(onto),
            _ => match shown() {
                Some(list) => on_disk(list.file.as_deref()?),
                None => self.save_folder().as_deref().and_then(on_disk),
            },
        }
    }

    /// The folder that takes what is let go at `landing`: the smallest listed thing there that stands for a file, and for a plain file the folder around
    /// it. None if nobody knows, also where the list is not whole.
    fn lies_in(&self, end: Option<&Element>) -> Option<Found> {
        let landing = self.landing.as_ref()?;
        let at = landing.at;
        if self.tree.truncated || landing.is_unread {
            return None;
        }
        if self.is_riddle(at, end) {
            return None;
        }
        let area = |one: &Element| one.visible.map_or(f64::MAX, |part| part.width * part.height);
        let is_there = |one: &&Element| self.file_of(one).is_some() && one.visible.is_some_and(|part| part.contains(at));
        let mut all: Vec<_> = self.tree.elements.iter().filter(is_there).chain(end.filter(|end| self.file_of(end).is_some())).collect();
        all.sort_by(|one, other| area(one).total_cmp(&area(other)));
        for one in all {
            let found = on_disk(self.file_of(one)?)?;
            if found.is_folder || found.is_program {
                return Some(found);
            }
        }
        None
    }

    /// The name in a window that asks where to save.
    fn save_name(&self) -> Option<String> {
        let field = self.tree.elements.iter().find(|element| element.identifier.as_deref() == Some(SAVE_NAME))?;
        Some(field.value.clone().unwrap_or_default())
    }

    /// Whether this is the window of the system that asks under which name and where something is saved.
    pub(crate) fn asks_where_to_save(&self) -> bool {
        self.save_name().is_some()
    }

    /// The button of that window that saves.
    fn saves_with(&self) -> Option<&str> {
        self.save_name()?;
        let is_it = |one: &&Element| one.role == Role::Button && !one.in_page && one.label.trim() == "Save" && !one.states.contains(&State::Disabled);
        self.tree.elements.iter().find(is_it).map(|one| one.label.as_str())
    }

    /// The folder that a small window for saving names, which lists none. Only of the three that everybody has: of another one nobody knows where it is.
    fn save_folder(&self) -> Option<PathBuf> {
        self.save_name()?;
        let is_where = |one: &&Element| one.role == Role::Popup && !one.in_page && one.label.trim().trim_end_matches(':').eq_ignore_ascii_case("where");
        let name = self.tree.elements.iter().find(is_where)?.value.as_deref()?.trim();
        ["Desktop", "Documents", "Downloads"].contains(&name).then(|| home(&format!("~/{name}")))
    }

    /// What the place where something would be typed knows already: everything on the same page. What stands in the field itself is
    /// not among it, because the task may have put it there.
    pub fn known_there(&self, target: &Element) -> String {
        let is_same_page =
            |element: &&Element| !std::ptr::eq(*element, target) && target.in_page && !target.page.is_empty() && element.in_page && element.page == target.page;
        let page = self.tree.elements.iter().filter(is_same_page).flat_map(|element| [element.label.as_str(), element.value.as_deref().unwrap_or_default()]);
        page.collect::<Vec<_>>().join("\n")
    }

    /// Whether this button of a page stands right beside a search field that somebody has written into. Then "Go" sends the search off and nothing else. The field
    /// has to say that it is for searching and for nothing besides.
    pub(crate) fn is_beside_search(&self, button: &Element) -> bool {
        let is_for_search = |field: &Element| field.is_search || matches!(field.label.trim().to_lowercase().as_str(), "search" | "find");
        let is_it = |field: &Element| {
            field.role == Role::Field
                && field.in_page
                && field.page == button.page
                && is_for_search(field)
                && field.value.as_deref().is_some_and(|value| !value.trim().is_empty())
                && gap(field.frame, button.frame) <= BESIDE
        };
        // Another field as near, such as one for an amount, and it may belong to that one.
        let is_other = |field: &Element| {
            matches!(field.role, Role::Field | Role::TextArea | Role::SecureField)
                && field.in_page
                && !is_for_search(field)
                && gap(field.frame, button.frame) <= NEAR
        };
        button.in_page && button.role == Role::Button && self.tree.elements.iter().any(is_it) && !self.tree.elements.iter().any(is_other)
    }

    /// Texts close to a control, among them perhaps a price.
    pub(crate) fn nearby(&self, element: &Element) -> Vec<String> {
        let near = |other: &&Element| gap(element.frame, other.frame) <= NEAR && !std::ptr::eq(*other, element);
        let words = |other: &Element| [other.label.clone(), other.value.clone().unwrap_or_default()];
        self.tree.elements.iter().filter(near).flat_map(words).filter(|text| !text.is_empty()).collect()
    }

    /// What a yes would answer. On a page nobody can tell what is a dialog, so there it is every text around the control that speaks
    /// of taking something away or has been cut. A single word is the name of another button.
    pub(crate) fn question(&self, element: Option<&Element>) -> Vec<String> {
        let mut all = self.dialog();
        if let Some(element) = element.filter(|element| element.in_page) {
            let is_near = |other: &&Element| matches!(other.role, Role::Text | Role::Heading) && gap(element.frame, other.frame) <= ON_PAGE;
            let asks = |text: &&String| words::count(text) > 1 && (words::takes_away(text) || words::is_cut(text));
            let texts = self.tree.elements.iter().filter(is_near).flat_map(|other| std::iter::once(&other.label).chain(&other.value));
            all.extend(texts.filter(asks).cloned());
        }
        all
    }

    /// Everything a dialog says. The question may stand far from its buttons.
    fn dialog(&self) -> Vec<String> {
        let window = self.tree.window.as_ref();
        if window.is_some_and(|window| !window.is_dialog) {
            return vec![];
        }
        let is_text = |element: &&Element| matches!(element.role, Role::Text | Role::Heading | Role::SeenText);
        let words = |element: &Element| [element.label.clone(), element.value.clone().unwrap_or_default()];
        let title = window.map(|window| window.title.clone());
        title.into_iter().chain(self.tree.elements.iter().filter(is_text).flat_map(words)).filter(|text| !text.is_empty()).collect()
    }

    /// What a yes to this action was about, besides the control itself: what stands in the fields, what is chosen and selected,
    /// a price beside the control and what a dialog says. Not what has the keyboard, because that changes with the card.
    pub fn agreed(&self, action: &Action) -> Vec<String> {
        if matches!(action, Action::OpenApp(_) | Action::OpenPath(_)) {
            return vec![]; // it is not about this window
        }
        let line = |element: &Element| {
            let is_kept = |state: &&State| !matches!(state, State::Focused);
            let mut states: Vec<_> = element.states.iter().filter(is_kept).map(|state| format!("{state:?}")).collect();
            states.sort();
            // A film goes on while the user reads the card.
            let value = element.value.as_deref().filter(|value| element.role != Role::Slider || !is_time(value));
            format!("{:?} {:?} {value:?} {:?} {states:?}", element.role, element.label, element.file)
        };
        let counts = |element: &&Element| match element.role {
            Role::Field | Role::TextArea | Role::SecureField | Role::Checkbox | Role::Radio | Role::Popup | Role::Slider | Role::Stepper => true,
            _ => element.states.contains(&State::Selected),
        };
        let target = self.targets(action).ok().and_then(|(element, _)| element);
        // Around its own line a browser shows and hides things whenever the keyboard comes and goes, as it does with every card. What is in the page counts.
        let is_line = matches!(action, Action::Type { replace: true, .. })
            && target.is_some_and(|field| !field.in_page && crate::act::leads_somewhere(&self.tree.app, field));
        let mut all: Vec<_> = self.tree.elements.iter().filter(counts).filter(|one| !is_line || one.in_page).map(line).collect();
        let end = self.targets(action).ok().and_then(|(_, end)| end).filter(|_| matches!(action, Action::DragAt { .. }));
        for one in [target, end] {
            let nearby = one.map(|element| self.nearby(element)).unwrap_or_default();
            all.extend(nearby.into_iter().filter(|text| is_price(text)));
        }
        all.extend(self.question(target));
        all
    }

    /// Where in the window the chosen place lies, for the user, who has to decide about it.
    pub fn place_in_words(&self, spot: &Spot) -> String {
        let Some(window) = &self.tree.window else { return String::new() };
        let third = |place: f64, start: f64, length: f64| (((place - start) / length * 3.0).max(0.0) as usize).min(2);
        let (down, across) = (third(spot.at.y, window.frame.y, window.frame.height), third(spot.at.x, window.frame.x, window.frame.width));
        let words = [["top left", "top", "top right"], ["left", "middle", "right"], ["bottom left", "bottom", "bottom right"]][down][across];
        // A place in the Dock or the menu bar lies on no window.
        let is_screen = self.view.as_ref().is_some_and(|view| view.is_screen && view.picture.captured == window.frame);
        format!("{words} of the {}", if is_screen { "screen" } else { "window" })
    }

    /// Where the pointer has to go for this control: the middle of the part that can be seen.
    pub fn middle(element: &Element) -> Option<Point> {
        element.visible.map(|visible| visible.center())
    }
}

impl Found {
    fn as_file(&self) -> File<'_> {
        File { path: &self.path, is_folder: self.is_folder, is_program: self.is_program }
    }
}

/// By the same measure as the rules have for a name.
pub(crate) fn is_unnamed(element: &Element) -> bool {
    has_no_name(std::iter::once(&element.label).chain(&element.names).map(String::as_str))
}

pub(crate) fn as_target(element: &Element) -> Target {
    Target {
        role: element.role,
        label: element.label.clone(),
        names: element.names.clone(),
        value: element.value.clone().unwrap_or_default(),
        identifier: element.identifier.clone().unwrap_or_default(),
        around: element.around.clone(),
        is_search: element.is_search,
        leads_to: element.leads_to.clone(),
    }
}

/// "2:14" or "2 minutes 14 seconds of 10 minutes", and no other number.
fn is_time(value: &str) -> bool {
    let value = value.to_lowercase();
    let mut words = value.split(|sign: char| sign.is_whitespace() || sign == ':' || sign == '/').filter(|word| !word.is_empty()).peekable();
    let is_word = |word: &str| matches!(word, "hour" | "hours" | "minute" | "minutes" | "second" | "seconds" | "of");
    words.peek().is_some()
        && words.clone().all(|word| word.bytes().all(|sign| sign.is_ascii_digit()) || is_word(word.trim_end_matches(',')))
        && (value.contains(':') || words.any(|word| is_word(word.trim_end_matches(','))))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_player_without_a_film_is_still_loading() {
        let page = |label: &str| Element { in_page: true, ..helios_test::control(Role::Group, label, 3) };
        let address = Element { value: Some("youtube.com/watch?v=x".into()), ..helios_test::control(Role::Field, "Address and search bar", 1) };
        let is_loading = |more: Vec<Element>| {
            let mut scene = scene("com.google.Chrome", vec![address.clone(), page("YouTube Video Player")]);
            scene.tree.elements.extend(more);
            scene.is_loading()
        };
        assert!(is_loading(vec![page("Unable to play media.")]));
        assert!(!is_loading(vec![page("Play")]));
        assert!(!is_loading((0..50).map(|_| page("Comment")).chain([page("Unable to play media.")]).collect()), "the page is there: now it is so");
    }

    #[test]
    fn a_page_that_is_one_drawing_is_not_loading_for_ever() {
        let address = Element { value: Some("game.example/play".into()), ..helios_test::control(Role::Field, "Address and search bar", 1) };
        let with = |more: Vec<Element>| scene("com.google.Chrome", [vec![address.clone()], more].concat()).is_only_drawn();
        let button = |label: &str| helios_test::control(Role::Button, label, 2);
        let page = || helios_test::control(Role::Area, "Corridor", 3);
        assert!(with(vec![button("Reload"), page()]));
        assert!(!with(vec![button("Stop"), page()]) && !with(vec![page()]), "it is still on its way, or nobody knows");
        assert!(!with(vec![button("Reload"), page(), Element { in_page: true, ..button("Play") }]), "here something is listed");
        assert!(!with(vec![button("Reload")]), "without the page itself the browser has not listed anything yet");
    }

    #[test]
    fn a_page_the_browser_could_not_reach_is_told_by_its_code() {
        let page = |role: Role, label: &str| Element { in_page: true, ..helios_test::control(role, label, 3) };
        let is_cut_off = |elements: Vec<Element>| scene("com.google.Chrome", elements).is_cut_off();
        for code in ["DNS_PROBE_STARTED", "ERR_INTERNET_DISCONNECTED", "ERR_CONNECTION_TIMED_OUT"] {
            assert!(is_cut_off(vec![page(Role::Heading, "This site can’t be reached"), page(Role::Text, code)]), "{code}");
        }
        assert!(!is_cut_off(vec![page(Role::Text, "What does ERR_TIMED_OUT mean?")]), "somebody writes about it");
        assert!(!is_cut_off(vec![helios_test::control(Role::Text, "ERR_TIMED_OUT", 3)]), "not in a page");
        assert!(!is_cut_off((0..50).map(|_| page(Role::Text, "ERR_TIMED_OUT")).collect()), "a whole page of it");
        assert!(!scene("com.apple.TextEdit", vec![page(Role::Text, "ERR_TIMED_OUT")]).is_cut_off(), "no browser");
    }

    #[test]
    fn a_film_that_goes_on_changes_nothing_the_user_agreed_to() {
        for value in ["2:14", "0:03 / 10:00", "2 minutes 14 seconds of 10 minutes, 5 seconds", "1 hour, 2 minutes"] {
            assert!(is_time(value), "{value}");
        }
        for value in ["", "50", "5 dollars", "$2:14", "12 of them", "2 minutes for 5 euros"] {
            assert!(!is_time(value), "{value}");
        }
    }

    use super::*;
    use helios_actions::{Category, Combo, Level};
    use helios_platform::{App, NativeElement, WindowRef};
    use std::{fs, sync::Arc};

    struct Nothing;
    impl NativeElement for Nothing {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }
    fn element(role: Role, label: &str) -> Element {
        let frame = Rect::new(10.0, 10.0, 80.0, 20.0);
        Element {
            role,
            label: label.into(),
            names: vec![],
            value: None,
            frame,
            visible: Some(frame),
            states: vec![],
            actions: vec![],
            identifier: None,
            depth: 0,
            hidden_rows: 0,
            is_search: false,
            in_page: false,
            page: String::new(),
            is_sure: true,
            around: "window".into(),
            file: None,
            leads_to: String::new(),
            native: Arc::new(Nothing),
        }
    }
    fn scene(app: &str, elements: Vec<Element>) -> Scene {
        let window = WindowRef { number: 0, title: "Window".into(), frame: Rect::new(0.0, 0.0, 800.0, 600.0), is_dialog: false };
        let app = App { pid: 7, id: AppId(app.into()), name: "App".into() };
        Scene::new(Tree {
            app,
            window: Some(window),
            menu: vec!["File".into()],
            elements,
            default_button: None,
            menu_is_open: false,
            truncated: false,
            skipped: false,
            has_vault: false,
            beside: vec![],
            is_unsure: false,
        })
    }
    fn moment() -> Moment {
        Moment { is_english: true, is_expected_app: true, own_pid: 1, ..Moment::default() }
    }
    fn click(id: &str) -> Action {
        Action::Click(id.into())
    }
    fn press(keys: &str) -> Action {
        Action::Press { keys: Combo::parse(keys).unwrap(), times: 1 }
    }
    fn judge(scene: &Scene, action: Action) -> (Level, Category) {
        let assessment = scene.assess(&action, None, &moment()).unwrap();
        (assessment.level, assessment.category)
    }
    const LOW: (Level, Category) = (Level::Low, Category::Nothing);
    const TEXTEDIT: &str = "com.apple.TextEdit";
    const FINDER: &str = "com.apple.finder";

    /// A folder with links resolved, because macOS keeps its temporary files behind one.
    struct Place(PathBuf);
    impl Place {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().canonicalize().unwrap().join(format!("helios-scene-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
        fn file(&self, name: &str) -> PathBuf {
            fs::write(self.0.join(name), "x").unwrap();
            self.0.join(name)
        }
        fn row(&self, name: &str, is_selected: bool) -> Element {
            Element { file: Some(self.0.join(name)), states: if is_selected { vec![State::Selected] } else { vec![] }, ..element(Role::Row, name) }
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn offers_what_can_be_used() {
        let disabled = Element { states: vec![State::Disabled], ..element(Role::Button, "Locked") };
        let scene = scene(
            TEXTEDIT,
            vec![element(Role::Button, "Save"), disabled, element(Role::Field, "Name"), element(Role::Text, "Hello"), element(Role::List, "Files")],
        );
        let choices = scene.choices();
        assert_eq!((choices.pressable, choices.editable, choices.scrollable), (vec!["e1".to_string(), "e3".into()], vec!["e3".into()], vec!["e5".into()]));
        assert_eq!((choices.any.len(), choices.has_menu, choices.can_point), (5, true, false));
        assert_eq!(scene.element("e4").unwrap().label, "Hello");
        for wrong in ["e0", "e6", "4", "", "e-1"] {
            assert!(scene.element(wrong).is_none(), "{wrong}");
        }
        assert_eq!(scene.assess(&click("e9"), None, &moment()).unwrap_err().code, ErrorCode::TargetGone);
    }

    #[test]
    fn judges_by_what_is_on_the_screen() {
        let hidden = Element { names: vec!["Delete all".into()], ..element(Role::Button, "Next") };
        let price = element(Role::Text, "Total €30.00");
        let far = Element { frame: Rect::new(600.0, 500.0, 50.0, 20.0), ..element(Role::Button, "OK") };
        let scene = scene(TEXTEDIT, vec![element(Role::Button, "Send"), hidden, element(Role::Button, "OK"), price, far, element(Role::Button, "Bold")]);
        assert_eq!(judge(&scene, click("e1")), (Level::Ask, Category::Send));
        assert_eq!(judge(&scene, click("e2")), (Level::Ask, Category::Delete), "its other name counts");
        assert_eq!((judge(&scene, click("e3")), judge(&scene, click("e5"))), ((Level::Ask, Category::Purchase), LOW), "a price beside it, and one far away");
        assert_eq!(judge(&scene, click("e6")), LOW);
    }

    #[test]
    fn what_nobody_knows_is_told() {
        let unsure = Element { is_sure: false, ..element(Role::Button, "Bold") };
        let mut here = scene(TEXTEDIT, vec![unsure, element(Role::Button, "Bold")]);
        assert_eq!((judge(&here, click("e1")), judge(&here, click("e2"))), ((Level::Ask, Category::Unknown), LOW));
        here.tree.is_unsure = true;
        assert_eq!(judge(&here, click("e2")), (Level::Ask, Category::Unknown), "perhaps it is a dialog");
        assert_eq!(judge(&scene(TEXTEDIT, vec![element(Role::Button, "Bold")]), press("return")), (Level::Ask, Category::Unknown), "nothing has the keyboard");
        let mut own = scene(TEXTEDIT, vec![element(Role::Button, "Bold")]);
        own.tree.app.pid = 1;
        assert_eq!(judge(&own, click("e1")), (Level::Never, Category::OwnWindow));
        assert_eq!(judge(&own, press("return")), (Level::Never, Category::OwnWindow));
        // Whoever speaks to Helios often has its window in front.
        assert_eq!(judge(&own, Action::OpenApp("Safari".into())), LOW, "that leaves it");
    }

    #[test]
    fn in_a_menu_the_chosen_item_counts() {
        let send = Element { states: vec![State::Selected], ..element(Role::MenuItem, "Send") };
        let area = Element { states: vec![State::Focused], ..element(Role::TextArea, "Text") };
        let mut scene = scene(TEXTEDIT, vec![send, element(Role::MenuItem, "Bold"), area]);
        assert_eq!(judge(&scene, press("return")), LOW, "the menu is closed");
        scene.tree.menu_is_open = true;
        assert_eq!(judge(&scene, press("return")), (Level::Ask, Category::Send));
        scene.tree.elements.remove(0);
        assert_eq!(judge(&scene, press("return")), (Level::Ask, Category::Unknown), "nothing is chosen");
    }

    #[test]
    fn looks_at_the_real_files() {
        let place = Place::new("files");
        for name in ["a.pdf", "b.pdf", "evil.command"] {
            place.file(name);
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(place.0.join("evil.command"), place.0.join("letter.pdf")).unwrap();
        let double = || Action::DoubleClick("e1".into());
        let one = |name: &str, is_selected| place.row(name, is_selected);
        assert_eq!(judge(&scene(FINDER, vec![one("a.pdf", false)]), double()), LOW);
        assert_eq!(judge(&scene(FINDER, vec![one("evil.command", false)]), double()), (Level::Ask, Category::Terminal));
        assert_eq!(judge(&scene(FINDER, vec![one("letter.pdf", false)]), double()), (Level::Ask, Category::Terminal), "where the link leads");
        assert_eq!(judge(&scene(FINDER, vec![one("missing.pdf", false)]), double()), (Level::Ask, Category::Install));
        // All that are selected are opened together.
        let two = scene(FINDER, vec![one("a.pdf", true), one("evil.command", true)]);
        assert_eq!((judge(&two, double()).0, judge(&two, press("cmd+o")).0), (Level::Ask, Level::Ask));
        let mut good = scene(FINDER, vec![one("a.pdf", true), one("b.pdf", true)]);
        assert_eq!((judge(&good, double()), judge(&good, press("cmd+down"))), (LOW, LOW));
        good.tree.truncated = true;
        assert_eq!(judge(&good, press("cmd+down")), (Level::Ask, Category::Install), "there may be more further down");
        assert_eq!(judge(&two, Action::OpenPath(place.0.join("a.pdf").to_string_lossy().into())), LOW);
        assert_eq!(judge(&two, Action::OpenPath(place.0.join("evil.command").to_string_lossy().into())), (Level::Ask, Category::Terminal));
    }

    #[cfg(unix)]
    #[test]
    fn knows_a_program_by_what_it_is() {
        use std::os::unix::fs::PermissionsExt;
        let place = Place::new("programs");
        let tool = place.file("report.pdf");
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        fs::create_dir_all(place.0.join("Notes.bundle/Contents")).unwrap();
        fs::write(place.0.join("Notes.bundle/Contents/a.txt"), "x").unwrap();
        let is_program = |name: &str| on_disk(&place.0.join(name)).unwrap().is_program;
        assert!(is_program("report.pdf") && is_program("Notes.bundle") && is_program("Notes.bundle/Contents/a.txt"));
        place.file("plain.txt");
        assert!(!is_program("plain.txt") && !on_disk(&place.0).unwrap().is_program && on_disk(&place.0).unwrap().is_folder);
    }

    #[test]
    fn a_save_panel_is_noticed() {
        let name =
            Element { identifier: Some(SAVE_NAME.into()), value: Some("letter".into()), states: vec![State::Focused], ..element(Role::Field, "Save As:") };
        let mut scene = scene(TEXTEDIT, vec![name, element(Role::Button, "Save"), element(Role::Button, "Cancel")]);
        scene.tree.window.as_mut().unwrap().is_dialog = true;
        assert_eq!(judge(&scene, click("e2")), (Level::Ask, Category::Install), "nobody knows into which folder");
        assert_eq!(judge(&scene, click("e3")), LOW);
        // The small one names its folder and lists nothing. What is saved still has to be a document.
        for (place, name, says) in [
            ("Documents", "letter", LOW),
            ("Documents", "go.command", (Level::Ask, Category::Terminal)),
            ("LaunchAgents", "letter", (Level::Ask, Category::Install)),
            ("Recent things", "letter", (Level::Ask, Category::Install)),
        ] {
            scene.tree.elements.truncate(3);
            scene.tree.elements.push(Element { value: Some(place.into()), ..element(Role::Popup, "Where:") });
            scene.tree.elements[0].value = Some(name.into());
            if home("~/Documents").is_dir() {
                assert_eq!(judge(&scene, click("e2")), says, "{place} {name}");
                // The return key in the line for the name presses "Save", whether the window says so or not.
                let types = Action::Type { on: "e1".into(), text: format!("{name}\n"), replace: true };
                assert_eq!(judge(&scene, types), says, "{place} {name} and return");
            }
        }
    }
}
