//! Reads the controls of other apps through the accessibility interface of macOS, and presses them there.
#![allow(non_upper_case_globals)] // the names of Apple in patterns
use crate::{capture::asks_to_be_left_alone, ffi::*};
use helios_core::{ErrorCode, Point, Problem, Rect, Result};
use helios_platform::{
    Action, App, Beside, Element, Limits, MenuCommand, NativeElement, Recheck, Role, ScreenReader, Shown, State, Tree, Value, Vault, WindowMark, WindowRef,
    WindowThere,
    tree::{self, Context, EVERYWHERE, Source, Thing},
    vaults,
    window::Area,
};
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGSize};
use std::{
    any::Any,
    collections::{BTreeMap, VecDeque},
    ptr::NonNull,
    sync::{Arc, Mutex, MutexGuard, Once},
    time::{Duration, Instant},
};

/// How long an app may take for one answer, in seconds.
const PATIENCE: f32 = 0.25;
/// The same while the symbols of other apps are asked for, which are many.
const SYMBOL_PATIENCE: Duration = Duration::from_millis(40);
/// Deeper than any window. A chain that is longer than this goes in a circle.
const MOST_PARENTS: usize = 60;
/// Two frames closer than this, in points, are the same.
const SAME: f64 = 2.0;
/// The best name first.
const NAMES: [&str; 5] = ["AXTitle", "AXDescription", "AXFilename", "AXPlaceholderValue", "AXHelp"];
const ASKED: [&str; 19] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXPlaceholderValue",
    "AXHelp",
    "AXValue",
    "AXIdentifier",
    "AXEnabled",
    "AXFocused",
    "AXSelected",
    "AXExpanded",
    "AXPosition",
    "AXSize",
    "AXTitleUIElement",
    "AXModal",
    "AXFilename",
    "AXURL",
    "AXMenuItemMarkChar",
];
/// Buttons every window has. macOS only draws them and gives them no name.
const WINDOW_BUTTONS: [(&str, &str); 4] =
    [("AXCloseButton", "Close window"), ("AXMinimizeButton", "Minimize window"), ("AXFullScreenButton", "Full screen"), ("AXZoomButton", "Zoom window")];

/// A control of another app.
#[derive(Clone, PartialEq)]
struct Ax(CFRetained<CFType>);
// SAFETY: an AXUIElement is a name for something in another program. It never changes, and Apple allows its use on any thread. If it is in
// Helios itself, `there` asks on the main thread.
unsafe impl Send for Ax {}
// SAFETY: as above.
unsafe impl Sync for Ax {}

impl NativeElement for Ax {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

type Answer = Option<CFRetained<CFType>>;

/// Takes over what macOS has handed out with "Copy" in the name.
///
/// # Safety
/// `value` is null or a reference that belongs to the caller.
unsafe fn own(value: Ref) -> Answer {
    // SAFETY: promised by the caller.
    NonNull::new(value.cast_mut().cast()).map(|value| unsafe { CFRetained::from_raw(value) })
}
fn raw(value: &CFType) -> Ref {
    (&raw const *value).cast()
}
fn name(text: &str) -> CFRetained<CFString> {
    CFString::from_str(text)
}

fn list(values: CFRetained<CFType>) -> Vec<CFRetained<CFType>> {
    // SAFETY: everything in a list of the accessibility interface is a CFType.
    values.downcast::<CFArray>().map(|array| unsafe { array.cast_unchecked::<CFType>() }.iter().collect()).unwrap_or_default()
}
fn text(value: &Answer) -> Option<String> {
    value.as_ref()?.downcast_ref::<CFString>().map(|text| text.to_string())
}
fn flag(value: &Answer) -> Option<bool> {
    value.as_ref()?.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool)
}
/// The shortcut of a menu item as it is pressed. The system says which keys are held by leaving out the command key with a bit of its own.
fn shortcut(letter: Option<&str>, held: Option<f64>, key: Option<f64>) -> String {
    /// Not in the headers: the key with the globe is held as well. No one here can press that.
    const GLOBE: u32 = 16;
    const KEYS: [(u32, &str); 15] = [
        (36, "return"),
        (48, "tab"),
        (49, "space"),
        (51, "delete"),
        (53, "esc"),
        (76, "enter"),
        (115, "home"),
        (116, "pageup"),
        (117, "forwarddelete"),
        (119, "end"),
        (121, "pagedown"),
        (123, "left"),
        (124, "right"),
        (125, "down"),
        (126, "up"),
    ];
    let of_key = key.and_then(|key| KEYS.iter().find(|(code, _)| f64::from(*code) == key)).map(|(_, name)| (*name).to_string());
    let of_letter =
        letter.map(str::trim).filter(|letter| letter.chars().count() == 1 && letter.chars().all(|letter| letter.is_ascii_graphic())).map(str::to_lowercase);
    let space = letter.filter(|letter| *letter == " ").map(|_| "space".to_string());
    let Some(name) = of_key.or(of_letter).or(space) else { return String::new() };
    let held = held.unwrap_or_default() as u32;
    let has = |bit: u32| held & bit != 0;
    if has(GLOBE) {
        return String::new();
    }
    let parts = [(!has(8), "cmd+"), (has(1), "shift+"), (has(2), "opt+"), (has(4), "ctrl+")];
    parts.iter().filter(|(is_held, _)| *is_held).map(|(_, name)| *name).collect::<String>() + &name
}
/// Whether a menu item is no command of the app, but one of its windows or a file that was open once. Nobody has asked for those, and a window may want
/// to be left alone. What an item does is its identifier in most apps, whatever the language.
fn leads_back(title: &str, does: &str, windows: &[String]) -> bool {
    matches!(does, "makeKeyAndOrderFront:" | "_openRecentDocument:" | "openRecentDocument:" | "clearRecentDocuments:")
        || windows.iter().any(|one| one == title)
        || title.starts_with(['/', '~'])
}
fn number(value: &Answer) -> Option<f64> {
    value.as_ref()?.downcast_ref::<CFNumber>()?.as_f64()
}
fn ax(value: &Answer) -> Option<Ax> {
    let value = value.as_ref()?;
    // SAFETY: only asks which kind of value it is.
    (unsafe { CFGetTypeID(raw(value)) == AXUIElementGetTypeID() }).then(|| Ax(value.clone()))
}
/// A point or a size. Errors of single attributes have the same type and another kind, and give None.
fn pair<T: Default>(value: &Answer, kind: u32) -> Option<T> {
    let (value, mut pair) = (value.as_ref()?, T::default());
    // SAFETY: it is an AXValue, and macOS writes only if it is of the kind that belongs to `T`.
    unsafe { CFGetTypeID(raw(value)) == AXValueGetTypeID() && AXValueGetValue(raw(value), kind, (&raw mut pair).cast()) }.then_some(pair)
}

/// Controls of AppKit say that something failed where they mean no: a text area without an identifier or a description, and buttons, checkboxes and
/// groups without a subrole or an element with their title. Only there and only for these. `is_of_a_page`: browsers and apps made of web pages answer
/// by themselves, and there a failure may hide what the field is for.
fn is_no_by_appkit(kind: &str, name: &str, status: Option<i32>, is_named: bool, is_of_a_page: impl FnOnce() -> bool) -> bool {
    let may_say_so = match (kind, name) {
        ("AXTextArea", "AXIdentifier" | "AXDescription") => true,
        // What is no text cannot be for a password, and nothing is pressed there.
        ("AXGroup" | "AXSplitGroup" | "AXRadioGroup" | "AXToolbar", "AXSubrole") => true,
        // Without a name this might be what tells what it does.
        ("AXButton" | "AXCheckBox" | "AXRadioButton" | "AXPopUpButton" | "AXMenuButton", "AXSubrole" | "AXTitleUIElement") => is_named,
        _ => false,
    };
    may_say_so && status == Some(kAXErrorFailure) && !is_of_a_page()
}

/// There should be an answer, but something went wrong. Not the same as an attribute the thing does not have.
fn is_broken(value: &Answer) -> bool {
    status(value).is_some_and(|status| !matches!(status, kAXErrorNoValue | kAXErrorAttributeUnsupported))
}
fn status(value: &Answer) -> Option<i32> {
    pair::<i32>(value, kAXValueAXErrorType)
}

fn problem(status: i32, app: &str) -> Problem {
    match status {
        kAXErrorAPIDisabled => Problem::about(ErrorCode::ControlNotAllowed, app),
        kAXErrorInvalidUIElement => Problem::new(ErrorCode::TargetGone),
        status => Problem::new(ErrorCode::Unsupported).because(status),
    }
}

impl Ax {
    fn app(pid: u32) -> Option<Self> {
        static LIMIT: Once = Once::new();
        LIMIT.call_once(|| {
            // SAFETY: a valid element that is let go afterwards. Set on this one, the limit holds for every question Helios asks.
            unsafe {
                if let Some(everything) = own(AXUIElementCreateSystemWide()) {
                    AXUIElementSetMessagingTimeout(raw(&everything), PATIENCE);
                }
            }
        });
        // SAFETY: gives an element that belongs to us.
        Some(Self(unsafe { own(AXUIElementCreateApplication(i32::try_from(pid).ok()?)) }?))
    }

    /// How long a question to exactly this one may take. None at all means as long as usual.
    fn wait_at_most(&self, time: Duration) {
        // SAFETY: a valid element, and a number of seconds.
        unsafe {
            AXUIElementSetMessagingTimeout(raw(&self.0), time.as_secs_f32());
        }
    }

    fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        // SAFETY: a valid element, and `pid` receives one number.
        let status = unsafe { AXUIElementGetPid(raw(&self.0), &raw mut pid) };
        (status == kAXErrorSuccess).then_some(pid)
    }

    /// Every question goes this way, and everything that is done to it. Helios' own windows are only asked on the main thread. None if that
    /// did not come to it: then nothing was asked and nothing done.
    fn there<R: 'static>(&self, ask: impl FnOnce(&Ax) -> R + 'static) -> Option<R> {
        if self.pid().is_some_and(crate::home::is_own) {
            let node = self.clone();
            crate::home::on_main(move || ask(&node))
        } else {
            Some(ask(self))
        }
    }

    /// What lies at this place of the screen, as far as this app knows.
    fn hit(&self, x: f64, y: f64) -> (i32, Answer) {
        let ask = move |node: &Ax| {
            let mut found = std::ptr::null();
            // SAFETY: a valid element, and the one that comes back belongs to us.
            unsafe {
                let status = AXUIElementCopyElementAtPosition(raw(&node.0), x as f32, y as f32, &raw mut found);
                (status, own(found))
            }
        };
        self.there(ask).unwrap_or((kAXErrorCannotComplete, None))
    }

    fn act(&self, action: &str) -> i32 {
        let action = name(action);
        // SAFETY: valid objects.
        self.there(move |node| unsafe { AXUIElementPerformAction(raw(&node.0), (&raw const *action).cast()) }).unwrap_or(kAXErrorCannotComplete)
    }

    /// Several attributes with one question. Those it does not have are None.
    fn ask<const N: usize>(&self, names: [&str; N]) -> std::result::Result<[Answer; N], i32> {
        let names = CFArray::from_retained_objects(&names.map(name));
        let ask = move |node: &Ax| {
            let mut values = std::ptr::null();
            // SAFETY: valid objects, and the list that comes back belongs to us.
            unsafe {
                let status = AXUIElementCopyMultipleAttributeValues(raw(&node.0), (&raw const *names).cast(), 0, &raw mut values);
                (status, own(values))
            }
        };
        let (status, values) = self.there(ask).unwrap_or((kAXErrorCannotComplete, None));
        if status != kAXErrorSuccess {
            return Err(status);
        }
        let mut values = values.map(list).unwrap_or_default().into_iter();
        Ok(std::array::from_fn(|_| values.next()))
    }

    fn all(&self, attribute: &str, most: u32) -> Vec<Ax> {
        self.try_all(attribute, most).unwrap_or_default()
    }

    /// None if it could not be read. Nothing is an empty list.
    fn try_all(&self, attribute: &str, most: u32) -> Option<Vec<Ax>> {
        match self.list_of(attribute, most) {
            Ok(list) => Some(list),
            // The last one is what macOS says about an empty list.
            Err(kAXErrorNoValue | kAXErrorAttributeUnsupported | kAXErrorIllegalArgument) => Some(vec![]),
            Err(_) => None,
        }
    }

    fn list_of(&self, attribute: &str, most: u32) -> std::result::Result<Vec<Ax>, i32> {
        let attribute = name(attribute);
        let ask = move |node: &Ax| {
            let mut values = std::ptr::null();
            // SAFETY: valid objects, and the list that comes back belongs to us.
            unsafe {
                let status = AXUIElementCopyAttributeValues(raw(&node.0), (&raw const *attribute).cast(), 0, most as isize, &raw mut values);
                (status, own(values))
            }
        };
        let (status, values) = self.there(ask).unwrap_or((kAXErrorCannotComplete, None));
        match status {
            kAXErrorSuccess => Ok(values.map(list).unwrap_or_default().into_iter().filter_map(|value| ax(&Some(value))).collect()),
            status => Err(status),
        }
    }

    /// The pages within this page, however deep. None if the app has no such search or did not answer, or if there may be more.
    ///
    /// The search is a plain name that browsers listen for, like the ones that wake them: a public function carries it, and an app
    /// that does not know it says so. Measured in Chrome 159: it finds frames of other sites too, in 6 ms on a page for which a walk
    /// through everything takes longer than 700.
    fn frames(&self) -> Option<Vec<Ax>> {
        let most = CFNumber::new_i32(MOST_FRAMES);
        let words = ["AXSearchKey", "AXDirection", "AXResultsLimit"].map(name);
        let values: [CFRetained<CFType>; 3] = [name("AXFrameSearchKey").into(), name("AXDirectionNext").into(), most.into()];
        let with = CFDictionary::<CFString, CFType>::from_slices(&words.each_ref().map(|word| &**word), &values.each_ref().map(|value| &**value));
        let ask = move |node: &Ax| {
            let mut found = std::ptr::null();
            // SAFETY: valid objects that live longer than the call, and what comes back belongs to us.
            unsafe {
                let status = AXUIElementCopyParameterizedAttributeValue(
                    raw(&node.0),
                    (&raw const *name("AXUIElementsForSearchPredicate")).cast(),
                    (&raw const *with).cast(),
                    &raw mut found,
                );
                (status, own(found))
            }
        };
        let (status, found) = self.there(ask)?;
        if status != kAXErrorSuccess {
            return None;
        }
        let found = found?;
        found.downcast_ref::<CFArray>()?;
        let found = list(found);
        let count = found.len();
        let frames: Vec<_> = found.into_iter().filter_map(|frame| ax(&Some(frame))).collect();
        if frames.len() != count || count >= MOST_FRAMES as usize {
            return None;
        }
        // A frame that is asked names itself as well.
        Some(frames.into_iter().filter(|frame| frame != self).collect())
    }

    fn count(&self, attribute: &str) -> Option<u32> {
        let attribute = name(attribute);
        let (status, count) = self.there(move |node| {
            let mut count = 0;
            // SAFETY: valid objects, and `count` receives one number.
            let status = unsafe { AXUIElementGetAttributeValueCount(raw(&node.0), (&raw const *attribute).cast(), &raw mut count) };
            (status, count)
        })?;
        (status == kAXErrorSuccess).then(|| u32::try_from(count).unwrap_or(u32::MAX))
    }

    fn actions(&self) -> Vec<Action> {
        let ask = |node: &Ax| {
            let mut names = std::ptr::null();
            // SAFETY: a valid element, and the list that comes back belongs to us.
            unsafe {
                let status = AXUIElementCopyActionNames(raw(&node.0), &raw mut names);
                own(names).filter(|_| status == kAXErrorSuccess)
            }
        };
        let names = self.there(ask).flatten();
        let known = |found: CFRetained<CFType>| {
            let found = text(&Some(found))?;
            ACTIONS.iter().find(|(_, name)| *name == found).map(|(action, _)| *action)
        };
        names.map(list).unwrap_or_default().into_iter().filter_map(known).collect()
    }

    /// The names of everything an app tells about it. For `helios --read`, to find out how things of one kind differ.
    #[cfg(debug_assertions)]
    fn attributes(&self) -> Vec<String> {
        let ask = |node: &Ax| {
            let mut names = std::ptr::null();
            // SAFETY: a valid element, and the list that comes back belongs to us.
            unsafe {
                let status = AXUIElementCopyAttributeNames(raw(&node.0), &raw mut names);
                own(names).filter(|_| status == kAXErrorSuccess)
            }
        };
        let names = self.there(ask).flatten();
        names.map(list).unwrap_or_default().into_iter().filter_map(|found| text(&Some(found))).collect()
    }

    fn set(&self, attribute: &str, value: &CFType) -> std::result::Result<(), i32> {
        // SAFETY: a valid object, which is held once more.
        let (attribute, value) = (name(attribute), unsafe { CFRetained::retain(NonNull::from(value)) });
        // SAFETY: valid objects that live longer than the call.
        let ask = move |node: &Ax| unsafe { AXUIElementSetAttributeValue(raw(&node.0), (&raw const *attribute).cast(), raw(&value)) };
        match self.there(ask).unwrap_or(kAXErrorCannotComplete) {
            kAXErrorSuccess => Ok(()),
            status => Err(status),
        }
    }
}

const ACTIONS: [(Action, &str); 7] = [
    (Action::Press, "AXPress"),
    (Action::Open, "AXOpen"),
    (Action::ShowMenu, "AXShowMenu"),
    (Action::Pick, "AXPick"),
    (Action::Cancel, "AXCancel"),
    (Action::ScrollPageUp, "AXScrollUpByPage"),
    (Action::ScrollPageDown, "AXScrollDownByPage"),
];

fn role(role: &str, subrole: &str) -> Role {
    match (role, subrole) {
        (_, "AXSecureTextField") => Role::SecureField,
        (_, "AXTabButton") => Role::Tab,
        ("AXButton", _) => Role::Button,
        ("AXLink", _) => Role::Link,
        ("AXTextField" | "AXComboBox" | "AXDateField" | "AXTimeField", _) => Role::Field,
        ("AXTextArea", _) => Role::TextArea,
        ("AXCheckBox", _) => Role::Checkbox,
        ("AXRadioButton", _) => Role::Radio,
        ("AXPopUpButton" | "AXMenuButton", _) => Role::Popup,
        // Until `extra_role` has seen more of it.
        ("AXMenuBarItem", "AXMenuExtra") => Role::Symbol,
        ("AXMenuItem" | "AXMenuBarItem", _) => Role::MenuItem,
        ("AXDockItem", _) => Role::Button,
        ("AXRow", _) => Role::Row,
        ("AXCell", _) => Role::Cell,
        ("AXSlider", _) => Role::Slider,
        ("AXIncrementor", _) => Role::Stepper,
        ("AXDisclosureTriangle", _) => Role::Disclosure,
        ("AXImage", _) => Role::Image,
        ("AXStaticText", _) => Role::Text,
        ("AXHeading", _) => Role::Heading,
        ("AXList" | "AXOutline" | "AXContentList" | "AXBrowser", _) => Role::List,
        ("AXTable" | "AXGrid", _) => Role::Table,
        ("AXWebArea" | "AXScrollArea", _) => Role::Area,
        ("AXGroup" | "AXSplitGroup" | "AXToolbar" | "AXTabGroup" | "AXSheet" | "AXWindow" | "AXRadioGroup" | "AXMenu" | "AXLayoutArea", _) => Role::Group,
        _ => Role::Other,
    }
}

/// Apple's own symbols in the menu bar that open a panel and do nothing else.
const PANELS: [&str; 5] =
    ["com.apple.menuextra.controlcenter", "com.apple.menuextra.clock", "com.apple.menuextra.battery", "com.apple.menuextra.sound", "com.apple.menuextra.wifi"];

/// A symbol at the right of the menu bar counts as a list that opens only if that is sure: it has a menu, or it is one of
/// Apple's few. `owner` is the app it belongs to.
fn extra_role(owner: Option<&str>, identifier: &str, has_menu: bool) -> Role {
    let is_system = matches!(owner, Some("com.apple.controlcenter" | "com.apple.systemuiserver" | "com.apple.MenuBarAgent"));
    if has_menu || is_system && PANELS.contains(&identifier) { Role::Popup } else { Role::Symbol }
}

/// The identifier of the app this control belongs to.
fn owner(node: &Ax) -> Option<String> {
    let app = objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(node.pid()?)?;
    app.bundleIdentifier().map(|id| id.to_string())
}

/// What the question for a vault needs to know of one thing in a window.
struct Part<T> {
    role: String,
    /// Of a page.
    address: String,
    /// What stands in it, if it is a text field.
    value: String,
    parts: Vec<T>,
    /// Of a page: all pages within it, if the browser could be asked for them. Then nothing else in it has to be looked through.
    frames: Option<Vec<T>>,
    /// False if something of this could not be asked.
    is_whole: bool,
}
/// More frames than a page has, also one full of adverts.
const MOST_FRAMES: i32 = 200;
/// More things than a browser has around its pages, also with very many tabs.
const MOST_LOOKED: usize = 3000;
/// More windows than are looked at. An app with as many may have others.
const MOST_WINDOWS_ASKED: u32 = 64;
/// How far into a page a frame is looked for. What an extension lays over a page stands near its top, and is met early.
const MOST_IN_PAGES: usize = 600;
/// For a picture that has been made, which is only used if everything in the pages could be looked at.
const MOST_IN_PAGES_ANEW: usize = 3000;
const LONGEST_IN_PAGES_ANEW: Duration = Duration::from_millis(500);
/// An app that takes longer than this for so many questions is slow, and then nobody knows.
const LONGEST_IN_PAGES: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    Yes,
    No,
    Unknown,
    /// No vault among what was looked at, and there is more.
    TooLong,
}

/// Whether the page of a window is a password vault, and what is in its pages, to be looked through for frames. Nothing in a
/// page is looked at, only its address. Only if no page tells one, as before a browser was asked for its pages, a vault in the
/// line of the browser counts. A thing that cannot be asked, or more of them than are looked at, may hide anything.
fn around_pages<T>(window: T, look: impl Fn(&T) -> Option<Part<T>>) -> (Holds, Vec<T>) {
    let (mut waiting, mut looked, mut inside) = (VecDeque::from([window]), 0, vec![]);
    let (mut has_address, mut is_written, mut is_unknown) = (false, false, false);
    while let Some(node) = waiting.pop_front() {
        looked += 1;
        if looked > MOST_LOOKED {
            is_unknown = true;
            break;
        }
        let Some(part) = look(&node) else {
            is_unknown = true;
            continue;
        };
        is_unknown |= !part.is_whole;
        match part.role.as_str() {
            "AXWebArea" if vaults::is_vault(&part.address) => return (Holds::Yes, vec![]),
            "AXWebArea" => {
                has_address |= !part.address.is_empty();
                inside.extend(part.frames.unwrap_or(part.parts));
            }
            role => {
                is_written |= matches!(role, "AXTextField" | "AXComboBox") && vaults::is_vault(&part.value);
                waiting.extend(part.parts);
            }
        }
    }
    let holds = match () {
        () if is_written && !has_address => Holds::Yes,
        () if is_unknown => Holds::Unknown,
        () => Holds::No,
    };
    (holds, inside)
}

/// Whether a frame with a vault lies in these pages, such as the menu or the window of an extension. A long page is not looked
/// through to its end: it would never be done, and every long page would count as unknown. So what is nearest to the top, and
/// nearest to the first and the last of what stands beside it, is looked at first: what is laid over a page mostly stands after
/// all that is in it.
///
/// Unknown if something could not be asked or the time has passed, TooLong if there is more than `most`: neither is a no. All this
/// is only for browsers that cannot be asked for the frames alone, see `Ax::frames`.
fn holds_framed<T>(inside: Vec<T>, most: usize, longest: Duration, look: impl Fn(&T) -> Option<Part<T>>) -> Holds {
    // By how far it is from the top and the ends, then by when it was met.
    let mut waiting = BTreeMap::new();
    let mut met = 0_usize;
    let mut wait = |waiting: &mut BTreeMap<(usize, usize), T>, far: usize, nodes: Vec<T>| {
        let count = nodes.len();
        for (place, node) in nodes.into_iter().enumerate() {
            met += 1;
            waiting.insert((far + place.min(count - 1 - place), met), node);
        }
    };
    wait(&mut waiting, 0, inside);
    let (end, mut is_unknown) = (Instant::now() + longest, false);
    for _ in 0..most {
        let Some(((far, _), node)) = waiting.pop_first() else { break };
        if Instant::now() >= end {
            return Holds::Unknown;
        }
        let Some(part) = look(&node) else {
            is_unknown = true;
            continue;
        };
        is_unknown |= !part.is_whole;
        if part.role == "AXWebArea" && vaults::is_vault(&part.address) {
            return Holds::Yes;
        }
        wait(&mut waiting, far + 1, part.frames.unwrap_or(part.parts));
    }
    match () {
        () if is_unknown => Holds::Unknown,
        () if !waiting.is_empty() => Holds::TooLong,
        () => Holds::No,
    }
}

/// The pages of the window in front first, and with a count of their own, so that those of other windows take nothing from them.
fn holds_framed_in<T>(front: Vec<T>, others: Vec<T>, most: usize, longest: Duration, look: impl Fn(&T) -> Option<Part<T>>) -> Holds {
    match holds_framed(front, most, longest, &look) {
        Holds::Yes => Holds::Yes,
        first => match holds_framed(others, most, longest, &look) {
            Holds::No => first,
            Holds::TooLong if first == Holds::Unknown => first,
            second => second,
        },
    }
}

/// Asked once more if not everything could be asked: what is in a page comes and goes while it is looked at. Not if it took long,
/// and never after a picture was made: what could not be asked then may have been in it.
fn asked(is_anew: bool, mut ask: impl FnMut() -> Vault) -> Vault {
    let start = Instant::now();
    match ask() {
        Vault::Unknown if !is_anew && start.elapsed() < LONGEST_IN_PAGES => ask(),
        answer => answer,
    }
}

/// For one app, from its window in front and all of them. None: that question was not answered.
fn vault_of<T: Clone + PartialEq>(
    front: Option<Option<T>>,
    windows: Option<Vec<T>>,
    framed: impl FnOnce(Vec<T>, Vec<T>) -> Holds,
    look: impl Fn(&T) -> Option<Part<T>>,
) -> Vault {
    let Some(front) = front else { return Vault::Unknown };
    let (holds, inside) = front.clone().map_or((Holds::No, vec![]), |window| around_pages(window, &look));
    let mut beside = vec![];
    match holds {
        Holds::Yes => return Vault::InFront,
        Holds::Unknown | Holds::TooLong => return Vault::Unknown,
        Holds::No => {}
    }
    let Some(windows) = windows else { return Vault::Unknown };
    let mut is_unknown = windows.len() >= MOST_WINDOWS_ASKED as usize;
    for window in windows.into_iter().filter(|window| Some(window) != front.as_ref()) {
        let (holds, more) = around_pages(window, &look);
        match holds {
            Holds::Yes => return Vault::NoPicture,
            holds => is_unknown |= holds == Holds::Unknown,
        }
        beside.extend(more);
    }
    if is_unknown {
        return Vault::Unknown;
    }
    match framed(inside, beside) {
        Holds::Yes => Vault::NoPicture,
        Holds::Unknown | Holds::TooLong => Vault::Unknown,
        Holds::No => Vault::No,
    }
}

/// What was found for this app, if it is still good. Never for whoever asks anew.
fn still<V: Copy>(kept: Option<(u32, Instant, V)>, pid: u32, holds: Duration, is_anew: bool) -> Option<V> {
    kept.filter(|(of, when, _)| !is_anew && *of == pid && when.elapsed() < holds).map(|(.., value)| value)
}

/// `is_searched`: the app is one whose search for frames is known to find all of them. An empty answer of any other proves nothing.
fn part(node: &Ax, is_searched: bool) -> Option<Part<Ax>> {
    let [role, subrole, children] = node.ask(["AXRole", "AXSubrole", "AXChildren"]).ok()?;
    let mut is_whole = !is_broken(&children) && !is_broken(&subrole);
    let role = text(&role)?;
    let mut answer = |name: &str| {
        let value = node.ask([name]).ok().map(|[value]| value);
        is_whole &= value.as_ref().is_some_and(|value| !is_broken(value));
        value.flatten()
    };
    let mut address = String::new();
    let mut value = String::new();
    let frames = if is_searched && role == "AXWebArea" { node.frames() } else { None };
    if role == "AXWebArea" {
        address = answer("AXURL").and_then(|url| Some(url.downcast_ref::<CFURL>()?.string().to_string())).unwrap_or_default();
    }
    // The value of a password field is not even asked for, nor of one that may be a password field.
    let is_secret = is_broken(&subrole) || text(&subrole).as_deref() == Some("AXSecureTextField");
    if matches!(role.as_str(), "AXTextField" | "AXComboBox") && !is_secret {
        value = text(&answer("AXValue")).unwrap_or_default();
    }
    let parts = children.map(list).unwrap_or_default().into_iter().filter_map(|child| ax(&Some(child))).collect();
    Some(Part { role, address, value, parts, frames, is_whole })
}

/// What was found in the pages of an app, so that not every frame of a picture looks through them again.
const FRAMED_HOLDS: Duration = Duration::from_millis(300);
/// So long an answer about an app holds: macOS asks for it once for every window it has.
const VAULT_HOLDS: Duration = Duration::from_millis(40);

/// Those that can have a symbol in the menu bar at all, first those that live there: an app without a Dock icon.
fn may_have_symbols(pids: &[u32]) -> Vec<u32> {
    let mut all: Vec<_> = pids
        .iter()
        .filter_map(|&pid| {
            let app = objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(i32::try_from(pid).ok()?)?;
            let policy = app.activationPolicy();
            (policy != NSApplicationActivationPolicy::Prohibited).then_some((policy != NSApplicationActivationPolicy::Accessory, pid))
        })
        .collect();
    all.sort_by_key(|(is_usual, _)| *is_usual);
    all.into_iter().map(|(_, pid)| pid).collect()
}

/// Asks one app after the other until the time they have together is over, or enough has been found. `ask` gets the time that
/// is left and how many are still wanted.
fn within<T>(pids: &[u32], budget: Duration, most: usize, mut ask: impl FnMut(u32, &dyn Fn() -> Duration, usize) -> Vec<T>) -> Vec<(u32, T)> {
    let end = Instant::now() + budget;
    let left = || end.saturating_duration_since(Instant::now());
    let mut found = vec![];
    for &pid in pids {
        if found.len() >= most || left().is_zero() {
            break;
        }
        let room = most - found.len();
        found.extend(ask(pid, &left, room).into_iter().take(room).map(|one| (pid, one)));
    }
    found
}

/// The symbols of one app. It is asked for them and for nothing else.
fn symbols_of(pid: u32, left: &dyn Fn() -> Duration, room: usize) -> Vec<Element> {
    // No question to it takes longer than is left, and one that hangs does not take everything from the others.
    let hurry = |node: &Ax| node.wait_at_most(left().min(SYMBOL_PATIENCE).max(Duration::from_millis(1)));
    let Some(app) = Ax::app(pid) else { return vec![] };
    hurry(&app);
    let Some(bar) = app.ask(["AXExtrasMenuBar"]).ok().and_then(|[extras]| ax(&extras)) else { return vec![] };
    hurry(&bar);
    let mut nodes = vec![];
    for part in bar.all("AXChildren", 20) {
        if left().is_zero() {
            break;
        }
        hurry(&part);
        // Since macOS 27 each symbol lies in a wrapping of its own.
        let is_wrapping = kind(&part).as_deref() == Some("AXGroup");
        nodes.extend(if is_wrapping { part.all("AXChildren", 4) } else { vec![part] });
    }
    let mut found = vec![];
    let mut within = None;
    for node in nodes.into_iter().take(room) {
        if left().is_zero() {
            break;
        }
        hurry(&node);
        let around = within.get_or_insert_with(|| context(&node)).clone();
        let alone = Limits { visited: 1, listed: 1, depth: 2, children: 30, total: left() };
        let element = tree::read(&Reading, vec![node], EVERYWHERE, around, alone).0.pop();
        // Whoever presses it later waits as long as usual.
        if let Some(element) = &element
            && let Ok(kept) = native(element)
        {
            kept.wait_at_most(Duration::ZERO);
        }
        found.extend(element.filter(|element| matches!(element.role, Role::Symbol | Role::Popup)));
    }
    found
}

struct Reading;

impl Source for Reading {
    type Node = Ax;

    fn look(&self, node: &Ax) -> Option<Thing> {
        let answers = node.ask(ASKED).ok()?;
        let get = |wanted: &str| ASKED.iter().position(|name| *name == wanted).map_or(&None, |place| &answers[place]);
        let (kind, subrole) = (text(get("AXRole"))?, text(get("AXSubrole")).unwrap_or_default());
        let role = match role(&kind, &subrole) {
            Role::Symbol => {
                let has_menu = node.all("AXChildren", 4).iter().any(|child| self::kind(child).as_deref() == Some("AXMenu"));
                extra_role(owner(node).as_deref(), &text(get("AXIdentifier")).unwrap_or_default(), has_menu)
            }
            // Perhaps a password. Then its value is not even looked at.
            Role::Field if is_broken(get("AXSubrole")) => Role::SecureField,
            role => role,
        };
        let value = get("AXValue");
        let is_switch = matches!(role, Role::Checkbox | Role::Radio | Role::Tab);
        let mut names: Vec<_> = NAMES
            .iter()
            .filter_map(|name| text(get(name)))
            .filter(|name| !name.trim().is_empty() && !(role == Role::Image && tree::is_no_name(name)))
            .collect();
        if let Some((_, name)) = WINDOW_BUTTONS.iter().find(|(known, _)| *known == subrole) {
            names = vec![name.to_string()];
        }
        if role == Role::Tab {
            names.iter_mut().for_each(|name| *name = tree::steady_name(name).to_string());
        }
        let page = std::cell::OnceCell::new();
        // Everything that says what it is and what it is called. An answer that failed is not the same as no answer.
        // Everything in a page knows its classes, also if it has none. Whoever does not say clearly that it knows nothing of that counts as one.
        let is_of_a_page = || *page.get_or_init(|| !node.ask(["AXDOMClassList"]).is_ok_and(|[classes]| status(&classes) == Some(kAXErrorAttributeUnsupported)));
        let is_named = !names.is_empty();
        let fails = |name: &str| is_broken(get(name)) && !is_no_by_appkit(&kind, name, status(get(name)), is_named, is_of_a_page);
        let mut is_unread = ["AXSubrole", "AXTitleUIElement", "AXPosition", "AXSize", "AXIdentifier"].iter().chain(&NAMES).any(|name| fails(name));
        is_unread |= role == Role::Text && is_broken(value);
        // A page without its address may be anybody's.
        is_unread |= kind == "AXWebArea" && is_broken(get("AXURL"));
        if names.is_empty()
            && let Some(title) = ax(get("AXTitleUIElement"))
        {
            match title.ask(["AXValue", "AXTitle"]) {
                Ok([value, title]) => {
                    is_unread |= is_broken(&value) || is_broken(&title);
                    names.extend(text(&value).or(text(&title)));
                }
                Err(_) => is_unread = true,
            }
        }
        let mut states = vec![];
        let is_control =
            !matches!(role, Role::Text | Role::Heading | Role::Image | Role::Group | Role::Area | Role::Other | Role::List | Role::Table | Role::Cell);
        let mut state = |is_so: bool, state| {
            if is_so {
                states.push(state)
            }
        };
        state(is_control && flag(get("AXEnabled")) == Some(false), State::Disabled);
        state(flag(get("AXFocused")) == Some(true), State::Focused);
        let on = number(value).or(flag(value).map(f64::from));
        state(flag(get("AXSelected")) == Some(true) || role == Role::Tab && on == Some(1.0), State::Selected);
        if matches!(role, Role::Checkbox | Role::Radio) {
            state(on == Some(0.0), State::Off);
            state(on == Some(1.0), State::On);
            state(on == Some(2.0), State::Mixed);
        }
        // Only one with a mark says so. Most items cannot have one, and then "off" would be wrong.
        state(role == Role::MenuItem && text(get("AXMenuItemMarkChar")).is_some_and(|mark| mark.contains(['✓', '✔'])), State::On);
        if matches!(role, Role::Disclosure | Role::Row | Role::Popup) {
            let is_open = flag(get("AXExpanded"));
            state(is_open == Some(true), State::Expanded);
            state(is_open == Some(false) && role == Role::Disclosure, State::Collapsed);
        }
        let (at, size) = (pair::<CGPoint>(get("AXPosition"), kAXValueCGPointType), pair::<CGSize>(get("AXSize"), kAXValueCGSizeType));
        let value = match role {
            Role::SecureField => None, // not even looked at
            _ if is_switch => None,
            _ => text(value).or_else(|| number(value).map(|number| number.to_string())),
        };
        Some(Thing {
            role,
            names,
            value,
            identifier: text(get("AXIdentifier")).unwrap_or_default(),
            frame: at.zip(size).map(|(at, size)| Rect::new(at.x, at.y, size.width, size.height)),
            states,
            actions: if is_control || matches!(role, Role::Image | Role::Group | Role::Other | Role::Cell) { node.actions() } else { vec![] },
            is_search: subrole == "AXSearchField",
            is_window: kind == "AXWindow",
            is_app: kind == "AXApplication",
            is_overlay: matches!(kind.as_str(), "AXMenu" | "AXPopover"),
            is_ornament: matches!(kind.as_str(), "AXScrollBar" | "AXGrowArea" | "AXSplitter" | "AXRuler"),
            is_broken: is_unread,
            leads_to: get("AXURL")
                .as_ref()
                .filter(|_| role == Role::Link || kind == "AXWebArea")
                .and_then(|url| Some(url.downcast_ref::<CFURL>()?.string().to_string()))
                .unwrap_or_default(),
            file: get("AXURL").as_ref().and_then(|url| url.downcast_ref::<CFURL>()?.to_file_path()),
            is_page: kind == "AXWebArea",
            clips: kind == "AXScrollArea" || kind == "AXWebArea",
            native: Arc::new(node.clone()),
        })
    }

    fn inside(&self, node: &Ax, thing: &Thing, most: u32) -> Option<(Vec<Ax>, u32)> {
        if matches!(thing.role, Role::List | Role::Table) {
            if let Some(all) = node.count("AXRows").filter(|all| *all > 0) {
                let rows = node.all("AXVisibleRows", most);
                let shown = node.count("AXVisibleRows").unwrap_or(rows.len() as u32);
                if !rows.is_empty() {
                    return Some((rows, all.saturating_sub(shown)));
                }
            }
            let shown = node.all("AXVisibleChildren", most);
            if !shown.is_empty() {
                let all = node.count("AXChildren").unwrap_or(0);
                let count = node.count("AXVisibleChildren").unwrap_or(shown.len() as u32);
                return Some((shown, all.saturating_sub(count)));
            }
        }
        Some((node.try_all("AXChildren", most)?, 0))
    }
}

/// Where the icons of the Dock are. One that hides itself lies outside of the screen then.
pub(crate) fn dock() -> Option<Rect> {
    let id = objc2_foundation::NSString::from_str("com.apple.dock");
    let app = objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).firstObject()?;
    let parts = Ax::app(u32::try_from(app.processIdentifier()).ok()?)?.all("AXChildren", 4);
    parts.iter().find_map(|part| {
        let [role, at, size] = part.ask(["AXRole", "AXPosition", "AXSize"]).ok()?;
        let (at, size) = (pair::<CGPoint>(&at, kAXValueCGPointType)?, pair::<CGSize>(&size, kAXValueCGSizeType)?);
        (text(&role)? == "AXList").then(|| Rect::new(at.x, at.y, size.width, size.height))
    })
}

/// Moves the front window of this app there. False if the app has not made it as large or as small as that.
pub(crate) fn arrange(app: &App, to: Area) -> Result<bool> {
    const SETTLES: Duration = Duration::from_millis(1500);
    let root = Ax::app(app.pid).ok_or_else(|| Problem::about(ErrorCode::AppNotFound, &app.name))?;
    let [focused, main] = root.ask(["AXFocusedWindow", "AXMainWindow"]).map_err(|status| problem(status, &app.name))?;
    let window = ax(&focused).or_else(|| ax(&main)).ok_or_else(|| Problem::about(ErrorCode::TargetGone, &app.name).because("no window"))?;
    let is_full = || window.ask(["AXFullScreen"]).ok().and_then(|[full]| flag(&full)) == Some(true);
    let gone = || Problem::about(ErrorCode::TargetGone, &app.name);
    let until = |is_so: &dyn Fn() -> bool| {
        let end = Instant::now() + SETTLES;
        while !is_so() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(30));
        }
        is_so()
    };
    let refused = |status| if status == kAXErrorAPIDisabled { problem(status, &app.name) } else { Problem::about(ErrorCode::Unsupported, &app.name) };
    if is_full() != (to == Area::FullScreen) {
        window.set("AXFullScreen", CFBoolean::new(to == Area::FullScreen)).map_err(refused)?;
        if !until(&|| is_full() == (to == Area::FullScreen)) {
            return Err(Problem::about(ErrorCode::Unsupported, &app.name));
        }
        // The way back is a movement of its own.
        std::thread::sleep(Duration::from_millis(if to == Area::FullScreen { 0 } else { 700 }));
    }
    let now = frame(&window).ok_or_else(gone)?;
    if to == Area::FullScreen {
        return Ok(true);
    }
    let free = crate::desk::free_around(now).ok_or_else(gone)?;
    let wanted = to.on(free, now);
    let (at, size) = (CGPoint { x: wanted.x, y: wanted.y }, CGSize { width: wanted.width, height: wanted.height });
    // SAFETY: both stand still during the calls, are of the kind that is named, and the value that comes back belongs to us.
    let (at, size) =
        unsafe { (own(AXValueCreate(kAXValueCGPointType, (&raw const at).cast())), own(AXValueCreate(kAXValueCGSizeType, (&raw const size).cast()))) };
    let (at, size) = (at.ok_or_else(gone)?, size.ok_or_else(gone)?);
    // In this order, because a window that would hang out of the display is made smaller by the system, and one more time for its place.
    for (attribute, value) in [("AXPosition", &at), ("AXSize", &size), ("AXPosition", &at)] {
        window.set(attribute, value).map_err(refused)?;
    }
    // Terminals grow by whole letters.
    let is_so = |one: &Rect| {
        [(one.x, wanted.x), (one.y, wanted.y), (one.width, wanted.width), (one.height, wanted.height)].iter().all(|(is, was)| (is - was).abs() < 24.0)
    };
    Ok(until(&|| frame(&window).as_ref().is_some_and(is_so)))
}

pub(crate) fn bring_forward(pid: u32) {
    if let Some(root) = Ax::app(pid) {
        let _ = root.set("AXFrontmost", CFBoolean::new(true)); // whether it has worked is looked at afterwards
    }
}

/// What is around a single control, found from the inside out, in the words in which a whole window is read.
fn context(node: &Ax) -> Context {
    let (mut outer, mut at) = (vec![], node.clone());
    for _ in 0..MOST_PARENTS {
        let Some(parent) = at.ask(["AXParent"]).ok().and_then(|[parent]| ax(&parent)) else { return Context::unknown() };
        let Some((thing, label)) = tree::again(&Reading, &parent) else { return Context::unknown() };
        // The desktop has no window around it, only the app.
        let (is_app, is_window) = (thing.is_app, thing.is_window);
        if !is_app {
            outer.push((thing, label));
        }
        if is_app || is_window {
            let mut within = Context::window();
            outer.iter().rev().for_each(|(thing, label)| within.enter(thing, label));
            return within;
        }
        at = parent;
    }
    Context::unknown()
}

/// Every window that was met, with a number of its own. macOS says whether two elements stand for the same window, and that is
/// the only public way to tell two of the same name at the same place apart.
#[derive(Default)]
struct Windows {
    met: Vec<(CFRetained<CFType>, WindowMark)>,
    count: u64,
    /// The app, and its window that was read last.
    read: Option<(u32, WindowMark)>,
}
// SAFETY: as for `Ax`.
unsafe impl Send for Windows {}
const MOST_WINDOWS: usize = 64;

impl Windows {
    fn mark(&mut self, window: &CFRetained<CFType>) -> WindowMark {
        if let Some((_, mark)) = self.met.iter().find(|(met, _)| met == window) {
            return *mark;
        }
        self.count += 1;
        if self.met.len() == MOST_WINDOWS {
            self.met.remove(0); // met again it gets a new number, and is refused once
        }
        self.met.push((window.clone(), WindowMark(self.count)));
        WindowMark(self.count)
    }
}

/// The apps that show their pages because Helios asked, each with what it was asked by, and when it was last read. One list for
/// every reader, because each of them may wake an app and any of them may read it.
#[derive(Default)]
struct Woken(Vec<(u32, &'static str, Instant)>);

impl Woken {
    fn woke(&mut self, pid: u32, by: &'static str, now: Instant) {
        self.0.retain(|(other, ..)| *other != pid);
        self.0.push((pid, by, now));
    }
    fn used(&mut self, pid: u32, now: Instant) {
        self.0.iter_mut().filter(|(other, ..)| *other == pid).for_each(|one| one.2 = now);
    }
    /// Takes those off the list that nobody has read for this long.
    fn unused(&mut self, limit: Duration, now: Instant) -> Vec<(u32, &'static str)> {
        let is_old = |read: Instant| now.saturating_duration_since(read) >= limit;
        let old = self.0.iter().filter(|(.., read)| is_old(*read)).map(|&(pid, by, _)| (pid, by)).collect();
        self.0.retain(|(.., read)| !is_old(*read));
        old
    }
}

fn woken() -> MutexGuard<'static, Woken> {
    static WOKEN: Mutex<Woken> = Mutex::new(Woken(Vec::new()));
    WOKEN.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// The context menu that was seen last, because an app says nowhere that it has one open. And the windows.
#[derive(Clone, Default)]
pub struct MacReader(Arc<Mutex<Option<Ax>>>, Arc<Mutex<Windows>>, Arc<Mutex<Known>>);

/// What is known about vaults. The last answers, for an app as a whole and for what is in its pages, with process and time.
#[derive(Default)]
struct Known {
    whole: Option<(u32, Instant, Vault)>,
    framed: Option<(u32, Instant, Holds)>,
    /// The apps in whose window the last reading has left a frame out.
    skipped: Vec<u32>,
}

/// So long all other windows of an app may take together. An app with one window only pays the question for its windows.
const BESIDE_TIME: Duration = Duration::from_millis(150);
/// So many other windows are looked into at all. The rest are told as not read.
const WINDOWS_TOLD: usize = 12;

/// The windows of a list, and whether they are surely all: it was read, it did not run up to the limit, and it holds the window in front, which has
/// just been read. Here no reason for a list that did not come means that there is nothing in it.
fn all_of<T: PartialEq>(list: std::result::Result<Vec<T>, i32>, front: Option<&T>, most: u32) -> (Vec<T>, bool) {
    let is_all = list.as_ref().is_ok_and(|list| list.len() < most as usize && front.is_none_or(|front| list.contains(front)));
    (list.unwrap_or_default(), is_all)
}

/// Whether a window has closed. Only a list that holds all of them can say so.
fn is_gone<T: PartialEq>(list: std::result::Result<Vec<T>, i32>, window: &T, front: Option<&T>, most: u32) -> bool {
    let (list, is_all) = all_of(list, front, most);
    is_all && !list.contains(window)
}

/// Stands for the windows of which nothing is known, not even how many. It may lie anywhere, so no picture is allowed.
fn nobody_knows() -> Beside {
    Beside {
        mark: WindowMark::UNLISTED,
        window: WindowRef { number: 0, title: String::new(), frame: Rect::default(), is_dialog: false },
        shown: Shown::Unread,
        elements: vec![],
        default_button: None,
        truncated: false,
        skipped: false,
        is_unsure: false,
        has_vault: false,
    }
}

/// What may be known of a window beside the active one. `is_put_away`: None if the app does not say.
fn shown_as(is_left_alone: bool, holds: Holds, is_put_away: Option<bool>) -> Shown {
    match (holds, is_put_away) {
        _ if is_left_alone || holds != Holds::No => Shown::Closed,
        (_, Some(true)) => Shown::PutAway,
        (_, Some(false)) => Shown::Read,
        (_, None) => Shown::Unread,
    }
}

/// Whether this belongs to this window, or to a sheet of it. One that names no window counts: the menus, and what is drawn over a page.
fn lies_in(node: &Ax, window: &Ax) -> bool {
    let named = node.ask(["AXWindow"]).ok().and_then(|[of]| ax(&of));
    is_within(named, window, |node| node.ask(["AXParent"]).ok().and_then(|[parent]| ax(&parent)))
}

/// A sheet hangs in the window it belongs to, so the way up from it leads there.
fn is_within<T: PartialEq>(of: Option<T>, window: &T, parent: impl Fn(&T) -> Option<T>) -> bool {
    of.is_none_or(|of| std::iter::successors(Some(of), parent).take(8).any(|one| one == *window))
}

/// A window with the sheet that is open in it.
struct Opened {
    sheet: Option<Ax>,
    is_dialog: bool,
    /// Something could not be read, and it may be a dialog after all.
    is_unsure: bool,
}
fn kind(node: &Ax) -> Option<String> {
    node.ask(["AXRole"]).ok().and_then(|[role]| text(&role))
}
/// The sheet among what is in a window, with the kind of each, and whether there may be one that was not seen: the list could not
/// be read, one of its parts could not, or there is more than was asked for.
fn sheet_among<T>(inside: Option<Vec<(Option<String>, T)>>, most: usize) -> (Option<T>, bool) {
    let Some(inside) = inside else { return (None, true) };
    let (is_full, has_unread) = (inside.len() >= most, inside.iter().any(|(kind, _)| kind.is_none()));
    let sheet = inside.into_iter().find(|(kind, _)| kind.as_deref() == Some("AXSheet")).map(|(_, sheet)| sheet);
    let is_unsure = has_unread || is_full && sheet.is_none();
    (sheet, is_unsure)
}
fn opened(window: &Ax, most: u32) -> std::result::Result<Opened, i32> {
    let inside = window.try_all("AXChildren", most).map(|inside| inside.into_iter().map(|child| (kind(&child), child)).collect());
    let (sheet, is_half_read) = sheet_among(inside, most as usize);
    let [subrole, modal] = window.ask(["AXSubrole", "AXModal"])?;
    let is_dialog = sheet.is_some() || flag(&modal) == Some(true) || matches!(text(&subrole).as_deref(), Some("AXDialog" | "AXSystemDialog"));
    Ok(Opened { sheet, is_dialog, is_unsure: is_half_read || is_broken(&subrole) || is_broken(&modal) })
}

fn left_alone() -> Problem {
    Problem::about(ErrorCode::BlockedByRule, "this window asks not to be captured")
}
fn frame(node: &Ax) -> Option<Rect> {
    let [at, size] = node.ask(["AXPosition", "AXSize"]).ok()?;
    let (at, size) = (pair::<CGPoint>(&at, kAXValueCGPointType)?, pair::<CGSize>(&size, kAXValueCGSizeType)?);
    Some(Rect::new(at.x, at.y, size.width, size.height))
}
/// Whether the window or sheet around this asks to be left alone.
fn is_in_one_left_alone(pid: u32, node: &Ax) -> bool {
    let look = |node: &Ax| {
        let [role, parent] = node.ask(["AXRole", "AXParent"]).ok()?;
        Some((text(&role)?, ax(&parent)))
    };
    lies_in_one(node.clone(), look, |window| asks_to_be_left_alone(pid, window.and_then(frame)))
}

/// From a control outwards. `asks` is about one window or sheet, and about None for one that could not be found: then any
/// window of the app that asks for it counts. Only a way that ends at the app has no window around it.
fn lies_in_one<T>(mut at: T, look: impl Fn(&T) -> Option<(String, Option<T>)>, asks: impl Fn(Option<&T>) -> bool) -> bool {
    for _ in 0..MOST_PARENTS {
        let Some((role, parent)) = look(&at) else { break };
        match role.as_str() {
            "AXSheet" if asks(Some(&at)) => return true,
            "AXWindow" => return asks(Some(&at)),
            "AXApplication" => return false,
            _ => {}
        }
        let Some(parent) = parent else { break };
        at = parent;
    }
    asks(None)
}

/// See `Ax::attributes`.
#[cfg(debug_assertions)]
pub fn attributes(element: &Element) -> Vec<String> {
    native(element).map(Ax::attributes).unwrap_or_default()
}
fn native(element: &Element) -> Result<&Ax> {
    element.native.as_any().downcast_ref().ok_or_else(|| Problem::new(ErrorCode::TargetGone))
}
/// It was switched on or off, or can no longer be used.
fn is_switched(one: &[State], other: &[State]) -> bool {
    [State::On, State::Off, State::Mixed, State::Disabled].iter().any(|state| one.contains(state) != other.contains(state))
}
/// Also its other names, the words on it and where it leads: the rules have looked at all of them.
fn is_called_the_same(element: &Element) -> bool {
    let alone = Limits { visited: 1, listed: 1, depth: 2, children: 80, total: std::time::Duration::from_millis(300) };
    let now = native(element).ok().and_then(|node| tree::read(&Reading, vec![node.clone()], EVERYWHERE, Context::window(), alone).0.pop());
    now.is_some_and(|now| (now.is_sure || !element.is_sure) && now.names == element.names && now.leads_to == element.leads_to)
}
fn is_same(one: Rect, other: Rect) -> bool {
    [one.x - other.x, one.y - other.y, one.width - other.width, one.height - other.height].iter().all(|gap| gap.abs() <= SAME)
}

impl MacReader {
    fn ask_for_vault(&self, app: &App, is_anew: bool) -> Vault {
        let mut known = self.known();
        if let Some(vault) = still(known.whole, app.pid, VAULT_HOLDS, is_anew) {
            return vault;
        }
        let Some(root) = Ax::app(app.pid) else { return Vault::Unknown };
        // Chromium, and everything made of it: there the search was measured.
        let is_searched = crate::apps::shows_pages_only_when_asked(app);
        let part = |node: &Ax| part(node, is_searched);
        let mut kept = still(known.framed, app.pid, FRAMED_HOLDS, is_anew);
        let mut vault = asked(is_anew, || {
            let front = root.ask(["AXFocusedWindow", "AXMainWindow"]).ok().and_then(|[focused, main]| {
                let is_answered = !is_broken(&focused) && !is_broken(&main);
                is_answered.then(|| ax(&focused).or(ax(&main)))
            });
            let windows = root.try_all("AXWindows", MOST_WINDOWS_ASKED);
            let framed = |inside, beside| {
                kept.take().unwrap_or_else(|| {
                    let (most, longest) = if is_anew { (MOST_IN_PAGES_ANEW, LONGEST_IN_PAGES_ANEW) } else { (MOST_IN_PAGES, LONGEST_IN_PAGES) };
                    let found = holds_framed_in(inside, beside, most, longest, part);
                    // The quick look only decides whether a picture is worth making. It is asked anew before the picture is used.
                    let found = if found == Holds::TooLong && !is_anew { Holds::No } else { found };
                    known.framed = matches!(found, Holds::Yes | Holds::No).then(|| (app.pid, Instant::now(), found));
                    found
                })
            };
            vault_of(front, windows, framed, part)
        });
        if vault == Vault::No && known.skipped.contains(&app.pid) {
            vault = Vault::NoPicture;
        }
        known.whole = Some((app.pid, Instant::now(), vault));
        vault
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.2.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn windows(&self) -> MutexGuard<'_, Windows> {
        self.1.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// The context menu, as long as it is really open.
    fn open_menu(&self) -> Option<Ax> {
        let mut menu = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        let is_open =
            menu.as_ref().and_then(|menu| Reading.look(menu)).is_some_and(|thing| thing.is_overlay && thing.frame.is_some_and(|frame| frame.height > 0.0));
        menu.take_if(|_| !is_open);
        menu.clone()
    }

    /// Whether nothing is missing in the surroundings when a control is read alone. For trying it out on real apps. Some apps
    /// name a frame only when they are asked from the inside, so there may be more.
    pub fn agrees(&self, element: &Element) -> bool {
        let Ok(alone) = native(element).map(context) else { return false };
        let mut parts = alone.around.split('/');
        alone.is_sure
            && alone.in_page == element.in_page
            && alone.page == element.page
            && element.around.split('/').all(|part| parts.any(|other| other == part))
    }
}

/// So much of a page is read at most: parts, letters, and time.
const PAGE_PARTS: usize = 14_000;
const PAGE_LETTERS: usize = 200_000;
const PAGE_TIME: std::time::Duration = std::time::Duration::from_millis(3500);
/// So many parts of the window lie around the page: the bars and tabs of the browser.
const MOST_AROUND_PAGE: usize = 400;

/// The page that is shown in the window in front of this app. A tab that is not shown is not in the window.
fn page_shown(pid: u32) -> Option<Ax> {
    let app = Ax::app(pid)?;
    let [focused, main] = app.ask(["AXFocusedWindow", "AXMainWindow"]).ok()?;
    let mut waiting = VecDeque::from([ax(&focused).or(ax(&main)).or_else(|| app.all("AXWindows", 1).pop())?]);
    for _ in 0..MOST_AROUND_PAGE {
        let node = waiting.pop_front()?;
        if kind(&node).as_deref() == Some("AXWebArea") {
            return Some(node);
        }
        waiting.extend(node.all("AXChildren", 100));
    }
    None
}

/// Puts the text of a page together, line by line.
struct Lines {
    all: String,
    line: String,
    left: usize,
    end: std::time::Instant,
}
impl Lines {
    fn is_over(&self) -> bool {
        self.left == 0 || self.all.len() + self.line.len() > PAGE_LETTERS || std::time::Instant::now() > self.end
    }
    fn break_line(&mut self) {
        let line = self.line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.trim_matches(['#', '|', ' ']).is_empty() {
            self.all += &line;
            self.all.push('\n');
        }
        self.line.clear();
    }
    /// `in_line`: whatever comes stays on this line, as in a headline or the cell of a table.
    fn read(&mut self, node: &Ax, in_line: bool, depth: usize) {
        if self.is_over() || depth > 90 {
            return;
        }
        self.left -= 1;
        let Ok([role, value]) = node.ask(["AXRole", "AXValue"]) else { return };
        let role = text(&role).unwrap_or_default();
        match role.as_str() {
            "AXStaticText" => {
                self.line += &text(&value).unwrap_or_default();
                self.line.push(' ');
            }
            // A frame inside the page may be a password vault, and one whose address nobody knows too. Chrome itself puts every page into another one.
            "AXWebArea"
                if depth > 0
                    && !Reading.look(node).is_some_and(|thing| !thing.is_broken && !thing.leads_to.is_empty() && !vaults::is_vault(&thing.leads_to)) => {}
            "AXImage" | "AXButton" | "AXTextField" | "AXTextArea" | "AXPopUpButton" | "AXMenu" | "AXMenuBar" | "AXColumn" | "AXScrollBar" => {}
            "AXHeading" => {
                self.break_line();
                self.line += "# ";
                node.all("AXChildren", 60).iter().for_each(|part| self.read(part, true, depth + 1));
                self.break_line();
            }
            "AXRow" => {
                self.break_line();
                for cell in node.all("AXChildren", 60) {
                    self.read(&cell, true, depth + 1);
                    self.line += "| ";
                }
                self.break_line();
            }
            "AXGroup" | "AXList" | "AXTable" | "AXWebArea" | "AXArticle" if !in_line => {
                self.break_line();
                node.all("AXChildren", 3000).iter().for_each(|part| self.read(part, false, depth + 1));
                self.break_line();
            }
            _ => node.all("AXChildren", 500).iter().for_each(|part| self.read(part, in_line, depth + 1)),
        }
    }
}

/// What is around a thing, found out once for each thing around it and kept while one window is read: on a page hundreds of things lie in the same
/// twenty boxes, and to ask for each of them again takes longer than all the rest.
#[derive(Default)]
struct Surroundings(Vec<(Ax, Around)>);
#[derive(Clone)]
enum Around {
    Known(Context),
    /// A password vault. Nothing in it is read.
    Vault,
    Unknown,
}
impl Surroundings {
    /// For whatever lies in `node`.
    fn inside(&mut self, node: &Ax) -> Around {
        // Outwards first, and only what kind of thing each is, so that nothing in a vault is looked at.
        let (mut way, mut at, mut start) = (vec![], node.clone(), None);
        for _ in 0..MOST_PARENTS {
            if let Some((_, known)) = self.0.iter().find(|(one, _)| *one == at) {
                start = Some(known.clone());
                break;
            }
            let Some(kind) = kind(&at) else { break };
            let is_outermost = matches!(kind.as_str(), "AXWindow" | "AXApplication");
            way.push((at.clone(), kind));
            if is_outermost {
                start = Some(Around::Known(Context::window()));
                break;
            }
            let Some(parent) = at.ask(["AXParent"]).ok().and_then(|[parent]| ax(&parent)) else { break };
            at = parent;
        }
        let mut now = start.unwrap_or(Around::Unknown);
        for (node, kind) in way.into_iter().rev() {
            if kind != "AXApplication"
                && let Around::Known(within) = &mut now
            {
                now = match tree::again(&Reading, &node) {
                    None => Around::Unknown,
                    Some((thing, _)) if thing.is_page && (vaults::is_vault(&thing.leads_to) || thing.is_broken && thing.leads_to.is_empty()) => Around::Vault,
                    Some((thing, label)) => {
                        within.enter(&thing, &label);
                        Around::Known(within.clone())
                    }
                };
            }
            self.0.push((node, now.clone()));
        }
        now
    }
    /// For this thing itself.
    fn of(&mut self, node: &Ax) -> Around {
        node.ask(["AXParent"]).ok().and_then(|[parent]| ax(&parent)).map_or(Around::Unknown, |parent| self.inside(&parent))
    }
}

/// How far apart the places are at which it is asked what lies there, in points: about a line of text, and a short word.
const DOWN_APART: f64 = 24.0;
const ACROSS_APART: f64 = 90.0;
/// So long at most, and so many things.
const LOOKS_ON_TOP: std::time::Duration = std::time::Duration::from_millis(450);
const MOST_ON_TOP: usize = 90;
/// What can be seen of a long page and was not reached by going through it: a menu that has opened over it, or what stands beside the text. It asks
/// at many places what lies on top there, where nothing is known yet.
fn on_top(pid: u32, of: &Ax, window: Rect, known: &[Element]) -> (Vec<Element>, bool) {
    let Some(app) = Ax::app(pid) else { return (vec![], false) };
    let end = std::time::Instant::now() + LOOKS_ON_TOP;
    let (mut found, mut seen, mut has_vault): (Vec<Element>, Vec<Ax>, bool) = (vec![], vec![], false);
    let mut surroundings = Surroundings::default();
    let holds = |element: &Element, at: Point| {
        !matches!(element.role, Role::Group | Role::Area | Role::List | Role::Table) && element.visible.is_some_and(|part| part.contains(at))
    };
    let alone = Limits { visited: 1, listed: 1, depth: 2, children: 30, total: std::time::Duration::from_millis(100) };
    let mut y = window.y + DOWN_APART / 2.0;
    while y < window.y + window.height {
        let mut x = window.x + ACROSS_APART / 3.0;
        while x < window.x + window.width {
            let at = Point { x, y };
            x += ACROSS_APART;
            if std::time::Instant::now() > end || found.len() >= MOST_ON_TOP {
                return (found, has_vault);
            }
            if known.iter().chain(&found).any(|element| holds(element, at)) {
                continue;
            }
            let (_, hit) = app.hit(at.x, at.y);
            // Another window of the app may lie there, and that one is read by itself or not at all.
            let Some(hit) = ax(&hit).filter(|hit| !seen.contains(hit) && lies_in(hit, of)) else { continue };
            // Before anything of it is read.
            if matches!(kind(&hit).as_deref(), None | Some("AXWebArea" | "AXWindow" | "AXApplication")) {
                seen.push(hit);
                continue;
            }
            let around = surroundings.of(&hit);
            if !matches!(around, Around::Known(_)) {
                has_vault |= matches!(around, Around::Vault);
                seen.push(hit);
                continue;
            }
            // From what was hit outwards to what can be pressed. A mere text counts if nothing around it does anything.
            let (mut node, mut best) = (Some(hit), None);
            for _ in 0..5 {
                let Some(here) = node else { break };
                if seen.contains(&here) {
                    best = None;
                    break;
                }
                seen.push(here.clone());
                let Some(thing) = Reading.look(&here) else { break };
                if thing.is_page || thing.is_window || thing.is_app {
                    break;
                }
                if tree::is_control(thing.role) {
                    best = Some(here);
                    break;
                }
                if best.is_none() && matches!(thing.role, Role::Text | Role::Heading | Role::Image) {
                    best = Some(here.clone());
                }
                node = here.ask(["AXParent"]).ok().and_then(|[parent]| ax(&parent));
            }
            let Some(best) = best else { continue };
            if known.iter().any(|element| native(element).is_ok_and(|one| *one == best)) {
                continue;
            }
            let Around::Known(within) = surroundings.of(&best) else { continue };
            if !within.is_sure {
                continue;
            }
            found.extend(tree::read(&Reading, vec![best], window, within, alone).0);
        }
        y += DOWN_APART;
    }
    (found, has_vault)
}

/// Whether one of the pages around this is a password vault. None if that cannot be found out: then nobody may look, but it is no vault either.
fn is_in_vault(node: &Ax) -> Option<bool> {
    let mut at = node.clone();
    for _ in 0..MOST_PARENTS {
        let kind = kind(&at)?;
        if kind == "AXWebArea" {
            let thing = Reading.look(&at)?;
            if vaults::is_vault(&thing.leads_to) || thing.is_broken && thing.leads_to.is_empty() {
                return Some(true);
            }
        }
        if kind == "AXWindow" || kind == "AXApplication" {
            return Some(false);
        }
        at = at.ask(["AXParent"]).ok().and_then(|[parent]| ax(&parent))?;
    }
    None
}

/// So many steps up from what has the keyboard.
const BOX_STEPS: usize = 14;
/// The largest part of a page around this that is still clearly smaller than the window: an opened menu, a question, a form.
fn box_around(node: &Ax, window: Rect) -> Option<Ax> {
    let (mut at, mut largest) = (node.clone(), None);
    for _ in 0..BOX_STEPS {
        let [parent] = at.ask(["AXParent"]).ok()?;
        at = ax(&parent)?;
        if kind(&at)? == "AXWebArea" {
            return largest;
        }
        if let Some(frame) = frame(&at).filter(|frame| frame.width > 0.0 && frame.height > 0.0) {
            if frame.width * frame.height > window.width * window.height * 0.5 {
                return largest;
            }
            largest = Some(at.clone());
        }
    }
    None // whatever this is, it is no page
}

/// So long a browser takes to look up what lies at a place.
const LOOKED_UP: std::time::Duration = std::time::Duration::from_millis(60);

impl MacReader {
    /// `is_sure`: it may take a moment longer, and the answer is no guess of a browser.
    fn lies_at(&self, app: &App, point: Point, is_sure: bool) -> Result<Option<Element>> {
        let Some(root) = Ax::app(app.pid) else { return Ok(None) };
        let ask = || root.hit(point.x, point.y);
        let (mut status, mut found) = ask();
        // A browser of the Chromium kind answers the first question about a place with a guess, often the whole page or something that lies behind,
        // and looks it up meanwhile. The next answer is right, if nothing else was asked in between.
        if is_sure && ax(&found).is_some_and(|node| !context(&node).page.is_empty()) {
            // `context` has asked for other things, so the question is put once more before the one that counts.
            let _ = ask();
            std::thread::sleep(LOOKED_UP);
            (status, found) = ask();
        }
        if !matches!(status, kAXErrorSuccess | kAXErrorNoValue) {
            return Err(problem(status, &app.name));
        }
        // Only what was hit and what is around it, never something else that happens to be in there.
        let alone = Limits { visited: 1, listed: 1, depth: 2, children: 30, total: std::time::Duration::from_millis(300) };
        let look = |node: &Ax| tree::read(&Reading, vec![node.clone()], EVERYWHERE, context(node), alone).0.pop();
        let (mut node, mut words) = (ax(&found), None);
        if node.as_ref().is_some_and(|node| is_in_one_left_alone(app.pid, node)) {
            return Err(left_alone());
        }
        // From what was hit outwards to the window. If a single step cannot be read, nobody knows what lies there.
        let gone = || Problem::new(ErrorCode::TargetGone);
        for _ in 0..MOST_PARENTS {
            let Some(here) = node else { return Ok(None) }; // nothing of this app lies there
            let thing = Reading.look(&here).filter(|thing| !thing.is_broken).ok_or_else(gone)?;
            if thing.is_window || thing.is_app {
                // Only words lie there. Nobody knows what a press on them does.
                let is_whole = |words: &Element| words.label.chars().count() < tree::LONGEST_TEXT; // a longer one has been cut
                if words.is_none() {
                    // The search field of AppKit answers for itself only when it has the keyboard.
                    let limits = Limits { visited: 1500, listed: 220, depth: 30, children: 80, total: std::time::Duration::from_millis(600) };
                    let elements = self.read(app, limits)?.elements;
                    return Ok(elements.into_iter().find(|element| element.is_search && element.visible.is_some_and(|visible| visible.contains(point))));
                }
                return Ok(words.map(|words: Element| Element { role: Role::SeenText, is_sure: words.is_sure && is_whole(&words), ..words }));
            }
            let element = look(&here).filter(|element| element.frame.contains(point));
            if element.as_ref().is_some_and(|element| vaults::is_vault(&element.page)) {
                return Err(Problem::new(ErrorCode::VaultInFront));
            }
            match element.as_ref().map(|element| element.role) {
                Some(Role::Text | Role::Image | Role::Heading) => words = words.or(element),
                Some(Role::Group | Role::Area | Role::List | Role::Table) | None => {}
                Some(_) => return Ok(element),
            }
            let [parent] = here.ask(["AXParent"]).map_err(|_| gone())?;
            node = Some(ax(&parent).ok_or_else(gone)?);
        }
        Err(gone())
    }
}

/// Reads again while the window goes away under the reading. Any other fault is told at once, and so is one of an app that has ended.
fn until_it_stands<T>(mut read: impl FnMut() -> Result<T>, runs: impl Fn() -> bool) -> Result<T> {
    const TRIES: u32 = 10;
    for _ in 1..TRIES {
        match read() {
            Err(problem) if problem.code == ErrorCode::TargetGone && runs() => std::thread::sleep(Duration::from_millis(40)),
            told => return told,
        }
    }
    read()
}

impl MacReader {
    fn read_once(&self, app: &App, limits: Limits) -> Result<Tree> {
        let gone = || Problem::about(ErrorCode::TargetGone, &app.name);
        let root = Ax::app(app.pid).ok_or_else(gone)?;
        woken().used(app.pid, Instant::now());
        self.windows().read = None;
        let asked = root.ask(["AXFocusedWindow", "AXMainWindow", "AXMenuBar", "AXFocusedUIElement"]);
        let [focused, main, bar, keyboard] = asked.map_err(|status| problem(status, &app.name))?;
        let mut tree = Tree {
            app: app.clone(),
            window: None,
            menu: vec![],
            elements: vec![],
            default_button: None,
            menu_is_open: false,
            truncated: false,
            skipped: false,
            has_vault: false,
            beside: vec![],
            is_unsure: is_broken(&bar) || is_broken(&focused),
        };
        // A menu that is open lies above everything else and takes every key.
        let mut roots = vec![];
        for menu in ax(&bar).map(|bar| bar.all("AXChildren", 30)).unwrap_or_default() {
            let Ok([title, selected]) = menu.ask(["AXTitle", "AXSelected"]) else {
                tree.is_unsure = true;
                continue;
            };
            tree.is_unsure |= is_broken(&selected);
            tree.menu.extend(text(&title).filter(|title| title != "Apple" && !title.is_empty()));
            if flag(&selected) == Some(true) {
                roots.extend(menu.all("AXChildren", 1));
            }
        }
        // It may belong to a web page, and then everything in it was written there.
        let own = self.open_menu();
        tree.menu_is_open = !roots.is_empty() || own.is_some();
        let above = own.map(|menu| tree::read(&Reading, vec![menu.clone()], EVERYWHERE, context(&menu), limits)).unwrap_or_default();
        let listed = root.list_of("AXWindows", 1);
        // Without a window in front, whoever looks takes the whole display. So it has to be known that there is none.
        let is_unknown = listed.is_err() || is_broken(&focused) || is_broken(&main);
        let Some(window) = ax(&focused).or(ax(&main)).or_else(|| listed.ok().and_then(|mut all| all.pop())) else {
            tree.beside.extend(is_unknown.then(nobody_knows));
            let (below, is_cut) = tree::read(&Reading, roots, EVERYWHERE, Context::window(), limits);
            (tree.elements, tree.truncated) = ([above.0, below].concat(), above.1 || is_cut);
            return Ok(tree);
        };
        // While a sheet is open, macOS calls the sheet the window.
        let (window, called) = match kind(&window).ok_or_else(gone)?.as_str() {
            "AXSheet" => (window.ask(["AXParent"]).ok().and_then(|[parent]| ax(&parent)).unwrap_or_else(|| window.clone()), Some(window)),
            _ => (window, None),
        };
        // Before anything in the window is read.
        if vaults::shows_pages(&app.id.0) {
            // What the pages are now, so what was found in them before is old.
            self.known().framed = None;
            // Only what is around the pages counts here, so nobody searches in them.
            let holds = || around_pages(window.clone(), |node| part(node, false)).0;
            // A page that is being built changes under the questions, so it is asked once more.
            match Some(holds()).filter(|holds| *holds != Holds::Unknown).unwrap_or_else(holds) {
                Holds::Yes => return Err(Problem::new(ErrorCode::VaultInFront)),
                Holds::Unknown | Holds::TooLong => {
                    return Err(Problem::about(ErrorCode::BlockedByRule, "it cannot tell whether a password vault is open in this window"));
                }
                Holds::No => {}
            }
        }
        if asks_to_be_left_alone(app.pid, frame(&window)) || called.as_ref().is_some_and(|sheet| asks_to_be_left_alone(app.pid, frame(sheet))) {
            return Err(left_alone());
        }
        let thing = Reading.look(&window).ok_or_else(gone)?;
        let Opened { sheet, is_dialog, is_unsure } = opened(&window, limits.children).map_err(|status| problem(status, &app.name))?;
        // What macOS calls the window is the sheet, whatever else hangs on it.
        let (sheet, is_dialog) = (called.clone().or(sheet), is_dialog || called.is_some());
        tree.is_unsure |= is_unsure;
        let [default] = window.ask(["AXDefaultButton"]).map_err(|status| problem(status, &app.name))?;
        let default = match &sheet {
            Some(sheet) => sheet.ask(["AXDefaultButton"]).map_or((None, true), |[button]| (ax(&button), is_broken(&button))),
            None => (ax(&default), is_broken(&default)),
        };
        tree.default_button = match default {
            (None, false) => None,
            (button, _) => Some(button.and_then(|button| tree::again(&Reading, &button)).map(|(_, label)| label).unwrap_or_default()),
        };
        let (title, frame) = (thing.names.first().cloned().unwrap_or_default(), thing.frame.unwrap_or_default());
        tree.window = Some(WindowRef { number: 0, title, frame, is_dialog });
        let mut windows = self.windows();
        let mark = windows.mark(&window.0);
        windows.read = Some((app.pid, mark));
        drop(windows);
        // Behind a sheet nothing can be pressed.
        let (front, is_in_place) = read_instead(sheet, window.clone());
        roots.push(front);
        let (below, is_cut, has_vault, skipped) = tree::read_noting_vaults(&Reading, roots, frame, Context::window(), limits);
        // Whoever reads a sheet has not seen the window behind it.
        tree.skipped = skipped || is_in_place;
        {
            let mut known = self.known();
            known.skipped.retain(|pid| *pid != app.pid);
            if has_vault {
                known.skipped.push(app.pid);
                known.whole = None;
                tree.has_vault = true;
            }
        }
        (tree.elements, tree.truncated) = ([above.0, below].concat(), above.1 || is_cut);
        // A question over it, a sheet, takes everything there, and then nothing of the page can be pressed.
        if tree.truncated && !is_dialog && vaults::shows_pages(&app.id.0) {
            let (found, has_vault) = on_top(app.pid, &window, frame, &tree.elements);
            tree.elements.extend(found);
            if has_vault {
                let mut known = self.known();
                known.skipped.push(app.pid);
                known.whole = None;
                tree.has_vault = true;
            }
        }
        // What has the keyboard is needed for the rules, even if there was no room for it.
        if !tree.elements.iter().any(|element| element.states.contains(&State::Focused))
            && let Some(keyboard) = ax(&keyboard).filter(|keyboard| lies_in(keyboard, &window))
        {
            // The walk has left out a vault that lies in a page. This way leads into its middle, so whoever is in one is not read either.
            if vaults::shows_pages(&app.id.0) && is_in_vault(&keyboard) != Some(false) {
                let mut known = self.known();
                known.skipped.push(app.pid);
                known.whole = None;
                drop(known);
                tree.has_vault = true;
                tree.beside = self.beside(app, &root, &window, limits, tree.elements.len());
                return Ok(tree);
            }
            // A menu or a question that a long page has just opened often stands at its very end, where nobody has got to. Whoever opens it
            // mostly puts the keyboard into it.
            if tree.truncated
                && let Some(opened) = box_around(&keyboard, frame)
            {
                let within = context(&opened);
                let room = Limits { listed: 100, visited: 800, total: limits.total / 2, ..limits };
                let (found, is_cut, has_vault, skipped) = tree::read_noting_vaults(&Reading, vec![opened], frame, within, room);
                tree.skipped |= skipped;
                tree.truncated |= is_cut;
                if has_vault {
                    let mut known = self.known();
                    known.skipped.push(app.pid);
                    known.whole = None;
                    tree.has_vault = true;
                }
                let is_new =
                    |element: &Element| native(element).is_ok_and(|one| !tree.elements.iter().any(|other| native(other).is_ok_and(|two| one.0 == two.0)));
                let found: Vec<_> = found.into_iter().filter(is_new).collect();
                tree.elements.extend(found);
            }
            if !tree.elements.iter().any(|element| element.states.contains(&State::Focused)) {
                let within = context(&keyboard);
                let (mut found, _) = tree::read(&Reading, vec![keyboard], EVERYWHERE, within, Limits { listed: 1, visited: 1, ..limits });
                found.retain(|element| !matches!(element.role, Role::Group | Role::Area));
                tree.elements.extend(found);
            }
        }
        tree.beside = self.beside(app, &root, &window, limits, tree.elements.len());
        Ok(tree)
    }

    /// The other windows of the app, within a short time for all of them together. The active one has been read first and in full, and these share the
    /// room that is left. Each is asked by itself whether it may be looked at, before even its title is read.
    fn beside(&self, app: &App, root: &Ax, front: &Ax, limits: Limits, listed: usize) -> Vec<Beside> {
        let end = Instant::now() + BESIDE_TIME;
        let mut room = limits.listed.saturating_sub(u32::try_from(listed).unwrap_or(u32::MAX));
        let mut all: Vec<Beside> = vec![];
        let (windows, is_all) = all_of(root.list_of("AXWindows", MOST_WINDOWS_ASKED), Some(front), MOST_WINDOWS_ASKED);
        for window in windows.into_iter().filter(|window| window != front) {
            // One that does not say where it is may be anywhere, and is told as one that was not read.
            let frame = frame(&window);
            // Helpers that no one can see.
            if frame.is_some_and(|frame| frame.width < 2.0 || frame.height < 2.0) || kind(&window).is_some_and(|kind| kind != "AXWindow") {
                continue;
            }
            let (frame, is_placed) = (frame.unwrap_or_default(), frame.is_some());
            let mut one = Beside { mark: self.windows().mark(&window.0), ..nobody_knows() };
            one.window.frame = frame;
            if Instant::now() < end && is_placed && all.len() < WINDOWS_TOLD {
                let left = end.saturating_duration_since(Instant::now());
                // A window that hangs does not hold up the read for longer than the others.
                window.wait_at_most(left.max(Duration::from_millis(1)));
                let read = self.read_beside(app, &window, &mut one, Limits { listed: room, total: left, ..limits });
                window.wait_at_most(Duration::ZERO);
                match read {
                    Some(()) => room = room.saturating_sub(u32::try_from(one.elements.len()).unwrap_or(u32::MAX)),
                    // It gave no answer. One that has closed meanwhile is no fault of the app, and one that is still there has not been read.
                    None if is_gone(root.list_of("AXWindows", MOST_WINDOWS_ASKED), &window, Some(front), MOST_WINDOWS_ASKED) => continue,
                    None => (one.shown, one.window.title, one.default_button) = (Shown::Unread, String::new(), None),
                }
            }
            all.push(one);
        }
        if !is_all {
            all.push(nobody_knows());
        }
        all
    }

    /// None if it gave no answer.
    fn read_beside(&self, app: &App, window: &Ax, one: &mut Beside, limits: Limits) -> Option<()> {
        let end = Instant::now() + limits.total;
        let holds = if vaults::shows_pages(&app.id.0) {
            around_pages(window.clone(), |node| (Instant::now() < end).then(|| part(node, false)).flatten()).0
        } else {
            Holds::No
        };
        let is_left_alone = asks_to_be_left_alone(app.pid, Some(one.window.frame));
        let is_put_away = window.ask(["AXMinimized"]).ok().and_then(|[minimised]| flag(&minimised));
        one.shown = shown_as(is_left_alone, holds, is_put_away);
        if one.shown == Shown::Closed {
            return Some(());
        }
        let thing = Reading.look(window)?;
        one.window.title = thing.names.first().cloned().unwrap_or_default();
        if one.shown != Shown::Read || limits.listed == 0 || Instant::now() >= end {
            one.shown = if one.shown == Shown::Read { Shown::Unread } else { one.shown };
            return Some(());
        }
        let Opened { sheet, is_dialog, is_unsure } = opened(window, limits.children).ok()?;
        if sheet.as_ref().is_some_and(|sheet| asks_to_be_left_alone(app.pid, frame(sheet))) {
            (one.shown, one.window.title) = (Shown::Closed, String::new());
            return Some(());
        }
        (one.window.is_dialog, one.is_unsure) = (is_dialog, is_unsure);
        let [default] = sheet.as_ref().unwrap_or(window).ask(["AXDefaultButton"]).ok()?;
        one.default_button = match (ax(&default), is_broken(&default)) {
            (None, false) => None,
            (button, _) => Some(button.and_then(|button| tree::again(&Reading, &button)).map(|(_, label)| label).unwrap_or_default()),
        };
        // Behind a sheet nothing can be pressed.
        let (root, is_in_place) = read_instead(sheet, window.clone());
        let limits = Limits { visited: limits.visited / 2, total: end.saturating_duration_since(Instant::now()), ..limits };
        let (elements, truncated, has_vault, skipped) = tree::read_noting_vaults(&Reading, vec![root], one.window.frame, Context::window(), limits);
        (one.elements, one.truncated, one.skipped, one.has_vault) = (elements, truncated, skipped || is_in_place, has_vault);
        if has_vault {
            let mut known = self.known();
            known.skipped.push(app.pid);
            known.whole = None;
        }
        Some(())
    }
}

impl ScreenReader for MacReader {
    fn read(&self, app: &App, limits: Limits) -> Result<Tree> {
        until_it_stands(|| self.read_once(app, limits), || crate::apps::runs(app))
    }

    fn windows(&self, app: &App) -> Option<usize> {
        Ax::app(app.pid)?.count("AXWindows").and_then(|count| usize::try_from(count).ok())
    }

    fn document(&self, app: &App) -> Option<std::path::PathBuf> {
        let [window] = Ax::app(app.pid)?.ask(["AXFocusedWindow"]).ok()?;
        let [document] = ax(&window)?.ask(["AXDocument"]).ok()?;
        let address = text(&document).filter(|address| address.starts_with("file://"))?;
        CFURL::from_string(None, &CFString::from_str(&address), None)?.to_file_path()
    }
    fn answers(&self, app: &App) -> bool {
        // Any answer will do, also "no".
        Ax::app(app.pid).is_some_and(|root| !matches!(root.ask(["AXRole"]), Err(kAXErrorCannotComplete)))
    }
    fn page_text(&self, app: &App) -> Result<Option<String>> {
        let Some(page) = page_shown(app.pid) else { return Err(Problem::new(ErrorCode::TargetGone).because("no page found in the window")) };
        let known = Reading.look(&page).filter(|thing| !thing.is_broken && !thing.leads_to.is_empty() && !vaults::is_vault(&thing.leads_to));
        if known.is_none() || is_in_vault(&page) != Some(false) {
            return Err(Problem::new(ErrorCode::VaultInFront));
        }
        let mut lines = Lines { all: String::new(), line: String::new(), left: PAGE_PARTS, end: std::time::Instant::now() + PAGE_TIME };
        lines.read(&page, false, 0);
        lines.break_line();
        Ok(Some(lines.all))
    }
    fn recheck(&self, element: &Element) -> Recheck {
        let Some((thing, label)) = native(element).ok().and_then(|node| tree::again(&Reading, node)) else { return Recheck::Gone };
        let frame = thing.frame.unwrap_or_default();
        if thing.role != element.role
            || label != element.label
            || thing.identifier != element.identifier.clone().unwrap_or_default()
            || thing.file != element.file
            || thing.is_broken
            || is_switched(&thing.states, &element.states)
            || element.is_sure && !self.agrees(element)
            || !is_called_the_same(element)
        {
            Recheck::Changed
        } else if is_same(frame, element.frame) {
            Recheck::Same
        } else {
            Recheck::Moved(frame)
        }
    }

    fn look_again(&self, element: &Element) -> Option<Element> {
        let node = native(element).ok()?;
        let alone = Limits { visited: 1, listed: 1, depth: 2, children: 80, total: std::time::Duration::from_millis(300) };
        tree::alone(&Reading, node, EVERYWHERE, context(node), alone).filter(|now| !vaults::is_vault(&now.page))
    }

    fn whole_text(&self, element: &Element) -> Option<String> {
        // Also not of a page that has become a vault since.
        self.look_again(element)?;
        let [role, subrole, value] = native(element).ok()?.ask(["AXRole", "AXSubrole", "AXValue"]).ok()?;
        let is_field = matches!(text(&role)?.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox");
        // The value of what may be a password field is not looked at.
        if !is_field || is_broken(&subrole) || text(&subrole).as_deref() == Some("AXSecureTextField") || is_broken(&value) {
            return None;
        }
        // Without a value it is empty. One that is no text is not known.
        if value.is_some() && status(&value).is_none() { text(&value) } else { Some(String::new()) }
    }

    fn vault(&self, app: &App) -> Vault {
        self.ask_for_vault(app, false)
    }

    fn vault_now(&self, app: &App) -> Vault {
        self.ask_for_vault(app, true)
    }

    fn shown_on(&self, display: Rect) -> Option<Vec<u32>> {
        crate::capture::pids_on(display)
    }

    /// `Ok` also if the app did not answer in time: it may have done it, so the screen has to say.
    fn perform(&self, element: &Element, action: Action) -> Result<()> {
        let node = native(element)?;
        let wanted = ACTIONS.iter().find(|(known, _)| *known == action).map(|(_, name)| *name).unwrap_or_default();
        let status = node.act(wanted);
        if matches!(status, kAXErrorSuccess | kAXErrorCannotComplete) { Ok(()) } else { Err(problem(status, "")) }
    }

    /// A text or a number is its value. Yes or no selects a row and gives the keyboard to everything else.
    fn set(&self, element: &Element, value: Value) -> Result<()> {
        let node = native(element)?;
        let done = match value {
            Value::Text(text) => node.set("AXValue", &CFString::from_str(&text)),
            Value::Number(number) => node.set("AXValue", &CFNumber::new_f64(number)),
            Value::Flag(on) => node.set(if element.role == Role::Row { "AXSelected" } else { "AXFocused" }, CFBoolean::new(on)),
        };
        done.or_else(|status| if status == kAXErrorCannotComplete { Ok(()) } else { Err(problem(status, "")) })
    }

    fn at(&self, app: &App, point: Point) -> Result<Option<Element>> {
        self.lies_at(app, point, false)
    }

    fn at_surely(&self, app: &App, point: Point) -> Result<Option<Element>> {
        self.lies_at(app, point, true)
    }

    fn window_read(&self, app: &App) -> Option<WindowMark> {
        self.windows().read.filter(|(pid, _)| *pid == app.pid).map(|(_, mark)| mark)
    }

    fn window_at(&self, app: &App, point: Point) -> Option<WindowThere> {
        let root = Ax::app(app.pid)?;
        let (status, found) = root.hit(point.x, point.y);
        let found = found.filter(|_| status == kAXErrorSuccess);
        let mut node = ax(&found)?;
        for _ in 0..MOST_PARENTS {
            let [role, parent] = node.ask(["AXRole", "AXParent"]).ok()?;
            if text(&role)? == "AXWindow" {
                // Which one it is, is known from here on, whatever else cannot be read. In the same words as `read`, and as many children.
                let (mark, thing, opened) = (self.windows().mark(&node.0), Reading.look(&node), opened(&node, 80).ok());
                let frame = thing.as_ref().and_then(|thing| thing.frame);
                let is_left_alone = asks_to_be_left_alone(app.pid, frame);
                let title = thing.and_then(|thing| thing.names.into_iter().next()).filter(|_| !is_left_alone).unwrap_or_default();
                let is_unsure = is_left_alone || frame.is_none() || opened.as_ref().is_none_or(|opened| opened.is_unsure);
                let is_dialog = opened.is_some_and(|opened| opened.is_dialog);
                return Some(WindowThere { mark, window: WindowRef { number: 0, title, frame: frame.unwrap_or_default(), is_dialog }, is_unsure });
            }
            node = ax(&parent)?;
        }
        None
    }

    fn menu_list(&self, app: &App) -> Result<Vec<MenuCommand>> {
        const MOST: usize = 600;
        const DEEP: usize = 4;
        fn below(item: &Ax) -> Vec<Ax> {
            item.all("AXChildren", 1).first().map(|menu| menu.all("AXChildren", 200)).unwrap_or_default()
        }
        fn walk(item: &Ax, before: &[String], windows: &[String], end: Instant, all: &mut Vec<MenuCommand>) {
            if all.len() >= MOST || before.len() >= DEEP || Instant::now() > end {
                return;
            }
            let names =
                ["AXTitle", "AXEnabled", "AXMenuItemMarkChar", "AXMenuItemCmdChar", "AXMenuItemCmdModifiers", "AXMenuItemCmdVirtualKey", "AXIdentifier"];
            let Ok([title, enabled, mark, letter, held, key, does]) = item.ask(names) else { return };
            let Some(title) = text(&title).map(|title| title.trim().to_string()).filter(|title| !title.is_empty()) else { return };
            let inside = below(item);
            // A menu that can be emptied holds what was open before, in every language.
            let holds_recent =
                || inside.iter().rev().take(2).any(|one| one.ask(["AXIdentifier"]).is_ok_and(|[does]| text(&does).as_deref() == Some("clearRecentDocuments:")));
            if leads_back(&title, text(&does).as_deref().unwrap_or_default(), windows) || holds_recent() {
                return;
            }
            let path: Vec<String> = before.iter().cloned().chain([title]).collect();
            if inside.is_empty() {
                let keys = shortcut(text(&letter).as_deref(), number(&held), number(&key));
                all.push(MenuCommand { path, keys, is_enabled: flag(&enabled) != Some(false), is_on: text(&mark).is_some_and(|mark| !mark.is_empty()) });
            } else {
                inside.iter().for_each(|one| walk(one, &path, windows, end, all));
            }
        }
        let Some(root) = Ax::app(app.pid) else { return Ok(vec![]) };
        // The menus name the windows, and one of them does not want to be seen.
        if asks_to_be_left_alone(app.pid, None) {
            return Ok(vec![]);
        }
        let windows: Vec<String> = root.all("AXWindows", 60).iter().filter_map(|window| text(&window.ask(["AXTitle"]).ok()?[0])).collect();
        let [bar] = root.ask(["AXMenuBar"]).map_err(|status| problem(status, &app.name))?;
        let Some(titles) = ax(&bar).map(|bar| bar.all("AXChildren", 40)) else { return Ok(vec![]) };
        let (mut all, end) = (vec![], Instant::now() + std::time::Duration::from_secs(3));
        // The first one is that of the system.
        titles.iter().skip(1).for_each(|title| walk(title, &[], &windows, end, &mut all));
        Ok(all)
    }

    fn window_named(&self, app: &App, title: &str) -> Option<Vec<Element>> {
        // "Musical Typing - Classic Electric Piano": after the name comes what it is for.
        let fits = |name: &str| name.strip_prefix(title).is_some_and(|rest| rest.is_empty() || rest.starts_with(" - "));
        let is_it = |window: &Ax| window.ask(["AXTitle"]).is_ok_and(|[name]| text(&name).as_deref().is_some_and(fits));
        let window = Ax::app(app.pid)?.all("AXWindows", 60).into_iter().find(is_it)?;
        if asks_to_be_left_alone(app.pid, frame(&window)) {
            return None;
        }
        let limits = Limits { visited: 400, listed: 120, depth: 12, children: 80, total: std::time::Duration::from_millis(400) };
        Some(tree::read(&Reading, vec![window], EVERYWHERE, Context::window(), limits).0)
    }

    fn menu_item(&self, app: &App, path: &[String]) -> Result<Option<Element>> {
        let Some(root) = Ax::app(app.pid) else { return Ok(None) };
        let [bar] = root.ask(["AXMenuBar"]).map_err(|status| problem(status, &app.name))?;
        let Some(mut inside) = ax(&bar).map(|bar| bar.all("AXChildren", 40)) else { return Ok(None) };
        // "Save As…" and "Save As..." are the same to whoever writes them.
        let plain = |name: &str| name.replace('…', "...").trim().trim_end_matches("...").to_lowercase();
        let mut found = None;
        for part in path {
            let is_it = |item: &Ax| item.ask(["AXTitle"]).is_ok_and(|[title]| text(&title).is_some_and(|title| plain(&title) == plain(part)));
            let Some(item) = inside.into_iter().find(is_it) else { return Ok(None) };
            // Below an item is one menu, and in it the next items.
            inside = item.all("AXChildren", 1).first().map(|menu| menu.all("AXChildren", 200)).unwrap_or_default();
            found = Some(item);
        }
        let alone = Limits { visited: 1, listed: 1, depth: 2, children: 30, total: std::time::Duration::from_millis(300) };
        // A closed menu has no place on the screen, and what has no place is not listed.
        Ok(found.and_then(|item| {
            let (thing, label) = tree::again(&Reading, &item)?;
            tree::read(&Reading, vec![item.clone()], EVERYWHERE, Context::window(), alone).0.pop().or_else(|| Some(tree::unseen(thing, label)))
        }))
    }

    fn notice_menu(&self, app: &App, near: Point) -> bool {
        // The menu begins right beside the place that was clicked, on one side or the other.
        let hit = |x: f64, y: f64| {
            let (status, found) = Ax::app(app.pid)?.hit(near.x + x, near.y + y);
            let mut node = ax(&found.filter(|_| status == kAXErrorSuccess))?;
            for _ in 0..4 {
                let [role, parent] = node.ask(["AXRole", "AXParent"]).ok()?;
                if text(&role).as_deref() == Some("AXMenu") {
                    return Some(node);
                }
                node = ax(&parent)?;
            }
            None
        };
        let menu = [(12.0, 12.0), (-12.0, 12.0), (12.0, -12.0), (-12.0, -12.0)].into_iter().find_map(|(x, y)| hit(x, y));
        let is_there = menu.is_some();
        *self.0.lock().unwrap_or_else(|broken| broken.into_inner()) = menu;
        is_there
    }

    fn knows_window(&self, mark: WindowMark) -> bool {
        self.windows().met.iter().any(|(_, met)| *met == mark)
    }

    fn raise_window(&self, app: &App, mark: WindowMark) -> bool {
        let window = self.windows().met.iter().find(|(_, met)| *met == mark).map(|(window, _)| Ax(window.clone()));
        let mut pid = 0;
        // SAFETY: a valid element, and `pid` receives one number.
        let Some(window) = window.filter(|window| unsafe { AXUIElementGetPid(raw(&window.0), &raw mut pid) } == kAXErrorSuccess) else { return false };
        if u32::try_from(pid) != Ok(app.pid) {
            return false;
        }
        let is_raised = window.act("AXRaise") == kAXErrorSuccess;
        // With this it becomes the window that the app calls its own. A panel takes no such thing, and whoever asks looks for that.
        let _ = window.set("AXMain", CFBoolean::new(true));
        is_raised
    }

    fn raise(&self, app: &App, point: Point) -> bool {
        let Some(root) = Ax::app(app.pid) else { return false };
        let (status, found) = root.hit(point.x, point.y);
        let found = found.filter(|_| status == kAXErrorSuccess);
        let mut node = ax(&found);
        for _ in 0..MOST_PARENTS {
            let Some(here) = node else { break };
            let Ok([role, parent]) = here.ask(["AXRole", "AXParent"]) else { break };
            if text(&role).as_deref() == Some("AXWindow") {
                return here.act("AXRaise") == kAXErrorSuccess;
            }
            node = ax(&parent);
        }
        false
    }

    fn bars(&self, pids: &[u32]) -> Vec<(u32, Element)> {
        let mut found = vec![];
        for &pid in pids {
            // Each has time of its own, so that a full Dock does not leave the menu bar out.
            let end = std::time::Instant::now() + std::time::Duration::from_millis(400);
            let left = || end.saturating_duration_since(std::time::Instant::now());
            let Some(root) = Ax::app(pid) else { continue };
            // The icons of the Dock stand in a list, the symbols of the menu bar in a bar of their own.
            let lists = root.all("AXChildren", 4).into_iter().filter(|part| kind(part).as_deref() == Some("AXList"));
            let extras = root.ask(["AXExtrasMenuBar"]).ok().and_then(|[extras]| ax(&extras));
            for holder in lists.chain(extras) {
                // Since macOS 27 each symbol lies in a wrapping of its own.
                let is_wrapping = |node: &Ax| kind(node).as_deref() == Some("AXGroup");
                let inside = |node: Ax| if is_wrapping(&node) { node.all("AXChildren", 4) } else { vec![node] };
                let nodes: Vec<_> = holder.all("AXChildren", 60).into_iter().flat_map(inside).collect();
                // All of one holder have the same around them.
                let Some(within) = nodes.first().map(context) else { continue };
                for node in nodes {
                    if left().is_zero() {
                        break;
                    }
                    let alone = Limits { visited: 1, listed: 1, depth: 2, children: 30, total: std::time::Duration::from_millis(100) };
                    let element = tree::read(&Reading, vec![node], EVERYWHERE, within.clone(), alone).0.pop();
                    found.extend(element.map(|element| (pid, element)));
                }
            }
            // A panel that is open, such as the one of Control Center.
            for window in root.all("AXWindows", 4).into_iter().filter(|window| !asks_to_be_left_alone(pid, frame(window))) {
                let limits = Limits { visited: 300, listed: 40, depth: 12, children: 40, total: left() };
                let elements = tree::read(&Reading, vec![window.clone()], EVERYWHERE, context(&window), limits).0;
                let is_control = |element: &Element| !element.role.is_content() && !matches!(element.role, Role::Group | Role::Image | Role::Other);
                found.extend(elements.into_iter().filter(is_control).map(|element| (pid, element)));
            }
        }
        // The program that draws the menu bar shows its symbols a second time, as a window of its own.
        let mut once: Vec<(u32, Element)> = vec![];
        for (pid, element) in found {
            let is_there =
                |(other, one): &(u32, Element)| *other == pid && one.role == element.role && one.label == element.label && one.frame == element.frame;
            if !once.iter().any(is_there) {
                once.push((pid, element));
            }
        }
        once
    }

    fn symbols(&self, pids: &[u32], budget: Duration, most: usize) -> Vec<(u32, Element)> {
        within(&may_have_symbols(pids), budget, most, |pid, left, room| symbols_of(pid, left, room))
    }

    fn wake(&self, app: &App) -> bool {
        let Some(root) = Ax::app(app.pid).filter(|_| crate::apps::shows_pages_only_when_asked(app)) else { return false };
        // The first is for apps made with Electron, the second for browsers. Neither knows the name of the other.
        let by = ["AXManualAccessibility", "AXEnhancedUserInterface"].into_iter().find(|name| {
            let is_awake = || root.ask([name]).is_ok_and(|[on]| flag(&on) == Some(true));
            // Browsers answer that they cannot do it, and do it.
            !is_awake() && (root.set(name, CFBoolean::new(true)).is_ok() || is_awake())
        });
        match by {
            Some(by) => woken().woke(app.pid, by, Instant::now()),
            None => woken().used(app.pid, Instant::now()),
        }
        by.is_some()
    }

    fn rest(&self, unused_for: Duration) {
        // VoiceOver reads the same pages.
        if NSWorkspace::sharedWorkspace().isVoiceOverEnabled() {
            return;
        }
        let old = woken().unused(unused_for, Instant::now());
        for (pid, by) in old {
            if let Some(root) = Ax::app(pid) {
                // As with waking, a browser may answer that it cannot.
                let _ = root.set(by, CFBoolean::new(false));
            }
        }
    }
}

/// What is read of a window: the sheet over it, if there is one. The second value is true if it is read instead of the window.
fn read_instead<T>(sheet: Option<T>, window: T) -> (T, bool) {
    let is_in_place = sheet.is_some();
    (sheet.unwrap_or(window), is_in_place)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// macOS still names a window for a moment after it has closed, and nothing in it answers any more.
    #[test]
    fn a_window_that_closes_while_it_is_read_is_not_an_app_that_is_missing() {
        let gone = || Problem::about(ErrorCode::TargetGone, "Notes");
        let (mut left, mut tries) = (2, 0);
        let mut closes = || {
            tries += 1;
            left -= 1;
            if left >= 0 { Err(gone()) } else { Ok("the window behind it") }
        };
        assert_eq!(until_it_stands(&mut closes, || true).unwrap(), "the window behind it");
        assert_eq!(tries, 3);

        let mut tries = 0;
        let never = until_it_stands(
            || {
                tries += 1;
                Err::<(), _>(gone())
            },
            || true,
        );
        assert_eq!(never.unwrap_err().code, ErrorCode::TargetGone, "the app is there, so nobody may say that it is not");
        assert!((2..=20).contains(&tries), "it ends: {tries}");
    }

    #[test]
    fn only_a_window_that_has_gone_from_an_app_that_runs_is_read_again() {
        for (code, runs) in [(ErrorCode::TargetGone, false), (ErrorCode::ControlNotAllowed, true), (ErrorCode::VaultInFront, true)] {
            let mut tries = 0;
            let told = until_it_stands(
                || {
                    tries += 1;
                    Err::<(), _>(Problem::new(code))
                },
                || runs,
            );
            assert_eq!((told.unwrap_err().code, tries), (code, 1));
        }
    }

    /// A sheet is a window of its own for some questions, and belongs to the window it hangs on.
    #[test]
    fn what_has_the_keyboard_in_a_sheet_of_the_window_belongs_to_it() {
        // 1 is a sheet of 2, and 3 is another window. 0 is the app.
        let parent = |node: &u8| match node {
            1 => Some(2),
            2 | 3 => Some(0),
            _ => None,
        };
        assert!(is_within(Some(2), &2, parent));
        assert!(is_within(Some(1), &2, parent));
        assert!(is_within(None, &2, parent), "what names no window is drawn over one");
        assert!(!is_within(Some(3), &2, parent));
        assert!(!is_within(Some(2), &1, parent), "behind the sheet is not in it");
    }

    /// A list that was not read, that may go on, or that lacks the window that was just read says nothing about what else there is.
    #[test]
    fn a_list_of_windows_that_is_not_sure_to_be_all_of_them_is_told() {
        let front = Some(&1);
        assert_eq!(all_of(Ok(vec![1, 2]), front, 3), (vec![1, 2], true));
        assert_eq!(all_of(Ok(vec![1, 2, 3]), front, 3), (vec![1, 2, 3], false));
        assert_eq!(all_of(Ok(vec![2]), front, 3), (vec![2], false));
        assert_eq!(all_of(Ok(vec![]), None::<&u8>, 3), (vec![], true), "an app without a window");
        for status in [kAXErrorNoValue, kAXErrorAttributeUnsupported, kAXErrorIllegalArgument, kAXErrorCannotComplete] {
            assert_eq!(all_of(Err(status), None::<&u8>, 3), (vec![], false), "{status}");
        }
        assert!(is_gone(Ok(vec![1]), &2, front, 3));
        for list in [Err(kAXErrorCannotComplete), Ok(vec![1, 2]), Ok(vec![1, 3, 4]), Ok(vec![3])] {
            assert!(!is_gone(list.clone(), &2, front, 3), "{list:?}");
        }
        let one = nobody_knows();
        assert_eq!((one.mark, one.shown, one.window.frame), (WindowMark::UNLISTED, Shown::Unread, Rect::default()));
    }

    /// Whoever cannot tell keeps it closed, and closed counts before everything else: not even the title of such a window is told.
    #[test]
    fn a_window_beside_is_closed_unless_it_is_surely_open() {
        for holds in [Holds::Yes, Holds::Unknown, Holds::TooLong] {
            for is_put_away in [false, true] {
                assert_eq!(shown_as(false, holds, Some(is_put_away)), Shown::Closed, "{holds:?}");
            }
        }
        assert_eq!(shown_as(true, Holds::No, Some(false)), Shown::Closed, "it asks to be left alone");
        assert_eq!(shown_as(false, Holds::No, Some(true)), Shown::PutAway);
        assert_eq!(shown_as(false, Holds::No, None), Shown::Unread, "nobody knows whether it can be seen");
        assert_eq!(shown_as(false, Holds::No, Some(false)), Shown::Read);
    }

    #[test]
    fn a_sheet_is_read_in_place_of_its_window_and_that_is_told() {
        assert_eq!(read_instead(Some("sheet"), "window"), ("sheet", true));
        assert_eq!(read_instead(None, "window"), ("window", false));
    }

    #[test]
    fn a_window_or_an_old_file_is_no_command() {
        let windows = ["Letter to Anna".to_string()];
        for (title, does, is) in [
            ("Letter to Anna", "", true),
            ("Another letter", "makeKeyAndOrderFront:", true),
            ("diary.rtf", "_openRecentDocument:", true),
            ("~/notes/diary.txt", "", true),
            ("Zoom", "performZoom:", false),
            ("New", "", false),
        ] {
            assert_eq!(leads_back(title, does, &windows), is, "{title}");
        }
    }

    /// The system leaves out the command key with a bit of its own, and tells arrows by the number of their key.
    #[test]
    fn a_shortcut_is_told_as_it_is_pressed() {
        for (letter, held, key, is) in [
            (Some("N"), 0.0, None, "cmd+n"),
            (Some("N"), 3.0, None, "cmd+shift+opt+n"),
            (Some("E"), 8.0, None, "e"),
            (Some("F"), 12.0, None, "ctrl+f"),
            (Some("F"), 28.0, None, ""),
            (None, 0.0, Some(126.0), "cmd+up"),
            (Some(" "), 8.0, None, "space"),
            (Some("🎤"), 8.0, None, ""),
            (None, 0.0, None, ""),
        ] {
            assert_eq!(shortcut(letter, Some(held), key), is, "{letter:?} {held} {key:?}");
        }
    }

    /// Seen with TextEdit: a new document was never sure, so Helios asked before it wrote a word into it.
    #[test]
    fn a_text_area_says_no_in_its_own_way_and_nothing_else_does() {
        let is_no = |kind, name, status, is_of_a_page| is_no_by_appkit(kind, name, Some(status), true, || is_of_a_page);
        assert!(is_no("AXTextArea", "AXDescription", kAXErrorFailure, false) && is_no("AXTextArea", "AXIdentifier", kAXErrorFailure, false));
        assert!(!is_no("AXTextArea", "AXDescription", kAXErrorFailure, true), "a field of a page");
        assert!(!is_no("AXButton", "AXDescription", kAXErrorFailure, false), "a button may hide what it does");
        assert!(!is_no("AXTextArea", "AXSubrole", kAXErrorFailure, false), "it may be for a password");
        assert!(!is_no("AXTextArea", "AXDescription", kAXErrorCannotComplete, false), "it has not answered");
    }

    /// Measured in Dictionary, Font Book, Activity Monitor, Console and Calculator. In Dictionary Helios asked before it wrote into the search field.
    #[test]
    fn what_can_be_no_password_says_no_in_its_own_way() {
        let is_no = |kind, name, is_named, is_of_a_page| is_no_by_appkit(kind, name, Some(kAXErrorFailure), is_named, || is_of_a_page);
        assert!(is_no("AXGroup", "AXSubrole", false, false) && is_no("AXButton", "AXSubrole", true, false));
        assert!(is_no("AXButton", "AXTitleUIElement", true, false) && is_no("AXCheckBox", "AXSubrole", true, false));
        assert!(!is_no("AXButton", "AXSubrole", false, false) && !is_no("AXButton", "AXTitleUIElement", false, false), "nobody knows what it does");
        for kind in ["AXTextField", "AXTextArea", "AXComboBox", "AXWindow", "AXSheet", "AXWebArea"] {
            assert!(!is_no(kind, "AXSubrole", true, false) && !is_no(kind, "AXTitleUIElement", true, false), "{kind}");
        }
        for kind in ["AXGroup", "AXButton", "AXCheckBox"] {
            assert!(!is_no(kind, "AXSubrole", true, true), "{kind} of a page");
            assert!(!is_no(kind, "AXTitle", true, false) && !is_no(kind, "AXDescription", true, false), "a name of {kind} that could not be read");
            assert!(!is_no_by_appkit(kind, "AXSubrole", Some(kAXErrorCannotComplete), true, || false), "{kind} has not answered");
        }
    }

    #[test]
    fn all_apps_together_get_one_time_for_their_symbols() {
        let slow = Duration::from_millis(30);
        let mut asked = vec![];
        let found = within(&[1, 2, 3, 4, 5], Duration::from_millis(50), 20, |pid, _, _| {
            asked.push(pid);
            std::thread::sleep(slow);
            vec![pid]
        });
        assert_eq!((asked, found.len()), (vec![1, 2], 2), "after that the time is over");
        let found = within(&[1, 2, 3], Duration::from_secs(5), 3, |pid, _, room| vec![(pid, room); 2]);
        assert_eq!(found.iter().map(|(pid, (_, room))| (*pid, *room)).collect::<Vec<_>>(), [(1, 3), (1, 3), (2, 1)], "no more than wanted");
    }

    #[test]
    fn only_a_symbol_that_surely_just_opens_counts_as_a_list() {
        let apple = Some("com.apple.controlcenter");
        assert_eq!(extra_role(apple, "com.apple.menuextra.wifi", false), Role::Popup);
        assert_eq!(extra_role(Some("com.apple.MenuBarAgent"), "com.apple.menuextra.sound", false), Role::Popup, "since macOS 27");
        assert_eq!(extra_role(Some("com.example.awake"), "", true), Role::Popup, "it has a menu");
        assert_eq!(extra_role(Some("com.example.awake"), "com.apple.menuextra.wifi", false), Role::Symbol, "anybody can call itself so");
        assert_eq!(extra_role(apple, "com.apple.menuextra.airdrop", false), Role::Symbol);
        assert_eq!(extra_role(None, "", false), Role::Symbol);
    }

    /// A window as macOS would tell it, one thing after the other: its role, its address or what stands in it, and what it holds.
    #[derive(Default)]
    struct Pretend {
        things: Vec<(&'static str, &'static str, Vec<usize>)>,
        unreadable: Vec<usize>,
        looks: std::cell::Cell<usize>,
        /// Cannot be asked the first time.
        flaky: std::cell::Cell<Option<usize>>,
        /// A browser that can be asked for its frames.
        has_search: bool,
    }
    impl Pretend {
        fn frames(&self, parts: &[usize]) -> Vec<usize> {
            let below = |part: &usize| {
                let (role, _, parts) = &self.things[*part];
                (*role == "AXWebArea").then_some(*part).into_iter().chain(self.frames(parts)).collect::<Vec<_>>()
            };
            parts.iter().flat_map(below).collect()
        }
        fn add(&mut self, role: &'static str, text: &'static str, parts: Vec<usize>) -> usize {
            self.things.push((role, text, parts));
            self.things.len() - 1
        }
        /// A window with tabs, the line of the browser and a page that holds what is given.
        fn window(&mut self, address: &'static str, line: &'static str, tabs: usize, in_page: Vec<usize>) -> usize {
            let mut bar: Vec<_> = (0..tabs).map(|_| self.add("AXRadioButton", "", vec![])).collect();
            bar.push(self.add("AXTextField", line, vec![]));
            let bar = self.add("AXToolbar", "", bar);
            let page = self.add("AXWebArea", address, in_page);
            let holder = self.add("AXGroup", "", vec![page]);
            self.add("AXWindow", "", vec![bar, holder])
        }
        fn look(&self, node: &usize) -> Option<Part<usize>> {
            self.looks.set(self.looks.get() + 1);
            if self.flaky.get() == Some(*node) {
                self.flaky.set(None);
                return None;
            }
            let (role, text, parts) = &self.things[*node];
            let own = |wanted: &str| if *role == wanted { text.to_string() } else { String::new() };
            (!self.unreadable.contains(node)).then(|| Part {
                role: (*role).into(),
                address: own("AXWebArea"),
                value: own("AXTextField"),
                parts: parts.clone(),
                frames: (self.has_search && *role == "AXWebArea").then(|| self.frames(parts)),
                is_whole: true,
            })
        }
        fn holds(&self, window: usize) -> Holds {
            around_pages(window, |node| self.look(node)).0
        }
        fn vault(&self, front: usize, windows: &[usize]) -> Vault {
            let look = |node: &usize| self.look(node);
            vault_of(
                Some(Some(front)),
                Some(windows.to_vec()),
                |inside, beside| holds_framed_in(inside, beside, MOST_IN_PAGES_ANEW, Duration::from_secs(60), look),
                look,
            )
        }
        /// Rows of a long page, each with a few things in it.
        fn rows(&mut self, count: usize) -> Vec<usize> {
            (0..count)
                .map(|_| {
                    let inside = (0..4).map(|_| self.add("AXStaticText", "", vec![])).collect();
                    self.add("AXGroup", "", inside)
                })
                .collect()
        }
    }

    #[test]
    fn a_vault_is_noticed_without_looking_into_its_page() {
        let has = |address, line| {
            let mut mac = Pretend::default();
            let inside = mac.add("never asked", "", vec![]);
            mac.unreadable.push(inside);
            let window = mac.window(address, line, 3, vec![inside]);
            mac.holds(window)
        };
        assert_eq!(has("https://vault.bitwarden.com/", "vault.bitwarden.com"), Holds::Yes);
        assert_eq!(has("", "lastpass.com/vault"), Holds::Yes, "before the browser tells its pages");
        assert_eq!(has("https://example.com/", "vault.bitwarden.com"), Holds::No, "only written there so far");
        assert_eq!(has("https://example.com/", "example.com"), Holds::No);
    }

    #[test]
    fn a_long_page_stays_readable() {
        let mut mac = Pretend::default();
        let rows = mac.rows(2000);
        assert!(mac.things.len() > 9000);
        let window = mac.window("https://example.com/", "example.com", 100, rows);
        mac.looks.set(0);
        assert_eq!(mac.holds(window), Holds::No);
        assert!(mac.looks.get() < 120, "only what is around the page: {}", mac.looks.get());
        mac.looks.set(0);
        // More than even the longer look gets through: it is read, and no picture shows it.
        assert_eq!(mac.vault(window, &[window]), Vault::Unknown);
        assert!(mac.looks.get() <= MOST_IN_PAGES_ANEW + 120, "{}", mac.looks.get());
        let rows = mac.rows(500);
        let shorter = mac.window("https://example.com/", "example.com", 100, rows);
        assert_eq!(mac.vault(shorter, &[shorter]), Vault::No);
    }

    #[test]
    fn what_could_not_be_asked_is_not_no_vault() {
        let mut mac = Pretend::default();
        let window = mac.window("https://example.com/", "example.com", 2, vec![]);
        let other = mac.window("https://example.org/", "example.org", 2, vec![]);
        assert_eq!(mac.vault(window, &[window, other]), Vault::No);
        let look = |node: &usize| mac.look(node);
        let none = |_: Vec<usize>, _: Vec<usize>| Holds::No;
        assert_eq!(vault_of(None, Some(vec![]), none, look), Vault::Unknown, "which window is in front");
        assert_eq!(vault_of(Some(Some(window)), None, none, look), Vault::Unknown, "which windows there are");
        assert_eq!(vault_of(Some(Some(window)), Some(vec![window; 64]), none, look), Vault::Unknown, "there may be more");
        mac.unreadable.push(0);
        assert_eq!((mac.holds(window), mac.vault(window, &[window])), (Holds::Unknown, Vault::Unknown), "a tab cannot be asked");
        assert_eq!(mac.vault(other, &[window, other]), Vault::Unknown, "one of another window");
        let endless = mac.window("https://example.com/", "", MOST_LOOKED, vec![]);
        assert_eq!(mac.holds(endless), Holds::Unknown);
        let vault = mac.window("https://vault.bitwarden.com/", "", 2, vec![]);
        assert_eq!(mac.vault(other, &[other, window, vault]), Vault::NoPicture, "found, whatever else cannot be asked");
        assert_eq!(mac.vault(vault, &[]), Vault::InFront);
    }

    #[test]
    fn a_vault_in_a_frame_of_a_page_keeps_the_window_out_of_pictures() {
        let mut mac = Pretend::default();
        let menu = mac.add("AXWebArea", "chrome-extension://nngceckbapebfimnlniiiahkandclblb/overlay/menu.html", vec![]);
        let holder = mac.add("AXGroup", "", vec![menu]);
        let mut in_page = mac.rows(2000);
        // Laid over the page by an extension, at the end of it and near its top.
        in_page.push(holder);
        let window = mac.window("https://example.com/", "example.com", 2, in_page);
        assert_eq!(mac.holds(window), Holds::No, "what is in front can be read");
        assert_eq!(mac.vault(window, &[window]), Vault::NoPicture);
        let advert = mac.add("AXWebArea", "https://example.net/frame", vec![]);
        let window = mac.window("https://example.com/", "example.com", 2, vec![advert]);
        assert_eq!(mac.vault(window, &[window]), Vault::No);
    }

    #[test]
    fn a_frame_search_that_could_not_ask_everything_is_not_a_no() {
        let mut mac = Pretend::default();
        let gone = mac.add("AXGroup", "", vec![]);
        let window = mac.window("https://example.com/", "example.com", 1, vec![gone]);
        mac.unreadable.push(gone);
        assert_eq!((mac.holds(window), mac.vault(window, &[window])), (Holds::No, Vault::Unknown), "a thing that cannot be asked");
        mac.unreadable.clear();
        let slow = holds_framed(mac.rows(3), MOST_IN_PAGES, Duration::ZERO, |node| mac.look(node));
        assert_eq!(slow, Holds::Unknown, "no time left");
        let long = mac.rows(MOST_IN_PAGES);
        let search = |most| holds_framed(long.clone(), most, Duration::from_secs(60), |node| mac.look(node));
        assert_eq!(search(MOST_IN_PAGES), Holds::TooLong, "a count that is used up is not a no");
        assert_eq!(search(MOST_IN_PAGES_ANEW), Holds::No, "the longer look gets through it");
    }

    #[test]
    fn a_browser_that_can_be_asked_for_its_frames_need_not_be_walked_through() {
        let mut mac = Pretend { has_search: true, ..Pretend::default() };
        let long = mac.rows(MOST_IN_PAGES_ANEW);
        let window = mac.window("https://example.com/", "example.com", 1, long.clone());
        assert_eq!(mac.vault(window, &[window]), Vault::No, "a long page keeps its picture");
        assert!(mac.looks.get() < 30, "{}", mac.looks.get());
        let menu = mac.add("AXWebArea", "chrome-extension://nngceckbapebfimnlniiiahkandclblb/overlay/menu.html", vec![]);
        let inner = mac.add("AXGroup", "", vec![menu]);
        let advert = mac.add("AXWebArea", "https://adverts.example/", vec![inner]);
        let window = mac.window("https://example.com/", "example.com", 1, long.into_iter().chain([advert]).collect());
        assert_eq!(mac.vault(window, &[window]), Vault::NoPicture, "also one in another frame");
    }

    #[test]
    fn other_windows_take_nothing_from_the_search_of_the_one_in_front() {
        let mut mac = Pretend::default();
        let menu = mac.add("AXWebArea", "chrome-extension://nngceckbapebfimnlniiiahkandclblb/overlay/menu.html", vec![]);
        // Deep enough that half the count would not reach it, among rows on both sides.
        let mut in_page = mac.rows(MOST_IN_PAGES_ANEW * 3 / 20);
        let deep = (0..5).fold(menu, |inner, _| mac.add("AXGroup", "", vec![inner]));
        in_page.insert(in_page.len() / 2, deep);
        let front = mac.window("https://example.com/", "example.com", 1, in_page);
        let mut windows = vec![front];
        for _ in 0..10 {
            let rows = mac.rows(100);
            windows.push(mac.window("https://example.org/", "example.org", 1, rows));
        }
        assert_eq!(mac.vault(front, &[front]), Vault::NoPicture);
        assert_eq!(mac.vault(front, &windows), Vault::NoPicture);
    }

    #[test]
    fn a_thing_that_vanishes_while_it_is_asked_does_not_cost_the_picture() {
        let mut mac = Pretend::default();
        let gone = mac.add("AXGroup", "", vec![]);
        let window = mac.window("https://example.com/", "example.com", 1, vec![gone]);
        mac.flaky.set(Some(gone));
        assert_eq!(asked(false, || mac.vault(window, &[window])), Vault::No);
        mac.unreadable.push(gone);
        assert_eq!(asked(false, || mac.vault(window, &[window])), Vault::Unknown);
    }

    #[test]
    fn after_a_picture_what_could_not_be_asked_is_not_asked_again() {
        let mut mac = Pretend::default();
        let gone = mac.add("AXGroup", "", vec![]);
        let window = mac.window("https://example.com/", "example.com", 1, vec![gone]);
        // Once it cannot be asked, and a second question would be a clean no: the page may have changed back meanwhile.
        mac.flaky.set(Some(gone));
        let mut questions = 0;
        let answer = asked(true, || {
            questions += 1;
            mac.vault(window, &[window])
        });
        assert_eq!((answer, questions), (Vault::Unknown, 1));
        assert_eq!(asked(true, || mac.vault(window, &[window])), Vault::No, "the next picture is another one");
    }

    #[test]
    fn what_was_found_is_not_taken_again_by_whoever_asks_anew() {
        let kept = Some((7, Instant::now(), Vault::No));
        let minute = Duration::from_secs(60);
        assert_eq!(still(kept, 7, minute, false), Some(Vault::No));
        assert_eq!((still(kept, 7, minute, true), still(kept, 8, minute, false), still(kept, 7, Duration::ZERO, false)), (None, None, None));
    }

    #[test]
    fn a_control_whose_window_cannot_be_found_counts_as_in_a_private_one() {
        // 0 the app, 1 a window, 2 a button in it, 3 a menu item of the app, 4 and 5 things whose way breaks off.
        let things =
            [("AXApplication", None), ("AXWindow", Some(0)), ("AXButton", Some(1)), ("AXMenuItem", Some(0)), ("AXButton", None), ("AXButton", Some(6))];
        let look = |node: &usize| things.get(*node).map(|(role, parent): &(&str, Option<usize>)| (role.to_string(), *parent));
        // The app has a window that asks, and it is not the one here.
        let asks = |window: Option<&usize>| window.is_none();
        let answers: Vec<_> = [2, 3, 4, 5].into_iter().map(|node| lies_in_one(node, look, asks)).collect();
        assert_eq!(answers, [false, false, true, true]);
    }

    /// Strings stand for windows here: macOS compares both by what they mean and not by where they are kept.
    #[test]
    fn every_window_has_a_mark_of_its_own() {
        let window = |name: &str| -> CFRetained<CFType> { CFString::from_str(name).into() };
        let mut windows = Windows::default();
        let (one, other) = (windows.mark(&window("one")), windows.mark(&window("other")));
        assert_ne!(one, other);
        assert_eq!((windows.mark(&window("one")), windows.mark(&window("other"))), (one, other), "met again, in another copy of its element");
        for number in 0..MOST_WINDOWS {
            windows.mark(&window(&format!("{number}")));
        }
        assert_eq!(windows.met.len(), MOST_WINDOWS);
        assert!(windows.mark(&window("one")).0 > other.0, "forgotten, and never mistaken for another one");
    }

    #[test]
    fn a_sheet_that_may_have_been_missed_is_not_no_sheet() {
        let list = |kinds: &[&str]| Some(kinds.iter().zip(0..).map(|(kind, place)| ((!kind.is_empty()).then(|| kind.to_string()), place)).collect());
        assert_eq!(sheet_among::<i32>(None, 5), (None, true), "the list could not be read");
        assert_eq!(sheet_among(list(&[]), 5), (None, false));
        assert_eq!(sheet_among(list(&["AXButton", "AXGroup"]), 5), (None, false));
        assert_eq!(sheet_among(list(&["AXButton", ""]), 5), (None, true), "one of them could not be read");
        assert_eq!(sheet_among(list(&["AXButton", "AXGroup"]), 2), (None, true), "there may be more");
        assert_eq!(sheet_among(list(&["AXButton", "AXSheet"]), 2), (Some(1), false), "found, whatever else there is");
    }

    #[test]
    fn a_browser_is_let_sleep_again_once_nobody_has_read_it_for_a_while() {
        let (mut woken, start) = (Woken::default(), Instant::now());
        let at = |minutes: u64| start + Duration::from_secs(60 * minutes);
        let limit = Duration::from_secs(600);
        woken.woke(7, "AXEnhancedUserInterface", start);
        woken.woke(8, "AXManualAccessibility", start);
        woken.used(8, at(5));
        woken.used(9, at(5)); // never woken by Helios
        assert!(woken.unused(limit, at(9)).is_empty());
        assert_eq!(woken.unused(limit, at(10)), [(7, "AXEnhancedUserInterface")]);
        assert!(woken.unused(limit, at(14)).is_empty());
        assert_eq!(woken.unused(limit, at(15)), [(8, "AXManualAccessibility")]);
        woken.woke(7, "AXEnhancedUserInterface", start);
        assert_eq!(woken.unused(Duration::ZERO, start).len(), 1, "all of them before Helios quits");
    }

    #[test]
    fn knows_only_what_was_read_in_this_app() {
        let app = |pid| App { pid, id: helios_platform::AppId("a".into()), name: "A".into() };
        let reader = MacReader::default();
        assert_eq!(reader.window_read(&app(7)), None);
        reader.windows().read = Some((7, WindowMark(3)));
        assert_eq!((reader.window_read(&app(7)), reader.window_read(&app(8))), (Some(WindowMark(3)), None));
    }
}
