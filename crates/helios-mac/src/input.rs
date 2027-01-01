//! Mouse and keys as macOS gets them from a program. What is pressed when is decided in `helios-fast`.
use crate::shortcuts::letter;
use helios_core::{ErrorCode, Point, Problem, Result, tunables::EVENT_TAG};
use helios_platform::{Held, Input, UserEvents};
use objc2::MainThreadMarker;
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType, CGMouseButton, CGScrollEventUnit,
};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

type Event = CFRetained<CGEvent>;

const FIXED: [(&str, u16); 38] = [
    ("cmd", 55),
    ("shift", 56),
    ("opt", 58),
    ("ctrl", 59),
    ("return", 36),
    ("tab", 48),
    ("space", 49),
    ("delete", 51),
    ("esc", 53),
    ("forwarddelete", 117),
    ("left", 123),
    ("right", 124),
    ("down", 125),
    ("up", 126),
    ("home", 115),
    ("end", 119),
    ("pageup", 116),
    ("pagedown", 121),
    ("f1", 122),
    ("f2", 120),
    ("f3", 99),
    ("f4", 118),
    ("f5", 96),
    ("f6", 97),
    ("f7", 98),
    ("f8", 100),
    ("f9", 101),
    ("f10", 109),
    ("f11", 103),
    ("f12", 111),
    ("f13", 105),
    ("f14", 107),
    ("f15", 113),
    ("f16", 106),
    ("f17", 64),
    ("f18", 79),
    ("f19", 80),
    ("f20", 90),
];
/// Signs with a name of their own.
const NAMED: [(&str, &str); 8] =
    [(",", "comma"), (".", "period"), ("-", "minus"), ("=", "equal"), ("/", "slash"), (";", "semicolon"), ("'", "quote"), ("\\", "backslash")];
const MODIFIERS: [(u16, CGEventFlags); 4] =
    [(55, CGEventFlags::MaskCommand), (56, CGEventFlags::MaskShift), (58, CGEventFlags::MaskAlternate), (59, CGEventFlags::MaskControl)];
/// Two presses this close together, in time and points, are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const SAME_PLACE: f64 = 3.0;

#[derive(Default)]
struct State {
    held: Vec<Held>,
    /// Where the last movement went. Buttons are pressed exactly there and not where the pointer happens to be.
    at: Option<CGPoint>,
    /// The last press of a button: which, where, when, and the how manieth in a row it was.
    click: Option<(Held, CGPoint, Instant, i64)>,
}

pub struct MacInput {
    state: Mutex<State>,
    /// Which key has which letter on this keyboard.
    letters: HashMap<String, u16>,
}

impl MacInput {
    /// On the main thread, because macOS answers questions about the keyboard only there. Whoever changes the layout later needs
    /// a new one.
    pub fn new(main: MainThreadMarker) -> Self {
        let mut letters = HashMap::new();
        // First the keyboard as it is. Shortcuts on a keyboard without Latin letters go by the Latin one behind it.
        for latin in [false, true] {
            for code in 0..=50 {
                if let Some(letter) = letter(code, latin, main).map(|letter| letter.to_lowercase()).filter(|_| ![10, 36, 48, 49].contains(&code)) {
                    let name = NAMED.iter().find(|(sign, _)| *sign == letter).map_or(letter.as_str(), |(_, name)| name);
                    letters.entry(name.to_string()).or_insert(code);
                }
            }
        }
        // Where digits need Shift, as on a French keyboard, their keys are still the ones shortcuts mean.
        for (digit, code) in [("1", 18), ("2", 19), ("3", 20), ("4", 21), ("5", 23), ("6", 22), ("7", 26), ("8", 28), ("9", 25), ("0", 29)] {
            letters.entry(digit.to_string()).or_insert(code);
        }
        Self { state: Mutex::default(), letters }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

fn blocked() -> Problem {
    Problem::new(ErrorCode::InputBlocked)
}

/// For `helios --pull`: 1 as if from the session, 2 as if from a device, 3 from nowhere. Else as always.
#[cfg(debug_assertions)]
pub static TRY_SOURCE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Every event carries the mark of Helios. Without the last line macOS would ignore the user's own hand for a moment after it.
fn source() -> Option<CFRetained<CGEventSource>> {
    let state = CGEventSourceStateID::Private;
    #[cfg(debug_assertions)]
    let state = match TRY_SOURCE.load(std::sync::atomic::Ordering::SeqCst) {
        1 => CGEventSourceStateID::CombinedSessionState,
        2 => CGEventSourceStateID::HIDSystemState,
        3 => return None,
        _ => state,
    };
    let source = CGEventSource::new(state)?;
    CGEventSource::set_user_data(Some(&source), EVENT_TAG);
    CGEventSource::set_local_events_suppression_interval(Some(&source), 0.0);
    Some(source)
}

fn send(event: Result<Event>) -> Result<()> {
    CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&*event?));
    Ok(())
}

/// The flags macOS gave the event by itself, some keys have such, and those of the keys that are held.
fn with_flags(event: Event, held: &[Held]) -> Event {
    let all = MODIFIERS.iter().fold(CGEventFlags::empty(), |all, (_, flag)| all | *flag);
    let now = MODIFIERS.iter().filter(|(code, _)| held.contains(&Held::Key(*code))).fold(CGEventFlags::empty(), |now, (_, flag)| now | *flag);
    let own = CGEvent::flags(Some(&event)) & !all;
    CGEvent::set_flags(Some(&event), own | now);
    event
}

impl State {
    fn moved(&mut self, to: CGPoint) -> Result<Event> {
        self.at = Some(to);
        let (kind, button) = match self.held.iter().find(|held| matches!(held, Held::Left | Held::Right)) {
            Some(Held::Left) => (CGEventType::LeftMouseDragged, CGMouseButton::Left),
            Some(_) => (CGEventType::RightMouseDragged, CGMouseButton::Right),
            None => (CGEventType::MouseMoved, CGMouseButton::Left),
        };
        let event = CGEvent::new_mouse_event(source().as_deref(), kind, to, button).ok_or_else(blocked)?;
        Ok(with_flags(event, &self.held))
    }

    fn pressed(&mut self, what: Held, down: bool) -> Result<Event> {
        let at = self.at.filter(|_| !matches!(what, Held::Key(_)));
        if matches!(what, Held::Key(_)) {
            self.click = None; // a click after a key is a new one, not the second of two
        }
        let event = match what {
            Held::Key(code) => CGEvent::new_keyboard_event(source().as_deref(), code, down).ok_or_else(blocked)?,
            button => {
                let at = at.ok_or_else(blocked)?; // nobody has said where
                let (kind, name) = match (button, down) {
                    (Held::Left, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
                    (Held::Left, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
                    (_, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
                    (_, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
                };
                if down {
                    let before = self.click.filter(|(which, place, time, _)| {
                        *which == button && time.elapsed() < DOUBLE_CLICK && (place.x - at.x).hypot(place.y - at.y) <= SAME_PLACE
                    });
                    self.click = Some((button, at, Instant::now(), before.map_or(1, |(.., count)| count + 1)));
                }
                let event = CGEvent::new_mouse_event(source().as_deref(), kind, at, name).ok_or_else(blocked)?;
                CGEvent::set_integer_value_field(Some(&event), CGEventField::MouseEventClickState, self.click.map_or(1, |(.., count)| count));
                event
            }
        };
        // Only now that the event exists. Else a failure would turn the next move into a drag nobody began.
        self.held.retain(|held| *held != what);
        if down {
            self.held.push(what);
        }
        Ok(with_flags(event, &self.held))
    }
}

fn letter_event(unit: char, down: bool) -> Result<Event> {
    let event = CGEvent::new_keyboard_event(source().as_deref(), 0, down).ok_or_else(blocked)?;
    let mut units = [0; 2];
    let units = unit.encode_utf16(&mut units);
    // SAFETY: the text lives longer than the call, and its length is the one that is named.
    unsafe { CGEvent::keyboard_set_unicode_string(Some(&event), units.len() as _, units.as_ptr()) };
    Ok(with_flags(event, &[]))
}

fn wheel_event(x: i32, y: i32) -> Result<Event> {
    CGEvent::new_scroll_wheel_event2(source().as_deref(), CGScrollEventUnit::Pixel, 2, y, x, 0).map(|event| with_flags(event, &[])).ok_or_else(blocked)
}

/// One key as the user would press it, without the mark of Helios, whose own windows do not listen to Helios. Only for trying out
/// those windows.
#[cfg(debug_assertions)]
pub fn press_like_the_user(code: u16, ctrl: bool) {
    let flags = if ctrl { CGEventFlags::MaskControl } else { CGEventFlags::empty() };
    for down in [true, false] {
        if let Some(event) = CGEvent::new_keyboard_event(None, code, down) {
            CGEvent::set_flags(Some(&event), flags);
            CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&event));
        }
    }
}

fn pointer() -> CGPoint {
    CGEvent::new(None).map_or(CGPoint { x: 0.0, y: 0.0 }, |event| CGEvent::location(Some(&event)))
}

impl Input for MacInput {
    fn pointer(&self) -> Point {
        let at = pointer();
        Point { x: at.x, y: at.y }
    }
    fn move_to(&self, to: Point) -> Result<()> {
        send(self.state().moved(CGPoint { x: to.x, y: to.y }))
    }
    fn press(&self, what: Held, down: bool) -> Result<()> {
        send(self.state().pressed(what, down))
    }
    fn text(&self, unit: char) -> Result<()> {
        send(letter_event(unit, true))?;
        send(letter_event(unit, false))
    }
    fn wheel(&self, x: i32, y: i32) -> Result<()> {
        send(wheel_event(x, y))
    }
    fn key_code(&self, key: &str) -> Option<u16> {
        FIXED.iter().find(|(name, _)| *name == key).map(|(_, code)| *code).or_else(|| self.letters.get(key).copied())
    }
    /// Counts what came from devices. Measured on macOS 27.3: events of programs do not move these numbers.
    fn user_events(&self) -> UserEvents {
        user_events()
    }
}

/// Only what real devices did. Helios' own events are not among it.
pub(crate) fn user_events() -> UserEvents {
    let count = |kinds: &[CGEventType]| {
        let one = |kind: &CGEventType| CGEventSource::counter_for_event_type(CGEventSourceStateID::HIDSystemState, *kind);
        kinds.iter().map(one).fold(0, u32::wrapping_add)
    };
    UserEvents {
        keys: count(&[CGEventType::KeyDown]),
        buttons: count(&[CGEventType::LeftMouseDown, CGEventType::RightMouseDown, CGEventType::OtherMouseDown]),
        wheel: count(&[CGEventType::ScrollWheel]),
        moves: count(&[CGEventType::MouseMoved, CGEventType::LeftMouseDragged, CGEventType::RightMouseDragged]),
    }
}

/// Only makes events and looks into them. None is sent.
#[cfg(test)]
mod tests {
    use super::*;

    const HERE: CGPoint = CGPoint { x: 10.0, y: 20.0 };

    fn number(event: &Event, field: CGEventField) -> i64 {
        CGEvent::integer_value_field(Some(event), field)
    }
    fn kind(event: &Event) -> CGEventType {
        CGEvent::r#type(Some(event))
    }
    fn flags(event: &Event) -> CGEventFlags {
        CGEvent::flags(Some(event))
    }

    #[test]
    fn every_event_is_marked() {
        let mut state = State::default();
        let events = [
            state.moved(HERE),
            state.pressed(Held::Left, true),
            state.pressed(Held::Left, false),
            state.pressed(Held::Key(1), true),
            letter_event('x', true),
            wheel_event(0, -5),
        ];
        for event in events {
            assert_eq!(number(&event.unwrap(), CGEventField::EventSourceUserData), EVENT_TAG);
        }
        assert_eq!(CGEventSource::local_events_suppression_interval(source().as_deref()), 0.0);
    }

    #[test]
    fn a_double_click_says_so() {
        let mut state = State::default();
        let mut click = |what, at| {
            state.moved(at).unwrap();
            let (down, up) = (state.pressed(what, true).unwrap(), state.pressed(what, false).unwrap());
            assert_eq!([&down, &up].map(|event| CGEvent::location(Some(event))), [at; 2]);
            [number(&down, CGEventField::MouseEventClickState), number(&up, CGEventField::MouseEventClickState)]
        };
        let there = CGPoint { x: 50.0, y: 20.0 };
        assert_eq!([click(Held::Left, HERE), click(Held::Left, HERE), click(Held::Left, there), click(Held::Right, there)], [[1, 1], [2, 2], [1, 1], [1, 1]]);
    }

    #[test]
    fn moving_with_the_button_down_is_dragging() {
        let mut state = State::default();
        assert!(state.pressed(Held::Left, true).is_err(), "nobody has said where");
        let mut state = State::default();
        assert_eq!(kind(&state.moved(HERE).unwrap()), CGEventType::MouseMoved);
        state.pressed(Held::Left, true).unwrap();
        let dragged = state.moved(HERE).unwrap();
        assert_eq!((kind(&dragged), CGEvent::location(Some(&dragged))), (CGEventType::LeftMouseDragged, HERE));
        state.pressed(Held::Left, false).unwrap();
        assert_eq!(kind(&state.moved(HERE).unwrap()), CGEventType::MouseMoved);
    }

    #[test]
    fn held_keys_are_in_the_flags() {
        let mut state = State::default();
        state.pressed(Held::Key(55), true).unwrap();
        state.pressed(Held::Key(56), true).unwrap();
        let both = flags(&state.pressed(Held::Key(1), true).unwrap());
        assert!(both.contains(CGEventFlags::MaskCommand | CGEventFlags::MaskShift) && !both.contains(CGEventFlags::MaskControl));
        for code in [1, 56, 55] {
            state.pressed(Held::Key(code), false).unwrap();
        }
        let none = flags(&state.pressed(Held::Key(125), true).unwrap());
        assert!(!none.intersects(CGEventFlags::MaskCommand | CGEventFlags::MaskShift));
        assert!(none.contains(CGEventFlags::MaskSecondaryFn), "the arrows keep what macOS gives them");
        assert!(!flags(&letter_event('A', true).unwrap()).contains(CGEventFlags::MaskShift));
    }

    #[test]
    fn letters_arrive_as_they_are() {
        for letter in ['n', 'é', '😀'] {
            let event = letter_event(letter, true).unwrap();
            let (mut length, mut text) = (0, [0u16; 4]);
            // SAFETY: the text has room for as many as are named.
            unsafe { CGEvent::keyboard_get_unicode_string(Some(&event), text.len() as _, &raw mut length, text.as_mut_ptr()) };
            assert_eq!(String::from_utf16(&text[..length as usize]).unwrap(), letter.to_string());
        }
        let wheel = wheel_event(3, -40).unwrap();
        let points = [CGEventField::ScrollWheelEventPointDeltaAxis1, CGEventField::ScrollWheelEventPointDeltaAxis2];
        assert_eq!(points.map(|field| number(&wheel, field)), [-40, 3]);
    }
}
