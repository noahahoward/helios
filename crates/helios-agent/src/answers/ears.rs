//! Hears what an app plays while Helios watches it, and has it written down by the model for better listening. Without that
//! model nothing is listened to. The dictation of the system is never asked.
use super::lock;
use helios_core::{Arbiter, Hold, StopSignal, StopToken, Subscription, tunables::MODEL_UNUSED};
use helios_engine::{Keeper, written_down};
use helios_platform::{App, Clip, Hearing, Hears};
use std::sync::{Arc, Mutex};

/// So loud, of 1, something has to be, or nobody has said anything and no model is asked.
const SILENT: f32 = 0.01;

/// What listens right now. Also a stop and a hold end it, on whatever thread they come.
type Running = Arc<Mutex<Option<Box<dyn Hearing>>>>;

fn end(running: &Running) {
    let old = lock(running).take();
    drop(old);
}

/// Voice only waits for the end of a sentence. Everything else means that Helios has nothing to listen to.
fn is_held(hold: Option<Hold>) -> bool {
    hold.is_some_and(|hold| hold != Hold::Voice)
}

pub(super) struct Ears {
    hears: Arc<dyn Hears>,
    /// The one of dictation, so that the user's choice of the model counts here too.
    keeper: Keeper,
    arbiter: Arbiter,
    running: Running,
    _ends_with_a_stop: Subscription,
}

impl Ears {
    pub fn new(hears: Arc<dyn Hears>, keeper: Keeper, arbiter: &Arbiter, signal: &StopSignal) -> Self {
        let running = Running::default();
        let (held, stopped) = (running.clone(), running.clone());
        arbiter.on_change(move |hold| {
            if is_held(hold) {
                end(&held);
            }
        });
        Self { hears, keeper, arbiter: arbiter.clone(), running, _ends_with_a_stop: signal.on_trip(move |_| end(&stopped)) }
    }

    /// None if nothing could write down what it hears, or if this app cannot be listened to. The model begins to load.
    pub fn listen(&self, app: &App, signal: &StopSignal, stop: StopToken) -> Option<Listening<'_>> {
        self.keeper.model()?;
        let hearing = self.hears.listen(app).ok()?;
        *lock(&self.running) = Some(hearing);
        self.keeper.open();
        let listening = Listening(self);
        // A stop or a hold may have come while it began, before there was anything to end.
        if signal.check(stop).is_err() || is_held(self.arbiter.current()) {
            listening.end();
        }
        Some(listening)
    }
}

/// One time of listening. With it ends the sound, and the model goes soon after.
pub(super) struct Listening<'a>(&'a Ears);

impl Listening<'_> {
    /// Takes over everything heard so far. What has been ended here stays as it was. If it was ended from outside, nothing of
    /// it counts, also what was taken over before.
    pub fn keep(&self, sound: &mut Clip) {
        if let Some(heard) = lock(&self.0.running).as_ref().map(|hearing| hearing.heard()) {
            *sound = heard.unwrap_or_default();
        }
    }
    pub fn end(&self) {
        end(&self.0.running);
    }
    /// Ends it when something else has come up. What came since the last look is not taken over, but it is still asked whether it
    /// was ended from outside: then what was taken over before goes too.
    pub fn end_unseen(&self, sound: &mut Clip) {
        if lock(&self.0.running).as_ref().is_some_and(|hearing| hearing.heard().is_err()) {
            *sound = Clip::default();
        }
        self.end();
    }
    /// What was said in it. None if nothing was, or if the model cannot run: then Helios has heard nothing.
    pub fn words(&self, sound: &Clip, signal: &StopSignal, stop: StopToken) -> Option<String> {
        if !sound.samples.iter().any(|sample| sample.abs() >= SILENT) {
            return None;
        }
        written_down(&self.0.keeper, sound, (signal, stop)).ok().filter(|words| !words.is_empty())
    }
}

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        self.end();
        self.0.keeper.close(MODEL_UNUSED);
    }
}
