//! A permission of macOS that is missing in the middle of a task does not end it. The task waits, says what is needed, and goes on
//! by itself as soon as it is there.
use helios_core::{Result, StopSignal, StopToken};
use helios_platform::{Permission, Permissions};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// How often a waiting task looks whether a stop has come.
const SLICE: Duration = Duration::from_millis(20);

#[derive(Clone)]
pub struct Allowance {
    pub permissions: Arc<dyn Permissions>,
    /// So often it looks.
    pub every: Duration,
    /// So long at most.
    pub most: Duration,
}

impl Allowance {
    pub fn new(permissions: Arc<dyn Permissions>) -> Self {
        Self { permissions, every: Duration::from_secs(1), most: Duration::from_secs(120) }
    }

    /// Until `is_there` says so. False if it has not come in time.
    pub(crate) fn wait(&self, is_there: impl Fn(&dyn Permissions) -> bool, signal: &StopSignal, stop: StopToken) -> Result<bool> {
        let end = Instant::now() + self.most;
        loop {
            signal.check(stop)?;
            if is_there(&*self.permissions) {
                return Ok(true);
            }
            if Instant::now() >= end {
                return Ok(false);
            }
            let next = (Instant::now() + self.every).min(end);
            while Instant::now() < next {
                signal.check(stop)?;
                std::thread::sleep(SLICE.min(next.saturating_duration_since(Instant::now())));
            }
        }
    }
}

/// What the user is told while it waits.
pub(crate) fn how_to_give(what: Permission, app: &str) -> String {
    let (missing, place) = match what {
        Permission::Screen => ("see windows".to_string(), "Screen Recording"),
        _ => (format!("use {app}"), "Accessibility"),
    };
    format!("Helios is not allowed to {missing} yet. Allow it in System Settings, Privacy & Security, {place}. It goes on by itself as soon as that is done.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_test::FakePermissions;

    fn waiting(most: u64) -> (FakePermissions, Allowance) {
        let permissions = FakePermissions::default();
        let allowance = Allowance { permissions: Arc::new(permissions.clone()), every: Duration::from_millis(10), most: Duration::from_millis(most) };
        (permissions, allowance)
    }

    #[test]
    fn it_goes_on_as_soon_as_the_permission_is_there_and_gives_up_in_the_end() {
        let (permissions, allowance) = waiting(5000);
        let signal = StopSignal::default();
        let is_there = |permissions: &dyn Permissions| permissions.may_control(&helios_platform::AppId("a".into()));
        let grants = std::thread::spawn({
            let permissions = permissions.clone();
            move || {
                std::thread::sleep(Duration::from_millis(40));
                permissions.set(|granted| granted.all = true);
            }
        });
        assert_eq!(allowance.wait(is_there, &signal, signal.token()).ok(), Some(true));
        grants.join().unwrap();
        let (_, allowance) = waiting(40);
        assert_eq!(allowance.wait(is_there, &signal, signal.token()).ok(), Some(false));
    }

    #[test]
    fn a_stop_ends_the_waiting_at_once() {
        let (_, allowance) = waiting(60_000);
        let allowance = Allowance { every: Duration::from_secs(30), ..allowance };
        let signal = StopSignal::default();
        let (stop, start) = (signal.token(), Instant::now());
        let stops = std::thread::spawn({
            let signal = signal.clone();
            move || {
                std::thread::sleep(Duration::from_millis(40));
                signal.trip(helios_core::StopReason::Button);
            }
        });
        assert!(allowance.wait(|_| false, &signal, stop).is_err());
        stops.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn it_says_which_permission_and_where_to_give_it() {
        assert!(how_to_give(Permission::Control, "Mail").contains("use Mail yet. Allow it in System Settings, Privacy & Security, Accessibility."));
        assert!(how_to_give(Permission::Screen, "Mail").contains("see windows yet") && how_to_give(Permission::Screen, "Mail").contains("Screen Recording"));
    }
}
