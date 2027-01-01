//! Talking to Helios: when somebody speaks, what counts as a command, what Helios says aloud and that it never listens to
//! itself. Knows no system and no model.
#![forbid(unsafe_code)]
mod commands;
mod control;
mod ear;
mod echo;
mod own_words;
mod reply;
mod who;

pub use commands::{Command, command, wrong_words};
pub use control::{Heard, Judged, News, Order, Scene, State, VoiceControl};
pub use ear::Ear;
pub use echo::Echo;
pub use own_words::{OWN_WORDS, OwnWords, Refused};
pub use reply::{PATIENCE, Patience, Reply, SPOKEN_REPLIES, SpokenReplies, readable, sentences, speaks};
pub use who::{Acquaintance, Knowing};
