//! Locks programs in before they start. A model file comes from the internet and is read by a large C++ program, so Helios
//! assumes that a bad file can take that program over, and gives it nothing to take: no network, none of the user's files, no
//! other programs, one folder of its own. The programs that download and that talk to an
//! outside server get the network and no files at all.
use crate::ffi::{_CS_DARWIN_USER_CACHE_DIR, RUSAGE_INFO_V4, RUsageInfo, confstr, proc_pid_rusage};
use helios_core::{ErrorCode, Json, Problem, Result};
use helios_platform::{Cage, Cages, Child};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The identifier linked into the engine (Engines/Info.plist). Metal names the folder for compiled shaders after it.
const ENGINE_ID: &str = "io.github.noahahoward.helios.engine";
const LOCK: &str = "/usr/bin/sandbox-exec";

pub struct MacCages {
    /// `helios-guard`, beside Helios itself.
    guard: PathBuf,
}

impl MacCages {
    pub fn new(guard: PathBuf) -> Self {
        Self { guard }
    }
}

struct MacChild {
    child: process::Child,
    /// The locked-in program behind the guard, or the child itself.
    inner: u32,
}

fn quoted(path: &Path) -> String {
    Json::text(path.to_string_lossy()).to_string()
}

/// Without links, because macOS compares real paths. What does not exist yet is resolved as far as it does.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => real(parent).join(name),
        _ => path.into(),
    })
}

/// Only the parent is resolved. Otherwise the program could leave a link in place of its folder, and the next start would open
/// whatever the link points to.
fn own_folder(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => real(parent).join(name),
        _ => path.into(),
    }
}

fn shader_cache() -> PathBuf {
    let mut buffer = [0u8; 1024];
    // SAFETY: the buffer has the length that is named, and macOS ends the text with a zero inside it.
    let length = unsafe { confstr(_CS_DARWIN_USER_CACHE_DIR, buffer.as_mut_ptr().cast(), buffer.len()) };
    let text = String::from_utf8_lossy(&buffer[..length.saturating_sub(1).min(buffer.len())]).into_owned();
    real(Path::new(&text)).join(ENGINE_ID)
}

/// Every place where files of users lie. The home folder is named as well, in case it lies somewhere else.
fn private_places() -> String {
    let home = quoted(&real(&std::env::home_dir().unwrap_or("/Users".into())));
    format!(r#"(subpath {home}) (subpath "/Users") (subpath "/Volumes") (subpath "/private/tmp") (subpath "/private/var/folders")"#)
}

fn engine_rules(program: &Path, readable: &[PathBuf], own: &Path) -> String {
    let (own, cache) = (quoted(&own_folder(own)), quoted(&shader_cache()));
    let (program, private) = (quoted(&real(program)), private_places());
    let files: String = readable.iter().map(|path| format!("(allow file-read-data (literal {}))\n", quoted(&real(path)))).collect();
    format!(
        r#"(version 1)
(allow default)
(deny network*)
(allow network-bind network-inbound (local unix-socket (subpath {own})))
(deny file-write*)
(allow file-write* (subpath {own}) (subpath {cache}))
(deny file-write-unlink (literal {own}) (literal {cache}))
(deny file-write-create (literal {own}))
(allow file-write-data (literal "/dev/null"))
(deny file-write-create (vnode-type SYMLINK))
(deny file-link)
(deny file-clone)
(deny file-read-data {private})
(allow file-read-data (subpath {own}) (subpath {cache}))
(allow file-read-data (literal {program}))
{files}(deny process-fork)
(deny process-exec*)
(allow process-exec* (literal {program}))
(deny lsopen)
(deny appleevent-send)
(deny signal (target others))
(deny mach-lookup)
(allow mach-lookup (global-name "com.apple.MTLCompilerService") (global-name "com.apple.bsd.dirhelper"))
(deny iokit-open*)
(deny iokit-set-properties)
(allow iokit-open-service (iokit-registry-entry-class "IOAccelerator" "IOSurfaceRoot"))
(allow iokit-open-user-client (iokit-connection "IOAccelerator") (iokit-user-client-class "IOSurfaceRootUserClient"))
"#
    )
}

/// The network, but only outwards and only through this door: 443 is the one of encrypted web pages. No files of the user,
/// nothing written, no other programs.
fn online_rules(program: &Path, door: &str) -> String {
    let (program, private) = (quoted(&real(program)), private_places());
    format!(
        r#"(version 1)
(allow default)
(deny network*)
(allow network-outbound (remote tcp "*:{door}") (literal "/private/var/run/mDNSResponder"))
(deny file-write*)
(allow file-write-data (literal "/dev/null"))
(deny file-read-data {private})
(allow file-read-data (literal {program}))
(deny process-fork)
(deny process-exec*)
(allow process-exec* (literal {program}))
(deny lsopen)
(deny appleevent-send)
(deny signal (target others))
(deny iokit-open*)
(deny mach-lookup)
(allow mach-lookup (global-name "com.apple.trustd") (global-name "com.apple.trustd.agent") (global-name "com.apple.SecurityServer")
  (global-name "com.apple.SystemConfiguration.configd") (global-name "com.apple.system.opendirectoryd.libinfo"))
"#
    )
}

/// For programs that unpack and prepare what was downloaded. No network at all, and files only in one folder.
fn build_rules(program: &Path, readable: &[PathBuf], own: &Path) -> String {
    let (program, own, private) = (quoted(&real(program)), quoted(&own_folder(own)), private_places());
    let files: String = readable.iter().map(|path| format!("(allow file-read-data (subpath {}))\n", quoted(&real(path)))).collect();
    format!(
        r#"(version 1)
(allow default)
(deny network*)
(deny file-write*)
(allow file-write* (subpath {own}))
(allow file-write-data (literal "/dev/null"))
(deny file-link)
(deny file-clone)
(deny file-read-data {private})
(allow file-read-data (subpath {own}))
{files}(deny process-fork)
(deny process-exec*)
(allow process-exec* (literal {program}))
(deny lsopen)
(deny appleevent-send)
(deny signal (target others))
(deny iokit-open*)
(deny mach-lookup)
"#
    )
}

/// For the web search: encrypted web pages outwards and the questions which address a name has, but nothing on this computer.
/// It reads its own package and writes one folder, which is empty at every start.
fn search_rules(program: &Path, readable: &[PathBuf], own: &Path) -> String {
    build_rules(program, readable, own)
        + r#"(allow network-outbound (remote tcp "*:443") (remote udp "*:53") (remote tcp "*:53") (literal "/private/var/run/mDNSResponder"))
(deny network-outbound (remote tcp "localhost:443"))
(deny file-write-create (vnode-type SYMLINK))
(allow mach-lookup (global-name "com.apple.SystemConfiguration.configd") (global-name "com.apple.SystemConfiguration.DNSConfiguration")
  (global-name "com.apple.system.opendirectoryd.libinfo"))
"#
}

/// An empty folder for this user only. Whatever was there before is removed, a link without following it.
fn fresh(folder: &Path) -> io::Result<()> {
    match fs::symlink_metadata(folder) {
        Ok(facts) if facts.is_dir() => fs::remove_dir_all(folder)?,
        Ok(_) => fs::remove_file(folder)?,
        Err(_) => {}
    }
    fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

fn beside(own: &Path, ending: &str) -> PathBuf {
    let mut name = own.as_os_str().to_os_string();
    name.push(ending);
    name.into()
}

fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let _ = fs::remove_file(path);
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(text.as_bytes())
}

impl Cages for MacCages {
    fn start(&self, cage: Cage, program: &Path, arguments: &[String], readable: &[PathBuf], own: &Path) -> Result<Box<dyn Child>> {
        let missing = |problem: io::Error| Problem::new(ErrorCode::EngineMissing).because(problem.kind());
        let mut command;
        match cage {
            Cage::Engine => {
                fresh(own).and_then(|()| fs::create_dir(own.join("tmp"))).map_err(missing)?;
                // The rules lie outside the folder, or the engine could replace them.
                let rules = beside(own, ".sb");
                write_private(&rules, &engine_rules(program, readable, own)).map_err(missing)?;
                let log = File::create(beside(own, ".log")).map_err(missing)?;
                command = Command::new(&self.guard);
                command.arg(LOCK).arg("-f").arg(rules).arg(program).args(arguments).stderr(log);
                command.current_dir(own).env_clear().env("HOME", own).env("TMPDIR", own.join("tmp")).env("PATH", "/usr/bin:/bin");
            }
            Cage::Download | Cage::Connect => {
                // A server at home may listen at any door, and macOS cannot be told a single place. Which one it is, and that it
                // may be reached without encryption only at home, is checked by `helios-connect` itself.
                let door = if cage == Cage::Connect { "*" } else { "443" };
                command = Command::new(LOCK);
                command.arg("-p").arg(online_rules(program, door)).arg(program).args(arguments).stderr(Stdio::null());
                command.current_dir("/").env_clear().env("PATH", "/usr/bin:/bin");
            }
            Cage::Build | Cage::Search => {
                let rules = if cage == Cage::Search {
                    fresh(own).and_then(|()| fs::create_dir(own.join("tmp"))).map_err(missing)?;
                    search_rules(program, readable, own)
                } else {
                    build_rules(program, readable, own)
                };
                command = Command::new(LOCK);
                command.arg("-p").arg(rules).arg(program).args(arguments).stderr(Stdio::null());
                command.current_dir(own).env_clear().env("HOME", own).env("TMPDIR", own.join("tmp"));
                command.env("PATH", "/usr/bin:/bin").env("LANG", "en_US.UTF-8");
            }
            Cage::Controller => return Err(Problem::new(ErrorCode::Unsupported)),
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(missing)?;
        let mut inner = child.id();
        if cage == Cage::Engine {
            let mut line = String::new();
            let read = child.stdout.as_mut().map(|output| BufReader::with_capacity(1, output).read_line(&mut line));
            let Some(pid) = read.and_then(|_| line.trim().parse().ok()) else {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Problem::new(ErrorCode::EngineMissing));
            };
            inner = pid;
        }
        Ok(Box::new(MacChild { child, inner }))
    }
}

impl Child for MacChild {
    fn id(&self) -> u32 {
        self.inner
    }
    fn input(&mut self) -> Option<Box<dyn Write + Send>> {
        self.child.stdin.take().map(|input| Box::new(input) as _)
    }
    fn output(&mut self) -> Option<Box<dyn Read + Send>> {
        self.child.stdout.take().map(|output| Box::new(output) as _)
    }
    fn end(&mut self, grace: Duration) {
        drop(self.child.stdin.take()); // the guard ends the engine when this end is closed
        let end = Instant::now() + grace;
        while self.is_running() && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        if self.is_running() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    fn went_well(&mut self) -> bool {
        self.child.wait().is_ok_and(|status| status.success())
    }
    /// What macOS counts for this program, including what it holds on the graphics chip.
    fn memory(&self) -> u64 {
        let mut info = RUsageInfo::default();
        // SAFETY: the structure has the layout of version 4, and macOS fills exactly that.
        let status = unsafe { proc_pid_rusage(self.inner as i32, RUSAGE_INFO_V4, (&raw mut info).cast()) };
        if status == 0 { info.footprint } else { 0 }
    }
}

impl Drop for MacChild {
    fn drop(&mut self) {
        self.end(Duration::from_secs(1));
    }
}
