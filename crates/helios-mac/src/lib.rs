//! macOS behind the contract of `helios-platform`. Together with `helios-windows` the only place with unsafe code.
//! Only public interfaces of the system.
#![cfg(target_os = "macos")]

mod apps;
mod cages;
mod capture;
mod computer;
mod desk;
mod displays;
mod ffi;
mod input;
mod overlay;
mod permissions;
mod reader;
mod secrets;
mod session;
mod shortcuts;

pub use apps::MacApps;
pub use cages::MacCages;
pub use capture::{MacCapture, jpeg};
pub use computer::MacComputer;
pub use desk::MacDesk;
pub use displays::displays;
pub use input::MacInput;
pub use overlay::MacOverlay;
pub use permissions::MacPermissions;
pub use reader::MacReader;
pub use secrets::Keychain;
pub use session::MacSession;
pub use shortcuts::MacShortcuts;

use objc2_foundation::NSString;

fn text(value: &str) -> objc2::rc::Retained<NSString> {
    NSString::from_str(value)
}
