//! Turns speech into text with a small model on this computer. It is loaded while somebody talks to Helios and goes soon after.
//! Until there is one, the dictation of the system does the work.
use crate::{Keeper, Message, Part, Speaker};
use helios_core::{Result, StopReason, StopSignal, StopToken, tunables::MODEL_UNUSED};
use helios_platform::{By, Clip, Listener, Words};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

/// So much new speech is worth another look while somebody is still talking.
const NEWS: Duration = Duration::from_millis(500);
/// Tokens. A minute of quick speech has about 300.
const LONGEST: u32 = 600;
/// The ear takes the last faint sounds of a word for silence. So much silence at least has to be in what was written down.
const FADES: Duration = Duration::from_millis(80);
/// Nobody can say more things than this before the first was written down.
const MOST_ENDING: usize = 8;

type Tell = Arc<dyn Fn(u32, Result<Words>) + Send + Sync>;

/// What comes from the microphone.
enum Heard {
    Clip(Clip),
    Pause,
    /// It is over, after so much silence.
    End(Duration),
}

struct Utterance {
    clips: Sender<Heard>,
    stop: StopSignal,
}

pub struct Dictation {
    keeper: Keeper,
    system: Box<dyn Listener>,
    /// The user may change them at any time.
    languages: Box<dyn Fn() -> Vec<String>>,
    running: RefCell<Option<Utterance>>,
    /// They got no more sound and still owe their final words.
    ending: RefCell<Vec<StopSignal>>,
}

impl Dictation {
    /// `keeper` has the model as soon as it was downloaded. Without one, `system` listens.
    /// `languages` are those of the user, like "en-US", asked before every sentence. The model writes in no other.
    pub fn new(keeper: Keeper, system: Box<dyn Listener>, languages: impl Fn() -> Vec<String> + 'static) -> Self {
        Self { keeper, system, languages: Box::new(languages), running: RefCell::default(), ending: RefCell::default() }
    }

    fn has_model(&self) -> bool {
        self.keeper.model().is_some()
    }
}

/// A WAV file in memory, 16 bits, one channel. The engine brings it to the rate the model wants.
pub fn wav(rate: u32, samples: &[f32]) -> Vec<u8> {
    let length = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX - 36);
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend(b"RIFF");
    bytes.extend((36 + length).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 2).to_le_bytes());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend(length.to_le_bytes());
    // What is no number counts as silence.
    bytes.extend(samples.iter().flat_map(|sample| ((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    bytes
}

/// Some models write down the language first.
fn only_words(text: &str) -> &str {
    text.rsplit("<asr_text>").next().unwrap_or_default().trim()
}

/// The languages the model knows, by their codes and as it calls them.
pub const LANGUAGES: [(&str, &str); 31] = [
    ("ar", "Arabic"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("de", "German"),
    ("el", "Greek"),
    ("en", "English"),
    ("es", "Spanish"),
    ("fa", "Persian"),
    ("fi", "Finnish"),
    ("fil", "Filipino"),
    ("fr", "French"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("mk", "Macedonian"),
    ("ms", "Malay"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sv", "Swedish"),
    ("th", "Thai"),
    ("tl", "Filipino"),
    ("tr", "Turkish"),
    ("vi", "Vietnamese"),
    ("yue", "Cantonese"),
    ("zh", "Chinese"),
];

/// Left alone, the model guesses the language anew for every piece, and writes a Chinese "um" when nobody speaks. So it may only
/// choose between the user's languages and nothing. Without that nothing it would invent words for silence.
fn rules(languages: &[String]) -> Option<String> {
    let mut names: Vec<_> = languages
        .iter()
        .filter_map(|language| {
            let code = language.split(['-', '_']).next()?.to_lowercase();
            LANGUAGES.iter().find(|(known, _)| *known == code).map(|(_, name)| format!("\"{name}\""))
        })
        .collect();
    names.sort();
    names.dedup();
    (!names.is_empty()).then(|| format!("root ::= \"language \" (({}) \"<asr_text>\" .* | \"None<asr_text>\")\n", names.join(" | ")))
}

/// Everything that was said so far is written down anew each time: what comes later often makes clear what came before.
fn write_down(keeper: &Keeper, rules: Option<&str>, number: u32, clips: &Receiver<Heard>, (stop, token): (&StopSignal, StopToken), tell: &Tell) {
    let (mut rate, mut samples, mut looked_at) = (0, vec![], 0);
    let ask = |rate: u32, samples: &[f32]| {
        let sound = Message { speaker: Speaker::User, parts: vec![Part::Wav(wav(rate, samples))] };
        let answer = match rules {
            Some(rules) => keeper.ask_by_rules(&[sound], LONGEST, rules, (stop, token)),
            None => keeper.ask(&[sound], LONGEST, None, (stop, token), &mut |_| ()),
        };
        answer.map(|answer| mended(only_words(&answer.text)))
    };
    let (mut is_over, mut is_pause, mut silent, mut last) = (false, false, Duration::ZERO, None::<String>);
    while !is_over {
        // Everything that has come meanwhile, and at least one.
        let mut next = clips.recv_timeout(Duration::from_secs(5));
        loop {
            match next {
                Ok(Heard::Clip(clip)) => {
                    rate = clip.rate;
                    samples.extend(clip.samples);
                }
                Ok(Heard::Pause) => is_pause = true,
                Ok(Heard::End(after)) => (is_over, silent) = (true, after),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    is_over = true;
                    break;
                }
            }
            if is_over {
                break;
            }
            next = clips.recv_timeout(Duration::ZERO);
        }
        if stop.check(token).is_err() {
            return;
        }
        let news = Duration::from_secs_f64((samples.len() - looked_at) as f64 / f64::from(rate.max(1)));
        if !is_over && !(is_pause && news > Duration::ZERO) && news < NEWS {
            continue;
        }
        let is_all = std::mem::take(&mut is_pause) || is_over;
        // Nothing but silence has come since it was written down last.
        let is_known = is_over && news + FADES <= silent;
        looked_at = samples.len();
        let text = match last.take() {
            Some(known) if is_known => Ok(known),
            _ if samples.is_empty() => Ok(String::new()),
            _ => ask(rate, &samples),
        };
        if stop.check(token).is_err() {
            return;
        }
        match text {
            Ok(text) => {
                last = Some(text.clone());
                tell(number, Ok(Words { number, text, is_final: is_over, is_all, by: By::Unknown }));
            }
            Err(problem) => return tell(number, Err(problem)),
        }
    }
}

/// What the model is known to write for a few names, measured with several voices. Only whole phrases that hardly mean anything else.
fn mended(text: &str) -> String {
    const NUMBER: [&str; 5] =
        ["two thousand forty-eight", "two thousand forty eight", "two thousand and forty eight", "two thousand and forty-eight", "twenty forty eight"];
    let mut text = text.to_string();
    // "It will be 2048" is a number. An order stands at the beginning, or after "and".
    let begins = |before: &str| {
        let before = before.trim_end().to_ascii_lowercase();
        before.is_empty() || before.ends_with([',', '.', '!', '?']) || before.ends_with(" and") || before.ends_with(" then")
    };
    let mut swap = |from: &str, to: &str, is_order: bool| {
        // Small letters of plain English have the same length, so the places fit.
        while let Some(at) = text.to_ascii_lowercase().find(from) {
            let is_free = |sign: Option<char>| sign.is_none_or(|sign| !sign.is_alphanumeric());
            if !is_free(text[..at].chars().next_back()) || !is_free(text[at + from.len()..].chars().next()) || is_order && !begins(&text[..at]) {
                break;
            }
            text.replace_range(at..at + from.len(), to);
        }
    };
    NUMBER.iter().chain(&["twenty forty-eight"]).for_each(|number| swap(number, "2048", false));
    for heard in ["b 2048", "be 2048", "bee 2048", "beat, 2048"] {
        swap(heard, "Beat\u{0} 2048", true); // marked, or "beat 2048" would be found again and again
    }
    swap("versus code", "VS Code", false);
    text.replace('\u{0}', "")
}

/// Writes down once what was said in a piece of sound that is not the user's own, such as that of a film. So it may be in any
/// language the model knows, and empty means that nobody spoke.
pub fn written_down(keeper: &Keeper, clip: &Clip, stop: (&StopSignal, StopToken)) -> Result<String> {
    let any: Vec<_> = LANGUAGES.iter().map(|(code, _)| (*code).to_string()).collect();
    let sound = Message { speaker: Speaker::User, parts: vec![Part::Wav(wav(clip.rate, &clip.samples))] };
    let rules = rules(&any).expect("there are languages");
    keeper.ask_by_rules(&[sound], LONGEST, &rules, stop).map(|answer| only_words(&answer.text).to_string())
}

impl Listener for Dictation {
    /// Somebody is about to speak, so the model begins to load.
    fn ready(&self) -> Result<()> {
        if !self.has_model() {
            return self.system.ready();
        }
        self.keeper.open();
        self.keeper.close(MODEL_UNUSED);
        Ok(())
    }

    fn begin(&self, number: u32, tell: Tell) -> Result<()> {
        self.finish(Duration::ZERO);
        if !self.has_model() {
            return self.system.begin(number, tell);
        }
        let (clips, heard) = channel();
        let (keeper, rules, stop) = (self.keeper.clone(), rules(&(self.languages)()), StopSignal::default());
        let token = stop.token(); // not in the thread: a cancel may come before that runs
        *self.running.borrow_mut() = Some(Utterance { clips, stop: stop.clone() });
        thread::spawn(move || {
            keeper.open();
            write_down(&keeper, rules.as_deref(), number, &heard, (&stop, token), &tell);
            keeper.close(MODEL_UNUSED);
        });
        Ok(())
    }

    fn hear(&self, clip: &Clip) {
        match &*self.running.borrow() {
            Some(running) => _ = running.clips.send(Heard::Clip(clip.clone())),
            None => self.system.hear(clip),
        }
    }

    fn pauses(&self) {
        match &*self.running.borrow() {
            Some(running) => _ = running.clips.send(Heard::Pause),
            None => self.system.pauses(),
        }
    }

    fn finish(&self, silent: Duration) {
        let Some(running) = self.running.borrow_mut().take() else { return self.system.finish(silent) };
        let _ = running.clips.send(Heard::End(silent));
        let mut ending = self.ending.borrow_mut();
        ending.truncate(MOST_ENDING - 1);
        ending.insert(0, running.stop); // the clips end here, and the final words follow
    }

    fn cancel(&self) {
        self.system.cancel();
        let running = self.running.borrow_mut().take().map(|running| running.stop);
        for stop in self.ending.take().into_iter().chain(running) {
            stop.trip(StopReason::Voice);
        }
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Model;
    use helios_core::ErrorCode;
    use helios_test::{FakeVoice, ScriptedEngine};
    use std::sync::{Mutex, mpsc};

    struct Bench {
        dictation: Dictation,
        engine: ScriptedEngine,
        voice: FakeVoice,
        folder: std::path::PathBuf,
        tell: Tell,
        told: mpsc::Receiver<(u32, Result<Words>)>,
        speaks: Arc<Mutex<Vec<String>>>,
    }
    impl Bench {
        fn new(name: &str, script: &[&str], with_model: bool) -> Self {
            let folder = std::env::temp_dir().join(format!("hd-{name}-{}", std::process::id()));
            let (engine, voice) = (ScriptedEngine::new(script), FakeVoice::default());
            let keeper = Keeper::new(Arc::new(engine.clone()), "/engine".into(), folder.clone(), |_| Ok(4096));
            if with_model {
                keeper.choose(Some(Model { name: "Ear".into(), weights: "/w".into(), vision: None, drafter: None, repairs: vec![] }));
            }
            let (send, told) = mpsc::channel();
            let tell: Tell = Arc::new(move |number, words| _ = send.send((number, words)));
            let speaks = Arc::new(Mutex::new(vec!["en-US".to_string()]));
            let chosen = speaks.clone();
            let dictation = Dictation::new(keeper, Box::new(voice.clone()), move || chosen.lock().unwrap().clone());
            Self { dictation, engine, voice, folder, tell, told, speaks }
        }
        fn next(&self) -> Words {
            self.told.recv_timeout(Duration::from_secs(5)).unwrap().1.unwrap_or_else(|problem| panic!("{:?}", problem.code))
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            self.dictation.keeper.end();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
    fn speech(ms: usize) -> Clip {
        Clip { rate: 16_000, samples: vec![0.25; 16 * ms] }
    }

    #[test]
    fn names_it_mishears_are_mended() {
        for (heard, meant) in [
            ("B twenty forty eight.", "Beat 2048."),
            ("B two thousand forty-eight.", "Beat 2048."),
            ("Beat two thousand and forty eight.", "Beat 2048."),
            ("Open a new tab and be two thousand forty-eight.", "Open a new tab and Beat 2048."),
            ("Switch to versus code.", "Switch to VS Code."),
            ("It will be 2048 euros.", "It will be 2048 euros."),
            ("Cats versus coders", "Cats versus coders"),
            ("It will be fine by twenty forty.", "It will be fine by twenty forty."),
            ("Öffne den Browser", "Öffne den Browser"),
            ("", ""),
        ] {
            assert_eq!(mended(heard), meant);
        }
    }

    #[test]
    fn a_wav_file_is_what_it_says() {
        let file = wav(48_000, &[0.0, 1.0, -2.0, f32::NAN]);
        assert_eq!((&file[..4], &file[8..16], file.len()), (&b"RIFF"[..], &b"WAVEfmt "[..], 52));
        assert_eq!((u32::from_le_bytes(file[24..28].try_into().unwrap()), u32::from_le_bytes(file[40..44].try_into().unwrap())), (48_000, 8));
        assert_eq!(file[44..], [0, 0, 255, 127, 1, 128, 0, 0]);
        assert_eq!(only_words("language English<asr_text>Open it. "), "Open it.");
        assert_eq!(only_words("Open it."), "Open it.");
    }

    #[test]
    fn writes_down_what_was_said_and_corrects_itself() {
        let b = Bench::new("says", &["Open the", "Open the report."], true);
        b.dictation.ready().unwrap();
        b.dictation.begin(3, b.tell.clone()).unwrap();
        b.dictation.hear(&speech(600));
        let first = b.next();
        assert_eq!((first.number, first.text.as_str(), first.is_final), (3, "Open the", false));
        b.dictation.hear(&speech(100));
        b.dictation.finish(Duration::ZERO);
        let last = b.next();
        assert_eq!((last.number, last.text.as_str(), last.is_final), (3, "Open the report.", true));
        let asked = b.engine.asked.lock().unwrap();
        assert!(asked[1].contains("input_audio") && asked[1].len() > asked[0].len(), "all of it again");
        assert!(asked.iter().all(|asked| asked.contains("English") && asked.contains("None<asr_text>") && !asked.contains("Chinese")), "{}", asked[1].len());
    }

    /// After a pause it is written down at once, and the end brings the same words without writing them down a second time. If there was more than silence since, it is.
    #[test]
    fn what_was_written_down_in_the_pause_is_the_end_if_nothing_more_was_said() {
        let silence = |ms: usize| Clip { rate: 16_000, samples: vec![0.0; 16 * ms] };
        for (after, asked, text) in [(400, 1, "Open the"), (150, 2, "Open the report.")] {
            let b = Bench::new(&format!("pause-{after}"), &["Open the", "Open the report."], true);
            b.dictation.begin(1, b.tell.clone()).unwrap();
            b.dictation.hear(&speech(300));
            b.dictation.hear(&silence(180));
            b.dictation.pauses();
            assert_eq!(b.next().text, "Open the", "sooner than after half a second");
            b.dictation.hear(&silence(220));
            b.dictation.finish(Duration::from_millis(after));
            let last = b.next();
            assert_eq!((last.text.as_str(), last.is_final, b.engine.asked.lock().unwrap().len()), (text, true, asked));
        }
    }

    /// "嗯。" stood there whenever nobody spoke.
    #[test]
    fn it_writes_only_in_the_languages_of_the_user() {
        let rules = |all: &[&str]| rules(&all.iter().map(|one| one.to_string()).collect::<Vec<_>>());
        assert_eq!(rules(&["en-US"]).unwrap(), "root ::= \"language \" ((\"English\") \"<asr_text>\" .* | \"None<asr_text>\")\n");
        assert!(rules(&["en-US", "de-DE", "en-GB"]).unwrap().contains(r#"(("English" | "German") "<asr_text>""#));
        assert!(rules(&["zh-Hans-US"]).unwrap().contains("Chinese"));
        assert!(rules(&["xx-US"]).is_none() && rules(&[]).is_none(), "then it guesses, as before");
        assert_eq!(only_words("language None<asr_text>"), "");
    }

    #[test]
    fn a_change_of_languages_counts_from_the_next_sentence() {
        let b = Bench::new("change", &["One.", "Zwei."], true);
        for number in [1, 2] {
            b.dictation.begin(number, b.tell.clone()).unwrap();
            b.dictation.hear(&speech(100));
            b.dictation.finish(Duration::ZERO);
            assert!(b.next().is_final);
            *b.speaks.lock().unwrap() = vec!["de".into()];
        }
        let asked = b.engine.asked.lock().unwrap();
        assert!(asked[0].contains("English") && !asked[0].contains("German"));
        assert!(asked[1].contains("German") && !asked[1].contains("English"));
    }

    #[test]
    fn nothing_comes_after_a_cancel() {
        let b = Bench::new("cancel", &["Open the report."], true);
        b.dictation.begin(1, b.tell.clone()).unwrap();
        b.dictation.hear(&speech(100));
        b.dictation.cancel();
        assert!(b.told.recv_timeout(Duration::from_millis(200)).is_err());
        b.dictation.begin(2, b.tell.clone()).unwrap();
        b.dictation.finish(Duration::ZERO);
        let none = b.next();
        assert_eq!((none.number, none.text.as_str(), none.is_final), (2, "", true), "nobody has said anything");
    }

    #[test]
    fn the_system_listens_until_there_is_a_model() {
        let b = Bench::new("system", &[], false);
        b.voice.refuse(Some(ErrorCode::SpeechNotAllowed));
        assert_eq!(b.dictation.ready().unwrap_err().code, ErrorCode::SpeechNotAllowed);
        b.voice.refuse(None);
        b.dictation.begin(1, b.tell.clone()).unwrap();
        b.voice.understands("hello", true);
        assert_eq!(b.next().text, "hello");
    }

    #[test]
    fn writes_down_a_film_in_whatever_language_it_is() {
        let b = Bench::new("film", &["language German<asr_text>Guten Tag. ", "language None<asr_text>"], true);
        let (signal, keeper) = (StopSignal::default(), &b.dictation.keeper);
        let said = || written_down(keeper, &speech(100), (&signal, signal.token())).unwrap();
        assert_eq!((said(), said()), ("Guten Tag.".to_string(), String::new()));
        let asked = b.engine.asked.lock().unwrap();
        assert!(asked[0].contains("input_audio") && asked[0].contains("English") && asked[0].contains("German") && asked[0].contains("None<asr_text>"));
    }

    #[test]
    fn a_dead_engine_is_a_problem_and_no_silence() {
        let b = Bench::new("dead", &[], true);
        b.engine.fails.store(1, std::sync::atomic::Ordering::SeqCst);
        b.dictation.begin(1, b.tell.clone()).unwrap();
        b.dictation.hear(&speech(100));
        b.dictation.finish(Duration::ZERO);
        assert!(b.told.recv_timeout(Duration::from_secs(5)).unwrap().1.is_err());
    }
}
