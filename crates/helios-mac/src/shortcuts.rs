//! Global shortcuts. They work in every app and need no permission.
use crate::ffi::*;
use helios_core::{ErrorCode, Problem, Result, settings::Keys};
use helios_platform::{Shortcut, Shortcuts};
use objc2::MainThreadMarker;
use std::{
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{
        Arc, Mutex, MutexGuard, Once,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};

type Pressed = Arc<dyn Fn(bool) + Send + Sync>;

/// What to run for which registered key. macOS calls a plain C function and gives it only a number.
static TABLE: Mutex<(u32, Option<HashMap<u32, Pressed>>)> = Mutex::new((0, None));

fn table() -> MutexGuard<'static, (u32, Option<HashMap<u32, Pressed>>)> {
    TABLE.lock().unwrap_or_else(|broken| broken.into_inner())
}

extern "C" fn fired(_call: Ref, event: Ref, _data: *mut c_void) -> i32 {
    let mut id = EventHotKeyID::default();
    // SAFETY: macOS hands in a valid event, and `id` has the size that is named.
    let kind = unsafe {
        let size = size_of::<EventHotKeyID>();
        if GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID, ptr::null_mut(), size, ptr::null_mut(), (&raw mut id).cast()) != 0 {
            return eventNotHandledErr;
        }
        GetEventKind(event)
    };
    let pressed = table().1.as_ref().and_then(|entries| entries.get(&id.id).cloned());
    match pressed {
        Some(pressed) => pressed(kind == kEventHotKeyPressed),
        None => return eventNotHandledErr,
    }
    0
}

static HANDLER: Once = Once::new();
/// Whether macOS tells Helios about pressed shortcuts at all.
static HEARS: AtomicBool = AtomicBool::new(false);

/// Lives on the main thread: macOS ends an app that asks about the keyboard layout elsewhere.
pub struct MacShortcuts {
    registered: HashMap<Shortcut, (u32, Ref)>,
    _main: MainThreadMarker,
}

impl MacShortcuts {
    pub fn new(main: MainThreadMarker) -> Self {
        HANDLER.call_once(|| {
            let kinds = [kEventHotKeyPressed, kEventHotKeyReleased].map(|kind| EventTypeSpec { class: kEventClassKeyboard, kind });
            // SAFETY: the handler is a plain function that lives as long as the program.
            let status = unsafe { InstallEventHandler(GetEventDispatcherTarget(), fired, kinds.len(), kinds.as_ptr(), ptr::null_mut(), ptr::null_mut()) };
            HEARS.store(status == 0, SeqCst);
        });
        Self { registered: HashMap::new(), _main: main }
    }
}

/// Helios counts 1 command, 2 shift, 4 option, 8 control. Carbon has its own numbers.
fn carbon(modifiers: u8) -> u32 {
    [(1, 0x100), (2, 0x200), (4, 0x800), (8, 0x1000)].iter().filter(|(ours, _)| modifiers & ours != 0).map(|(_, theirs)| theirs).sum()
}

impl Shortcuts for MacShortcuts {
    fn take(&mut self, which: Shortcut, keys: Keys, pressed: Pressed) -> Result<()> {
        self.give(which);
        if !HEARS.load(SeqCst) {
            // macOS would hand out the key, and pressing it would do nothing. A stop key like that is worse than none.
            return Err(Problem::new(ErrorCode::Unsupported));
        }
        let id = {
            let mut table = table();
            table.0 += 1;
            let id = table.0;
            table.1.get_or_insert_default().insert(id, pressed);
            id
        };
        let mut key = ptr::null();
        let name = EventHotKeyID { signature: u32::from_be_bytes(*b"HELI"), id };
        // SAFETY: on the main thread, and `key` receives the reference that `give` returns.
        let status =
            unsafe { RegisterEventHotKey(keys.code.into(), carbon(keys.modifiers), name, GetEventDispatcherTarget(), kEventHotKeyExclusive, &mut key) };
        if status != 0 || key.is_null() {
            table().1.get_or_insert_default().remove(&id);
            return Err(Problem::about(ErrorCode::ShortcutTaken, self.label(keys)).because(status));
        }
        self.registered.insert(which, (id, key));
        Ok(())
    }

    fn give(&mut self, which: Shortcut) {
        if let Some((id, key)) = self.registered.remove(&which) {
            // SAFETY: `key` came from RegisterEventHotKey and is given back once.
            unsafe { UnregisterEventHotKey(key) };
            table().1.get_or_insert_default().remove(&id);
        }
    }

    fn label(&self, keys: Keys) -> String {
        let signs: String = [(8, '⌃'), (4, '⌥'), (2, '⇧'), (1, '⌘')].iter().filter(|(bit, _)| keys.modifiers & bit != 0).map(|(_, sign)| *sign).collect();
        let name = name(keys.code, self._main);
        // A word needs a little air behind the signs, a letter does not.
        let gap = if signs.is_empty() || name.chars().count() < 2 { "" } else { " " };
        format!("{signs}{gap}{name}")
    }
}

impl Drop for MacShortcuts {
    fn drop(&mut self) {
        for which in Shortcut::ALL {
            self.give(which);
        }
    }
}

/// What is printed on the key: a fixed name, or the letter the user's keyboard layout has there.
fn name(code: u16, main: MainThreadMarker) -> String {
    let fixed = match code {
        49 => "Space",
        36 => "Return",
        48 => "Tab",
        53 => "Escape",
        51 => "Delete",
        117 => "Forward Delete",
        123 => "←",
        124 => "→",
        126 => "↑",
        125 => "↓",
        115 => "Home",
        119 => "End",
        116 => "Page Up",
        121 => "Page Down",
        122 => "F1",
        120 => "F2",
        99 => "F3",
        118 => "F4",
        96 => "F5",
        97 => "F6",
        98 => "F7",
        100 => "F8",
        101 => "F9",
        109 => "F10",
        103 => "F11",
        111 => "F12",
        _ => return letter(code, false, main).unwrap_or_else(|| format!("Key {code}")),
    };
    fixed.into()
}

/// `latin` asks the keyboard with Latin letters that stands behind one without.
pub(crate) fn letter(code: u16, latin: bool, _on_the: MainThreadMarker) -> Option<String> {
    let (mut dead, mut length, mut text) = (0, 0, [0u16; 4]);
    // SAFETY: on the main thread, as the marker proves. The layout data belongs to the source, which is let go last.
    let status = unsafe {
        let source = if latin { TISCopyCurrentASCIICapableKeyboardLayoutInputSource() } else { TISCopyCurrentKeyboardLayoutInputSource() };
        if source.is_null() {
            return None;
        }
        let layout = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let status = if layout.is_null() {
            -1
        } else {
            let bytes = CFDataGetBytePtr(layout).cast();
            let (keyboard, options) = (LMGetKbdType().into(), kUCKeyTranslateNoDeadKeysMask);
            UCKeyTranslate(bytes, code, kUCKeyActionDisplay, 0, keyboard, options, &mut dead, text.len(), &mut length, text.as_mut_ptr())
        };
        CFRelease(source);
        status
    };
    let letter = String::from_utf16_lossy(&text[..length.min(text.len())]).to_uppercase();
    (status == 0 && !letter.trim().is_empty() && !letter.contains(char::is_control)).then(|| letter.trim().into())
}
