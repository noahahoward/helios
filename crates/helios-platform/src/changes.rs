//! Changing the user's files: new names, another folder, a new text. Everything here only plans and checks names, the system
//! crate carries it out. Only files that were found go in, and nothing is ever written over.
use crate::{
    Moment,
    files::{File, Place},
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The longest name the disk takes, in bytes.
pub const LONGEST_NAME: usize = 255;
/// The most a new text file may hold, in bytes.
pub const MOST_TEXT: usize = 1_000_000;

/// One file, where it is and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub from: PathBuf,
    pub to: PathBuf,
    /// The file that is meant, as `File::which` says it.
    pub which: (u64, u64),
}

/// What will be done, to show the user before and to take back after.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub steps: Vec<Step>,
}
impl Plan {
    /// The way back.
    pub fn reversed(&self) -> Plan {
        let back = |step: &Step| Step { from: step.to.clone(), to: step.from.clone(), which: step.which };
        Plan { steps: self.steps.iter().rev().map(back).collect() }
    }
    /// A line for each file: old name -> new name, or the name and the folder it goes to.
    pub fn lines(&self) -> Vec<String> {
        let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let line = |step: &Step| match step.to.parent() {
            Some(folder) if Some(folder) != step.from.parent() => format!("{} -> the folder {}", name(&step.from), name(folder)),
            _ => format!("{} -> {}", name(&step.from), name(&step.to)),
        };
        self.steps.iter().map(line).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Small,
    Capital,
    /// The first letter of each word is a capital one.
    Words,
}

/// How files are to be named. The ending always stays as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rename {
    /// The new name without its ending. `{n}` counts from `first` (`{nnn}` with zeros in front), `{name}` is the old name,
    /// `{date}` the day the file was made.
    Pattern {
        pattern: String,
        first: u32,
    },
    /// One word by another, whatever its capital letters. Only where no other letter stands next to it.
    Replace {
        word: String,
        with: String,
    },
    Case(Case),
}

/// Why something was not planned or not done. In words for the user and the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotDone {
    /// There is nothing to change.
    Nothing,
    /// Two files would get this name, or a file was named twice.
    Twice(String),
    BadName(String, &'static str),
    /// Something else has this name already.
    Taken(String),
    /// The pattern has something between braces that means nothing.
    UnknownMark(String),
    /// The folder is not one of the user's, or lies inside of what is to be moved.
    BadFolder(String),
    TooMuch,
    NotText,
    /// A page that could do something by itself, with what of it is not allowed.
    ActivePage(String),
    /// This file is not the one that was found any more.
    Changed(String),
    /// It would have to go to another disk. That is not one step, so it is not done.
    OtherDisk(String),
    /// What the system said no to. Everything is as before.
    Failed(String),
    /// A step failed and not everything could be put back. Each line says where a file is now.
    Stranded(Vec<String>),
}
impl std::fmt::Display for NotDone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotDone::Nothing => f.write_str("there is nothing to change"),
            NotDone::Twice(name) => write!(f, "two files would be \"{name}\""),
            NotDone::BadName(name, why) => write!(f, "\"{name}\" cannot be a name: {why}"),
            NotDone::Taken(name) => write!(f, "there is a \"{name}\" already"),
            NotDone::UnknownMark(mark) => write!(f, "\"{mark}\" means nothing in a pattern, only {{n}}, {{name}} and {{date}} do"),
            NotDone::BadFolder(name) => write!(f, "\"{name}\" is not a folder that this can go into"),
            NotDone::TooMuch => f.write_str("that is more text than one file may hold"),
            NotDone::NotText => f.write_str("that is not a text"),
            NotDone::ActivePage(what) => write!(f, "only a plain page is written, one without {what}. Addresses may stand in <a href> and in the text"),
            NotDone::Changed(name) => write!(f, "\"{name}\" has changed since it was found"),
            NotDone::OtherDisk(name) => write!(f, "\"{name}\" would have to go to another disk"),
            NotDone::Failed(why) => write!(f, "it did not work, and nothing was changed: {why}"),
            NotDone::Stranded(left) => write!(f, "it did not work, and not everything could be put back: {}", left.join("; ")),
        }
    }
}

/// Why this cannot be the name of a file. None if it can.
pub fn name_problem(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("it is empty")
    } else if name.starts_with('.') {
        Some("a dot in front would hide the file")
    } else if name.contains(['/', ':', '\\']) {
        Some("it has a slash or a colon")
    } else if name.chars().any(|sign| sign.is_control() || matches!(sign, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        Some("it has signs that cannot be seen")
    } else if name.len() > LONGEST_NAME {
        Some("it is too long")
    } else {
        None
    }
}

/// The name and its ending with the dot. A folder has none.
fn parts(name: &str, is_folder: bool) -> (&str, &str) {
    let dot = |name: &str| name.rfind('.').filter(|&at| at > 0);
    let Some(mut at) = dot(name).filter(|_| !is_folder) else { return (name, "") };
    if let Some(before) = dot(&name[..at]).filter(|&before| name[before..at].eq_ignore_ascii_case(".tar")) {
        at = before;
    }
    name.split_at(at)
}

/// Compares names as people count: "2" before "10".
fn counted(one: &str, two: &str) -> std::cmp::Ordering {
    let key = |name: &str| {
        let mut parts: Vec<(String, u128)> = vec![];
        let mut chars = name.chars().flat_map(char::to_lowercase).peekable();
        while chars.peek().is_some() {
            let mut letters = String::new();
            while let Some(sign) = chars.next_if(|sign| !sign.is_ascii_digit()) {
                letters.push(sign);
            }
            let mut number = 0u128;
            while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                number = number.saturating_mul(10).saturating_add(u128::from(digit) - u128::from('0'));
            }
            parts.push((letters, number));
        }
        parts
    };
    key(one).cmp(&key(two)).then_with(|| one.cmp(two))
}

fn filled(pattern: &str, number: u32, name: &str, made: Moment) -> std::result::Result<String, NotDone> {
    let mut all = String::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        all.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { return Err(NotDone::UnknownMark(rest[open..].into())) };
        match &after[..close] {
            "name" => all.push_str(name),
            "date" => all.push_str(&format!("{:04}-{:02}-{:02}", made.year, made.month, made.day)),
            mark if !mark.is_empty() && mark.len() <= 9 && mark.bytes().all(|letter| letter == b'n') => {
                all.push_str(&format!("{number:0width$}", width = mark.len()))
            }
            mark => return Err(NotDone::UnknownMark(format!("{{{mark}}}"))),
        }
        rest = &after[close + 1..];
    }
    all.push_str(rest);
    Ok(all)
}

fn replaced(name: &str, word: &str, with: &str) -> String {
    let same = |one: char, two: char| one.to_lowercase().eq(two.to_lowercase());
    let name: Vec<char> = name.chars().collect();
    let word: Vec<char> = word.chars().collect();
    let is_letter = |at: Option<&char>| at.is_some_and(|sign| sign.is_alphabetic());
    let (mut all, mut at) = (String::new(), 0);
    while at < name.len() {
        let end = at + word.len();
        let fits = !word.is_empty() && end <= name.len() && name[at..end].iter().zip(&word).all(|(&one, &two)| same(one, two));
        // A word that begins or ends with something else than a letter needs no room on that side.
        let alone = fits
            && !(word[0].is_alphabetic() && is_letter(at.checked_sub(1).map(|before| &name[before])))
            && !(word[word.len() - 1].is_alphabetic() && is_letter(name.get(end)));
        if alone {
            all.push_str(with);
            at = end;
        } else {
            all.push(name[at]);
            at += 1;
        }
    }
    all
}

fn cased(name: &str, case: Case) -> String {
    match case {
        Case::Small => name.to_lowercase(),
        Case::Capital => name.to_uppercase(),
        Case::Words => {
            let mut begins = true;
            let mut all = String::new();
            for sign in name.chars() {
                if begins {
                    all.extend(sign.to_uppercase());
                } else {
                    all.extend(sign.to_lowercase());
                }
                begins = !(sign.is_alphanumeric() || matches!(sign, '\'' | '’'));
            }
            all
        }
    }
}

/// Every new name has to be free, unless the one who has it gets another name in the same go.
fn checked(steps: Vec<Step>, is_taken: &dyn Fn(&Path) -> bool) -> std::result::Result<Plan, NotDone> {
    // The disk does not tell capital letters from small ones.
    let key = |path: &Path| path.to_string_lossy().to_lowercase();
    let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let steps: Vec<_> = steps.into_iter().filter(|step| step.from != step.to).collect();
    let moving: HashSet<_> = steps.iter().map(|step| key(&step.from)).collect();
    let mut goals = HashSet::new();
    for step in &steps {
        if !goals.insert(key(&step.to)) {
            return Err(NotDone::Twice(name(&step.to)));
        }
        if !moving.contains(&key(&step.to)) && is_taken(&step.to) {
            return Err(NotDone::Taken(name(&step.to)));
        }
    }
    if steps.is_empty() { Err(NotDone::Nothing) } else { Ok(Plan { steps }) }
}

fn each_once(files: &[File]) -> std::result::Result<(), NotDone> {
    let mut seen = HashSet::new();
    files.iter().find(|file| !seen.insert(file.which)).map_or(Ok(()), |file| Err(NotDone::Twice(file.name())))
}

/// New names for these files, each in its own folder. Numbers are given in the order of the old names. `moment` says the day
/// of a time, `is_taken` whether something is at a path.
pub fn plan_rename(
    files: &[File],
    how: &Rename,
    moment: &dyn Fn(SystemTime) -> Moment,
    is_taken: &dyn Fn(&Path) -> bool,
) -> std::result::Result<Plan, NotDone> {
    each_once(files)?;
    let mut ordered: Vec<&File> = files.iter().collect();
    ordered.sort_by(|one, two| counted(&one.name(), &two.name()));
    let mut steps = vec![];
    for (place, file) in ordered.into_iter().enumerate() {
        let name = file.name();
        let (stem, ending) = parts(&name, file.is_folder);
        let new = match how {
            Rename::Pattern { pattern, first } => filled(pattern, first.saturating_add(u32::try_from(place).unwrap_or(u32::MAX)), stem, moment(file.made))?,
            Rename::Replace { word, with } => replaced(stem, word, with),
            Rename::Case(case) => cased(stem, *case),
        };
        // An empty name would leave only the ending, which hides the file.
        let new_name = format!("{new}{ending}");
        if new_name != name
            && let Some(why) = name_problem(if new.trim().is_empty() { &new } else { &new_name })
        {
            return Err(NotDone::BadName(new_name, why));
        }
        steps.push(Step { from: file.path.clone(), to: file.path.with_file_name(new_name), which: file.which });
    }
    checked(steps, is_taken)
}

/// These files into that folder, with their names.
pub fn plan_into(files: &[File], folder: &Path, is_taken: &dyn Fn(&Path) -> bool) -> std::result::Result<Plan, NotDone> {
    each_once(files)?;
    let mut steps = vec![];
    for file in files {
        if folder.starts_with(&file.path) {
            return Err(NotDone::BadFolder(folder.file_name().unwrap_or_default().to_string_lossy().into_owned()));
        }
        steps.push(Step { from: file.path.clone(), to: folder.join(file.name()), which: file.which });
    }
    checked(steps, is_taken)
}

/// What a new text file can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    Txt,
    Md,
    Html,
    Csv,
    /// Music. It is no text, so only `write_music` makes one.
    Midi,
}
impl TextKind {
    pub fn ending(self) -> &'static str {
        match self {
            TextKind::Txt => "txt",
            TextKind::Md => "md",
            TextKind::Html => "html",
            TextKind::Csv => "csv",
            TextKind::Midi => "mid",
        }
    }
}

/// The names to try for a new file, one after the other: "a.txt", "a 2.txt" and so on. The ending is added if it is missing.
pub fn new_names(name: &str, kind: TextKind) -> std::result::Result<impl Iterator<Item = String>, NotDone> {
    let ending = kind.ending();
    let name = name.trim();
    let stem = match name.rsplit_once('.') {
        Some((stem, last)) if last.eq_ignore_ascii_case(ending) => stem.trim_end(),
        _ => name,
    }
    .to_string();
    let full = format!("{stem}.{ending}");
    if let Some(why) = name_problem(if stem.is_empty() { &stem } else { &full }) {
        return Err(NotDone::BadName(full, why));
    }
    let numbered = move |number: u32| if number == 1 { full.clone() } else { format!("{stem} {number}.{ending}") };
    Ok((1..1000).map(numbered).filter(|name| name.len() <= LONGEST_NAME))
}

/// Elements that run, load, send or lead elsewhere. `svg` and `math` have rules of their own for all of that.
const NOT_IN_A_PAGE: [&str; 13] = ["script", "iframe", "frame", "frameset", "object", "embed", "applet", "portal", "link", "base", "form", "svg", "math"];

/// Whether a value or a style names an address that would be fetched or run.
fn leads_away(value: &str) -> bool {
    ["http:", "https:", "//", "javascript:", "vbscript:"].iter().any(|part| value.contains(part))
}

/// The attributes of the tag that goes on here, with their values, read the way a browser reads them.
fn attributes(mut rest: &str) -> Vec<(&str, &str)> {
    let space = |sign: char| sign.is_ascii_whitespace();
    let mut all = vec![];
    loop {
        rest = rest.trim_start_matches(|sign| space(sign) || sign == '/');
        let Some(first) = rest.chars().next().filter(|&sign| sign != '>') else { return all };
        // The first sign belongs to the name whatever it is, also a "=".
        let after = &rest[first.len_utf8()..];
        let end = after.find(|sign| space(sign) || matches!(sign, '/' | '>' | '=')).map_or(rest.len(), |at| at + first.len_utf8());
        let (name, after) = rest.split_at(end);
        rest = after.trim_start_matches(space);
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start_matches(space);
            (value, rest) = match after.chars().next() {
                Some(quote @ ('"' | '\'')) => after[1..].split_once(quote).unwrap_or((&after[1..], "")),
                _ => after.split_at(after.find(|sign| space(sign) || sign == '>').unwrap_or(after.len())),
            };
        }
        all.push((name, value));
    }
}

/// What makes this more than a plain page. Nothing is taken out of it: it is written as it is or not at all.
fn active_part(page: &str) -> Option<String> {
    let page = page.to_ascii_lowercase();
    // Every "<" may begin a tag, wherever it stands. No tag may hold another one, so none can hide behind quotes.
    for (at, _) in page.match_indices('<') {
        let rest = &page[at + 1..];
        if !rest.starts_with(|sign: char| sign.is_ascii_alphabetic()) {
            continue;
        }
        let end = rest.find(|sign: char| sign.is_ascii_whitespace() || matches!(sign, '/' | '>')).unwrap_or(rest.len());
        let (tag, rest) = rest.split_at(end);
        if NOT_IN_A_PAGE.contains(&tag) {
            return Some(format!("<{tag}>"));
        }
        if tag.contains('<') {
            return Some("a tag inside of a tag".into());
        }
        for (name, value) in attributes(rest) {
            if name.starts_with("on") {
                return Some(format!("the attribute {name}"));
            }
            if name == "http-equiv" {
                return Some("http-equiv".into());
            }
            if name.contains('<') || value.contains('<') {
                return Some("a \"<\" inside of a tag".into());
            }
            // Signs written as codes would hide an address.
            if ["&#", "&colon", "&sol", "&bsol", "&tab", "&newline"].iter().any(|code| value.contains(code)) {
                return Some(format!("signs written as codes in {name}"));
            }
            // As a browser takes an address: without breaks and tabs, and a backslash like a slash.
            let address: String = value.chars().filter(|sign| !sign.is_control()).map(|sign| if sign == '\\' { '/' } else { sign }).collect();
            let address = address.trim();
            let is_link = tag == "a" && name == "href";
            let is_bad = if is_link { ["javascript:", "vbscript:", "data:"].iter().any(|start| address.starts_with(start)) } else { leads_away(address) };
            if is_bad {
                return Some(format!("such an address in {name} of <{tag}>"));
            }
        }
        if tag == "style" {
            let style = &rest[..rest.find("</style").unwrap_or(rest.len())];
            if leads_away(style) || style.contains("@import") || style.contains('\\') {
                return Some("addresses, @import or backslashes in <style>".into());
            }
        }
    }
    None
}

/// What goes into the file. A page that could do something by itself is refused, and the others get a rule in front that lets no script run and nothing be fetched, because a model may
/// have written it.
pub fn new_content(text: &str, kind: TextKind) -> std::result::Result<String, NotDone> {
    const RULE: &str = "<meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none'\">";
    if text.contains('\0') || kind == TextKind::Midi {
        return Err(NotDone::NotText);
    }
    let all = match kind {
        TextKind::Html => {
            if let Some(what) = active_part(text) {
                return Err(NotDone::ActivePage(what));
            }
            let body = text.trim_start_matches('\u{feff}').trim_start();
            // After the first line that says what it is, so that the page is still read the modern way.
            let after = body.get(..9).filter(|start| start.eq_ignore_ascii_case("<!doctype")).and_then(|_| body.find('>')).map_or(0, |end| end + 1);
            format!("{}{RULE}{}", &body[..after], &body[after..])
        }
        _ => text.to_string(),
    };
    if all.len() > MOST_TEXT { Err(NotDone::TooMuch) } else { Ok(all) }
}

/// A file that says of itself that it is music, and is not too large.
pub fn new_music(midi: &[u8]) -> std::result::Result<&[u8], NotDone> {
    match midi {
        _ if !midi.starts_with(b"MThd\0\0\0\x06") => Err(NotDone::NotText),
        _ if midi.len() > MOST_TEXT => Err(NotDone::TooMuch),
        _ => Ok(midi),
    }
}

/// Carries out what was planned. Every change is all or nothing.
pub trait FileChanges: Send + Sync {
    /// Where that folder of the user is. None for "anywhere".
    fn folder(&self, place: Place) -> Option<PathBuf>;
    /// A new empty folder inside of one of the user's. Never over something that is there.
    fn make_folder(&self, path: &Path) -> Result<File, NotDone>;
    /// Takes away a folder that `make_folder` has made, only if it is still that one and empty.
    fn remove_folder(&self, folder: &File) -> Result<(), NotDone>;
    fn plan_rename(&self, files: &[File], how: &Rename) -> Result<Plan, NotDone>;
    /// For moving or copying into a folder of the user.
    fn plan_into(&self, files: &[File], folder: &Path) -> Result<Plan, NotDone>;
    /// Renames or moves. If one step fails, what was done goes back.
    fn carry_out(&self, plan: &Plan) -> Result<(), NotDone>;
    fn undo(&self, plan: &Plan) -> Result<(), NotDone>;
    /// Copies instead, and gives back the copies. If one fails, the others go again.
    fn copy(&self, plan: &Plan) -> Result<Vec<File>, NotDone>;
    /// Moves copies to the trash, only if none was changed since.
    fn undo_copy(&self, copies: &[File]) -> Result<(), NotDone>;
    /// A new text file in Desktop, Documents or Downloads.
    fn write(&self, place: Place, name: &str, kind: TextKind, text: &str) -> Result<File, NotDone>;
    /// The same for a MIDI file. Anything else is refused.
    fn write_music(&self, place: Place, name: &str, midi: &[u8]) -> Result<File, NotDone>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(number: u64, path: &str) -> File {
        let time = SystemTime::UNIX_EPOCH;
        File { path: path.into(), is_folder: false, holds_more: false, bytes: 1, made: time, changed: time, which: (1, number) }
    }
    fn day(_: SystemTime) -> Moment {
        Moment { year: 2026, month: 3, day: 7, ..Moment::default() }
    }
    fn renamed(names: &[&str], how: &Rename) -> std::result::Result<Vec<String>, NotDone> {
        let files: Vec<_> = names.iter().enumerate().map(|(number, name)| file(number as u64, &format!("/u/{name}"))).collect();
        Ok(plan_rename(&files, how, &day, &|path| names.iter().any(|name| path.ends_with(name)) || path.ends_with("taken.jpg"))?.lines())
    }
    fn pattern(text: &str) -> Rename {
        Rename::Pattern { pattern: text.into(), first: 1 }
    }

    #[test]
    fn numbers_go_by_name_and_endings_stay() {
        let lines = renamed(&["IMG_10.JPG", "IMG_2.heic", "notes.tar.gz"], &pattern("trip-{n}")).unwrap();
        assert_eq!(lines, ["IMG_2.heic -> trip-1.heic", "IMG_10.JPG -> trip-2.JPG", "notes.tar.gz -> trip-3.tar.gz"]);
        assert_eq!(renamed(&["a.png"], &pattern("{date} {name} {nnn}")).unwrap(), ["a.png -> 2026-03-07 a 001.png"]);
    }

    #[test]
    fn words_and_letters() {
        let replace = Rename::Replace { word: "draft".into(), with: "final".into() };
        assert_eq!(renamed(&["Draft_draft2 draftsman.txt"], &replace).unwrap(), ["Draft_draft2 draftsman.txt -> final_final2 draftsman.txt"]);
        assert_eq!(renamed(&["MY file.TXT"], &Rename::Case(Case::Small)).unwrap(), ["MY file.TXT -> my file.TXT"]);
        assert_eq!(renamed(&["ben's trip-one.txt"], &Rename::Case(Case::Words)).unwrap(), ["ben's trip-one.txt -> Ben's Trip-One.txt"]);
        assert_eq!(renamed(&["a.txt"], &Rename::Case(Case::Capital)).unwrap(), ["a.txt -> A.txt"]);
    }

    #[test]
    fn names_that_swap_are_free_and_others_are_not() {
        assert_eq!(renamed(&["1.jpg", "2.jpg"], &Rename::Pattern { pattern: "{n}".into(), first: 2 }).unwrap(), ["1.jpg -> 2.jpg", "2.jpg -> 3.jpg"]);
        assert_eq!(renamed(&["a.jpg"], &pattern("Taken")), Ok(vec!["a.jpg -> Taken.jpg".into()]), "the test knows only small letters");
        assert_eq!(renamed(&["a.jpg"], &pattern("taken")), Err(NotDone::Taken("taken.jpg".into())));
        assert_eq!(renamed(&["a.jpg", "b.jpg"], &pattern("same")), Err(NotDone::Twice("same.jpg".into())));
        assert_eq!(renamed(&["a.jpg", "b.JPG"], &pattern("x")), Err(NotDone::Twice("x.JPG".into())), "one name on this disk");
        assert_eq!(renamed(&["a.jpg"], &pattern("{name}")), Err(NotDone::Nothing));
        let one = file(1, "/u/a.jpg");
        assert_eq!(plan_rename(&[one.clone(), one], &pattern("x{n}"), &day, &|_| false), Err(NotDone::Twice("a.jpg".into())));
    }

    #[test]
    fn bad_names_are_refused() {
        let long = "x".repeat(252);
        for bad in ["a/b", ".hidden", "", "  ", "a:b", "a\nb", long.as_str()] {
            assert!(matches!(renamed(&["a.jpg"], &pattern(bad)), Err(NotDone::BadName(..))), "{bad:?}");
        }
        assert!(matches!(renamed(&["a.jpg"], &pattern("{x}")), Err(NotDone::UnknownMark(_))));
        assert!(matches!(renamed(&["a.jpg"], &pattern("{n")), Err(NotDone::UnknownMark(_))));
        assert!(renamed(&["a.jpg"], &pattern(&"x".repeat(251))).is_ok(), "255 with the ending");
    }

    #[test]
    fn into_a_folder() {
        let files = [file(1, "/u/a.txt"), file(2, "/u/Work")];
        let plan = plan_into(&files, Path::new("/u/Old"), &|_| false).unwrap();
        assert_eq!(plan.lines(), ["a.txt -> the folder Old", "Work -> the folder Old"]);
        assert_eq!(plan.reversed().steps[0].from, Path::new("/u/Old/Work"));
        assert!(matches!(plan_into(&files, Path::new("/u/Work/in"), &|_| false), Err(NotDone::BadFolder(_))));
        assert_eq!(plan_into(&files, Path::new("/u/Old"), &|_| true), Err(NotDone::Taken("a.txt".into())));
        assert_eq!(plan_into(&files[..1], Path::new("/u"), &|_| true), Err(NotDone::Nothing));
    }

    #[test]
    fn only_a_plain_page_is_written() {
        for bad in [
            "<script>x()</script>",
            "<SCRIPT src=a.js>",
            "<iframe srcdoc=x>",
            "<object data=a>",
            "<embed src=a>",
            "<link rel=stylesheet href=a.css>",
            "<base href=/x>",
            "<form action=a>",
            "<svg><a></a></svg>",
            "<meta http-equiv=\"refresh\" content=\"0;url=a\">",
            "<meta HTTP-EQUIV = refresh>",
            "<img src=x onerror=a()>",
            "<img/onload=a()>",
            "<p title=\"a\"onclick='a()'>",
            "<img src=\"https://x.example/a.png\">",
            "<img src='//x.example/a.png'>",
            "<img src=\"\\\\x.example\\a\">",
            "<video poster=HTTP://x.example>",
            "<a href=\"javascript:a()\">",
            "<a href=\" java\nscript:a()\">",
            "<a href=\"javascript&colon;a()\">",
            "<a href=\"&#106;avascript:a()\">",
            "<a href=\"data:text/html,x\">",
            "<a href=a ping=https://x.example>",
            "<div style=\"background:url(http://x.example)\">",
            "<style>@import 'a.css';</style>",
            "<style>p{background:url(//x.example/a)}</style>",
            // A browser takes the title for text, so the picture after it is real.
            "<title><a b=\"</title><img src=x onerror=a()>\">",
            "<!--><img src=x onerror=a()>-->",
        ] {
            assert!(matches!(new_content(bad, TextKind::Html), Err(NotDone::ActivePage(_))), "{bad}");
        }
        let plain = "<!doctype html><title>Fish</title><style>h1 { color: red }</style><h1 class=\"on\">one = 1 // see https://x.example</h1>\
            <ul><li><a href=\"https://x.example/?a=1&b=2\">https://x.example</a></li></ul><img src=\"data:image/png;base64,AAAA\" alt=fish>";
        let page = new_content(plain, TextKind::Html).unwrap();
        assert!(page.contains("form-action 'none'; base-uri 'none'") && page.ends_with("alt=fish>"), "{page}");
        assert!(new_content("<script>", TextKind::Txt).is_ok(), "as a text it is only text");
    }

    #[test]
    fn a_new_text_has_a_harmless_name() {
        let names = |name, kind| new_names(name, kind).map(|names| names.take(2).collect::<Vec<_>>());
        assert_eq!(names("fish.HTML", TextKind::Html).unwrap(), ["fish.html", "fish 2.html"]);
        assert_eq!(names("run.command", TextKind::Txt).unwrap()[0], "run.command.txt");
        for bad in ["", ".env", ".txt", "a/b"] {
            assert!(names(bad, TextKind::Txt).is_err(), "{bad}");
        }
        assert_eq!(new_content(&"x".repeat(MOST_TEXT), TextKind::Txt).map(|text| text.len()), Ok(MOST_TEXT));
        assert_eq!(new_content(&"x".repeat(MOST_TEXT + 1), TextKind::Txt), Err(NotDone::TooMuch));
        assert_eq!(new_content("a\0", TextKind::Md), Err(NotDone::NotText));
        assert_eq!(new_content("MThd", TextKind::Midi), Err(NotDone::NotText), "no model writes one as text");
        assert!(new_music(b"MThd\0\0\0\x06rest").is_ok() && new_music(b"#!/bin/sh").is_err());
        let page = new_content("<!DOCTYPE html>\n<h1>Fish</h1>", TextKind::Html).unwrap();
        assert!(page.starts_with("<!DOCTYPE html><meta charset") && page.contains("default-src 'none'"), "{page}");
        assert!(new_content("<h1>ä</h1>", TextKind::Html).unwrap().starts_with("<meta charset"));
    }
}
