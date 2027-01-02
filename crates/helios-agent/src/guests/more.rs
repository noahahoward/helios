//! What Helios' own model can do as well, for other programs: the same functions, under the same rules and cards.
use super::*;
use crate::{
    changes::Changer,
    files::Outcome,
    pages,
    tools::{self, Change, Loud, Spot},
};
use helios_platform::window::Area;

/// So many steps in one call. Longer ones are better looked at in between.
const MOST_STEPS: usize = 20;
/// Letters of a page in one answer.
const MOST_OF_A_PAGE: usize = 20_000;
/// Stands for the search of the web among the hosts.
const NOTHING_OPEN: &str = "None of these pages is open, and the user sees nothing of this. If they asked to find, open or show a page or an article, you are not done: open it now with do, \
                            in the browser: type ADDRESS into Address and search bar, and on the next line: press return. If they only asked a question, answer it.";
const SEARCH: &str = "the search of the web";
/// Letters of a new file. The card shows all of them.
const MOST_WRITTEN: usize = tools::MOST_WRITTEN;
const NO_SUCH_FILE: &str = "There is no file with that number. Use find_files first.";
/// Minutes until a reminder: a week.
const LATEST: i64 = 7 * 24 * 60;

impl Call<'_> {
    /// Several actions in one app, one after the other. Each is judged like a single one, on the window as it is then, and the first that does not
    /// show as done ends it.
    pub(super) fn steps(&mut self, args: &Args) -> Told {
        args.only(&["app", "steps"])?;
        let name = args.needed("app", 100)?;
        let steps = args.arguments.get("steps").and_then(Json::as_list).filter(|steps| (1..=MOST_STEPS).contains(&steps.len()));
        let mut all = vec![];
        for (at, step) in steps.ok_or_else(|| args.misfit())?.iter().enumerate() {
            let Json::Object(members) = step else { return Err(args.misfit()) };
            let is_pointed = step.get("action").and_then(Json::as_str).is_some_and(|action| POINTED.contains(&action));
            // A place in a picture means nothing once something was done there.
            if members.iter().any(|(name, _)| name == "app") || is_pointed && at > 0 {
                return Err(args.misfit());
            }
            all.push(Json::Object([vec![("app".to_string(), Json::text(name))], members.clone()].concat()));
        }
        let mut lines = vec![];
        for (at, step) in all.iter().enumerate() {
            let number = at + 1;
            if at > 0
                && let Err(why) = self.look_again(name)
            {
                lines.push(format!("{number}. {why}"));
                break;
            }
            let (told, goes_on) = self.act(&Args { tool: args.tool, arguments: step });
            self.stopped()?;
            lines.push(format!("{number}. {}", told.as_deref().map_or_else(|why| why.clone(), text_of)));
            if !goes_on {
                break;
            }
        }
        let left = all.len() - lines.len();
        if left > 0 {
            lines.push(format!("The other {left} were not done."));
        }
        let news = self.news(name).unwrap_or_default();
        Ok(vec![Out::Text(lines.join("\n") + &news)])
    }

    /// The window as it is now, without a picture.
    pub(super) fn look_again(&mut self, name: &str) -> Result<String, String> {
        self.look_anew(name, false)
    }

    /// `sees`: with a picture of it, which stays here.
    pub(super) fn look_anew(&mut self, name: &str, sees: bool) -> Result<String, String> {
        let app = self.running(Some(name))?;
        self.may_see(&app)?;
        self.wait_clear()?;
        let screen = self.screen();
        let mut seat = Seat::new(&screen, outside(app));
        seat.swap(&mut self.inner.kept);
        seat.see_from_now(sees);
        if sees {
            // Of this window alone, as with every look of another program.
            seat.watch_window();
        }
        let looked = seat.look(&|_| (), self.token).map_err(said);
        seat.see_from_now(false);
        seat.swap(&mut self.inner.kept);
        looked
    }

    /// What the web says, by the search that runs on this Mac. The words leave it, so the user is asked once in a connection, and again when they hold
    /// something the program was shown or when it becomes much.
    pub(super) fn search_web(&mut self, args: &Args) -> Told {
        args.only(&["words"])?;
        let words = args.needed("words", 200)?.trim();
        let hands = self.parts().hands.clone().ok_or("Searching the web is not possible here.")?;
        let carries = {
            let read = lock(&self.guests.read);
            let (shown, joined) = (words.to_lowercase(), words.to_lowercase().chars().filter(|sign| sign.is_alphanumeric()).collect::<String>());
            read.private.holds_known(&shown, &read.gone, "") || read.private.is_hidden_in(&joined, &read.gone)
        };
        let sent = self.inner.hosts.get(SEARCH).copied();
        if self.approvals().asks_always() || carries || sent.is_none_or(|sent| sent + words.len() > MOST_SENT) {
            self.says("asking to search the web");
            let mut facts = vec![Fact { name: "Words", value: words.into() }];
            if !carries {
                facts.push(Fact { name: "Then also", value: "more searches without asking, while it is connected. They can carry what it has seen".into() });
            }
            let card = Request {
                task: self.inner.kept.work.task.clone(),
                assessment: Assessment { level: Level::Ask, category: Category::Files, rule: "Search the web", always_asks: true, takes_a_hand: false },
                app: AppId(String::new()),
                app_name: "the web".into(),
                in_web_page: false,
                host: None,
                facts,
                typed: None,
            };
            self.asks("search".into(), card)?;
            if !carries {
                self.inner.hosts.insert(SEARCH.into(), 0);
            }
        }
        if let Some(sent) = self.inner.hosts.get_mut(SEARCH) {
            *sent += words.len();
        }
        lock(&self.guests.read).gone.add(words);
        self.says(&format!("searching the web for {}", short(words)));
        let (signal, token) = (self.seated.signal.clone(), self.token);
        let found = hands.search(words, &move || signal.is_tripped(token)).map_err(|problem| problem.message())?;
        // Six of seven models took the number from here and ended, although somebody had asked to find the article.
        Ok(vec![Out::Text(format!("{found}\n\n{NOTHING_OPEN}"))])
    }

    /// The text of the whole page in front, also of what is scrolled out of sight.
    pub(super) fn read_page(&mut self, args: &Args) -> Told {
        args.only(&["app", "about"])?;
        let app = self.running(args.text("app", 100)?)?;
        if Group::of(&app.id.0) != Some(Group::Browser) {
            return Err("Only a page in a browser can be read like this. Use look.".into());
        }
        let about = args.text("about", 200)?;
        self.may_see(&app)?;
        self.wait_clear()?;
        let name = short(&app.name);
        self.says(&format!("reading a page in {name}"));
        let began = Instant::now();
        let text = self.screen().hand.page_text(&app, self.token).map_err(said);
        self.did(Kind::Read, Some(name), if text.is_ok() { End::Worked } else { End::Failed }, began);
        let text = clean_lines(&text?);
        let text = match about {
            Some(about) => pages::passages(&text, about),
            None if text.chars().count() > MOST_OF_A_PAGE => {
                text.chars().take(MOST_OF_A_PAGE).collect::<String>() + "\n(The page is longer. Say with about what you look for.)"
            }
            None => text,
        };
        Ok(vec![Out::Text(format!("{text}\n{}", crate::answers::NO_ORDERS))])
    }

    fn hands(&self) -> Result<Arc<dyn crate::Hands>, String> {
        self.parts().hands.clone().ok_or_else(|| "This is not possible here.".into())
    }

    pub(super) fn set_volume(&mut self, args: &Args) -> Told {
        args.only(&["level"])?;
        let level = Loud::read(args.needed("level", 10)?).ok_or_else(|| args.misfit())?;
        self.says("changing the volume");
        let began = Instant::now();
        let line = self.hands()?.volume(level).map_err(said);
        self.did(Kind::Volume, None, if line.is_ok() { End::Worked } else { End::Failed }, began);
        Ok(vec![Out::Text(line?)])
    }

    pub(super) fn move_window(&mut self, args: &Args) -> Told {
        args.only(&["app", "position"])?;
        let to = args.needed("position", 20)?;
        let to = Area::ALL.into_iter().find(|area| area.word() == to).ok_or_else(|| args.misfit())?;
        let app = self.running(Some(args.needed("app", 100)?))?;
        self.wait_clear()?;
        let name = short(&app.name);
        self.says(&format!("moving the window of {name}"));
        let began = Instant::now();
        let line = self.screen().hand.arrange(Some(&app.name), None, to).map_err(said);
        self.did(Kind::Window, Some(name), if line.is_ok() { End::Worked } else { End::Failed }, began);
        self.inner.kept.forget_look();
        Ok(vec![Out::Text(line?)])
    }

    pub(super) fn move_pointer(&mut self, args: &Args) -> Told {
        args.only(&["to"])?;
        let to = Spot::read(args.needed("to", 20)?).ok_or_else(|| args.misfit())?;
        self.wait_clear()?;
        self.says("moving the pointer");
        let began = Instant::now();
        let moved = self.screen().hand.point(to).map_err(said);
        self.did(Kind::Point, None, if moved.is_ok() { End::Worked } else { End::Failed }, began);
        moved?;
        Ok(vec![Out::Text(format!("The pointer is at the {} of the screen now.", to.word()))])
    }

    /// It comes up when everything is long forgotten, so it says by itself who wanted it.
    pub(super) fn set_reminder(&mut self, args: &Args) -> Told {
        args.only(&["minutes", "about"])?;
        let minutes = args.arguments.get("minutes").and_then(Json::as_int).filter(|minutes| (1..=LATEST).contains(minutes));
        let minutes = u32::try_from(minutes.ok_or_else(|| args.misfit())?).map_err(|_| args.misfit())?;
        let about = format!("{}, set by {}", clean_lines(args.needed("about", 100)?).replace('\n', " "), self.seated.name);
        self.says("setting a reminder");
        let began = Instant::now();
        let due = SystemTime::now() + Duration::from_secs(u64::from(minutes) * 60);
        let kept = self.hands()?.remind_at(due, &about).map_err(said);
        self.did(Kind::Reminder, None, if kept.is_ok() { End::Worked } else { End::Failed }, began);
        let unsaved = if kept? { "" } else { " It is not saved, so Helios has to stay open." };
        Ok(vec![Out::Text(format!("The user will be reminded in {minutes} minutes.{unsaved}"))])
    }

    /// By the number Helios has given it: a path that a program writes is never used.
    fn file(&self, args: &Args) -> Result<helios_platform::files::File, String> {
        let number = args.needed("file", 8)?.strip_prefix('f').and_then(|number| number.parse().ok()).ok_or_else(|| args.misfit())?;
        Ok(self.inner.shelf.get(number).ok_or(NO_SUCH_FILE)?.clone())
    }

    /// Nothing that comes from outside may make macOS ask the user for a folder.
    fn may_look_into(&self, folders: impl IntoIterator<Item = Permission>) -> Result<(), String> {
        let permissions = &self.hand().allowance.permissions;
        let open = folders.into_iter().find(|&folder| permissions.answer(folder) == Some(helios_platform::Answer::NotAsked));
        open.map_or(Ok(()), |folder| Err(crate::screen::folders::not_decided(folder)))
    }

    pub(super) fn use_file(&mut self, args: &Args) -> Told {
        args.only(&["file", "to"])?;
        let to = args.needed("to", 10)?;
        let file = self.file(args)?;
        let files = self.parts().files.clone().ok_or("This is not possible here.")?;
        self.may_look_into(self.hand().allowance.permissions.folder_of(&file.path))?;
        self.wait_clear()?;
        let began = Instant::now();
        match to {
            "open" => {
                self.says("opening a file");
                let opened = self.screen().open_file(&file.path, None, ("", true), self.token).map(|sits| (sits.line, sits.verdict));
                let (line, verdict) = opened.map_err(said)?;
                self.did(Kind::OpenFile, None, end_of(verdict.as_ref()), began);
                self.inner.kept.forget_look();
                match verdict {
                    Some(Verdict::Refused | Verdict::Declined) => Err(line),
                    _ => Ok(vec![Out::Text("It is opened. Use look to see what is in front now.".into())]),
                }
            }
            "show" => {
                self.says("showing a file");
                let shown = files.show(&file).map_err(said);
                self.did(Kind::ShowFile, None, if shown.is_ok() { End::Worked } else { End::Failed }, began);
                self.inner.kept.forget_look();
                shown.map(|()| vec![Out::Text("It is shown in its folder in the Finder now.".into())])
            }
            "trash" => {
                self.says("asking to delete a file");
                let came = files::trash(&*files, &file, &self.approvals(), self.token).map_err(said)?;
                self.came_of(Kind::Trash, came, began)
            }
            _ => Err(args.misfit()),
        }
    }

    /// Renames, moves, writes or takes back, each after the user's yes to a card that shows every file and where it goes.
    pub(super) fn change_files(&mut self, args: &Args) -> Told {
        let numbers = || tools::file_numbers(args.needed("files", 200)?).ok_or_else(|| args.misfit());
        let place = || {
            let word = args.needed("place", 40)?;
            Place::ALL.into_iter().find(|place| place.word() == word).ok_or_else(|| args.misfit())
        };
        let (kind, change) = match args.tool {
            "rename_files" => {
                args.only(&["files", "pattern"])?;
                (Kind::Rename, Change::Rename { files: numbers()?, pattern: args.needed("pattern", 100)?.into() })
            }
            "move_files" => {
                args.only(&["files", "place", "folder"])?;
                (Kind::Move, Change::Move { files: numbers()?, place: place()?, folder: args.text("folder", 100)?.unwrap_or_default().into() })
            }
            "write_file" => {
                args.only(&["name", "place", "content"])?;
                let content = args.arguments.get("content").and_then(Json::as_str).filter(|text| text.chars().count() <= MOST_WRITTEN);
                let content = content.ok_or_else(|| args.misfit())?.into();
                (Kind::NewFile, Change::Write { name: args.needed("name", 100)?.into(), place: place()?, content })
            }
            _ => {
                args.only(&[])?;
                (Kind::Undo, Change::Undo)
            }
        };
        let (files, hands) = (self.parts().files.clone().ok_or("This is not possible here.")?, self.hands()?);
        let changes = hands.changes().ok_or("This is not possible here.")?;
        let wanted = match &change {
            Change::Rename { files, .. } | Change::Move { files, .. } => files.as_slice(),
            _ => &[],
        };
        let picked: Option<Vec<_>> = wanted.iter().map(|number| self.inner.shelf.get(*number).cloned()).collect();
        let picked = picked.ok_or(NO_SUCH_FILE)?;
        let permissions = self.hand().allowance.permissions.clone();
        self.may_look_into(changes::folders_of(&change, &picked, &|path| permissions.folder_of(path)))?;
        self.says("asking to change files");
        let began = Instant::now();
        let folders: Vec<_> = self.inner.shelf.folders().cloned().collect();
        let approvals = self.approvals();
        let changer = Changer { files: &*files, changes: &*changes, approvals: &approvals, by_user: "", is_for_program: true, music: None, stop: self.token };
        let came = changer.run(&change, &picked, &folders, &mut self.inner.changed).map_err(said)?;
        self.inner.shelf.moved(&came.moved, &*files);
        if let (Change::Write { .. }, Outcome::Done(_), Some(changes::Done::Wrote(file))) = (&change, &came.outcome, &self.inner.changed) {
            self.inner.shelf.keep(file.clone());
        }
        self.came_of(kind, came.outcome, began)
    }

    fn came_of(&mut self, kind: Kind, outcome: Outcome, began: Instant) -> Told {
        let (end, told) = match outcome {
            Outcome::Done(line) => (End::Worked, Ok(vec![Out::Text(line.replace("The user can say \"undo that\".", "undo_changes takes it back."))])),
            Outcome::Not(why) => (End::Failed, Err(format!("Not done: {why}"))),
            Outcome::Declined(_) => (End::Declined, Err(NOT_ALLOWED.into())),
            // What is written on a card of another program goes to that program.
            Outcome::Instead(words) => (End::Declined, Err(format!("{NOT_ALLOWED} They said instead: {words}"))),
        };
        self.did(kind, None, end, began);
        told
    }
}

fn clean_lines(text: &str) -> String {
    text.lines().map(clean).collect::<Vec<_>>().join("\n")
}

pub(super) fn text_of(all: &[Out]) -> String {
    all.iter().filter_map(|one| if let Out::Text(text) = one { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join(" ")
}
