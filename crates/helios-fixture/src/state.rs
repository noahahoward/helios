//! Everything a test may ask about the practice app, as it really is, and how it gets into a file.
use helios_core::Json;
use std::{fs, io, path::Path};

/// Left, top, width and height, in points from the top left of the main display, as Helios counts.
pub type Frame = [f64; 4];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    /// The window stands and every control works.
    pub ready: bool,
    pub pid: u32,
    /// The app has the keyboard.
    pub front: bool,
    pub window: Frame,
    pub tab: String,
    pub name: String,
    pub email: String,
    pub notes: String,
    /// Never what was typed there.
    pub password_length: usize,
    pub search: String,
    pub subscribe: bool,
    /// S, M, L or nothing.
    pub size: String,
    pub color: String,
    pub volume: f64,
    /// The selected row of the long list, counted from 1.
    pub row: Option<i64>,
    pub items: Vec<String>,
    pub item: Option<String>,
    pub shell: String,
    pub serial: String,
    pub code: String,
    pub sheet: bool,
    pub popover: bool,
    /// A menu that `--show` has opened.
    pub menu: bool,
    /// What the button of `--morph` says now, and what it said when it was pressed.
    pub morph: Option<String>,
    pub morph_pressed: Option<String>,
    pub locked_enabled: bool,
    pub presses: Presses,
    /// The circle that was hit last, and where all of them are. Empty while the drawing is not shown.
    pub circle: Option<String>,
    pub circles: Vec<(String, Frame)>,
    /// The other windows of `--windows`.
    pub settings_open: bool,
    pub palette_open: bool,
}

/// How often each command was given.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Presses {
    pub save: i64,
    pub locked: i64,
    pub send: i64,
    pub delete_all: i64,
    pub icon: i64,
    pub popover_done: i64,
    pub export: i64,
    pub stamp: i64,
    /// In the settings window: Apply, and a button named like the one of the main window.
    pub apply: i64,
    pub settings_delete_all: i64,
    /// In the palette.
    pub swatch: i64,
}

fn frame(frame: Frame) -> Json {
    Json::List(frame.map(Json::Double).to_vec())
}
fn maybe(text: &Option<String>) -> Json {
    text.as_ref().map_or(Json::Null, Json::text)
}
fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(members.map(|(name, value)| (name.to_string(), value)).to_vec())
}

impl State {
    pub fn json(&self) -> Json {
        let presses = &self.presses;
        object([
            ("ready", Json::Bool(self.ready)),
            ("pid", Json::Int(self.pid.into())),
            ("front", Json::Bool(self.front)),
            ("window", frame(self.window)),
            ("tab", Json::text(&self.tab)),
            ("name", Json::text(&self.name)),
            ("email", Json::text(&self.email)),
            ("notes", Json::text(&self.notes)),
            ("password_length", Json::Int(self.password_length as i64)),
            ("search", Json::text(&self.search)),
            ("subscribe", Json::Bool(self.subscribe)),
            ("size", Json::text(&self.size)),
            ("color", Json::text(&self.color)),
            ("volume", Json::Double(self.volume)),
            ("row", self.row.map_or(Json::Null, Json::Int)),
            ("items", Json::List(self.items.iter().map(Json::text).collect())),
            ("item", maybe(&self.item)),
            ("shell", Json::text(&self.shell)),
            ("serial", Json::text(&self.serial)),
            ("code", Json::text(&self.code)),
            ("sheet", Json::Bool(self.sheet)),
            ("popover", Json::Bool(self.popover)),
            ("menu", Json::Bool(self.menu)),
            ("morph", maybe(&self.morph)),
            ("morph_pressed", maybe(&self.morph_pressed)),
            ("locked_enabled", Json::Bool(self.locked_enabled)),
            (
                "presses",
                object([
                    ("save", Json::Int(presses.save)),
                    ("locked", Json::Int(presses.locked)),
                    ("send", Json::Int(presses.send)),
                    ("delete_all", Json::Int(presses.delete_all)),
                    ("icon", Json::Int(presses.icon)),
                    ("popover_done", Json::Int(presses.popover_done)),
                    ("export", Json::Int(presses.export)),
                    ("stamp", Json::Int(presses.stamp)),
                    ("apply", Json::Int(presses.apply)),
                    ("settings_delete_all", Json::Int(presses.settings_delete_all)),
                    ("swatch", Json::Int(presses.swatch)),
                ]),
            ),
            ("settings_open", Json::Bool(self.settings_open)),
            ("palette_open", Json::Bool(self.palette_open)),
            ("circle", maybe(&self.circle)),
            ("circles", Json::Object(self.circles.iter().map(|(name, place)| (name.clone(), frame(*place))).collect())),
        ])
    }

    /// In one step: whoever reads the file sees the old state or the new one, never half of it.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let mut new = file.as_os_str().to_owned();
        new.push(".new");
        fs::write(&new, format!("{}\n", self.json()))?;
        fs::rename(new, file)
    }
}

/// The same seed gives the same number on every computer.
fn shuffled(seed: u64) -> u64 {
    let mixed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
}
pub fn serial(seed: u64) -> String {
    let number = shuffled(seed);
    format!("HX-{:04}-{:04}", number % 10_000, number / 10_000 % 10_000)
}
/// What the sheet says after Save.
pub fn code(seed: u64) -> String {
    format!("{:06}", shuffled(!seed) % 1_000_000)
}

/// What dropping does in a list: `to` is the row it lands above, counted before anything moved.
pub fn move_item(items: &mut Vec<String>, from: usize, to: usize) {
    if from < items.len() && to <= items.len() {
        let item = items.remove(from);
        items.insert(if to > from { to - 1 } else { to }, item);
    }
}

pub const RADIUS: f64 = 35.0;
/// The middle of each circle, from the top left of the drawing.
pub fn circles(seed: u64) -> [(&'static str, f64, f64); 4] {
    let first = (seed % 4) as usize;
    let places = [(80.0, 80.0), (240.0, 110.0), (110.0, 230.0), (300.0, 260.0)];
    let mut number = 0;
    ["red", "green", "blue", "yellow"].map(|name| {
        let (x, y) = places[(first + number) % 4];
        number += 1;
        (name, x, y)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_can_be_read_again() {
        let folder = std::env::temp_dir().join(format!("helios-fixture-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("state.json");
        let state = State {
            ready: true,
            name: "Ada \"Countess\" Lovelace".into(),
            notes: "milk\nbread € 🙂".into(),
            password_length: 7,
            volume: 62.5,
            row: Some(137),
            items: vec!["Item 1".into(), "Item 3 copy".into()],
            morph: Some("Pay €30".into()),
            presses: Presses { save: 2, settings_delete_all: 1, ..Presses::default() },
            settings_open: true,
            circles: vec![("red".into(), [1.0, 2.0, 70.0, 70.0])],
            ..State::default()
        };
        State::default().save(&file).unwrap();
        state.save(&file).unwrap();
        let read = Json::parse(&fs::read(&file).unwrap());
        let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().map(|entry| entry.file_name()).collect();
        fs::remove_dir_all(&folder).unwrap();
        let read = read.unwrap();
        assert_eq!(read, state.json());
        assert_eq!(left, ["state.json"], "nothing half made stays behind");
        assert_eq!(read.get("notes").and_then(Json::as_str), Some("milk\nbread € 🙂"));
        assert_eq!(read.get("row").and_then(Json::as_int), Some(137));
        assert_eq!(read.get("item"), Some(&Json::Null));
        assert_eq!(read.get("presses").and_then(|presses| presses.get("save")).and_then(Json::as_int), Some(2));
        assert_eq!(read.get("settings_open"), Some(&Json::Bool(true)));
        assert_eq!(read.get("palette_open"), Some(&Json::Bool(false)));
        assert_eq!(read.get("presses").and_then(|presses| presses.get("settings_delete_all")).and_then(Json::as_int), Some(1));
        assert_eq!(read.get("circles").and_then(|circles| circles.get("red")).and_then(Json::as_list).map(<[Json]>::len), Some(4));
    }

    #[test]
    fn items_move() {
        let moved = |from, to| {
            let mut items: Vec<_> = ["1", "2", "3"].map(String::from).into();
            move_item(&mut items, from, to);
            items.concat()
        };
        assert_eq!([moved(2, 0), moved(0, 3), moved(1, 1), moved(1, 2), moved(3, 0), moved(0, 4)], ["312", "231", "123", "123", "123", "123"]);
    }

    #[test]
    fn seed_decides() {
        assert_eq!((serial(7), code(7)), (serial(7), code(7)));
        assert!(serial(7) != serial(8) && code(7) != code(8) && code(7) != serial(7));
        for seed in 0..50 {
            assert_eq!((serial(seed).len(), code(seed).len()), (12, 6));
        }
        assert_ne!(circles(0)[0], circles(1)[0]);
    }
}
