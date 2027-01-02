//! "Open that file", when it is known which one: the one Helios has just written or moved, or one of those that were found, by its name. It is opened as
//! itself, in the app the system has for it, like a double click. Nothing is looked for in the app in front: that one is the user's, and something else may
//! come up in place of their work.
use super::*;

/// For so long "that file" is the one that was written or moved last.
const STILL_MEANT: Duration = Duration::from_secs(600);

impl Answers {
    /// None: this is no such order, or nobody can be sure which file is meant. Then it goes the way of every other.
    pub(super) fn open_known_file(&self, task: &NewTask, screen: Option<&Screen>, record: &mut Record, stop: StopToken) -> Result<Option<Phase>, Problem> {
        let (Some(screen), Some(files), Some(what)) = (screen, self.hands.files(), looks::opens_a_file(&task.request)) else { return Ok(None) };
        let Some(file) = self.known_file(&what) else { return Ok(None) };
        // The same one, and still there.
        if file.is_folder || !files.look(&file.path).is_ok_and(|now| now.which == file.which) {
            return Ok(None);
        }
        let name = helios_actions::text::clean(&file.name());
        self.journal.note("helios", || "opens the file that is meant as itself, without a model".into());
        let opened = screen.open_file(&file.path, task, &task.request, stop)?;
        if opened.instead.is_some() {
            return Ok(None); // they want something else, and that is for the model
        }
        let is_opened = !matches!(opened.verdict, Some(Verdict::Refused | Verdict::Declined));
        record.did(trace::Kind::OpenFile, None, if is_opened { trace::End::Worked } else { trace::End::Failed });
        let end = match opened.verdict {
            Some(Verdict::Declined) => Phase::NotDone(format!("All right, I did not open \"{name}\".")),
            Some(Verdict::Refused) => Phase::NotDone(format!("I could not open \"{name}\". {}", opened.line)),
            _ => match self.shown_in(screen, &file, stop)? {
                Some(app) => Phase::Done(format!("\"{name}\" is open in {app}.")),
                None => Phase::Unconfirmed(format!("I have opened \"{name}\", but I do not see it in front.")),
            },
        };
        lock(&self.talk).by_user += &format!("{}\n", task.request);
        let claims = if is_opened { Claim::Done } else { Claim::NotDone };
        self.keep(Message::new(Speaker::User, task.request.clone()), record, (end.text(), claims), None);
        Ok(Some(end))
    }

    fn known_file(&self, what: &looks::ThatFile) -> Option<helios_platform::files::File> {
        match what {
            looks::ThatFile::Last => {
                lock(&self.changed_at).filter(|at| at.elapsed() < STILL_MEANT)?;
                match &*lock(&self.changed) {
                    Some(Done::Wrote(file)) => Some(file.clone()),
                    // Of several nobody knows which one is meant.
                    Some(Done::Moved { plan, .. }) if plan.steps.len() == 1 => {
                        let talk = lock(&self.talk);
                        let numbers = talk.shelf.numbers();
                        numbers.iter().filter_map(|number| talk.shelf.get(*number)).find(|file| file.path == plan.steps[0].to).cloned()
                    }
                    _ => None,
                }
            }
            looks::ThatFile::Named(words) => {
                let talk = lock(&self.talk);
                let numbers = talk.shelf.numbers();
                let is_it = |file: &&helios_platform::files::File| {
                    let name = file.path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
                    let name: Vec<_> = name.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
                    // All of its name, and nothing else: "the shopping list" is not "shopping bag".
                    !name.is_empty() && name == *words
                };
                let mut found = numbers.iter().filter_map(|number| talk.shelf.get(*number)).filter(is_it);
                found.next().filter(|_| found.next().is_none()).cloned()
            }
        }
    }

    /// The app in which it can be seen now. It takes a moment to come up.
    fn shown_in(&self, screen: &Screen, file: &helios_platform::files::File, stop: StopToken) -> Result<Option<String>, Problem> {
        const COMES_UP: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 4000 });
        let stem = file.path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let (hand, end) = (&screen.hand, Instant::now() + COMES_UP);
        loop {
            self.signal.check(stop)?;
            let front = hand.apps.front().filter(|front| front.pid != hand.own_pid && !is_own(front.pid));
            let scene = front.and_then(|front| hand.read(&front).ok());
            let is_it = |scene: &crate::scene::Scene| scene.tree.window.as_ref().is_some_and(|window| window.title.to_lowercase().contains(&stem));
            if let Some(scene) = scene.filter(is_it) {
                return Ok(Some(helios_actions::text::clean(&scene.tree.app.name)));
            }
            if Instant::now() >= end {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 10 } else { 120 }));
        }
    }
}
