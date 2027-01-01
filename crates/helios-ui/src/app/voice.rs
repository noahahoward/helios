//! Talking to Helios: the orb, what is done with what was said, and what Helios says aloud.
//!
//! The rule above all others: the microphone is never open and Helios never speaks without the orb on the screen. So the orb
//! comes first and goes last, and whether it is there follows only from what voice really does. The one exception is in `mouth.rs`.
use super::{
    aside::Back,
    know::{Know, Knows},
};
use super::{card::Takes, *};
use crate::languages;
use helios_agent::{Asks, NewTask, Reply, TaskOrigin};
use helios_core::{
    Arbiter,
    settings::{BUILT_IN_MICROPHONE, SPEAKS_SIMPLY, VOICE_CORNER, WAITS_FOR_NAME},
};
use helios_platform::{Listener, Sound, Speaker};
use helios_screens::{LanguageRow, OrbWindow, OwnWordRow, VoiceSign};
use helios_voice::{Command as Said, Heard, News, OWN_WORDS, Order, OwnWords, PATIENCE, SPOKEN_REPLIES, Scene, SpokenReplies, State, VoiceControl, speaks};
use std::sync::mpsc;

/// The window of the orb in points: the orb below, and above it room for words. Before it was shown once, nobody can ask it.
const ORB: (f64, f64) = (420.0, 176.0);
/// What the orb takes without words, and how far its middle is from the bottom and from the right.
const ORB_ALONE: f64 = 104.0;
const ORB_MIDDLE: f64 = 58.0;
/// So near to its middle a click is meant for the orb.
const ORB_REACH: f64 = 36.0;

/// Only on a narrower display do the orb in the corner and the windows in the middle need the same room.
const ROOM_FOR_BOTH: f64 = 1300.0;

/// `floor` is the lowest place that is free.
fn orb_place(area: Rect, floor: f64) -> Rect {
    Rect::new(area.x + area.width - ORB.0, floor - ORB.1, ORB.0, ORB.1)
}

/// Where the middle of the orb stands.
pub(super) fn orb_middle(area: Rect, floor: f64) -> Point {
    let place = orb_place(area, floor);
    Point::new(place.x + ORB.0 - ORB_MIDDLE, place.y + ORB.1 - ORB_MIDDLE)
}

pub struct VoiceParts {
    pub sound: Arc<dyn Sound>,
    pub listener: Box<dyn Listener>,
    pub speaker: Box<dyn Speaker>,
    /// The model that can listen instead of the system. `listener` knows by itself when it is there.
    pub dictation: Option<Shelf>,
    /// The models that can speak instead of the system. `speaker` knows by itself when one is there.
    pub mouth: Option<Shelf>,
    /// What it takes to know the voice of the user. `listener` has to share `who` with it.
    pub knows: Option<Knows>,
    /// Those of this computer, like "en-US". They count until the user chooses others.
    pub languages: Vec<String>,
}

pub(super) struct Voice {
    pub(super) dictation: Option<Shelf>,
    pub(super) mouth: Option<Shelf>,
    pub(super) know: Option<Know>,
    /// The voice the user has chosen while it is not here yet.
    pub(super) wanted: Cell<Option<&'static helios_models::catalog::Voice>>,
    pub(super) sound: Arc<dyn Sound>,
    /// Which row of the voices can be heard right now, and how many clips there were before.
    pub(super) clip: Cell<(u32, Option<i32>)>,
    computer_speaks: Vec<String>,
    pub(super) control: RefCell<VoiceControl>,
    news: mpsc::Receiver<News>,
    pub(super) orb: OrbWindow,
    pub(super) pull: super::pull::Pull,
    /// A remark beside the orb, and until when.
    note: RefCell<Option<(String, Instant)>>,
    /// The card that waits for a yes aloud, since when nobody has said anything to it, and how often Helios has asked again.
    asked: Cell<Option<(u64, Instant, u32)>>,
    /// Since when Helios works without a word, and whether it has said already that it does.
    quiet: Cell<Option<(Instant, bool)>>,
    /// How often Helios has begun anew to read a card of which nothing was heard.
    tried: Cell<(u64, u32)>,
    ticking: Timer,
    began: Cell<Instant>,
    /// The stops that voice knows of. If there are more, it has to end.
    stops: Cell<u64>,
    /// What was tried last for the sentence that goes on, and whether something was begun for it. A new one for every sentence.
    early: RefCell<(String, Arc<AtomicBool>)>,
    /// The user has ended it by hand, so it does not come back by itself.
    is_resting: Cell<bool>,
    /// The model was asked to load while the user still speaks.
    keeps_model: Cell<bool>,
    /// Why it did not work the last time. The settings say what to do.
    problem: RefCell<Option<Problem>>,
    /// The part of the display where the orb stands, and whether a click reaches it.
    area: Cell<Option<Rect>>,
    pub(super) is_touchable: Cell<bool>,
    has_words: Cell<bool>,
}

impl Voice {
    pub(super) fn new(parts: VoiceParts, arbiter: Arbiter, emergency: &helios_core::EmergencyStop) -> Result<Self, slint::PlatformError> {
        let sound = parts.sound.clone();
        emergency.register(StopPart::Audio, move || sound.silence());
        let (send, news) = mpsc::channel();
        let waits = Arc::new(AtomicBool::new(false));
        let tell = move |one| {
            if send.send(one).is_ok() && !waits.swap(true, SeqCst) {
                let waits = waits.clone();
                later(move |app| {
                    waits.store(false, SeqCst);
                    app.hear_news(Instant::now());
                });
            }
        };
        if let Some(dictation) = &parts.dictation {
            let waits = Arc::new(AtomicBool::new(false));
            dictation.on_news(move || {
                if !waits.swap(true, SeqCst) {
                    let waits = waits.clone();
                    later(move |app| {
                        waits.store(false, SeqCst);
                        app.ears_changed();
                        app.refresh_settings();
                        app.refresh_running();
                    });
                }
            });
        }
        if let Some(mouth) = &parts.mouth {
            let waits = Arc::new(AtomicBool::new(false));
            mouth.on_news(move || {
                if !waits.swap(true, SeqCst) {
                    let waits = waits.clone();
                    later(move |app| {
                        waits.store(false, SeqCst);
                        app.mouth_changed();
                        app.refresh_running();
                    });
                }
            });
        }
        if let Some(knows) = &parts.knows {
            let waits = Arc::new(AtomicBool::new(false));
            knows.shelf.on_news(move || {
                if !waits.swap(true, SeqCst) {
                    let waits = waits.clone();
                    later(move |app| {
                        waits.store(false, SeqCst);
                        app.known_changed();
                        app.refresh_running();
                    });
                }
            });
        }
        let know = parts.knows.map(Know::new);
        let mut control = VoiceControl::new(arbiter.clone(), parts.sound.clone(), parts.listener, parts.speaker, tell);
        if let Some(know) = &know {
            control.set_acquaintance(know.who());
        }
        Ok(Self {
            know,
            dictation: parts.dictation,
            mouth: parts.mouth,
            wanted: Cell::default(),
            sound: parts.sound.clone(),
            clip: Cell::default(),
            computer_speaks: parts.languages,
            stops: Cell::new(arbiter.stops()),
            early: RefCell::default(),
            is_resting: Cell::default(),
            control: RefCell::new(control),
            news,
            orb: OrbWindow::new()?,
            pull: super::pull::Pull::new()?,
            asked: Cell::new(None),
            quiet: Cell::new(None),
            tried: Cell::default(),
            note: RefCell::default(),
            ticking: Timer::default(),
            began: Cell::new(Instant::now()),
            keeps_model: Cell::new(false),
            problem: RefCell::default(),
            area: Cell::default(),
            is_touchable: Cell::default(),
            has_words: Cell::default(),
        })
    }

    pub(super) fn state(&self) -> State {
        self.control.borrow().state()
    }
    /// How much of the bottom of this part of a display it takes.
    pub(super) fn takes(&self, area: Rect) -> f64 {
        if !self.orb.window().is_visible() || self.area.get() != Some(area) || area.width >= ROOM_FOR_BOTH {
            0.0
        } else if self.has_words.get() {
            ORB.1
        } else {
            ORB_ALONE
        }
    }
    /// Somebody talks to Helios, or it says something.
    pub(super) fn is_in_use(&self) -> bool {
        self.state() != State::Off
    }
    fn is_open(&self) -> bool {
        self.control.borrow().is_open()
    }
    pub(super) fn be_silent(&self) {
        self.control.borrow_mut().fall_silent(Instant::now());
    }
    pub(super) fn sign(&self) -> VoiceSign {
        words::voice_sign(self.is_open(), &self.state())
    }
}

impl App {
    /// The corner, the menu and the button all do this.
    pub fn toggle_voice(&self) {
        let Some(voice) = &self.voice else { return self.start_voice(false) };
        // Ended by hand it stays off, also if it would wait for its name, until it is begun by hand again.
        let is_off = voice.state() == State::Off;
        if is_off {
            voice.is_resting.set(false);
            self.start_voice(false);
        } else {
            self.end_voice_by_hand();
        }
    }

    /// The key that opens Helios is held down.
    pub(super) fn hold_to_talk(&self) {
        self.start_voice(true);
    }

    /// The key is up again, and what was said while it was down goes off.
    pub(super) fn release_to_send(&self) {
        if let Some(voice) = &self.voice {
            voice.control.borrow_mut().release(Instant::now());
            self.refresh_voice();
        }
    }

    /// The microphone opens only here, right after the user asked for it.
    pub(super) fn start_voice(&self, for_the_key: bool) {
        let now = Instant::now();
        let Some(voice) = &self.voice else { return };
        if self.asks.get() || self.model.borrow().arbiter.is_locked() {
            return;
        }
        self.stop_clip();
        self.ears_changed();
        self.access.borrow_mut().refresh();
        if !matches!(self.access.borrow().voice, Allowed::All | Allowed::NotNeeded) {
            self.show_main(Some(2)); // it says what for, and only its button makes the system ask
            return;
        }
        // The app from before the bar gets the keyboard back only in a moment, and no window of Helios may come in between.
        let is_elsewhere = self.bar_is_open.get() && self.front.borrow().is_some();
        self.close_bar(false);
        voice.problem.take();
        self.model.borrow_mut().forget_aside();
        voice.note.take();
        voice.began.set(now);
        voice.stops.set(self.model.borrow().arbiter.stops());
        if !self.show_orb(voice, is_elsewhere) {
            return;
        }
        let started = {
            let mut control = voice.control.borrow_mut();
            control.set_waits_for_name(self.settings.get(&WAITS_FOR_NAME));
            control.set_patience(self.settings.get(&PATIENCE).pause());
            control.set_own_words(self.settings.get(&OWN_WORDS));
            if for_the_key { control.hold(now) } else { control.start(now) }
        };
        match started {
            Ok(()) => {
                if !voice.keeps_model.replace(true) {
                    for shelf in self.shelf.iter().chain(&voice.mouth) {
                        shelf.keeper().open();
                    }
                }
                self.refresh();
            }
            Err(problem) => self.voice_failed(problem),
        }
        self.refresh_settings();
    }

    pub(super) fn end_voice(&self) {
        if let Some(voice) = &self.voice {
            voice.control.borrow_mut().end(Instant::now());
            self.refresh_voice();
        }
    }

    /// The corner, the menu, the button and the stop key. It stays off until somebody begins again by hand, also if it would wait for its name.
    pub(super) fn end_voice_by_hand(&self) {
        if let Some(voice) = &self.voice {
            voice.is_resting.set(true);
        }
        self.end_voice();
    }

    // News

    /// One after the other: what an order says is done before the next one is looked at.
    pub(super) fn hear_news(&self, now: Instant) {
        let Some(voice) = &self.voice else { return };
        while let Ok(news) = voice.news.try_recv() {
            self.follow(voice);
            let order = voice.control.borrow_mut().take(news, now);
            self.carry_out(voice, order);
        }
        // What the model made of something heard.
        while let Some(back) = self.beside.get().and_then(Beside::take) {
            self.follow(voice);
            let order = match back {
                Back::Judged(number, judged) => voice.control.borrow_mut().judged(number, judged, now),
                Back::Answered(said, answer) if self.beside.get().is_some_and(|beside| beside.is_wanted(said.number)) => match answer {
                    Some(answer) => {
                        *voice.note.borrow_mut() = Some((answer.clone(), now + tunables::ASIDE_NOTE));
                        self.model.borrow_mut().has_answered_beside(&answer);
                        self.say(helios_voice::Reply::Result, &answer, true);
                        None
                    }
                    None => Some(Order::AddToTask(said.words)),
                },
                Back::Answered(..) => None,
            };
            self.carry_out(voice, order);
        }
        self.refresh_voice();
        self.mind_microphone(voice);
    }

    /// Keeps what was learned of the microphone, and says once if voices cannot be told apart on it. That waits until nothing else
    /// stands where it is said, because only there it can have its button.
    fn mind_microphone(&self, voice: &Voice) {
        let Some(know) = &voice.know else { return };
        if self.model.borrow().activity().phase == Phase::Idle {
            let untold = voice.control.borrow_mut().take_poor_note();
            if let Some(offers_built_in) = untold {
                let code = if offers_built_in { ErrorCode::PoorMicrophone } else { ErrorCode::PoorMicrophoneAlone };
                self.model.borrow_mut().tell(Problem::new(code));
                self.refresh();
            }
        }
        know.keep_learned();
    }

    /// The microphone of the computer hears from now on, or the usual one again.
    pub(super) fn use_built_in_microphone(&self, on: bool) {
        self.keep(&BUILT_IN_MICROPHONE, on);
        if let Some(voice) = &self.voice {
            voice.sound.use_built_in(on);
        }
        self.refresh_settings();
    }

    pub(super) fn tick_voice(&self, now: Instant) {
        let Some(voice) = &self.voice else { return };
        self.follow(voice);
        if let Some(beside) = self.beside.get() {
            beside.break_off_late(now);
        }
        let order = voice.control.borrow_mut().tick(now);
        self.carry_out(voice, order);
        self.mind_silent_card(voice, now);
        self.mind_long_work(voice, now);
        self.mind_repeating(voice, now);
        self.refresh_voice();
        self.mind_microphone(voice);
        self.feel_for_the_pointer(voice);
    }

    /// Nobody answers a card that can be answered aloud. Whoever did not hear it or has forgotten it is asked again, twice at most.
    pub(super) fn mind_silent_card(&self, voice: &Voice, now: Instant) {
        // Somebody may have been speaking when it came, or the sound has failed. Not for ever: then it is there to be read.
        if let (State::Listening, None, Some((number, _))) = (voice.state(), self.card_heard(), self.card_aloud()) {
            let (card, tries) = voice.tried.get();
            let tries = if card == number { tries } else { 0 };
            if tries < tunables::READS_A_CARD {
                self.read_card();
                // With spoken replies switched off nothing was begun.
                voice.tried.set((number, tries + u32::from(self.card_heard().is_some())));
            }
        }
        let Some(number) = self.card_for_voice() else { return };
        let (card, since, times) = voice.asked.get().filter(|(card, ..)| *card == number).unwrap_or((number, now, 0));
        if voice.state() != State::Listening {
            voice.asked.set(Some((card, now, times)));
        } else if times < tunables::ASKS_AGAIN && now.saturating_duration_since(since) >= tunables::ASKS_AGAIN_AFTER {
            voice.asked.set(Some((card, now, times + 1)));
            self.ask_yes_or_no(voice);
        } else {
            voice.asked.set(Some((card, since, times)));
        }
    }

    /// Nobody is left alone with a silent computer: with simple words Helios says now and then that it goes on.
    pub(super) fn mind_long_work(&self, voice: &Voice, now: Instant) {
        let works = voice.state() == State::Working
            && self.settings.get(&SPEAKS_SIMPLY)
            && self.approvals.card().is_none()
            && self.model.borrow().was_spoken()
            && self.model.borrow().activity().phase != Phase::Paused;
        let Some((since, has_said)) = voice.quiet.get().filter(|_| works) else {
            // What Helios or the user has just said counts as well, so it begins anew after that, and a task that goes on is not announced so soon again.
            let has_said = self.model.borrow().is_running() && voice.quiet.get().is_some_and(|(_, has_said)| has_said);
            return voice.quiet.set((works || self.model.borrow().is_running()).then_some((now, has_said)));
        };
        let after = if has_said { tunables::STILL_AT_IT_EVERY } else { tunables::STILL_AT_IT_AFTER };
        if now.saturating_duration_since(since) >= after {
            voice.quiet.set(Some((now, true)));
            self.say(helios_voice::Reply::Result, words::STILL_AT_IT, true);
        }
    }

    /// Tells voice what Helios is busy with, and ends it behind a locked screen, where nobody sees the orb. A stop
    /// ends only what is being said.
    fn follow(&self, voice: &Voice) {
        let (stops, is_locked, is_running, asked_back) = {
            let model = self.model.borrow();
            // A question in words: what is said next is its answer.
            let asked_back =
                matches!(&model.activity().phase, Phase::Done(text) | Phase::Unconfirmed(text) | Phase::NotDone(text) if text.trim_end().ends_with('?'));
            (model.arbiter.stops(), model.arbiter.is_locked(), model.is_running(), asked_back && !model.is_running())
        };
        let aloud = self.card_aloud();
        let mut control = voice.control.borrow_mut();
        let was_stopped = voice.stops.replace(stops) != stops;
        if let Some(beside) = self.beside.get().filter(|_| was_stopped || is_locked) {
            beside.drop_answer();
        }
        if is_locked && control.state() != State::Off {
            control.end(Instant::now());
        } else if was_stopped {
            control.quiet(Instant::now());
        }
        control.set_expects_answer(asked_back);
        control.set_can_judge(self.beside.get().is_some_and(Beside::is_ready));
        // The card itself and not what the windows know of it: it counts from the moment in which it is there.
        control.set_scene(match self.approvals.card().map(|card| matches!(card.asks, Asks::Question(_)) && card.from.is_none()) {
            Some(true) => Scene::Question,
            Some(false) => match aloud {
                Some((number, Takes::Voice)) => Scene::Consent(number),
                Some((number, Takes::OwnVoice)) => Scene::OwnVoice(number),
                Some((number, Takes::Hand)) => Scene::Hand(number),
                None => Scene::Approval,
            },
            None if is_running => Scene::Working,
            None => Scene::Idle,
        });
    }

    /// Nothing here allows a card but a clear yes to one that `card_for_voice` lets through, and the approvals look at it once more.
    fn carry_out(&self, voice: &Voice, order: Option<Order>) {
        let Some(order) = order else { return };
        let note = |words: &str| *voice.note.borrow_mut() = Some((words.into(), Instant::now() + tunables::VOICE_NOTE));
        match order {
            // First what Helios is doing, and if that is nothing, the talk itself.
            Order::Command(Said::Stop) if self.model.borrow().can_stop() => self.stop_by_voice(voice),
            Order::Command(Said::Stop) => {
                // Who cannot press anything must not end it for good with a word.
                let waits = voice.control.borrow_mut().doze(Instant::now());
                if !waits {
                    self.end_voice();
                }
            }
            Order::Command(Said::Pause) => self.model.borrow_mut().pause(),
            Order::Command(Said::Continue) => self.model.borrow_mut().resume(),
            Order::Judge { number, words } => {
                if let Some(beside) = self.beside.get() {
                    // While a card is open, the task waits, and what is said is not about how it goes on.
                    let model = self.model.borrow();
                    let task = model.wish().filter(|_| self.approvals.card().is_none());
                    beside.judge(number, words, task.map(Into::into));
                }
            }
            Order::Talk(words) => {
                let task = self.model.borrow().wish().map(String::from);
                match (self.beside.get(), task) {
                    (Some(beside), Some(task)) => beside.answer(words, task, self.announced()),
                    // The task has ended meanwhile, so this is a question like any other.
                    _ => {
                        let task = self.spoken(words);
                        self.model.borrow_mut().send(task);
                    }
                }
            }
            Order::Instead(words) => {
                // First the stop, which also drops what waits.
                if self.model.borrow().can_stop() {
                    self.stop_by_voice(voice);
                }
                let task = self.spoken(words);
                self.model.borrow_mut().send(task);
            }
            Order::Command(Said::Repeat) => self.say_again(true),
            Order::Command(Said::Helper) => note(&Problem::new(ErrorCode::NoHelper).message()),
            Order::NewTask(words) => {
                let task = self.spoken(words);
                self.model.borrow_mut().send(task);
            }
            Order::AddToTask(words) => {
                let task = self.spoken(words);
                let mut model = self.model.borrow_mut();
                note(if model.activity().phase == Phase::Paused { "Noted. Say “continue” to go on." } else { "Noted." });
                model.add(task);
            }
            Order::Afterwards(words) => {
                let task = self.spoken(words);
                note(words::AFTERWARDS);
                self.model.borrow_mut().send(task);
            }
            Order::First(words) => {
                let task = NewTask { is_between: true, ..self.spoken(words) };
                note(words::FIRST);
                self.model.borrow_mut().add(task);
            }
            Order::Answer(words) => {
                let card = self.approvals.card().filter(|card| matches!(card.asks, Asks::Question(_)) && card.from.is_none());
                if !card.is_some_and(|card| self.approvals.reply(card.number, Reply::Words(words))) {
                    note(words::AGAIN);
                }
            }
            // Not "Yes?": that is the word it waits for now.
            Order::Called if self.card_for_voice().is_some() => self.ask_yes_or_no(voice),
            Order::Called if self.card_aloud().is_some() => self.say_what_it_takes(),
            Order::Called => {
                note(words::CALLED);
                self.say(helios_voice::Reply::Question, words::CALLED, true);
            }
            Order::SayAgain => {
                note(words::AGAIN);
                if self.settings.get(&SPEAKS_SIMPLY) {
                    self.say(helios_voice::Reply::Question, words::AGAIN, true);
                }
            }
            Order::SomebodyElse => note(words::NOT_YOU),
            Order::Read(words) => self.was_read(&words),
            // Words from before the card was there.
            Order::ConfirmOnScreen if self.card_for_voice().is_some() => self.ask_yes_or_no(voice),
            Order::ConfirmOnScreen => {
                note(words::CONFIRM);
                if self.card_aloud().is_some() {
                    self.say_what_it_takes();
                }
            }
            Order::Allowed(number) => {
                // It may be another card by now, or one that nobody can have seen yet.
                let is_allowed = match self.card_aloud() {
                    Some((shown, Takes::Voice)) if shown == number => self.approvals.allow_aloud(number),
                    // Only a voice that is certainly the user's gets here, see `Scene::OwnVoice`.
                    Some((shown, Takes::OwnVoice)) if shown == number => self.approvals.allow_by_own_voice(number),
                    _ => false,
                };
                if !is_allowed {
                    self.ask_yes_or_no(voice);
                }
            }
            Order::Refused(number, instead) => {
                if self.card_aloud().is_some_and(|(shown, _)| shown == number) {
                    self.approvals.answer(number, instead.map_or(helios_agent::Answer::No, helios_agent::Answer::Instead));
                }
            }
            Order::YesOrNo => self.ask_yes_or_no(voice),
            Order::LongerYes => {
                note(words::LONGER_YES);
                self.say(helios_voice::Reply::Question, words::LONGER_YES, true);
            }
            Order::Failed(problem) => self.voice_failed(problem),
        }
        self.refresh();
    }

    /// "Say that again". While a question of Helios is open, that is the last thing it said.
    pub(super) fn say_again(&self, asked_aloud: bool) {
        match self.approvals.card().filter(|card| card.from.is_none()) {
            Some(card) if matches!(card.asks, Asks::Question(_)) && asked_aloud => self.say_question(&card, true),
            _ => self.model.borrow_mut().say_again(asked_aloud),
        }
    }

    /// Only a hand may allow this card, or nobody has heard yet what it is about.
    fn say_what_it_takes(&self) {
        if self.card_heard() == Some(Heard::All) {
            self.say(helios_voice::Reply::Question, words::TAKES_A_HAND, true);
        } else {
            self.read_card();
        }
    }

    fn ask_yes_or_no(&self, voice: &Voice) {
        if self.card_heard() != Some(Heard::All) {
            return self.read_card(); // whoever broke in has not heard all of it
        }
        *voice.note.borrow_mut() = Some((words::YES_OR_NO.into(), Instant::now() + tunables::VOICE_NOTE));
        self.say(helios_voice::Reply::Question, words::YES_OR_NO, true);
    }

    fn stop_by_voice(&self, voice: &Voice) {
        if let Some(beside) = self.beside.get() {
            beside.drop_answer();
        }
        self.model.borrow_mut().stop_because(StopReason::Voice);
        // Voice knows of its own stop. Taken for news, it would swallow the sentence after "stop". Any other stop still counts.
        let stops = self.model.borrow().arbiter.stops();
        if stops == voice.stops.get() + 1 {
            voice.stops.set(stops);
        }
    }

    /// The last things the running task has said of itself. A model that may have read a window wrote them, so they go only
    /// into the answer and never to the judge.
    fn announced(&self) -> Vec<String> {
        let model = self.model.borrow();
        let activity = model.activity();
        let mut lines: Vec<String> = activity.recent.iter().rev().take(5).rev().cloned().collect();
        if !matches!(activity.phase, Phase::Answering(_) | Phase::Saying(_)) {
            lines.push(activity.phase.text());
        }
        lines
    }

    fn spoken(&self, request: String) -> NewTask {
        NewTask { origin: TaskOrigin::Spoken, starting_app: self.speaks_from(), ..NewTask::new(request) }
    }

    /// The app whose window the user has in front of them while they talk. It may be Helios itself.
    fn speaks_from(&self) -> Option<helios_platform::App> {
        let front = self.apps.front().filter(|app| app.pid != std::process::id());
        front.or_else(|| self.itself()).or_else(|| self.last.borrow().clone())
    }

    fn voice_failed(&self, problem: Problem) {
        let Some(voice) = &self.voice else { return };
        if matches!(problem.code, ErrorCode::MicrophoneNotAllowed | ErrorCode::SpeechNotAllowed) {
            self.show_main(Some(2));
        }
        *voice.problem.borrow_mut() = Some(problem.clone());
        if self.settings.get(&SPEAKS_SIMPLY) {
            self.say(helios_voice::Reply::Result, &problem.aloud(), true); // the loudspeaker may still work
        }
        self.model.borrow_mut().tell_aside(problem);
        self.refresh();
        self.refresh_settings();
        let shows_an_end = matches!(&self.model.borrow().activity().phase, phase if phase.is_over() && !matches!(phase, Phase::Reminder(_)));
        if shows_an_end {
            self.hide_status_later(); // from now on, so that there is time to read it
        }
    }

    // Speaking

    /// `take_to_say` keeps what came while something newer was already on the screen.
    pub(super) fn say_replies(&self) {
        let all = self.model.borrow_mut().take_to_say();
        for one in all {
            self.say(one.what, if self.settings.get(&SPEAKS_SIMPLY) { &one.simply } else { &one.words }, one.was_spoken);
        }
    }

    pub(super) fn say(&self, what: helios_voice::Reply, words: &str, was_spoken: bool) {
        self.say_with(what, was_spoken, |control| {
            control.say(words, Instant::now());
            true
        });
    }

    /// `say` tells whether it is said.
    pub(super) fn say_with(&self, what: helios_voice::Reply, was_spoken: bool, say: impl FnOnce(&mut VoiceControl) -> bool) {
        let Some(voice) = &self.voice else { return };
        let replies = match self.settings.get(&SPOKEN_REPLIES) {
            // Whoever needs simple words hears every result, also after somebody else has typed something for them.
            SpokenReplies::Automatic if self.settings.get(&SPEAKS_SIMPLY) => SpokenReplies::ResultsAndQuestions,
            replies => replies,
        };
        let may = speaks(replies, what, was_spoken) && !self.model.borrow().arbiter.is_locked();
        // Whoever types or answers a dialog needs the Escape key and quiet.
        let writes = self.bar_is_open.get() && !(self.bar_stays.get() && self.bar_window.get_words().trim().is_empty());
        if may && !writes && !self.asks.get() && self.show_orb(voice, false) {
            let is_said = say(&mut voice.control.borrow_mut());
            if is_said {
                self.refresh_voice();
            }
        }
    }

    pub(super) fn speaks_now(&self) -> bool {
        self.voice.as_ref().is_some_and(|voice| voice.state() == State::Speaking)
    }

    // The orb

    /// Before anything can be heard. False if it cannot be shown; then nothing may be heard.
    /// `is_elsewhere` if the keyboard is just going back to another app.
    fn show_orb(&self, voice: &Voice, is_elsewhere: bool) -> bool {
        if voice.orb.window().is_visible() {
            return true;
        }
        voice.area.set(self.area_with_mouse());
        voice.is_touchable.set(false);
        self.follow_dock();
        self.draw_orb(voice);
        self.place_orb(voice);
        voice.orb.global::<Theme>().set_still(self.desk.reduces_motion());
        // A window that appears takes the keyboard from the other windows of Helios. It has to go back at once.
        let has_card = self.card_shown.get().is_some() && self.desk.has_keyboard(&self.card_window.window().window_handle());
        let typing_in = self.window_with_keyboard().filter(|_| !is_elsewhere);
        let front = self.apps.front().map(|app| app.pid);
        if voice.orb.show().is_err() {
            return false;
        }
        self.place_status(); // it makes room for the orb
        voice.orb.set_awake(true);
        let me = self.me.clone();
        voice.ticking.start(TimerMode::Repeated, tunables::VOICE_TICK, move || {
            if let Some(app) = me.upgrade() {
                app.tick_voice(Instant::now());
            }
        });
        self.when_ready(&voice.orb, move |app, orb| {
            app.desk.hover(&orb.window().window_handle());
            if let Some(voice) = &app.voice {
                app.place_orb(voice);
            }
            if has_card {
                app.raise_card();
            } else if let Some(name) = typing_in {
                app.bring_back(name, front);
            }
        });
        true
    }

    pub(super) fn place_orb(&self, voice: &Voice) {
        let Some(area) = voice.area.get() else { return };
        let place = orb_place(area, self.floor(area));
        voice.orb.window().set_position(LogicalPosition::new(place.x as f32, place.y as f32));
    }

    fn draw_orb(&self, voice: &Voice) {
        let control = voice.control.borrow();
        let (state, is_new) = (control.state(), voice.began.get().elapsed() < tunables::VOICE_NOTE);
        let model = self.model.borrow();
        let is_paused = model.activity().phase == Phase::Paused;
        let card = self.approvals.card();
        let asks = card.as_ref().map(|card| matches!(card.asks, Asks::Question(_)) && card.from.is_none());
        let note = voice.note.borrow().as_ref().filter(|(_, until)| *until > Instant::now()).map(|(words, _)| words.clone());
        // A card that may be answered aloud is a question like any other.
        let may_say = self.card_for_voice().is_some();
        let (face, words) = words::orb(&state, if may_say { Some(true) } else { asks }, is_paused, note, is_new);
        let words = if may_say && words == words::YOUR_ANSWER { words::YES_OR_NO.into() } else { words };
        // Whoever reads aloud has to see the sentence, not what was understood of it.
        let words = voice.know.as_ref().and_then(Know::sentence).unwrap_or(words);
        voice.orb.set_face(face);
        voice.orb.set_words(words.as_str().into());
        let has_new_height = voice.has_words.replace(!words.is_empty()) == words.is_empty();
        voice.orb.set_loudness(control.loudness());
        let has_key = words == words::LISTENING && model.keys.as_ref().is_some_and(ShortcutKeys::holds_stop);
        voice.orb.set_ends_with(if has_key { model.keys.as_ref().map(|keys| keys.label(Shortcut::Stop)).unwrap_or_default() } else { String::new() }.into());
        if has_new_height && self.status.window().is_visible() {
            drop(model);
            self.place_status();
        }
    }

    /// Clicks go through the orb to what lies behind it, unless the pointer of the user is on it. While Helios works, it could be
    /// its own click on something behind the orb, so then nothing is held back.
    fn feel_for_the_pointer(&self, voice: &Voice) {
        voice.orb.set_has_room(!self.status.window().is_visible() || voice.area.get().is_some_and(|area| area.width >= ROOM_FOR_BOTH));
        let Some(area) = voice.area.get() else { return };
        let (at, place) = (self.desk.mouse(), orb_place(area, self.floor(area)));
        let is_near = (at.x - place.x - ORB.0 + ORB_MIDDLE).hypot(at.y - place.y - ORB.1 + ORB_MIDDLE) <= ORB_REACH;
        let works = {
            let model = self.model.borrow();
            (model.is_running() || model.guest().is_some()) && model.arbiter.current().is_none_or(|hold| hold == Hold::Voice)
        };
        let on = is_near && !works;
        if voice.is_touchable.replace(on) != on {
            self.desk.touchable(&voice.orb.window().window_handle(), on);
        }
    }

    /// From talking to typing. What was half said stands in the bar, and the talk stays the same.
    fn type_instead(&self) {
        let Some(voice) = &self.voice else { return };
        let heard = if let State::Hearing(words) = voice.state() { words } else { String::new() };
        self.open_bar();
        if self.bar_is_open.get() && !heard.trim().is_empty() {
            voice.control.borrow_mut().forget(); // it is in the bar now
            // After what stands in the bar from the last time.
            let draft = self.bar.borrow().text.trim().to_string();
            self.bar_window.set_words(format!("{draft} {} ", heard.trim()).trim_start().into());
            self.bar.borrow_mut().text = self.bar_window.get_words().into();
        }
    }

    /// Brings the orb, the menu bar and the stop key in line with what voice really does.
    pub(super) fn refresh_voice(&self) {
        let Some(voice) = &self.voice else { return };
        self.follow(voice);
        let judging = voice.control.borrow().judging();
        if let Some(beside) = self.beside.get() {
            beside.keep_only(judging);
        }
        let is_on = voice.state() != State::Off;
        match voice.state() {
            State::Hearing(_) => {
                self.begin_early(voice);
                self.read_ahead(self.speaks_from());
            }
            _ if !self.bar_is_open.get() => {
                voice.early.take();
                self.reads_ahead.borrow().store(false, std::sync::atomic::Ordering::SeqCst);
            }
            _ => {}
        }
        if let Some(beside) = self.beside.get().filter(|_| !voice.is_open()) {
            beside.drop_answer();
        }
        self.model.borrow_mut().set_voice(is_on);
        if is_on {
            if !self.show_orb(voice, false) {
                voice.control.borrow_mut().end(Instant::now());
                return self.refresh_voice();
            }
            self.draw_orb(voice);
        } else {
            voice.ticking.stop();
            voice.orb.set_awake(false);
            if voice.orb.window().is_visible() {
                let _ = voice.orb.hide();
                self.orb_has_gone();
            }
        }
        if !is_on {
            self.voice_has_ended();
        }
        if !voice.is_open() && voice.keeps_model.take() {
            for shelf in self.shelf.iter().chain(&voice.mouth) {
                shelf.keeper().close(tunables::MODEL_UNUSED);
            }
        }
        if let Some(tray) = &*self.tray.borrow() {
            tray.set_voice(voice.sign());
        }
    }

    /// "Open Messages and…" opens it while the user goes on speaking. Once for a sentence, and only if it is certain that it is for Helios.
    fn begin_early(&self, voice: &Voice) {
        let Some(words) = voice.control.borrow().meant_so_far() else { return };
        let mut early = voice.early.borrow_mut();
        if early.0 == words || early.1.load(SeqCst) {
            return;
        }
        let Some(runner) = self.model.borrow().reader() else { return };
        early.0.clone_from(&words);
        let has_begun = early.1.clone();
        std::thread::spawn(move || {
            // Two sayings of the same sentence can come close together.
            if !has_begun.swap(true, SeqCst) && !runner.begins(&words) {
                has_begun.store(false, SeqCst);
            }
        });
    }

    // Settings

    pub(super) fn connect_orb(&self) {
        if let Some(voice) = &self.voice {
            connect!(self, voice.orb, on_pressed => |app| app.type_instead(););
        }
    }

    /// The orb is gone, so there is room again.
    fn orb_has_gone(&self) {
        if self.status.window().is_visible() {
            self.place_status();
        }
    }

    /// Switched on in the settings, so it begins right away. Switched off, it ends.
    fn change_waits_for_name(&self, on: bool) {
        self.keep(&WAITS_FOR_NAME, on);
        let Some(voice) = &self.voice else { return };
        voice.control.borrow_mut().set_waits_for_name(on);
        voice.is_resting.set(false);
        if on && voice.state() == State::Off {
            self.start_voice(false);
        } else if !on && voice.is_open() {
            // Whatever it is in the middle of. Otherwise it would go on listening, and then without its name.
            self.end_voice();
        }
        self.refresh_settings();
    }

    /// Whoever relies on their voice alone cannot begin again by hand. So it comes back by itself: after the start, after a microphone was pulled
    /// out, after the screen was locked, after somebody has typed. Only if the user has switched this on, and never where a permission is missing:
    /// that would put a window in front of them every few seconds.
    pub(super) fn listen_again(&self) {
        let Some(voice) = &self.voice else { return };
        let is_wanted = self.settings.get(&WAITS_FOR_NAME) && !voice.is_resting.get() && voice.state() == State::Off;
        if !is_wanted || self.bar_is_open.get() || self.asks.get() || self.model.borrow().arbiter.is_locked() {
            return;
        }
        self.access.borrow_mut().refresh();
        if matches!(self.access.borrow().voice, Allowed::All | Allowed::NotNeeded) {
            self.start_voice(false);
        }
    }

    pub(super) fn watch_corners(&self) {
        self.desk.watch_mouse(self.settings.get(&HOT_CORNERS) || self.settings.get(&VOICE_CORNER));
    }

    pub(super) fn connect_voice_settings(&self, window: &SettingsWindow) {
        self.connect_mouth(window);
        connect!(self, window,
            on_set_replies => |app, index| app.keep(&SPOKEN_REPLIES, words::REPLIES[index.clamp(0, 3) as usize]);
            on_set_patience => |app, index| {
                let patience = words::PATIENCES[index.clamp(0, 2) as usize];
                app.keep(&PATIENCE, patience);
                if let Some(voice) = &app.voice {
                    voice.control.borrow_mut().set_patience(patience.pause());
                }
            };
            on_set_speaks_simply => |app, on| app.keep(&SPEAKS_SIMPLY, on);
            on_set_waits_for_name => |app, on| app.change_waits_for_name(on);
            on_set_voice_corner => |app, on| { app.keep(&VOICE_CORNER, on); app.watch_corners() };
            on_change_dictation => |app| app.change_dictation();
            on_change_known => |app| app.change_known();
            on_use_usual_microphone => |app| app.use_built_in_microphone(false);
            on_toggle_language => |app, index| app.toggle_language(index);
            on_add_own_word => |app| app.add_own_word();
            on_remove_own_word => |app, index| app.remove_own_word(index);
            on_fix_voice => |app| if let Some(page) = app.voice_fix().and_then(|fix| fix.page) { app.desk.open_page(page) };
        );
    }

    /// The one button for it: get it, wait, go on, or give it back.
    pub(super) fn change_dictation(&self) {
        let Some(shelf) = self.voice.as_ref().and_then(|voice| voice.dictation.as_ref()) else { return };
        let Some(row) = shelf.rows().into_iter().next() else { return };
        let name = &row.entry.name;
        match row.standing {
            Standing::Away | Standing::Paused(_) => shelf.download(name),
            Standing::Coming(_) => shelf.pause(name),
            Standing::Here => shelf.choose(name),
            Standing::On => {
                self.end_voice(); // it may be listening
                shelf.remove(name);
            }
        }
        self.ears_changed();
        self.refresh_settings();
    }

    fn toggle_language(&self, index: i32) {
        let Some(voice) = &self.voice else { return };
        let listed = languages::listed(&languages::spoken(&self.settings, &voice.computer_speaks));
        if let Some((code, ..)) = listed.get(index as usize) {
            let failed = languages::toggle(&self.settings, &voice.computer_speaks, code).is_err();
            *self.settings_problem.borrow_mut() = if failed { UNSAVED } else { "" }.into();
            self.refresh_settings();
        }
    }

    /// The fields are emptied only if it was taken.
    fn add_own_word(&self) {
        let Some(window) = self.windows.borrow().settings.as_ref().map(ComponentHandle::clone_strong) else { return };
        let mut words = self.settings.get(&OWN_WORDS);
        let added = words.add(&window.get_own_heard(), &window.get_own_meant());
        window.set_own_words_problem(added.err().map(words::refused).unwrap_or_default().into());
        if added.is_ok() {
            window.set_own_heard("".into());
            window.set_own_meant("".into());
            self.keep_own_words(words);
        }
    }

    fn remove_own_word(&self, index: i32) {
        let mut words = self.settings.get(&OWN_WORDS);
        words.remove(usize::try_from(index).unwrap_or(usize::MAX));
        if let Some(window) = &self.windows.borrow().settings {
            window.set_own_words_problem("".into());
        }
        self.keep_own_words(words);
    }

    /// It counts from the next sentence on, also while Helios listens.
    fn keep_own_words(&self, words: OwnWords) {
        if let Some(voice) = &self.voice {
            voice.control.borrow_mut().set_own_words(words.clone());
        }
        self.keep(&OWN_WORDS, words);
        self.refresh_settings();
    }

    fn refresh_languages(&self, window: &SettingsWindow) {
        let Some(voice) = &self.voice else { return };
        let spoken = languages::spoken(&self.settings, &voice.computer_speaks);
        let names = languages::names(&spoken);
        let writes_itself = voice.dictation.as_ref().is_some_and(|shelf| shelf.on().is_some());
        window.set_languages_line(words::languages(&names, writes_itself).into());
        window.set_languages(list(languages::listed(&spoken).into_iter().map(|(_, name, on)| LanguageRow { name: name.into(), on })));
    }

    /// What the dictation of the system could not do no longer matters once it is not used.
    pub(super) fn forget_dictation_problem(&self) {
        let Some(voice) = &self.voice else { return };
        let is_its = |problem: &Problem| {
            matches!(problem.code, ErrorCode::VoiceFilesMissing | ErrorCode::ListeningFailed | ErrorCode::LanguageNotSupported | ErrorCode::SpeechNotAllowed)
        };
        if voice.problem.borrow().as_ref().is_some_and(is_its) {
            voice.problem.take();
            self.model.borrow_mut().forget_aside();
            self.refresh();
        }
    }

    fn voice_fix(&self) -> Option<words::Fix> {
        self.voice.as_ref()?.problem.borrow().as_ref().and_then(words::voice_fix)
    }

    pub(super) fn refresh_voice_settings(&self, window: &SettingsWindow) {
        self.refresh_languages(window);
        let own = self.settings.get(&OWN_WORDS);
        window.set_own_words(list(own.all().iter().map(|(heard, meant)| OwnWordRow { heard: heard.as_str().into(), meant: meant.as_str().into() })));
        self.refresh_mouth(window);
        self.refresh_known(window);
        let replies: SpokenReplies = self.settings.get(&SPOKEN_REPLIES);
        window.set_replies(words::REPLIES.iter().position(|one| *one == replies).unwrap_or_default() as i32);
        let patience = self.settings.get(&PATIENCE);
        window.set_patience(words::PATIENCES.iter().position(|one| *one == patience).unwrap_or(0) as i32);
        window.set_speaks_simply(self.settings.get(&SPEAKS_SIMPLY));
        window.set_waits_for_name(self.settings.get(&WAITS_FOR_NAME));
        window.set_voice_corner(self.settings.get(&VOICE_CORNER));
        window.set_built_in_microphone(self.settings.get(&BUILT_IN_MICROPHONE));
        if let Some(row) = self.voice.as_ref().and_then(|voice| voice.dictation.as_ref()).and_then(|shelf| shelf.rows().into_iter().next()) {
            let (detail, button) = words::dictation(&row);
            window.set_dictation(detail.into());
            window.set_dictation_button(button.into());
            window.set_dictation_failed(row.problem.is_some());
        }
        let fix = self.voice_fix();
        window.set_voice_fix(fix.as_ref().map(|fix| fix.button).unwrap_or_default().into());
        window.set_voice_problem(fix.map(|fix| fix.words).unwrap_or_default().into());
    }

    pub(super) fn show_voice_settings(&self) {
        self.show_settings();
        if let Some(window) = &self.windows.borrow().settings {
            window.invoke_show_voice();
        }
    }

    pub(super) fn may_use_corner(&self, corner: Corner) -> bool {
        self.settings.get(match corner {
            Corner::BottomLeft => &HOT_CORNERS,
            Corner::BottomRight => &VOICE_CORNER,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Also the first time, when the window does not know its size yet. Otherwise the microphone would be open and the orb outside.
    #[test]
    fn all_of_the_orb_is_on_the_display() {
        for area in [Rect::new(0.0, 25.0, 1000.0, 700.0), Rect::new(-1440.0, 100.0, 1440.0, 800.0)] {
            let floor = area.y + area.height - 90.0; // the Dock is there
            let place = orb_place(area, floor);
            assert!(place.x >= area.x && place.y >= area.y && place.x + place.width <= area.x + area.width);
            assert_eq!((place.x + place.width, place.y + place.height), (area.x + area.width, floor), "in the corner, above the Dock");
        }
    }
}
