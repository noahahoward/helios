//! Renaming, moving, writing and taking back, on real files in a folder of their own. Nothing here comes near a folder of the user.
use super::*;
use helios_platform::{
    Moment,
    changes::{FileChanges, NotDone, Plan, Rename, TextKind, new_content, new_names, plan_into, plan_rename},
    files::{File, Found, Place, Wanted},
};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A made-up home in the folder of the test, and gone with it.
#[derive(Clone)]
struct Home(PathBuf);
impl Home {
    fn new(home: PathBuf) -> Self {
        for folder in ["Desktop", "Documents", "Downloads", "Trash"] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        Home(home)
    }
    fn put(&self, path: &str, holds: &str) {
        fs::write(self.0.join(path), holds).unwrap();
    }
    fn holds(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap_or_default()
    }
    fn names(&self, folder: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.0.join(folder)) else { return vec!["(no such folder)".into()] };
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}
fn file(path: &Path) -> std::io::Result<File> {
    let data = fs::symlink_metadata(path)?;
    let changed = data.modified()?;
    Ok(File {
        path: path.into(),
        is_folder: data.is_dir(),
        holds_more: data.is_dir(),
        bytes: data.len(),
        made: changed,
        changed,
        which: (data.dev(), data.ino()),
    })
}
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}
fn day(_: SystemTime) -> Moment {
    Moment { year: 2026, month: 12, day: 31, weekday: 4, hour: 11, minute: 43 }
}

impl Files for Home {
    fn find(&self, wanted: &Wanted, most: usize) -> Result<Found, Problem> {
        let mut files = vec![];
        for folder in ["Desktop", "Documents", "Downloads"] {
            if wanted.place.folder().is_none_or(|meant| meant == folder) {
                let inside = self.names(folder).into_iter().map(|name| self.0.join(folder).join(name));
                files.extend(inside.filter_map(|path| file(&path).ok()).filter(|one| wanted.fits(&one.name(), one.is_folder)));
            }
        }
        files.truncate(most);
        Ok(Found { files, closed: vec![] })
    }
    fn look(&self, path: &Path) -> Result<File, Problem> {
        file(path).map_err(|_| Problem::new(ErrorCode::FileNotFound))
    }
    fn trash(&self, file: &File) -> Result<(), Problem> {
        fs::rename(&file.path, self.0.join("Trash").join(file.name())).map_err(|_| Problem::new(ErrorCode::PathNotAllowed))
    }
    fn show(&self, _: &File) -> Result<(), Problem> {
        Ok(())
    }
    fn moment(&self, time: SystemTime) -> Moment {
        day(time)
    }
}

impl FileChanges for Home {
    fn folder(&self, place: Place) -> Option<PathBuf> {
        place.folder().map(|folder| self.0.join(folder))
    }
    fn make_folder(&self, path: &Path) -> Result<File, NotDone> {
        fs::create_dir(path).map_err(|problem| NotDone::Failed(problem.kind().to_string()))?;
        file(path).map_err(|problem| NotDone::Failed(problem.kind().to_string()))
    }
    fn remove_folder(&self, folder: &File) -> Result<(), NotDone> {
        assert_eq!(file(&folder.path).unwrap().which, folder.which);
        fs::remove_dir(&folder.path).map_err(|problem| NotDone::Failed(problem.kind().to_string()))
    }
    fn plan_rename(&self, files: &[File], how: &Rename) -> Result<Plan, NotDone> {
        plan_rename(files, how, &day, &is_there)
    }
    fn plan_into(&self, files: &[File], folder: &Path) -> Result<Plan, NotDone> {
        plan_into(files, folder, &is_there)
    }
    fn carry_out(&self, plan: &Plan) -> Result<(), NotDone> {
        for step in &plan.steps {
            assert!(step.from.starts_with(&self.0) && step.to.starts_with(&self.0));
            assert_eq!(file(&step.from).unwrap().which, step.which);
            if is_there(&step.to) {
                return Err(NotDone::Taken(step.to.file_name().unwrap().to_string_lossy().into_owned()));
            }
            fs::rename(&step.from, &step.to).unwrap();
        }
        Ok(())
    }
    fn undo(&self, plan: &Plan) -> Result<(), NotDone> {
        self.carry_out(&plan.reversed())
    }
    fn copy(&self, _: &Plan) -> Result<Vec<File>, NotDone> {
        unreachable!("nothing copies yet")
    }
    fn undo_copy(&self, copies: &[File]) -> Result<(), NotDone> {
        for copy in copies {
            if !file(&copy.path).is_ok_and(|now| now.is_still(copy)) {
                return Err(NotDone::Changed(copy.name()));
            }
            self.trash(copy).unwrap();
        }
        Ok(())
    }
    fn write(&self, place: Place, name: &str, kind: TextKind, text: &str) -> Result<File, NotDone> {
        let folder = self.folder(place).ok_or_else(|| NotDone::BadFolder(place.word().into()))?;
        let text = new_content(text, kind)?;
        let path = new_names(name, kind)?.map(|name| folder.join(name)).find(|path| !is_there(path)).unwrap();
        fs::write(&path, text).unwrap();
        Ok(file(&path).unwrap())
    }
    fn write_music(&self, place: Place, name: &str, midi: &[u8]) -> Result<File, NotDone> {
        let folder = self.folder(place).ok_or_else(|| NotDone::BadFolder(place.word().into()))?;
        let path = new_names(name, TextKind::Midi)?.map(|name| folder.join(name)).find(|path| !is_there(path)).unwrap();
        fs::write(&path, helios_platform::changes::new_music(midi)?).unwrap();
        Ok(file(&path).unwrap())
    }
}
const PICTURES: &str = r#"{"say":"","do":"find_files","kind":"picture","place":"desktop","name":""}"#;
const PDFS: &str = r#"{"say":"","do":"find_files","kind":"pdf","place":"desktop","name":""}"#;
const RENAME: &str = r#"{"say":"","do":"rename_files","files":"f1, f2, f3","pattern":"Beach {n}"}"#;
const MOVE: &str = r#"{"say":"","do":"move_files","files":"f1, f2","place":"desktop","folder":"Receipts"}"#;
const WRITE: &str = r#"{"say":"","do":"write_file","name":"shopping list","place":"desktop","content":"milk\nbread"}"#;
const UNDO: &str = r#"{"say":"","do":"undo_changes"}"#;
const RENAME_WISH: &str = "rename these three photos to Beach 1 to 3";
const MOVE_WISH: &str = "move the PDFs on my desktop into a folder called Receipts";
const WRITE_WISH: &str = "write a text file called shopping list with milk and bread on the desktop";

fn bench(name: &str, script: &[&str], files: &[&str]) -> (Bench, Home) {
    let b = Bench::new(name, bold(), script);
    let home = Home::new(b.folder.join("home"));
    for path in files {
        home.put(path, path);
    }
    *lock(&b.hands.2) = Some(Arc::new(home.clone()));
    *lock(&b.hands.3) = Some(Arc::new(home.clone()));
    (b, home)
}
/// Every card in full, and what is done before it is answered.
fn cards(b: &Bench, answer: crate::Answer, meanwhile: impl Fn() + Send + Sync + 'static) -> Arc<Mutex<Vec<String>>> {
    let (approvals, seen) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])));
    let notes = seen.clone();
    let meanwhile = Arc::new(meanwhile);
    b.approvals.on_change(move || {
        let Some(card) = approvals.card() else { return };
        if let crate::Asks::Approval(request) = &card.asks {
            assert_eq!(request.for_task(), None, "one yes is for one change");
            let facts: Vec<_> = request.facts.iter().map(|fact| format!("{}: {}", fact.name, fact.value)).collect();
            lock(&notes).push(format!("{}\n{}\n{}", request.title(), facts.join("\n"), request.typed.as_deref().unwrap_or_default()));
        }
        let (approvals, answer, meanwhile) = (approvals.clone(), answer.clone(), meanwhile.clone());
        thread::spawn(move || {
            approvals.shown(card.number);
            thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
            meanwhile();
            approvals.answer(card.number, answer);
        });
    });
    seen
}
const PHOTOS: [&str; 3] = ["Desktop/IMG_1.jpg", "Desktop/IMG_2.jpg", "Desktop/IMG_3.jpg"];
const OLD_NAMES: [&str; 3] = ["IMG_1.jpg", "IMG_2.jpg", "IMG_3.jpg"];
const NEW_NAMES: [&str; 3] = ["Beach 1.jpg", "Beach 2.jpg", "Beach 3.jpg"];

#[test]
fn a_rename_shows_one_card_with_every_name_and_a_no_changes_nothing() {
    let (b, home) = bench("rename-no", &[PICTURES, RENAME, &claims("I left them.", "not done")], &PHOTOS);
    b.approvals.free_if(|| true);
    let seen = cards(&b, crate::Answer::No, || ());
    assert_eq!(b.last(RENAME_WISH), done("I left them."));
    let seen = lock(&seen);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0].starts_with("Rename these files?"), "{}", seen[0]);
    for (old, new) in OLD_NAMES.iter().zip(NEW_NAMES) {
        assert!(seen[0].contains(&format!("\"{old}\" → \"{new}\"")), "{}", seen[0]);
    }
    assert_eq!(home.names("Desktop"), OLD_NAMES);
}

#[test]
fn a_yes_renames_them_all_and_undo_puts_everything_back() {
    let (is_done, is_back) = (claims("They are renamed.", "done"), claims("They are back.", "done"));
    let (b, home) = bench("rename-yes", &[PICTURES, RENAME, &is_done, UNDO, &is_back], &PHOTOS);
    let seen = cards(&b, crate::Answer::Once, || ());
    assert_eq!(b.last(RENAME_WISH), done("They are renamed."));
    assert_eq!(home.names("Desktop"), NEW_NAMES);
    assert_eq!(home.holds("Desktop/Beach 1.jpg"), "Desktop/IMG_1.jpg", "numbered by the old names");
    assert_eq!(b.last("undo that"), done("They are back."));
    assert_eq!(home.names("Desktop"), OLD_NAMES);
    assert_eq!(home.holds("Desktop/IMG_1.jpg"), "Desktop/IMG_1.jpg");
    let seen = lock(&seen);
    assert!(seen.len() == 2 && seen[1].starts_with("Undo this change?") && seen[1].contains("\"Beach 2.jpg\" → \"IMG_2.jpg\""), "{seen:?}");
}

#[test]
fn a_file_that_changed_while_the_card_was_open_stops_it() {
    let (b, home) = bench("changed", &[PICTURES, RENAME, &claims("Nothing was renamed.", "not done")], &PHOTOS);
    let other = home.clone();
    cards(&b, crate::Answer::Once, move || other.put("Desktop/IMG_2.jpg", "written again, and longer"));
    b.last(RENAME_WISH);
    assert_eq!(home.names("Desktop"), OLD_NAMES);
    assert!(b.asked()[2].contains("has changed"), "{}", b.asked()[2]);
}

#[test]
fn a_name_that_is_taken_is_refused_without_a_card() {
    let rename = r#"{"say":"","do":"rename_files","files":"f2, f3","pattern":"Beach {n}"}"#;
    let files = ["Desktop/Beach 1.jpg", "Desktop/IMG_1.jpg", "Desktop/IMG_2.jpg"];
    let (b, home) = bench("clash", &[PICTURES, rename, &claims("That name is taken.", "not done")], &files);
    let seen = cards(&b, crate::Answer::Once, || ());
    b.last("rename those two photos to Beach");
    assert!(lock(&seen).is_empty());
    assert!(b.asked()[2].contains("there is a") && b.asked()[2].contains("already"), "{}", b.asked()[2]);
    assert_eq!(home.holds("Desktop/Beach 1.jpg"), "Desktop/Beach 1.jpg");
    assert_eq!(home.names("Desktop").len(), 3);
}

#[test]
fn a_number_that_is_not_on_the_shelf_is_refused() {
    let rename = r#"{"say":"","do":"rename_files","files":"f1, f9","pattern":"Beach {n}"}"#;
    let (b, home) = bench("unknown", &[PICTURES, rename, &claims("I could not.", "not done")], &PHOTOS);
    let seen = cards(&b, crate::Answer::Once, || ());
    b.last(RENAME_WISH);
    assert!(lock(&seen).is_empty() && home.names("Desktop") == OLD_NAMES);
    assert!(b.asked()[2].contains("no file has the number f9"), "{}", b.asked()[2]);
}

#[test]
fn a_folder_the_user_named_is_made_only_after_the_yes_and_undo_takes_it_away() {
    let (is_done, is_back) = (claims("They are in Receipts.", "done"), claims("They are back.", "done"));
    let (b, home) = bench("move", &[PDFS, MOVE, &is_done, UNDO, &is_back], &["Desktop/a.pdf", "Desktop/b.pdf"]);
    let there = home.clone();
    let seen = cards(&b, crate::Answer::Once, move || {
        if there.names("Desktop").contains(&"a.pdf".to_string()) {
            assert!(!is_there(&there.0.join("Desktop/Receipts")), "nothing is made before the yes");
        }
    });
    assert_eq!(b.last(MOVE_WISH), done("They are in Receipts."));
    assert_eq!((home.names("Desktop"), home.names("Desktop/Receipts")), (vec!["Receipts".into()], vec!["a.pdf".into(), "b.pdf".into()]));
    {
        let seen = lock(&seen);
        assert!(seen.len() == 1 && seen[0].starts_with("Move these files?"), "{seen:?}");
        assert!(seen[0].contains("Desktop/Receipts (a new folder)") && seen[0].contains("a.pdf") && seen[0].contains("b.pdf"), "{}", seen[0]);
    }
    assert_eq!(b.last("undo that"), done("They are back."));
    assert_eq!(home.names("Desktop"), ["a.pdf", "b.pdf"]);
}

#[test]
fn a_no_makes_no_folder() {
    let (b, home) = bench("move-no", &[PDFS, MOVE, &claims("I left them.", "not done")], &["Desktop/a.pdf", "Desktop/b.pdf"]);
    cards(&b, crate::Answer::No, || ());
    b.last(MOVE_WISH);
    assert_eq!(home.names("Desktop"), ["a.pdf", "b.pdf"]);
}

#[test]
fn a_folder_the_user_never_named_is_refused() {
    let other = r#"{"say":"","do":"move_files","files":"f1","place":"desktop","folder":"Secret"}"#;
    let (b, home) = bench("unnamed", &[PDFS, other, &claims("I could not.", "not done")], &["Desktop/a.pdf"]);
    let seen = cards(&b, crate::Answer::Once, || ());
    b.last(MOVE_WISH);
    assert!(lock(&seen).is_empty() && home.names("Desktop") == ["a.pdf"]);
    assert!(b.asked()[2].contains("the user has not named"), "{}", b.asked()[2]);
}

#[test]
fn a_new_file_never_replaces_one_and_undo_trashes_only_the_new_one() {
    let (is_done, is_back) = (claims("It is written.", "done"), claims("It is gone.", "done"));
    let (b, home) = bench("write", &[WRITE, &is_done, UNDO, &is_back], &["Desktop/shopping list.txt"]);
    let seen = cards(&b, crate::Answer::Once, || ());
    assert_eq!(b.last(WRITE_WISH), done("It is written."));
    assert_eq!(home.holds("Desktop/shopping list.txt"), "Desktop/shopping list.txt");
    assert_eq!(home.holds("Desktop/shopping list 2.txt"), "milk\nbread");
    {
        let seen = lock(&seen);
        assert!(seen.len() == 1 && seen[0].starts_with("Write this file?"), "{seen:?}");
        assert!(seen[0].contains("shopping list 2.txt") && seen[0].ends_with("milk\nbread"), "{}", seen[0]);
    }
    assert!(!b.asked()[0].contains("begins: screen of"), "no app is needed: {}", b.asked()[0]);
    assert_eq!(b.last("undo that"), done("It is gone."));
    assert_eq!(home.names("Desktop"), ["shopping list.txt"]);
    assert_eq!(home.names("Trash"), ["shopping list 2.txt"]);
}

/// The model that talks says what is wanted, then the same one fills in the notes, and one card says what it is before anything is written.
#[test]
fn music_becomes_a_file_after_a_yes() {
    let tool = r#"{"say":"","do":"write_music","about":"a dark trap beat","place":"desktop"}"#;
    let notes = r#"{"name":"Night","what":"beat","bpm":140,"root":"A","mode":"minor","kick":"x......x..x.....","snare":"........x.......","hat":"x.x.x.x.x.x.x.x.","chords":[1,6,3,7],"bass":["1------1..1-----","1------1..6-5---"],"lead":["................","................"]}"#;
    let (b, home) = bench("music", &[tool, notes, &claims("It is on your desktop.", "done"), UNDO, &claims("It is gone.", "done")], &[]);
    let seen = cards(&b, crate::Answer::Once, || ());
    assert_eq!(b.last("make me a midi of a dark trap beat"), done("It is on your desktop."));
    assert_eq!(home.names("Desktop"), ["Night.mid"]);
    let card = lock(&seen)[0].clone();
    assert!(card.contains("Night.mid") && card.contains("drums, bass, chords at 140 beats per minute"), "{card}");
    assert!(b.asked()[1].contains("You compose short pieces") && b.asked()[1].contains("a dark trap beat"));
    assert_eq!(b.last("undo that"), done("It is gone."));
    assert!(home.names("Desktop").is_empty());
}

#[test]
fn music_that_cannot_be_played_writes_nothing() {
    let tool = r#"{"say":"","do":"write_music","about":"a melody","place":"desktop"}"#;
    let silent = r#"{"name":"Night","what":"melody","bpm":140,"root":"A","mode":"minor","kick":"x......x..x.....","snare":"........x.......","hat":"x.x.x.x.x.x.x.x.","chords":[1,6,3,7],"bass":["1------1..1-----","1------1..6-5---"],"lead":["................","................"]}"#;
    let (b, home) = bench("music-none", &[tool, silent, silent, &claims("It did not work.", "not done")], &[]);
    let seen = cards(&b, crate::Answer::Once, || ());
    b.last("make me a midi of a melody");
    assert!(home.names("Desktop").is_empty() && lock(&seen).is_empty());
}

#[test]
fn a_no_writes_nothing() {
    let (b, home) = bench("write-no", &[WRITE, &claims("I did not write it.", "not done")], &[]);
    cards(&b, crate::Answer::No, || ());
    b.last(WRITE_WISH);
    assert!(home.names("Desktop").is_empty());
}

#[test]
fn undo_refuses_if_a_name_is_taken_now() {
    let (is_done, is_not) = (claims("They are renamed.", "done"), claims("I could not undo it.", "not done"));
    let (b, home) = bench("undo-taken", &[PICTURES, RENAME, &is_done, UNDO, &is_not], &PHOTOS);
    let seen = cards(&b, crate::Answer::Once, || ());
    b.last(RENAME_WISH);
    home.put("Desktop/IMG_2.jpg", "a new one");
    assert_eq!(b.last("undo that"), done("I could not undo it."));
    assert_eq!(lock(&seen).len(), 1, "nothing to ask about");
    assert_eq!(home.names("Desktop"), ["Beach 1.jpg", "Beach 2.jpg", "Beach 3.jpg", "IMG_2.jpg"]);
    assert_eq!(home.holds("Desktop/IMG_2.jpg"), "a new one");
}

/// "Rename them", in the next task of the talk, and once more: the numbers stay with their files.
#[test]
fn the_numbers_stay_with_the_files_that_were_renamed() {
    let again = r#"{"say":"","do":"rename_files","files":"f1, f2, f3","pattern":"Sun {n}"}"#;
    let (is_found, is_done) = (claims("There they are.", "nothing"), claims("They are renamed.", "done"));
    let (b, home) = bench("again", &[PICTURES, &is_found, RENAME, &is_done, again, &is_done], &PHOTOS);
    cards(&b, crate::Answer::Once, || ());
    b.last("find my photos on the desktop");
    assert_eq!(b.last("rename them to Beach"), done("They are renamed."));
    assert_eq!(home.names("Desktop"), NEW_NAMES);
    assert_eq!(b.last("now rename them to Sun"), done("They are renamed."));
    assert_eq!(home.names("Desktop"), ["Sun 1.jpg", "Sun 2.jpg", "Sun 3.jpg"]);
}

/// A day later, in an editor: that "undo" is for the editor.
#[test]
fn undo_in_a_new_talk_is_for_the_app() {
    let (b, home) = bench("later-undo", &[PICTURES, RENAME, &claims("They are renamed.", "done"), &says("Well.")], &PHOTOS);
    cards(&b, crate::Answer::Once, || ());
    b.last(RENAME_WISH);
    *lock(&b.answers.talk) = Talk::default();
    b.last("undo that");
    assert!(!b.asked().last().unwrap().contains("undo_changes"), "{}", b.asked().last().unwrap());
    assert_eq!(home.names("Desktop"), NEW_NAMES);
}

#[test]
fn finding_is_not_renaming() {
    let is_done = claims("I renamed them.", "done");
    let (b, home) = bench("only-found-them", &[PICTURES, &is_done, &is_done, &is_done], &PHOTOS);
    assert!(matches!(b.last(RENAME_WISH), Phase::NotDone(_)));
    assert_eq!(home.names("Desktop"), OLD_NAMES);
}

#[test]
fn the_tools_are_only_offered_when_the_words_ask_for_them() {
    let offers = |asked: &str| ["rename_files", "move_files", "write_file", "undo_changes"].map(|tool| asked.contains(tool));
    for (wish, expected) in
        [("what time is it", [false; 4]), ("write a poem", [false; 4]), ("undo that", [false; 4]), (WRITE_WISH, [false, false, true, false])]
    {
        let (b, _) = bench("offered", &[&says("Well.")], &PHOTOS);
        b.last(wish);
        assert_eq!(offers(&b.asked()[0]), expected, "{wish}: {}", b.asked()[0]);
    }
}

/// "Now go open that file", right after it had written it: it went through the file picker of the app in front, chose the folder, and put the whole desktop in
/// place of the work that was open there.
#[test]
fn a_file_it_has_just_written_is_opened_as_itself_and_by_no_picker() {
    let (b, home) = bench("open-written", &[WRITE, &claims("It is written.", "done"), &says("Okay.")], &["Desktop/shopping bag.jpg"]);
    let seen = cards(&b, crate::Answer::Once, || ());
    from_here(&b, WRITE_WISH);
    // Something harmless in between changes nothing.
    from_here(&b, "thank you");
    let asked = b.asked().len();
    b.screen.log();
    let written = home.0.join("Desktop/shopping list.txt");
    for wish in ["Okay, now go open that file in my screen.", "open it", "can you open the note for me please", "show me that file", "open the shopping list"] {
        b.screen.world().tree.window.as_mut().unwrap().title = "shopping list.txt".into();
        let end = from_here(&b, wish);
        assert_eq!(
            b.screen.log().iter().filter(|line| line.starts_with("open file")).collect::<Vec<_>>(),
            [&format!("open file {}", written.display())],
            "{wish}"
        );
        assert!(matches!(&end, Phase::Done(text) if text.contains("shopping list.txt")), "{wish}: {end:?}");
    }
    // It is only called open if it is there to be seen.
    b.screen.world().tree.window.as_mut().unwrap().title = "Something else".into();
    assert!(matches!(from_here(&b, "open that file"), Phase::Unconfirmed(_)));
    assert_eq!((b.asked().len(), lock(&seen).len()), (asked, 1), "no model, and no card but the one for writing");
    assert!(b.screen.log().iter().all(|line| !line.starts_with("press")), "nothing in the app in front is touched");
}

/// Everything that is not surely about that file goes the way of every other order.
#[test]
fn an_order_for_something_else_opens_no_file_by_itself() {
    let all = [
        "open Safari",
        "open that file in Preview",
        "open the second tab",
        "open the recipe for bread",
        "open it and read it to me",
        "don't open it",
        "open a new file",
    ];
    thread::scope(|scope| {
        for (number, wish) in all.into_iter().enumerate() {
            scope.spawn(move || {
                let (b, _) = bench(&format!("open-other-{number}"), &[WRITE, &claims("It is written.", "done"), &says("No."), &says("No."), &says("No.")], &[]);
                cards(&b, crate::Answer::Once, || ());
                from_here(&b, WRITE_WISH);
                let asked = b.asked().len();
                b.screen.log();
                from_here(&b, wish);
                assert!(b.asked().len() > asked && b.screen.log().iter().all(|line| !line.starts_with("open file")), "{wish}");
            });
        }
    });
    // Nothing was written or found, or it is gone.
    let (b, home) = bench("open-gone", &[WRITE, &claims("It is written.", "done"), &says("No."), &says("No.")], &[]);
    cards(&b, crate::Answer::Once, || ());
    from_here(&b, WRITE_WISH);
    fs::remove_file(home.0.join("Desktop/shopping list.txt")).unwrap();
    b.screen.log();
    from_here(&b, "open that file");
    assert!(b.screen.log().iter().all(|line| !line.starts_with("open file")));
}

/// "Unless there is already one", and a card came up for "shopping list 2". Nobody had said why it was a second one.
#[test]
fn a_note_that_is_only_wanted_if_there_is_none_is_not_written_twice() {
    let there = ["Desktop/shopping list.txt"];
    for (number, wish) in [
        "write a note with milk and bread and save it on my desktop, unless there is already one",
        "write a shopping list with milk and bread on my desktop if there isn't one yet",
        "write a text file called shopping list on the desktop, but only if it doesn't exist already",
    ]
    .into_iter()
    .enumerate()
    {
        let (b, home) = bench(&format!("write-unless-{number}"), &[WRITE, &claims("There is one already.", "not done")], &there);
        let seen = cards(&b, crate::Answer::Once, || ());
        from_here(&b, wish);
        assert_eq!((home.names("Desktop"), lock(&seen).len()), (vec!["shopping list.txt".to_string()], 0), "{wish}");
        assert!(b.asked()[1].contains("is there already"), "{}", b.asked()[1]);
        // With none there it is written like any other.
        let (b, home) = bench(&format!("write-unless-none-{number}"), &[WRITE, &claims("It is written.", "done")], &[]);
        cards(&b, crate::Answer::Once, || ());
        from_here(&b, wish);
        assert_eq!(home.names("Desktop"), ["shopping list.txt"], "{wish}");
    }
    // Without such words a second one is made, and the card says why it is called so.
    let (b, home) = bench("write-second", &[WRITE, &claims("It is written.", "done")], &there);
    let seen = cards(&b, crate::Answer::Once, || ());
    from_here(&b, WRITE_WISH);
    assert_eq!(home.names("Desktop"), ["shopping list 2.txt", "shopping list.txt"]);
    assert!(lock(&seen)[0].contains("\"shopping list.txt\" is there already"), "{:?}", lock(&seen));
}

/// It had looked for it and found just this one, and then took the long way, which waited for eight seconds.
#[test]
fn that_file_is_also_the_only_one_it_has_just_found() {
    let found = |names: &[&str]| {
        let (b, home) = bench(&format!("open-found-{}", names.len()), &[PDFS, &claims("There it is.", "done"), &says("Which one?")], names);
        from_here(&b, "is there a pdf on my desktop?");
        let asked = b.asked().len();
        b.screen.log();
        b.screen.world().tree.window.as_mut().unwrap().title = "march.pdf".into();
        let end = from_here(&b, "okay, open that file");
        let opened: Vec<_> = b.screen.log().into_iter().filter(|line| line.starts_with("open file")).collect();
        (end, opened, b.asked().len() - asked, home)
    };
    let (end, opened, asked, home) = found(&["Desktop/march.pdf"]);
    assert_eq!((opened, asked), (vec![format!("open file {}", home.0.join("Desktop/march.pdf").display())], 0), "{end:?}");
    // Of two nobody knows which one is meant.
    let (_, opened, asked, _) = found(&["Desktop/march.pdf", "Desktop/april.pdf"]);
    assert!(opened.is_empty() && asked > 0);
}

/// "Close the text editor", and one of its two windows stayed.
#[test]
fn closing_an_app_closes_all_of_it_and_asks_first_if_there_is_more_than_one_window() {
    use crate::{Asks, Reply};
    // How many windows there are, what is answered, and whether the app quits without a model.
    for (number, (app, many, answer, quits)) in [
        ("TextEdit", Some(1), None, true),
        ("TextEdit", None, None, true),
        ("TextEdit", Some(2), Some("yes, all of them"), true),
        ("Mail", Some(5), Some("no, only the one in front"), false),
        // All that is open in a browser does not go for that.
        ("Brave Browser", Some(1), None, false),
    ]
    .into_iter()
    .enumerate()
    {
        let b = Bench::new(&format!("close-app-{number}"), bold(), &[&says("All right."), &says("All right.")]);
        let id = AppId(if app == "Brave Browser" { "com.brave.Browser".into() } else { format!("test.{app}") });
        {
            let mut world = b.screen.world();
            (world.tree.app.id, world.tree.app.name) = (id.clone(), app.into());
            world.front = world.tree.app.clone();
            world.installed = vec![(id, app.into(), "/Applications/x.app".into())];
            world.windows_open = many;
        }
        let (approvals, questions) = (b.approvals.clone(), Arc::new(Mutex::new(vec![])));
        let notes = questions.clone();
        b.approvals.on_change(move || {
            let Some(card) = approvals.card() else { return };
            let Asks::Question(question) = &card.asks else { return };
            lock(&notes).push(question.text.clone());
            let approvals = approvals.clone();
            thread::spawn(move || {
                approvals.shown(card.number);
                approvals.reply(card.number, Reply::Words(answer.unwrap_or("no").into()));
            });
        });
        from_here(&b, &format!("close {app} on my screen"));
        let (did, asked) = (b.did(), lock(&questions).clone());
        assert_eq!(did.contains(&format!("quit {app}")), quits, "{app} {many:?}: {did:?}");
        assert_eq!(asked.len(), usize::from(answer.is_some()), "{asked:?}");
        assert!(asked.iter().all(|text| text.contains(&format!("{app} has {} windows open", many.unwrap()))), "{asked:?}");
    }
}

/// Asked whether all windows should go, somebody said something that was neither. One window was closed, and "Closed the text editor." was said although it was still open.
#[test]
fn an_answer_that_is_neither_closes_nothing_and_says_so() {
    use crate::{Asks, Reply};
    for (number, (app, answer)) in
        [("TextEdit", Reply::Words("You decide.".into())), ("Mail", Reply::Words("no".into())), ("Mail", Reply::Words("what do you mean?".into()))]
            .into_iter()
            .enumerate()
    {
        let b = Bench::new(&format!("close-neither-{number}"), bold(), &[&says("Closed it.")]);
        let id = AppId(format!("test.{app}"));
        {
            let mut world = b.screen.world();
            (world.tree.app.id, world.tree.app.name) = (id.clone(), app.into());
            world.front = world.tree.app.clone();
            world.installed = vec![(id, app.into(), "/Applications/x.app".into())];
            world.windows_open = Some(2);
        }
        let approvals = b.approvals.clone();
        b.approvals.on_change(move || {
            let Some(card) = approvals.card() else { return };
            let Asks::Question(_) = &card.asks else { return };
            let (approvals, answer) = (approvals.clone(), answer.clone());
            thread::spawn(move || {
                approvals.shown(card.number);
                approvals.reply(card.number, answer);
            });
        });
        let end = from_here(&b, &format!("close {app}"));
        assert!(matches!(&end, Phase::NotDone(text) if text.contains(app) && text.contains("2 windows")), "{app}: {end:?}");
        assert!(b.asked().is_empty() && !b.did().contains(&format!("quit {app}")), "{app}: the model is not asked, and nothing is closed");
    }
}
