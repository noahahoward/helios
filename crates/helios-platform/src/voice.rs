//! Talking to Helios. Sound, listening and speaking know nothing of each other: only clips and words pass between them, so each
//! can be another program or model. Clips are never written down, so nothing here can be printed.
use crate::{Problem, Result};
use std::{sync::Arc, time::Duration};

/// A piece of sound, one channel, from -1 to 1.
#[derive(Clone, Default, PartialEq)]
pub struct Clip {
    /// Samples per second.
    pub rate: u32,
    pub samples: Vec<f32>,
}
impl Clip {
    pub fn lasts(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(self.rate.max(1)))
    }
}

pub enum Mic {
    /// From now on it hears. If the system takes Helios' own voice out of the sound, `echo_is_removed`.
    Open {
        echo_is_removed: bool,
        device: Device,
    },
    Clip(Clip),
    /// It is closed.
    Failed(Problem),
}
/// Which microphone hears. Nothing here is printed or logged.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Device {
    /// The same for the same microphone, also after a restart. Empty if the system cannot say.
    pub id: String,
    /// The computer has a microphone of its own that could hear instead of this one.
    pub offers_built_in: bool,
}

/// Microphone and loudspeaker, together, because only then can the system take Helios' own voice out of what it hears.
/// Everything returns at once. What is told comes on any thread, and may still come shortly after the end.
pub trait Sound: Send + Sync {
    /// A problem at once if it is not allowed. It never asks for the permission.
    fn open(&self, tell: Arc<dyn Fn(Mic) + Send + Sync>) -> Result<()>;
    fn close(&self);
    /// After what is still playing. `done` when it was heard or broken off.
    fn play(&self, clip: Clip, done: Box<dyn FnOnce(Result<()>) + Send>);
    /// Quiet within 150 ms. Nothing waits any more.
    fn silence(&self);
    /// From now on the microphone of the computer itself hears, whichever the system uses, or that of the system again.
    fn use_built_in(&self, _on: bool) {}
    /// Whether the system has to leave everything as loud as it is, from the next time the microphone opens. Otherwise it may make faint voices louder, which
    /// helps to understand them and hides how far away somebody is.
    fn keeps_levels(&self, _on: bool) {}
}

/// Whose voice it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum By {
    /// Too short to tell, or nobody has told Helios how the user sounds.
    #[default]
    Unknown,
    User,
    /// The user beyond doubt, so that something can be learned from how they were heard.
    CertainlyUser,
    /// Certainly not the user.
    SomebodyElse,
}

/// What was understood of one utterance, which has the number given to `begin`.
#[derive(Clone, PartialEq)]
pub struct Words {
    pub number: u32,
    /// Everything of this utterance so far.
    pub text: String,
    pub is_final: bool,
    /// Nothing is missing in it that was said before the pause that was told last.
    pub is_all: bool,
    /// Known only with the final words.
    pub by: By,
}
/// Turns clips into words, on this computer only. Works only between `begin` and the final words.
pub trait Listener {
    /// Whether it is allowed and can work without the internet. It never asks for the permission.
    fn ready(&self) -> Result<()>;
    /// Clips from now on belong to this utterance.
    fn begin(&self, number: u32, tell: Arc<dyn Fn(u32, Result<Words>) + Send + Sync>) -> Result<()>;
    fn hear(&self, clip: &Clip);
    /// Whoever speaks has paused. What was said until now is worth writing down at once. They may go on.
    fn pauses(&self);
    /// No more clips. The final words follow, also if there are none, or a problem. `silent`: for so long nobody has spoken, so what was written down since then is all of it.
    fn finish(&self, silent: Duration);
    /// Forgets everything.
    fn cancel(&self);
}

/// Turns words into clips. Plays nothing.
pub trait Speaker {
    /// Returns at once. The answer comes on any thread.
    fn speak(&self, words: &str, tell: Box<dyn FnOnce(Result<Clip>) + Send>);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_knows_how_long_it_is() {
        assert_eq!(Clip { rate: 48_000, samples: vec![0.0; 4_800] }.lasts(), Duration::from_millis(100));
        assert_eq!(Clip::default().lasts(), Duration::ZERO, "also without a rate");
    }
}
