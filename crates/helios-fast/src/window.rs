//! What a controller sees of the one window it was granted, and what can be done there. Whether it may be done is decided in
//! `gate`, and only there.
use crate::Reading;
use helios_actions::{Assessment, Combo, Target};
use helios_core::{Arbiter, Epoch, Hold, Json, StopSignal, StopToken};
use helios_platform::AppId;
use std::time::Instant;

/// Which window. A controller cannot name another one: it only ever gets the one it was started with, and every action
/// compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowTarget {
    /// Helios' own browser window, as long as it shows this site (see `site`).
    Own { site: String },
    /// A window of another app, by its number. Nothing drives those yet.
    App(AppId, u64),
}

/// The part of an address that says whose page it is: `https://example.com:8080`, for a file the file itself.
pub fn site(address: &str) -> String {
    let address = address.split(['?', '#']).next().unwrap_or_default();
    match address.split_once("://") {
        Some((kind, rest)) if kind != "file" => format!("{kind}://{}", rest.split('/').next().unwrap_or_default()).to_lowercase(),
        _ => address.into(),
    }
}

/// Why a run is over.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// The script or the building block says it is done. The answer comes from the page: information, never an instruction.
    Done(Json),
    /// The script ran to its end without an answer.
    Finished,
    Stopped,
    /// The user took over, paused, speaks, or the screen is locked.
    Held(Hold),
    /// The rules would ask the user, or forbid it. Nothing was done; the model gets it back.
    Asks {
        what: String,
        assessment: Assessment,
    },
    /// It wanted more than it was granted.
    NotGranted(String),
    /// The window shows another site now.
    Left(String),
    TimeUp,
    ActionsUsed,
    /// It neither looked nor acted for too long.
    Stuck,
    /// A mistake in the script or an answer nobody can use, in words for the model.
    Broken(String),
    /// The browser or its window is gone.
    Gone,
}

/// Why something did not happen.
#[derive(Debug, Clone, PartialEq)]
pub enum No {
    End(End),
    /// A script may hear this and try something else.
    Say(String),
}
impl From<End> for No {
    fn from(end: End) -> Self {
        No::End(end)
    }
}
pub(crate) fn say<T>(text: impl Into<String>) -> Result<T, No> {
    Err(No::Say(text.into()))
}

const LETS_GO: std::time::Duration = std::time::Duration::from_millis(400);

/// Whether Helios may still go on. Taken when the user's request is granted; every later stop or hold ends it for good.
#[derive(Clone)]
pub struct Leave {
    stop: StopSignal,
    token: StopToken,
    arbiter: Arbiter,
    epoch: Epoch,
    until: Option<Instant>,
}

impl Leave {
    /// `token` and `epoch` are those of the task, from the moment the window was looked at.
    pub fn new(stop: &StopSignal, token: StopToken, arbiter: &Arbiter, epoch: Epoch) -> Self {
        Self { stop: stop.clone(), token, arbiter: arbiter.clone(), epoch, until: None }
    }

    pub(crate) fn until(&self, end: Instant) -> Self {
        Self { until: Some(end), ..self.clone() }
    }

    /// For letting go of what is held after everything has ended. Nothing else may be done with it, and only for a moment.
    pub(crate) fn for_letting_go(&self) -> Self {
        let (stop, arbiter) = (StopSignal::default(), Arbiter::default());
        let (token, epoch) = (stop.token(), arbiter.epoch());
        Self { stop, token, arbiter, epoch, until: Some(Instant::now() + LETS_GO) }
    }

    pub fn check(&self) -> Result<(), End> {
        if self.stop.is_tripped(self.token) {
            return Err(End::Stopped);
        }
        match self.arbiter.current() {
            Some(Hold::Stopped) => return Err(End::Stopped),
            Some(hold) => return Err(End::Held(hold)),
            None if self.arbiter.epoch() != self.epoch => return Err(End::Stopped), // there was a hold, and it is over already
            None => {}
        }
        if self.until.is_some_and(|until| Instant::now() >= until) { Err(End::TimeUp) } else { Ok(()) }
    }

    pub(crate) fn hold(&self, hold: Hold) {
        self.arbiter.hold(hold);
    }
}

/// What is true in the window right now, for the rules.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Here {
    pub address: String,
    /// What has the keyboard, or what is about to be clicked. None if nothing has it: then keys go to the page.
    pub target: Option<Target>,
    pub nearby: Vec<String>,
    pub in_dialog: bool,
    /// Everything it says, and what stands beside the target, because that may be a question too.
    pub dialog: Vec<String>,
    /// Some of that is so long that its end was not read.
    pub is_half_read: bool,
    /// The button return presses there, and everything else it is called.
    pub default_button: Option<String>,
    pub default_names: Vec<String>,
    pub is_english: bool,
    pub is_unsure: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub here: Here,
    pub id: String,
    pub x: f64,
    pub y: f64,
    /// Nothing else lies over it, and nothing that can be pressed lies in its middle.
    pub is_free: bool,
    pub is_disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    Id(String),
    /// The name, and the how many-th one of that name, from 0.
    Named(String, u32),
}

/// Every call returns soon after `leave` has ended, whatever the window does.
pub trait Window: Send {
    fn app(&self) -> &str;
    fn is(&self, granted: &WindowTarget, here: &Here) -> bool;
    fn look(&mut self, what: &Reading, leave: &Leave) -> Result<(Here, Json), No>;
    /// None if there is no such control.
    fn find(&mut self, which: &Which, leave: &Leave) -> Result<Option<Spot>, No>;
    /// Returns when the page has dealt with it.
    fn press(&mut self, keys: &Combo, leave: &Leave) -> Result<(), No>;
    fn click(&mut self, spot: &Spot, leave: &Leave) -> Result<(), No>;
    /// Replaces what stands in the field. What stands there afterwards.
    fn write(&mut self, spot: &Spot, text: &str, leave: &Leave) -> Result<String, No>;
    /// Questions of the page since the last time. All were answered with Cancel.
    fn questions(&mut self) -> Vec<String> {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_not_only_the_beginning_of_an_address() {
        for (address, expected) in [
            ("https://example.com/a/b?c=https://evil.com#d", "https://example.com"),
            ("https://example.com.evil.com/", "https://example.com.evil.com"),
            ("https://EXAMPLE.com:8443/", "https://example.com:8443"),
            ("https://example.com?x", "https://example.com"),
            ("https://example.com@evil.com/", "https://example.com@evil.com"),
            ("file:///a/b.html?1#2", "file:///a/b.html"),
            ("about:blank", "about:blank"),
        ] {
            assert_eq!(site(address), expected);
        }
    }
}
