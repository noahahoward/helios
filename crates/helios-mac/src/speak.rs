//! The voice of the system, spoken into memory. `sound` plays it.
use crate::{
    sound::{clip, guarded},
    text,
};
use block2::RcBlock;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{Clip, Speaker};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_avf_audio::{AVAudioBuffer, AVAudioPCMBuffer, AVSpeechSynthesizer, AVSpeechSynthesizerDelegate, AVSpeechUtterance};
use objc2_foundation::{NSDate, NSRunLoop};
use std::{
    ptr::NonNull,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

type Tell = Box<dyn FnOnce(Result<Clip>) + Send>;

/// One sentence that is being spoken.
struct Making {
    /// Where its utterance is in memory, which is all the system tells about it at the end.
    place: usize,
    clip: Arc<Mutex<Clip>>,
    tell: Tell,
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}
fn place(utterance: &AVSpeechUtterance) -> usize {
    std::ptr::from_ref(utterance) as usize
}

define_class!(
    // SAFETY: an NSObject without rules for subclasses, and it does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "HeliosSpeechEnd"]
    #[ivars = Mutex<Vec<Making>>]
    struct End;

    // SAFETY: nothing to keep.
    unsafe impl NSObjectProtocol for End {}

    // SAFETY: the names and kinds of the header.
    unsafe impl AVSpeechSynthesizerDelegate for End {
        #[unsafe(method(speechSynthesizer:didFinishSpeechUtterance:))]
        fn finished(&self, _: &AVSpeechSynthesizer, utterance: &AVSpeechUtterance) {
            self.end(place(utterance), Ok(()));
        }
        #[unsafe(method(speechSynthesizer:didCancelSpeechUtterance:))]
        fn cancelled(&self, _: &AVSpeechSynthesizer, utterance: &AVSpeechUtterance) {
            self.end(place(utterance), Err(Problem::new(ErrorCode::AudioFailed)));
        }
    }
);

impl End {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(Mutex::default());
        // SAFETY: the usual way to make an NSObject.
        unsafe { msg_send![super(this), init] }
    }

    fn end(&self, place: usize, end: Result<()>) {
        let found = {
            let mut list = locked(self.ivars());
            list.iter().rposition(|making| making.place == place).map(|at| list.remove(at))
        };
        if let Some(making) = found {
            let clip = std::mem::take(&mut *locked(&making.clip));
            (making.tell)(end.map(|()| clip));
        }
    }
}

/// The voice the user chose for this Mac. The system hands everything over on the main thread, so the main loop has to run.
pub struct MacSpeaker {
    voice: Retained<AVSpeechSynthesizer>,
    /// The system does not keep it.
    end: Retained<End>,
}

impl Default for MacSpeaker {
    fn default() -> Self {
        let end = End::new();
        // SAFETY: makes no sound and needs no permission. The delegate lives as long as the voice.
        let voice = unsafe {
            let voice = AVSpeechSynthesizer::new();
            voice.setDelegate(Some(ProtocolObject::from_ref(&*end)));
            voice
        };
        Self { voice, end }
    }
}

impl Speaker for MacSpeaker {
    fn speak(&self, words: &str, tell: Tell) {
        let whole = Arc::new(Mutex::new(Clip::default()));
        let pieces = whole.clone();
        // An empty or tiny piece is not the end: the system sends such ones also in the middle of a long text.
        let block = RcBlock::new(move |buffer: NonNull<AVAudioBuffer>| {
            // SAFETY: macOS keeps the buffer while the block runs.
            let piece = unsafe { buffer.as_ref() }.downcast_ref::<AVAudioPCMBuffer>().map(clip).unwrap_or_default();
            if !piece.samples.is_empty() {
                let mut whole = locked(&pieces);
                whole.rate = piece.rate;
                whole.samples.extend(piece.samples);
            }
        });
        autoreleasepool(|_| {
            // SAFETY: a fresh object.
            let utterance = unsafe { AVSpeechUtterance::speechUtteranceWithString(&text(words)) };
            locked(self.end.ivars()).push(Making { place: place(&utterance), clip: whole, tell });
            // SAFETY: macOS copies the block and keeps it and the utterance until the end.
            let begun = guarded(|| {
                unsafe { self.voice.writeUtterance_toBufferCallback(&utterance, RcBlock::as_ptr(&block)) };
                Ok(())
            });
            if begun.is_err() {
                self.end.end(place(&utterance), begun);
            }
        });
    }
}

/// Lets the system hand over what it has. Only for programs whose main thread has no loop of its own.
pub fn run_main_loop(time: Duration) {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(time.as_secs_f64()));
}
