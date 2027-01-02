//! Renaming, moving and writing files, and taking the last of it back. Files are only those that were found, by their numbers,
//! and a folder only one the user has named. One card shows everything, and nothing happens without a yes to it.
use crate::{
    Approvals,
    approval::Fact,
    composer,
    files::{self, Outcome, ask, place_of},
    tools::{self, Change},
};
use helios_actions::{Assessment, Category, Level, text};
use helios_core::{Result, StopToken};
use helios_fast::music::Piece;
use helios_platform::{
    Permission,
    changes::{FileChanges, NotDone, Plan, Rename, Step, TextKind, name_problem, new_content, new_names, plan_into},
    files::{File, Files, Place},
};
use std::path::{Path, PathBuf};

/// What Helios has changed last, so that it can be taken back.
#[derive(Debug, Clone)]
pub(crate) enum Done {
    /// Renamed or moved. With the folder that was made for it.
    Moved {
        plan: Plan,
        made: Option<File>,
    },
    Wrote(File),
}

/// What the rules for changes look at and work with.
pub(crate) struct Changer<'a> {
    pub files: &'a dyn Files,
    pub changes: &'a dyn FileChanges,
    pub approvals: &'a Approvals,
    /// All that the user has said, and nothing else.
    pub by_user: &'a str,
    /// It comes from another program, and no word of it is the user's. Each card shows where everything goes, and the yes on it stands for their words.
    pub is_for_program: bool,
    /// What was composed, if that is what it is about.
    pub music: Option<&'a Piece>,
    pub stop: StopToken,
}

/// What came of it, and what has moved, so that the numbers stay with their files.
pub(crate) struct Came {
    pub outcome: Outcome,
    pub moved: Vec<Step>,
}
impl From<Outcome> for Came {
    fn from(outcome: Outcome) -> Self {
        Self { outcome, moved: vec![] }
    }
}

fn not(why: impl ToString) -> Came {
    Outcome::Not(text::clean(&why.to_string())).into()
}

/// The words on the card are the title, so they stand in the rule.
fn assessment(rule: &'static str) -> Assessment {
    Assessment { level: Level::Ask, category: Category::Files, rule, always_asks: true, takes_a_hand: false }
}

fn shown(path: &Path) -> String {
    text::clean(&path.file_name().unwrap_or_default().to_string_lossy())
}

fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// The one folder all of them are in, if it is one.
fn common<'a>(mut paths: impl Iterator<Item = &'a PathBuf>) -> Option<&'a Path> {
    let first = folder_of(paths.next()?);
    paths.all(|path| folder_of(path) == first).then_some(first)
}

/// A line for each file of a rename, and the folder they are in.
fn renamed(steps: &[Step]) -> Vec<Fact> {
    let folder = common(steps.iter().map(|step| &step.from));
    let line = |step: &Step| {
        let place = if folder.is_some() { String::new() } else { format!(" (in {})", text::clean(&place_of(folder_of(&step.from)))) };
        Fact { name: "File", value: format!("\"{}\" → \"{}\"{place}", shown(&step.from), shown(&step.to)) }
    };
    folder.map(|folder| Fact { name: "In", value: place_of(folder) }).into_iter().chain(steps.iter().map(line)).collect()
}

/// A line for each file that goes to another folder.
fn going(steps: &[Step]) -> impl Iterator<Item = Fact> {
    steps.iter().map(|step| Fact { name: "File", value: format!("\"{}\" (in {})", shown(&step.from), text::clean(&place_of(folder_of(&step.from)))) })
}

/// The kind of text by the ending of its name.
fn kind_of(name: &str) -> TextKind {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase()).unwrap_or_default();
    [TextKind::Md, TextKind::Html, TextKind::Csv].into_iter().find(|kind| kind.ending() == ending).unwrap_or(TextKind::Txt)
}

/// A model likes to write the ending into the pattern, and "Beach 1" for "Beach 1, Beach 2 and so on".
fn pattern(written: &str, files: &[File]) -> String {
    let mut pattern = written.trim();
    if let Some((stem, ending)) = pattern.rsplit_once('.')
        && files.iter().any(|file| file.path.extension().is_some_and(|own| own.eq_ignore_ascii_case(ending)))
    {
        pattern = stem;
    }
    let is_numbered = pattern.match_indices("{n").next().is_some() || pattern.contains("{name}");
    if files.len() < 2 || is_numbered {
        return pattern.into();
    }
    let before = pattern.strip_suffix('1').filter(|before| !before.ends_with(|sign: char| sign.is_ascii_digit()));
    match before {
        Some(before) => format!("{before}{{n}}"),
        None => format!("{pattern} {{n}}"),
    }
}

/// Whether the user has spoken of this folder of theirs. "Move these pictures" names no folder, "into my pictures" does.
fn names_place(by_user: &str, place: Place) -> bool {
    let word = place.word();
    let one = word.strip_suffix('s').unwrap_or(word);
    let said = by_user.to_lowercase();
    let said: Vec<_> = said.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    said.iter().enumerate().any(|(at, &here)| {
        let mut before = said[..at].iter().rev().skip_while(|word| matches!(**word, "my" | "the"));
        let leads = before.next().is_some_and(|word| matches!(*word, "in" | "on" | "to" | "into" | "from" | "under"));
        let is_folder = said.get(at + 1) == Some(&"folder");
        match place {
            // Nothing else is called that.
            Place::Desktop => here == word,
            _ => here == word && (leads || is_folder) || here == one && is_folder,
        }
    })
}

/// The folder the system asks about that a change puts something into.
pub(crate) fn needs(change: &Change) -> Option<Permission> {
    match change {
        Change::Move { place, .. } => place.permission(),
        // Where nothing else is named, new files go into Documents.
        Change::Write { place, .. } | Change::Music { place, .. } => place.permission().or(Some(Permission::Documents)),
        Change::Rename { .. } | Change::Undo => None,
    }
}

/// All of them: where it goes, and where what is renamed or moved lies. Each once.
pub(crate) fn folders_of(change: &Change, picked: &[File], lies_in: &dyn Fn(&Path) -> Option<Permission>) -> Vec<Permission> {
    let mut all = vec![];
    for folder in needs(change).into_iter().chain(picked.iter().filter_map(|file| lies_in(&file.path))) {
        if !all.contains(&folder) {
            all.push(folder);
        }
    }
    all
}

impl Changer<'_> {
    /// Looks at each file as it is now. The first that is another one stops everything.
    fn look_at(&self, picked: &[File]) -> std::result::Result<Vec<File>, NotDone> {
        let look = |file: &File| match self.files.look(&file.path) {
            Ok(now) if now.which == file.which => Ok(now),
            _ => Err(NotDone::Changed(file.name())),
        };
        picked.iter().map(look).collect()
    }

    /// The card may have been open for minutes.
    fn are_still(&self, seen: &[File]) -> std::result::Result<(), NotDone> {
        let other = seen.iter().find(|file| !self.files.look(&file.path).is_ok_and(|now| now.is_still(file)));
        other.map_or(Ok(()), |file| Err(NotDone::Changed(file.name())))
    }

    /// Every goal is free, or belongs to a file that leaves it in the same go.
    fn is_free(&self, plan: &Plan) -> std::result::Result<(), NotDone> {
        let key = |path: &Path| path.to_string_lossy().to_lowercase();
        let leaving: Vec<_> = plan.steps.iter().map(|step| key(&step.from)).collect();
        let taken = plan.steps.iter().find(|step| !leaving.contains(&key(&step.to)) && self.files.look(&step.to).is_ok());
        taken.map_or(Ok(()), |step| Err(NotDone::Taken(shown(&step.to))))
    }

    pub fn run(&self, change: &Change, picked: &[File], folders: &[File], last: &mut Option<Done>) -> Result<Came> {
        Ok(match change {
            Change::Rename { pattern: written, .. } => self.rename(picked, written, last),
            Change::Move { place, folder, .. } => self.move_into(picked, *place, folder, folders, last),
            Change::Write { name, place, content } => self.write(name, *place, content, last),
            Change::Music { place, .. } => match self.music {
                Some(piece) => self.write_music(piece, *place, last),
                None => not("no music came out that can be played. Say it in another way"),
            },
            Change::Undo => self.undo(last),
        })
    }

    fn rename(&self, picked: &[File], written: &str, last: &mut Option<Done>) -> Came {
        let how = Rename::Pattern { pattern: pattern(written, picked), first: 1 };
        let planned = self.look_at(picked).and_then(|now| Ok((self.changes.plan_rename(&now, &how)?, now)));
        let (plan, seen) = match planned {
            Ok(planned) => planned,
            Err(why) => return not(why),
        };
        if let Some(no) = ask(self.approvals, assessment("Rename these files"), renamed(&plan.steps), None, self.stop) {
            return no.into();
        }
        if let Err(why) = self.are_still(&seen).and_then(|()| self.changes.carry_out(&plan)) {
            return not(why);
        }
        let told: Vec<_> = plan.steps.iter().map(|step| format!("\"{}\" is now \"{}\"", shown(&step.from), shown(&step.to))).collect();
        let moved = plan.steps.clone();
        *last = Some(Done::Moved { plan, made: None });
        Came { outcome: Outcome::Done(format!("Renamed: {}. The user can say \"undo that\".", told.join(", "))), moved }
    }

    /// Where they go: a folder the user has named, or a place of theirs such as the desktop. With whether it is new.
    fn target(&self, picked: &[File], place: Place, name: &str, folders: &[File]) -> std::result::Result<(PathBuf, Option<File>), NotDone> {
        let mut name = name.trim();
        // "Move them to the desktop", with the place written as the folder too.
        let mut place = place;
        if let Some(one) = Place::ALL.into_iter().find(|one| one.folder().is_some_and(|folder| folder.eq_ignore_ascii_case(name))) {
            (place, name) = (one, "");
        }
        let place = Some(place).filter(|&place| self.is_for_program || names_place(self.by_user, place));
        if !name.is_empty() {
            if !self.is_for_program && !tools::is_said(name, self.by_user) {
                return Err(NotDone::Failed(format!("the user has not named a folder \"{name}\"")));
            }
            if let Some(why) = name_problem(name) {
                return Err(NotDone::BadName(name.into(), why));
            }
        }
        let place = place.and_then(|place| self.changes.folder(place));
        // Without a place of the user's words it is one that was found, or else it stands beside the files.
        if place.is_none() {
            let mut found = folders.iter().filter(|folder| folder.name().eq_ignore_ascii_case(name));
            if let (Some(folder), None) = (found.next(), found.next()) {
                return Ok((folder.path.clone(), Some(folder.clone())));
            }
        }
        let beside = || common(picked.iter().map(|file| &file.path)).map(Path::to_path_buf).filter(|_| !name.is_empty());
        let Some(under) = place.or_else(beside) else { return Err(NotDone::Failed("the user has not said into which folder".into())) };
        let path = if name.is_empty() { under } else { under.join(name) };
        match self.files.look(&path) {
            Ok(there) if !there.holds_more => Err(NotDone::Taken(shown(&path))),
            Ok(there) => Ok((path, Some(there))),
            Err(_) if name.is_empty() => Err(NotDone::BadFolder(shown(&path))),
            Err(_) => Ok((path, None)),
        }
    }

    fn move_into(&self, picked: &[File], place: Place, name: &str, folders: &[File], last: &mut Option<Done>) -> Came {
        let planned = self.look_at(picked).and_then(|now| {
            let (target, there) = self.target(&now, place, name, folders)?;
            let plan = match &there {
                Some(_) => self.changes.plan_into(&now, &target)?,
                // Nothing is made before the yes, so nothing in it can be taken.
                None => plan_into(&now, &target, &|_| false)?,
            };
            Ok((plan, now, target, there))
        });
        let (plan, seen, target, there) = match planned {
            Ok(planned) => planned,
            Err(why) => return not(why),
        };
        let new = if there.is_some() { "" } else { " (a new folder)" };
        let goes = Fact { name: "Goes to", value: format!("{}{new}", place_of(&target)) };
        let facts = std::iter::once(goes).chain(going(&plan.steps)).collect();
        if let Some(no) = ask(self.approvals, assessment("Move these files"), facts, None, self.stop) {
            return no.into();
        }
        let still = self.are_still(&seen).and_then(|()| match &there {
            Some(folder) if !self.files.look(&target).is_ok_and(|now| now.which == folder.which) => Err(NotDone::Changed(folder.name())),
            _ => Ok(()),
        });
        let made = match still.and_then(|()| there.is_none().then(|| self.changes.make_folder(&target)).transpose()) {
            Ok(made) => made,
            Err(why) => return not(why),
        };
        if let Err(why) = self.changes.carry_out(&plan) {
            if let Some(folder) = &made {
                // It stays only if something could not be put back, and then the words say where things are.
                _ = self.changes.remove_folder(folder);
            }
            return not(why);
        }
        let names: Vec<_> = plan.steps.iter().map(|step| format!("\"{}\"", shown(&step.from))).collect();
        let line = format!("Moved into {}: {}. The user can say \"undo that\".", text::clean(&place_of(&target)), names.join(", "));
        let moved = plan.steps.clone();
        *last = Some(Done::Moved { plan, made });
        Came { outcome: Outcome::Done(line), moved }
    }

    /// The first of the names that nothing has, as the card shows it.
    fn free_name(&self, folder: &Path, name: &str, kind: TextKind) -> std::result::Result<String, NotDone> {
        let mut names = new_names(name, kind)?;
        names.find(|new| self.files.look(&folder.join(new)).is_err()).ok_or_else(|| NotDone::Taken(name.into()))
    }

    fn write(&self, name: &str, place: Place, content: &str, last: &mut Option<Done>) -> Came {
        let kind = kind_of(name.trim());
        let place = if matches!(place, Place::Desktop | Place::Downloads) { place } else { Place::Documents };
        let planned = self.changes.folder(place).ok_or_else(|| NotDone::BadFolder(place.word().into())).and_then(|folder| {
            // What cannot be written is said before the user is asked.
            new_content(content, kind)?;
            let first = new_names(name, kind)?.next().ok_or_else(|| NotDone::Taken(name.into()))?;
            Ok((self.free_name(&folder, name, kind)?, first, folder))
        });
        let (new, first, folder) = match planned {
            Ok(planned) => planned,
            Err(why) => return not(why),
        };
        let mut facts = vec![Fact { name: "File", value: text::clean(&new) }, Fact { name: "In", value: place_of(&folder) }];
        if new != first {
            let first = text::clean(&first);
            // What the user has said about that comes before the question.
            if crate::looks::only_if_there_is_none(self.by_user.lines().last().unwrap_or_default()) {
                return not(format!("\"{first}\" is there already, and the user wants a new one only if there is none. Nothing was written. Tell them that"));
            }
            facts.push(Fact { name: "Called so because", value: format!("\"{first}\" is there already, and stays as it is") });
        }
        if content.is_empty() {
            facts.push(Fact { name: "Text", value: "none, the file is empty".into() });
        }
        if let Some(no) = ask(self.approvals, assessment("Write this file"), facts, (!content.is_empty()).then(|| content.into()), self.stop) {
            return no.into();
        }
        if self.files.look(&folder.join(&new)).is_ok() {
            return not(NotDone::Taken(new));
        }
        match self.changes.write(place, &new, kind, content) {
            Ok(file) => {
                let line = format!("Written: \"{}\" in {}. The user can say \"undo that\".", text::clean(&file.name()), text::clean(&place_of(&folder)));
                *last = Some(Done::Wrote(file));
                Outcome::Done(line).into()
            }
            Err(why) => not(why),
        }
    }

    fn write_music(&self, piece: &Piece, place: Place, last: &mut Option<Done>) -> Came {
        let place = if matches!(place, Place::Desktop | Place::Downloads) { place } else { Place::Documents };
        let name = if name_problem(&piece.name).is_some() { "Music" } else { piece.name.trim() };
        let planned = self.changes.folder(place).ok_or_else(|| NotDone::BadFolder(place.word().into()));
        let (new, folder) = match planned.and_then(|folder| Ok((self.free_name(&folder, name, TextKind::Midi)?, folder))) {
            Ok(planned) => planned,
            Err(why) => return not(why),
        };
        let about = composer::in_words(piece);
        let facts =
            vec![Fact { name: "File", value: text::clean(&new) }, Fact { name: "In", value: place_of(&folder) }, Fact { name: "Music", value: about.clone() }];
        if let Some(no) = ask(self.approvals, assessment("Write this file"), facts, None, self.stop) {
            return no.into();
        }
        if self.files.look(&folder.join(&new)).is_ok() {
            return not(NotDone::Taken(new));
        }
        match self.changes.write_music(place, &new, &piece.midi()) {
            Ok(file) => {
                let (name, place) = (text::clean(&file.name()), text::clean(&place_of(&folder)));
                *last = Some(Done::Wrote(file));
                Outcome::Done(format!("Written: \"{name}\" in {place}, with {about}. Every music app opens it. The user can say \"undo that\".")).into()
            }
            Err(why) => not(why),
        }
    }

    fn undo(&self, last: &mut Option<Done>) -> Came {
        let Some(done) = last.clone() else { return not("there is nothing to undo") };
        let came = match &done {
            Done::Moved { plan, made } => self.move_back(plan, made.as_ref()),
            Done::Wrote(file) => self.take_away(file),
        };
        if matches!(came.outcome, Outcome::Done(_)) {
            *last = None;
        }
        came
    }

    fn move_back(&self, plan: &Plan, made: Option<&File>) -> Came {
        let back = plan.reversed();
        // The files as they are now: what was written into one since is no reason to leave it where it is.
        let now = back.steps.iter().map(|step| match self.files.look(&step.from) {
            Ok(now) if now.which == step.which => Ok(now),
            _ => Err(NotDone::Changed(shown(&step.from))),
        });
        let seen = match now.collect::<std::result::Result<Vec<_>, _>>().and_then(|seen| self.is_free(&back).map(|()| seen)) {
            Ok(seen) => seen,
            Err(why) => return not(why),
        };
        let is_renaming = back.steps.iter().all(|step| folder_of(&step.from) == folder_of(&step.to));
        let mut facts = if is_renaming {
            renamed(&back.steps)
        } else {
            let line = |step: &Step| Fact { name: "File", value: format!("\"{}\" back to {}", shown(&step.from), text::clean(&place_of(folder_of(&step.to)))) };
            back.steps.iter().map(line).collect()
        };
        facts.extend(made.map(|folder| Fact { name: "Folder", value: format!("\"{}\" goes away if it is empty then", text::clean(&folder.name())) }));
        if let Some(no) = ask(self.approvals, assessment("Undo this change"), facts, None, self.stop) {
            return no.into();
        }
        if let Err(why) = self.are_still(&seen).and_then(|()| self.changes.undo(plan)) {
            return not(why);
        }
        let stayed = made.is_some_and(|folder| self.changes.remove_folder(folder).is_err());
        let more = if stayed { " The folder that was made stayed, because it is not empty." } else { "" };
        Came { outcome: Outcome::Done(format!("Undone: everything is back where and as it was named before.{more}")), moved: back.steps }
    }

    fn take_away(&self, file: &File) -> Came {
        if !self.files.look(&file.path).is_ok_and(|now| now.is_still(file)) {
            return not(NotDone::Changed(file.name()));
        }
        let facts = vec![
            Fact { name: "File", value: text::clean(&file.name()) },
            Fact { name: "In", value: place_of(folder_of(&file.path)) },
            Fact { name: "Size", value: files::size(file.bytes) },
            Fact { name: "Goes to", value: "the Trash, from where you can put it back".into() },
        ];
        if let Some(no) = ask(self.approvals, assessment("Undo this change"), facts, None, self.stop) {
            return no.into();
        }
        // It looks again by itself, and refuses a file that was written into.
        match self.changes.undo_copy(std::slice::from_ref(file)) {
            Ok(()) => Outcome::Done(format!("Undone: \"{}\" is in the Trash.", text::clean(&file.name()))).into(),
            Err(why) => not(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn small_models_write_the_pattern_in_their_own_way() {
        let time = SystemTime::UNIX_EPOCH;
        let file = |name: &str| File { path: name.into(), is_folder: false, holds_more: false, bytes: 1, made: time, changed: time, which: (1, 1) };
        let (one, two) = ([file("/a.jpg")], [file("/a.jpg"), file("/b.png")]);
        for (written, several) in [("Beach", "Beach {n}"), ("Beach 1", "Beach {n}"), ("Beach {n}.jpg", "Beach {n}"), ("Trip 2021", "Trip 2021 {n}")] {
            assert_eq!(pattern(written, &two), several, "{written}");
        }
        assert_eq!(
            (pattern("Beach.JPG", &one), pattern("{date} {name}", &two), pattern("v1.5", &one)),
            ("Beach".into(), "{date} {name}".into(), "v1.5".into())
        );
    }

    #[test]
    fn a_folder_of_the_user_has_to_be_spoken_of() {
        for (said, place) in [
            ("the pdfs on my desktop", Place::Desktop),
            ("into my documents", Place::Documents),
            ("the download folder", Place::Downloads),
            ("from downloads", Place::Downloads),
        ] {
            assert!(names_place(said, place), "{said}");
        }
        for (said, place) in [("move these pictures into a folder", Place::Pictures), ("rename this document", Place::Documents)] {
            assert!(!names_place(said, place), "{said}");
        }
    }

    #[test]
    fn what_is_renamed_or_moved_counts_where_it_lies_and_where_it_goes() {
        let time = SystemTime::UNIX_EPOCH;
        let file = |name: &str| File { path: name.into(), is_folder: false, holds_more: false, bytes: 1, made: time, changed: time, which: (1, 1) };
        let lies_in = |path: &Path| helios_platform::files::asks_for(Path::new("/home"), path);
        let picked = [file("/home/Downloads/a.pdf"), file("/home/Documents/b.pdf"), file("/home/Downloads/c.pdf")];
        let moved = Change::Move { files: vec![1], place: Place::Desktop, folder: String::new() };
        assert_eq!(folders_of(&moved, &picked, &lies_in), [Permission::Desktop, Permission::Downloads, Permission::Documents]);
        let renamed = Change::Rename { files: vec![1], pattern: "Beach".into() };
        assert_eq!(folders_of(&renamed, &picked[..1], &lies_in), [Permission::Downloads]);
    }

    #[test]
    fn a_text_is_the_kind_its_name_says() {
        assert_eq!(["list", "a.md", "b.HTML", "c.csv", "d.sh"].map(kind_of), [TextKind::Txt, TextKind::Md, TextKind::Html, TextKind::Csv, TextKind::Txt]);
    }
}
