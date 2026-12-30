//! Tasks: what the user asks for, and whoever works on it.
#![forbid(unsafe_code)]
pub mod task;

pub use task::{Attachment, AttachmentKind, Brain, NewTask, Phase, Runner, TaskOrigin};
