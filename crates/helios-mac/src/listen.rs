//! The dictation of macOS, on this Mac only. If it cannot work here, it says so and never asks Apple's servers.
use crate::{
    sound::{buffer, guarded, microphone},
    text,
};
use block2::RcBlock;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{Allowed, Clip, Listener, Words};
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_avf_audio::{AVAudioApplication, AVAudioApplicationRecordPermission};
use objc2_foundation::{NSArray, NSError, NSLocale, NSOperationQueue};
use objc2_speech::*;
use std::{
    cell::RefCell,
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

/// The question about the microphone alone.
pub(crate) fn ask_microphone() {
    // SAFETY: the block does nothing and may run on any thread.
    unsafe {
        if microphone() == AVAudioApplicationRecordPermission::Undetermined {
            AVAudioApplication::requestRecordPermissionWithCompletionHandler(&RcBlock::new(|_| {}));
        }
    }
}

/// Shows macOS's own questions, each only if it was never answered. Works only in the app, because macOS ends a program that
/// does not say in its Info.plist what for.
pub(crate) fn ask() {
    ask_microphone();
    // SAFETY: the block does nothing and may run on any thread.
    unsafe {
        if SFSpeechRecognizer::authorizationStatus() == SFSpeechRecognizerAuthorizationStatus::NotDetermined {
            SFSpeechRecognizer::requestAuthorization(&RcBlock::new(|_| {}));
        }
    }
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
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    heard: Arc<Mutex<Heard>>,
}

fn locked(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(|broken| broken.into_inner())
}

pub struct MacListener {
    recognizer: Option<Retained<SFSpeechRecognizer>>,
    language: String,
    running: RefCell<Option<Running>>,
    /// They got no more sound and still owe their final words.
    ending: RefCell<Vec<Running>>,
}

impl Default for MacListener {
    /// In the language of this Mac.
    fn default() -> Self {
        Self::speaking(&NSLocale::currentLocale())
    }
}

impl MacListener {
    /// In this language, like "en-US".
    pub fn new(language: &str) -> Self {
        Self::speaking(&NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &text(language)))
    }

    fn speaking(locale: &NSLocale) -> Self {
        let language = locale.localizedStringForLocaleIdentifier(&locale.localeIdentifier()).to_string();
        // SAFETY: needs no permission. The answers come on a queue of their own and not on the main thread, which may be busy.
        let recognizer = unsafe { SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), locale) };
        if let Some(recognizer) = &recognizer {
            let queue = NSOperationQueue::new();
            queue.setMaxConcurrentOperationCount(1);
            // SAFETY: a queue of its own, before the first request.
            unsafe { recognizer.setQueue(&queue) };
        }
        Self { recognizer, language, running: RefCell::default(), ending: RefCell::default() }
    }

    /// Whether macOS can do it without the internet. None if it does not know the language.
    pub fn works_here(&self) -> Option<bool> {
        // SAFETY: only asks.
        self.recognizer.as_ref().map(|recognizer| unsafe { recognizer.supportsOnDeviceRecognition() })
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
        check(may_recognise(), self.works_here(), &self.language)
    }

    fn begin(&self, number: u32, tell: Tell) -> Result<()> {
        // Looked at every time: Apple's rule "only on this Mac" holds only if this Mac can do it.
        self.ready()?;
        let Some(recognizer) = &self.recognizer else { return Err(Problem::new(ErrorCode::ListeningFailed)) };
        self.finish();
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
                    None => Ok(Words { number, text: heard.text.clone(), is_final: heard.is_over }),
                }
            };
            tell(number, end);
        });
        let running = guarded(|| {
            let request = request()?;
            // SAFETY: allowed and possible here, as `ready` found out just now.
            let task = unsafe { recognizer.recognitionTaskWithRequest_resultHandler(&request, &block) };
            Ok(Running { request, task, heard })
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

    fn finish(&self) {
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
