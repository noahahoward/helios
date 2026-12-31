//! Who is at the other end of a Unix socket: for `helios-mcp`, to know which program wants to use Helios.
//!
//! The other end has to be this same program, running as `helios --mcp`. What asks is whatever started it, and that is told by its
//! code signature, because a file can be given any name. A signature says which program it is, not which script it runs or who
//! holds its pipes.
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
    static kSecCodeInfoFlags: Ref;
    fn SecCodeCopySelf(flags: u32, code: *mut Ref) -> i32;
    fn SecCodeCopyGuestWithAttributes(host: Ref, attributes: Ref, flags: u32, guest: *mut Ref) -> i32;
    fn SecCodeCheckValidity(code: Ref, flags: u32, requirement: Ref) -> i32;
    fn SecCodeCopySigningInformation(code: Ref, flags: u32, information: *mut Ref) -> i32;
    fn SecRequirementCreateWithString(text: Ref, flags: u32, requirement: *mut Ref) -> i32;
}

const SOL_LOCAL: i32 = 0;
const LOCAL_PEERTOKEN: i32 = 6;
const SIGNING_INFORMATION: u32 = 2;
/// The flag of a signature that keeps others from putting their code into the program.
const HARDENED: u32 = 0x1_0000;
const PROC_PIDTBSDINFO: i32 = 3;
/// `struct proc_bsdinfo` has 136 bytes. Counted in numbers of four: the parent is the fifth, the start is in the last four.
const INFO_NUMBERS: usize = 34;
const PARENT: usize = 4;
const STARTED: usize = 30;
const PATH_BYTES: usize = 4096;
/// Programs that do what a script or their words tell them. Without the version behind the name.
const INTERPRETERS: [&str; 36] = [
    "sh",
    "zsh",
    "bash",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "fish",
    "pwsh",
    "env",
    "xargs",
    "nohup",
    "sudo",
    "script",
    "time",
    "arch",
    "make",
    "launchd",
    "node",
    "nodejs",
    "deno",
    "bun",
    "npm",
    "npx",
    "python",
    "uv",
    "uvx",
    "ruby",
    "perl",
    "php",
    "lua",
    "osascript",
    "java",
    "swift",
    "awk",
    "tclsh",
];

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
    is_hardened: bool,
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
        let flags = entry(kSecCodeInfoFlags).and_then(|value| value.downcast_ref::<NSNumber>().map(NSNumber::as_u32));
        Some(Signed {
            hash,
            identifier: text(kSecCodeInfoIdentifier),
            team: text(kSecCodeInfoTeamIdentifier),
            is_hardened: flags.is_some_and(|flags| flags & HARDENED != 0),
        })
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
        let started_by = |pid| info(pid).map(|info| info[PARENT]).and_then(|parent| i32::try_from(parent).ok()).filter(|parent| *parent > 1);
        let parent = started_by(pid);
        let program = parent.and_then(identify);
        // Had it ended meanwhile, another one could have got its number.
        Some(program.filter(|_| started_by(pid) == parent).unwrap_or_else(Program::unknown))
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

fn path_of(pid: i32) -> Option<PathBuf> {
    let mut path = [0u8; PATH_BYTES];
    // SAFETY: the buffer is as large as said.
    let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), PATH_BYTES as u32) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    let path = Path::new(OsStr::from_bytes(path.get(..length)?));
    Some(fs::canonicalize(path).unwrap_or_else(|_| path.into()))
}

/// The program that runs as `pid`.
fn identify(pid: i32) -> Option<Program> {
    let started = info(pid)?[STARTED..].to_vec();
    let path = path_of(pid)?;
    let name = name_of(&path)?;
    // SAFETY: the constant for a process, and its number.
    let code = unsafe { guest(kSecGuestAttributePid, &NSNumber::new_i32(pid)) };
    let signed = code.as_ref().and_then(signed);
    if let (Some(code), Some(Signed { team: Some(team), identifier: Some(identifier), is_hardened: true, .. })) = (&code, &signed)
        && !is_interpreter(&name)
        && !is_in_electron(&path)
        && !is_interpreter(identifier.rsplit('.').next().unwrap_or_default())
        && is_really_of(code, team, identifier)
    {
        return Some(Program { name, path, key: format!("team:{team}:{identifier}"), can_be_always: true });
    }
    // Only this run of it: the number of a process and when it began are never both the same again.
    let hash: String = signed.map(|signed| signed.hash.iter().map(|byte| format!("{byte:02x}")).collect()).unwrap_or_default();
    let started: Vec<_> = started.iter().map(u32::to_string).collect();
    let key = format!("run:{pid}:{}:{hash}:{}", started.join("."), path.display());
    Some(Program { name, path, key, can_be_always: false })
}

fn is_interpreter(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    INTERPRETERS.contains(&name.trim_end_matches(|sign: char| sign.is_ascii_digit() || sign == '.' || sign == '-'))
}

/// An app built on Electron is a JavaScript interpreter under a name of its own, with all its helpers: VS Code runs every
/// extension that way.
fn is_in_electron(program: &Path) -> bool {
    const FRAMEWORK: &str = "Electron Framework.framework";
    program.ancestors().skip(1).any(|folder| folder.join(FRAMEWORK).exists() || folder.join("Contents/Frameworks").join(FRAMEWORK).exists())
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
        process::{Child, Command, Stdio},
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

    #[test]
    fn shells_and_interpreters_are_known_by_name() {
        for name in ["sh", "zsh", "bash", "node", "python3.12", "Python", "ruby", "perl5.34", "osascript", "env"] {
            assert!(is_interpreter(name), "{name}");
        }
        for name in ["claude", "claude-code", "codex", "Terminal"] {
            assert!(!is_interpreter(name), "{name}");
        }
    }

    #[test]
    fn whatever_lies_in_an_electron_app_runs_scripts() {
        let folder = std::env::temp_dir().join(format!("hcall-electron-{}", std::process::id()));
        let helper = folder.join("A.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper");
        let main = folder.join("A.app/Contents/MacOS/A");
        fs::create_dir_all(folder.join("A.app/Contents/Frameworks")).unwrap();
        assert!(!is_in_electron(&main) && !is_in_electron(&helper));
        fs::create_dir(folder.join("A.app/Contents/Frameworks/Electron Framework.framework")).unwrap();
        assert!(is_in_electron(&main) && is_in_electron(&helper));
        assert!(!is_in_electron(&folder.join("claude")));
        fs::remove_dir_all(folder).unwrap();
    }

    /// Both ends are this test, so the one that started it is cargo.
    #[test]
    fn what_started_the_other_end_is_told() {
        let (one, _other) = UnixStream::pair().unwrap();
        let program = other_end(&one).expect("the same program of the same user");
        assert!(program.path.is_absolute() && !program.name.is_empty() && program.key.starts_with("run:"), "{program:?}");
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

    /// A program of macOS has a signature but no team, so only this run of it can be allowed.
    #[test]
    fn without_a_team_a_choice_is_only_for_one_run() {
        let run = || Command::new("/bin/sleep").arg("20").spawn().unwrap();
        let end = |mut child: Child| {
            let _ = (child.kill(), child.wait());
        };
        let first = run();
        let one = identify(first.id() as i32);
        end(first);
        let second = run();
        let two = identify(second.id() as i32);
        end(second);
        let (one, two) = (one.unwrap(), two.unwrap());
        assert_eq!((one.path.as_path(), one.can_be_always), (Path::new("/bin/sleep"), false));
        assert!(one.key != two.key && one.key.ends_with("/bin/sleep"), "{} {}", one.key, two.key);
    }
}
