//! What the windows show and what their buttons do.
#![forbid(unsafe_code)]
pub mod access;
pub mod app;
pub mod asking;
pub mod bar;
pub mod corners;
pub mod guide;
#[cfg(unix)]
pub mod hands;
pub mod keys;
#[cfg(unix)]
pub mod languages;
pub mod model;
pub mod pull;
mod report;
#[cfg(unix)]
pub mod shelf;
pub mod update;
pub mod words;

pub use access::{Access, KnownApp};
pub use app::{App, Knows, Leaver, OtherAgents, System, VoiceParts, tone};
pub use bar::{Bar, FollowUp};
pub use corners::{Corner, Corners};
pub use guide::{Freeze, Guide};
#[cfg(unix)]
pub use hands::{AppHands, Reminder, Reminders};
pub use keys::ShortcutKeys;
pub use model::{Activity, Given, Model};
#[cfg(unix)]
pub use shelf::Shelf;

/// A web search that is not installed, on a computer without internet.
#[cfg(test)]
fn no_search(folder: &std::path::Path) -> helios_models::Search {
    use helios_core::{ErrorCode, Problem, Result};
    use helios_platform::{Cage, Cages, Child};
    use std::path::{Path, PathBuf};

    struct Nothing;
    impl Cages for Nothing {
        fn start(&self, _: Cage, _: &Path, _: &[String], _: &[PathBuf], _: &Path) -> Result<Box<dyn Child>> {
            Err(Problem::new(ErrorCode::EngineMissing))
        }
    }
    impl helios_models::Fetch for Nothing {
        fn open(&self, _: &str, _: u64) -> Result<Box<dyn std::io::Read + Send>> {
            Err(Problem::new(ErrorCode::NoInternet))
        }
    }
    let nothing = std::sync::Arc::new(Nothing);
    helios_models::Search::new(nothing.clone(), nothing, std::sync::Arc::new(helios_test::FakeComputer), folder.join("Search"), folder.join("run"))
}
