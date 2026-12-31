//! Who is at the other end of a Unix socket: for `helios-mcp`, to show the user which program wants to use Helios.
use std::{
    ffi::{OsStr, c_void},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, net::UnixStream},
    },
    path::Path,
};

unsafe extern "C" {
    fn getuid() -> u32;
    fn getpeereid(socket: i32, user: *mut u32, group: *mut u32) -> i32;
    fn getsockopt(socket: i32, level: i32, name: i32, value: *mut c_void, length: *mut u32) -> i32;
    fn proc_pidinfo(pid: i32, flavor: i32, argument: u64, buffer: *mut c_void, size: i32) -> i32;
    fn proc_pidpath(pid: i32, buffer: *mut c_void, size: u32) -> i32;
}

const SOL_LOCAL: i32 = 0;
const LOCAL_PEERPID: i32 = 2;
const PROC_PIDTBSDINFO: i32 = 3;
/// `struct proc_bsdinfo` has 136 bytes, and its fifth number is the parent.
const INFO_NUMBERS: usize = 34;
const PARENT: usize = 4;
const PATH_BYTES: usize = 4096;

/// For a socket of another process of this user: the name of the program that started that process, empty if it cannot be told.
/// None for another user. A name is not a proof: any program can carry any name.
pub fn other_end(socket: &UnixStream) -> Option<String> {
    let (mut user, mut group) = (u32::MAX, 0);
    // SAFETY: both places are there to be written to.
    let is_told = unsafe { getpeereid(socket.as_raw_fd(), &raw mut user, &raw mut group) } == 0;
    // SAFETY: only reads a number.
    if !is_told || user != unsafe { getuid() } {
        return None;
    }
    Some(peer(socket).and_then(parent).and_then(name).unwrap_or_default())
}

fn peer(socket: &UnixStream) -> Option<i32> {
    let (mut pid, mut length) = (0i32, size_of::<i32>() as u32);
    // SAFETY: there is room for the number, and its length is said.
    let done = unsafe { getsockopt(socket.as_raw_fd(), SOL_LOCAL, LOCAL_PEERPID, (&raw mut pid).cast(), &raw mut length) };
    (done == 0 && pid > 1).then_some(pid)
}

/// None also if the one that started it is gone, and the system has taken its place.
fn parent(pid: i32) -> Option<i32> {
    let mut info = [0u32; INFO_NUMBERS];
    let size = size_of_val(&info) as i32;
    // SAFETY: the buffer is as large as said.
    let written = unsafe { proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    let parent = i32::try_from(info[PARENT]).ok()?;
    (written == size && parent > 1).then_some(parent)
}

fn name(pid: i32) -> Option<String> {
    let mut path = [0u8; PATH_BYTES];
    // SAFETY: the buffer is as large as said.
    let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), PATH_BYTES as u32) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    name_of(Path::new(OsStr::from_bytes(path.get(..length)?)))
}

/// The file name of the program. Some are installed under their version, as in `claude/versions/2.1.3`: then the folder above
/// names it, so that an update does not make it a new program.
fn name_of(program: &Path) -> Option<String> {
    let is_version = |part: &str| part == "versions" || part.starts_with(|sign: char| sign.is_ascii_digit()) && part.contains('.');
    let name = program.components().rev().filter_map(|part| part.as_os_str().to_str()).find(|part| !is_version(part))?;
    Some(name.chars().filter(|sign| !sign.is_control()).take(60).collect()).filter(|name: &String| name != "/" && !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_keeps_its_name_over_updates() {
        for (path, name) in [
            ("/x/.local/share/claude/versions/2.1.3", "claude"),
            ("/opt/homebrew/bin/codex", "codex"),
            ("/x/extensions/claude-2.1/native-binary/claude", "claude"),
            ("/usr/local/bin/python3.12", "python3.12"),
        ] {
            assert_eq!(name_of(Path::new(path)).as_deref(), Some(name));
        }
    }

    /// Both ends are this test, so the one that started it is cargo.
    #[test]
    fn the_program_that_started_the_other_end_is_named() {
        let (one, _other) = UnixStream::pair().unwrap();
        let named = other_end(&one).expect("the same user");
        assert!(!named.is_empty(), "{named:?}");
    }
}
