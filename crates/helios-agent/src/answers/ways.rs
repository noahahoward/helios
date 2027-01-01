//! Ways to search a site that were learned: going there at once, and learning them from what has just worked. Nothing of the wish or the
//! address goes into a log.
use super::*;
use crate::shortcuts::{self, Searched, Way};
use helios_core::{address::Address, settings::Key};
use helios_platform::Vault;

/// So long a page with results that was typed for may take after the task has ended.
const STILL_COMES: Duration = Duration::from_secs(2);

impl Answers {
    /// What the user wants searched, and how to get there. With what has been learned, as long as it may be used.
    pub(super) fn search_wanted(&self, request: &str, in_browser: bool) -> Option<sites::Find> {
        let shortcuts = self.shortcuts.as_ref().filter(|_| self.settings.get(&SAVE_ACTIONS));
        let mut learned = shortcuts.map(shortcuts::Shortcuts::usable).unwrap_or_default();
        let mut may_guess = false;
        if let Some(screen) = self.screen.as_ref().filter(|_| !learned.is_empty()) {
            let installed = screen.hand.apps.installed();
            let installed: Vec<&str> = installed.iter().map(|(_, name, _)| name.as_str()).collect();
            // "On Notes" is the app, and recipes that belong to another app are not looked for on the web.
            learned.retain(|one| !installed.iter().any(|app| Some(app.to_lowercase().as_str()) == one.site()));
            let place = self.net.as_ref().and_then(|net| net.place_for(request, &installed));
            may_guess = !installed.iter().any(|app| tools::is_named(app, request))
                && !looks::is_about_files(request)
                && place.is_none_or(|place| Group::of(&place.app) == Some(Group::Browser));
        }
        sites::find(request, in_browser, &learned, may_guess)
    }

    /// "No, that was wrong", right after a shortcut.
    pub(super) fn was_wrong(&self, request: &str) {
        let last = lock(&self.talk).last_way.take().filter(|(_, when)| when.elapsed() < GOES_ON);
        let says_so = looks::corrects(request) || request.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).any(|word| word == "wrong");
        if let (Some(shortcuts), Some((way, _))) = (&self.shortcuts, last)
            && says_so
        {
            shortcuts.failed(&way, habits::now());
            self.journal.note("helios", || "a learned shortcut was wrong".into());
        }
    }

    /// Opens the results with a learned way and looks whether they are there. The browser that shows them, or None: then the task goes on as if
    /// nothing had been learned.
    pub(super) fn try_way(
        &self,
        screen: &Screen,
        (find, way): (&sites::Find, &Way),
        request: &str,
        stop: StopToken,
        record: &mut Record,
    ) -> Result<Option<App>, Problem> {
        let Some(shortcuts) = &self.shortcuts else { return Ok(None) };
        let (call, began) = (Call::OpenPage(find.address.clone()), Instant::now());
        // The same rules as for every page that is opened.
        let told = self.carry_out(&call, &Known { by_user: request, outside: false, here: "", clock: None }, stop);
        let came = match told {
            Ok(told) if told.is_done => self.results_come(screen, way, &find.what, stop)?,
            Err(problem) if problem.code == ErrorCode::Stopped => return Err(problem),
            _ => Some((None, false)),
        };
        match came {
            Some((Some(browser), true)) => {
                self.journal.note("helios", || "used a learned shortcut".into());
                record.note("Opened the results with a learned shortcut.");
                record.deeds.used(&call, true, false);
                record.used(&call, None, trace::End::Worked);
                let millis = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
                shortcuts.worked(way, shortcuts::kind_before(request, &find.what).as_deref(), millis, habits::now());
                lock(&self.talk).last_way = Some((way.clone(), Instant::now()));
                Ok(Some(browser))
            }
            Some(_) => {
                self.journal.note("helios", || "a learned shortcut did not work, so the ordinary way".into());
                shortcuts.failed(way, habits::now());
                Ok(None)
            }
            // Nobody can see the page, so nothing is said about the way.
            None => Ok(None),
        }
    }

    /// The browser that shows these results, and whether they are no error. None if no page can be looked at.
    fn results_come(&self, screen: &Screen, way: &Way, what: &str, stop: StopToken) -> Result<Option<(Option<App>, bool)>, Problem> {
        let end = Instant::now() + crate::act::PAGE_COMES;
        let (mut has_looked, mut is_awake) = (false, false);
        loop {
            self.signal.check(stop)?;
            let front = screen.hand.apps.front().filter(|app| Group::of(&app.id.0) == Some(Group::Browser));
            if let Some(app) = front.filter(|app| screen.hand.may_control(app) && screen.hand.vault(app) == Vault::No) {
                if !std::mem::replace(&mut is_awake, true) {
                    screen.hand.wake(&app, stop)?;
                }
                if let Ok(scene) = screen.hand.read(&app) {
                    has_looked = true;
                    if way.shows(scene.page_in_front(), what) && !scene.is_loading() && !scene.is_cut_off() {
                        return Ok(Some((Some(app), !scene.is_no_page())));
                    }
                }
            }
            if Instant::now() >= end {
                return Ok(has_looked.then_some((None, false)));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// What was typed into a search field in this task, once the page with the results has had the time to come.
    pub(super) fn came_up(&self, seat: &mut Seat, stop: StopToken) -> Option<Searched> {
        let end = Instant::now() + STILL_COMES;
        while seat.searched.as_ref().is_some_and(Searched::is_on_its_way) && Instant::now() < end && self.signal.check(stop).is_ok() {
            if let Ok(scene) = seat.hand().read(&seat.work.app) {
                seat.notice(&scene);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        seat.searched.take()
    }

    /// A task has gone well. If words of it were searched for on a page, the site is searched like that the next time. `failed` has just not worked:
    /// that it was done by hand now proves nothing about the shorter address.
    pub(super) fn learn_way(&self, searched: Option<Searched>, request: &str, failed: Option<&Way>) {
        let may_learn = self.settings.get(&SAVE_ACTIONS) && self.settings.get(&KEEP_HISTORY) != KeepHistory::Never;
        let Some(shortcuts) = self.shortcuts.as_ref().filter(|_| may_learn) else { return };
        let Some((way, millis, typed)) = searched.and_then(|searched| searched.way(request)) else { return };
        // A server of the user's own is nobody's business, whatever its name.
        let is_own = ["outside.model.address", "outside.search.address"]
            .iter()
            .any(|name| Address::parse(&self.settings.get(&Key { name, fallback: String::new })).is_some_and(|own| own.host == way.host));
        if is_own || failed == Some(&way) {
            return;
        }
        shortcuts.worked(&way, shortcuts::kind_before(request, &typed).as_deref(), millis, habits::now());
        lock(&self.talk).last_way = Some((way, Instant::now()));
        self.journal.note("helios", || "learned a way to search a site".into());
    }
}
