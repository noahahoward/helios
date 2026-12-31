//! The practice app: a window with one of each control, on which reading, clicking and typing is tried out, so that nobody
//! has to do it on apps that somebody uses. It says in a file what really happened. A tool for tests, never shipped.
//!
//! Built from real AppKit controls and not with Slint, because what Helios reads has to be what real apps show it.

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod events;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod options;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod state;

#[cfg(target_os = "macos")]
fn main() {
    let Some(options) = options::Options::parse(std::env::args().skip(1)) else {
        eprintln!("{}", options::USAGE);
        std::process::exit(64);
    };
    // On a thread of its own: an open menu or a sheet cannot hold it up.
    let limit = options.quit_after;
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        std::process::exit(0);
    });
    app::run(options);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The practice app has no window for this system yet.");
    std::process::exit(1);
}
