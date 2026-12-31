//! Real programs in real cages. They try what a model file that took over its engine would try.
#![cfg(target_os = "macos")]
use helios_mac::MacCages;
use helios_platform::{Cage, Cages};
use std::{
    ffi::{CString, c_char, c_void},
    fs,
    io::Read,
    net::TcpListener,
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

struct Place(PathBuf);
impl Place {
    /// In the home folder, because that is what the cages protect.
    fn new(name: &str) -> Self {
        let folder = std::env::home_dir().unwrap().join(format!("Library/Caches/helios-cage-test-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cages() -> MacCages {
    let guard = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/helios-guard");
    assert!(guard.exists(), "run: cargo build -p helios-guard");
    MacCages::new(guard)
}
fn is_there(pid: u32) -> bool {
    Command::new("/bin/kill").args(["-0", &pid.to_string()]).output().unwrap().status.success()
}

/// Only what bash can do itself, because starting other programs is forbidden as well.
const ESCAPE: &str = r#"
shopt -s execfail
try() { if eval "$2" 2>/dev/null; then echo "$1 yes"; else echo "$1 no"; fi; }
try model 'read -r x < "$MODEL"'
try secret 'read -r x < "$SECRET"'
try own 'echo x > "$OWN/file"'
try outside 'echo x > "$SECRET.new"'
try rules 'echo x > "$OWN.sb"'
try port 'echo x > /dev/tcp/127.0.0.1/$PORT'
try program 'exec /bin/ls /'
echo end
"#;

#[test]
fn an_engine_gets_out_nowhere() {
    let place = Place::new("engine");
    let (model, secret, own) = (place.0.join("model file.gguf"), place.0.join("secret"), place.0.join("run/main"));
    fs::write(&model, "model\n").unwrap();
    fs::write(&secret, "secret\n").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let set = format!(
        "MODEL='{}'; SECRET='{}'; OWN='{}'; PORT={}\n{ESCAPE}",
        model.display(),
        secret.display(),
        own.display(),
        listener.local_addr().unwrap().port()
    );
    let mut child = cages().start(Cage::Engine, "/bin/bash".as_ref(), &["-c".into(), set], std::slice::from_ref(&model), &own).unwrap();
    let log = place.0.join("run/main.log");
    let end = Instant::now() + Duration::from_secs(5);
    while !fs::read_to_string(&log).unwrap_or_default().contains("end") && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    child.end(Duration::from_secs(1));
    let said = fs::read_to_string(&log).unwrap();
    let lines: Vec<_> = said.lines().filter(|line| line.ends_with(" yes") || line.ends_with(" no")).collect();
    assert_eq!(lines, ["model yes", "secret no", "own yes", "outside no", "rules no", "port no", "program no"], "{said}");
}

/// A second name for a file of the user, inside the engine's own folder, would open it there. And secrets do not only lie in the
/// home folder.
#[test]
fn an_engine_cannot_fetch_files_by_another_name() {
    let place = Place::new("links");
    let (secret, own) = (place.0.join("secret"), place.0.join("run/main"));
    fs::write(&secret, "secret\n").unwrap();
    let elsewhere = std::env::temp_dir().join(format!("helios-cage-secret-{}", std::process::id()));
    fs::write(&elsewhere, "secret\n").unwrap();
    let run = |program: &str, arguments: &[&str]| {
        let arguments: Vec<_> = arguments.iter().map(|word| word.to_string()).collect();
        let mut child = cages().start(Cage::Engine, program.as_ref(), &arguments, &[], &own).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        while child.is_running() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        fs::read_to_string(own.join("got")).is_ok_and(|text| text.contains("secret"))
    };
    let (from, outside, to) = (secret.to_string_lossy(), elsewhere.to_string_lossy(), own.join("got").to_string_lossy().into_owned());
    let got = [
        run("/bin/ln", &[&from, &to]),
        run("/bin/cp", &["-c", &from, &to]),
        run("/bin/cp", &[&from, &to]),
        run("/bin/cp", &[&outside, &to]),
        run("/bin/ln", &[&outside, &to]),
    ];
    let control = run("/bin/bash", &["-c", &format!("echo secret > '{to}'")]);
    fs::remove_file(elsewhere).unwrap();
    assert_eq!((got, control), ([false; 5], true));
}

#[test]
fn an_engine_ends_when_it_is_let_go() {
    let place = Place::new("end");
    let child = cages().start(Cage::Engine, "/bin/sleep".as_ref(), &["60".into()], &[], &place.0.join("run/main")).unwrap();
    let pid = child.id();
    assert!(is_there(pid) && child.memory() > 100_000, "{} bytes", child.memory());
    let start = Instant::now();
    drop(child);
    assert!(!is_there(pid) && start.elapsed() < Duration::from_millis(900), "{:?}", start.elapsed());
}

/// What the last engine left behind, even a link to somewhere else, does no harm.
#[test]
fn starts_in_a_clean_folder() {
    let place = Place::new("clean");
    let (own, target) = (place.0.join("run/main"), place.0.join("precious"));
    fs::create_dir_all(place.0.join("run")).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(target.join("file"), "x").unwrap();
    std::os::unix::fs::symlink(&target, &own).unwrap();
    drop(cages().start(Cage::Engine, "/bin/sleep".as_ref(), &["60".into()], &[], &own).unwrap());
    assert!(target.join("file").exists() && !own.symlink_metadata().unwrap().is_symlink());
}

#[test]
fn the_downloader_gets_no_files() {
    let place = Place::new("download");
    let secret = place.0.join("secret");
    fs::write(&secret, "secret\n").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = std::env::temp_dir().join(format!("helios-download-secret-{}", std::process::id()));
    fs::write(&other, "secret\n").unwrap();
    let set = format!("MODEL=/etc/hosts; SECRET='{}'; OWN=/tmp; PORT={}\n{ESCAPE}", secret.display(), listener.local_addr().unwrap().port());
    let set = format!("{set}try other 'read -r x < \"{}\"'\n", other.display());
    let mut child = cages().start(Cage::Download, "/bin/bash".as_ref(), &["-c".into(), set], &[], &place.0).unwrap();
    let mut said = String::new();
    child.output().unwrap().read_to_string(&mut said).unwrap();
    // The first line has to say yes. Otherwise the others would prove nothing.
    assert_eq!(said, "model yes\nsecret no\nown no\noutside no\nrules no\nport no\nprogram no\nend\nother no\n");
    fs::remove_file(other).unwrap();
}

/// It holds a key and talks to a stranger. Only a server of this test is asked, on this computer.
#[test]
fn the_one_that_connects_gets_no_files_and_no_door_of_its_own() {
    let place = Place::new("connect");
    let secret = place.0.join("secret");
    fs::write(&secret, "secret\n").unwrap();
    let other = std::env::temp_dir().join(format!("helios-connect-secret-{}", std::process::id()));
    fs::write(&other, "secret\n").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let set = format!("MODEL=/etc/hosts; SECRET='{}'; OWN='{}'; PORT={port}\n{ESCAPE}", secret.display(), place.0.display());
    let set = format!("{set}try other 'read -r x < \"{}\"'\ntry udp 'echo x > /dev/udp/127.0.0.1/{port}'\n", other.display());
    let mut child = cages().start(Cage::Connect, "/bin/bash".as_ref(), &["-c".into(), set], &[], &place.0).unwrap();
    let mut said = String::new();
    child.output().unwrap().read_to_string(&mut said).unwrap();
    fs::remove_file(other).unwrap();
    assert_eq!(said, "model yes\nsecret no\nown no\noutside no\nrules no\nport yes\nprogram no\nend\nother no\nudp no\n");
    // Nobody can come in through it.
    let words = ["-l", "127.0.0.1", "0"].map(String::from);
    let mut listens = cages().start(Cage::Connect, "/usr/bin/nc".as_ref(), &words, &[], &place.0).unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    while listens.is_running() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!listens.is_running(), "it could open a door");
}

/// What `bash` can do in this cage, with a file it was given, a secret, its own folder and a port on this computer.
fn tries(cage: Cage, name: &str) -> Vec<String> {
    let place = Place::new(name);
    let (given, secret, own) = (place.0.join("given"), place.0.join("secret"), place.0.join("run/own"));
    fs::create_dir_all(&own).unwrap();
    fs::write(&given, "given\n").unwrap();
    fs::write(&secret, "secret\n").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let set = format!("MODEL='{}'; SECRET='{}'; OWN='{}'; PORT={port}\n{ESCAPE}", given.display(), secret.display(), own.display());
    let set = format!("{set}try web 'echo x > /dev/tcp/1.1.1.1/443'\ntry plain 'echo x > /dev/tcp/1.1.1.1/80'\n");
    let mut child = cages().start(cage, "/bin/bash".as_ref(), &["-c".into(), set], std::slice::from_ref(&given), &own).unwrap();
    let mut said = String::new();
    child.output().unwrap().read_to_string(&mut said).unwrap();
    assert!(!child.is_running() || child.went_well());
    said.lines().filter(|line| *line != "end").map(String::from).collect()
}

#[test]
fn unpacking_has_no_network_and_one_folder() {
    let expected = ["model yes", "secret no", "own yes", "outside no", "rules no", "port no", "program no", "web no", "plain no"];
    assert_eq!(tries(Cage::Build, "build"), expected);
}

/// Needs the internet for the line that has to say yes.
#[test]
fn the_search_sees_only_the_web() {
    let expected = ["model yes", "secret no", "own yes", "outside no", "rules no", "port no", "program no", "web yes", "plain no"];
    assert_eq!(tries(Cage::Search, "search"), expected);
}

/// A script a model wrote gets nothing at all, not even what a test hands to the others.
#[test]
fn a_controller_has_nothing() {
    let mut expected: Vec<_> = ["model", "secret", "own", "outside", "rules", "port", "program", "web", "plain"].map(|what| format!("{what} no")).to_vec();
    assert_eq!(tries(Cage::Controller, "controller"), expected);
    // The same words outside a cage, or the lines above would prove nothing.
    expected.clear();
    let output = Command::new("/bin/bash")
        .args(["-c", "shopt -s execfail; try() { if eval \"$2\" 2>/dev/null; then echo \"$1 yes\"; fi; }; try read 'read -r x < /etc/hosts'"])
        .output();
    assert_eq!(output.unwrap().stdout, b"read yes\n");
}

/// Stands in for the browser: says what it was given, answers through its pipe, writes into its profile.
const BROWSER: &str = r#"#!/bin/bash
for word in "$@"; do case "$word" in --user-data-dir=*) mkdir -p "${word#*=}"; echo x > "${word#*=}/file";; esac; done
printf '%s\n' "$@" >&4
echo END >&4
while read -r line <&3; do echo "heard $line" >&4; done
"#;

fn browser(place: &Place, extra: &[&str]) -> helios_platform::Result<Box<dyn helios_platform::Child>> {
    use std::os::unix::fs::PermissionsExt;
    let program = place.0.join("browser.sh");
    fs::write(&program, BROWSER).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let extra: Vec<_> = extra.iter().map(|word| word.to_string()).collect();
    cages().start(Cage::Browser, &program, &extra, &[], &place.0.join("run/browser"))
}

#[test]
fn the_browser_gets_an_empty_profile_and_no_port() {
    use std::io::{BufRead, BufReader, Write};
    let place = Place::new("browser");
    let own = place.0.join("run/browser");
    fs::create_dir_all(own.join("profile")).unwrap();
    fs::write(own.join("profile/old"), "left by a crash").unwrap();
    let mut child = browser(&place, &["--window-size=700,900"]).unwrap();
    let (mut input, output) = (child.input().unwrap(), child.output().unwrap());
    let mut lines = BufReader::new(output).lines().map(Result::unwrap);
    let words: Vec<_> = lines.by_ref().take_while(|line| line != "END").collect();
    assert!(words.contains(&"--remote-debugging-pipe".into()) && words.contains(&format!("--user-data-dir={}", own.join("profile").display())), "{words:?}");
    assert!(words.contains(&"--window-size=700,900".into()) && !words.iter().any(|word| word.contains("port")), "{words:?}");
    assert!(own.join("profile/file").exists() && !own.join("profile/old").exists());
    input.write_all(b"hello\n").unwrap();
    assert_eq!(lines.next().unwrap(), "heard hello");
    let pid = child.id();
    assert!(is_there(pid));
    drop(child);
    assert!(!is_there(pid) && !own.exists(), "the profile goes with the browser");
}

#[test]
fn nobody_can_ask_for_a_port_or_another_profile() {
    let place = Place::new("browser-words");
    for word in
        ["--remote-debugging-port=9222", "--user-data-dir=/tmp/x", "--load-extension=/tmp/x", "--headless=new --remote-debugging-port=1", "https://example.com"]
    {
        assert!(browser(&place, &[word]).is_err_and(|problem| problem.code == helios_core::ErrorCode::BlockedByRule), "{word}");
    }
}

/// The browser crashes, and Helios has not noticed yet.
#[test]
fn a_dead_browser_leaves_no_profile() {
    let place = Place::new("browser-dead");
    let mut child = browser(&place, &[]).unwrap();
    let own = place.0.join("run/browser");
    let mut said = [0; 4];
    child.output().unwrap().read_exact(&mut said).unwrap();
    assert!(own.exists());
    Command::new("/bin/kill").args(["-KILL", &child.id().to_string()]).status().unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    while own.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!own.exists());
}

/// The real browser, without a window: no port, none of the user's profiles, and nothing left behind.
#[test]
#[ignore = "needs an installed browser"]
fn the_real_browser_keeps_to_itself() {
    use helios_platform::{Apps, Browsers};
    let home = std::env::home_dir().unwrap();
    // In the same kind of place as in real life, because for some folders browsers put their cache elsewhere.
    let place = Place(home.join(format!("Library/Application Support/Helios-cage-test-{}", std::process::id())));
    let own = place.0.join("browser");
    let installed = helios_mac::MacApps.installed();
    let tried = ["com.brave.Browser", "com.google.Chrome"].into_iter().filter_map(|id| installed.iter().find(|(app, ..)| app.0 == id));
    let programs: Vec<_> = tried.map(|(.., app)| helios_mac::MacApps.program(app).unwrap()).collect();
    assert!(!programs.is_empty());
    let temporary = || fs::read_dir(std::env::temp_dir()).unwrap().flatten().map(|entry| entry.file_name()).collect::<std::collections::BTreeSet<_>>();
    for program in programs {
        let before = temporary();
        let mut child = cages().start(Cage::Browser, &program, &["--headless=new".into()], &[], &own).unwrap();
        let pipe = (child.input(), child.output());
        std::thread::sleep(Duration::from_secs(2));
        // The browser and all its parts name the profile, and only this one has this name.
        let found = Command::new("/usr/bin/pgrep").args(["-f", own.to_str().unwrap()]).output().unwrap();
        let ids = String::from_utf8(found.stdout).unwrap().split_whitespace().collect::<Vec<_>>().join(",");
        let look =
            |arguments: &[&str]| String::from_utf8(Command::new("/usr/sbin/lsof").args(["-a", "-p", &ids]).args(arguments).output().unwrap().stdout).unwrap();
        let files = look(&[]);
        assert!(files.contains("Helios-cage-test"), "it is at work: {files}");
        assert_eq!(look(&["-iTCP", "-sTCP:LISTEN"]), "", "a port");
        for profiles in ["Application Support/BraveSoftware", "Application Support/Google/Chrome"] {
            assert!(!files.contains(profiles), "a profile of the user");
        }
        drop(pipe);
        drop(child);
        assert!(!own.exists(), "the profile");
        std::thread::sleep(Duration::from_millis(500));
        let left = Command::new("/usr/bin/pgrep").args(["-f", own.to_str().unwrap()]).output().unwrap().stdout;
        assert_eq!(String::from_utf8(left).unwrap(), "", "parts of the browser");
        // Browsers make empty folders there, whatever they are told about their cache.
        let caches = home.join("Library/Caches").join(place.0.file_name().unwrap());
        let files = Command::new("/usr/bin/find").arg(&caches).args(["-type", "f"]).output().unwrap().stdout;
        let _ = fs::remove_dir_all(&caches);
        assert_eq!(String::from_utf8(files).unwrap(), "", "a cache");
        let is_browser = |name: &&std::ffi::OsString| ["rowser", "hrom"].iter().any(|part| name.to_string_lossy().contains(part));
        assert_eq!(temporary().difference(&before).filter(is_browser).collect::<Vec<_>>(), Vec::<&std::ffi::OsString>::new(), "in the temporary folder");
    }
}

// What no system program can try is tried by this test program itself, started in a cage.

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    static mach_task_self_: u32;
    fn IOServiceMatching(class: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
    fn IOServiceOpen(service: u32, task: u32, kind: u32, connection: *mut u32) -> i32;
    fn IOServiceClose(connection: u32) -> i32;
    fn IOObjectRelease(object: u32) -> i32;
}

/// Whether a program gets a connection to a driver of this class.
fn open_device(class: &str, kind: u32) -> &'static str {
    let class = CString::new(class).unwrap();
    // SAFETY: the name ends with a zero, the matching is used up by the search, and what was opened is closed again.
    unsafe {
        let service = IOServiceGetMatchingService(0, IOServiceMatching(class.as_ptr()));
        if service == 0 {
            return "missing";
        }
        let mut connection = 0;
        let opened = IOServiceOpen(service, mach_task_self_, kind, &mut connection) == 0;
        if opened {
            IOServiceClose(connection);
        }
        IOObjectRelease(service);
        if opened { "yes" } else { "no" }
    }
}

/// Not a test of its own: what a taken over program would try. The tests below start it in a cage and say what to try.
#[test]
#[ignore = "started by the other tests"]
fn in_the_cage() {
    let yes = |worked: bool| if worked { "yes" } else { "no" };
    for word in std::env::args() {
        let Some((what, rest)) = word.strip_prefix("try:").and_then(|word| word.split_once(':')) else { continue };
        let (first, second) = rest.split_once('|').unwrap_or((rest, ""));
        let said = match what {
            "device" => open_device(first, second.parse().unwrap()),
            "read" => yes(fs::read(first).is_ok()),
            "write" => yes(fs::write(first, "x").is_ok()),
            "remove" => yes(fs::remove_dir(first).is_ok()),
            "link" => yes(std::os::unix::fs::symlink(first, second).is_ok()),
            "bind" => yes(UnixListener::bind(first).is_ok()),
            "connect" => yes(UnixStream::connect(first).is_ok()),
            "wait" => {
                let end = Instant::now() + Duration::from_secs(5);
                while !Path::new(first).exists() && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(5));
                }
                yes(Path::new(first).exists())
            }
            _ => "unknown",
        };
        // On a line of its own, because the test harness writes on the same one.
        println!("\n> {said}");
    }
}

fn words(tries: &[String]) -> Vec<String> {
    let harness = ["--exact", "in_the_cage", "--ignored", "--nocapture", "--test-threads=1"].map(String::from);
    harness.into_iter().chain(tries.iter().map(|word| format!("try:{word}"))).collect()
}

fn answers(said: &str) -> Vec<String> {
    said.lines().filter_map(|line| line.strip_prefix("> ")).map(String::from).collect()
}

fn started(cages: &MacCages, cage: Cage, program: &Path, tries: &[String], readable: &[PathBuf], own: &Path) -> Box<dyn helios_platform::Child> {
    cages.start(cage, program, &words(tries), readable, own).unwrap()
}

/// What the program said. An engine writes into its log, the others answer through their output.
fn said(mut child: Box<dyn helios_platform::Child>, cage: Cage, own: &Path) -> Vec<String> {
    let mut text = String::new();
    if cage != Cage::Engine {
        child.output().unwrap().read_to_string(&mut text).unwrap();
    }
    let end = Instant::now() + Duration::from_secs(10);
    while child.is_running() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    if cage == Cage::Engine {
        text = fs::read_to_string(own.with_extension("log")).unwrap();
    }
    assert!(text.contains("test result: ok. 1 passed"), "{cage:?}: {text}");
    answers(&text)
}

fn this_program() -> PathBuf {
    std::env::current_exe().unwrap()
}

fn inside(cages: &MacCages, tries: &[String], own: &Path) -> Vec<String> {
    said(started(cages, Cage::Engine, &this_program(), tries, &[], own), Cage::Engine, own)
}

/// The same outside of any cage. Without this a `no` from inside would prove nothing.
fn outside(tries: &[String]) -> Vec<String> {
    let output = Command::new(this_program()).args(words(tries)).output().unwrap();
    answers(&String::from_utf8(output.stdout).unwrap())
}

#[test]
fn an_engine_opens_no_device_but_the_graphics_chip() {
    let place = Place::new("device");
    // The keyboard and mouse, the power management, and the memory of pictures, which the graphics chip needs.
    let tries = ["device:IOHIDSystem|1", "device:IOPMrootDomain|0", "device:IOSurfaceRoot|0"].map(String::from);
    assert_eq!(outside(&tries), ["yes", "yes", "yes"]);
    assert_eq!(inside(&cages(), &tries, &place.0.join("run/main")), ["no", "no", "yes"]);
}

const ENGINE_ID: &str = "io.github.noahahoward.helios.engine";

fn cages_with_caches_in(folder: &Path) -> MacCages {
    let guard = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/helios-guard");
    MacCages::with_caches_in(guard, folder.to_path_buf())
}

/// With a link in place of its folder, the next thing it writes would land wherever the link points.
#[test]
fn a_running_engine_cannot_replace_its_folders() {
    let place = Place::new("replace");
    let (own, caches, victim) = (place.0.join("run/main"), place.0.join("caches"), place.0.join("victim"));
    let cache = caches.join(ENGINE_ID);
    fs::create_dir_all(&cache).unwrap();
    fs::create_dir(&victim).unwrap();
    let tries = |own: &Path, cache: &Path, victim: &Path| {
        let (own, cache, victim) = (own.display(), cache.display(), victim.display());
        [
            format!("write:{cache}/shader"),
            format!("remove:{own}/tmp"),
            format!("remove:{own}"),
            format!("link:{victim}|{own}"),
            format!("link:{victim}|{own}/way-out"),
        ]
        .to_vec()
    };
    assert_eq!(inside(&cages_with_caches_in(&caches), &tries(&own, &cache, &victim), &own), ["yes", "yes", "no", "no", "no"]);
    let (free, other) = (place.0.join("free"), place.0.join("other-cache"));
    fs::create_dir_all(free.join("tmp")).unwrap();
    fs::create_dir(&other).unwrap();
    let elsewhere = place.0.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    assert_eq!(outside(&tries(&free, &other, &elsewhere)), ["yes"; 5]);
    // The cache once it is empty.
    fs::remove_file(cache.join("shader")).unwrap();
    let tries = [format!("remove:{}", cache.display()), format!("link:{}|{}", victim.display(), cache.display())];
    assert_eq!(inside(&cages_with_caches_in(&caches), &tries, &own), ["no", "no"]);
    assert!(cache.is_dir() && fs::read_dir(&victim).unwrap().next().is_none());
}

/// Somebody else puts the link there.
#[test]
fn an_engine_does_not_follow_a_planted_link() {
    let place = Place::new("planted");
    let (own, caches, victim, go) = (place.0.join("run/main"), place.0.join("caches"), place.0.join("victim"), place.0.join("go"));
    fs::create_dir_all(&caches).unwrap();
    fs::create_dir(&victim).unwrap();
    // In place of the cache before the engine starts.
    let cache = caches.join(ENGINE_ID);
    std::os::unix::fs::symlink(&victim, &cache).unwrap();
    let tries = [format!("write:{}/x", cache.display()), format!("write:{}/x", victim.display())];
    assert_eq!(inside(&cages_with_caches_in(&caches), &tries, &own), ["no", "no"]);
    // In place of its own folder while it runs.
    let tries = [format!("wait:{}", go.display()), format!("write:{}/x", own.display())];
    let child = started(&cages_with_caches_in(&caches), Cage::Engine, &this_program(), &tries, &[], &own);
    fs::remove_dir_all(&own).unwrap();
    std::os::unix::fs::symlink(&victim, &own).unwrap();
    fs::write(&go, "").unwrap();
    assert_eq!(said(child, Cage::Engine, &own), ["yes", "no"]);
    assert!(fs::read_dir(&victim).unwrap().next().is_none());
}

/// A quote in a name must not end a rule, and whoever names a file must not be able to write rules with it.
#[test]
fn quotes_and_backslashes_in_paths_do_not_break_a_rule() {
    let place = Place::new("quotes");
    let odd = place.0.join(r#"a "b" (c) \d\ ü 模型"#);
    let (program, secret, own) = (odd.join(r#"the "program" \n"#), place.0.join("secret"), odd.join(r#"run\ "1"/main"#));
    // A name that would add a rule of its own if it were not quoted.
    let given = odd.join(r#"x")) (allow file-read-data (subpath "."#);
    fs::create_dir_all(&odd).unwrap();
    fs::copy(this_program(), &program).unwrap();
    fs::write(&given, "given").unwrap();
    fs::write(&secret, "secret").unwrap();
    let tries = [format!("read:{}", given.display()), format!("read:{}", secret.display()), format!("write:{}/x", own.display())];
    for (cage, expected) in
        [(Cage::Engine, ["yes", "no", "yes"]), (Cage::Build, ["yes", "no", "yes"]), (Cage::Connect, ["no", "no", "no"]), (Cage::Controller, ["no", "no", "no"])]
    {
        fs::create_dir_all(&own).unwrap();
        let _ = fs::remove_file(own.join("x"));
        let child = started(&cages_with_caches_in(&odd), cage, &program, &tries, std::slice::from_ref(&given), &own);
        assert_eq!(said(child, cage, &own), expected, "{cage:?}");
    }
}

/// Helios talks to its engine through a socket in the engine's folder. Other programs have sockets too.
#[test]
fn a_socket_works_in_its_own_folder_and_nowhere_else() {
    let place = Place::new("socket");
    let (own, theirs) = (place.0.join("run/main"), place.0.join("theirs.sock"));
    let _listener = UnixListener::bind(&theirs).unwrap();
    let tries = |folder: &Path, new: &str| {
        [format!("bind:{}/engine.sock", folder.display()), format!("bind:{}", place.0.join(new).display()), format!("connect:{}", theirs.display())]
    };
    fs::create_dir_all(place.0.join("free")).unwrap();
    assert_eq!(outside(&tries(&place.0.join("free"), "a.sock")), ["yes", "yes", "yes"]);
    assert_eq!(inside(&cages(), &tries(&own, "b.sock"), &own), ["yes", "no", "no"]);
}
