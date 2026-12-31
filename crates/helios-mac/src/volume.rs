//! How loud this Mac is, by the public interface of CoreAudio. What counts is the device macOS plays on right now.
use helios_core::{ErrorCode, Problem, Result};
use std::ffi::c_void;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(object: u32, address: *const Address, qualifier: u32, data: *const c_void, size: *mut u32, value: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(object: u32, address: *const Address, qualifier: u32, data: *const c_void, size: u32, value: *const c_void) -> i32;
}

const SYSTEM: u32 = 1;
const fn code(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}
const DEFAULT_OUTPUT: Address = Address { selector: code(b"dOut"), scope: code(b"glob"), element: 0 };
/// The one slider of macOS, also for devices that have one for each side.
const VOLUME: Address = Address { selector: code(b"vmvc"), scope: code(b"outp"), element: 0 };
const MUTE: Address = Address { selector: code(b"mute"), scope: code(b"outp"), element: 0 };

/// All three values here are four bytes long.
fn get<T: Copy + Default>(object: u32, address: &Address) -> Result<T> {
    const { assert!(size_of::<T>() == 4) };
    let (mut value, mut size) = (T::default(), 4);
    // SAFETY: the value has room for four bytes, and that is what `size` says.
    let status = unsafe { AudioObjectGetPropertyData(object, address, 0, std::ptr::null(), &raw mut size, (&raw mut value).cast()) };
    if status == 0 && size == 4 { Ok(value) } else { Err(Problem::new(ErrorCode::Unsupported).because(status)) }
}

fn set<T: Copy>(object: u32, address: &Address, value: T) -> Result<()> {
    const { assert!(size_of::<T>() == 4) };
    // SAFETY: the value is four bytes long.
    let status = unsafe { AudioObjectSetPropertyData(object, address, 0, std::ptr::null(), 4, (&raw const value).cast()) };
    if status == 0 { Ok(()) } else { Err(Problem::new(ErrorCode::Unsupported).because(status)) }
}

/// From 0 to 1, and whether it is switched off.
pub(crate) fn volume() -> Result<(f32, bool)> {
    let device: u32 = get(SYSTEM, &DEFAULT_OUTPUT)?;
    Ok((get(device, &VOLUME)?, get::<u32>(device, &MUTE).unwrap_or(0) != 0))
}

pub(crate) fn set_volume(to: f32, is_mute: bool) -> Result<()> {
    let device: u32 = get(SYSTEM, &DEFAULT_OUTPUT)?;
    let muted = set(device, &MUTE, u32::from(is_mute));
    // A device without a switch for it is just turned down.
    set(device, &VOLUME, if is_mute && muted.is_err() { 0.0 } else { to.clamp(0.0, 1.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads: a test must not make anybody's Mac loud.
    #[test]
    fn reads_the_volume_of_this_mac() {
        if let Ok((volume, _)) = volume() {
            assert!((0.0..=1.0).contains(&volume), "{volume}");
        }
    }
}
