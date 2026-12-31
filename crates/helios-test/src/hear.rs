//! An app that plays what a test has said.
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{App, Clip, Hearing, Hears, hear::RATE};
use std::sync::{Arc, Mutex, MutexGuard};

struct State {
    /// What has been played so far.
    samples: Vec<f32>,
    refuses: Option<ErrorCode>,
    ended: Option<ErrorCode>,
    is_on: bool,
    log: Vec<String>,
}

#[derive(Clone)]
pub struct FakeHears(Arc<Mutex<State>>);

impl Default for FakeHears {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State { samples: vec![], refuses: None, ended: None, is_on: false, log: vec![] })))
    }
}

impl FakeHears {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    /// So many seconds more of a sound this loud.
    pub fn plays(&self, loudness: f32, seconds: usize) {
        self.state().samples.extend(vec![loudness; seconds * RATE as usize]);
    }
    pub fn refuses(&self, why: Option<ErrorCode>) {
        self.state().refuses = why;
    }
    /// The system or a rule ends the one that runs, and nothing of it counts.
    pub fn ends(&self, why: ErrorCode) {
        self.state().ended = Some(why);
    }
    pub fn is_on(&self) -> bool {
        self.state().is_on
    }
    /// "listen" with the app, and "end".
    pub fn log(&self) -> Vec<String> {
        self.state().log.clone()
    }
}

impl Hears for FakeHears {
    fn listen(&self, app: &App) -> Result<Box<dyn Hearing>> {
        let mut state = self.state();
        if let Some(why) = state.refuses {
            return Err(Problem::new(why));
        }
        state.is_on = true;
        state.log.push(format!("listen {}", app.name));
        Ok(Box::new(Listens(self.clone())))
    }
}

struct Listens(FakeHears);

impl Hearing for Listens {
    fn heard(&self) -> Result<Clip> {
        let state = self.0.state();
        match state.ended {
            Some(why) => Err(Problem::new(why)),
            None => Ok(Clip { rate: RATE, samples: state.samples.clone() }),
        }
    }
}
impl Drop for Listens {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.is_on = false;
        state.log.push("end".into());
    }
}
