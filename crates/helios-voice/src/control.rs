//! Decides when somebody speaks to Helios, what is done with it, and when Helios speaks itself. A yes to a card counts only in
//! `Scene::Consent`, which the interface enters for cards that may be answered aloud: in a talk that began by voice, and never about money,
//! deleting or secrets. It has to begin after the card was there, and a voice that is known to be somebody else's never gives it.
use crate::{
    Acquaintance, Command, Ear, Echo, OwnWords, command,
    commands::{Consent, called, consent, is_filler, plain, stop_of},
    ear::{FAR_TO_BEGIN, FAR_TO_GO_ON},
};
mod pending;
use helios_core::{Arbiter, ErrorCode, Hold, Problem, Result, tunables::*};
use helios_platform::{By, Clip, Listener, Mic, Sound, Speaker, Words};
pub use pending::Judged;
use pending::Pending;
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

/// So many decibels above the noise a sentence has to be, or it is drowned in it. The ear counts as speech only what is 10 above the
/// quietest moment. Through a microphone with hiss 9 dB below the speech, where voices can no longer be told apart
/// (docs/findings/voiceprint.md), calculated speech comes out 15 above it, and with hiss 18 dB below, which does no harm, 22 (a test in
/// ear.rs). The line is nearer the first.
pub(crate) const CLEAR: f32 = 17.0;
/// Only noise louder than this drowns anything. In a quiet room a sentence that barely stands out is somebody far from the microphone.
/// So long after a card has gone, a mere yes is still about that card.
const LATE_YES: Duration = Duration::from_secs(5);
const NOISY: f32 = -45.0;

/// A sentence this loud, so far above the noise.
fn is_drowned(level: f32, above_noise: f32) -> bool {
    above_noise < CLEAR && level - above_noise > NOISY
}

/// What the parts tell, from any thread. Bring it to the thread of the control and hand it to `take`.
pub struct News(Inner);
enum Inner {
    Mic(u32, Mic),
    Words(u32, Result<Words>),
    Made(u32, Result<Clip>),
    Played(u32, Result<()>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Off,
    /// Asked for, but the microphone does not hear yet.
    Opening,
    /// It waits to be called by its name, and nothing else that is said is for it.
    Standby,
    Listening,
    /// Somebody speaks. What was understood so far.
    Hearing(String),
    Working,
    Speaking,
}

/// What Helios is busy with. The interface says so, because voice does not know tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scene {
    #[default]
    Idle,
    Working,
    /// It asked the user something and waits. Words can answer that.
    Question,
    /// It waits for a yes on the screen. Words never answer that.
    Approval,
    /// It waits for a yes to the card with this number, and it may be said aloud.
    Consent(u64),
    /// The same, but a yes counts only in a voice that is certainly the user's. Without a known voice it is like `Hand`.
    OwnVoice(u64),
    /// The same, but only a hand may say yes to it. A no can be said.
    Hand(u64),
}

/// What the interface has to do now, before it hands over the next news. Text is what the user said, unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    Command(Command),
    NewTask(String),
    Answer(String),
    AddToTask(String),
    /// Ask the model whether these words are finished and meant for Helios, and hand what it says to `judged` with this number.
    /// Only after `set_can_judge`.
    Judge {
        number: u32,
        words: String,
    },
    /// A question or small talk while a task runs: answer it, and leave the task alone.
    Talk(String),
    /// Stop what runs and do this.
    Instead(String),
    /// It was called by its name, and nothing more was said yet. Show and say that it listens.
    Called,
    /// Show "Please say that again." Somebody spoke while Helios did, so nobody knows whose words they are. Helios is silent now.
    SayAgain,
    /// Show that it was heard, and that Helios did not listen, because it was not the voice of the user.
    SomebodyElse,
    /// These words were read aloud so that Helios learns the voice. They are no order, whatever they say.
    Read(String),
    /// To be done when the running task is over.
    Afterwards(String),
    /// To be done now, and then the running task goes on where it was.
    First(String),
    /// Show "Please confirm on the screen."
    ConfirmOnScreen,
    /// A clear yes to the card with this number.
    Allowed(u64),
    /// A clear no, perhaps with what to do instead.
    Refused(u64, Option<String>),
    /// A yes, but nobody can tell whether it was the voice of the user. Ask for a longer one.
    LongerYes,
    /// Something else was said to a card. Ask for a yes or a no.
    YesOrNo,
    /// If the microphone or the listening failed, voice is off now.
    Failed(Problem),
}

#[derive(Clone, Copy, PartialEq)]
enum Microphone {
    Closed,
    Opening,
    Open { echo_is_removed: bool },
}

struct Utterance {
    number: u32,
    began: Instant,
    /// When somebody was heard last.
    last: Instant,
    words: String,
    /// It is certainly not Helios' own voice.
    is_somebody: bool,
    /// Since when the final words are awaited.
    ended: Option<Instant>,
    saw_approval: bool,
    /// The card that was there when it began, if that may be answered aloud.
    for_card: Option<u64>,
    /// The microphone that heard it. Empty if it changed in the middle.
    microphone: String,
    /// How loud it was, once it is over.
    level: Option<f32>,
    /// So many decibels above the noise, if a pause or the key has ended it.
    above_noise: Option<f32>,
    /// A key was held for it, so it is certainly meant for Helios.
    is_held: bool,
    /// Nobody has spoken for a moment, and it was asked for what was said so far.
    pauses: bool,
    /// The words are all that was said before this pause.
    is_all: bool,
    /// What a model says in this pause, and about which words. None: nothing yet.
    is_whole: Option<(Vec<String>, bool)>,
    /// It was taken for unfinished, and nothing more came for a long while.
    has_waited: bool,
}

/// The key that talks is down.
#[derive(Clone, Copy)]
struct Held {
    since: Instant,
    /// The microphone is open only for the key, and closes with it.
    opened: bool,
}

/// One sentence plays while the next is being made.
struct Speech {
    turn: u32,
    waiting: VecDeque<String>,
    making: Option<String>,
    made: Option<(String, Clip)>,
    playing: Option<String>,
    /// Something has to have happened by then.
    until: Instant,
}

/// A card that is read aloud, and how much of that has really been heard.
struct Reading {
    card: u64,
    /// The speech it belongs to, and how many sentences of that are still to be played until the end of the card. They are counted and not compared: a
    /// text on the card may say anything, also what a card ends with.
    turn: u32,
    left: usize,
    /// How many of them are only the text that would be typed, and the question after it.
    rest: usize,
    heard: Heard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heard {
    Nothing,
    /// What it is about, where and for whom. Only the long text may be missing.
    Essence,
    All,
}

pub struct VoiceControl {
    reading: Option<Reading>,
    arbiter: Arbiter,
    sound: Arc<dyn Sound>,
    listener: Box<dyn Listener>,
    speaker: Box<dyn Speaker>,
    tell: Arc<dyn Fn(News) + Send + Sync>,
    microphone: Microphone,
    scene: Scene,
    ear: Ear,
    /// What was heard just before, because nobody notices a word before it has begun.
    before: VecDeque<(Instant, Clip)>,
    /// Since a stop in the middle of a sentence. The rest of it is not listened to.
    ignores_since: Option<Instant>,
    held: Option<Held>,
    /// Only the last one can still be going on. The others wait for their final words.
    utterances: Vec<Utterance>,
    speech: Option<Speech>,
    /// What was left to say when Helios fell silent for somebody. If that was its own voice, it goes on with it.
    cut_off: Vec<String>,
    /// The speech it is from.
    cut_turn: u32,
    /// Since when Helios says nothing any more.
    silent_since: Option<Instant>,
    /// How often it has taken itself for somebody in this answer.
    mistakes: u32,
    echo: Echo,
    knows: Acquaintance,
    /// The microphone that hears, as loudness is learned for it, and whether the computer's own could be taken instead.
    device: (String, bool),
    /// Given to everything that is begun, so that late news of something older are noticed.
    number: u32,
    session: u32,
    holds: bool,
    can_judge: bool,
    learns: bool,
    /// It only listens to what is said to it by its name, for whoever cannot press anything to begin.
    waits_for_name: bool,
    /// Something was said since the microphone was opened. What comes first after somebody has opened it by hand is certainly for Helios.
    has_heard: bool,
    /// It was called and has asked what there is. Until then the next sentence is for it, and only that one.
    called_until: Option<Instant>,
    /// Put into everything that was said, before it is looked at.
    own_words: OwnWords,
    /// So long somebody may be silent in the middle of a sentence.
    patience: Duration,
    /// Until then it listens without the name.
    awake_until: Option<Instant>,
    expects_answer: bool,
    /// When the last card went.
    card_gone: Option<Instant>,
    judgements: u32,
    pending: Option<Pending>,
    last_clip: Instant,
    last_use: Instant,
}

impl VoiceControl {
    pub fn new(
        arbiter: Arbiter,
        sound: Arc<dyn Sound>,
        listener: Box<dyn Listener>,
        speaker: Box<dyn Speaker>,
        tell: impl Fn(News) + Send + Sync + 'static,
    ) -> Self {
        let now = Instant::now();
        Self {
            reading: None,
            arbiter,
            sound,
            listener,
            speaker,
            tell: Arc::new(tell),
            microphone: Microphone::Closed,
            scene: Scene::Idle,
            ear: Ear::default(),
            before: VecDeque::new(),
            ignores_since: None,
            held: None,
            utterances: vec![],
            speech: None,
            cut_off: vec![],
            cut_turn: 0,
            silent_since: None,
            mistakes: 0,
            echo: Echo::default(),
            knows: Acquaintance::default(),
            device: Default::default(),
            number: 0,
            session: 0,
            holds: false,
            can_judge: false,
            learns: false,
            waits_for_name: false,
            has_heard: false,
            called_until: None,
            own_words: OwnWords::default(),
            patience: UTTERANCE_PAUSE,
            awake_until: None,
            expects_answer: false,
            card_gone: None,
            judgements: 0,
            pending: None,
            last_clip: now,
            last_use: now,
        }
    }

    pub fn state(&self) -> State {
        let asleep = matches!(self.microphone, Microphone::Open { .. }) && self.is_asleep();
        if let Some(utterance) = self.utterances.iter().rev().find(|one| one.is_somebody && (!asleep || called(&one.words).is_some())) {
            State::Hearing(utterance.words.clone())
        } else if self.speech.is_some() {
            State::Speaking
        } else if let Some(pending) = &self.pending {
            State::Hearing(pending.words.clone())
        } else if self.microphone == Microphone::Closed {
            State::Off
        } else if self.microphone == Microphone::Opening {
            State::Opening
        } else if matches!(self.scene, Scene::Working | Scene::Approval) {
            State::Working
        } else if asleep {
            State::Standby
        } else {
            State::Listening
        }
    }

    /// What was said so far in the sentence that goes on now, if it is certain that it is for Helios: the key is down, it was called by its name, or it
    /// is the first thing after somebody has begun to talk to it. Whose voice it is shows only at the end, so with "Only my voice" the key has to be down.
    pub fn meant_so_far(&self) -> Option<String> {
        let one = self.utterances.last().filter(|one| one.ended.is_none() && one.is_somebody && self.scene == Scene::Idle && !self.learns)?;
        let name = called(&one.words);
        let is_first = !self.waits_for_name && !self.has_heard && !self.echo.is_near(one.began);
        let before = self.pending.as_ref().filter(|pending| pending.is_unfinished());
        let is_meant = one.is_held
            || !self.knows.tells_apart() && (name.is_some() || is_first || before.is_some() || self.called_until.is_some_and(|until| one.last < until));
        let words = is_meant.then(|| name.unwrap_or_else(|| one.words.trim().to_string())).filter(|words| !words.is_empty());
        // What was said before they looked for a word belongs to it.
        words.map(|words| before.map_or_else(String::new, |before| format!("{} ", before.words)) + &self.own_words.mend(&words))
    }

    /// The same in a pause, which may be the end: whether it is whole can be asked now already.
    pub fn meant_in_a_pause(&self) -> Option<String> {
        self.meant_so_far().filter(|_| self.can_judge && self.utterances.last().is_some_and(|one| one.pauses))
    }

    /// What a model says about the words of `meant_in_a_pause`. It counts once it is sure that these are all that was said, and not if more has come since.
    pub fn judged_in_a_pause(&mut self, words: &str, is_whole: bool) {
        if self.meant_in_a_pause().is_some_and(|now| now == words)
            && let Some(one) = self.utterances.last_mut()
        {
            one.is_whole = Some((plain(&one.words), is_whole));
        }
    }

    /// The microphone is open or opening, whatever else goes on.
    pub fn is_open(&self) -> bool {
        self.microphone != Microphone::Closed
    }

    /// For the orb, from 0 to 1.
    pub fn loudness(&self) -> f32 {
        if matches!(self.microphone, Microphone::Open { .. }) { self.ear.loudness() } else { 0.0 }
    }

    /// Opens the microphone. If Helios speaks, it falls silent: whoever does this wants to say something.
    pub fn start(&mut self, now: Instant) -> Result<()> {
        if self.microphone != Microphone::Closed {
            return Ok(());
        }
        self.listener.ready()?;
        self.fall_silent(now);
        self.session += 1;
        let (tell, session) = (self.tell.clone(), self.session);
        // Whoever wants to tell near from far needs everything as loud as it is.
        self.sound.keeps_levels(self.learns || self.knows.tells_apart());
        self.sound.open(Arc::new(move |mic| tell(News(Inner::Mic(session, mic)))))?;
        self.microphone = Microphone::Opening;
        self.ear = Ear::default();
        self.ignores_since = None;
        self.has_heard = false;
        (self.last_clip, self.last_use) = (now, now);
        Ok(())
    }

    /// A key that talks went down. Until `release`, a pause ends nothing and what is said is meant for Helios.
    pub fn hold(&mut self, now: Instant) -> Result<()> {
        if self.held.is_some() {
            return Ok(());
        }
        let opened = self.microphone == Microphone::Closed;
        self.start(now)?;
        self.fall_silent(now);
        self.ignores_since = None;
        self.held = Some(Held { since: now, opened });
        if let Some(one) = self.utterances.last_mut().filter(|one| one.ended.is_none()) {
            (one.is_held, one.is_somebody) = (true, true);
        }
        Ok(())
    }

    /// The key was let go: what was said is complete. Nothing happens if voice has ended or was stopped since `hold`.
    pub fn release(&mut self, now: Instant) {
        let Some(held) = self.held.take() else { return };
        if let Some(one) = self.utterances.last_mut().filter(|one| one.ended.is_none()) {
            one.ended = Some(now);
            one.level = self.ear.take_level();
            one.above_noise = one.level.map(|level| self.ear.above_noise(level));
            self.listener.finish(self.ear.silent());
        }
        if held.opened {
            self.microphone = Microphone::Closed;
            self.sound.close();
            self.before.clear();
        }
    }

    /// Closes the microphone and ends everything that was going on. What was half said is forgotten.
    pub fn end(&mut self, now: Instant) {
        self.held = None;
        if self.microphone != Microphone::Closed {
            self.microphone = Microphone::Closed;
            self.listener.cancel();
            self.sound.close();
        } else if !self.utterances.is_empty() {
            self.listener.cancel(); // a key was let go, and the final words are still to come
        }
        self.utterances.clear();
        self.before.clear();
        (self.called_until, self.awake_until) = (None, None);
        self.forget();
        self.fall_silent(now);
        self.let_go();
    }

    /// After a stop: whatever was half said or half heard is forgotten, and nothing is said any more. The microphone stays open,
    /// because the user has ended a task and not the talk.
    pub fn quiet(&mut self, now: Instant) {
        if self.held.take().is_some_and(|held| held.opened) {
            return self.end(now);
        }
        if !self.utterances.is_empty() {
            self.listener.cancel();
        }
        let is_speaking = self.ear.silent() < UTTERANCE_PAUSE && (!self.ear.voiced().is_zero() || self.utterances.iter().any(|one| one.ended.is_none()));
        self.ignores_since = is_speaking.then_some(now);
        self.utterances.clear();
        self.before.clear();
        self.ear.take_level();
        self.called_until = None;
        self.forget();
        self.fall_silent(now);
        self.let_go();
        self.last_use = now;
    }

    /// Whether the voice of the user is known and can be told from others.
    pub fn tells_apart(&self) -> bool {
        self.knows.tells_apart()
    }
    /// What is known of the user's voice, to be shared with whoever listens.
    pub fn set_acquaintance(&mut self, knows: Acquaintance) {
        self.knows = knows;
    }

    /// Some if the user has to be told now that voices cannot be told apart on this microphone: whether the computer's own can be offered.
    pub fn take_poor_note(&mut self) -> Option<bool> {
        self.knows.take_untold(&self.device.0).then_some(self.device.1)
    }

    /// Until this is taken back, everything that is said is only read aloud. A stop still stops.
    pub fn set_learns(&mut self, learns: bool) {
        self.learns = learns;
    }

    /// With this it waits for its name whenever nothing goes on, and never stops listening by itself.
    pub fn set_waits_for_name(&mut self, waits: bool) {
        self.called_until = None;
        self.waits_for_name = waits;
    }

    pub fn set_own_words(&mut self, words: OwnWords) {
        self.own_words = words;
    }

    pub fn set_patience(&mut self, pause: Duration) {
        self.patience = pause;
    }

    /// "Stop" while nothing runs: it says nothing any more and waits for its name again. False if it does not wait for one, and the talk may end.
    pub fn doze(&mut self, now: Instant) -> bool {
        self.called_until = None;
        if self.waits_for_name {
            self.fall_silent(now);
            self.awake_until = None;
        }
        self.waits_for_name
    }

    /// Nothing goes on, and what is said now is not for Helios unless it is called.
    fn is_asleep(&self) -> bool {
        self.waits_for_name
            && self.scene == Scene::Idle
            && self.speech.is_none()
            && self.pending.is_none()
            && self.held.is_none()
            && !self.learns
            && self.awake_until.is_none()
    }

    pub fn set_scene(&mut self, scene: Scene) {
        let is_card = |scene: Scene| matches!(scene, Scene::Approval | Scene::Consent(_) | Scene::OwnVoice(_) | Scene::Hand(_));
        if is_card(self.scene) && !is_card(scene) {
            self.card_gone = Some(self.last_clip); // as good as now: one comes many times a second
        }
        self.scene = scene;
        if scene == Scene::Approval {
            self.utterances.iter_mut().for_each(|one| one.saw_approval = true);
            self.has_seen_approval();
        } else if matches!(scene, Scene::Consent(_) | Scene::OwnVoice(_) | Scene::Hand(_)) {
            self.has_seen_approval(); // what waits to be judged was said before it
        }
    }

    /// Says this after what is still being said. Nothing while somebody else speaks; it is on the screen too.
    /// Ask `speaks` first whether it should be said at all.
    pub fn say(&mut self, answer: &str, now: Instant) {
        self.say_sentences(crate::sentences(&crate::readable(answer)), now);
    }

    /// Reads a card, without leaving anything out: first what it is about, then the rest. False if that cannot be done now.
    pub fn read_card(&mut self, card: u64, (essence, rest): (&str, &str), now: Instant) -> bool {
        let (mut all, rest) = (crate::sentences(essence), crate::sentences(rest));
        if all.is_empty() || rest.is_empty() {
            return false;
        }
        let rest_of_it = rest.len();
        all.extend(rest);
        if !self.say_sentences(all, now) {
            return false;
        }
        let Some(speech) = &self.speech else { return false };
        let left = speech.waiting.len() + [speech.making.is_some(), speech.made.is_some(), speech.playing.is_some()].map(usize::from).iter().sum::<usize>();
        self.reading = Some(Reading { card, turn: speech.turn, left, rest: rest_of_it, heard: Heard::Nothing });
        true
    }

    /// How much of this card was heard. None if nobody has begun to read it, or if the sound has failed over it.
    pub fn heard(&self, card: u64) -> Option<Heard> {
        self.reading.as_ref().filter(|reading| reading.card == card).map(|reading| reading.heard)
    }

    fn say_sentences(&mut self, sentences: Vec<String>, now: Instant) -> bool {
        if sentences.is_empty() || self.somebody_speaks() || self.microphone == Microphone::Opening {
            return false;
        }
        if let Some(speech) = &mut self.speech {
            speech.waiting.extend(sentences);
        } else {
            self.mistakes = 0;
            self.speak(sentences, now);
        }
        self.speak_on(now);
        true
    }

    fn speak(&mut self, sentences: Vec<String>, now: Instant) {
        self.number += 1;
        self.speech = Some(Speech { turn: self.number, waiting: sentences.into(), making: None, made: None, playing: None, until: now });
    }

    /// Ends what Helios says. It keeps listening.
    pub fn fall_silent(&mut self, now: Instant) {
        self.cut_off.clear();
        if self.speech.take().is_some() {
            self.sound.silence();
            self.echo.ended(now);
            self.silent_since = Some(now);
        }
    }

    /// Hand over all news here, in their order, and do what comes back before the next one.
    pub fn take(&mut self, news: News, now: Instant) -> Option<Order> {
        self.settle_hold();
        let order = match news.0 {
            Inner::Mic(session, _) if session != self.session || self.microphone == Microphone::Closed => None,
            Inner::Mic(_, Mic::Open { echo_is_removed, device }) => {
                self.microphone = Microphone::Open { echo_is_removed };
                // With the echo removal of the system the same microphone is another one to the ear: it is much louder or quieter.
                let id = if echo_is_removed || device.id.is_empty() { device.id } else { format!("{} raw", device.id) };
                if id != self.device.0 {
                    self.ear.take_level();
                    self.utterances.iter_mut().filter(|one| one.ended.is_none()).for_each(|one| one.microphone.clear());
                }
                self.device = (id, device.offers_built_in);
                self.last_clip = now;
                None
            }
            Inner::Mic(_, Mic::Clip(clip)) => self.hear(clip, now),
            Inner::Mic(_, Mic::Failed(problem)) => self.fail(problem, now),
            Inner::Words(number, words) => self.understand(number, words, now),
            Inner::Made(turn, clip) => self.made(turn, clip, now),
            Inner::Played(turn, end) => self.played(turn, end, now),
        };
        order.or_else(|| self.late(now))
    }

    /// Call it a few times a second while the state is not Off. It notices what should have come and did not.
    pub fn tick(&mut self, now: Instant) -> Option<Order> {
        self.settle_hold();
        self.late(now)
    }

    // Listening

    fn somebody_speaks(&self) -> bool {
        self.utterances.iter().any(|one| one.is_somebody)
    }

    /// The hold ends with the first news after the last utterance. So what an order says has been done before Helios may act
    /// again, and nothing slips through between "stop" and the stop.
    fn settle_hold(&mut self) {
        if !self.utterances.iter().any(|one| self.is_stop(one)) {
            self.let_go();
        }
    }

    /// So far it is nothing but a stop, and not one that Helios is just saying itself.
    fn is_stop(&self, one: &Utterance) -> bool {
        stop_of(&plain(&one.words)).is_some() && !self.echo.is_beginning(&one.words, one.began)
    }

    /// Only for words that mean a stop or a change. While somebody merely talks, to Helios or to others, the task goes on: there may be people
    /// in the next room for hours. Whatever is asked meanwhile is judged and answered beside it.
    fn pause_task(&mut self) {
        self.arbiter.hold(Hold::Voice);
        self.holds = true;
    }

    fn let_go(&mut self) {
        if std::mem::take(&mut self.holds) {
            self.arbiter.release(Hold::Voice);
        }
    }

    fn hear(&mut self, clip: Clip, now: Instant) -> Option<Order> {
        self.last_clip = now;
        // The network knows 16,000 samples a second. A microphone that gives fewer has lost what tells voices apart.
        if clip.rate > 0 && clip.rate < helios_voiceprint::RATE {
            self.knows.is_narrow(&self.device.0);
        }
        // Faint voices are not even written down, but only while nothing goes on that somebody may want to stop: anybody may stop
        // Helios, however faint. Then everything is written down, and what is faint and no stop is dropped afterwards.
        let is_idle = self.scene == Scene::Idle
            && self.speech.is_none()
            && self.pending.is_none()
            && self.held.is_none()
            && self.utterances.iter().all(|one| one.ended.is_none());
        self.ear.set_usual(if is_idle { self.knows.usual(&self.device.0) } else { None });
        self.ear.hear(&clip);
        if let Some(since) = self.ignores_since {
            // Until the next pause. A noise that never ends must not make Helios deaf.
            if self.ear.silent() < UTTERANCE_PAUSE && now.duration_since(since) < UTTERANCE_LONGEST {
                return None;
            }
            self.ignores_since = None;
        }
        let is_open = self.utterances.last().is_some_and(|one| one.ended.is_none());
        if is_open {
            self.listener.hear(&clip);
        } else {
            self.before.push_back((now, clip));
            while self.before.iter().skip(1).map(|(_, clip)| clip.lasts()).sum::<Duration>() >= UTTERANCE_BEFORE {
                self.before.pop_front();
            }
            if self.ear.voiced() < UTTERANCE_START {
                if self.ear.silent() >= UTTERANCE_PAUSE {
                    self.ear.take_level(); // a noise that was no speech
                }
                return None;
            }
            if let Err(problem) = self.begin(now) {
                return self.fail(problem, now);
            }
        }
        self.notice_somebody(now);
        let one = self.utterances.last_mut()?;
        one.last = one.last.max(now.checked_sub(self.ear.silent()).unwrap_or(now));
        // Whoever wants to stop is not kept waiting, however patient Helios is.
        let is_judged = self.can_judge && self.scene == Scene::Idle && !self.expects_answer && !self.learns;
        let pause = match self.patience {
            _ if stop_of(&plain(&one.words)).is_some() => UTTERANCE_PAUSE,
            // They look for a word. The sentence stays one, because its parts alone are understood less well.
            UTTERANCE_PAUSE if is_judged && one.is_all => {
                match one.is_whole.as_ref().filter(|(words, _)| *words == plain(&one.words)).map(|(_, is_whole)| *is_whole) {
                    Some(true) => UTTERANCE_PAUSE_JUDGED,
                    Some(false) => UNFINISHED_WAIT,
                    None => UTTERANCE_PAUSE_ASKED,
                }
            }
            patience => patience,
        };
        if (self.ear.silent() >= pause && self.held.is_none()) || now.duration_since(one.began) >= UTTERANCE_LONGEST {
            one.ended = Some(now);
            one.has_waited = pause == UNFINISHED_WAIT;
            one.level = self.ear.take_level();
            one.above_noise = one.level.map(|level| self.ear.above_noise(level));
            self.listener.finish(self.ear.silent());
        } else if self.ear.silent() < PAUSE_LOOKED_AT {
            (one.pauses, one.is_all, one.is_whole) = (false, false, None);
        } else if is_judged && !std::mem::replace(&mut one.pauses, true) {
            self.listener.pauses();
        }
        None
    }

    fn begin(&mut self, now: Instant) -> Result<()> {
        self.number += 1;
        let tell = self.tell.clone();
        self.listener.begin(self.number, Arc::new(move |number, words| tell(News(Inner::Words(number, words)))))?;
        let began = now.checked_sub(self.ear.voiced()).unwrap_or(now);
        // Either it counts as spoken while Helios did, or none of its sound is from then.
        let is_near = self.echo.is_near(began);
        for (end, clip) in self.before.drain(..) {
            if is_near || !self.echo.is_near(end.checked_sub(clip.lasts()).unwrap_or(end)) {
                self.listener.hear(&clip);
            }
        }
        self.utterances.push(Utterance {
            is_held: self.held.is_some(),
            pauses: false,
            is_all: false,
            is_whole: None,
            has_waited: false,
            number: self.number,
            began,
            last: now,
            words: String::new(),
            is_somebody: self.held.is_some(),
            ended: None,
            saw_approval: self.scene == Scene::Approval,
            for_card: if let Scene::Consent(number) | Scene::OwnVoice(number) | Scene::Hand(number) = self.scene { Some(number) } else { None },
            microphone: self.device.0.clone(),
            level: None,
            above_noise: None,
        });
        Ok(())
    }

    /// Much quieter than the user usually is there, so somebody far away. While Helios speaks, the echo removal of the system can make
    /// the user quieter, so it takes more.
    fn is_faint(&self, level: Option<f32>, microphone: &str, while_speaking: bool) -> bool {
        let far = if while_speaking { FAR_TO_GO_ON } else { FAR_TO_BEGIN };
        level.zip(self.knows.usual(microphone)).is_some_and(|(level, usual)| level < usual - far)
    }

    /// While Helios speaks, what it hears may be itself. Then only a voice that lasts, or words Helios did not say, count.
    fn notice_somebody(&mut self, now: Instant) {
        if self.utterances.last().is_some_and(|one| self.is_stop(one)) {
            self.pause_task();
        }
        let lasts = self.ear.voiced() >= INTERRUPT && self.microphone == Microphone::Open { echo_is_removed: true };
        // Somebody far away counts only with a stop.
        let faint = self.utterances.last().is_some_and(|one| {
            let level = one.level.or_else(|| self.ear.level());
            !one.is_held && self.is_faint(level, &one.microphone, self.echo.is_near(one.began))
        });
        let Some(one) = self.utterances.last_mut().filter(|one| !one.is_somebody) else { return };
        // One odd word can be misheard. A stop counts at once only if Helios is not just beginning to say that; the final words
        // decide in any case.
        let words = plain(&one.words);
        // Once it has taken itself for somebody, sounds alone say nothing here, and the words have to be quite different.
        let is_doubtful = self.mistakes > 0;
        let share = self.echo.share(&one.words, one.began);
        let is_different = if is_doubtful { words.len() > 2 && share < 0.4 } else { words.len() > 1 && share < ECHO_SHARE };
        let is_stop = stop_of(&words).is_some() && !self.echo.is_beginning(&one.words, one.began);
        let is_alone = !self.echo.is_near(one.began);
        let is_voice = one.words.is_empty() && lasts && !is_doubtful && one.ended.is_none();
        if is_stop || !faint && (is_alone || is_different || is_voice) {
            one.is_somebody = true;
            self.cut_turn = self.speech.as_ref().map_or(0, |speech| speech.turn);
            let left = self.speech.as_mut().map(|speech| {
                let made = speech.made.take().map(|(sentence, _)| sentence);
                speech.playing.take().into_iter().chain(made).chain(speech.making.take()).chain(speech.waiting.drain(..)).collect()
            });
            self.fall_silent(now);
            self.cut_off = left.unwrap_or_default();
        }
    }

    fn understand(&mut self, number: u32, words: Result<Words>, now: Instant) -> Option<Order> {
        let at = self.utterances.iter().position(|one| one.number == number)?;
        match words {
            Err(problem) => self.fail(problem, now),
            Ok(words) => {
                self.utterances[at].is_all |= words.is_all && self.utterances[at].pauses;
                self.utterances[at].words = words.text;
                if words.is_final {
                    return self.settle(at, Some(words.by), now);
                }
                self.notice_somebody(now);
                None
            }
        }
    }

    /// The utterance is complete.
    /// `by`: who said it. None if the dictation never said that these are all the words.
    fn settle(&mut self, at: usize, by: Option<By>, now: Instant) -> Option<Order> {
        let (is_final, by) = (by.is_some(), by.unwrap_or_default());
        let one = self.utterances.remove(at);
        let text = one.words.trim();
        self.has_heard |= !text.is_empty();
        if plain(text).is_empty() {
            self.go_on(now);
            return None;
        }
        // Who holds a key is a person, speaks to Helios, and has made it fall silent.
        let is_near = !one.is_held && self.echo.is_near(one.began);
        let stop = match (is_near, one.is_somebody) {
            // It is known that a person speaks, so there is nothing to compare with.
            (true, true) => Echo::default().stop(text, one.began, one.last),
            (true, false) => self.echo.stop(text, one.began, one.last),
            (false, _) => stop_of(&plain(text)),
        };
        if is_near && stop.is_none() && !one.is_somebody && self.echo.is_echo(text, one.began) {
            return None;
        }
        // Who is recognized is not too faint, and Helios gets used to them.
        let faint = !one.is_held && by != By::CertainlyUser && self.is_faint(one.level, &one.microphone, is_near);
        // What the microphone is like is judged only by what was certainly the user, or a stranger could decide it.
        let drowned = one.level.zip(one.above_noise).map(|(level, above)| is_drowned(level, above));
        let is_sure = by == By::CertainlyUser || one.is_held;
        if is_sure
            && !is_near
            && !self.learns
            && let Some(drowned) = drowned
        {
            self.knows.heard_clearly(&one.microphone, !drowned);
        }
        if by == By::CertainlyUser
            && !is_near
            && let Some(level) = one.level
        {
            self.knows.was_user(&one.microphone, level);
        }
        if faint && stop.is_none() {
            self.go_on(now);
            return None;
        }
        if self.learns && stop.is_none() {
            self.last_use = now;
            // Helios itself may be in it, and it must never learn its own voice. Whoever was too quick says it once more.
            if is_near {
                return Some(Order::Read(String::new()));
            }
            self.knows.read_at(&one.microphone, one.level, drowned == Some(true));
            return Some(Order::Read(text.into()));
        }
        // Everybody may stop Helios. Whoever holds the key is trusted, also with a cold.
        if by == By::SomebodyElse && stop.is_none() && !one.is_held {
            self.go_on(now);
            return Some(Order::SomebodyElse);
        }
        // The voice of Helios ends with Helios, a moment later at most.
        let clear = self.silent_since.filter(|_| self.speech.is_none()).map(|since| since + ECHO_BEGINS);
        let goes_on = clear.is_some_and(|clear| one.last >= clear + VOICE_GOES_ON);
        if is_near && stop.is_none() && !one.saw_approval && !goes_on {
            self.go_on(now);
            return None;
        }
        // From here on with the words of the user put in. A stop, a pause, the other commands and a yes to a card are still looked for in what was
        // really said, so nothing in that list can switch off a stop or make a yes.
        let said = text;
        let mended = self.own_words.mend(said);
        let text = mended.as_str();
        // A filler is nothing to act on, unless Helios waits for an answer.
        if stop.is_none() && !one.is_held && !one.saw_approval && self.scene != Scene::Question && !self.expects_answer && is_filler(text) {
            self.hesitates(now);
            self.go_on(now);
            return None;
        }
        let is_called = called(text).or_else(|| called(said));
        let was_asleep = self.is_asleep() && !one.is_held;
        if was_asleep && is_called.is_none() {
            return None; // somebody talks to somebody else. Nothing of it is kept
        }
        // Taken by whatever is said next, also by a "never mind".
        let is_awaited = self.called_until.take().is_some_and(|until| now < until);
        // Without a model that can tell what is meant for it, it takes only its name for a beginning, also shortly after an answer.
        let is_unclear = self.waits_for_name && self.scene == Scene::Idle && !self.can_judge && !self.expects_answer && !is_awaited && !one.is_held;
        if is_unclear && is_called.is_none() && stop.is_none() {
            return None;
        }
        // What is merely overheard keeps nobody awake, or a family that goes on talking would never be rid of it. What Helios takes up does, when it
        // works, asks or answers.
        if is_called.is_some() || one.is_held || self.scene == Scene::Question {
            self.stays_awake(now);
        }
        let really = called(said).filter(|rest| self.waits_for_name && !rest.is_empty()).unwrap_or_else(|| said.to_string());
        let text = match &is_called {
            Some(rest) if rest.is_empty() => {
                self.called_until = Some(now + STAYS_AWAKE);
                return Some(Order::Called);
            }
            Some(rest) if self.waits_for_name => rest.as_str(),
            _ => text,
        };
        let stop = stop.or_else(|| {
            [said, mended.as_str()].into_iter().find_map(|words| {
                let rest = called(words)?;
                stop_of(&plain(if self.waits_for_name { &rest } else { words }))
            })
        });
        let cut_off = std::mem::take(&mut self.cut_off);
        let is_person = clear.is_some_and(|clear| clear.saturating_duration_since(one.began) <= VOICE_MIXED);
        self.fall_silent(now);
        self.last_use = now;
        // Somebody who wants to stop always can. "Go on" sounds like a yes. Nothing may begin before that is carried out.
        if let Some(stop) = stop {
            self.pause_task();
            self.obey(stop);
            return Some(Order::Command(stop));
        }
        if let Scene::OwnVoice(number) = self.scene
            && self.knows.tells_apart()
        {
            let is_for_it = one.for_card == Some(number) && !(is_near && !is_person);
            return Some(match consent(&really) {
                _ if !is_for_it => Order::YesOrNo,
                Consent::Yes if !is_final => Order::YesOrNo,
                // A key that is held down says nothing about who speaks.
                Consent::Yes if by != By::CertainlyUser => Order::LongerYes,
                Consent::Yes => Order::Allowed(number),
                Consent::No => Order::Refused(number, None),
                Consent::Instead(words) => Order::Refused(number, Some(self.own_words.mend(&words))),
                Consent::Unclear => Order::YesOrNo,
            });
        }
        if let Scene::Hand(number) | Scene::OwnVoice(number) = self.scene {
            let is_for_it = one.for_card == Some(number) && !(is_near && !is_person);
            return Some(match consent(&really) {
                Consent::No if is_for_it => Order::Refused(number, None),
                Consent::Instead(words) if is_for_it => Order::Refused(number, Some(self.own_words.mend(&words))),
                _ => Order::ConfirmOnScreen,
            });
        }
        if let Scene::Consent(number) = self.scene {
            let is_for_it = one.for_card == Some(number) && !(is_near && !is_person);
            return Some(match consent(&really) {
                _ if !is_for_it => Order::YesOrNo,
                Consent::Yes if !is_final => Order::YesOrNo,
                // The user wants only their own voice to count, and one word is too short to know it by.
                Consent::Yes if self.knows.has_user() && !one.is_held && !matches!(by, By::User | By::CertainlyUser) => Order::LongerYes,
                Consent::Yes => Order::Allowed(number),
                Consent::No => Order::Refused(number, None),
                Consent::Instead(words) => Order::Refused(number, Some(self.own_words.mend(&words))),
                Consent::Unclear => Order::YesOrNo,
            });
        }
        if one.saw_approval {
            return Some(Order::ConfirmOnScreen);
        }
        // The card has gone meanwhile. Words that were for it are no order.
        if one.for_card.is_some() {
            return None;
        }
        // Nor is a yes that came a moment too late: the card was answered by then. If Helios has asked something since, it is for that.
        let is_late = self.card_gone.is_some_and(|gone| one.began.saturating_duration_since(gone) < LATE_YES);
        if is_late && self.scene != Scene::Question && !self.expects_answer && consent(&really) == Consent::Yes {
            return None;
        }
        if is_near && !is_person {
            return Some(Order::SayAgain);
        }
        // Also with its name, which stays on the words unless Helios waits for it.
        let found = |words: &str| command(words).or_else(|| called(words).and_then(|rest| command(&rest)).filter(|command| *command == Command::Repeat));
        Some(match found(&really).or_else(|| found(text)) {
            Some(command) => {
                self.obey(command);
                Order::Command(command)
            }
            None => {
                let is_meant = one.is_held || is_awaited;
                self.sort(text, cut_off, (is_meant, one.has_waited), now)
            }
        })
    }

    fn stays_awake(&mut self, now: Instant) {
        self.awake_until = self.waits_for_name.then(|| now + STAYS_AWAKE);
    }

    /// Helios had fallen silent for its own voice, or for a cough. It says the rest, but not for ever.
    fn go_on(&mut self, now: Instant) {
        let rest = std::mem::take(&mut self.cut_off);
        if rest.is_empty() || self.speech.is_some() || self.somebody_speaks() {
            return;
        }
        self.mistakes += 1;
        self.let_go();
        if self.mistakes < 2 {
            self.speak(rest, now);
            // What is left of a card is all there, from the sentence on that was cut off.
            if let (Some(reading), Some(speech)) = (self.reading.as_mut().filter(|reading| reading.turn == self.cut_turn), &self.speech) {
                reading.turn = speech.turn;
            }
            self.speak_on(now);
        }
    }

    fn fail(&mut self, problem: Problem, now: Instant) -> Option<Order> {
        self.end(now);
        Some(Order::Failed(problem))
    }

    fn late(&mut self, now: Instant) -> Option<Order> {
        // The news that the key was let go can get lost.
        if self.held.is_some_and(|held| now.duration_since(held.since) >= UTTERANCE_LONGEST) {
            self.release(now);
        }
        if self.speech.as_ref().is_some_and(|speech| now > speech.until) {
            self.reading_failed();
            self.fall_silent(now);
            return Some(Order::Failed(Problem::new(ErrorCode::AudioFailed)));
        }
        let is_closed = self.microphone == Microphone::Closed;
        if !is_closed && now.duration_since(self.last_clip) > SOUND_LOST {
            return self.fail(Problem::new(ErrorCode::AudioFailed), now);
        }
        let waits = |one: &Utterance| one.ended.is_some_and(|ended| now.duration_since(ended) > FINAL_WORDS);
        if let Some(at) = self.utterances.iter().position(waits) {
            return self.settle(at, None, now); // the sentence may have gone on
        }
        if let Some(order) = self.overdue(now) {
            return Some(order);
        }
        if is_closed {
            return None;
        }
        let is_busy = self.pending.is_some()
            || self.speech.is_some()
            || matches!(self.scene, Scene::Working | Scene::Approval | Scene::Consent(_) | Scene::OwnVoice(_) | Scene::Hand(_))
            || self.utterances.iter().any(|one| !one.words.is_empty());
        if is_busy {
            self.last_use = now;
            // Counted from the end of its answer, and not from the question. What is merely overheard keeps nobody awake.
            if self.awake_until.is_some() && (self.speech.is_some() || self.scene != Scene::Idle) {
                self.stays_awake(now);
            }
        } else if self.waits_for_name {
            if self.awake_until.is_some_and(|until| now >= until) && self.utterances.is_empty() {
                self.awake_until = None;
            }
        } else if self.utterances.is_empty() && now.duration_since(self.last_use) >= LISTEN_IDLE {
            self.end(now);
        }
        None
    }

    // Speaking

    fn speak_on(&mut self, now: Instant) {
        let Some(speech) = &mut self.speech else { return };
        let turn = speech.turn;
        if speech.playing.is_none()
            && let Some((sentence, clip)) = speech.made.take()
        {
            speech.playing = Some(sentence.clone());
            speech.until = now + clip.lasts() + SPEECH_LOST;
            self.echo.began(&sentence, now);
            let tell = self.tell.clone();
            self.sound.play(clip, Box::new(move |end| tell(News(Inner::Played(turn, end)))));
        }
        if speech.making.is_none()
            && speech.made.is_none()
            && let Some(sentence) = speech.waiting.pop_front()
        {
            let tell = self.tell.clone();
            self.speaker.speak(&sentence, Box::new(move |clip| tell(News(Inner::Made(turn, clip)))));
            speech.making = Some(sentence);
            speech.until = speech.until.max(now + SPEECH_LOST);
        }
        if speech.playing.is_none() && speech.making.is_none() && speech.made.is_none() {
            self.fall_silent(now);
        }
    }

    fn made(&mut self, turn: u32, clip: Result<Clip>, now: Instant) -> Option<Order> {
        let speech = self.speech.as_mut().filter(|speech| speech.turn == turn)?;
        let sentence = speech.making.take()?;
        match clip {
            Ok(clip) => speech.made = Some((sentence, clip)),
            Err(problem) => {
                self.reading_failed();
                self.fall_silent(now);
                return Some(Order::Failed(problem));
            }
        }
        self.speak_on(now);
        None
    }

    /// What was not heard to its end before the sound failed has to be read again.
    fn reading_failed(&mut self) {
        self.reading.take_if(|reading| reading.heard != Heard::All);
    }

    fn played(&mut self, turn: u32, end: Result<()>, now: Instant) -> Option<Order> {
        let speech = self.speech.as_mut().filter(|speech| speech.turn == turn)?;
        speech.playing = None;
        self.echo.ended(now);
        if let (Ok(()), Some(reading)) = (&end, self.reading.as_mut().filter(|reading| reading.turn == turn && reading.left > 0)) {
            reading.left -= 1;
            if reading.left == 0 {
                reading.heard = Heard::All;
            } else if reading.left <= reading.rest {
                reading.heard = Heard::Essence;
            }
        }
        if let Err(problem) = end {
            self.reading_failed();
            self.fall_silent(now);
            return Some(Order::Failed(problem));
        }
        self.speak_on(now);
        None
    }
}

/// Never leaves the microphone open or Helios waiting.
impl Drop for VoiceControl {
    fn drop(&mut self) {
        self.end(Instant::now());
    }
}

#[cfg(test)]
mod tests;
