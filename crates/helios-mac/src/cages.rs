//! Locks programs in before they start. A model file comes from the internet and is read by a large C++ program, so Helios
//! assumes that a bad file can take that program over, and gives it nothing to take: no network, none of the user's files, no
//! other programs, one folder of its own. The programs that download and that talk to an
//! outside server get the network and no files at all.
//!
//! The browser is the one exception. Browsers of the Chromium kind lock every page into a cage of their own, and macOS does not
//! allow a cage inside a cage: started behind `sandbox-exec` their pages crash at once ("sandbox initialization failed", tried
//! with Brave 159 and rules that allow everything). Switching off their cages to get ours would be the worse trade. So the
//! browser runs as the user started it, and what Helios adds is this: an empty profile that is not the user's, no port, no
//! access to the keychain, and a guard that ends it and removes the profile whatever happens to Helios.
use crate::ffi::{_CS_DARWIN_USER_CACHE_DIR, F_DUPFD_CLOEXEC, RUSAGE_INFO_V4, RUsageInfo, confstr, dup2, fcntl, proc_pid_rusage};
use helios_core::{ErrorCode, Json, Problem, Result};
use helios_platform::{Cage, Cages, Child};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, PipeReader, PipeWriter, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd, RawFd},
        unix::{
            fs::{DirBuilderExt, OpenOptionsExt},
            process::CommandExt,
        },
    },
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
    /// Where macOS keeps the caches of this user. The engine's folder for compiled shaders lies in it.
    caches: PathBuf,
}

impl MacCages {
    pub fn new(guard: PathBuf) -> Self {
        Self { guard, caches: user_caches() }
    }

    /// For tests, which must not touch the shaders the real engine has compiled.
    #[doc(hidden)]
    pub fn with_caches_in(guard: PathBuf, caches: PathBuf) -> Self {
        Self { guard, caches }
    }
}

struct MacChild {
    child: process::Child,
    /// The locked-in program behind the guard, or the child itself.
    inner: u32,
    /// Only for the browser: its pipe and its folder.
    pipe: (Option<PipeWriter>, Option<PipeReader>),
    folder: Option<PathBuf>,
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

fn user_caches() -> PathBuf {
    let mut buffer = [0u8; 1024];
    // SAFETY: the buffer has the length that is named, and macOS ends the text with a zero inside it.
    let length = unsafe { confstr(_CS_DARWIN_USER_CACHE_DIR, buffer.as_mut_ptr().cast(), buffer.len()) };
    let text = String::from_utf8_lossy(&buffer[..length.saturating_sub(1).min(buffer.len())]).into_owned();
    text.into()
}

/// Every place where files of users lie. The home folder is named as well, in case it lies somewhere else.
fn private_places() -> String {
    let home = quoted(&real(&std::env::home_dir().unwrap_or("/Users".into())));
    format!(r#"(subpath {home}) (subpath "/Users") (subpath "/Volumes") (subpath "/private/tmp") (subpath "/private/var/folders")"#)
}

fn engine_rules(program: &Path, readable: &[PathBuf], own: &Path, caches: &Path) -> String {
    // Like the own folder: a link in place of the cache is not followed.
    let (own, cache) = (quoted(&own_folder(own)), quoted(&own_folder(&caches.join(ENGINE_ID))));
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

/// For a script a model wrote. It gets its input and output, and what every program needs to start.
fn controller_rules(program: &Path) -> String {
    let (program, private) = (quoted(&real(program)), private_places());
    format!(
        r#"(version 1)
(allow default)
(deny network*)
(deny file-write*)
(allow file-write-data (literal "/dev/null"))
(deny file-link)
(deny file-clone)
(deny file-read-data {private} (subpath "/private/etc") (subpath "/private/var") (subpath "/Library") (subpath "/Applications"))
(allow file-read-data (literal {program}))
(deny process-fork)
(deny process-exec*)
(allow process-exec* (literal {program}))
(deny lsopen)
(deny appleevent-send)
(deny signal (target others))
(deny ipc-posix*)
(deny iokit-open*)
(deny mach-lookup)
"#
    )
}

/// All the browser is told. The profile and the pipe are ours; whoever starts it may only choose how the window looks.
fn browser_words(own: &Path, extra: &[String]) -> Option<Vec<String>> {
    const MAY_BE_CHOSEN: [&str; 3] = ["--window-size=", "--window-position=", "--headless=new"];
    let is_fine = |word: &String| MAY_BE_CHOSEN.iter().any(|start| word.starts_with(start)) && !word.contains(char::is_whitespace);
    let folder = |name: &str, folder: &str| format!("--{name}={}", own.join(folder).display());
    let ours = "--remote-debugging-pipe --no-startup-window --no-first-run --no-default-browser-check --use-mock-keychain --password-store=basic \
                --disable-extensions --disable-sync --disable-background-networking --disable-component-update --disable-breakpad \
                --disable-backgrounding-occluded-windows --disable-renderer-backgrounding --disable-background-timer-throttling";
    // Without a folder of its own the cache would go to the user's caches.
    let folders = [folder("user-data-dir", "profile"), folder("disk-cache-dir", "cache")];
    extra.iter().all(is_fine).then(|| ours.split_whitespace().map(String::from).chain(folders).chain(extra.iter().cloned()).collect())
}

/// How often a guard is started that macOS has killed before it said a word.
const TRIES: u32 = 3;

/// Where a Chromium browser expects its private pipe: it reads at 3 and writes at 4.
fn at_three_and_four(command: &mut Command, reads: OwnedFd, writes: OwnedFd) {
    // SAFETY: between fork and exec only fcntl and dup2 are called, which are allowed there. Both ends belong to this closure and
    // stay open until then. They are moved out of the way first, in case one of them is 3 or 4 itself.
    unsafe {
        command.pre_exec(move || {
            let away = |end: &OwnedFd| Some(fcntl(end.as_raw_fd(), F_DUPFD_CLOEXEC, 10)).filter(|end| *end >= 0).ok_or_else(io::Error::last_os_error);
            let put = |end: RawFd, at: RawFd| if dup2(end, at) == at { Ok(()) } else { Err(io::Error::last_os_error()) };
            let (reads, writes) = (away(&reads)?, away(&writes)?);
            put(reads, 3)?;
            put(writes, 4)
        });
    }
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
        let (mut pipe, mut folder) = ((None, None), None);
        match cage {
            Cage::Engine => {
                fresh(own).and_then(|()| fs::create_dir(own.join("tmp"))).map_err(missing)?;
                // The rules lie outside the folder, or the engine could replace them.
                let rules = beside(own, ".sb");
                write_private(&rules, &engine_rules(program, readable, own, &self.caches)).map_err(missing)?;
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
            Cage::Controller => {
                command = Command::new(LOCK);
                command.arg("-p").arg(controller_rules(program)).arg(program).args(arguments).stderr(Stdio::null());
                command.current_dir("/").env_clear();
            }
            Cage::Browser => {
                let failed = |problem: io::Error| Problem::new(ErrorCode::AppDidNotOpen).because(problem.kind());
                let words = browser_words(own, arguments).ok_or_else(|| Problem::new(ErrorCode::BlockedByRule).because("a word for the browser"))?;
                fresh(own).map_err(failed)?;
                let ((its_input, input), (output, its_output)) = (io::pipe().map_err(failed)?, io::pipe().map_err(failed)?);
                command = Command::new(&self.guard);
                command.arg("--remove").arg(own).arg(program).args(words).stderr(Stdio::null()).current_dir("/");
                at_three_and_four(&mut command, its_input.into(), its_output.into());
                pipe = (Some(input), Some(output));
                folder = Some(own.to_path_buf());
            }
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut tries = 0;
        let (child, inner) = loop {
            tries += 1;
            let mut child = command.spawn().map_err(missing)?;
            if !matches!(cage, Cage::Engine | Cage::Browser) {
                let id = child.id();
                break (child, id);
            }
            // The guard says first which number the program has.
            let mut line = String::new();
            let read = child.stdout.as_mut().map(|output| BufReader::with_capacity(1, output).read_line(&mut line));
            if let Some(pid) = read.and_then(|_| line.trim().parse().ok()) {
                break (child, pid);
            }
            let _ = child.kill();
            let was_killed = child.wait().is_ok_and(|status| status.code().is_none());
            // macOS kills a new process before it has run at all if another thread is using the notifications of the system for the
            // first time in that very moment (`_notify_fork_child`). Nothing has happened then, so it is tried again.
            if !(line.is_empty() && was_killed && tries < TRIES) {
                return Err(Problem::new(ErrorCode::EngineMissing));
            }
        };
        drop(command); // and with it the browser's ends of the pipe
        Ok(Box::new(MacChild { child, inner, pipe, folder }))
    }
}

impl Child for MacChild {
    fn id(&self) -> u32 {
        self.inner
    }
    fn input(&mut self) -> Option<Box<dyn Write + Send>> {
        if self.folder.is_some() {
            return self.pipe.0.take().map(|input| Box::new(input) as _);
        }
        self.child.stdin.take().map(|input| Box::new(input) as _)
    }
    fn output(&mut self) -> Option<Box<dyn Read + Send>> {
        if self.folder.is_some() {
            return self.pipe.1.take().map(|output| Box::new(output) as _);
        }
        self.child.stdout.take().map(|output| Box::new(output) as _)
    }
    fn end(&mut self, grace: Duration) {
        self.pipe = (None, None);
        drop(self.child.stdin.take()); // the guard ends the engine when this end is closed
        // The guard needs a moment more to remove the profile.
        let end = Instant::now() + if self.folder.is_some() { grace.max(Duration::from_secs(3)) } else { grace };
        while self.is_running() && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        if self.is_running() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        if let Some(folder) = &self.folder {
            let _ = fs::remove_dir_all(folder);
        }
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
