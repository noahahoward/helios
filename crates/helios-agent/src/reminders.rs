//! The reminders that are still to come, kept in a small file so that they are not lost when Helios quits.
use helios_core::Json;
use std::path::Path;

/// One that is still to come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// Seconds since 1970.
    pub due: u64,
    pub about: String,
}

const VERSION: i64 = 1;
/// More than anybody sets, and no file fills the memory.
const MOST: usize = 200;
const LONGEST: usize = 2000;

/// A file that is damaged, or that somebody else could have written, counts as empty.
pub fn read(file: &Path) -> Vec<Kept> {
    let json = crate::habits::read_private(file).filter(|json| json.get("version").and_then(Json::as_int) == Some(VERSION));
    let one = |json: &Json| {
        let due = json.get("due").and_then(Json::as_int).and_then(|due| u64::try_from(due).ok())?;
        let about = json.get("about").and_then(Json::as_str).filter(|about| about.len() <= LONGEST)?;
        Some(Kept { due, about: about.into() })
    };
    json.as_ref().and_then(|json| json.get("reminders")?.as_list()).unwrap_or_default().iter().filter_map(one).take(MOST).collect()
}

/// Written whole beside the old one and then put in its place, for the user alone.
pub fn write(file: &Path, all: &[Kept]) -> std::io::Result<()> {
    let line = |one: &Kept| {
        let about: String = one.about.chars().take(LONGEST / 4).collect();
        Json::Object(vec![("due".into(), Json::Int(i64::try_from(one.due).unwrap_or(i64::MAX))), ("about".into(), Json::text(&about))])
    };
    crate::habits::write_private(file, &format!("\"version\":{VERSION},\"reminders\""), all.iter().take(MOST).map(line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn keeps_them_for_the_user_alone_and_survives_a_broken_file() {
        let folder = std::env::temp_dir().join(format!("helios-reminders-{}", std::process::id()));
        let file = folder.join("reminders.json");
        let _ = fs::remove_dir_all(&folder);
        assert_eq!(read(&file), []);
        let all = [Kept { due: 1_800_000_000, about: "call \"Anna\"\nnow".into() }, Kept { due: 1_900_000_000, about: String::new() }];
        write(&file, &all).unwrap();
        assert_eq!(read(&file), all);
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        write(&file, &all[1..]).unwrap();
        assert_eq!(read(&file), all[1..]);
        for broken in ["", "{", "[1,2]", r#"{"version":9,"reminders":[{"due":5,"about":"x"}]}"#] {
            fs::write(&file, broken).unwrap();
            assert_eq!(read(&file), [], "{broken}");
        }
        // One bad entry does not take the others with it.
        fs::write(&file, r#"{"version":1,"reminders":[{"due":-1,"about":"x"},{"about":"y"},{"due":7,"about":"z"}]}"#).unwrap();
        assert_eq!(read(&file), [Kept { due: 7, about: "z".into() }]);
        write(&file, &all).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
        assert_eq!(read(&file), [], "anybody could have written it");
        fs::remove_dir_all(folder).unwrap();
    }
}
