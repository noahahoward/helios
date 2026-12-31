//! What one app plays, so that a film can be heard as well as seen. It is sound somebody else has made: it stays in memory, never
//! more than the last minute of it, and nothing here writes it anywhere or can print it.
use crate::{App, Clip};
use helios_core::{ErrorCode, Problem, Result};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

/// Samples per second that are asked for. Models that write down speech want this.
pub const RATE: u32 = 16_000;
/// Nothing older is kept.
pub const LONGEST: Duration = Duration::from_secs(60);

pub trait Hears: Send + Sync {
    /// Listens to this app and no other, never to Helios. `ScreenNotAllowed` without the permission for pictures, and nothing
    /// is asked. `BlockedByRule` for what is left out of pictures.
    fn listen(&self, app: &App) -> Result<Box<dyn Hearing>>;
}

/// Listening that runs. Dropping it ends it.
pub trait Hearing: Send {
    /// Everything heard so far, one channel. A problem if it has been ended from outside, and then nothing of it counts.
    fn heard(&self) -> Result<Clip>;
}

#[derive(Default)]
struct State {
    rate: u32,
    samples: VecDeque<f32>,
    ended: Option<Problem>,
}

/// Keeps what the system sends while it listens.
#[derive(Clone, Default)]
pub struct Heard(Arc<Mutex<State>>);

impl Heard {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn push(&self, rate: u32, samples: &[f32]) {
        let mut state = self.state();
        if state.ended.is_some() || rate == 0 {
            return;
        }
        // Two rates in one piece of sound would be nonsense. The newer one counts.
        if state.rate != rate {
            (state.rate, state.samples) = (rate, VecDeque::new());
        }
        let most = rate as usize * LONGEST.as_secs() as usize;
        let samples = &samples[samples.len().saturating_sub(most)..];
        let surplus = (state.samples.len() + samples.len()).saturating_sub(most);
        state.samples.drain(..surplus);
        state.samples.extend(samples);
    }

    /// Forgets everything. Whatever comes afterwards is not kept.
    pub fn end(&self, why: Problem) {
        let mut state = self.state();
        state.samples = VecDeque::new();
        state.ended.get_or_insert(why);
    }
    pub fn stop(&self) {
        self.end(Problem::new(ErrorCode::TargetGone).because("no longer listening"));
    }
    pub fn is_on(&self) -> bool {
        self.state().ended.is_none()
    }

    pub fn clip(&self) -> Result<Clip> {
        let state = self.state();
        match &state.ended {
            Some(why) => Err(why.clone()),
            None => Ok(Clip { rate: state.rate, samples: state.samples.iter().copied().collect() }),
        }
    }
}

/// One channel out of 32-bit floats as they lie in memory: the channels one after the other (`is_planar`), or taking turns.
pub fn mono(bytes: &[u8], channels: usize, is_planar: bool) -> Vec<f32> {
    let all: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|four| f32::from_le_bytes(*four)).collect();
    if channels <= 1 {
        return all;
    }
    let frames = all.len() / channels;
    let at = |frame: usize, channel: usize| all[if is_planar { channel * frames + frame } else { frame * channels + channel }];
    (0..frames).map(|frame| (0..channels).map(|channel| at(frame, channel)).sum::<f32>() / channels as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_minute_is_kept() {
        let heard = Heard::default();
        heard.push(10, &[1.0; 400]);
        heard.push(10, &[2.0; 400]);
        let clip = heard.clip().unwrap();
        assert_eq!((clip.rate, clip.samples.len(), clip.lasts()), (10, 600, LONGEST));
        assert_eq!((clip.samples[199], clip.samples[200]), (1.0, 2.0), "the oldest went");
        heard.push(10, &[3.0; 5000]);
        assert_eq!(heard.clip().unwrap().samples.len(), 600, "also from one large piece");
        heard.push(20, &[4.0; 3]);
        assert_eq!(heard.clip().unwrap().samples, [4.0; 3], "another rate begins anew");
    }

    #[test]
    fn nothing_is_kept_after_the_end() {
        let heard = Heard::default();
        let other = heard.clone();
        heard.push(RATE, &[0.5; 10]);
        heard.end(Problem::new(ErrorCode::ScreenNotAllowed));
        other.push(RATE, &[0.5; 10]);
        heard.stop();
        assert!(!other.is_on());
        assert_eq!(other.clip().map_err(|problem| problem.code).map(|clip| clip.samples.len()), Err(ErrorCode::ScreenNotAllowed), "the first reason");
        assert!(other.state().samples.is_empty());
    }

    #[test]
    fn channels_become_one() {
        let bytes = |all: &[f32]| all.iter().flat_map(|one| one.to_le_bytes()).collect::<Vec<_>>();
        assert_eq!(mono(&bytes(&[0.25, -0.5]), 1, false), [0.25, -0.5]);
        assert_eq!(mono(&bytes(&[1.0, 0.0, 0.5, 0.5]), 2, false), [0.5, 0.5], "taking turns");
        assert_eq!(mono(&bytes(&[1.0, 0.5, 0.0, 0.5]), 2, true), [0.5, 0.5], "one after the other");
    }
}
