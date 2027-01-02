use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{By, Clip, Listener, Mic, Sound, Speaker, Words};
use std::sync::{Arc, Mutex};

type TellMic = Arc<dyn Fn(Mic) + Send + Sync>;
type TellWords = Arc<dyn Fn(u32, Result<Words>) + Send + Sync>;
type Done = Box<dyn FnOnce(Result<()>) + Send>;

/// Microphone, loudspeaker, dictation and voice in one, without a sound. The test says what is heard and reads what was said.
#[derive(Clone, Default)]
pub struct FakeVoice(Arc<World>);
#[derive(Default)]
struct World {
    log: Mutex<Vec<String>>,
    mic: Mutex<Option<TellMic>>,
    words: Mutex<Option<(u32, TellWords)>>,
    /// The utterance before the last one.
    earlier: Mutex<Option<(u32, TellWords)>>,
    playing: Mutex<Vec<Done>>,
    refuses: Mutex<Option<ErrorCode>>,
    watch: Mutex<Option<fn()>>,
}

impl FakeVoice {
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.0.log.lock().unwrap())
    }
    /// Runs in the moment in which the microphone opens or Helios begins to speak.
    pub fn watch(&self, look: fn()) {
        *self.0.watch.lock().unwrap() = Some(look);
    }
    pub fn refuse(&self, code: Option<ErrorCode>) {
        *self.0.refuses.lock().unwrap() = code;
    }
    pub fn is_open(&self) -> bool {
        self.0.mic.lock().unwrap().is_some()
    }
    pub fn is_playing(&self) -> bool {
        !self.0.playing.lock().unwrap().is_empty()
    }

    pub fn tell(&self, mic: Mic) {
        let tell = self.0.mic.lock().unwrap().clone().expect("the microphone is open");
        tell(mic);
    }
    /// A tone of this loudness in decibels, in the pieces in which it really comes.
    pub fn sound(&self, level: f32, ms: u32) {
        let height = 10f32.powf(level / 20.0) * 2f32.sqrt();
        // As many samples as the microphone of a Mac gives.
        let samples: Vec<_> = (0..960).map(|i| (i as f32 * std::f32::consts::TAU / 240.0).sin() * height).collect();
        for _ in 0..ms / 20 {
            self.tell(Mic::Clip(Clip { rate: 48_000, samples: samples.clone() }));
        }
    }
    /// Somebody speaks, and is quiet long enough to have ended.
    pub fn talks(&self) {
        self.sound(-20.0, 400);
    }
    pub fn pauses(&self) {
        self.sound(-60.0, 720);
    }
    /// What the dictation makes of it.
    pub fn understands(&self, text: &str, is_final: bool) {
        self.understands_by(text, is_final, By::Unknown);
    }
    /// The same, and it is known whose voice it was.
    pub fn understands_by(&self, text: &str, is_final: bool, by: By) {
        let (number, tell) = self.0.words.lock().unwrap().clone().expect("an utterance");
        tell(number, Ok(Words { number, text: text.into(), is_final, is_all: false, by }));
    }
    /// The final words of the utterance before the last one. They may come when the next has begun.
    pub fn understands_earlier(&self, text: &str) {
        let (number, tell) = self.0.earlier.lock().unwrap().clone().expect("two utterances");
        tell(number, Ok(Words { number, text: text.into(), is_final: true, is_all: false, by: By::Unknown }));
    }
    /// The sentence that plays was heard to its end.
    pub fn played(&self) {
        let done = self.0.playing.lock().unwrap().remove(0);
        done(Ok(()));
    }

    fn note(&self, what: impl Into<String>) {
        self.0.log.lock().unwrap().push(what.into());
    }
    fn look(&self) {
        let look = *self.0.watch.lock().unwrap();
        if let Some(look) = look {
            look();
        }
    }
}

impl Sound for FakeVoice {
    fn open(&self, tell: TellMic) -> Result<()> {
        self.look();
        self.note("open");
        *self.0.mic.lock().unwrap() = Some(tell);
        Ok(())
    }
    fn close(&self) {
        self.note("close");
        self.0.mic.lock().unwrap().take();
    }
    fn play(&self, _: Clip, done: Done) {
        self.look();
        self.0.playing.lock().unwrap().push(done);
    }
    fn use_built_in(&self, on: bool) {
        self.note(format!("built-in {on}"));
    }
    fn keeps_levels(&self, on: bool) {
        if on {
            self.note("keeps levels");
        }
    }
    /// Like the real one it says of everything that it has ended.
    fn silence(&self) {
        self.note("silence");
        let all = std::mem::take(&mut *self.0.playing.lock().unwrap());
        all.into_iter().for_each(|done| done(Ok(())));
    }
}

impl Listener for FakeVoice {
    fn ready(&self) -> Result<()> {
        self.0.refuses.lock().unwrap().map_or(Ok(()), |code| Err(Problem::new(code)))
    }
    fn begin(&self, number: u32, tell: TellWords) -> Result<()> {
        let before = self.0.words.lock().unwrap().replace((number, tell));
        *self.0.earlier.lock().unwrap() = before;
        Ok(())
    }
    fn hear(&self, _: &Clip) {}
    fn pauses(&self) {}
    fn finish(&self, _: std::time::Duration) {}
    fn cancel(&self) {}
}

impl Speaker for FakeVoice {
    fn speak(&self, words: &str, tell: Box<dyn FnOnce(Result<Clip>) + Send>) {
        self.look();
        self.note(format!("say {words}"));
        tell(Ok(Clip { rate: 16_000, samples: vec![0.0; 160] }));
    }
}
