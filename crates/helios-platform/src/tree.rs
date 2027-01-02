//! How a window becomes a list of controls, the same on every system. Each system only says what a single thing on the screen is
//! and what is in it.
use crate::{Action, Element, Limits, NativeElement, Role, State};
use helios_core::Rect;
use std::{path::PathBuf, sync::Arc, time::Instant};

/// The name of a tab without the memory it takes: "News - Memory usage - 48 MB". That number changes all the time, and every
/// comparison would take it for another tab. Only a real number goes, so that nothing can be hidden behind these words.
pub fn steady_name(name: &str) -> &str {
    let Some((rest, usage)) = name.rsplit_once(" - Memory usage - ") else { return name };
    let is_number = |text: &str| !text.is_empty() && text.chars().all(|sign| sign.is_ascii_digit() || matches!(sign, '.' | ','));
    let is_usage = usage.trim().split_once([' ', '\u{a0}', '\u{202f}']).is_some_and(|(number, unit)| is_number(number) && matches!(unit, "KB" | "MB" | "GB"));
    if is_usage { rest } else { name }
}

/// What a browser says about a picture that nobody has named, in place of a name: a hint, or the picture itself written out. Several pictures are "called"
/// so, and a model that takes that for a name presses one of them.
/// Only for pictures, and only if there is nothing else in it: the rules have to see every word that somebody has written.
pub fn is_no_name(name: &str) -> bool {
    const HINTS: [&str; 7] = [
        "to get missing image descriptions, open the context menu",
        "this image isn't labeled. open the more options menu at the top right to get image descriptions",
        "no description available",
        "getting description",
        "appears to contain adult content. no description available",
        "unlabeled image",
        "unlabeled graphic",
    ];
    let name = name.trim().to_lowercase().replace('\u{2019}', "'");
    let is_written_out = ["data:image/", "/svg+xml", "svg+xml", "/png;base64,", "/jpeg;base64,", "/gif;base64,", "/webp;base64,"];
    HINTS.contains(&name.trim_end_matches(['.', '…'])) || !name.contains(char::is_whitespace) && is_written_out.iter().any(|start| name.starts_with(start))
}

/// One thing on the screen, as the system describes it. Empty words are fine.
#[derive(Clone)]
pub struct Thing {
    pub role: Role,
    /// Its names, the best first.
    pub names: Vec<String>,
    pub value: Option<String>,
    pub identifier: String,
    /// None or without a size: it only holds other things together.
    pub frame: Option<Rect>,
    pub states: Vec<State>,
    pub actions: Vec<Action>,
    pub is_search: bool,
    /// A web page. Everything in it was written by somebody else.
    pub is_page: bool,
    /// What does not fit into its frame cannot be seen.
    pub clips: bool,
    /// The window itself. Its name is known already.
    pub is_window: bool,
    /// The app itself, around all its windows.
    pub is_app: bool,
    /// Menus and popovers lie above everything and reach beyond what they belong to.
    pub is_overlay: bool,
    /// Scroll bars and the like. Nobody has to know about them.
    pub is_ornament: bool,
    /// Some of what it is called could not be read, although there is something.
    pub is_broken: bool,
    /// The file it stands for.
    pub file: Option<PathBuf>,
    /// Where a link leads, or the address of a page.
    pub leads_to: String,
    pub native: Arc<dyn NativeElement>,
}

pub trait Source {
    type Node: Clone;
    /// None if it is gone.
    fn look(&self, node: &Self::Node) -> Option<Thing>;
    /// What is in it, at most so many, and how many rows there are that are not on the screen. None if that could not be read,
    /// which is not the same as nothing.
    fn inside(&self, node: &Self::Node, thing: &Thing, most: u32) -> Option<(Vec<Self::Node>, u32)>;
}

/// What the rules get to see of a name, and what the model does.
const LONGEST_NAME: usize = 400;
const LONGEST_LABEL: usize = 80;
const LONGEST_VALUE: usize = 160;
pub const LONGEST_TEXT: usize = helios_actions::words::LONGEST_TEXT;
/// How many texts make up the name of a row, and how many things are looked at to find them.
const ROW_TEXTS: usize = 12;
/// Of a button or a link all of them count. One with more is a whole page of its own, and nobody knows what it does.
const COMMAND_TEXTS: usize = 20;
const ROW_LOOKS: u32 = 30;

/// What is around a control. The safety rules look here: in a terminal and on a web page the same key means something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    /// Kinds and names from the window inwards. Never shortened as a whole.
    pub around: String,
    pub in_page: bool,
    /// The address of the innermost page.
    pub page: String,
    /// False if it could not be followed up to the window. Then nobody knows, and the rules have to ask.
    pub is_sure: bool,
    /// What the window is called.
    pub window: String,
}
impl Context {
    pub fn window() -> Self {
        Self { around: "window".into(), in_page: false, page: String::new(), is_sure: true, window: String::new() }
    }
    pub fn unknown() -> Self {
        Self { around: String::new(), in_page: false, page: String::new(), is_sure: false, window: String::new() }
    }
    /// One step further in.
    pub fn enter(&mut self, thing: &Thing, label: &str) {
        self.around += &format!("/{:?}", thing.role).to_lowercase();
        // The title of a window or a page says what is in it and not what it is: "Terminal commands.txt" is no terminal.
        // Browsers repeat it on a group inside. In a title a clock may run, and then everything in there would seem to be something else.
        if thing.is_window {
            self.window = label.into();
        }
        let is_title = thing.is_window || thing.is_page || thing.role == Role::Group && !label.is_empty() && label == self.window;
        let title = if is_title { "" } else { label };
        for name in [title, &cut(&thing.identifier, LONGEST_LABEL)] {
            if !name.is_empty() {
                self.around += &format!(" {name}");
            }
        }
        if thing.is_page {
            self.in_page = true;
            self.page = thing.leads_to.clone();
        }
        self.is_sure &= !thing.is_broken;
    }
}

struct Walk<'a, S: Source> {
    source: &'a S,
    limits: Limits,
    end: Instant,
    visited: u32,
    is_cut: bool,
    /// Something that belongs to the name put together last could not be read.
    is_blurred: bool,
    /// A frame with a password vault was met.
    has_vault: bool,
    has_skipped: bool,
    found: Vec<Element>,
    /// Web pages are read last. A long one would leave no room for the tabs and buttons of the browser around it.
    pages: Vec<(S::Node, Place)>,
}

/// Where the walk is.
#[derive(Clone)]
struct Place {
    depth: u16,
    /// How deep it stands in the list, for the reader.
    indent: u16,
    seen: Rect,
    within: Context,
    /// The name of the control or row around it. The same words need not be listed again.
    said: Option<String>,
    /// It stands in a page that was put off and is read now.
    is_put_off: bool,
}

/// Larger than all displays together.
pub const EVERYWHERE: Rect = Rect { x: -1e5, y: -1e5, width: 2e5, height: 2e5 };

/// Keeps the lines of a text apart.
fn cut_lines(text: &str, most: usize) -> String {
    let text = text.replace("\r\n", "\n");
    if text.chars().count() <= most { text } else { text.chars().take(most - 1).chain(['…']).collect() }
}
fn cut(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most { line } else { line.chars().take(most - 1).chain(['…']).collect() }
}

/// What a text says.
fn words(thing: &Thing, label: &str) -> String {
    cut(thing.value.as_deref().filter(|value| !value.trim().is_empty()).unwrap_or(label), LONGEST_TEXT)
}

pub fn is_control(role: Role) -> bool {
    use Role::*;
    // No catch-all: a role that is added needs a decision here, or it is never listed and nobody learns its name.
    match role {
        Button | Link | Field | TextArea | SecureField | Checkbox | Radio | Popup | MenuItem | Tab | Row | Slider | Stepper | Disclosure | Symbol => true,
        Cell | Image | Text | Heading | List | Table | Area | Group | SeenText | Other => false,
    }
}
/// So deep in a heading a link is looked for.
const HEADING_LOOKS: u8 = 2;
/// Controls whose inside is only their own face.
fn is_closed(role: Role) -> bool {
    use Role::*;
    matches!(role, Button | Link | Field | TextArea | SecureField | Checkbox | Radio | Tab | Slider | Stepper | Symbol | Text | Heading)
}

/// Kind, name and place of a single control, found in the same way as by `read`. None if it is gone.
pub fn again<S: Source>(source: &S, node: &S::Node) -> Option<(Thing, String)> {
    let total = std::time::Duration::from_millis(500);
    let limits = Limits { visited: 1, listed: 1, depth: 1, children: ROW_LOOKS, total };
    let mut walk = Walk {
        source,
        limits,
        end: Instant::now() + total,
        visited: 0,
        is_cut: false,
        is_blurred: false,
        has_vault: false,
        has_skipped: false,
        found: vec![],
        pages: vec![],
    };
    let mut thing = source.look(node)?;
    let inside = source.inside(node, &thing, limits.children).map(|(inside, _)| inside);
    let label = walk.label(&thing, inside.as_deref());
    thing.is_broken |= walk.is_blurred;
    let label = if thing.role == Role::Text { words(&thing, &label) } else { label };
    Some((thing, label))
}

/// A control that is there but not on the screen, such as an item of a closed menu.
pub fn unseen(thing: Thing, label: String) -> Element {
    let names = thing.names.into_iter().filter(|name| !name.trim().is_empty() && *name != label).collect();
    Element {
        role: thing.role,
        label,
        names,
        value: None,
        frame: thing.frame.unwrap_or_default(),
        visible: None,
        states: thing.states,
        actions: thing.actions,
        identifier: Some(thing.identifier).filter(|identifier| !identifier.is_empty()),
        depth: 0,
        hidden_rows: 0,
        is_search: false,
        in_page: false,
        page: String::new(),
        is_sure: !thing.is_broken,
        around: "menu bar".into(),
        file: None,
        leads_to: String::new(),
        native: thing.native,
    }
}

/// Reads from the first root to the last. The second value is true if not everything could be read.
pub fn read<S: Source>(source: &S, roots: Vec<S::Node>, seen: Rect, within: Context, limits: Limits) -> (Vec<Element>, bool) {
    let (found, is_cut, ..) = read_noting_vaults(source, roots, seen, within, limits);
    (found, is_cut)
}

/// One thing by itself, without what is in it, to look at it again.
/// A whole page is read last, after everything around it, and that must not leave it out here.
pub fn alone<S: Source>(source: &S, node: &S::Node, seen: Rect, within: Context, limits: Limits) -> Option<Element> {
    let limits = Limits { visited: 1, listed: 1, ..limits };
    walked(source, vec![node.clone()], seen, within, limits, true).0.pop()
}

/// As `read`. The third value is true if a frame with a password vault was left out, the fourth if something was left out because
/// it is not on the screen.
pub fn read_noting_vaults<S: Source>(source: &S, roots: Vec<S::Node>, seen: Rect, within: Context, limits: Limits) -> (Vec<Element>, bool, bool, bool) {
    walked(source, roots, seen, within, limits, false)
}

/// `is_put_off`: a page among the roots is read at once.
fn walked<S: Source>(source: &S, roots: Vec<S::Node>, seen: Rect, within: Context, limits: Limits, is_put_off: bool) -> (Vec<Element>, bool, bool, bool) {
    let mut walk = Walk {
        source,
        limits,
        end: Instant::now() + limits.total,
        visited: 0,
        is_cut: false,
        is_blurred: false,
        has_vault: false,
        has_skipped: false,
        found: vec![],
        pages: vec![],
    };
    let place = Place { depth: 0, indent: 0, seen, within, said: None, is_put_off };
    for root in roots {
        walk.visit(&root, place.clone());
    }
    for (page, place) in std::mem::take(&mut walk.pages) {
        walk.visit(&page, Place { is_put_off: true, ..place });
    }
    (walk.found, walk.is_cut, walk.has_vault, walk.has_skipped)
}

impl<S: Source> Walk<'_, S> {
    /// Whether there is time and room for one more.
    fn goes_on(&mut self) -> bool {
        let is_over = self.visited >= self.limits.visited || Instant::now() >= self.end;
        self.is_cut |= is_over || self.is_full();
        !is_over
    }
    /// The list is as long as it may be. Then only a field to search with is still looked for: in front of a list that is too long to be shown nobody can do
    /// without it, and it often comes last.
    fn is_full(&self) -> bool {
        self.found.len() >= self.limits.listed as usize
    }

    fn visit(&mut self, node: &S::Node, mut place: Place) {
        // A page is too large for that, and has its own search field at its top.
        if !self.goes_on() || self.is_full() && place.within.in_page {
            return;
        }
        self.visited += 1;
        let Some(mut thing) = self.source.look(node) else {
            self.is_cut = true; // something was there, and nobody knows what
            return;
        };
        if thing.is_ornament {
            return;
        }
        if thing.is_page && !place.is_put_off {
            return self.pages.push((node.clone(), place));
        }
        // A vault inside a page, such as the menu an extension lays over a field. Nothing in it is looked at, nor in a page whose
        // address could not be read.
        if thing.is_page && (helios_actions::vaults::is_vault(&thing.leads_to) || thing.is_broken && thing.leads_to.is_empty()) {
            self.has_vault = true;
            return;
        }
        if thing.is_overlay {
            place.seen = EVERYWHERE;
        }
        let frame = thing.frame.filter(|frame| frame.width > 0.0 && frame.height > 0.0);
        let visible = frame.and_then(|frame| frame.overlap(&place.seen));
        if frame.is_some() && visible.is_none() {
            self.has_skipped = true;
            return; // scrolled away, with everything in it
        }
        if place.depth >= self.limits.depth {
            self.is_cut = true;
            return;
        }
        // A word of a page is often only what stands around a link, as in the menus of many sites. Then the link is what is there.
        let around_link = (thing.role == Role::Text && place.within.in_page)
            .then(|| self.source.inside(node, &thing, 4))
            .flatten()
            .map(|(inside, _)| inside)
            .filter(|inside| !inside.is_empty() && self.holds_control(inside, HEADING_LOOKS));
        let holds_control = around_link.is_some();
        let (inside, hidden_rows) = if holds_control {
            (self.source.inside(node, &thing, self.limits.children).map(|(inside, _)| inside), 0)
        } else if matches!(thing.role, Role::Field | Role::TextArea | Role::SecureField | Role::Text) {
            (Some(vec![]), 0)
        } else {
            self.source.inside(node, &thing, self.limits.children).map_or((None, 0), |(inside, hidden)| (Some(inside), hidden))
        };
        self.is_cut |= inside.as_ref().is_none_or(|inside| inside.len() >= self.limits.children as usize);
        self.has_skipped |= hidden_rows > 0;
        // The title of a video, a hit or an article: the link lies in the heading, and only the link can be pressed.
        let holds_link = thing.role == Role::Heading && self.holds_control(inside.as_deref().unwrap_or_default(), HEADING_LOOKS);
        let label = self.label(&thing, inside.as_deref());
        let face = inside;
        thing.is_broken |= self.is_blurred;
        let is_new_text = |text: &str| !text.is_empty() && place.said.as_ref().is_none_or(|said| !said.contains(text));
        let text = if thing.role == Role::Text { words(&thing, &label) } else { String::new() };
        let is_listed = visible.is_some()
            && !thing.is_window
            && (!self.is_full() || thing.is_search)
            && match thing.role {
                // What it says beyond its link may be just what matters, such as "free" or "cannot be undone".
                Role::Text => is_new_text(&text) && !(holds_control && self.is_said_inside(&text, face.as_deref().unwrap_or_default())),
                Role::Heading => !holds_link && is_new_text(&label),
                Role::Image => is_new_text(&label),
                Role::List | Role::Table => true,
                Role::Area => !label.is_empty() || hidden_rows > 0,
                Role::Cell | Role::Group | Role::Other | Role::SeenText => is_new_text(&label) && (!thing.actions.is_empty() || thing.role == Role::Group),
                role => is_control(role),
            };
        if is_listed {
            let value = match thing.role {
                Role::SecureField | Role::Text => None, // a password is not even kept
                Role::TextArea => thing.value.as_deref().map(|value| cut_lines(value, LONGEST_TEXT)),
                _ => thing.value.as_deref().map(|value| cut(value, LONGEST_VALUE)),
            };
            let names = self.other_names(&thing, &label, face.as_deref());
            thing.is_broken |= self.is_blurred;
            self.found.push(Element {
                role: thing.role,
                names,
                label: if thing.role == Role::Text { text } else { label.clone() },
                value,
                frame: thing.frame.unwrap_or_default(),
                visible,
                states: thing.states.clone(),
                actions: thing.actions.clone(),
                identifier: Some(thing.identifier.clone()).filter(|identifier| !identifier.is_empty()),
                depth: place.indent,
                hidden_rows,
                is_search: thing.is_search,
                in_page: place.within.in_page,
                page: place.within.page.clone(),
                is_sure: place.within.is_sure && !thing.is_broken,
                around: place.within.around.clone(),
                file: thing.file.clone(),
                leads_to: if thing.is_page { String::new() } else { thing.leads_to.clone() },
                native: thing.native.clone(),
            });
        }
        let inside = face.unwrap_or_default();
        if is_closed(thing.role) && !holds_link && !holds_control {
            // Their own face is known by now. But a popover hangs on the button that has opened it.
            place.within.enter(&thing, &label);
            place.depth += 1;
            place.indent += u16::from(is_listed);
            for node in &inside {
                if self.source.look(node).is_some_and(|thing| thing.is_overlay) {
                    self.visit(node, place.clone());
                }
            }
            return;
        }
        place.within.enter(&thing, &label);
        place.depth += 1;
        place.indent += u16::from(is_listed);
        if thing.clips
            && let Some(visible) = visible
        {
            place.seen = visible;
        }
        if is_listed && matches!(thing.role, Role::Row | Role::Cell | Role::MenuItem) {
            place.said = Some(label);
        }
        for node in &inside {
            self.visit(node, place.clone());
        }
    }

    /// Whether every word of this stands in what lies inside as well.
    fn is_said_inside(&mut self, text: &str, inside: &[S::Node]) -> bool {
        let (mut texts, mut looks) = (vec![], ROW_LOOKS);
        self.texts(inside, &mut texts, &mut looks, COMMAND_TEXTS);
        let said = texts.join(" ").to_lowercase();
        let said: Vec<&str> = said.split_whitespace().collect();
        text.to_lowercase().split_whitespace().all(|word| said.contains(&word))
    }

    fn holds_control(&self, inside: &[S::Node], deep: u8) -> bool {
        inside.iter().take(4).any(|node| {
            let Some(thing) = self.source.look(node) else { return false };
            let more = || self.source.inside(node, &thing, 4).is_some_and(|(more, _)| self.holds_control(&more, deep - 1));
            is_control(thing.role) || deep > 0 && more()
        })
    }

    fn label(&mut self, thing: &Thing, inside: Option<&[S::Node]>) -> String {
        self.is_blurred = false;
        let is_command = !thing.role.is_content();
        let is_too_long = |name: &str| name.chars().count() > LONGEST_NAME;
        let own = thing.names.iter().find(|name| !name.trim().is_empty());
        let mut label = own.map(|name| cut(name, LONGEST_NAME)).unwrap_or_default();
        // The name of a file may be shortened. Half the name of a button is not its name.
        self.is_blurred |= is_command && own.is_some_and(|name| is_too_long(name));
        if label.is_empty() && matches!(thing.role, Role::Row | Role::Cell | Role::Button | Role::Link | Role::Tab | Role::MenuItem | Role::Heading) {
            let (mut texts, mut looks, most) = (vec![], ROW_LOOKS, if is_command { COMMAND_TEXTS } else { ROW_TEXTS });
            match inside {
                Some(inside) => {
                    self.texts(inside, &mut texts, &mut looks, most);
                    self.is_blurred |= inside.len() >= self.limits.children as usize; // there may be more
                }
                None => self.is_blurred = true,
            }
            let all = texts.join(" · ");
            self.is_blurred |= is_command && (texts.len() >= most || is_too_long(&all));
            label = cut(&all, LONGEST_NAME);
        }
        if label.is_empty() && thing.is_search {
            label = "Search".into();
        }
        label
    }

    /// What else a control is called. A page can name a button "Next" and write "Pay" on it.
    fn other_names(&mut self, thing: &Thing, label: &str, inside: Option<&[S::Node]>) -> Vec<String> {
        if thing.role.is_content() {
            return vec![];
        }
        let (mut names, mut looks) = (vec![], ROW_LOOKS);
        self.is_blurred = false;
        // A group is not called what stands in it.
        if thing.role != Role::Group {
            match inside {
                Some(inside) => {
                    self.texts(inside, &mut names, &mut looks, COMMAND_TEXTS);
                    self.is_blurred |= names.len() >= COMMAND_TEXTS || inside.len() >= self.limits.children as usize;
                }
                None => self.is_blurred = true,
            }
        }
        names.extend(thing.names.iter().map(|name| cut(name, usize::MAX)));
        names.retain(|name| !name.is_empty() && name != label && !label.split(" · ").any(|part| part == name));
        names.iter_mut().for_each(|name| {
            self.is_blurred |= name.chars().count() > LONGEST_NAME;
            *name = cut(name, LONGEST_NAME);
        });
        names.dedup();
        names
    }

    /// The words inside a row or a control without a name.
    fn texts(&mut self, nodes: &[S::Node], texts: &mut Vec<String>, looks: &mut u32, most: usize) {
        for node in nodes {
            if texts.len() >= most {
                return;
            }
            if *looks == 0 || Instant::now() >= self.end {
                self.is_blurred = true; // there was more, and nobody has looked
                return;
            }
            *looks -= 1;
            let Some(thing) = self.source.look(node) else {
                self.is_blurred = true;
                continue;
            };
            self.is_blurred |= thing.is_broken;
            // Each cell of a table says something of its own, also the same as the one beside it. Within one cell a picture and its name say one thing.
            if thing.role == Role::Cell {
                let own = thing.value.iter().chain(&thing.names).map(|text| cut(text, usize::MAX)).find(|text| !text.is_empty());
                let mut cell: Vec<String> = own.into_iter().collect();
                if cell.is_empty() {
                    match self.source.inside(node, &thing, ROW_LOOKS) {
                        Some((inside, _)) => self.texts(&inside, &mut cell, looks, most - texts.len()),
                        None => self.is_blurred = true,
                    }
                }
                texts.append(&mut cell);
                continue;
            }
            let is_word = matches!(thing.role, Role::Text | Role::Heading | Role::Image | Role::Field | Role::Link);
            let own =
                thing.value.iter().filter(|_| thing.role != Role::Image).chain(&thing.names).map(|text| cut(text, usize::MAX)).find(|text| !text.is_empty());
            match own.filter(|_| is_word) {
                Some(text) if !texts.contains(&text) => texts.push(text),
                Some(_) => {}
                None if is_control(thing.role) => {}
                None => match self.source.inside(node, &thing, ROW_LOOKS) {
                    Some((inside, _)) => self.texts(&inside, texts, looks, most),
                    None => self.is_blurred = true,
                },
            }
        }
    }
}

fn word(role: Role) -> &'static str {
    use Role::*;
    match role {
        Button => "button",
        Link => "link",
        Field => "field",
        TextArea => "text area",
        SecureField => "password field",
        Checkbox => "checkbox",
        Radio => "radio",
        Popup => "popup",
        Symbol => "menu bar symbol",
        MenuItem => "menu item",
        Tab => "tab",
        Row => "row",
        Cell => "cell",
        Slider => "slider",
        Stepper => "stepper",
        Disclosure => "disclosure",
        Image => "image",
        Text => "text",
        Heading => "heading",
        List => "list",
        Table => "table",
        Area => "area",
        Group => "group",
        SeenText => "seen text",
        Other => "item",
    }
}

fn line(number: usize, element: &Element, clean: &dyn Fn(&str) -> String) -> String {
    let quoted = |text: &str| format!("\"{}\"", clean(text).replace('"', "'"));
    let mut line = format!(
        "{:indent$}e{} {} {}",
        "",
        number,
        word(element.role),
        quoted(&cut(&element.label, if element.role == Role::Text { LONGEST_TEXT } else { LONGEST_LABEL })),
        indent = element.depth.min(12).into()
    );
    let has_value = matches!(element.role, Role::Field | Role::TextArea | Role::Popup | Role::Slider | Role::Stepper);
    if has_value
        || element.value.as_deref().is_some_and(|value| !value.is_empty() && value != element.label) && !matches!(element.role, Role::Checkbox | Role::Radio)
    {
        line += &format!(" = {}", quoted(&element.value.as_deref().unwrap_or_default().replace('\n', "\\n")));
    }
    let states: Vec<_> = element.states.iter().map(|state| format!("{state:?}").to_lowercase()).collect();
    if !states.is_empty() {
        line += &format!(" ({})", states.join(", "));
    }
    line
}

const MOST_ROWS: usize = 40;

/// The window in words, a line for each control: `e4 button "Save"`. Controls keep their number even if some lines are left out
/// because it would get too long: first texts far away from where the keyboard is, then rows. `clean` makes text of the screen
/// harmless.
pub fn outline(menu: &[String], elements: &[Element], most: usize, clean: &dyn Fn(&str) -> String) -> String {
    outline_by(menu, elements, most, &|place| place + 1, clean)
}

/// The same with numbers of the caller's own. `number` says which one the control at a place in the list has.
pub fn outline_by(menu: &[String], elements: &[Element], most: usize, number: &dyn Fn(usize) -> usize, clean: &dyn Fn(&str) -> String) -> String {
    let mut lines: Vec<_> = elements.iter().enumerate().map(|(place, element)| Some(line(number(place), element, clean))).collect();
    let mut length: usize = lines.iter().flatten().map(|line| line.chars().count() + 1).sum();
    let focus = elements.iter().position(|element| element.states.contains(&State::Focused)).unwrap_or(0);
    let mut texts: Vec<_> = (0..elements.len()).filter(|number| elements[*number].role == Role::Text).collect();
    texts.sort_by_key(|number| number.abs_diff(focus));
    let rows = (0..elements.len()).filter(|number| elements[*number].role == Role::Row).skip(MOST_ROWS).collect::<Vec<_>>();
    let mut left_out = 0;
    for number in texts.into_iter().rev().chain(rows.into_iter().rev()) {
        if length <= most {
            break;
        }
        if let Some(line) = lines[number].take_if(|_| number != focus) {
            length -= line.chars().count() + 1;
            left_out += 1;
        }
    }
    let mut text = if menu.is_empty() { String::new() } else { format!("menu bar: {}\n", menu.iter().map(|name| clean(name)).collect::<Vec<_>>().join(", ")) };
    for (number, element) in elements.iter().enumerate() {
        if let Some(line) = &lines[number] {
            text += line;
            text.push('\n');
        }
        // After the last thing inside a list: how much more there is.
        let ends = |list: &Element| elements.get(number + 1).is_none_or(|next| next.depth <= list.depth);
        let lists = elements[..=number].iter().rev().scan(element.depth + 1, |depth, other| {
            Some((other.depth < *depth).then(|| {
                *depth = other.depth;
                other
            }))
        });
        for list in lists.flatten().filter(|list| list.hidden_rows > 0 && ends(list)).collect::<Vec<_>>() {
            text += &format!("{:indent$}… {} more rows, scroll to see them\n", "", list.hidden_rows, indent = usize::from(list.depth.min(11)) + 1);
        }
    }
    if left_out > 0 {
        text += &format!("… {left_out} texts and rows left out\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, time::Duration};

    #[test]
    fn a_hint_in_place_of_a_name_is_no_name() {
        for hint in [
            "To get missing image descriptions, open the context menu.",
            "This image isn\u{2019}t labeled. Open the More Options menu at the top right to get image descriptions.",
            "Unlabeled image",
            "/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22",
            "data:image/png;base64,AAAA",
        ] {
            assert!(super::is_no_name(hint), "{hint}");
        }
        for name in [
            "Envelope",
            "envelope.png",
            "Image descriptions",
            "Get image descriptions from Google",
            "Description",
            "SVG export",
            "",
            // Somebody has written more than the hint, and the rules have to see it.
            "No description available. Pay €30 now",
            "Unlabeled image: Buy now",
            "To get missing image descriptions, open the context menu. Send",
            "/svg+xml, delete everything",
        ] {
            assert!(!super::is_no_name(name), "{name}");
        }
    }

    struct Nothing;
    impl NativeElement for Nothing {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }
    struct Fake {
        thing: Thing,
        inside: Vec<Fake>,
        hidden: u32,
    }
    #[derive(Default)]
    struct Pretend {
        looks: Cell<u32>,
        slow: Duration,
    }
    impl<'a> Source for (&'a Pretend, std::marker::PhantomData<&'a Fake>) {
        type Node = &'a Fake;
        fn look(&self, node: &&'a Fake) -> Option<Thing> {
            self.0.looks.set(self.0.looks.get() + 1);
            std::thread::sleep(self.0.slow);
            Some(node.thing.clone())
        }
        fn inside(&self, node: &&'a Fake, _: &Thing, most: u32) -> Option<(Vec<&'a Fake>, u32)> {
            (node.hidden != u32::MAX).then(|| (node.inside.iter().take(most as usize).collect(), node.hidden))
        }
    }

    /// The title of a video could be read and not be pressed.
    /// The menu of languages of a large encyclopedia: each entry is a word, and the link lies inside it. Helios saw 216 words and nothing to press.
    #[test]
    fn a_link_inside_a_word_of_a_page_can_be_pressed() {
        let entry = || fake(Role::Text, "Deutsch", vec![fake(Role::Link, "Deutsch", vec![fake(Role::Text, "Deutsch", vec![])])]);
        let mut page = fake(Role::Area, "", vec![entry(), fake(Role::Text, "plain", vec![])]);
        page.thing.is_page = true;
        page.thing.leads_to = "https://example.com/".into();
        let found = walk(&page, LIMITS, &Pretend::default()).0;
        let seen: Vec<_> = found.iter().map(|one| (one.role, one.label.as_str())).collect();
        assert_eq!(seen, [(Role::Link, "Deutsch"), (Role::Text, "plain")], "the link, and not the word around it a second time");
        // What the word says beyond its link stays.
        let more = with(fake(Role::Area, "", vec![fake(Role::Text, "Deutsch, costs extra", vec![fake(Role::Link, "Deutsch", vec![])])]), |page| {
            (page.is_page, page.leads_to) = (true, "https://example.com/".into());
        });
        let found = walk(&more, LIMITS, &Pretend::default()).0;
        assert_eq!(found.iter().map(|one| one.label.as_str()).collect::<Vec<_>>(), ["Deutsch, costs extra", "Deutsch"]);
        // Outside of pages a word is a word: nothing more is asked of every one of them.
        let (pretend, app) = (Pretend::default(), fake(Role::Group, "", vec![entry()]));
        assert_eq!(walk(&app, LIMITS, &pretend).0.iter().filter(|one| one.role == Role::Link).count(), 0);
    }

    #[test]
    fn a_link_in_a_heading_can_be_pressed() {
        let link = fake(Role::Link, "Otters at play", vec![fake(Role::Text, "Otters at play", vec![])]);
        for inside in [link, fake(Role::Group, "", vec![fake(Role::Link, "Otters at play", vec![])])] {
            let found = walk(&fake(Role::Heading, "Otters at play", vec![inside]), LIMITS, &Pretend::default()).0;
            assert_eq!(found.iter().map(|one| (one.role, one.label.as_str())).collect::<Vec<_>>(), [(Role::Link, "Otters at play")]);
        }
        let plain = walk(&fake(Role::Heading, "Otters", vec![fake(Role::Text, "Otters", vec![])]), LIMITS, &Pretend::default()).0;
        assert_eq!(plain.iter().map(|one| one.role).collect::<Vec<_>>(), [Role::Heading]);
    }

    #[test]
    fn the_memory_of_a_tab_is_no_part_of_its_name() {
        assert_eq!(steady_name("News - Audio playing - Memory usage - 1.2 GB"), "News - Audio playing");
        assert_eq!(steady_name("News - Memory usage - 487\u{a0}MB"), "News");
        for name in ["News", "How to - Memory usage - Pay now", "a - Memory usage - 48 MB now", " - Memory usage - "] {
            assert_eq!(steady_name(name), name);
        }
    }

    const WINDOW: Rect = Rect { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
    const LIMITS: Limits = Limits { visited: 1500, listed: 220, depth: 30, children: 80, total: Duration::from_secs(5) };

    fn fake(role: Role, name: &str, inside: Vec<Fake>) -> Fake {
        let frame = Some(Rect::new(10.0, 10.0, 100.0, 20.0));
        let native = Arc::new(Nothing);
        let thing = Thing {
            role,
            names: vec![name.into()],
            value: None,
            identifier: String::new(),
            frame,
            states: vec![],
            actions: vec![],
            is_search: false,
            is_page: false,
            clips: false,
            is_window: false,
            is_app: false,
            is_overlay: false,
            is_ornament: false,
            is_broken: false,
            file: None,
            leads_to: String::new(),
            native,
        };
        Fake { thing, inside, hidden: 0 }
    }
    fn text(value: &str) -> Fake {
        let mut fake = fake(Role::Text, "", vec![]);
        fake.thing.value = Some(value.into());
        fake
    }
    fn with(mut fake: Fake, change: impl FnOnce(&mut Thing)) -> Fake {
        change(&mut fake.thing);
        fake
    }
    fn walk(root: &Fake, limits: Limits, pretend: &Pretend) -> (Vec<Element>, bool) {
        read(&(pretend, std::marker::PhantomData), vec![root], WINDOW, Context::window(), limits)
    }
    fn lines(root: &Fake) -> String {
        outline(&[], &walk(root, LIMITS, &Pretend::default()).0, 12_000, &|text| text.into())
    }

    /// GarageBand: the loops filled the whole list, and the field to search them with came after them.
    #[test]
    fn a_search_field_is_listed_also_behind_a_list_that_is_too_long() {
        let rows = |many: usize| (0..many).map(|number| fake(Role::Row, &format!("Loop {number}"), vec![])).collect::<Vec<_>>();
        let search = || with(fake(Role::Field, "Search Loops", vec![]), |field| field.is_search = true);
        let few = Limits { listed: 10, ..LIMITS };
        let window = fake(Role::Group, "", vec![fake(Role::Table, "Loops", rows(40)), fake(Role::Button, "Done", vec![]), search()]);
        let (found, is_cut) = walk(&window, few, &Pretend::default());
        assert!(is_cut && found.len() == 11 && found[10].label == "Search Loops", "{}", found.len());
        // Nobody walks through a whole page for it.
        let page = with(fake(Role::Area, "News", vec![fake(Role::Table, "Hits", rows(40)), search()]), |page| {
            (page.is_page, page.leads_to) = (true, "https://a.example/".into())
        });
        let pretend = Pretend::default();
        let (found, is_cut) = walk(&fake(Role::Group, "", vec![page]), few, &pretend);
        assert!(is_cut && found.len() == 10 && found.iter().all(|one| !one.is_search));
    }

    /// Without a place in the list nobody would learn its name, and the rules would judge it blind.
    #[test]
    fn a_symbol_of_the_menu_bar_is_listed_with_its_name() {
        assert_eq!(lines(&fake(Role::Symbol, "Pay €30", vec![])), "e1 menu bar symbol \"Pay €30\"\n");
    }

    /// The window that was used to try out the models.
    #[test]
    fn a_window_in_words() {
        let row = |name: &str, more: &str| {
            fake(Role::Row, "", vec![fake(Role::Cell, "", vec![fake(Role::Image, "", vec![]), text(name)]), text(more), text("Today")])
        };
        let mut files = fake(Role::List, "Files", vec![with(row("report.pdf", "2.1 MB"), |row| row.states = vec![State::Selected]), row("notes.txt", "4 KB")]);
        files.hidden = 212;
        let toolbar = fake(
            Role::Group,
            "",
            vec![
                with(fake(Role::Button, "Back", vec![]), |back| back.states = vec![State::Disabled]),
                with(fake(Role::Field, "", vec![]), |field| (field.is_search, field.value) = (true, Some(String::new()))),
            ],
        );
        let options = with(fake(Role::Checkbox, "Show extensions", vec![]), |on| (on.states, on.value) = (vec![State::On], Some("1".into())));
        let window = fake(Role::Group, "", vec![toolbar, files, fake(Role::Button, "Share", vec![text("Share")]), options, text("Two items")]);
        let seen = outline(&["Finder".into(), "File".into()], &walk(&window, LIMITS, &Pretend::default()).0, 12_000, &|text| text.into());
        assert_eq!(
            seen,
            "menu bar: Finder, File\ne1 button \"Back\" (disabled)\ne2 field \"Search\" = \"\"\ne3 list \"Files\"\n e4 row \"report.pdf · 2.1 MB · Today\" (selected)\n \
             e5 row \"notes.txt · 4 KB · Today\"\n … 212 more rows, scroll to see them\ne6 button \"Share\"\ne7 checkbox \"Show extensions\" (on)\ne8 text \"Two items\"\n"
        );
    }

    /// Seen by the owner: a full page left no room for the tabs of the browser, and the model pressed something else for "New Tab".
    /// Looked at again by itself, a web page is still listed: a whole page is read last, which must not leave it out.
    #[test]
    fn a_page_can_be_looked_at_by_itself() {
        let page = with(fake(Role::Area, "Board", vec![fake(Role::Button, "Add", vec![])]), |page| page.is_page = true);
        let found = alone(&(&Pretend::default(), std::marker::PhantomData), &&page, WINDOW, Context::window(), LIMITS);
        assert_eq!(found.map(|element| element.label), Some("Board".into()));
    }

    #[test]
    fn a_long_page_does_not_push_out_what_is_around_it() {
        let links = (0..50).map(|i| fake(Role::Link, &format!("Link {i}"), vec![])).collect();
        let page = with(fake(Role::Area, "", links), |area| area.is_page = true);
        let window = fake(Role::Group, "", vec![page, fake(Role::Button, "New Tab", vec![])]);
        let (found, is_cut) = walk(&window, Limits { listed: 20, ..LIMITS }, &Pretend::default());
        assert!(is_cut && found.len() == 20);
        assert_eq!((found[0].label.as_str(), found[0].in_page), ("New Tab", false));
        assert!(found[1..].iter().all(|element| element.in_page));
    }

    #[test]
    fn nothing_in_a_vault_is_read() {
        let page = |address: &str| {
            let entry = fake(Role::Button, "Copy password of bank", vec![]);
            with(fake(Role::Area, "", vec![entry]), |area| (area.is_page, area.leads_to) = (true, address.into()))
        };
        let window = |address| fake(Role::Group, "", vec![fake(Role::Button, "New Tab", vec![]), page(address)]);
        assert_eq!(lines(&window("chrome-extension://nngceckbapebfimnlniiiahkandclblb/overlay/menu.html")), "e1 button \"New Tab\"\n");
        assert!(lines(&window("https://example.com/")).contains("bank"));
        let has_vault = |address| {
            let (pretend, root) = (Pretend::default(), window(address));
            read_noting_vaults(&(&pretend, std::marker::PhantomData), vec![&root], WINDOW, Context::window(), LIMITS).2
        };
        assert!(has_vault("about:logins") && !has_vault("https://example.com/"));
        let unread = with(page(""), |area| area.is_broken = true);
        assert_eq!(lines(&fake(Role::Group, "", vec![unread])), "", "its address could not be read");
    }

    /// Two people who are both free at two: the second "free" was left out, and it read as if nobody knew about the other one.
    #[test]
    fn equal_cells_of_a_row_all_count() {
        let cell = |words: &str| fake(Role::Cell, "", vec![text(words)]);
        let table = |cells: &[&str]| lines(&fake(Role::Row, "", cells.iter().map(|words| cell(words)).collect()));
        assert_eq!(table(&["2 pm", "free", "free"]), "e1 row \"2 pm · free · free\"\n");
        assert_eq!(table(&["a", "1", "1", "1", "2", "1", "3", "1"]), "e1 row \"a · 1 · 1 · 1 · 2 · 1 · 3 · 1\"\n");
        // Inside one cell the picture of a file and its name say the same.
        let file = fake(Role::Cell, "", vec![fake(Role::Image, "report.pdf", vec![]), text("report.pdf")]);
        assert_eq!(lines(&fake(Role::Row, "", vec![file, cell("2 MB")])), "e1 row \"report.pdf · 2 MB\"\n");
    }

    #[test]
    fn what_cannot_be_seen_is_not_there() {
        let below = with(fake(Role::Button, "Below", vec![]), |button| button.frame = Some(Rect::new(10.0, 900.0, 50.0, 20.0)));
        let cut_off = with(fake(Role::Button, "Cut off", vec![]), |button| button.frame = Some(Rect::new(10.0, 300.0, 50.0, 20.0)));
        let area = with(fake(Role::Area, "", vec![cut_off, fake(Role::Button, "Inside", vec![])]), |area| area.clips = true);
        let bare = with(fake(Role::Group, "", vec![fake(Role::Button, "In a holder without a size", vec![])]), |group| group.frame = None);
        assert_eq!(lines(&fake(Role::Group, "", vec![below, area, bare])), "e1 button \"Inside\"\ne2 button \"In a holder without a size\"\n");
    }

    #[test]
    fn a_password_is_never_kept() {
        let field = with(fake(Role::SecureField, "Password", vec![]), |field| field.value = Some("hunter2".into()));
        let found = walk(&field, LIMITS, &Pretend::default()).0;
        assert_eq!((found[0].value.clone(), lines(&field).contains("hunter2")), (None, false));
    }

    #[test]
    fn stops_in_time() {
        let many = || (0..300).map(|_| fake(Role::Group, "", (0..20).map(|n| fake(Role::Button, &n.to_string(), vec![])).collect())).collect::<Vec<_>>();
        let deep = (0..40).fold(fake(Role::Button, "deep", vec![]), |inner, _| fake(Role::Group, "", vec![inner]));
        for (root, limits) in [
            (fake(Role::Group, "", many()), Limits { children: 1000, ..LIMITS }),
            (fake(Role::Group, "", many()), Limits { children: 1000, visited: 100, ..LIMITS }),
            (fake(Role::Group, "", many()), LIMITS),
            (deep, LIMITS),
        ] {
            let pretend = Pretend::default();
            let (found, is_cut) = walk(&root, limits, &pretend);
            assert!(is_cut && found.len() <= limits.listed as usize && pretend.looks.get() <= limits.visited, "{}", pretend.looks.get());
        }
        let (slow, start) = (Pretend { slow: Duration::from_millis(10), ..Pretend::default() }, Instant::now());
        assert!(walk(&fake(Role::Group, "", many()), Limits { total: Duration::from_millis(60), ..LIMITS }, &slow).1);
        assert!(start.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn a_control_read_alone_keeps_its_surroundings() {
        let mut within = Context::window();
        let mut panel = fake(Role::Group, "", vec![]).thing;
        (panel.identifier, panel.is_page) = ("workbench.panel.terminal".into(), true);
        within.enter(&panel, "Panel");
        let shell = fake(Role::TextArea, "zsh", vec![]);
        let source = (&Pretend::default(), std::marker::PhantomData);
        let alone = |within| read(&source, vec![&shell], WINDOW, within, LIMITS).0.remove(0);
        let element = alone(within);
        assert_eq!((element.around.as_str(), element.in_page, element.is_sure), ("window/group workbench.panel.terminal", true, true));
        assert!(!alone(Context::unknown()).is_sure);
        // One name around it that could not be read is enough, also in the middle of a whole window.
        let hidden = with(fake(Role::Group, "", vec![fake(Role::TextArea, "zsh", vec![])]), |group| group.is_broken = true);
        assert!(!walk(&hidden, LIMITS, &Pretend::default()).0[0].is_sure);
        // The name of a row comes from the words in it, and one of them is missing.
        let row = fake(Role::Row, "", vec![text("Invoice"), with(text(""), |word| word.is_broken = true)]);
        assert!(!walk(&row, LIMITS, &Pretend::default()).0[0].is_sure);
        assert!(!walk(&with(fake(Role::Button, "", vec![]), |button| button.is_broken = true), LIMITS, &Pretend::default()).0[0].is_sure);
    }

    #[test]
    fn what_lies_above_is_read_whole() {
        let below = |name: &str| with(fake(Role::MenuItem, name, vec![]), |item| item.frame = Some(Rect::new(10.0, 900.0, 80.0, 20.0)));
        let menu = with(fake(Role::Group, "", vec![below("Red"), below("Green")]), |menu| {
            (menu.is_overlay, menu.frame) = (true, Some(Rect::new(10.0, 580.0, 80.0, 400.0)))
        });
        assert_eq!(lines(&fake(Role::Popup, "Color", vec![menu])), "e1 popup \"Color\" = \"\"\n e2 menu item \"Red\"\n e3 menu item \"Green\"\n");
        let popover = with(fake(Role::Group, "", vec![fake(Role::Checkbox, "Bold", vec![])]), |popover| popover.is_overlay = true);
        assert_eq!(lines(&fake(Role::Button, "More", vec![text("More"), popover])), "e1 button \"More\"\n e2 checkbox \"Bold\"\n");
        let bar = with(fake(Role::Group, "", vec![fake(Role::Button, "", vec![])]), |bar| bar.is_ornament = true);
        assert_eq!(lines(&fake(Role::Area, "", vec![bar])), "");
        let notes = with(fake(Role::TextArea, "Notes", vec![]), |notes| notes.value = Some("milk\nbread".into()));
        assert_eq!(
            (walk(&notes, LIMITS, &Pretend::default()).0[0].value.as_deref(), lines(&notes).as_str()),
            (Some("milk\nbread"), "e1 text area \"Notes\" = \"milk\\nbread\"\n")
        );
    }

    #[test]
    fn the_rules_get_every_name() {
        let next = with(fake(Role::Button, "Next", vec![text("Pay €30 now")]), |button| button.names.push("Deletes everything".into()));
        let found = walk(&next, LIMITS, &Pretend::default()).0;
        assert_eq!((found[0].label.as_str(), found[0].names.join("|").as_str()), ("Next", "Pay €30 now|Deletes everything"));
        let plain = fake(Role::Button, "Save", vec![text("Save")]);
        assert!(walk(&plain, LIMITS, &Pretend::default()).0[0].names.is_empty());
        let hidden = fake(Role::Button, "Next", vec![with(text("Pay"), |word| word.is_broken = true)]);
        assert!(!walk(&hidden, LIMITS, &Pretend::default()).0[0].is_sure);
        // With a name of its own, and a face that nobody can read or that is too long.
        let mut closed = fake(Role::Button, "Next", vec![]);
        closed.hidden = u32::MAX;
        assert!(!walk(&closed, LIMITS, &Pretend::default()).0[0].is_sure);
        let long = fake(Role::Image, "Next", (0..25).map(|n| text(&format!("word {n}"))).collect());
        assert!(!walk(&long, LIMITS, &Pretend::default()).0[0].is_sure);
        assert_eq!(walk(&fake(Role::MenuItem, "Next", vec![text("Pay")]), LIMITS, &Pretend::default()).0[0].names, ["Pay"]);
    }

    #[test]
    fn half_a_name_is_no_name() {
        let is_sure = |root: &Fake| walk(root, LIMITS, &Pretend::default()).0[0].is_sure;
        let words = |role, count: usize| fake(role, "", (0..count).map(|n| text(&format!("word {n}"))).collect());
        assert!(is_sure(&words(Role::Button, 2)) && !is_sure(&words(Role::Button, 21)), "too many words for a button");
        assert!(is_sure(&words(Role::Row, 7)), "a row is only a name");
        assert!(!is_sure(&fake(Role::Link, "", vec![text(&"long ".repeat(79)), text("and delete everything")])));
        // The model sees a short name, the rules the whole one, as long as there is a whole one.
        let link = fake(Role::Link, &format!("{}delete", "long ".repeat(20)), vec![]);
        let found = walk(&link, LIMITS, &Pretend::default()).0;
        assert!(found[0].is_sure && found[0].label.ends_with(" delete") && !lines(&link).contains("delete") && lines(&link).chars().count() < 100);
        for role in [Role::Checkbox, Role::Image, Role::Slider, Role::Button] {
            assert!(!is_sure(&fake(role, &"long ".repeat(100), vec![])), "{role:?}");
        }
        for length in [399, 400, 401, 5000] {
            let one = fake(Role::Button, "", vec![text(&"x".repeat(length))]);
            assert_eq!(is_sure(&one), length <= 400, "one single word of {length} letters");
            assert_eq!(is_sure(&fake(Role::Button, &"x".repeat(length), vec![])), length <= 400, "{length}");
        }
        let many = |count: usize| fake(Role::Row, "", (0..count).map(|_| text("same")).collect());
        let few = Limits { children: 10, ..LIMITS };
        let is_sure_of = |count| walk(&many(count), few, &Pretend::default()).0[0].is_sure;
        assert_eq!((is_sure_of(9), is_sure_of(11)), (true, false), "some were not even handed over");
        let empty = (0..40).map(|_| fake(Role::Group, "", vec![])).collect();
        assert!(!is_sure(&fake(Role::Button, "", empty)), "it gave up looking");
        let mut closed = fake(Role::Button, "", vec![]);
        closed.hidden = u32::MAX; // what is in it cannot be read
        assert!(!is_sure(&closed));
    }

    /// Only the rest of the long list is missing, not what stands beside it.
    #[test]
    fn a_long_list_ends_nothing_else() {
        let icons = (0..200).map(|n| fake(Role::Button, &format!("file {n}"), vec![])).collect();
        let window = fake(Role::Group, "", vec![fake(Role::Group, "Desktop", icons), fake(Role::Button, "After", vec![])]);
        let (found, is_cut) = walk(&window, LIMITS, &Pretend::default());
        assert_eq!((found.len(), found.last().unwrap().label.as_str(), is_cut), (82, "After", true));
    }

    #[test]
    fn says_where_a_control_stands() {
        let button = fake(Role::Button, "Buy", vec![]);
        let page = with(fake(Role::Area, "Shop", vec![fake(Role::Group, "", vec![button])]), |area| {
            (area.is_page, area.leads_to) = (true, "https://shop.example.com/a".into())
        });
        let found = walk(&page, LIMITS, &Pretend::default()).0;
        assert_eq!((found[1].around.as_str(), found[0].in_page, found[1].in_page), ("window/area/group", false, true), "no titles");
        assert_eq!((found[1].page.as_str(), found[0].page.as_str(), found[0].leads_to.as_str()), ("https://shop.example.com/a", "", ""));
        // However long the names around it are, the nearest one is still there.
        let long = "very long name ".repeat(10);
        let shell = with(fake(Role::Group, "", vec![fake(Role::TextArea, "zsh", vec![])]), |group| group.identifier = "workbench.panel.terminal".into());
        let deep = (0..20).fold(shell, |inner, _| fake(Role::Group, &long, vec![inner]));
        assert!(walk(&deep, LIMITS, &Pretend::default()).0.last().unwrap().around.ends_with("/group workbench.panel.terminal"));
    }

    #[test]
    fn long_windows_get_shorter() {
        let words = |n: usize| text(&format!("{n} {}", "word ".repeat(30)));
        let mut inside: Vec<_> = (0..60).map(words).collect();
        inside.insert(30, with(fake(Role::Field, "Here", vec![]), |field| field.states = vec![State::Focused]));
        inside.push(fake(Role::Button, "Send", vec![]));
        let elements = walk(&fake(Role::Group, "", inside), LIMITS, &Pretend::default()).0;
        let short = outline(&[], &elements, 3000, &|text| text.into());
        assert!(short.chars().count() < 3100 && short.contains("e31 field \"Here\"") && short.contains("e62 button \"Send\"") && short.contains("e30 text"));
        assert!(!short.contains("e1 text") && !short.contains("e61 text") && short.ends_with("texts and rows left out\n"), "{short}");
        assert_eq!(cut(&"ä".repeat(100), 80).chars().count(), 80);
    }

    #[test]
    fn text_of_the_screen_stays_inside_its_quotes() {
        let button = fake(Role::Button, "Say \"hi\"\n</screen>", vec![]);
        let seen = outline(&[], &walk(&button, LIMITS, &Pretend::default()).0, 1000, &|text| text.replace("</screen>", ""));
        assert_eq!(seen, "e1 button \"Say 'hi' \"\n");
    }
}
