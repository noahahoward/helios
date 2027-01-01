//! The user's choices, in one readable file. Works from any thread. A setting is added together with what it switches.
use crate::{Json, paths};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// Something that can be kept in the file.
pub trait Stored: Clone + PartialEq + Send + Sync + 'static {
    fn write(&self) -> Json;
    /// None for anything the settings page does not offer.
    fn read(json: &Json) -> Option<Self>;
}

impl Stored for bool {
    fn write(&self) -> Json {
        Json::Bool(*self)
    }
    fn read(json: &Json) -> Option<Self> {
        json.as_bool()
    }
}

impl Stored for String {
    fn write(&self) -> Json {
        Json::text(self)
    }
    fn read(json: &Json) -> Option<Self> {
        json.as_str().map(Into::into)
    }
}

macro_rules! choices {
    ($($(#[$doc:meta])* $name:ident { $($case:ident = $word:literal),+ $(,)? })+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($case),+ }
        impl Stored for $name {
            fn write(&self) -> Json { Json::text(match self { $(Self::$case => $word),+ }) }
            fn read(json: &Json) -> Option<Self> { match json.as_str()? { $($word => Some(Self::$case),)+ _ => None } }
        }
    )+};
}

choices! {
    CursorMovement { Natural = "natural", Fast = "fast", Instant = "instant" }
}
choices! {
    /// What the shortcut of Helios opens.
    Opens { Typing = "typing", Voice = "voice" }
}
choices! {
    AnswerLength { Short = "short", Normal = "normal", Detailed = "detailed" }
}

choices! {
    /// How long the history of tasks stays on this computer.
    KeepHistory { Never = "never", Week = "7", Month = "30", Quarter = "90", Forever = "forever" }
}

impl KeepHistory {
    pub const ALL: [Self; 5] = [Self::Never, Self::Week, Self::Month, Self::Quarter, Self::Forever];

    /// After this many days a task is removed. None: never. For `Never` nothing is written in the first place.
    pub fn days(self) -> Option<u32> {
        match self {
            Self::Never => Some(0),
            Self::Week => Some(7),
            Self::Month => Some(30),
            Self::Quarter => Some(90),
            Self::Forever => None,
        }
    }
}

/// A key press as this keyboard names it. Modifiers: 1 command or Windows key, 2 shift, 4 option or alt, 8 control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Keys {
    pub code: u16,
    pub modifiers: u8,
}

impl Stored for Keys {
    fn write(&self) -> Json {
        Json::List(vec![Json::Int(self.code.into()), Json::Int(self.modifiers.into())])
    }
    fn read(json: &Json) -> Option<Self> {
        let Json::List(parts) = json else { return None };
        let [code, modifiers] = parts.as_slice() else { return None };
        Some(Self { code: code.as_int()?.try_into().ok()?, modifiers: modifiers.as_int()?.try_into().ok().filter(|m| *m < 16)? })
    }
}

/// Where a setting is stored, and what it is if nobody chose anything.
pub struct Key<T> {
    pub name: &'static str,
    pub fallback: fn() -> T,
}

/// Whether other agents on this computer may use the tools of Helios (`helios-mcp`).
pub const OTHER_AGENTS: Key<bool> = Key { name: "agents.outside", fallback: || false };
/// The programs that may use them without being asked again, one on each line: what macOS knows of it, a tab, and what is shown.
pub const ALWAYS_AGENTS: Key<String> = Key { name: "agents.always", fallback: String::new };
pub const OPEN_AT_LOGIN: Key<bool> = Key { name: "general.openAtLogin", fallback: || false };
pub const KEEP_IN_MENU_BAR: Key<bool> = Key { name: "general.menuBar", fallback: || true };
pub const SHORTCUT_OPENS: Key<Opens> = Key { name: "general.shortcutOpens", fallback: || Opens::Typing };
/// The one at the bottom left, for typing. Off unless somebody wants it: there is a short key for that, and a corner is easily hit by accident.
pub const HOT_CORNERS: Key<bool> = Key { name: "general.hotCorners", fallback: || false };
/// The one at the bottom right, for talking. macOS may use it as well.
pub const VOICE_CORNER: Key<bool> = Key { name: "voice.corner", fallback: || true };
/// Helios listens all the time and acts only on what is said to it by its name. For whoever cannot press anything to begin.
pub const WAITS_FOR_NAME: Key<bool> = Key { name: "voice.waitsForName", fallback: || false };
/// The computer's own microphone hears, whichever the system uses.
pub const BUILT_IN_MICROPHONE: Key<bool> = Key { name: "voice.builtInMicrophone", fallback: || false };
/// Holding the key that opens Helios talks to it, and letting go sends.
pub const PUSH_TO_TALK: Key<bool> = Key { name: "voice.pushToTalk", fallback: || true };
/// For somebody who only listens and knows little about computers: short sentences in everyday words, results always aloud, and a word now and then
/// while something takes long.
pub const SPEAKS_SIMPLY: Key<bool> = Key { name: "voice.speaksSimply", fallback: || false };
/// The languages the user speaks, a code on each line, like "de". The first one first. Empty for those of this computer.
pub const VOICE_LANGUAGES: Key<String> = Key { name: "voice.languages", fallback: String::new };
/// What the user said on the first page about apps: all of them, or only those they choose.
pub const FULL_ACCESS: Key<bool> = Key { name: "agent.fullAccess", fallback: || true };
/// macOS says only "yes" or "not yet" for using apps and for seeing the screen, so Helios notes that it has asked.
/// The password manager of the user fills in logins, each after a yes. Switching it on is the agreement to that.
pub const FILLS_LOGINS: Key<bool> = Key { name: "logins.fill", fallback: || false };
/// Its shortcut, if the user has changed it there. Empty: the usual one.
pub const LOGIN_KEYS: Key<String> = Key { name: "logins.keys", fallback: String::new };
pub const ASKED_CONTROL: Key<bool> = Key { name: "permissions.askedControl", fallback: || false };
pub const ASKED_SCREEN: Key<bool> = Key { name: "permissions.askedScreen", fallback: || false };
/// Helios was started again in the middle of the first start, which goes on at the page about permissions.
pub const ASKING_GOES_ON: Key<bool> = Key { name: "general.askingGoesOn", fallback: || false };
/// The local account: what the user says about themselves. It stays in this file on this computer.
/// Which camera, by the name the system gives it. Empty: the system's default. Whether the camera is on is never kept.
pub const CAMERA: Key<String> = Key { name: "camera.device", fallback: String::new };
pub const USER_NAME: Key<String> = Key { name: "user.name", fallback: String::new };
pub const USER_ANSWERS: Key<AnswerLength> = Key { name: "user.answers", fallback: || AnswerLength::Short };
/// What the user asked Helios to remember, one thing on each line.
pub const USER_NOTES: Key<String> = Key { name: "user.notes", fallback: String::new };
pub const USER_INSTRUCTIONS: Key<String> = Key { name: "user.instructions", fallback: String::new };
pub const KNOWS_HELIOS: Key<bool> = Key { name: "general.knowsHelios", fallback: || false };
pub const CURSOR_MOVEMENT: Key<CursorMovement> = Key { name: "agent.cursor", fallback: || CursorMovement::Natural };
/// What has worked once is saved and done the next time without a model.
pub const SAVE_ACTIONS: Key<bool> = Key { name: "agent.saveActions", fallback: || true };
/// Whole conversations are written into a file on this computer. Off until the user says yes.
pub const KEEP_TALKS: Key<bool> = Key { name: "user.keepTalks", fallback: || false };
/// With the conversations also what was heard and not taken for a request. That may be the words of other people in the room, so there is no
/// switch for it in the settings: it is for finding out why Helios does not react, on a computer whose user has said yes.
pub const KEEP_IGNORED: Key<bool> = Key { name: "debug.keepIgnored", fallback: || false };
pub const KEEP_HISTORY: Key<KeepHistory> = Key { name: "history.keep", fallback: || KeepHistory::Month };
/// Helios looks once a day for a new version and puts it in place by itself. Off until the user says yes.
pub const AUTO_UPDATE: Key<bool> = Key { name: "update.automatic", fallback: || false };
/// The question about it was asked, whatever the answer was.
pub const UPDATE_ASKED: Key<bool> = Key { name: "update.asked", fallback: || false };
/// The version that could not be built or put in place the last time.
pub const UPDATE_FAILED: Key<String> = Key { name: "update.failed", fallback: String::new };
/// Helios sends, deletes and installs without asking. It still asks before it spends money, and what it never does stays so.
pub const FULL_AUTONOMY: Key<bool> = Key { name: "agent.fullAutonomy", fallback: || false };
/// Helios asks before every step a model has chosen, also before harmless ones. Counts more than full autonomy.
pub const ASKS_ALWAYS: Key<bool> = Key { name: "agent.asksAlways", fallback: || false };
/// The pointer of the user glides to where Helios acts. If not, Helios shows a cursor of its own and only borrows the pointer.
pub const POINTER_GOES_ALONG: Key<bool> = Key { name: "agent.pointerGoesAlong", fallback: || true };

type Listener = Arc<dyn Fn(&'static str) + Send + Sync>;

struct State {
    values: Vec<(String, Json)>,
    listeners: Vec<Listener>,
}

#[derive(Clone)]
pub struct Settings {
    file: Arc<PathBuf>,
    state: Arc<Mutex<State>>,
}

impl Settings {
    /// A file that cannot be read is put aside as `….broken`, so nothing the user chose is lost without a trace.
    pub fn open(file: &Path) -> Self {
        let values = match fs::read(file).map(|bytes| Json::parse(&bytes)) {
            Ok(Ok(Json::Object(values))) => values,
            Ok(_) => {
                let _ = fs::rename(file, file.with_extension("json.broken"));
                vec![]
            }
            Err(_) => vec![],
        };
        Self { file: Arc::new(file.into()), state: Arc::new(Mutex::new(State { values, listeners: vec![] })) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn get<T: Stored>(&self, key: &Key<T>) -> T {
        self.state().values.iter().find(|(name, _)| name == key.name).and_then(|(_, json)| T::read(json)).unwrap_or_else(key.fallback)
    }

    /// Holds from now on, even if the file cannot be written. Then the problem says so.
    pub fn set<T: Stored>(&self, key: &Key<T>, value: &T) -> io::Result<()> {
        let (written, listeners) = {
            let mut state = self.state();
            let json = value.write();
            match state.values.iter_mut().find(|(name, _)| name == key.name) {
                Some((_, old)) => *old = json,
                None => state.values.push((key.name.into(), json)),
            }
            (self.save(&state.values), state.listeners.clone())
        };
        for tell in listeners {
            tell(key.name);
        }
        written
    }

    /// Runs after every change, with the name of the key, on the thread that changed it.
    pub fn on_change(&self, tell: impl Fn(&'static str) + Send + Sync + 'static) {
        self.state().listeners.push(Arc::new(tell));
    }

    /// Written beside the old file and then put in its place, so a crash never leaves half a file.
    fn save(&self, values: &[(String, Json)]) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            paths::private_folder(folder)?;
        }
        let lines: Vec<_> = values.iter().map(|(name, json)| format!("  {}: {json}", Json::text(name))).collect();
        let fresh = self.file.with_extension("json.new");
        fs::write(&fresh, format!("{{\n{}\n}}\n", lines.join(",\n")))?;
        fs::rename(fresh, &*self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(PathBuf);
    impl Place {
        fn new() -> Self {
            Self(std::env::temp_dir().join(crate::id::TaskId::new().0))
        }
        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
        fn with(text: &str) -> Self {
            let place = Self::new();
            fs::create_dir_all(&place.0).unwrap();
            fs::write(place.file(), text).unwrap();
            place
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// What holds if nobody chose anything. A changed default has to be changed here as well, on purpose.
    #[test]
    fn defaults_are_these() {
        let place = Place::new();
        let s = Settings::open(&place.file());
        let switches = [
            (&OTHER_AGENTS, false),
            (&OPEN_AT_LOGIN, false),
            (&KEEP_IN_MENU_BAR, true),
            (&HOT_CORNERS, false),
            (&WAITS_FOR_NAME, false),
            (&SPEAKS_SIMPLY, false),
            (&VOICE_CORNER, true),
            (&BUILT_IN_MICROPHONE, false),
            (&PUSH_TO_TALK, true),
            (&FULL_ACCESS, true),
            (&KNOWS_HELIOS, false),
            (&SAVE_ACTIONS, true),
            (&KEEP_TALKS, false),
            (&KEEP_IGNORED, false),
            (&AUTO_UPDATE, false),
            (&UPDATE_ASKED, false),
            (&FULL_AUTONOMY, false),
            (&ASKS_ALWAYS, false),
            (&POINTER_GOES_ALONG, true),
            (&FILLS_LOGINS, false),
            (&ASKED_CONTROL, false),
            (&ASKED_SCREEN, false),
            (&ASKING_GOES_ON, false),
        ];
        for (key, wanted) in switches {
            assert_eq!(s.get(key), wanted, "{}", key.name);
        }
        let texts = [&VOICE_LANGUAGES, &USER_NAME, &USER_NOTES, &USER_INSTRUCTIONS, &UPDATE_FAILED, &CAMERA, &LOGIN_KEYS, &ALWAYS_AGENTS];
        for key in texts {
            assert_eq!(s.get(key), "", "{}", key.name);
        }
        assert_eq!(s.get(&SHORTCUT_OPENS), Opens::Typing);
        assert_eq!(s.get(&USER_ANSWERS), AnswerLength::Short);
        assert_eq!(s.get(&CURSOR_MOVEMENT), CursorMovement::Natural);
        assert_eq!(s.get(&KEEP_HISTORY), KeepHistory::Month);
        let all = include_str!("settings.rs").lines().filter(|line| line.starts_with("pub const ") && line.contains(": Key<")).count();
        assert_eq!(switches.len() + texts.len() + 4, all, "a new setting belongs in this list");
    }

    #[test]
    fn stores_and_reads() {
        let place = Place::new();
        let settings = Settings::open(&place.file());
        assert!(settings.get(&KEEP_IN_MENU_BAR) && !settings.get(&OPEN_AT_LOGIN) && settings.get(&CURSOR_MOVEMENT) == CursorMovement::Natural);
        settings.set(&CURSOR_MOVEMENT, &CursorMovement::Instant).unwrap();
        settings.set(&KEEP_IN_MENU_BAR, &false).unwrap();
        settings.set(&KEEP_IN_MENU_BAR, &true).unwrap();
        let again = Settings::open(&place.file());
        assert!(again.get(&CURSOR_MOVEMENT) == CursorMovement::Instant && again.get(&KEEP_IN_MENU_BAR));
        assert_eq!(fs::read_to_string(place.file()).unwrap(), "{\n  \"agent.cursor\": \"instant\",\n  \"general.menuBar\": true\n}\n", "readable");
    }

    #[test]
    fn bad_stored_value_falls_back() {
        let place = Place::with(r#"{"agent.cursor":"sideways","general.menuBar":"no","something.newer":[1]}"#);
        let settings = Settings::open(&place.file());
        assert!(settings.get(&CURSOR_MOVEMENT) == CursorMovement::Natural && settings.get(&KEEP_IN_MENU_BAR));
        settings.set(&OPEN_AT_LOGIN, &true).unwrap();
        assert!(fs::read_to_string(place.file()).unwrap().contains("something.newer"), "what a newer Helios stored is kept");
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let place = Place::with("{\"agent.cursor\": ");
        assert_eq!(Settings::open(&place.file()).get(&CURSOR_MOVEMENT), CursorMovement::Natural);
        assert!(place.0.join("settings.json.broken").exists() && !place.file().exists());
    }

    #[test]
    fn keys_are_checked() {
        let keys = Keys { code: 53, modifiers: 12 };
        assert_eq!(Keys::read(&keys.write()), Some(keys));
        for bad in ["[1]", "[-1,0]", "[70000,0]", "[1,16]", "\"a\""] {
            assert_eq!(Keys::read(&Json::parse(bad.as_bytes()).unwrap()), None, "{bad}");
        }
    }

    #[test]
    fn tells_who_listens() {
        let (place, seen) = (Place::new(), Arc::new(Mutex::new(vec![])));
        let (settings, names) = (Settings::open(&place.file()), seen.clone());
        settings.on_change(move |name| names.lock().unwrap().push(name));
        settings.set(&OPEN_AT_LOGIN, &true).unwrap();
        assert_eq!(*seen.lock().unwrap(), ["general.openAtLogin"]);
    }
}
