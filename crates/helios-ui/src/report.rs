//! The report for a bug: a plain text the user reads first and then saves where they like. It holds no requests, no answers,
//! no names, nothing the user typed and no path of the home folder. Everything in it is chosen here, piece by piece.
use helios_agent::history::Entry;
use helios_core::{
    Settings,
    settings::{self, Key, Stored},
};
use helios_voice::SPOKEN_REPLIES;
use std::{fs, path::Path};

const LOG_LINES: usize = 200;
const TASKS: usize = 20;
/// As many as `helios-core` keeps.
const LOG_FILES: u32 = 5;

/// What the report is made of.
pub struct Sources<'a> {
    /// Lines about this computer, such as the version of its system.
    pub about: &'a [String],
    pub memory: u64,
    pub settings: &'a Settings,
    /// The folder of the logs. Only `helios.log` and those before it are read, never the conversations beside them.
    pub logs: Option<&'a Path>,
    /// The newest first.
    pub tasks: &'a [&'a Entry],
}

pub fn report(from: &Sources) -> String {
    let mut lines = vec![format!("Helios {}", env!("CARGO_PKG_VERSION"))];
    lines.extend(from.about.iter().cloned());
    lines.push(format!("Memory {} GB", from.memory >> 30));
    lines.push("\nSettings".into());
    chosen(from.settings, &mut lines);
    lines.push(format!("\nHow the last {TASKS} tasks ended"));
    lines.extend(from.tasks.iter().take(TASKS).map(|task| {
        let line = format!("{} {}  {}  {:.1} s  {}", task.when.day, task.when.time, task.outcome.word(), task.took_ms as f64 / 1000.0, task.code);
        line.trim_end().to_string()
    }));
    lines.push("\nLog".into());
    lines.extend(from.logs.map(log).unwrap_or_default());
    let text = lines.join("\n") + "\n";
    // Nothing above should name it. If something ever does, it does not get through.
    match std::env::home_dir().and_then(|home| home.into_os_string().into_string().ok()).filter(|home| home.len() > 1) {
        Some(home) => text.replace(&home, "~"),
        None => text,
    }
}

fn add<T: Stored>(settings: &Settings, keys: &[&Key<T>], lines: &mut Vec<String>) {
    lines.extend(keys.iter().map(|key| format!("{} = {}", key.name, settings.get(key).write())));
}

/// Only switches, choices and shortcuts. Nothing in words of the user: a setting that is not named here is left out.
fn chosen(settings: &Settings, lines: &mut Vec<String>) {
    use settings::*;
    add(
        settings,
        &[
            &OPEN_AT_LOGIN,
            &KEEP_IN_MENU_BAR,
            &HOT_CORNERS,
            &VOICE_CORNER,
            &PUSH_TO_TALK,
            &FULL_ACCESS,
            &KNOWS_HELIOS,
            &SAVE_ACTIONS,
            &KEEP_TALKS,
            &AUTO_UPDATE,
            &UPDATE_ASKED,
            &FULL_AUTONOMY,
            &ASKS_ALWAYS,
            &POINTER_GOES_ALONG,
            &FILLS_LOGINS,
        ],
        lines,
    );
    add(settings, &[&SHORTCUT_OPENS], lines);
    add(settings, &[&USER_ANSWERS], lines);
    add(settings, &[&CURSOR_MOVEMENT], lines);
    add(settings, &[&KEEP_HISTORY], lines);
    add(settings, &[&SPOKEN_REPLIES], lines);
    add(settings, &[&crate::keys::SUMMON, &crate::keys::PAUSE, &crate::keys::STOP], lines);
}

/// The last lines of Helios' own log, the oldest first. The log takes only numbers and words from the source code.
fn log(folder: &Path) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for number in 0..LOG_FILES {
        let name = if number == 0 { "helios.log".into() } else { format!("helios.{number}.log") };
        let Ok(text) = fs::read_to_string(folder.join(name)) else { continue };
        let mut older: Vec<String> = text.lines().map(Into::into).collect();
        older.append(&mut lines);
        lines = older;
        if lines.len() >= LOG_LINES {
            break;
        }
    }
    lines.split_off(lines.len().saturating_sub(LOG_LINES))
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_agent::history::{Outcome, When};
    use helios_core::id::TaskId;

    #[test]
    fn holds_nothing_the_user_typed_and_no_names() {
        let folder = std::env::temp_dir().join(TaskId::new().0);
        let settings = Settings::open(&folder.join("settings.json"));
        let secret = "xylophone";
        for key in [&settings::USER_NAME, &settings::USER_NOTES, &settings::USER_INSTRUCTIONS, &settings::VOICE_LANGUAGES] {
            settings.set(key, &secret.to_string()).unwrap();
        }
        for name in ["outside.model.name", "outside.model.address", "outside.search.address", "models.main", "models.thinking"] {
            let name: &'static str = name;
            settings.set(&Key { name, fallback: String::new }, &secret.to_string()).unwrap();
        }
        let logs = folder.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let home = std::env::home_dir().unwrap().join(secret);
        fs::write(logs.join("talks.txt"), format!("user: {secret}")).unwrap();
        fs::write(logs.join("update.log"), format!("{secret} {}", home.display())).unwrap();
        fs::write(logs.join("helios.log"), "2027-01-15T09:05:00.000Z stop reason=hotkey\n").unwrap();
        let task = Entry {
            when: When { at: 1, day: "2027-01-15".into(), time: "09:05".into() },
            request: format!("open {secret}.pdf"),
            answer: format!("{secret} is open in {}", home.display()),
            app: secret.into(),
            outcome: Outcome::Failed,
            code: "stuck".into(),
            took_ms: 12_340,
            ..Entry::default()
        };
        let about = ["macOS 27.3".to_string(), "Model Mac16,1".to_string()];
        let text = report(&Sources { about: &about, memory: 64 << 30, settings: &settings, logs: Some(&logs), tasks: &[&task] });
        fs::remove_dir_all(folder).unwrap();
        assert!(!text.contains(secret), "{text}");
        assert!(!text.contains(std::env::home_dir().unwrap().to_str().unwrap()), "{text}");
        for part in [
            concat!("Helios ", env!("CARGO_PKG_VERSION")),
            "macOS 27.3\nModel Mac16,1\nMemory 64 GB",
            "general.menuBar = true",
            "history.keep = \"30\"",
            "2027-01-15 09:05  failed  12.3 s  stuck",
            "stop reason=hotkey",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
    }

    #[test]
    fn takes_the_last_lines_of_the_log_across_its_files() {
        let folder = std::env::temp_dir().join(TaskId::new().0);
        fs::create_dir_all(&folder).unwrap();
        let lines = |from: u32, to: u32| (from..to).map(|n| format!("line {n}\n")).collect::<String>();
        fs::write(folder.join("helios.1.log"), lines(0, 150)).unwrap();
        fs::write(folder.join("helios.log"), lines(150, 250)).unwrap();
        let taken = log(&folder);
        fs::remove_dir_all(folder).unwrap();
        assert_eq!((taken.len(), taken[0].as_str(), taken[199].as_str()), (200, "line 50", "line 249"));
    }
}
