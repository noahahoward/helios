//! Speaks with a model in the engine, and with the voice of the system wherever that one is better: for languages the model does not
//! know, without a model, and after it has failed.
use crate::{Keeper, chat::base64, http};
use helios_core::{ErrorCode, Json, Problem, Result, StopSignal};
use helios_platform::{Clip, Speaker};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread,
};

/// Nobody says more in one sentence. In bytes of sound: two minutes at 48 kHz.
const LONGEST: u64 = 48_000 * 2 * 120;
/// The same words sound the same each time.
const SEED: i64 = 7;

/// How a model should sound.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tone {
    /// Which of its voices, if it has several. Empty for its first one.
    pub code: String,
    /// Somebody it should sound like, as a WAV file, and what is said there.
    pub like: Option<(&'static [u8], &'static str)>,
}

pub struct Speech {
    keeper: Keeper,
    system: Box<dyn Speaker>,
    /// For the model with this name.
    tone: Box<dyn Fn(&str) -> Tone>,
    /// It could not speak. Then the system does until another model is chosen.
    has_failed: Arc<AtomicBool>,
    failed_with: std::cell::RefCell<Option<String>>,
}

impl Speech {
    pub fn new(keeper: Keeper, system: Box<dyn Speaker>, tone: impl Fn(&str) -> Tone + 'static) -> Self {
        Self { keeper, system, tone: Box::new(tone), has_failed: Arc::default(), failed_with: std::cell::RefCell::default() }
    }

    /// How the model should say this. None if the system had better say it.
    fn tone_for(&self, words: &str) -> Option<Tone> {
        let model = self.keeper.model()?;
        let tone = (self.tone)(&model.name);
        if self.failed_with.borrow().as_ref() != Some(&model.name) {
            self.has_failed.store(false, SeqCst);
            *self.failed_with.borrow_mut() = Some(model.name);
        }
        (!self.has_failed.load(SeqCst) && is_english(words)).then_some(tone)
    }
}

/// Whether an English voice can say it. A name with an accent does no harm, a sentence in another language does.
fn is_english(words: &str) -> bool {
    const COMMON: &str = " the a is are to of and in on i you it for not was at with this that have has your my can do be from what there no yes done \
                          open opened if or an as will now ";
    let all: Vec<String> = words.split(|sign: char| !sign.is_alphanumeric() && sign != '\'').filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    let letters = words.chars().filter(|sign| sign.is_alphabetic()).count();
    let strange = words.chars().filter(|sign| sign.is_alphabetic() && !sign.is_ascii()).count();
    let known = all.iter().filter(|word| COMMON.contains(&format!(" {word} "))).count();
    // A few words, such as a name or a title, are said by the voice that is speaking anyway.
    strange * 20 <= letters && (all.len() < 5 || known * 8 >= all.len())
}

/// The sound in a WAV file as the engine writes it: whole numbers of 16 bits, one channel or more, of which the first counts.
pub fn sound(wav: &[u8]) -> Option<Clip> {
    let number = |at: usize, many: usize| wav.get(at..at + many).map(|bytes| bytes.iter().rev().fold(0u32, |sum, byte| sum << 8 | u32::from(*byte)));
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12, None);
    while let (Some(kind), Some(length)) = (wav.get(at..at + 4), number(at + 4, 4)) {
        let begins = at + 8;
        match kind {
            b"fmt " => format = Some((number(begins, 2)?, number(begins + 2, 2)? as usize, number(begins + 4, 4)?, number(begins + 14, 2)?)),
            b"data" => {
                let (1, channels @ 1..=8, rate @ 8_000..=96_000, 16) = format? else { return None };
                let ends = begins.saturating_add(length as usize).min(wav.len());
                let samples = wav[begins..ends].chunks_exact(2 * channels).map(|all| f32::from(i16::from_le_bytes([all[0], all[1]])) / 32_768.0).collect();
                return Some(Clip { rate, samples });
            }
            _ => {}
        }
        at = begins.checked_add(length as usize)?.checked_add(length as usize % 2)?;
    }
    None
}

fn body(words: &str, tone: &Tone) -> String {
    let mut members = vec![("input".to_string(), Json::text(words)), ("response_format".to_string(), Json::text("wav")), ("seed".to_string(), Json::Int(SEED))];
    if !tone.code.is_empty() {
        members.push(("voice".to_string(), Json::text(&tone.code)));
    }
    if let Some((wav, said)) = tone.like {
        members.push(("speaker_ref_b64".to_string(), Json::text(base64(wav))));
        members.push(("speaker_ref_text".to_string(), Json::text(said)));
    }
    Json::Object(members).to_string()
}

/// One sentence, spoken into memory.
fn say(keeper: &Keeper, words: &str, tone: &Tone) -> Result<Clip> {
    let signal = StopSignal::default();
    let wav = keeper.fetch("/tts", &body(words, tone), LONGEST, (&signal, signal.token()))?;
    sound(&wav).filter(|clip| !clip.samples.is_empty()).ok_or_else(|| Problem::new(ErrorCode::EngineRefused).because("no sound"))
}

impl Speaker for Speech {
    fn speak(&self, words: &str, tell: Box<dyn FnOnce(Result<Clip>) + Send>) {
        let Some(tone) = self.tone_for(words) else { return self.system.speak(words, tell) };
        let (keeper, words, has_failed) = (self.keeper.clone(), words.to_string(), self.has_failed.clone());
        thread::spawn(move || {
            let clip = say(&keeper, &words, &tone);
            has_failed.store(clip.is_err(), SeqCst);
            tell(clip);
        });
    }
}

pub(crate) fn read_all(reply: http::Reply, most: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = vec![];
    reply.take(most + 1).read_to_end(&mut bytes).map_err(|problem| Problem::new(ErrorCode::EngineCrashed).because(problem.kind()))?;
    if bytes.len() as u64 > most { Err(Problem::new(ErrorCode::EngineRefused).because("longer than allowed")) } else { Ok(bytes) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, rate: u32, bits: u16, samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
        wav.extend(channels.to_le_bytes());
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * u32::from(channels) * 2).to_le_bytes());
        wav.extend((channels * 2).to_le_bytes());
        wav.extend(bits.to_le_bytes());
        wav.extend(b"LIST\x03\0\0\0abc\0data");
        wav.extend((data.len() as u32).to_le_bytes());
        wav.extend(data);
        wav
    }

    #[test]
    fn reads_the_sound_of_the_engine() {
        let clip = sound(&wav(1, 24_000, 16, &[0, 16_384, -32_768])).unwrap();
        assert_eq!((clip.rate, clip.samples), (24_000, vec![0.0, 0.5, -1.0]));
        assert_eq!(sound(&wav(2, 44_100, 16, &[16_384, 1, 0, 1])).unwrap().samples, [0.5, 0.0], "the first of two channels");
        for broken in
            [vec![], b"RIFF".to_vec(), wav(1, 24_000, 8, &[1]), wav(0, 24_000, 16, &[1]), wav(1, 1, 16, &[1]), wav(1, 24_000, 16, &[1])[..30].to_vec()]
        {
            assert!(sound(&broken).is_none());
        }
        // A length that is not true reads what is there.
        let mut long = wav(1, 24_000, 16, &[1, 2]);
        let at = long.len() - 8;
        long[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(sound(&long).unwrap().samples.len(), 2);
    }

    #[test]
    fn knows_what_an_english_voice_can_say() {
        for words in ["Your reminder is set.", "Done.", "I opened the café page for you.", "Tetris is open. I reached 40 rows.", "Kowalski"] {
            assert!(is_english(words), "{words}");
        }
        for words in [
            "Ich habe die Seite für dich geöffnet und nachgesehen.",
            "Der Papierkorb wurde soeben geleert.",
            "今すぐ開きます。",
            "J'ai ouvert la page que vous vouliez voir.",
        ] {
            assert!(!is_english(words), "{words}");
        }
    }

    #[test]
    fn asks_for_the_voice_only_if_there_is_a_choice() {
        assert_eq!(body("Say \"hi\"", &Tone::default()), r#"{"input":"Say \"hi\"","response_format":"wav","seed":7}"#);
        assert!(body("x", &Tone { code: "af_heart".into(), like: None }).ends_with(r#""voice":"af_heart"}"#));
        assert!(body("x", &Tone { code: String::new(), like: Some((b"foo", "Hi.")) }).ends_with(r#""speaker_ref_b64":"Zm9v","speaker_ref_text":"Hi."}"#));
    }
}
