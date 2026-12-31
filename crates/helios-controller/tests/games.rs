//! The games Helios knows, on their real pages in a browser window of its own, one after the other:
//!
//!   cargo build -p helios-guard
//!   HELIOS_RUNS=10 cargo test --release -p helios-controller --test games -- --ignored --nocapture
#![cfg(target_os = "macos")]
use helios_core::{Arbiter, StopSignal};
use helios_fast::{Arcade, games};
use helios_mac::{MacApps, MacCages, MacInput};
use std::{path::Path, sync::Arc};

/// Without the harness, because macOS says only on the main thread what the user's hands do.
fn main() {
    if !std::env::args().any(|word| word == "--ignored") {
        return println!("games plays in a real browser on real pages, so it runs only with --ignored");
    }
    let runs: usize = std::env::var("HELIOS_RUNS").ok().and_then(|runs| runs.parse().ok()).unwrap_or(10);
    let wish = std::env::var("HELIOS_WISH").unwrap_or("beat 2048".into());
    let guard = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/helios-guard").canonicalize().expect("run: cargo build -p helios-guard");
    let run = std::env::temp_dir().join(format!("helios-games-{}", std::process::id()));
    let input = Arc::new(MacInput::new(objc2::MainThreadMarker::new().unwrap()));
    let arcade = Arcade::new(Arc::new(MacCages::new(guard)), Arc::new(MacApps), Arc::new(MacApps), input, run.clone())
        .with_pages(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Lab/web").canonicalize().unwrap());
    let arcade = if std::env::var_os("HELIOS_OFFLINE").is_some() { arcade.offline() } else { arcade };
    let game = games::meant(&wish).expect("a game it knows");
    let (mut won, mut times) = (0, vec![]);
    for number in 1..=runs {
        let (stop, arbiter) = (StopSignal::default(), Arbiter::default());
        match arcade.play(game, (&stop, stop.token()), &arbiter) {
            Ok(played) => {
                won += 1;
                times.push(played.took);
                println!("run {number}: {} in {:.2} s, {} moves, game {}", played.highest, played.took.as_secs_f64(), played.moves, played.games);
            }
            Err(problem) => println!("run {number}: not won: {:?} {}", problem.code, problem.detail),
        }
    }
    arcade.close();
    let _ = std::fs::remove_dir_all(&run);
    times.sort();
    println!("{won} of {runs} won, median {:.2?}, slowest {:.2?}", times.get(times.len() / 2), times.last());
    assert_eq!(won, runs);
}
