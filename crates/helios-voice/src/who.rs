//! Whose voice it is. Everything the microphone hears goes on to whoever writes it down, and beside that the sound of the whole sentence
//! is compared with the voiceprint of the user. The words arrive together with the verdict. Nothing of the sound is kept.
use helios_core::Result;
use helios_platform::{By, Clip, Listener, Words};
use helios_voiceprint::{Known, Net, Voiceprint, print, prints};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    thread,
    time::Duration,
};

/// Less alike than this is somebody else. Measured with `helios --tell-apart` and three prints of each person, see docs/findings/voiceprint.md: it turns
/// nobody away on good, cheap and Bluetooth microphones, and one short sentence in ten on an awful one, where 0.30 would lose three. Not being heard is worse
/// than one stranger more.
pub const SOMEBODY_ELSE: f32 = 0.25;
/// From this on it is the user beyond doubt: strangers who sound alike reach about 0.35. Only such sentences teach how loud the user is.
const SURE: f32 = 0.45;
/// So many of them until Helios knows how loud the user is on a microphone it does not know.
const FIRST: u32 = 3;
/// How quickly it gets used to somebody who is louder or quieter than before, and how much one sentence changes at most.
const GETS_USED: f32 = 0.3;
const GETS_USED_AT_MOST: f32 = 3.0;
/// So many sentences of the user in a row that were drowned in noise, and the microphone is too poor to tell voices apart. As many
/// clear ones in a row lift that again.
const POOR: u32 = 3;
/// Sentences are not longer than this, and whatever comes after it changes nothing.
const LONGEST: Duration = Duration::from_secs(30);

/// What is known of one microphone. How loud somebody is depends on it, how they sound hardly does.
#[derive(Debug, Clone, Default, PartialEq)]
struct Place {
    /// How loud the user usually is there, in decibels, and from how many sentences that is known.
    level: f32,
    heard: u32,
    /// Too noisy or too narrow to tell voices apart, and how many sentences in a row have said otherwise.
    poor: bool,
    run: u32,
    /// The user has been told that it is poor.
    told: bool,
}

#[derive(Default)]
struct State {
    net: Option<Arc<Net>>,
    /// The network was looked for and is not there.
    lost: bool,
    user: Option<Known>,
    /// By the id of the microphone.
    places: BTreeMap<String, Place>,
    /// Something in there is not kept yet.
    changed: bool,
    /// Where and how loud the last sentence was read.
    read: Option<(String, f32, bool)>,
    /// The user is reading aloud, so that their voice can be learned.
    learns: bool,
    /// Of the last sentence, while it learns.
    heard: Option<[Voiceprint; 3]>,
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
        let mut state = self.state();
        state.lost = net.is_none();
        state.net = net.map(Arc::new);
    }
    /// Whether the user wants to be told from others: there is a voice to compare with.
    pub fn tells_apart(&self) -> bool {
        let state = self.state();
        state.user.is_some() && !state.lost
    }

    /// The user has read their sentences, so that only their voice counts, whether it can be compared right now or not.
    pub fn has_user(&self) -> bool {
        self.state().user.is_some()
    }

    pub fn has_net(&self) -> bool {
        self.state().net.is_some()
    }
    /// Without a user, everything that was learned of the microphones is forgotten as well.
    pub fn set_user(&self, user: Option<Known>) {
        let mut state = self.state();
        if user.is_none() {
            (state.places, state.changed, state.read) = (BTreeMap::new(), false, None);
        }
        state.user = user;
    }
    pub fn learn(&self, learns: bool) {
        let mut state = self.state();
        (state.learns, state.heard) = (learns, None);
    }
    /// The voiceprints of the sentence that has just been read. None if it was too short.
    pub fn take_heard(&self) -> Option<[Voiceprint; 3]> {
        self.state().heard.take()
    }
    /// On which microphone and how loud it was read.
    pub fn take_read(&self) -> Option<(String, f32, bool)> {
        self.state().read.take()
    }
    pub(crate) fn read_at(&self, microphone: &str, level: Option<f32>, drowned: bool) {
        self.state().read = level.filter(|_| !microphone.is_empty()).map(|level| (microphone.into(), level, drowned));
    }

    /// What reading the sentences has taught about loudness: on which microphone each was read, and how loud. Somebody who reads is the
    /// user, so a microphone with enough of them is known at once.
    pub fn learned(&self, read: &[(String, f32, bool)]) {
        let mut all: BTreeMap<&str, Vec<f32>> = BTreeMap::new();
        for (microphone, level, _) in read.iter().filter(|(microphone, level, _)| !microphone.is_empty() && level.is_finite()) {
            all.entry(microphone).or_default().push(*level);
        }
        let mut state = self.state();
        for (microphone, mut levels) in all.into_iter().filter(|(_, levels)| levels.len() >= FIRST as usize) {
            levels.sort_by(f32::total_cmp);
            let place = state.places.entry(microphone.into()).or_default();
            (place.level, place.heard) = (levels[levels.len() / 2], levels.len() as u32);
            state.changed = true;
        }
        drop(state);
        // Somebody who reads is the user, so the noise behind the sentences says something about the microphone.
        for (microphone, _, drowned) in read {
            self.heard_clearly(microphone, !drowned);
        }
    }

    /// How loud the user usually is on this microphone. None while that is not known, and then everybody is heard, however faint. Also
    /// without a voice or the network to tell it by, while the user reads, and while the microphone is poor.
    pub fn usual(&self, microphone: &str) -> Option<f32> {
        let state = self.state();
        if state.user.is_none() || state.lost || state.learns {
            return None;
        }
        state.places.get(microphone).filter(|place| place.heard >= FIRST && !place.poor).map(|place| place.level)
    }

    /// Changes what is known of one microphone. Nothing is kept without a voice, so a sentence that comes after "forget" leaves nothing.
    fn at<T: Default>(&self, microphone: &str, change: impl FnOnce(&mut Place) -> T) -> T {
        let mut state = self.state();
        if state.user.is_none() || microphone.is_empty() {
            return T::default();
        }
        let before = state.places.get(microphone).cloned().unwrap_or_default();
        let mut place = before.clone();
        let result = change(&mut place);
        if place != before {
            state.places.insert(microphone.into(), place);
            state.changed = true;
        }
        result
    }

    /// The user was this loud there, and it was them beyond doubt. The first few are averaged, later ones move it slowly, so that one
    /// shout or one whisper changes little.
    pub(crate) fn was_user(&self, microphone: &str, level: f32) {
        if !level.is_finite() {
            return;
        }
        self.at(microphone, |place| {
            if place.heard < FIRST {
                place.level += (level - place.level) / (place.heard + 1) as f32;
                place.heard += 1;
            } else {
                place.level += ((level - place.level) * GETS_USED).clamp(-GETS_USED_AT_MOST, GETS_USED_AT_MOST);
            }
        });
    }

    /// A sentence that was certainly the user's stood out well from the noise, or did not. Nothing that may be somebody else's counts
    /// here, or a noisy stranger or a television could say what the microphone is like.
    pub(crate) fn heard_clearly(&self, microphone: &str, clearly: bool) {
        self.at(microphone, |place| {
            place.run = if clearly == place.poor { place.run.saturating_add(1) } else { 0 };
            if place.run >= POOR {
                (place.poor, place.run) = (!place.poor, 0);
            }
        });
    }
    /// A microphone with so narrow a band that voices cannot be told apart.
    pub(crate) fn is_narrow(&self, microphone: &str) {
        self.at(microphone, |place| (place.poor, place.run) = (true, 0));
    }
    /// Voices cannot be told apart well on it, so loudness decides nothing there. Who is clearly somebody else stays unheard.
    pub fn is_poor(&self, microphone: &str) -> bool {
        self.state().places.get(microphone).is_some_and(|place| place.poor)
    }
    /// True once for each poor microphone: the user has to be told now.
    pub(crate) fn take_untold(&self, microphone: &str) -> bool {
        self.at(microphone, |place| place.poor && !std::mem::replace(&mut place.told, true))
    }

    /// A line for each microphone, to be kept beside the voiceprints.
    pub fn microphones(&self) -> String {
        let line = |(id, place): (&String, &Place)| {
            let (poor, told) = (u8::from(place.poor), u8::from(place.told));
            format!("microphone {:.2} {} {poor} {} {told} {id}\n", place.level, place.heard, place.run)
        };
        self.state().places.iter().map(line).collect()
    }
    /// What `microphones` gave. A line that makes no sense is left out.
    pub fn set_microphones(&self, lines: &str) {
        let place = |line: &str| {
            let mut words = line.strip_prefix("microphone ")?.splitn(6, ' ');
            let level: f32 = words.next()?.parse().ok().filter(|level| (-120.0..=0.0).contains(level))?;
            let heard = words.next()?.parse().ok()?;
            let poor = words.next()? == "1";
            let run = words.next()?.parse().ok()?;
            let told = words.next()? == "1";
            let id = words.next().filter(|id| !id.is_empty())?;
            Some((id.to_string(), Place { level, heard, poor, run, told }))
        };
        self.state().places = lines.lines().filter_map(place).collect();
    }
    /// True if `microphones` has changed since this was asked last.
    pub fn take_changed(&self) -> bool {
        std::mem::take(&mut self.state().changed)
    }

    /// The network, if there is a reason to use it.
    fn wanted(&self) -> Option<Arc<Net>> {
        let state = self.state();
        state.net.clone().filter(|_| state.learns || state.user.is_some())
    }

    fn who(&self, net: &Net, heard: &Clip) -> By {
        if self.state().learns {
            let prints = prints(net, &heard.samples, heard.rate);
            self.state().heard = prints;
            return By::Unknown;
        }
        let print = print(net, &heard.samples, heard.rate);
        match self.state().user.as_ref().zip(print) {
            Some((user, print)) => verdict(user.likeness(&print)),
            None => By::Unknown,
        }
    }
}

fn verdict(likeness: f32) -> By {
    match likeness {
        _ if likeness < SOMEBODY_ELSE => By::SomebodyElse,
        _ if likeness >= SURE => By::CertainlyUser,
        _ => By::User,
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

    fn pauses(&self) {
        self.inside.pauses();
    }

    fn finish(&self, silent: std::time::Duration) {
        // While it is written down, so that nobody waits for this.
        if let Some(sentence) = self.now.take() {
            thread::spawn(move || sentence.who());
        }
        self.inside.finish(silent);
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
        listener.finish(std::time::Duration::ZERO);
        voice.understands("open Finder", true);
        let next = || told.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        [next(), next()].map(|words| (words.text, words.is_final, words.by)).to_vec()
    }

    fn knowing() -> Acquaintance {
        let knows = Acquaintance::default();
        knows.set_user(Known::new(vec![Voiceprint::new(vec![1.0; 256]).unwrap()]));
        knows
    }

    #[test]
    fn only_a_clear_likeness_is_certain() {
        assert_eq!([verdict(0.24), verdict(0.25), verdict(0.44), verdict(0.45)], [By::SomebodyElse, By::User, By::User, By::CertainlyUser]);
    }

    #[test]
    fn three_sure_sentences_and_the_microphone_is_known() {
        let knows = knowing();
        for (level, usual) in [(-30.0, None), (-26.0, None), (-28.0, Some(-28.0))] {
            knows.was_user("desk", level);
            assert_eq!(knows.usual("desk"), usual);
        }
        knows.was_user("desk", -24.0);
        assert!((knows.usual("desk").unwrap() + 26.8).abs() < 0.01);
        knows.was_user("desk", 0.0);
        assert!((knows.usual("desk").unwrap() + 23.8).abs() < 0.01, "one shout changes little: {:?}", knows.usual("desk"));
        assert_eq!(knows.usual("headset"), None);
        knows.was_user("", -30.0);
        knows.was_user("desk", f32::NAN);
        assert!(knows.usual("desk").unwrap() < -23.0 && !knows.microphones().contains(" \n"));
    }

    #[test]
    fn reading_teaches_each_microphone_it_was_read_on() {
        let knows = knowing();
        let read = |place: &str, level| (place.to_string(), level, false);
        knows.learned(&[read("desk", -30.0), read("desk", -20.0), read("headset", -40.0), read("desk", -28.0), read("headset", -44.0)]);
        assert_eq!((knows.usual("desk"), knows.usual("headset")), (Some(-28.0), None), "the usual one of at least three");
        assert!(knows.take_changed() && !knows.take_changed());
    }

    #[test]
    fn what_is_known_of_the_microphones_is_kept_and_forgotten_with_the_voice() {
        let knows = knowing();
        knows.learned(&vec![("BuiltIn Microphone:1".to_string(), -28.0, false); 3]);
        knows.was_user("desk", -30.0);
        let again = knowing();
        again.set_microphones(&format!("{}nonsense\nmicrophone -20 x 0 0 0 bad\nmicrophone 5 9 0 0 0 loud\n", knows.microphones()));
        assert_eq!((again.usual("BuiltIn Microphone:1"), again.usual("loud")), (Some(-28.0), None));
        assert_eq!(again.microphones(), knows.microphones());
        again.set_user(None);
        assert_eq!((again.microphones(), again.usual("BuiltIn Microphone:1")), (String::new(), None));
        again.was_user("desk", -30.0); // a sentence that was still under way
        assert_eq!(again.microphones(), "");
    }

    /// Without the network Helios listens to everybody, and while the user reads, loudness decides nothing.
    #[test]
    fn loudness_counts_only_while_voices_are_told_apart() {
        let knows = knowing();
        knows.learned(&vec![("desk".to_string(), -28.0, false); 3]);
        assert_eq!(knows.usual("desk"), Some(-28.0));
        knows.set_net(None);
        assert_eq!(knows.usual("desk"), None);
    }

    #[test]
    fn a_poor_microphone_is_told_of_once() {
        let knows = knowing();
        knows.learned(&vec![("desk".to_string(), -28.0, false); 3]);
        let run = |clearly: &[bool]| clearly.iter().for_each(|clearly| knows.heard_clearly("desk", *clearly));
        run(&[false, false, true, false, false]);
        assert!(!knows.is_poor("desk") && !knows.take_untold("desk"));
        run(&[false]);
        assert!(knows.is_poor("desk") && knows.usual("desk").is_none() && !knows.is_poor("headset"));
        assert!(knows.take_untold("desk") && !knows.take_untold("desk"));
        // It takes a good run as well to lift it again.
        run(&[true, true, false, true, true]);
        assert!(knows.is_poor("desk"));
        run(&[true]);
        assert!(!knows.is_poor("desk") && knows.usual("desk") == Some(-28.0), "the noise has gone");
        knows.is_narrow("desk");
        assert!(knows.is_poor("desk") && !knows.take_untold("desk"), "not told again");
        knows.is_narrow("phone");
        assert!(knows.take_untold("phone"));
    }

    /// While the user reads it is certainly them, so the noise behind those sentences counts.
    #[test]
    fn reading_through_noise_finds_a_poor_microphone() {
        let knows = knowing();
        knows.learned(&vec![("desk".to_string(), -28.0, true); 8]);
        knows.learned(&vec![("headset".to_string(), -28.0, false); 8]);
        assert!(knows.is_poor("desk") && !knows.is_poor("headset") && knows.take_untold("desk"));
    }

    /// Without the network, without a voice to compare with or with too little speech, the words count as they always did.
    #[test]
    fn whoever_is_not_known_counts() {
        let wanted = vec![("open".to_string(), false, By::Unknown), ("open Finder".to_string(), true, By::Unknown)];
        let knows = Acquaintance::default();
        assert_eq!(told(&knows), wanted);
        knows.set_user(Known::new(vec![Voiceprint::new(vec![1.0; 256]).unwrap()]));
        assert!(!knows.has_net());
        assert_eq!(told(&knows), wanted);
        assert!(knows.take_heard().is_none());
    }
}
