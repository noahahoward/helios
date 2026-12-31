//! How loud this Mac is, and which microphone is good for the ears, by the public interface of CoreAudio.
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
    fn AudioObjectGetPropertyDataSize(object: u32, address: *const Address, qualifier: u32, data: *const c_void, size: *mut u32) -> i32;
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

const DEFAULT_INPUT: Address = Address { selector: code(b"dIn "), scope: code(b"glob"), element: 0 };
const DEVICES: Address = Address { selector: code(b"dev#"), scope: code(b"glob"), element: 0 };
/// How a device is connected.
const TRANSPORT: Address = Address { selector: code(b"tran"), scope: code(b"glob"), element: 0 };
const HEARS_WITH: Address = Address { selector: code(b"stm#"), scope: code(b"inpt"), element: 0 };
const BUILT_IN: u32 = code(b"bltn");
const BLUETOOTH: [u32; 2] = [code(b"blue"), code(b"blea")];

/// All single values here are four bytes long.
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

/// Bytes this property has. 0 also if there is none.
fn length(object: u32, address: &Address) -> u32 {
    let mut size = 0;
    // SAFETY: only `size` is written.
    let status = unsafe { AudioObjectGetPropertyDataSize(object, address, 0, std::ptr::null(), &raw mut size) };
    if status == 0 { size } else { 0 }
}

fn devices() -> Vec<u32> {
    let mut size = length(SYSTEM, &DEVICES);
    let mut all = vec![0u32; size as usize / 4];
    // SAFETY: the list has room for `size` bytes.
    let status = unsafe { AudioObjectGetPropertyData(SYSTEM, &DEVICES, 0, std::ptr::null(), &raw mut size, all.as_mut_ptr().cast()) };
    all.truncate(if status == 0 { size as usize / 4 } else { 0 });
    all
}

/// Which microphone to take instead of the usual one. As soon as somebody listens through Bluetooth headphones, everything that
/// plays in them sounds like a telephone. The microphone of the Mac spares them that.
fn instead_of(usual: u32, all: &[u32], transport: impl Fn(u32) -> u32, hears: impl Fn(u32) -> bool) -> Option<u32> {
    if !BLUETOOTH.contains(&transport(usual)) {
        return None;
    }
    all.iter().copied().find(|device| transport(*device) == BUILT_IN && hears(*device))
}

/// None: the one macOS uses is fine, or there is no other.
pub(crate) fn better_microphone() -> Option<u32> {
    let usual = get(SYSTEM, &DEFAULT_INPUT).ok()?;
    instead_of(usual, &devices(), |device| get(device, &TRANSPORT).unwrap_or(0), |device| length(device, &HEARS_WITH) > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spares_bluetooth_headphones_their_microphone() {
        let transport = |device| match device {
            1 => BUILT_IN, // the loudspeaker
            2 => BUILT_IN, // the microphone
            3 => code(b"blue"),
            _ => code(b"usb "),
        };
        let hears = |device| device != 1;
        assert_eq!(instead_of(3, &[1, 2, 3, 4], transport, hears), Some(2));
        assert_eq!(instead_of(4, &[1, 2, 3, 4], transport, hears), None, "somebody has chosen that one");
        assert_eq!(instead_of(3, &[1, 3], transport, hears), None, "a Mac without a microphone");
        assert!(devices().len() < 100);
    }

    /// Only reads: a test must not make anybody's Mac loud.
    #[test]
    fn reads_the_volume_of_this_mac() {
        if let Ok((volume, _)) = volume() {
            assert!((0.0..=1.0).contains(&volume), "{volume}");
        }
    }
}
