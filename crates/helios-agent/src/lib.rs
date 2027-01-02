//! Tasks: what the user asks for, and whoever works on it.
#![forbid(unsafe_code)]
#[cfg(unix)]
pub mod act;
#[cfg(unix)]
pub mod allowance;
pub mod answers;
pub mod approval;
#[cfg(unix)]
pub mod aside;
mod changes;
mod checks;
#[cfg(unix)]
mod coach;
mod composer;
mod deeds;
#[cfg(unix)]
pub mod doubt;
#[cfg(unix)]
pub mod eyes;
pub mod files;
#[cfg(unix)]
pub mod finder;
#[cfg(unix)]
pub mod guests;
#[cfg(unix)]
pub mod habits;
pub mod history;
#[cfg(unix)]
pub mod journal;
mod logins;
mod looks;
#[cfg(unix)]
pub mod lookup;
mod musician;
#[cfg(unix)]
mod needs_user;
#[cfg(unix)]
mod sign_ins;
#[cfg(unix)]
pub use sign_ins::SignIns;
pub mod net;
mod offers;
mod pages;
pub mod progress;
#[cfg(unix)]
pub mod reminders;
mod research;
pub mod scene;
#[cfg(unix)]
pub mod screen;
#[cfg(unix)]
mod short;
#[cfg(unix)]
mod shortcuts;
#[cfg(unix)]
mod sites;
mod steps;
pub mod sums;
pub mod task;
#[cfg(unix)]
pub mod thinker;
pub mod times;
pub mod tools;
pub mod trace;
#[cfg(unix)]
mod typed_over;

#[cfg(unix)]
pub use allowance::Allowance;
#[cfg(unix)]
pub use answers::{Answers, Cinema, Coming, Hands};
pub use approval::{Answer, Approvals, Asks, Card, Entry, Fact, Question, Reply, Request, Sign, Typed};
#[cfg(unix)]
pub use eyes::Eyes;
#[cfg(unix)]
pub use habits::{Habits, Saved};
#[cfg(unix)]
pub use logins::Logins;
pub use net::Net;
pub use research::Page;
#[cfg(unix)]
pub use screen::{Screen, UNSEEN_NUMBER};
#[cfg(unix)]
pub use shortcuts::{Shortcut, Shortcuts};
pub use task::{Attachment, AttachmentKind, Brain, CameraPicture, NewTask, Phase, Runner, TaskOrigin};
#[cfg(unix)]
pub use typed_over::TypedOver;
