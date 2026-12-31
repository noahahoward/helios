//! Only numbers, durations, yes or no, and fixed words can be logged. So text from the screen or the user cannot get into a log.
use crate::tunables;
use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy)]
pub enum Value {
    Int(i64),
    Took(Duration),
    Flag(bool),
    /// A word that stands in the source code.
    Word(&'static str),
}

static FILE: Mutex<Option<LogFile>> = Mutex::new(None);

/// Until this is called, nothing is written. So tests leave no trace.
pub fn start(folder: &Path) {
    *lock() = Some(LogFile::new(folder, tunables::LOG_FILE_BYTES, tunables::LOG_FILES));
}

pub fn event(name: &'static str, fields: &[(&'static str, Value)]) {
    if let Some(file) = lock().as_mut() {
        file.write(&line(name, fields, SystemTime::now()));
    }
}

fn lock() -> std::sync::MutexGuard<'static, Option<LogFile>> {
    FILE.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn line(name: &str, fields: &[(&'static str, Value)], at: SystemTime) -> String {
    let mut line = format!("{} {name}", utc(at));
    for (key, value) in fields {
        let _ = match value {
            Value::Int(n) => write!(line, " {key}={n}"),
            Value::Took(time) => write!(line, " {key}={:.1}ms", time.as_secs_f64() * 1000.0),
            Value::Flag(flag) => write!(line, " {key}={flag}"),
            Value::Word(word) => write!(line, " {key}={word}"),
        };
    }
    line + "\n"
}

/// The time as it stands in a log.
pub fn now() -> String {
    utc(SystemTime::now())
}

/// 1970-01-01T00:00:00.000Z
fn utc(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (seconds, days) = (since.as_secs() % 86400, (since.as_secs() / 86400) as i64);
    // Days to a date, after Howard Hinnant's "civil_from_days".
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let (day, month) = (day_of_year - (153 * shifted + 2) / 5 + 1, if shifted < 10 { shifted + 3 } else { shifted - 9 });
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", seconds / 3600, seconds / 60 % 60, seconds % 60, since.subsec_millis())
}

/// Never grows beyond a few files: `helios.log` is the current one, `helios.1.log` the one before it, and so on.
struct LogFile {
    folder: PathBuf,
    limit: u64,
    keep: u32,
    open: Option<(File, u64)>,
}

impl LogFile {
    fn new(folder: &Path, limit: u64, keep: u32) -> Self {
        Self { folder: folder.into(), limit, keep, open: None }
    }

    /// A log that cannot be written must not stop the app.
    fn write(&mut self, line: &str) {
        let length = line.len() as u64;
        if self.open.is_none() {
            self.open = self.open_current();
        }
        if self.open.as_ref().is_some_and(|(_, size)| *size > 0 && size + length > self.limit) {
            self.turn();
        }
        if let Some((file, size)) = &mut self.open
            && file.write_all(line.as_bytes()).is_ok()
        {
            *size += length;
        }
    }

    fn path(&self, number: u32) -> PathBuf {
        self.folder.join(if number == 0 { "helios.log".into() } else { format!("helios.{number}.log") })
    }

    fn open_current(&self) -> Option<(File, u64)> {
        crate::paths::private_folder(&self.folder).ok()?;
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(self.path(0)).ok()?;
        let size = file.metadata().ok()?.len();
        Some((file, size))
    }

    fn turn(&mut self) {
        self.open = None;
        let _ = fs::remove_file(self.path(self.keep - 1));
        for number in (0..self.keep - 1).rev() {
            let _ = fs::rename(self.path(number), self.path(number + 1));
        }
        self.open = self.open_current();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_per_event() {
        let fields =
            [("reason", Value::Word("hotkey")), ("took", Value::Took(Duration::from_micros(12_340))), ("parts", Value::Int(8)), ("idle", Value::Flag(true))];
        assert_eq!(line("stop", &fields, UNIX_EPOCH), "1970-01-01T00:00:00.000Z stop reason=hotkey took=12.3ms parts=8 idle=true\n");
    }

    #[test]
    fn dates_are_right() {
        for (seconds, text) in
            [(951_782_400, "2000-02-29T00:00:00.000Z"), (1_798_675_199, "2026-12-30T23:59:59.000Z"), (4_107_542_400, "2100-03-01T00:00:00.000Z")]
        {
            assert_eq!(utc(UNIX_EPOCH + Duration::from_secs(seconds)), text);
        }
    }

    #[test]
    fn keeps_five_files_and_drops_the_oldest() {
        let folder = std::env::temp_dir().join(crate::id::TaskId::new().0);
        let mut file = LogFile::new(&folder, 100, 5);
        for n in 0..70 {
            file.write(&format!("line {n:03}\n")); // 9 bytes each, 11 per file
        }
        let mut names: Vec<_> = fs::read_dir(&folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["helios.1.log", "helios.2.log", "helios.3.log", "helios.4.log", "helios.log"]);
        let texts: Vec<_> = names.iter().map(|name| fs::read_to_string(folder.join(name)).unwrap()).collect();
        assert!(texts.iter().all(|text| text.len() <= 100));
        assert!(texts[4].ends_with("line 069\n"), "the newest line is in the current file");
        assert!(!texts.concat().contains("line 000"));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(folder.join("helios.log")).unwrap().permissions()) & 0o777, 0o600);
        fs::remove_dir_all(folder).unwrap();
    }
}
