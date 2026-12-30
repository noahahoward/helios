//! What the windows show and what their buttons do.
#![forbid(unsafe_code)]
pub mod access;
pub mod app;
pub mod bar;
pub mod corners;
pub mod guide;
#[cfg(unix)]
pub mod hands;
pub mod keys;
pub mod model;
#[cfg(unix)]
pub mod shelf;
pub mod words;

pub use access::{Access, KnownApp};
pub use app::{App, System};
pub use bar::{Bar, FollowUp};
pub use corners::{Corner, Corners};
pub use guide::{Freeze, Glide, Guide};
#[cfg(unix)]
pub use hands::AppHands;
pub use keys::ShortcutKeys;
pub use model::{Activity, Model};
#[cfg(unix)]
pub use shelf::Shelf;
