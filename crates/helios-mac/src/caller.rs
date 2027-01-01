//! Who is at the other end of a Unix socket: for `helios-mcp`, to know which program wants to use Helios.
//!
//! The other end has to be this same program, running as `helios --mcp`. What asks is whatever started it. **That is not proof**:
//! a program may have put another one in its own place before anybody looked, while something of it still holds the pipes. No
//! public interface of macOS tells what a process was when it started the one we talk to. So "until Helios quits" for a program also covers
//! who can make that program start `helios --mcp` or pose as its starter; whoever may start it as this user can do that anyway.
use crate::ffi::Ref;
use helios_platform::caller::Program;
use objc2::{rc::autoreleasepool, runtime::AnyObject};
use objc2_foundation::{NSData, NSDictionary, NSNumber, NSString};
use std::{
    ffi::{OsStr, c_void},
    fs,
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, net::UnixStream},
    },
    path::{Path, PathBuf},
    ptr,
};

unsafe extern "C" {
    fn getuid() -> u32;
    fn getsockopt(socket: i32, level: i32, name: i32, value: *mut c_void, length: *mut u32) -> i32;
    fn proc_pidinfo(pid: i32, flavor: i32, argument: u64, buffer: *mut c_void, size: i32) -> i32;
    fn proc_pidpath(pid: i32, buffer: *mut c_void, size: u32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: Ref);
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecGuestAttributeAudit: Ref;
    static kSecGuestAttributePid: Ref;
    static kSecCodeInfoIdentifier: Ref;
    static kSecCodeInfoTeamIdentifier: Ref;
    static kSecCodeInfoUnique: Ref;
    fn SecCodeCopySelf(flags: u32, code: *mut Ref) -> i32;
    fn SecCodeCopyGuestWithAttributes(host: Ref, attributes: Ref, flags: u32, guest: *mut Ref) -> i32;
    fn SecCodeCheckValidity(code: Ref, flags: u32, requirement: Ref) -> i32;
    fn SecCodeCopySigningInformation(code: Ref, flags: u32, information: *mut Ref) -> i32;
    fn SecRequirementCreateWithString(text: Ref, flags: u32, requirement: *mut Ref) -> i32;
}

const SOL_LOCAL: i32 = 0;
const LOCAL_PEERTOKEN: i32 = 6;
const SIGNING_INFORMATION: u32 = 2;
const PROC_PIDTBSDINFO: i32 = 3;
/// `struct proc_bsdinfo` has 136 bytes. Counted in numbers of four, the parent is the fifth.
const INFO_NUMBERS: usize = 34;
const PARENT: usize = 4;
const PATH_BYTES: usize = 4096;
/// What macOS has handed over and wants back.
struct Owned(Ref);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: handed over to this one owner, and not null.
        unsafe { CFRelease(self.0) }
    }
}

/// SAFETY: `make` has to write an object that the caller owns, or nothing, when it says 0.
unsafe fn made(make: impl FnOnce(*mut Ref) -> i32) -> Option<Owned> {
    let mut object = ptr::null();
    (make(&raw mut object) == 0 && !object.is_null()).then(|| Owned(object))
}

/// The running code of the process that `value` points out.
///
/// SAFETY: `key` has to be one of the constants for this.
unsafe fn guest(key: Ref, value: &AnyObject) -> Option<Owned> {
    // SAFETY: the constant is a string that lives as long as the program.
    let key = unsafe { &*key.cast::<NSString>() };
    let attributes = NSDictionary::from_slices(&[key], &[value]);
    // SAFETY: the dictionary lives during the call.
    unsafe { made(|code| SecCodeCopyGuestWithAttributes(ptr::null(), ptr::from_ref(&*attributes).cast(), 0, code)) }
}

struct Signed {
    hash: Vec<u8>,
    identifier: Option<String>,
    team: Option<String>,
}

/// None unless the code that runs is still what its signature says.
fn signed(code: &Owned) -> Option<Signed> {
    // SAFETY: a code object, and no requirement.
    if unsafe { SecCodeCheckValidity(code.0, 0, ptr::null()) } != 0 {
        return None;
    }
    // SAFETY: hands over a dictionary.
    let information = unsafe { made(|out| SecCodeCopySigningInformation(code.0, SIGNING_INFORMATION, out)) }?;
    // SAFETY: the same thing to macOS, and it lives as long as `information`.
    let entries = unsafe { &*information.0.cast::<NSDictionary<NSString, AnyObject>>() };
    // SAFETY: the constants are strings that live as long as the program.
    let entry = |key: Ref| entries.objectForKey(unsafe { &*key.cast::<NSString>() });
    let text = |key: Ref| entry(key).and_then(|value| value.downcast_ref::<NSString>().map(ToString::to_string));
    // SAFETY: constants of the Security framework.
    unsafe {
        let hash = entry(kSecCodeInfoUnique)?.downcast_ref::<NSData>()?.to_vec();
        Some(Signed { hash, identifier: text(kSecCodeInfoIdentifier), team: text(kSecCodeInfoTeamIdentifier) })
    }
}

/// Whether Apple has given that team the certificate it is signed with. What a signature says by itself anybody can write.
fn is_really_of(code: &Owned, team: &str, identifier: &str) -> bool {
    let plain = |word: &str| !word.is_empty() && word.chars().all(|sign| sign.is_ascii_alphanumeric() || ".-_".contains(sign));
    if !plain(team) || !plain(identifier) {
        return false;
    }
    let text = NSString::from_str(&format!("anchor apple generic and certificate leaf[subject.OU] = \"{team}\" and identifier \"{identifier}\""));
    // SAFETY: a string that lives during the call, and a requirement is handed over.
    let requirement = unsafe { made(|out| SecRequirementCreateWithString(ptr::from_ref(&*text).cast(), 0, out)) };
    // SAFETY: a code object and a requirement.
    requirement.is_some_and(|requirement| unsafe { SecCodeCheckValidity(code.0, 0, requirement.0) } == 0)
}

/// For a socket whose other end is this program, run by this user: what has started it. None for anybody else.
pub fn other_end(socket: &UnixStream) -> Option<Program> {
    let token = token(socket)?;
    // An audit token holds the user second and the process sixth.
    let (user, pid) = (token[1], i32::try_from(token[5]).ok()?);
    // SAFETY: only reads a number.
    if user != unsafe { getuid() } {
        return None;
    }
    autoreleasepool(|_| {
        let bytes: Vec<u8> = token.iter().flat_map(|number| number.to_ne_bytes()).collect();
        // SAFETY: the constant for an audit token, and one as data.
        let peer = unsafe { guest(kSecGuestAttributeAudit, &NSData::with_bytes(&bytes)) }?;
        // SAFETY: hands over a code object.
        let own = unsafe { made(|code| SecCodeCopySelf(0, code)) }?;
        if signed(&peer)?.hash != signed(&own)?.hash {
            return None;
        }
        let parent = info(pid).and_then(|info| i32::try_from(info[PARENT]).ok()).filter(|parent| *parent > 1);
        Some(parent.and_then(identify).unwrap_or_else(Program::unknown))
    })
}

fn token(socket: &UnixStream) -> Option<[u32; 8]> {
    let mut token = [0u32; 8];
    let mut length = size_of_val(&token) as u32;
    // SAFETY: there is room for the token, and its length is said.
    let done = unsafe { getsockopt(socket.as_raw_fd(), SOL_LOCAL, LOCAL_PEERTOKEN, token.as_mut_ptr().cast(), &raw mut length) };
    (done == 0 && length as usize == size_of_val(&token)).then_some(token)
}

fn info(pid: i32) -> Option<[u32; INFO_NUMBERS]> {
    let mut info = [0u32; INFO_NUMBERS];
    let size = size_of_val(&info) as i32;
    // SAFETY: the buffer is as large as said.
    let written = unsafe { proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    (written == size).then_some(info)
}

pub(crate) fn path_of(pid: i32) -> Option<PathBuf> {
    let mut path = [0u8; PATH_BYTES];
    // SAFETY: the buffer is as large as said.
    let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), PATH_BYTES as u32) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    let path = Path::new(OsStr::from_bytes(path.get(..length)?));
    Some(fs::canonicalize(path).unwrap_or_else(|_| path.into()))
}

/// The program that runs as `pid`.
fn identify(pid: i32) -> Option<Program> {
    let path = path_of(pid)?;
    let name = name_of(&path)?;
    // SAFETY: the constant for a process, and its number.
    let code = unsafe { guest(kSecGuestAttributePid, &NSNumber::new_i32(pid)) };
    let signed = code.as_ref().and_then(signed);
    let identifier = signed.as_ref().and_then(|signed| signed.identifier.clone());
    let signature = signed.and_then(|Signed { team, identifier, .. }| {
        let (team, identifier) = (team?, identifier?);
        is_really_of(code.as_ref()?, &team, &identifier).then(|| format!("{team}:{identifier}"))
    });
    Some(Program { name, path, signature, identifier })
}

/// The file name of the program. Some are installed under their version, as in `claude/versions/2.1.3`: then the folder above
/// names it.
fn name_of(program: &Path) -> Option<String> {
    let is_version = |part: &str| part == "versions" || part.starts_with(|sign: char| sign.is_ascii_digit()) && part.contains('.');
    let name = program.components().rev().filter_map(|part| part.as_os_str().to_str()).find(|part| !is_version(part))?;
    Some(name.chars().filter(|sign| !sign.is_control()).take(60).collect()).filter(|name: &String| name != "/" && !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::net::UnixListener,
        process::{Command, Stdio},
    };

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
    fn what_started_the_other_end_is_told() {
        let (one, _other) = UnixStream::pair().unwrap();
        let program = other_end(&one).expect("the same program of the same user");
        assert!(program.path.is_absolute() && !program.name.is_empty() && program.signature.is_none(), "{program:?}");
    }

    #[test]
    fn another_program_at_the_other_end_is_not_let_in() {
        let folder = std::env::temp_dir().join(format!("hcall-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let listener = UnixListener::bind(folder.join("s")).unwrap();
        let mut other = Command::new("/usr/bin/nc").arg("-U").arg(folder.join("s")).stdin(Stdio::piped()).spawn().unwrap();
        let (socket, _) = listener.accept().unwrap();
        let told = other_end(&socket);
        let _ = (other.kill(), other.wait(), fs::remove_dir_all(folder));
        assert_eq!(told, None);
    }

    /// A program of macOS has a signature but no team, so it counts as one of those without.
    #[test]
    fn only_a_team_makes_a_signature() {
        let mut other = Command::new("/bin/sleep").arg("20").spawn().unwrap();
        let program = identify(other.id() as i32);
        let _ = (other.kill(), other.wait());
        let program = program.unwrap();
        assert_eq!((program.path.as_path(), program.signature.as_deref()), (Path::new("/bin/sleep"), None));
        assert_eq!((program.identifier.as_deref(), program.lasting()), (Some("com.apple.sleep"), None));
        assert_eq!(program.shown(), "not signed by a known developer; says it is \"sleep\", at \"/bin/sleep\"; its code is called \"com.apple.sleep\"");
    }
}
