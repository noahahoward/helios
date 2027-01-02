//! The dictation of macOS, on this Mac only. If it cannot work here, it says so and never asks Apple's servers.
use crate::{
    sound::{buffer, guarded, microphone},
    text,
};
use block2::RcBlock;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{Allowed, Answer, By, Clip, Listener, Words};
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_avf_audio::{AVAudioApplication, AVAudioApplicationRecordPermission};
use objc2_foundation::{NSArray, NSError, NSLocale, NSOperationQueue};
use objc2_speech::*;
use std::{
    cell::{Ref, RefCell},
    sync::{Arc, Mutex, MutexGuard},
};

type Tell = Arc<dyn Fn(u32, Result<Words>) + Send + Sync>;

/// Talking needs both: the microphone, and turning speech into text. Only looks, never asks.
pub(crate) fn allowed() -> Allowed {
    match (hears(), may_recognise()) {
        (true, true) => Allowed::All,
        (false, false) => Allowed::No,
        _ => Allowed::Some,
    }
}

pub(crate) fn hears() -> bool {
    microphone() == AVAudioApplicationRecordPermission::Granted
}

fn may_recognise() -> bool {
    // SAFETY: reads what macOS knows about this program.
    unsafe { SFSpeechRecognizer::authorizationStatus() == SFSpeechRecognizerAuthorizationStatus::Authorized }
}

/// What the user has answered about the microphone. Only looks.
pub(crate) fn heard() -> Answer {
    match microphone() {
        AVAudioApplicationRecordPermission::Granted => Answer::Yes,
        AVAudioApplicationRecordPermission::Undetermined => Answer::NotAsked,
        _ => Answer::No,
    }
}

/// What the user has answered about turning speech into text. Only looks.
pub(crate) fn recognised() -> Answer {
    // SAFETY: reads what macOS knows about this program.
    match unsafe { SFSpeechRecognizer::authorizationStatus() } {
        SFSpeechRecognizerAuthorizationStatus::Authorized => Answer::Yes,
        SFSpeechRecognizerAuthorizationStatus::NotDetermined => Answer::NotAsked,
        _ => Answer::No,
    }
}

/// The question about the microphone alone. It opens no microphone.
pub(crate) fn ask_microphone() {
    ask_microphone_then(|| {});
}

fn ask_microphone_then(then: fn()) {
    if microphone() != AVAudioApplicationRecordPermission::Undetermined {
        return then();
    }
    // SAFETY: the block holds nothing and may run on any thread.
    unsafe { AVAudioApplication::requestRecordPermissionWithCompletionHandler(&RcBlock::new(move |_| then())) };
}

/// The question about turning speech into text, if it was never answered. Works only in the app, because macOS ends a program
/// that does not say in its Info.plist what for.
pub(crate) fn ask_recognition() {
    // SAFETY: the block does nothing and may run on any thread.
    unsafe {
        if SFSpeechRecognizer::authorizationStatus() == SFSpeechRecognizerAuthorizationStatus::NotDetermined {
            SFSpeechRecognizer::requestAuthorization(&RcBlock::new(|_| {}));
        }
    }
}

/// Shows macOS's own questions, one after the other: the second only when the first is answered.
pub(crate) fn ask() {
    ask_microphone_then(ask_recognition);
}

/// `works_here` is None if macOS does not know the language at all.
fn check(is_allowed: bool, works_here: Option<bool>, language: &str) -> Result<()> {
    match (is_allowed, works_here) {
        (false, _) => Err(Problem::new(ErrorCode::SpeechNotAllowed)),
        (_, None) => Err(Problem::about(ErrorCode::LanguageNotSupported, language)),
        (_, Some(false)) => Err(Problem::new(ErrorCode::VoiceFilesMissing)),
        (_, Some(true)) => Ok(()),
    }
}

/// macOS ends an utterance by itself at a pause and begins its text anew.
#[derive(Default)]
struct Pieces(String);
impl Pieces {
    /// The whole text, given the newest piece of it. `is_over` if the next piece begins anew.
    fn add(&mut self, piece: &str, is_over: bool) -> String {
        let plain = |text: &str| text.to_lowercase().chars().filter(|sign| sign.is_alphanumeric() || *sign == ' ').collect::<String>();
        let (before, now) = (plain(&self.0), plain(piece));
        let whole = if before.is_empty() || now.starts_with(&before) {
            piece.trim().to_string()
        } else if before.ends_with(&now) {
            // Said again at the end, or nothing new.
            self.0.clone()
        } else {
            format!("{} {}", self.0, piece.trim())
        };
        if is_over {
            self.0.clone_from(&whole);
        }
        whole
    }
}

#[derive(Default)]
struct Heard {
    pieces: Pieces,
    text: String,
    /// The final words were told, or nobody wants them any more.
    is_over: bool,
}

struct Running {
    /// It may have been replaced by one for another language, and its task still needs it.
    _recognizer: Retained<SFSpeechRecognizer>,
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    heard: Arc<Mutex<Heard>>,
}

fn locked(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// The one of macOS for one language.
struct Speaking {
    /// What was asked for. None for the language of this Mac.
    wanted: Option<String>,
    recognizer: Option<Retained<SFSpeechRecognizer>>,
    /// The name of the language, as this Mac says it.
    language: String,
}

/// `wanted` may be a bare code like "de". macOS wants a place with it, preferably the one this Mac has set.
fn locale_for(wanted: &str, mine: &[String], supported: &[String]) -> String {
    if wanted.contains(['-', '_']) {
        return wanted.to_string();
    }
    let language = |one: &str| one.split(['-', '_']).next().unwrap_or_default().to_string();
    let place = |one: &str| one.rsplit(['-', '_']).next().filter(|last| last.len() == 2 && last.chars().all(|c| c.is_ascii_uppercase())).map(String::from);
    let known = |one: String| supported.iter().find(|known| known.replace('_', "-") == one).cloned();
    let (same, others): (Vec<_>, Vec<_>) = mine.iter().partition(|one| language(one) == wanted);
    // Its own places first, then those the user has set for other languages, then where the language is at home.
    let places = same.iter().chain(&others).filter_map(|one| place(one));
    let home = match wanted {
        "en" => "US".into(),
        "pt" => "BR".into(),
        "zh" | "yue" => "CN".into(),
        _ => wanted.to_uppercase(),
    };
    let found = places.chain([home]).find_map(|place| known(format!("{wanted}-{place}")));
    let any = || supported.iter().filter(|known| language(known) == wanted).min().cloned();
    found.or_else(any).unwrap_or_else(|| wanted.to_string())
}

impl Speaking {
    fn new(wanted: Option<String>) -> Self {
        let locale = match &wanted {
            None => NSLocale::currentLocale(),
            Some(wanted) => {
                // SAFETY: only asks.
                let supported = unsafe { SFSpeechRecognizer::supportedLocales() };
                let supported: Vec<_> = supported.iter().map(|locale| locale.localeIdentifier().to_string()).collect();
                let identifier = locale_for(wanted, &crate::languages(), &supported);
                NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &text(&identifier))
            }
        };
        let language = locale.localizedStringForLocaleIdentifier(&locale.localeIdentifier()).to_string();
        // SAFETY: needs no permission. The answers come on a queue of their own and not on the main thread, which may be busy.
        let recognizer = unsafe { SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale) };
        if let Some(recognizer) = &recognizer {
            let queue = NSOperationQueue::new();
            queue.setMaxConcurrentOperationCount(1);
            // SAFETY: a queue of its own, before the first request.
            unsafe { recognizer.setQueue(&queue) };
        }
        Self { wanted, recognizer, language }
    }

    fn works_here(&self) -> Option<bool> {
        // SAFETY: only asks.
        self.recognizer.as_ref().map(|recognizer| unsafe { recognizer.supportsOnDeviceRecognition() })
    }
}

pub struct MacListener {
    /// The language the user wants now, if they chose one.
    choose: Box<dyn Fn() -> Option<String>>,
    speaking: RefCell<Speaking>,
    running: RefCell<Option<Running>>,
    /// They got no more sound and still owe their final words.
    ending: RefCell<Vec<Running>>,
}

impl Default for MacListener {
    /// In the language of this Mac.
    fn default() -> Self {
        Self::choosing(|| None)
    }
}

impl MacListener {
    /// In this language, like "en-US".
    pub fn new(language: &str) -> Self {
        let language = language.to_string();
        Self::choosing(move || Some(language.clone()))
    }

    /// In the language `choose` names, asked before every sentence.
    pub fn choosing(choose: impl Fn() -> Option<String> + 'static) -> Self {
        let speaking = RefCell::new(Speaking::new(choose()));
        Self { choose: Box::new(choose), speaking, running: RefCell::default(), ending: RefCell::default() }
    }

    fn speaking(&self) -> Ref<'_, Speaking> {
        let wanted = (self.choose)();
        if self.speaking.borrow().wanted != wanted {
            *self.speaking.borrow_mut() = Speaking::new(wanted);
        }
        self.speaking.borrow()
    }

    /// Whether macOS can do it without the internet. None if it does not know the language.
    pub fn works_here(&self) -> Option<bool> {
        self.speaking().works_here()
    }
}

/// Every request is made here, so that none can go online.
fn request() -> Result<Retained<SFSpeechAudioBufferRecognitionRequest>> {
    // SAFETY: a fresh object that nobody else has.
    unsafe {
        let request = SFSpeechAudioBufferRecognitionRequest::new();
        request.setRequiresOnDeviceRecognition(true);
        request.setShouldReportPartialResults(true);
        request.setAddsPunctuation(true);
        request.setTaskHint(SFSpeechRecognitionTaskHint::Dictation);
        request.setContextualStrings(&NSArray::from_retained_slice(&[text("Helios")]));
        if request.requiresOnDeviceRecognition() { Ok(request) } else { Err(Problem::new(ErrorCode::ListeningFailed)) }
    }
}

/// macOS calls it an error if nobody said anything.
fn is_silence(domain: &str, code: isize) -> bool {
    domain == "kAFAssistantErrorDomain" && code == 1110
}

impl Listener for MacListener {
    fn ready(&self) -> Result<()> {
        let speaking = self.speaking();
        check(may_recognise(), speaking.works_here(), &speaking.language)
    }

    fn begin(&self, number: u32, tell: Tell) -> Result<()> {
        // Looked at every time: Apple's rule "only on this Mac" holds only if this Mac can do it.
        self.ready()?;
        let Some(recognizer) = self.speaking.borrow().recognizer.clone() else { return Err(Problem::new(ErrorCode::ListeningFailed)) };
        self.finish(std::time::Duration::ZERO);
        let heard = Arc::new(Mutex::new(Heard::default()));
        let news = heard.clone();
        let block = RcBlock::new(move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
            // SAFETY: macOS hands over living objects or null.
            let (result, error) = unsafe { (result.as_ref(), error.as_ref()) };
            let end = {
                let mut heard = locked(&news);
                if heard.is_over {
                    return;
                }
                // SAFETY: only reads.
                let is_final = result.is_some_and(|result| unsafe {
                    let is_over = result.speechRecognitionMetadata().is_some();
                    heard.text = heard.pieces.add(&result.bestTranscription().formattedString().to_string(), is_over);
                    result.isFinal()
                });
                let failure = error.filter(|error| !is_final && !is_silence(&error.domain().to_string(), error.code()));
                heard.is_over = is_final || error.is_some();
                match failure {
                    Some(error) => Err(Problem::new(ErrorCode::ListeningFailed).because(error.code())),
                    None => Ok(Words { number, text: heard.text.clone(), is_final: heard.is_over, is_all: false, by: By::Unknown }),
                }
            };
            tell(number, end);
        });
        let running = guarded(|| {
            let request = request()?;
            // SAFETY: allowed and possible here, as `ready` found out just now.
            let task = unsafe { recognizer.recognitionTaskWithRequest_resultHandler(&request, &block) };
            Ok(Running { _recognizer: recognizer.clone(), request, task, heard })
        });
        *self.running.borrow_mut() = Some(running.map_err(|_| Problem::new(ErrorCode::ListeningFailed))?);
        Ok(())
    }

    fn hear(&self, clip: &Clip) {
        autoreleasepool(|_| {
            if let (Some(running), Some(buffer)) = (&*self.running.borrow(), buffer(clip)) {
                // SAFETY: the request keeps the buffer, and nobody changes it any more.
                let _ = guarded(|| {
                    unsafe { running.request.appendAudioPCMBuffer(&buffer) };
                    Ok(())
                });
            }
        });
    }

    /// It writes all the time.
    fn pauses(&self) {}

    fn finish(&self, _: std::time::Duration) {
        let Some(running) = self.running.borrow_mut().take() else { return };
        // SAFETY: no more sound follows.
        unsafe { running.request.endAudio() };
        let mut ending = self.ending.borrow_mut();
        ending.retain(|old| !locked(&old.heard).is_over);
        ending.push(running);
    }

    fn cancel(&self) {
        let mut all = self.ending.take();
        all.extend(self.running.take());
        for running in all {
            locked(&running.heard).is_over = true;
            // SAFETY: allowed at any time.
            unsafe { running.task.cancel() };
        }
    }
}

impl Drop for MacListener {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_only_if_allowed_and_possible_here() {
        for (allowed, works_here, code) in [
            (false, Some(true), ErrorCode::SpeechNotAllowed),
            (false, None, ErrorCode::SpeechNotAllowed),
            (true, None, ErrorCode::LanguageNotSupported),
            (true, Some(false), ErrorCode::VoiceFilesMissing),
        ] {
            assert_eq!(check(allowed, works_here, "Klingon").unwrap_err().code, code);
        }
        assert_eq!(check(true, Some(true), ""), Ok(()));
        assert_eq!(check(true, None, "Klingon").unwrap_err().message(), "Voice is not available in Klingon.");
    }

    #[test]
    fn a_language_is_asked_for_at_the_place_the_mac_has_set() {
        let list = |all: &[&str]| all.iter().map(|one| one.to_string()).collect::<Vec<_>>();
        let supported = list(&["de-AT", "de-DE", "en-AU", "en-GB", "en-US", "es-ES", "es-US", "fr-BE", "zh-CN", "zh-TW", "vi-VN"]);
        for (wanted, mine, locale) in [
            ("de", &["de-AT", "en-US"][..], "de-AT"),
            ("de", &["en-US"], "de-DE"),
            ("es", &["en-US"], "es-US"),
            ("zh", &["zh-Hant-TW"], "zh-TW"),
            ("vi", &[], "vi-VN"),
            ("fr", &[], "fr-BE"),
            ("tlh", &["en-US"], "tlh"),
            ("en-GB", &["en-US"], "en-GB"),
        ] {
            assert_eq!(locale_for(wanted, &list(mine), &supported), locale, "{wanted}");
        }
        assert_eq!(MacListener::new("de").speaking().language.split(' ').next(), MacListener::new("de-DE").speaking().language.split(' ').next());
    }

    #[test]
    fn no_request_may_go_online() {
        let request = request().unwrap();
        assert!(unsafe { request.requiresOnDeviceRecognition() });
        let fresh = unsafe { SFSpeechAudioBufferRecognitionRequest::new() };
        assert!(!unsafe { fresh.requiresOnDeviceRecognition() }, "macOS itself would allow it");
    }

    #[test]
    fn pieces_become_one_text() {
        let mut pieces = Pieces::default();
        assert_eq!(pieces.add("Open", false), "Open");
        assert_eq!(pieces.add("Open the report", true), "Open the report");
        assert_eq!(pieces.add("and", false), "Open the report and");
        assert_eq!(pieces.add("and send it", true), "Open the report and send it");
        assert_eq!(pieces.add("And send it.", true), "Open the report and send it", "the last piece again");
        assert_eq!(pieces.add("Open the report, and send it. Now", false), "Open the report, and send it. Now", "everything from the start");
        assert_eq!(pieces.add("", true), "Open the report and send it");
        assert_eq!(Pieces::default().add("", true), "");
    }

    #[test]
    fn silence_is_no_problem() {
        assert!(is_silence("kAFAssistantErrorDomain", 1110));
        assert!(!is_silence("kAFAssistantErrorDomain", 1101) && !is_silence("NSURLErrorDomain", 1110));
    }
}
