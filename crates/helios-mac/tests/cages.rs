//! Real programs in real cages. They try what a model file that took over its engine would try.
#![cfg(target_os = "macos")]
use helios_mac::MacCages;
use helios_platform::{Cage, Cages};
use std::{
    fs,
    io::Read,
    net::TcpListener,
    path::PathBuf,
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
