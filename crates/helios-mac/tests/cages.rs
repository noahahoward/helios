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
