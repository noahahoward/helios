//! Ways to search a site that were learned: going there at once, and learning them from what has just worked. Nothing of the wish or the
//! address goes into a log.
use super::*;
use crate::{
    needs_user,
    scene::Scene,
    shortcuts::{self, Searched, Way},
};
use helios_core::{address::Address, settings::Key};
use helios_platform::Vault;

/// So long a page with results that was typed for may take after the task has ended.
/// The longest wait for a page that the browser is still loading. Some sites take seven seconds for their first word.
const LOADS_AT_MOST: Duration = Duration::from_secs(if cfg!(test) { 6 } else { 15 });
const STILL_COMES: Duration = Duration::from_secs(2);

/// What came of opening a page of results.
pub(super) enum Reached {
    /// A built-in way: it is not looked after.
    /// Opened, and nobody could see what has come.
    Opened,
    Shown(App),
    /// The user has to sign in or pass a check there first.
    Waits(App),
    /// The way did not do, so the task goes on as if nothing had been learned.
    Not,
    /// The user did not want it.
    Refused,
}

enum Came {
    There(App, Box<Scene>),
    /// With whether that was in a private window. Where nothing can be told about it, it counts as one.
    Not {
        is_private: bool,
    },
    Unseen,
}

/// The part of a host that all pages of one site share: "en.m.wikipedia.org" and "wikipedia.org" are one, and so are two below "bbc.co.uk".
fn of_site(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').collect();
    let is_short = |part: &str| part.len() <= 3;
    let count = if parts.len() > 2 && parts[parts.len() - 2..].iter().all(|part| is_short(part)) { 3 } else { 2 };
    parts[parts.len().saturating_sub(count)..].join(".")
}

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

    /// Whether anything about a way may be kept.
    fn may_keep_ways(&self) -> bool {
        self.settings.get(&SAVE_ACTIONS) && self.settings.get(&KEEP_HISTORY) != KeepHistory::Never
    }

    /// A way that did not do: it is left alone, and counted where that may be.
    fn did_not_work(&self, way: &Way, is_private: bool) {
        let Some(shortcuts) = &self.shortcuts else { return };
        if self.may_keep_ways() && !is_private {
            shortcuts.failed(way, habits::now());
        } else {
            shortcuts.leave(way);
        }
    }

    /// "No, that was wrong", right after a shortcut.
    pub(super) fn was_wrong(&self, request: &str) {
        let last = lock(&self.talk).last_way.take().filter(|(_, when)| when.elapsed() < GOES_ON);
        let says_so = looks::corrects(request) || request.to_lowercase().split(|sign: char| !sign.is_alphanumeric()).any(|word| word == "wrong");
        if let Some((way, _)) = last.filter(|_| says_so) {
            // Not private: a way that was taken in a private window is never the last one.
            self.did_not_work(&way, false);
            self.journal.note("helios", || "a learned shortcut was wrong".into());
        }
    }

    /// Whoever wants to be asked before every step is asked before the program opens a page by itself. False: not a yes, and then nothing
    /// else is done for it either.
    pub(super) fn agrees_to_open(&self, call: &Call, task: &NewTask, stop: StopToken, record: &mut Record) -> Result<bool, Problem> {
        let Some(screen) = self.screen.as_ref().filter(|screen| screen.hand.approvals.asks_always()) else { return Ok(true) };
        let answer = screen.hand.approvals.ask(step_request(call), stop);
        self.signal.check(stop)?;
        if answer.is_yes() {
            return Ok(true);
        }
        record.deeds.is_declined = true;
        record.used(call, None, trace::End::Declined);
        record.note(&format!("{}: the user did not want this step", call.words()));
        // What they wrote on the card in place of a yes is their next order.
        if let crate::Answer::Instead(words) = answer {
            self.add(NewTask { request: words, ..task.clone() });
        }
        Ok(false)
    }

    /// Opens the results with a learned way and looks whether they are there.
    pub(super) fn try_way(
        &self,
        screen: &Screen,
        (find, way): (&sites::Find, &Way),
        task: &NewTask,
        stop: StopToken,
        record: &mut Record,
    ) -> Result<Reached, Problem> {
        let call = Call::OpenPage(find.address.clone());
        if !self.agrees_to_open(&call, task, stop, record)? {
            return Ok(Reached::Refused);
        }
        let began = Instant::now();
        // The same rules as for every page that is opened.
        let told = self.carry_out(&call, &Known { by_user: &task.request, outside: false, here: "", clock: None }, &|_| (), stop);
        let came = match told {
            Ok(told) if told.is_done => self.results_come(screen, way, &find.what, stop)?,
            Err(problem) if problem.code == ErrorCode::Stopped => return Err(problem),
            _ => Came::Not { is_private: true },
        };
        let (browser, scene) = match came {
            Came::There(browser, scene) => (browser, scene),
            Came::Not { is_private } => {
                self.journal.note("helios", || "a learned shortcut did not work, so the ordinary way".into());
                self.did_not_work(way, is_private);
                return Ok(Reached::Not);
            }
            // Nobody can see the page, so nothing is said about the way.
            Came::Unseen => return Ok(Reached::Not),
        };
        // A sign-in or a check is the user's to pass, and says nothing about the way.
        if needs_user::needed(&scene.tree.elements).is_some() {
            return Ok(Reached::Waits(browser));
        }
        let is_private = shortcuts::is_secretive(&scene.tree);
        if scene.is_no_page() {
            self.journal.note("helios", || "a learned shortcut did not work, so the ordinary way".into());
            self.did_not_work(way, is_private);
            return Ok(Reached::Not);
        }
        self.journal.note("helios", || "used a learned shortcut".into());
        record.note("Opened the results with a learned shortcut.");
        record.deeds.used(&call, true, false);
        record.used(&call, None, trace::End::Worked);
        if let Some(shortcuts) = self.shortcuts.as_ref().filter(|_| !is_private) {
            if self.may_keep_ways() {
                let millis = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
                shortcuts.worked(way, shortcuts::kind_before(&task.request, &find.what).as_deref(), millis, habits::now());
            }
            lock(&self.talk).last_way = Some((way.clone(), Instant::now()));
        }
        Ok(Reached::Shown(browser))
    }

    /// Opens the results on a site that Helios knows from the beginning, and looks at what has come. Only what the browser shows counts: a page that wants
    /// the user first, or none at all, is no result.
    pub(super) fn try_site(&self, screen: &Screen, find: &sites::Find, task: &NewTask, stop: StopToken, record: &mut Record) -> Result<Reached, Problem> {
        if !self.go(&find.address, task, stop, record)? {
            return Ok(Reached::Refused);
        }
        let (began, mut is_awake) = (Instant::now(), false);
        let Some(site) = shortcuts::parts(&find.address).map(|(host, ..)| of_site(&host)) else { return Ok(Reached::Opened) };
        loop {
            self.signal.check(stop)?;
            let front = screen.hand.apps.front().filter(|app| Group::of(&app.id.0) == Some(Group::Browser));
            // Without the permission there is nothing to wait for.
            let Some(app) = front.filter(|app| screen.hand.may_control(app)) else { return Ok(Reached::Opened) };
            let mut is_loading = false;
            if screen.hand.vault(&app) == Vault::No {
                if !std::mem::replace(&mut is_awake, true) {
                    screen.hand.wake(&app, stop)?;
                }
                if let Ok(scene) = screen.hand.read(&app) {
                    is_loading = scene.is_loading();
                    let is_there = shortcuts::parts(scene.page_in_front()).is_some_and(|(host, ..)| of_site(&host) == site);
                    if is_there && !is_loading && !scene.is_cut_off() {
                        let waits = needs_user::needed(&scene.tree.elements).is_some();
                        return Ok(if waits { Reached::Waits(app) } else { Reached::Shown(app) });
                    }
                }
            }
            if began.elapsed() >= if is_loading { LOADS_AT_MOST } else { crate::act::PAGE_COMES } {
                return Ok(Reached::Opened);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The browser that shows these results, with what is in it. Also a page that wants the user first.
    fn results_come(&self, screen: &Screen, way: &Way, what: &str, stop: StopToken) -> Result<Came, Problem> {
        let began = Instant::now();
        let (mut last, mut is_awake) = (None, false);
        loop {
            self.signal.check(stop)?;
            let front = screen.hand.apps.front().filter(|app| Group::of(&app.id.0) == Some(Group::Browser));
            if let Some(app) = front.filter(|app| screen.hand.may_control(app) && screen.hand.vault(app) == Vault::No) {
                if !std::mem::replace(&mut is_awake, true) {
                    screen.hand.wake(&app, stop)?;
                }
                if let Ok(scene) = screen.hand.read(&app) {
                    if way.shows(scene.page_in_front(), what) && !scene.is_loading() && !scene.is_cut_off() {
                        return Ok(Came::There(app, Box::new(scene)));
                    }
                    last = Some((app, scene));
                }
            }
            let is_loading = last.as_ref().is_some_and(|(_, scene)| scene.is_loading());
            if began.elapsed() >= if is_loading { LOADS_AT_MOST } else { crate::act::PAGE_COMES } {
                return Ok(match last {
                    Some((app, scene)) if needs_user::needed(&scene.tree.elements).is_some() => Came::There(app, Box::new(scene)),
                    // A slow site says nothing about the address.
                    Some(_) if is_loading => Came::Unseen,
                    Some((_, scene)) => Came::Not { is_private: shortcuts::is_secretive(&scene.tree) },
                    None => Came::Unseen,
                });
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// What was typed into a search field in this task, once the page with the results has had the time to come.
    pub(super) fn came_up(&self, seat: &mut Seat, stop: StopToken) -> Option<Searched> {
        let began = Instant::now();
        let mut end = began + STILL_COMES;
        while seat.searched.as_ref().is_some_and(Searched::is_on_its_way) && Instant::now() < end && self.signal.check(stop).is_ok() {
            let hand = seat.hand();
            let may_look = hand.may_control(&seat.work.app) && hand.vault(&seat.work.app) == Vault::No;
            if may_look && let Ok(scene) = hand.read(&seat.work.app) {
                // A page that says it is still on its way gets the time of any page.
                if scene.is_loading() {
                    end = began + crate::act::PAGE_COMES;
                }
                seat.notice(&scene);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        seat.searched.take()
    }

    /// A task has gone well. If words of it were searched for on a page, the site is searched like that the next time. `failed` has just not worked:
    /// that it was done by hand now proves nothing about the shorter address.
    pub(super) fn learn_way(&self, searched: Option<Searched>, request: &str, failed: Option<&Way>) {
        let Some(shortcuts) = self.shortcuts.as_ref().filter(|_| self.may_keep_ways()) else { return };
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
