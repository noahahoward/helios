//! What the windows show and what their buttons do.
#![forbid(unsafe_code)]
pub mod keys;
pub mod model;

pub use keys::ShortcutKeys;
pub use model::{Activity, Model};
