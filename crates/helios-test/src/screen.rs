//! A screen with one window that does what the test says, also at the worst moment.
use helios_core::{ErrorCode, Point, Problem, Rect, Result};
use helios_platform::{
    Action, App, AppId, Apps, Beside, Element, Limits, MenuCommand, NativeElement, Recheck, Role, ScreenReader, Shown, State, Surroundings, Tree, Value, Vault,
    WindowMark, WindowRef, WindowThere,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

type Change = Box<dyn FnMut(&mut World) + Send>;

/// Another app beside the one of `tree`, on its own part of the screen.
pub struct Other {
    pub app: App,
    pub area: Rect,
    /// None for what stands in a bar, such as the Dock.
    pub window: Option<WindowRef>,
    pub elements: Vec<Element>,
}

/// Everything there is. Tests change it directly.
pub struct World {
    /// The names of controls are in another language than English.
    pub is_foreign: bool,
    pub tree: Tree,
    pub others: Vec<Other>,
    /// Apps that were in front before another one was opened. They go on running, as on a real computer.
    pub behind: Vec<App>,
    pub front: App,
    pub installed: Vec<(AppId, String, PathBuf)>,
    /// Apps that hand out passwords, as the system knows it.
    pub vaults: Vec<AppId>,
    /// The file that the window in front shows.
    pub document: Option<PathBuf>,
    /// Whether a window of the app of `tree` shows a password vault. In front, it cannot be read.
    pub vault: Vault,
    /// What is found when it is asked anew, if the page has changed meanwhile.
    pub vault_now: Option<Vault>,
    /// The same for other apps than that of `tree`, by their process.
    pub vaults_beside: Vec<(u32, Vault)>,
    /// The processes with a window on the display. None: nobody can say.
    pub on_display: Option<Vec<u32>>,
    /// The permission to control apps is missing, as the reader notices it.
    pub is_forbidden: bool,
    /// So many questions the app does not answer, because it hangs.
    pub hangs: usize,
    pub clipboard: Option<String>,
    pub secret: bool,
    /// Who gets a click. None: the app in front.
    pub owner: Option<u32>,
    /// How many windows the app has open.
    pub windows_open: Option<usize>,
    /// This one draws the windows in which files are chosen.
    pub picker: Option<u32>,
    /// So many times another app still lies over everything, as right after an app was brought to the front.
    pub covered: usize,
    /// The app changes what is put into a field, as some do with quotes and spaces.
    pub tidies: bool,
    /// What lies at a point cannot be read.
    pub is_mute: bool,
    /// Something that no list tells of lies over everything.
    pub lies_there: Option<Element>,
    /// As a Mac does: at a place, a box that only holds other things is not the answer.
    pub skips_boxes: bool,
    /// What lies in this part cannot be read, while the window there still can be.
    pub unreadable_at: Option<Rect>,
    /// The app names nothing that lies in this part, while the list knows of it.
    pub silent_at: Option<Rect>,
    /// What lies at a place that is only words or a picture is told as seen words, as a Mac does. Asked about again, it is what it is.
    pub words_are_seen: bool,
    /// Another window of the same app lies over its own part of the first one.
    pub window_above: Option<WindowRef>,
    /// Which window it is that is read.
    pub window_mark: u64,
    /// A floating panel among the windows beside: it lies above all others, and raising it does not make it the active one.
    pub floats: Option<u64>,
    /// Marks the reader has let go.
    pub forgotten: Vec<u64>,
    /// Whether the uppermost window asks something cannot be read.
    pub window_is_unsure: bool,
    /// The system has a question of its own on the screen.
    pub system_asks: bool,
    /// Another app lies over this part.
    pub covers: Option<Rect>,
    /// Apps that do not take a text as a whole.
    pub only_keys: bool,
    /// So many looks at a control pass before a text that was put in stands there.
    pub late: usize,
    pub on_its_way: Option<(String, String)>,
    /// The app is so busy that it does not answer questions about a control.
    pub is_busy: bool,
    /// Takes the keyboard whenever something else should get it.
    pub thief: Option<String>,
    /// A browser that shows its page only after it was asked, and then so many readings later.
    pub asleep: Option<(usize, Vec<Element>)>,
    pub is_waking: bool,
    /// What the whole page says. It can be read once something of the page is listed.
    pub says: String,
    /// What the menu bar of the app of `tree` offers.
    pub commands: Vec<MenuCommand>,
    /// A small window beside the first one, with its title.
    pub beside: Option<(String, Vec<Element>)>,
    /// A song that runs since then, at so many beats in a minute. "bar" and "beat" show where it is.
    pub song: Option<(Instant, u32)>,
    /// Values are told as the reader tells them: one line, and cut. Only `whole_text` has all of it.
    pub cuts: bool,
    /// Fields of these names do not say what they hold.
    pub unreadable: Vec<String>,
    pub log: Vec<String>,
    /// What happens when a control with this name is pressed.
    pub on_press: Vec<(String, Change)>,
    /// Runs before the reading with this number, counted from now.
    pub before_read: Vec<(usize, Change)>,
}

pub struct FakeScreen(Mutex<World>);

/// Its name, and the window it was put into beside the first one. 0 for all others.
struct Name(String, u64);
impl NativeElement for Name {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A control at a place of its own. Its name is also how the screen finds it again.
pub fn control(role: Role, label: &str, place: u16) -> Element {
    let frame = Rect::new(20.0, 20.0 + 30.0 * f64::from(place), 100.0, 20.0);
    Element {
        role,
        label: label.into(),
        names: vec![],
        value: matches!(role, Role::Field | Role::TextArea).then(String::new),
        frame,
        visible: Some(frame),
        states: vec![],
        actions: if role == Role::Button { vec![Action::Press] } else { vec![] },
        identifier: None,
        depth: 0,
        hidden_rows: 0,
        is_search: false,
        in_page: false,
        page: String::new(),
        is_sure: true,
        around: "window/group".into(),
        file: None,
        leads_to: String::new(),
        native: Arc::new(Name(label.into(), 0)),
    }
}

impl FakeScreen {
    pub fn new(app: &str, name: &str, elements: Vec<Element>) -> Arc<Self> {
        let app = App { pid: 7, id: AppId(app.into()), name: name.into() };
        let window = WindowRef { number: 0, title: "Window".into(), frame: Rect::new(0.0, 0.0, 800.0, 600.0), is_dialog: false };
        let menu = vec!["File".into()];
        let tree = Tree {
            app: app.clone(),
            window: Some(window),
            menu,
            elements,
            default_button: None,
            menu_is_open: false,
            truncated: false,
            skipped: false,
            is_unsure: false,
            has_vault: false,
            beside: vec![],
        };
        let world = World {
            is_foreign: false,
            tree,
            others: vec![],
            behind: vec![],
            front: app,
            installed: vec![],
            vaults: vec![],
            document: None,
            vault: Vault::No,
            vault_now: None,
            vaults_beside: vec![],
            on_display: None,
            is_forbidden: false,
            hangs: 0,
            clipboard: None,
            secret: false,
            owner: None,
            picker: None,
            windows_open: None,
            covered: 0,
            tidies: false,
            is_mute: false,
            lies_there: None,
            skips_boxes: false,
            unreadable_at: None,
            silent_at: None,
            words_are_seen: false,
            window_above: None,
            window_mark: 1,
            floats: None,
            forgotten: vec![],
            window_is_unsure: false,
            system_asks: false,
            covers: None,
            only_keys: false,
            late: 0,
            on_its_way: None,
            is_busy: false,
            thief: None,
            asleep: None,
            is_waking: false,
            says: String::new(),
            commands: vec![],
            beside: None,
            song: None,
            cuts: false,
            unreadable: vec![],
            log: vec![],
            on_press: vec![],
            before_read: vec![],
        };
        Arc::new(Self(Mutex::new(world)))
    }
    /// What is typed goes into the field that has the keyboard, as in a real app: cmd+a and then a letter replaces all of it, shift+return is a new line.
    pub fn takes_keys_of(self: &Arc<Self>, input: &crate::FakeInput) {
        let (screen, held) = (self.clone(), Mutex::new((Vec::<String>::new(), false)));
        input.on_line(move |line| {
            let mut held = held.lock().unwrap_or_else(|broken| broken.into_inner());
            if let Some(key) = line.strip_suffix(" up") {
                held.0.retain(|other| other != key);
                return;
            }
            let has = |key: &str| held.0.iter().any(|other| other == key);
            let typed = match (line.strip_prefix("text "), line.strip_suffix(" down")) {
                (Some(letter), _) => letter.to_string(),
                (_, Some("a")) if has("cmd") => {
                    held.1 = true;
                    return;
                }
                (_, Some("return")) if has("shift") => "\n".into(),
                (_, Some("delete")) => String::new(),
                (_, Some(key)) => {
                    held.0.push(key.into());
                    return;
                }
                _ => return,
            };
            let is_all = std::mem::take(&mut held.1);
            let mut world = screen.world();
            let focused = world.tree.elements.iter_mut().find(|element| element.states.contains(&State::Focused));
            if let Some(field) = focused.filter(|field| matches!(field.role, Role::Field | Role::TextArea)) {
                let value = field.value.get_or_insert_default();
                if is_all {
                    value.clear();
                }
                value.push_str(&typed);
            }
        });
    }
    pub fn world(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.world().log)
    }
    /// A click at this place presses the button of an app that lies there. What is in a page is pressed by its name, and here the tests say themselves what comes of a click.
    pub fn is_clicked(&self, at: Point) {
        let mut world = self.world();
        let lies_there = {
            let uppermost = world.uppermost(at).map_or(world.tree.elements.as_slice(), |(_, _, elements)| elements);
            let is_it = |element: &&Element| {
                element.frame.contains(at)
                    && !element.in_page
                    && matches!(element.role, Role::Button | Role::Popup | Role::Image)
                    && element.actions.contains(&Action::Press)
                    && !element.states.contains(&State::Disabled)
            };
            uppermost.iter().find(is_it).cloned()
        };
        if let Some(element) = lies_there {
            world.log.push(format!("press {}", called(&element)).to_lowercase());
            world.press(name(&element));
        }
    }
    pub fn on_press(&self, name: &str, change: impl FnMut(&mut World) + Send + 'static) {
        self.world().on_press.push((name.into(), Box::new(change)));
    }
    /// 1 is the next reading.
    pub fn before_read(&self, number: usize, change: impl FnMut(&mut World) + Send + 'static) {
        self.world().before_read.push((number, Box::new(change)));
    }
}

impl World {
    /// Another window of the app of `tree` opens, to the right of the middle of the first one, where the active one lies over it.
    /// Its mark is 2 or more; 1 is the first window.
    pub fn open_beside(&mut self, mark: u64, title: &str, elements: Vec<Element>) {
        let shift = |rect: Rect| Rect { x: rect.x + 400.0, ..rect };
        let elements = elements.into_iter().map(|element| Element {
            frame: shift(element.frame),
            visible: element.visible.map(shift),
            native: Arc::new(Name(element.label.clone(), mark)),
            ..element
        });
        self.tree.beside.push(Beside {
            mark: WindowMark(mark),
            window: WindowRef { number: 0, title: title.into(), frame: Rect::new(400.0, 0.0, 400.0, 600.0), is_dialog: false },
            shown: Shown::Read,
            elements: elements.collect(),
            default_button: None,
            truncated: false,
            skipped: false,
            is_unsure: false,
            has_vault: false,
        });
    }
    pub fn beside(&mut self, mark: u64) -> &mut Beside {
        self.tree.beside.iter_mut().find(|one| one.mark == WindowMark(mark)).expect("no such window")
    }
    pub fn close_beside(&mut self, mark: u64) {
        self.tree.beside.retain(|one| one.mark != WindowMark(mark));
    }
    /// The window of the app of `tree` that lies uppermost there, with what is in it.
    fn uppermost(&self, point: Point) -> Option<(WindowMark, WindowRef, &[Element])> {
        if let Some(above) = self.window_above.as_ref().filter(|above| above.frame.contains(point)) {
            return Some((WindowMark(99), above.clone(), &[]));
        }
        let is_there = |one: &&Beside| one.shown != Shown::PutAway && one.window.frame.contains(point);
        let floating = self.tree.beside.iter().filter(is_there).find(|one| Some(one.mark.0) == self.floats);
        let own = self.tree.window.clone().filter(|window| window.frame.contains(point));
        let own = own.map(|window| (WindowMark(self.window_mark), window, self.tree.elements.as_slice()));
        floating.map(told).or(own).or_else(|| self.tree.beside.iter().find(is_there).map(told))
    }
    /// The one that is meant: of two with one name the very one, if it has not moved.
    fn very(&mut self, element: &Element) -> Option<Element> {
        let is_own = |one: &&Element| name(one) == name(element) && window_of(one) == window_of(element);
        let all = || self.tree.elements.iter().chain(self.tree.beside.iter().flat_map(|beside| &beside.elements));
        let same = all().filter(is_own).find(|one| one.role == element.role && one.frame == element.frame);
        let found = same.or_else(|| all().find(is_own)).cloned();
        // What stands in a bar or in another app is found by its name alone.
        found.or_else(|| self.others.iter().flat_map(|other| &other.elements).find(|one| name(one) == name(element)).cloned())
    }

    fn other(&self, pid: u32) -> Option<&Other> {
        self.others.iter().find(|other| other.app.pid == pid)
    }
    pub fn find(&mut self, name: &str) -> Option<&mut Element> {
        let beside = self.tree.beside.iter_mut().flat_map(|beside| &mut beside.elements);
        let others = self.others.iter_mut().flat_map(|other| &mut other.elements);
        self.tree.elements.iter_mut().chain(beside).chain(others).find(|element| element.label == name)
    }
    pub fn focus(&mut self, name: &str) {
        for element in &mut self.tree.elements {
            element.states.retain(|state| *state != State::Focused);
            if element.label == name {
                element.states.push(State::Focused);
            }
        }
    }
    /// The text that was put in stands there now.
    pub fn arrive(&mut self) {
        if let Some((name, text)) = self.on_its_way.take()
            && let Some(element) = self.find(&name)
        {
            element.value = Some(text);
        }
    }
    fn press(&mut self, name: &str) {
        let mut all = std::mem::take(&mut self.on_press);
        for (_, change) in all.iter_mut().filter(|(wanted, _)| wanted == name) {
            change(self);
        }
        all.append(&mut self.on_press);
        self.on_press = all;
    }
}

fn name(element: &Element) -> &str {
    element.native.as_any().downcast_ref::<Name>().map_or("", |name| &name.0)
}
fn window_of(element: &Element) -> u64 {
    element.native.as_any().downcast_ref::<Name>().map_or(0, |name| name.1)
}
fn told(one: &Beside) -> (WindowMark, WindowRef, &[Element]) {
    (one.mark, one.window.clone(), one.elements.as_slice())
}
/// For the log. What is done in a window beside the first one says in which.
fn called(element: &Element) -> String {
    match window_of(element) {
        0 => name(element).into(),
        window => format!("{} in window {window}", name(element)),
    }
}

fn cut(element: &mut Element) {
    if let Some(value) = &mut element.value {
        *value = value.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
    }
}

impl ScreenReader for FakeScreen {
    fn read(&self, app: &App, _: Limits) -> Result<Tree> {
        let mut world = self.world();
        let mut all = std::mem::take(&mut world.before_read);
        all.iter_mut().for_each(|(number, _)| *number -= 1);
        let (now, later): (Vec<_>, Vec<_>) = all.into_iter().partition(|(number, _)| *number == 0);
        world.before_read = later;
        for (_, mut change) in now {
            change(&mut world);
        }
        if world.is_waking {
            match world.asleep.take() {
                Some((0, page)) => world.tree.elements.extend(page),
                Some((left, page)) => world.asleep = Some((left - 1, page)),
                None => {}
            }
        }
        if world.hangs > 0 {
            return Err(Problem::new(ErrorCode::Unsupported));
        }
        if world.is_forbidden {
            return Err(Problem::about(ErrorCode::ControlNotAllowed, &app.name));
        }
        if app.pid == world.tree.app.pid {
            if world.vault == Vault::InFront {
                return Err(Problem::new(ErrorCode::VaultInFront));
            }
            let mut tree = world.tree.clone();
            if world.cuts {
                tree.elements.iter_mut().for_each(cut);
            }
            return Ok(tree);
        }
        let other = world.other(app.pid).ok_or_else(|| Problem::about(ErrorCode::AppNotFound, &app.name))?;
        let (app, window, elements) = (other.app.clone(), other.window.clone(), other.elements.clone());
        Ok(Tree { app, window, elements, menu: vec![], default_button: None, menu_is_open: false, beside: vec![], ..world.tree.clone() })
    }
    fn recheck(&self, element: &Element) -> Recheck {
        if self.look_again(element).is_some() { Recheck::Same } else { Recheck::Gone }
    }
    fn look_again(&self, element: &Element) -> Option<Element> {
        let mut world = self.world();
        world.late = world.late.saturating_sub(1);
        if world.late == 0 {
            world.arrive();
        }
        if let Some((start, bpm)) = world.song.filter(|(start, _)| Instant::now() > *start) {
            let beats = (start.elapsed().as_secs_f64() * f64::from(bpm) / 60.0) as u32;
            let shown = match name(element) {
                "bar" => Some(beats / 4 + 1),
                "beat" => Some(beats % 4 + 1),
                _ => None,
            };
            if let Some(shown) = shown {
                return Some(Element { value: Some(shown.to_string()), ..element.clone() });
            }
        }
        let cuts = world.cuts;
        let mut found = if world.is_busy { None } else { world.very(element) };
        found.iter_mut().filter(|_| cuts).for_each(cut);
        found
    }
    fn windows(&self, _: &App) -> Option<usize> {
        self.world().windows_open
    }
    fn document(&self, _: &App) -> Option<PathBuf> {
        self.world().document.clone()
    }
    fn whole_text(&self, element: &Element) -> Option<String> {
        let mut world = self.world();
        let is_field = matches!(element.role, Role::Field | Role::TextArea);
        let is_mute = world.unreadable.iter().any(|one| one == name(element));
        let found = world.very(element).filter(|found| is_field && found.role != Role::SecureField && !is_mute);
        found.map(|found| found.value.clone().unwrap_or_default())
    }
    fn window_named(&self, _: &App, title: &str) -> Option<Vec<Element>> {
        self.world().beside.clone().filter(|(name, _)| name == title).map(|(_, all)| all)
    }
    fn perform(&self, element: &Element, action: Action) -> Result<()> {
        let mut world = self.world();
        world.log.push(format!("{action:?} {}", called(element)).to_lowercase());
        world.press(name(element));
        Ok(())
    }
    fn set(&self, element: &Element, value: Value) -> Result<()> {
        let mut world = self.world();
        match value {
            Value::Text(_) if world.only_keys => return Err(Problem::new(ErrorCode::Unsupported)),
            Value::Text(text) => {
                world.log.push(format!("set {} {text}", called(element)));
                let text = if world.tidies { text.to_uppercase() } else { text };
                world.on_its_way = Some((name(element).into(), text));
                if world.late == 0 {
                    world.arrive();
                }
            }
            Value::Number(number) => {
                world.log.push(format!("set {} {number}", name(element)));
                if !world.only_keys
                    && let Some(element) = world.find(name(element))
                {
                    element.value = Some(number.to_string());
                }
            }
            Value::Flag(_) => {
                world.log.push(format!("focus {}", called(element)));
                let gets_it = world.thief.clone().unwrap_or_else(|| name(element).into());
                world.focus(&gets_it);
            }
        }
        Ok(())
    }
    fn menu_list(&self, app: &App) -> Result<Vec<MenuCommand>> {
        let world = self.world();
        Ok(if app.pid == world.tree.app.pid { world.commands.clone() } else { vec![] })
    }
    fn menu_item(&self, _: &App, path: &[String]) -> Result<Option<Element>> {
        let last = path.last().cloned().unwrap_or_default();
        Ok((!last.starts_with("No ")).then(|| Element { visible: None, ..control(Role::MenuItem, &last, 0) }))
    }
    fn notice_menu(&self, _: &App, _: Point) -> bool {
        self.world().log.push("notice menu".into());
        true
    }
    fn at(&self, app: &App, point: Point) -> Result<Option<Element>> {
        let world = self.world();
        if world.is_mute || world.unreadable_at.is_some_and(|part| part.contains(point)) {
            return Err(Problem::new(ErrorCode::TargetGone));
        }
        if world.lies_there.is_some() {
            return Ok(world.lies_there.clone());
        }
        if world.silent_at.is_some_and(|part| part.contains(point)) {
            return Ok(None);
        }
        let uppermost = || world.uppermost(point).map_or(world.tree.elements.as_slice(), |(_, _, elements)| elements);
        let elements = world.other(app.pid).map_or_else(uppermost, |other| other.elements.as_slice());
        let is_box = |element: &Element| matches!(element.role, Role::Group | Role::Area | Role::List | Role::Table);
        let mut found = elements.iter().find(|element| element.frame.contains(point) && !(world.skips_boxes && is_box(element))).cloned();
        if let Some(words) = found.as_mut().filter(|found| world.words_are_seen && matches!(found.role, Role::Text | Role::Heading | Role::Image)) {
            words.role = Role::SeenText;
        }
        Ok(found)
    }
    fn window_read(&self, app: &App) -> Option<WindowMark> {
        let world = self.world();
        if let Some(number) = world.others.iter().position(|other| other.app.pid == app.pid) {
            return world.others[number].window.as_ref().map(|_| WindowMark(50 + number as u64));
        }
        world.tree.window.as_ref().map(|_| WindowMark(world.window_mark))
    }
    fn window_at(&self, app: &App, point: Point) -> Option<WindowThere> {
        let world = self.world();
        if let Some(number) = world.others.iter().position(|other| other.app.pid == app.pid) {
            let window = world.others[number].window.clone()?;
            return Some(WindowThere { mark: WindowMark(50 + number as u64), window, is_unsure: false });
        }
        let (mark, window, _) = world.uppermost(point).filter(|_| !world.is_mute)?;
        Some(WindowThere { mark, window, is_unsure: world.window_is_unsure })
    }
    fn knows_window(&self, mark: WindowMark) -> bool {
        !self.world().forgotten.contains(&mark.0)
    }
    fn raise_window(&self, _: &App, mark: WindowMark) -> bool {
        let mut world = self.world();
        let world = &mut *world;
        let Some(place) = world.tree.beside.iter().position(|one| one.mark == mark) else { return mark.0 == world.window_mark };
        world.log.push(format!("raise window {}", mark.0));
        if world.floats == Some(mark.0) {
            return true;
        }
        let tree = &mut world.tree;
        let beside = &mut tree.beside[place];
        let Some(window) = &mut tree.window else { return false };
        std::mem::swap(window, &mut beside.window);
        std::mem::swap(&mut tree.elements, &mut beside.elements);
        std::mem::swap(&mut tree.default_button, &mut beside.default_button);
        std::mem::swap(&mut tree.is_unsure, &mut beside.is_unsure);
        let old = WindowMark(std::mem::replace(&mut world.window_mark, mark.0));
        beside.mark = old;
        true
    }
    fn raise(&self, app: &App, _: Point) -> bool {
        self.world().log.push(format!("raise {}", app.name));
        true
    }
    fn bars(&self, pids: &[u32]) -> Vec<(u32, Element)> {
        let world = self.world();
        let others = world.others.iter().filter(|other| pids.contains(&other.app.pid));
        others.flat_map(|other| other.elements.iter().map(|element| (other.app.pid, element.clone()))).collect()
    }
    fn symbols(&self, pids: &[u32], _: std::time::Duration, most: usize) -> Vec<(u32, Element)> {
        let world = self.world();
        let others = world.others.iter().filter(|other| other.window.is_none() && pids.contains(&other.app.pid));
        let symbols = others.flat_map(|other| other.elements.iter().map(|element| (other.app.pid, element.clone())));
        symbols.filter(|(_, element)| matches!(element.role, Role::Symbol | Role::Popup)).take(most).collect()
    }
    fn rest(&self, unused_for: std::time::Duration) {
        self.world().log.push(format!("rest {}", unused_for.as_secs()));
    }
    fn vault(&self, app: &App) -> Vault {
        let world = self.world();
        if app.pid == world.tree.app.pid { world.vault } else { Vault::No }
    }
    fn shown_on(&self, _: Rect) -> Option<Vec<u32>> {
        self.world().on_display.clone()
    }
    fn vault_now(&self, app: &App) -> Vault {
        let changed = {
            let world = self.world();
            let beside = world.vaults_beside.iter().find(|(pid, _)| *pid == app.pid).map(|(_, vault)| *vault);
            beside.or(world.vault_now.filter(|_| app.pid == world.tree.app.pid))
        };
        changed.unwrap_or_else(|| self.vault(app))
    }
    fn answers(&self, _: &App) -> bool {
        let mut world = self.world();
        let hangs = world.hangs > 0;
        world.hangs = world.hangs.saturating_sub(1);
        !hangs
    }
    fn page_text(&self, _: &App) -> Result<Option<String>> {
        let world = self.world();
        let has_page = world.tree.elements.iter().any(|element| element.in_page);
        if has_page { Ok(Some(world.says.clone())) } else { Err(Problem::new(ErrorCode::TargetGone)) }
    }
    fn wake(&self, _: &App) -> bool {
        let mut world = self.world();
        let is_asleep = world.asleep.is_some() && !world.is_waking;
        world.is_waking |= is_asleep;
        is_asleep
    }
}

impl Apps for FakeScreen {
    fn keeps_passwords(&self, app: &App) -> bool {
        self.world().vaults.contains(&app.id)
    }
    fn front(&self) -> Option<App> {
        Some(self.world().front.clone())
    }
    fn running(&self) -> Vec<App> {
        let world = self.world();
        std::iter::once(&world.tree.app).chain(world.others.iter().map(|other| &other.app)).chain(&world.behind).cloned().collect()
    }
    fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
        self.world().installed.clone()
    }
    fn activate(&self, app: &App) -> Result<()> {
        let mut world = self.world();
        world.log.push(format!("front {}", app.name));
        world.front = app.clone();
        world.press("front");
        Ok(())
    }
    fn open(&self, id: &AppId) -> Result<App> {
        let mut world = self.world();
        world.log.push(format!("open {}", id.0));
        let app = App { pid: 8, id: id.clone(), name: id.0.clone() };
        let before = std::mem::replace(&mut world.tree.app, app.clone());
        world.behind.push(before);
        world.front = app.clone();
        Ok(app)
    }
    fn force_quit(&self, app: &App) -> Result<()> {
        let mut world = self.world();
        world.log.push(format!("force quit {}", app.name));
        world.tree.app.pid = 0;
        world.hangs = 0;
        Ok(())
    }
    fn arrange(&self, app: &App, to: helios_platform::window::Area) -> Result<bool> {
        self.world().log.push(format!("arrange {}: {}", app.name, to.word()));
        Ok(true)
    }
    fn open_file(&self, path: &Path) -> Result<()> {
        let mut world = self.world();
        world.log.push(format!("open file {}", path.display()));
        world.press("open file");
        Ok(())
    }
    fn open_page(&self, address: &str) -> Result<()> {
        self.world().log.push(format!("open page {address}"));
        Ok(())
    }
    fn open_page_in(&self, browser: &App, address: &str) -> Result<()> {
        self.world().log.push(format!("open page {address} in {}", browser.name));
        Ok(())
    }
    /// The first one that is installed.
    fn usual_browser(&self) -> Option<AppId> {
        self.world().installed.first().map(|(id, ..)| id.clone())
    }
    fn is_elevated(&self, _: &App) -> bool {
        false
    }
}

impl Surroundings for FakeScreen {
    fn system_asks(&self) -> bool {
        self.world().system_asks
    }
    fn clipboard(&self) -> Option<String> {
        self.world().clipboard.clone()
    }
    fn is_secret_typed(&self) -> bool {
        self.world().secret
    }
    fn draws_file_pickers(&self, pid: u32) -> bool {
        self.world().picker == Some(pid)
    }
    fn owner_at(&self, at: Point) -> Option<u32> {
        let mut world = self.world();
        if world.covers.is_some_and(|part| part.contains(at)) {
            return Some(99);
        }
        if world.covered > 0 {
            world.covered -= 1;
            return Some(99);
        }
        let other = world.others.iter().find(|other| other.area.contains(at)).map(|other| other.app.pid);
        Some(other.or(world.owner).unwrap_or(world.front.pid))
    }
    fn is_english(&self) -> bool {
        !self.world().is_foreign
    }
    fn display_at(&self, _: Point) -> Option<Rect> {
        Some(Rect::new(0.0, 0.0, 1000.0, 800.0))
    }
}
