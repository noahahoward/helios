//! What every other part of Helios uses. Knows no operating system.
#![forbid(unsafe_code)]

pub mod address;
pub mod arbiter;
pub mod emergency;
pub mod error;
pub mod geometry;
pub mod glide;
pub mod id;
pub mod json;
pub mod log;
pub mod paths;
pub mod session;
pub mod settings;
pub mod stop;
pub mod tunables;
pub mod watchdog;

pub use address::Address;
pub use arbiter::{Arbiter, Epoch, Hold};
pub use emergency::{EmergencyStop, StopPart};
pub use error::{ErrorCode, Problem, Result};
pub use geometry::{NormalizedPoint, Point, Rect};
pub use glide::Glide;
pub use json::Json;
pub use settings::Settings;
pub use stop::{StopReason, StopSignal, StopToken, Subscription};
