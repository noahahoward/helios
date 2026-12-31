//! Reminders and calendar entries in the user's own lists. The system asks the user before anything can be seen or added.
use crate::when::When;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Reminder,
    Event,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    /// The user has not been asked.
    NotAsked,
    /// The user has said no, or may not say yes, or only that entries can be added and not read.
    Denied,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiaryProblem {
    /// Not allowed yet, or not at all.
    NotAllowed(Access),
    /// There is no list or calendar that new entries go into.
    NoList,
    NoTitle,
    /// An event needs a day.
    NoTime,
    /// What the system says. It is not for logs.
    Failed(String),
}
impl std::fmt::Display for DiaryProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiaryProblem::NotAllowed(Access::NotAsked) => f.write_str("Helios has not been allowed yet to use it"),
            DiaryProblem::NotAllowed(_) => f.write_str("Helios may not use it. The user can allow it in System Settings, Privacy & Security"),
            DiaryProblem::NoList => f.write_str("there is no list for new entries"),
            DiaryProblem::NoTitle => f.write_str("it has no title"),
            DiaryProblem::NoTime => f.write_str("it has no day"),
            DiaryProblem::Failed(why) => f.write_str(why),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    /// None for a reminder without a date.
    pub when: Option<When>,
}

pub trait Diary: Send + Sync {
    /// Does not show anything to the user.
    fn access(&self, kind: Kind) -> Access;
    /// Shows the system's question. `done` is called when the user has answered, on whatever thread.
    fn ask(&self, kind: Kind, done: Box<dyn Fn(bool) + Send + Sync>);
    /// In the default list. Gives back what it can be found by.
    fn add_reminder(&self, title: &str, due: Option<When>) -> Result<String, DiaryProblem>;
    /// None if there is none with this identifier.
    fn reminder(&self, identifier: &str) -> Result<Option<Entry>, DiaryProblem>;
    /// In the default calendar. Without a time it takes the whole day.
    fn add_event(&self, title: &str, start: When, minutes: u32) -> Result<String, DiaryProblem>;
    fn event(&self, identifier: &str) -> Result<Option<Entry>, DiaryProblem>;
}
