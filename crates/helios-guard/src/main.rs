//! Stands between Helios and an engine, so that no engine ever stays behind with 20 GB of memory.
//!
//!   helios-guard PROGRAM ARGUMENTS…
//!
//! Helios holds the other end of this program's input and never writes to it. When Helios ends, however suddenly, the system
//! closes that end, and the engine is ended at once. The first line of the output is the engine's process number.
use std::{
    io::{Read, Write},
    process::{Command, ExitCode, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let Some(program) = arguments.next() else {
        eprintln!("helios-guard PROGRAM ARGUMENTS…");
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
            let _ = child.kill();
            let _ = child.wait();
            return ExitCode::from(143);
        }
    }
}
