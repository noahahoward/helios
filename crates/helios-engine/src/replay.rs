//! For trials, and never in a finished build: with `HELIOS_REPLAY=<folder>`, a request that was made before gets the answer it got then, and the model is not
//! loaded before the first request that is not in the folder. Requests are the same if they are byte for byte the same after what changes every time has been
//! made equal: the marks around text that is not from the user, the time of the question, the slot of the engine and the number of the trial's process.
//! Pictures are part of the request, so one dot of another colour is another request.
use crate::chat::Answer;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
};

/// One folder of answers.
pub struct Replay {
    folder: PathBuf,
    replayed: AtomicU64,
    fresh: AtomicU64,
}

impl Replay {
    /// None if the folder lies in a repository: what is kept may show what was on the screen, and must never be committed.
    pub fn at(folder: &Path) -> Option<Arc<Self>> {
        let folder = std::path::absolute(folder).ok()?;
        let there = folder.ancestors().find_map(|part| part.canonicalize().ok())?;
        if there.ancestors().any(|part| part.join(".git").exists()) {
            eprintln!("HELIOS_REPLAY is not used: {} lies in a repository", folder.display());
            return None;
        }
        helios_core::paths::private_folder(&folder).ok()?;
        Some(Arc::new(Self { folder, replayed: AtomicU64::new(0), fresh: AtomicU64::new(0) }))
    }

    /// The folder of `HELIOS_REPLAY`, one for the whole program, so that all models count together.
    pub fn from_env() -> Option<Arc<Self>> {
        static ONE: OnceLock<Option<Arc<Replay>>> = OnceLock::new();
        ONE.get_or_init(|| std::env::var_os("HELIOS_REPLAY").and_then(|folder| Self::at(Path::new(&folder)))).clone()
    }

    /// How many answers came from the folder, and how many from the model.
    pub fn counts(&self) -> (u64, u64) {
        (self.replayed.load(SeqCst), self.fresh.load(SeqCst))
    }

    /// The kept answer of this model to this request.
    pub(crate) fn find(&self, model: &str, body: &str) -> Option<Answer> {
        let mut marks = vec![];
        let request = format!("{model}\n{}", plain(body, &mut marks));
        let file = self.folder.join(name(&request));
        // The whole request is compared, because the name of the file is only a short sum of it.
        if fs::read(file.with_extension("request")).ok()? != request.as_bytes() {
            return None;
        }
        let answer = fs::read_to_string(file.with_extension("answer")).ok()?;
        let (end, text) = answer.split_once('\n')?;
        let mut text = text.to_string();
        // From the last one down, because the place of the first is a beginning of that of the eleventh.
        for (number, mark) in marks.iter().enumerate().rev() {
            text = text.replace(&place(number), mark);
        }
        self.replayed.fetch_add(1, SeqCst);
        Some(Answer { text, is_cut_off: end == "cut" })
    }

    /// An answer that has come from the model.
    pub(crate) fn keep(&self, model: &str, body: &str, answer: &Answer) {
        self.fresh.fetch_add(1, SeqCst);
        let mut marks = vec![];
        let request = format!("{model}\n{}", plain(body, &mut marks));
        let file = self.folder.join(name(&request));
        let mut text = answer.text.clone();
        for (number, mark) in marks.iter().enumerate() {
            text = text.replace(mark, &place(number));
        }
        let end = if answer.is_cut_off { "cut" } else { "whole" };
        // The answer last: without it the request counts as not kept.
        _ = fs::remove_file(file.with_extension("answer"));
        _ = fs::write(file.with_extension("request"), request).and_then(|()| fs::write(file.with_extension("answer"), format!("{end}\n{text}")));
    }
}

/// FNV-1a, which gives the same number in every build.
fn name(request: &str) -> String {
    let sum = request.bytes().fold(0xcbf2_9ce4_8422_2325u64, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{sum:016x}")
}

fn place(number: usize) -> String {
    format!("task_#{number}#")
}

/// The request with everything equal that changes from one run to the next. The marks are numbered as they come, and noted.
fn plain(body: &str, marks: &mut Vec<String>) -> String {
    let (mut plain, mut rest) = (String::with_capacity(body.len()), body);
    const STARTS: [&str; 4] = ["task_", "It is ", "\"id_slot\":", "helios-trial-"];
    while let Some((at, start)) = STARTS.iter().filter_map(|start| rest.find(start).map(|at| (at, *start))).min() {
        plain += &rest[..at + start.len()];
        rest = &rest[at + start.len()..];
        let digits = || rest.bytes().take_while(u8::is_ascii_digit).count();
        let (skip, instead) = match start {
            "task_" => {
                let length = rest.bytes().take_while(|byte| matches!(byte, b'a'..=b'z' | b'2'..=b'7')).count();
                if length != 12 {
                    continue;
                }
                let mark = format!("task_{}", &rest[..12]);
                let number = marks.iter().position(|one| *one == mark).unwrap_or_else(|| {
                    marks.push(mark);
                    marks.len() - 1
                });
                // Without the "task_" that stands there already.
                (12, place(number)["task_".len()..].to_string())
            }
            "It is " => match time(rest) {
                Some(length) => (length, "#".into()),
                None => continue,
            },
            _ => match digits() {
                0 => continue,
                length => (length, "#".into()),
            },
        };
        plain += &instead;
        rest = &rest[skip..];
    }
    plain + rest
}

/// How long the time is that `text` begins with, as Helios says it: "Sunday, 1 March 2026, 09:05".
fn time(text: &str) -> Option<usize> {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let day = DAYS.iter().find(|day| text.starts_with(**day))?;
    let mut rest = text[day.len()..].strip_prefix(", ")?;
    let mut skip = |is: fn(char) -> bool, then: &str| {
        let length = rest.find(|sign| !is(sign))?;
        rest = rest[length..].strip_prefix(then).filter(|_| length > 0)?;
        Some(())
    };
    skip(|sign| sign.is_ascii_digit(), " ")?;
    skip(|sign| sign.is_ascii_alphabetic(), " ")?;
    skip(|sign| sign.is_ascii_digit(), ", ")?;
    skip(|sign| sign.is_ascii_digit(), ":")?;
    let minutes = rest.bytes().take_while(u8::is_ascii_digit).count();
    (minutes == 2).then(|| text.len() - rest.len() + minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changes_every_time_is_made_equal() {
        let body = |mark: &str, other: &str, slot: u8, process: u32, time: &str| {
            format!(
                r#"{{"id_slot":{slot},"text":"It is {time}.\n[{mark} begins] file:///tmp/helios-trial-{process}-7/a [{other} ends] [{mark} ends] playing 1:20"}}"#
            )
        };
        let mut marks = vec![];
        let one = plain(&body("task_abcdefgh2345", "task_zzzzzzzz7777", 0, 41, "Sunday, 1 March 2026, 09:05"), &mut marks);
        assert_eq!(marks, ["task_abcdefgh2345", "task_zzzzzzzz7777"]);
        let two = plain(&body("task_qqqqqqqq2222", "task_aaaaaaaa3333", 1, 9999, "Friday, 12 November 2027, 23:59"), &mut vec![]);
        assert_eq!(one, two);
        assert!(one.contains("playing 1:20") && one.contains("helios-trial-#-7") && one.contains("[task_#0# ends]"), "{one}");
        // One mark twice is not two marks, and what only looks a little like one of these stays.
        assert_ne!(one, plain(&body("task_abcdefgh2345", "task_abcdefgh2345", 0, 41, "Sunday, 1 March 2026, 09:05"), &mut vec![]));
        for stays in ["It is over.", "It is Sunday, and late", "task_force", "task_abcdefgh234567", "playing 1:21"] {
            assert_eq!(plain(stays, &mut vec![]), stays);
        }
    }
}
