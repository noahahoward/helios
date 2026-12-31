//! Stands between Helios and an engine, so that no engine ever stays behind with 20 GB of memory.
//!
//!   helios-guard [--remove FOLDER] PROGRAM ARGUMENTS…
//!
//! Helios holds the other end of this program's input and never writes to it. When Helios ends, however suddenly, the system
//! closes that end, and the engine is ended at once. The first line of the output is the engine's process number.
//! It guards the browser of Helios in the same way, and removes its profile afterwards.
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

/// Goes with whatever way this program ends. What belongs to the program may still write for a moment, so it is tried again.
struct Removes(Option<PathBuf>);
impl Drop for Removes {
    fn drop(&mut self) {
        let Some(folder) = &self.0 else { return };
        for _ in 0..60 {
            let _ = std::fs::remove_dir_all(folder);
            thread::sleep(Duration::from_millis(20));
            if !folder.exists() {
                return;
            }
        }
    }
}

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let mut program = arguments.next();
    let mut removes = Removes(None);
    if program.as_deref().is_some_and(|word| word == "--remove") {
        removes.0 = arguments.next().map(PathBuf::from);
        program = arguments.next();
    }
    let Some(program) = program else {
        eprintln!("helios-guard [--remove FOLDER] PROGRAM ARGUMENTS…");
        return ExitCode::from(64);
    };
    // What the engine says goes where Helios sent this program's error output: into the log.
    let log = || Stdio::from(std::io::stderr());
    let mut child = match Command::new(program).args(arguments).stdin(Stdio::null()).stdout(log()).stderr(log()).spawn() {
        Ok(child) => child,
        Err(problem) => {
            eprintln!("helios-guard: {problem}");
            return ExitCode::from(127);
        }
    };
    let _ = writeln!(std::io::stdout(), "{}", child.id());
    let (gone, is_gone) = mpsc::channel();
    thread::spawn(move || {
        let mut byte = [0];
        while matches!(std::io::stdin().read(&mut byte), Ok(read) if read > 0) {}
        let _ = gone.send(());
    });
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return ExitCode::from(status.code().and_then(|code| u8::try_from(code).ok()).unwrap_or(1));
        }
        if is_gone.recv_timeout(Duration::from_millis(100)).is_ok() {
            // A browser loses its pipe in the same moment. It ends by itself then, and takes away what it has put into the
            // temporary folder. An engine gets no time.
            for _ in 0..if removes.0.is_some() { 75 } else { 0 } {
                if !matches!(child.try_wait(), Ok(None)) {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
            return ExitCode::from(143);
        }
    }
}
