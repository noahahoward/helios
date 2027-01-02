//! macOS behind the contract of `helios-platform`. Together with `helios-windows` the only place with unsafe code.
//! Only public interfaces of the system.
#![cfg(target_os = "macos")]

mod apps;
mod cages;
mod caller;
mod camera;
mod capture;
mod changes;
mod computer;
mod desk;
mod diary;
mod displays;
mod feed;
mod ffi;
mod files;
mod film;
mod glow;
mod hear;
mod home;
mod input;
mod listen;
mod marks;
mod overlay;
mod pdf;
mod permissions;
mod reader;
mod secrets;
mod session;
mod shortcuts;
mod sound;
mod speak;
mod surroundings;
mod volume;

pub use apps::{MacApps, show_the_first};
pub use cages::MacCages;
pub use caller::other_end;
pub use camera::MacCamera;
#[cfg(debug_assertions)]
pub use capture::png;
pub use capture::{MacCapture, jpeg, preview};
pub use changes::MacChanges;
pub use computer::MacComputer;
#[cfg(debug_assertions)]
pub use computer::busy;
pub use desk::{MacDesk, leave_login};
pub use diary::MacDiary;
pub use displays::displays;
pub use feed::MacFeed;
pub use files::MacFiles;
pub use film::MacFilms;
pub use hear::MacHears;
pub use input::MacInput;
#[cfg(debug_assertions)]
pub use input::{TRY_SOURCE, press_like_the_user};
pub use listen::MacListener;
#[cfg(debug_assertions)]
pub use marks::marks_picture;
pub use marks::{MacMarks, marks_width};
pub use overlay::MacOverlay;
pub use pdf::MacPdfs;
pub use permissions::permissions;
pub use reader::MacReader;
#[cfg(debug_assertions)]
pub use reader::attributes;
pub use secrets::Keychain;
pub use session::MacSession;
pub use shortcuts::MacShortcuts;
pub use sound::MacSound;
#[cfg(debug_assertions)]
pub use sound::{heard_twice, read_sound};
pub use speak::{MacSpeaker, run_main_loop};
pub use surroundings::{MacSurroundings, languages};

use objc2_foundation::NSString;

fn text(value: &str) -> objc2::rc::Retained<NSString> {
    NSString::from_str(value)
}
