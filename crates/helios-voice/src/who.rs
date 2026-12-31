//! Whose voice it is. Everything the microphone hears goes on to whoever writes it down, and beside that the sound of the whole sentence
//! is compared with the voiceprint of the user. The words arrive together with the verdict. Nothing of the sound is kept.
use helios_core::Result;
use helios_platform::{By, Clip, Listener, Words};
use helios_voiceprint::{Net, Voiceprint, print};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    thread,
    time::Duration,
};

/// Below this it is somebody else. With 40 people and noise or another voice behind them, 3 of 1000 sentences of the right one were below it,
/// and 86 of 100 of all others. Whoever it lets through is still judged by what they say.
const SOMEBODY_ELSE: f32 = 0.2;
/// Sentences are not longer than this, and whatever comes after it changes nothing.
const LONGEST: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    net: Option<Arc<Net>>,
    user: Option<Voiceprint>,
    /// The user is reading aloud, so that their voice can be learned.
    learns: bool,
    /// Of the last sentence, while it learns.
    heard: Option<Voiceprint>,
}

/// What is known of the voice of the user. This keeps the talk of others away from Helios. It is no lock: a short sentence says too little
/// about who spoke, so it counts, and whatever needs a yes gets it on the screen only.
/// The same for all who hold one.
#[derive(Clone, Default)]
pub struct Acquaintance(Arc<Mutex<State>>);

impl Acquaintance {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Without the network or without a voice, everybody counts.
    pub fn set_net(&self, net: Option<Net>) {
        self.state().net = net.map(Arc::new);
    }
    pub fn has_net(&self) -> bool {
        self.state().net.is_some()
    }
    pub fn set_user(&self, user: Option<Voiceprint>) {
        self.state().user = user;
    }
    pub fn learn(&self, learns: bool) {
        let mut state = self.state();
        (state.learns, state.heard) = (learns, None);
    }
    /// The voiceprint of the sentence that has just been read. None if it was too short.
    pub fn take_heard(&self) -> Option<Voiceprint> {
        self.state().heard.take()
    }

    /// The network, if there is a reason to use it.
    fn wanted(&self) -> Option<Arc<Net>> {
        let state = self.state();
        state.net.clone().filter(|_| state.learns || state.user.is_some())
    }

    fn who(&self, net: &Net, heard: &Clip) -> By {
        let print = print(net, &heard.samples, heard.rate);
        let mut state = self.state();
        if state.learns {
            state.heard = print;
            return By::Unknown;
        }
        match state.user.as_ref().zip(print) {
            Some((user, print)) if user.likeness(&print) < SOMEBODY_ELSE => By::SomebodyElse,
            Some(_) => By::User,
            None => By::Unknown,
        }
    }
}

/// One sentence and its verdict, which is found only once, however many ask for it.
struct Sentence {
    net: Arc<Net>,
    knows: Acquaintance,
    /// As the microphone gives it.
    heard: Mutex<Clip>,
    who: OnceLock<By>,
}
impl Sentence {
    fn who(&self) -> By {
        *self.who.get_or_init(|| {
            let heard = std::mem::take(&mut *self.heard.lock().unwrap_or_else(|broken| broken.into_inner()));
            self.knows.who(&self.net, &heard)
        })
    }
}

/// Listens like the one inside, and says whose words they were.
pub struct Knowing {
    inside: Box<dyn Listener>,
    knows: Acquaintance,
    now: RefCell<Option<Arc<Sentence>>>,
}
impl Knowing {
    pub fn new(inside: Box<dyn Listener>, knows: Acquaintance) -> Self {
        Self { inside, knows, now: RefCell::default() }
    }
}

type Tell = Arc<dyn Fn(u32, Result<Words>) + Send + Sync>;

impl Listener for Knowing {
    fn ready(&self) -> Result<()> {
        self.inside.ready()
    }

    fn begin(&self, number: u32, tell: Tell) -> Result<()> {
        let Some(net) = self.knows.wanted() else {
            self.now.take();
            return self.inside.begin(number, tell);
        };
        let sentence = Arc::new(Sentence { net, knows: self.knows.clone(), heard: Mutex::default(), who: OnceLock::new() });
        *self.now.borrow_mut() = Some(sentence.clone());
        self.inside.begin(
            number,
            Arc::new(move |number, words| match words {
                // Whoever brings the words may not be made to wait: with the system that is the thread that draws the windows.
                Ok(words) if words.is_final => {
                    let (sentence, tell) = (sentence.clone(), tell.clone());
                    thread::spawn(move || tell(number, Ok(Words { by: sentence.who(), ..words })));
                }
                other => tell(number, other),
            }),
        )
    }

    fn hear(&self, clip: &Clip) {
        if let Some(sentence) = &*self.now.borrow() {
            let mut heard = sentence.heard.lock().unwrap_or_else(|broken| broken.into_inner());
            if heard.rate != clip.rate {
                *heard = Clip { rate: clip.rate, samples: vec![] }; // another microphone in the middle of the sentence: what was before does not fit
            }
            if heard.lasts() < LONGEST {
                heard.samples.extend(&clip.samples);
            }
        }
        self.inside.hear(clip);
    }

    fn finish(&self) {
        // While it is written down, so that nobody waits for this.
        if let Some(sentence) = self.now.take() {
            thread::spawn(move || sentence.who());
        }
        self.inside.finish();
    }

    fn cancel(&self) {
        self.now.take();
        self.inside.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_test::FakeVoice;
    use std::sync::mpsc;

    fn told(knows: &Acquaintance) -> Vec<(String, bool, By)> {
        let voice = FakeVoice::default();
        let listener = Knowing::new(Box::new(voice.clone()), knows.clone());
        let (send, told) = mpsc::channel();
        listener.begin(1, Arc::new(move |_, words| send.send(words.unwrap()).unwrap())).unwrap();
        listener.hear(&Clip { rate: 48_000, samples: vec![0.1; 48_000] });
        voice.understands("open", false);
        listener.finish();
        voice.understands("open Finder", true);
        let next = || told.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        [next(), next()].map(|words| (words.text, words.is_final, words.by)).to_vec()
    }

    /// Without the network, without a voice to compare with or with too little speech, the words count as they always did.
    #[test]
    fn whoever_is_not_known_counts() {
        let wanted = vec![("open".to_string(), false, By::Unknown), ("open Finder".to_string(), true, By::Unknown)];
        let knows = Acquaintance::default();
        assert_eq!(told(&knows), wanted);
        knows.set_user(Voiceprint::new(vec![1.0; 256]));
        assert!(!knows.has_net());
        assert_eq!(told(&knows), wanted);
        assert!(knows.take_heard().is_none());
    }
}
