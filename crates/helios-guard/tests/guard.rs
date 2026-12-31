//! With real processes, because that is all this program is about.
#![cfg(unix)]
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

fn guard(arguments: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_helios-guard")).args(arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap()
}
fn engine_of(guard: &mut Child) -> String {
    let mut line = String::new();
    BufReader::new(guard.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
    line.trim().into()
}
fn is_there(pid: &str) -> bool {
    Command::new("/bin/kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
}
fn gone_within(pid: &str, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if !is_there(pid) {
            return true;
        }
        sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn hands_on_how_the_engine_ended() {
    for (arguments, code) in [(&["/bin/sh", "-c", "exit 7"][..], 7), (&["/no/such/program"], 127)] {
        let mut guard = guard(arguments);
        let _held = guard.stdin.take(); // waiting would close it, and that means: end the engine
        assert_eq!(guard.wait().unwrap().code(), Some(code));
    }
}

/// Also an engine that does not listen to polite requests.
#[test]
fn ends_the_engine_when_helios_lets_go() {
    let mut guard = guard(&["/bin/sh", "-c", "trap '' TERM HUP INT; while :; do sleep 0.05; done"]);
    let engine = engine_of(&mut guard);
    assert!(is_there(&engine));
    drop(guard.stdin.take());
    assert!(gone_within(&engine, Duration::from_secs(1)));
    guard.wait().unwrap();
}

/// Helios is killed: nobody can clean up any more, and it has to work all the same.
#[test]
fn ends_the_engine_when_helios_is_killed() {
    let script = format!("'{}' /bin/sleep 60 <&3 & sleep 60", env!("CARGO_BIN_EXE_helios-guard"));
    // This shell plays Helios. It holds the only writing end of the pipe that the guard reads.
    let play = format!("exec 3< <(exec sleep 60); echo; {script}");
    let mut helios = Command::new("/bin/bash").args(["-c", &play]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut lines = BufReader::new(helios.stdout.take().unwrap()).lines();
    lines.next();
    let engine = lines.next().unwrap().unwrap();
    assert!(is_there(&engine));
    // The writer goes when "Helios" is killed.
    Command::new("/usr/bin/pkill").args(["-KILL", "-P", &helios.id().to_string(), "sleep"]).status().unwrap();
    helios.kill().unwrap();
    helios.wait().unwrap();
    assert!(gone_within(&engine, Duration::from_secs(2)));
}

/// Whether the program ends by itself or Helios lets go, and also while something still writes into the folder.
#[test]
fn removes_the_folder_afterwards() {
    for (script, lets_go) in [("exit 3", false), ("(for i in 1 2 3 4 5; do sleep 0.05; echo x > \"$0/late$i\"; done) & sleep 60", true)] {
        let folder = std::env::temp_dir().join(format!("helios-guard-test-{}-{lets_go}", std::process::id()));
        std::fs::create_dir_all(folder.join("in/side")).unwrap();
        let path = folder.to_str().unwrap();
        let mut guard = guard(&["--remove", path, "/bin/sh", "-c", script, path]);
        engine_of(&mut guard);
        assert!(folder.exists());
        let held = guard.stdin.take();
        if lets_go {
            sleep(Duration::from_millis(20));
            drop(held);
            guard.wait().unwrap();
        } else {
            assert_eq!(guard.wait().unwrap().code(), Some(3));
        }
        sleep(Duration::from_millis(400));
        assert!(!folder.exists(), "{script}");
    }
}
