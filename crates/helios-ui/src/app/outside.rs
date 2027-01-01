//! Settings, Advanced: a model and a web search on a server of the user's choice. Nothing goes there before the user has read
//! one sentence about it and pressed Use it.
use super::*;
use helios_engine::{Engines, outside::try_model};
use helios_models::Outside;
use helios_screens::{Advanced, Source, SourceState, Trial};
use std::sync::atomic::AtomicU32;

pub(super) struct Sources {
    engines: Engines,
    model: Outside,
    search: Outside,
    /// How the last test of each went, in words.
    trials: [RefCell<(Trial, String)>; 2],
    /// Rises with every change and every test. A test that finds another number is of no use any more.
    pub(super) runs: [Arc<AtomicU32>; 2],
    /// Which of them the user is being asked about.
    asks: [Cell<bool>; 2],
}

impl Sources {
    fn outside(&self, source: Source) -> &Outside {
        if source == Source::Model { &self.model } else { &self.search }
    }

    /// What has to be entered first.
    fn missing(&self, source: Source) -> Option<&'static str> {
        let outside = self.outside(source);
        if outside.place().is_none() {
            Some("Enter an address first. It begins with https://")
        } else if outside.notice().is_none() {
            Some("Enter the name of the model first.")
        } else {
            None
        }
    }

    fn say(&self, source: Source, trial: Trial, words: impl Into<String>) {
        self.runs[source as usize].fetch_add(1, SeqCst);
        *self.trials[source as usize].borrow_mut() = (trial, words.into());
    }

    fn state(&self, source: Source) -> SourceState {
        let outside = self.outside(source);
        let (trial, line) = self.trials[source as usize].borrow().clone();
        let notice = outside.notice().filter(|_| self.asks[source as usize].get()).unwrap_or_default();
        SourceState {
            address: outside.address().into(),
            name: if source == Source::Model { outside.name() } else { String::new() }.into(),
            sees: source == Source::Model && outside.sees(),
            works: outside.works(),
            has_key: outside.has_key(),
            on: outside.on().is_some(),
            place: outside.place().map(|place| place.origin()).unwrap_or_default().into(),
            notice: notice.into(),
            trial,
            line: line.into(),
        }
    }
}

impl App {
    /// Call it before `start`. Without it there is nothing outside.
    pub fn connect_outside(&self, engines: Engines, search: Outside) {
        if let Some(model) = engines.outside.clone() {
            let _ = self.sources.set(Sources { engines, model, search, trials: Default::default(), runs: Default::default(), asks: Default::default() });
        }
    }

    /// Everything the user asks goes outside now. Then no model has to be loaded here.
    pub(super) fn asks_outside(&self) -> bool {
        self.sources.get().is_some_and(|sources| sources.model.on().is_some())
    }

    /// Somebody can answer: a model that is here, or one outside.
    pub(super) fn has_model(&self) -> bool {
        self.asks_outside() || self.shelf.as_ref().map_or_else(|| self.model.borrow().has_runner(), |shelf| shelf.on().is_some())
    }

    /// The outside model that has this question. It stays with its answer.
    pub(super) fn answering_outside(&self, phase: &Phase) -> String {
        let is_shown = !matches!(phase, Phase::Idle | Phase::Reminder(_));
        self.sources.get().filter(|_| is_shown).and_then(|sources| sources.engines.answering_outside()).unwrap_or_default()
    }

    pub(super) fn connect_advanced(&self, advanced: Advanced) {
        connect!(self, advanced,
            on_set_address => |app, source, text| app.change(source, |outside| outside.set_address(&text).is_ok());
            on_set_name => |app, text| app.change(Source::Model, |outside| outside.set_name(&text).is_ok());
            on_set_sees => |app, sees| app.change(Source::Model, |outside| outside.set_sees(sees).is_ok());
            on_set_works => |app, works| app.change(Source::Model, |outside| outside.set_works(works).is_ok());
            on_forget_key => |app, source| app.change(source, |outside| outside.forget_key().is_ok());
            on_turn => |app, source, on| app.turn(source, on);
            on_agree => |app, source, notice| app.agree(source, &notice);
            on_cancel => |app, source| app.turn(source, false);
            on_test => |app, source| app.test(source);
        );
        let me = self.me.clone();
        advanced.on_set_key(move |source, key| me.upgrade().is_some_and(|app| app.set_key(source, &key)));
    }

    /// Whatever was tried or asked before is about something else now.
    fn change(&self, source: Source, change: impl FnOnce(&Outside) -> bool) {
        let Some(sources) = self.sources.get() else { return };
        let outside = sources.outside(source);
        let was_on = outside.on().is_some();
        let is_kept = change(outside);
        sources.asks[source as usize].set(false);
        // It stays off, also if everything is as before again: only the switch switches it on.
        let is_off_now = was_on && outside.on().is_none();
        if is_off_now {
            outside.switch_off();
        }
        let words = match (is_kept, is_off_now) {
            (false, _) => UNSAVED,
            (true, true) => "Switched off, because something else would be sent now. Switch it on again to read what.",
            (true, false) => "",
        };
        sources.say(source, if is_kept { Trial::None } else { Trial::Bad }, words);
        self.refresh_outside();
    }

    /// False if it was not taken.
    fn set_key(&self, source: Source, key: &str) -> bool {
        let Some(sources) = self.sources.get() else { return false };
        if sources.outside(source).place().is_none() {
            sources.say(source, Trial::Bad, "Enter the address first. The key belongs to it.");
            self.refresh_outside();
            return false;
        }
        let problem = sources.outside(source).set_key(key).err();
        let words = problem.as_ref().map_or("", |problem| {
            if problem.code == ErrorCode::OutsideKey { "This cannot be a key. A key is one word without spaces." } else { "The keychain did not take the key." }
        });
        sources.say(source, if problem.is_some() { Trial::Bad } else { Trial::None }, words);
        self.refresh_outside();
        problem.is_none()
    }

    fn turn(&self, source: Source, on: bool) {
        let Some(sources) = self.sources.get() else { return };
        sources.asks[source as usize].set(false);
        if !on {
            sources.outside(source).switch_off();
        } else if let Some(missing) = sources.missing(source) {
            sources.say(source, Trial::Bad, missing);
        } else if !sources.outside(source).switch_on() {
            sources.asks[source as usize].set(true);
        }
        self.refresh_outside();
    }

    /// `notice` is what stood on the screen.
    fn agree(&self, source: Source, notice: &str) {
        let Some(sources) = self.sources.get() else { return };
        let is_on = sources.outside(source).agree(notice);
        sources.asks[source as usize].set(!is_on);
        self.refresh_outside();
    }

    fn test(&self, source: Source) {
        let Some(sources) = self.sources.get() else { return };
        if let Some(missing) = sources.missing(source) {
            sources.say(source, Trial::Bad, missing);
            return self.refresh_outside();
        }
        sources.say(source, Trial::Running, "Asking…");
        let (outside, run) = (sources.outside(source).clone(), sources.runs[source as usize].clone());
        let mine = run.load(SeqCst);
        std::thread::spawn(move || {
            let is_stopped = || run.load(SeqCst) != mine;
            let result = if source == Source::Model { try_model(&outside, &is_stopped) } else { outside.try_search(&is_stopped) };
            later(move |app| app.tested(source, mine, result.err()));
        });
        self.refresh_outside();
    }

    pub(super) fn tested(&self, source: Source, run: u32, problem: Option<Problem>) {
        let Some(sources) = self.sources.get().filter(|sources| sources.runs[source as usize].load(SeqCst) == run) else { return };
        match problem {
            None => sources.say(source, Trial::Good, "It works."),
            Some(problem) => sources.say(source, Trial::Bad, problem.message()),
        }
        self.refresh_outside();
    }

    /// The settings, unfolded.
    pub(super) fn show_advanced(&self) {
        self.show_settings();
        if let Some(window) = &self.windows.borrow().settings {
            window.global::<Advanced>().set_open(true);
        }
    }

    pub(super) fn refresh_outside(&self) {
        let Some(sources) = self.sources.get() else { return };
        let (model, search) = (sources.state(Source::Model), sources.state(Source::Search));
        let windows = self.windows.borrow();
        let globals = [windows.settings.as_ref().map(|w| w.global::<Advanced>()), windows.main.as_ref().map(|w| w.global::<Advanced>())];
        for advanced in globals.into_iter().flatten() {
            advanced.set_model(model.clone());
            advanced.set_search(search.clone());
        }
        drop(windows);
        self.refresh();
    }
}
