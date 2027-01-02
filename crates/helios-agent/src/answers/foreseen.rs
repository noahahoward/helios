//! Plans while the user still speaks or types. With every new word the model says what the whole sentence would take so far. By the time they are done the plan
//! for exactly these words is there, or nearly, where it began only then before. It is used only if they did say these words, and the screen is the same.
//! Nothing but opening an app is begun before the sentence is over, and the model says which one: whatever comes after it, an app that is open does no harm. For a page that is
//! the browser, without the page: its address still changes with every word.
use super::{Answers, Engine, Known, lock};
use crate::tools::Call;
use helios_actions::Group;
use helios_core::{Problem, StopReason, StopSignal, StopToken};
use helios_engine::{Form, Message};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

/// Fewer words than these say nothing yet.
const FEWEST_WORDS: usize = 2;
/// A plan that is half written when another word comes is still worth this much time: its first step may be there in a moment.
const WORTH_ENDING: Duration = Duration::from_millis(400);

/// What a plan is for. Only whoever asks the very same gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sentence {
    /// The words alone. Another comma or a capital letter is no other sentence.
    words: String,
    /// Everything else the model was told. The screen stands for itself by the mark it was read with.
    rest: String,
}

impl Sentence {
    pub fn of(words: &str, rest: String) -> Self {
        Self { words: plain(words), rest }
    }
}

pub(super) fn plain(words: &str) -> String {
    let only = |word: &str| word.chars().filter(|sign| sign.is_alphanumeric()).collect::<String>().to_lowercase();
    // A sign between letters, as in "llama.cpp", separates nothing.
    words.split_whitespace().map(only).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Written {
    so_far: String,
    /// The whole reply, or that there is none.
    end: Option<Result<String, ()>>,
}

/// A plan that is being written, or is there already.
pub(super) struct Draft {
    sentence: Sentence,
    screen: String,
    began: Instant,
    written: Mutex<Written>,
    grew: Condvar,
    stop: (StopSignal, StopToken),
}

impl Draft {
    fn written(&self) -> MutexGuard<'_, Written> {
        lock(&self.written)
    }

    /// Nobody needs it any more.
    pub fn drop_it(&self) {
        if self.written().end.is_none() {
            self.stop.0.trip(StopReason::Button);
        }
    }

    pub fn is_for(&self, sentence: &Sentence) -> bool {
        self.sentence == *sentence && !matches!(self.written().end, Some(Err(())))
    }

    /// Hands over what is written of it, as if it was asked for now. None if it has broken off: then it is asked for anew.
    pub fn follow(&self, stop: (&StopSignal, StopToken), tell: &mut dyn FnMut(&str)) -> Result<Option<String>, Problem> {
        let mut told = 0;
        loop {
            let (so_far, end) = {
                let mut written = self.written();
                if written.so_far.len() == told && written.end.is_none() {
                    written = self.grew.wait_timeout(written, Duration::from_millis(50)).unwrap_or_else(|broken| broken.into_inner()).0;
                }
                (written.so_far.clone(), written.end.clone())
            };
            if let Err(problem) = stop.0.check(stop.1) {
                self.drop_it();
                return Err(problem);
            }
            if so_far.len() > told {
                told = so_far.len();
                tell(&so_far);
            }
            match end {
                Some(Ok(reply)) => return Ok(Some(reply)),
                Some(Err(())) => return Ok(None),
                None => {}
            }
        }
    }
}

/// What the user has said so far, and what was made of it.
#[derive(Default)]
pub(super) struct Foreseen {
    heard: String,
    pub draft: Option<Arc<Draft>>,
    /// The first step of the plan before this one, if that was an app, and for how many words it was made.
    meant: Option<(String, usize)>,
    /// Opened already for this sentence.
    begun: Option<String>,
}

impl Foreseen {
    /// Another sentence begins, or nobody wants the plan. What was heard may be the beginning of it already.
    pub fn clear(&mut self) {
        if let Some(draft) = self.draft.take() {
            draft.drop_it();
        }
        (self.meant, self.begun) = (None, None);
    }
}

impl Answers {
    /// What was said so far.
    pub(super) fn hears_so_far(&self, words: &str) {
        let mut foreseen = lock(&self.foreseen);
        if foreseen.heard != words {
            foreseen.heard = words.into();
        }
    }

    /// The words that have no plan yet on this screen.
    fn unplanned(&self, screen: &str) -> Option<String> {
        let foreseen = lock(&self.foreseen);
        let words = plain(&foreseen.heard);
        if words.split(' ').count() < FEWEST_WORDS {
            return None;
        }
        let is_planned = foreseen.draft.as_ref().is_some_and(|draft| {
            draft.screen == screen && draft.sentence.words == words || draft.written().end.is_none() && draft.began.elapsed() < WORTH_ENDING
        });
        (!is_planned).then(|| foreseen.heard.clone())
    }

    /// Has the model plan for what was said so far, if there is something new. `ask`: the question for these words, as it will be asked when the sentence is over.
    /// Only the model on this computer: to a server nobody sends half a sentence.
    pub(super) fn foresee(&self, engine: &Engine, screen: &str, ask: impl FnOnce(&str) -> (Sentence, Vec<Message>, u32, Form)) {
        let Engine::Here(keeper) = engine else { return };
        let Some(words) = self.unplanned(screen) else { return };
        let (sentence, messages, longest, form) = ask(&words);
        let signal = StopSignal::default();
        let draft = Arc::new(Draft {
            sentence,
            screen: screen.into(),
            began: Instant::now(),
            written: Mutex::default(),
            grew: Condvar::new(),
            stop: (signal.clone(), signal.token()),
        });
        if let Some(before) = lock(&self.foreseen).draft.replace(draft.clone()) {
            before.drop_it();
        }
        let engine = Engine::Here(keeper.clone());
        // On a thread of its own: it goes on when the sentence is over, and whoever then wants it waits for the rest only.
        thread::spawn(move || {
            let reply = engine.ask(&messages, longest, &form, (&draft.stop.0, draft.stop.1), &mut |so_far| {
                draft.written().so_far = so_far.into();
                draft.grew.notify_all();
            });
            draft.written().end = Some(reply.map(|reply| reply.text).map_err(|_| ()));
            draft.grew.notify_all();
        });
    }

    /// The app that the sentence is surely about, whatever its end: two plans in a row, with more words in the second, begin with opening it. Only once.
    pub(super) fn begin_what_is_sure(&self) {
        let app = {
            let mut foreseen = lock(&self.foreseen);
            let Some(draft) = foreseen.draft.clone().filter(|_| foreseen.begun.is_none()) else { return };
            let many = draft.sentence.words.split(' ').count();
            let first = super::at_once::begun(&draft.written().so_far).and_then(|steps| steps.into_iter().next());
            let Some(first) = first else { return };
            let has_browser =
                || self.screen.as_ref().and_then(|screen| screen.hand.apps.front()).is_some_and(|app| Group::of(&app.id.0) == Some(Group::Browser));
            let for_page = || self.hands.browser().filter(|_| first.is_page() && !has_browser());
            let Some(app) = first
                .opens()
                .and_then(|name| self.hands.find_app(name))
                .filter(|app| crate::looks::other_browser(&foreseen.heard, app, &|name| self.hands.find_app(name)).is_none())
                .or_else(for_page)
            else {
                foreseen.meant = None;
                return;
            };
            match &foreseen.meant {
                Some((before, words)) if *before == app && many > *words => {}
                Some((before, _)) if *before == app => return,
                _ => {
                    foreseen.meant = Some((app, many));
                    return;
                }
            }
            foreseen.begun = Some(app.clone());
            app
        };
        let Some(screen) = self.screen.as_ref().filter(|screen| !screen.hand.approvals.asks_always()) else { return };
        // A task that runs has the screen, and so has the user when they have taken it.
        if lock(&self.added).is_some() || screen.hand.arbiter.current().is_some_and(|hold| hold != helios_core::Hold::Voice) {
            return;
        }
        if screen.hand.apps.front().is_some_and(|front| front.name == app) {
            return;
        }
        let by_user = lock(&self.foreseen).heard.clone();
        let call = Call::OpenApp(app);
        let told = self.carry_out(&call, &Known { by_user: &by_user, outside: false, here: "", clock: None }, &|_| (), self.signal.token());
        self.journal.note("helios", || {
            format!("{} (while the user still speaks): {}", call.words(), told.as_ref().map_or_else(|problem| problem.message(), |told| told.line.clone()))
        });
    }

    /// The plan for this question that was begun while the user spoke. One for other words ends here.
    pub(super) fn foreseen_for(&self, sentence: &Sentence) -> Option<Arc<Draft>> {
        let draft = lock(&self.foreseen).draft.take()?;
        if draft.is_for(sentence) {
            return Some(draft);
        }
        draft.drop_it();
        None
    }
}
