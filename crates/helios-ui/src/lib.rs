//! What the windows show and what their buttons do.
#![forbid(unsafe_code)]
pub mod access;
pub mod bar;
pub mod corners;
pub mod guide;
pub mod keys;
pub mod model;

pub use access::{Access, KnownApp};
pub use bar::{Bar, FollowUp};
pub use corners::{Corner, Corners};
pub use guide::{Freeze, Glide, Guide};
pub use keys::ShortcutKeys;
pub use model::{Activity, Model};
