//! Runs a model: starts the engine in its cage, talks to it over a socket file, and lets it go when nobody needs it.
#![forbid(unsafe_code)]
pub mod chat;
#[cfg(unix)]
pub mod http;
#[cfg(unix)]
pub mod keeper;
pub mod launch;

pub use chat::{Answer, Message, Part, Speaker};
#[cfg(unix)]
pub use keeper::{Keeper, Model, State};
