//! Runs a model: starts the engine in its cage, talks to it over a socket file, and lets it go when nobody needs it.
#![forbid(unsafe_code)]
pub mod chat;
#[cfg(unix)]
pub mod dictation;
#[cfg(unix)]
pub mod http;
#[cfg(unix)]
pub mod keeper;
pub mod launch;
#[cfg(unix)]
pub mod outside;
#[cfg(all(unix, debug_assertions))]
pub mod replay;
pub mod speech;

pub use chat::{Answer, Form, Message, Part, Speaker, Way};
#[cfg(unix)]
pub use dictation::{Dictation, written_down};
#[cfg(unix)]
pub use keeper::{Keeper, Model, Room, State, parts};
#[cfg(unix)]
pub use outside::{Engine, Engines};
pub use speech::{Speech, Tone};
