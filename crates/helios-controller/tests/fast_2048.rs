//! 2048 in Helios' own window, measured from the moment the page opens. At least 9 of 10 have to reach 2048 within 3 seconds.
//!
//!   cargo build -p helios-guard
//!   cargo test --release -p helios-controller --test fast_2048 -- --ignored --nocapture
//!
//! HELIOS_SHOWN=1 shows the window, HELIOS_RUNS=3 plays fewer games, HELIOS_JOB=script lets a script name the building block,
//! HELIOS_JOB=drawn reads the tiles as they are drawn, HELIOS_BROWSER=com.google.Chrome takes that one.
#![cfg(target_os = "macos")]
use helios_actions::Combo;
use helios_core::{Arbiter, Json, StopSignal};
use helios_fast::{Browser, Controller, End, Grant, Job, Leave, OwnWindow, Part, Reading, Shown, Window, WindowTarget, find_browser, site};
use helios_mac::{MacApps, MacCages, MacInput};
use helios_platform::{Apps, Browsers};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// All that a model would have to write about this page.
const PART: &str = r#"{"merge_grid":{"read":{"stored":"practice-2048","path":"columns.*.*.value"},"keys":["left","right","up","down"],"goal":2048}}"#;
/// For a page that stores nothing: by where the tiles are drawn. Never faster than the display, so it misses the 3 seconds.
const DRAWN: &str = r##"{"merge_grid":{"read":{"drawn":".tile","grid":[4,4],"inside":"#board"},"keys":["left","right","up","down"],"goal":2048}}"##;
/// The same as a script.
const SCRIPT: &str =
    r#"done(merge_grid({read: {stored: "practice-2048", path: "columns.*.*.value"}, keys: ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"], goal: 2048}))"#;

/// Without the harness, because macOS says only on the main thread what the user's hands do.
fn main() {
    if !std::env::args().any(|word| word == "--ignored") {
        return println!("fast_2048 plays in a real browser, so it runs only with --ignored");
    }
    let set = |name: &str| std::env::var(name).ok();
    let shown = if set("HELIOS_SHOWN").is_some() { Shown::Window { width: 700, height: 800 } } else { Shown::Hidden };
    let runs: usize = set("HELIOS_RUNS").and_then(|runs| runs.parse().ok()).unwrap_or(10);
    let part = |text: &str| Job::Part(Part::from_json(&Json::parse(text.as_bytes()).unwrap()).unwrap());
    let job = match set("HELIOS_JOB").as_deref() {
        Some("script") => Job::Script(SCRIPT.into()),
        Some("drawn") => part(DRAWN),
        _ => part(PART),
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let (page, guard) = (root.join("Lab/web/2048.html"), root.join("target/debug/helios-guard"));
    assert!(guard.exists(), "run: cargo build -p helios-guard");
    let cages = MacCages::new(guard);
    let mut browser = find_browser(&MacApps, &MacApps).unwrap();
    if let Some(id) = set("HELIOS_BROWSER") {
        let (id, _, app) = MacApps.installed().into_iter().find(|(app, ..)| app.0 == id).expect("an installed browser");
        browser = Browser { program: MacApps.program(&app).unwrap(), id };
    }
    let run = std::env::temp_dir().join(format!("helios-2048-{}", std::process::id()));
    let keys = ["left", "right", "up", "down"].map(|name| Combo::parse(name).unwrap());
    let grant = Grant::new(WindowTarget::Own { site: site(&format!("file://{}", page.display())) }).keys(&keys);
    let input = Arc::new(MacInput::new(objc2::MainThreadMarker::new().unwrap()));
    let mut times = vec![];
    for number in 1..=runs {
        // Everything that can be ready before the page opens.
        let begins = Instant::now();
        let mut window = OwnWindow::open(&cages, &browser, &run, shown).unwrap();
        let started = begins.elapsed();
        let controller = Controller::prepare(&cages, Path::new(env!("CARGO_BIN_EXE_helios-controller")), &job).unwrap();
        let ready = begins.elapsed();
        let (stop, arbiter) = (StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());

        let opens = Instant::now();
        window.go_to_file(&page, &leave).unwrap();
        let outcome = controller.run(&mut window, &grant, &leave, Some(input.clone()));
        let took = opens.elapsed();

        // What the page itself shows, a moment later.
        std::thread::sleep(Duration::from_millis(100));
        let (_, tiles) = window.look(&Reading::Drawn { css: ".tile".into(), grid: None }, &leave).unwrap();
        let shows = tiles.as_list().unwrap_or_default().iter().filter_map(Json::as_str).filter_map(|text| text.parse().ok()).max().unwrap_or(0);
        let is_won = matches!(&outcome.end, End::Done(answer) if answer.get("result") == Some(&Json::text("reached"))) && shows == 2048;
        println!(
            "run {number}: {} in {:.2} s, the page shows {shows}, {} keys, {} looks (before: browser {:.2} s, all {:.2} s) {}",
            if is_won { "2048" } else { "not won" },
            took.as_secs_f64(),
            outcome.actions,
            outcome.looks,
            started.as_secs_f64(),
            ready.as_secs_f64(),
            if is_won { String::new() } else { format!("{:?}", outcome.end) }
        );
        times.extend(is_won.then_some(took));
    }
    let _ = std::fs::remove_dir_all(&run);
    times.sort();
    let within = times.iter().filter(|time| **time <= Duration::from_secs(3)).count();
    let (median, slowest) = (times.get(times.len() / 2), times.last());
    println!("{within} of {runs} within 3 seconds; of the {} won: median {median:.2?}, slowest {slowest:.2?}, with {}", times.len(), browser.id.0);
    assert!(within * 10 >= runs * 9);
}
