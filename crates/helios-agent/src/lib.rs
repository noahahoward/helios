//! Tasks: what the user asks for, and whoever works on it.
#![forbid(unsafe_code)]
#[cfg(unix)]
pub mod answers;
pub mod task;

#[cfg(unix)]
pub use answers::Answers;
pub use task::{Attachment, AttachmentKind, Brain, NewTask, Phase, Runner, TaskOrigin};
