//! `helios --pull REPORT [files]`: the same drag on the practice page in many ways, without a model, to find out what the dragging of macOS itself needs. Once an app
//! has begun such a drag the system carries it on, and a page only hears of it. Debug builds only; start it with `open`, and keep the hands off the mouse.
use crate::trial;
use helios_core::Point;
use helios_mac::{MacApps, MacReader};
use helios_platform::{App, Apps, Held, Input, Limits, ScreenReader};
use std::{error::Error, fs, thread, time::Duration};

const LIMITS: Limits = Limits { visited: 3000, listed: 400, depth: 40, children: 200, total: Duration::from_secs(2) };

/// All in milliseconds, but for the numbers of steps.
#[derive(Debug, Clone, Copy)]
struct Way {
    source: u8,
    after_press: u64,
    /// After the first few points, when the app finds out that this is a drag.
    after_start: u64,
    steps: u32,
    between: u64,
    /// So many small movements at the end, over the place.
    at_end: u32,
    before_up: u64,
    /// So long after letting go the pointer goes back to where it was.
    until_back: u64,
}
const TODAY: Way = Way { source: 0, after_press: 80, after_start: 16, steps: 16, between: 20, at_end: 0, before_up: 150, until_back: 500 };

fn ways() -> Vec<(&'static str, Way)> {
    vec![
        ("the pointer stays", TODAY),
        ("back at once, as Helios does it", Way { until_back: 0, ..TODAY }),
        ("back after 20", Way { until_back: 20, ..TODAY }),
        ("back after 50", Way { until_back: 50, ..TODAY }),
        ("back after 100", Way { until_back: 100, ..TODAY }),
        ("back after 200", Way { until_back: 200, ..TODAY }),
        ("back at once, after a long wait", Way { until_back: 0, before_up: 800, ..TODAY }),
        ("back at once, as a device", Way { until_back: 0, source: 2, ..TODAY }),
    ]
}

fn title(reader: &MacReader, app: &App) -> String {
    reader.read(app, LIMITS).ok().and_then(|tree| tree.window).map(|window| window.title).unwrap_or_default()
}
fn place(reader: &MacReader, app: &App, label: &str) -> Option<Point> {
    let tree = reader.read(app, LIMITS).ok()?;
    tree.elements.iter().find(|one| one.in_page && one.label == label).and_then(|one| one.visible).map(|part| part.center())
}

fn pull(input: &dyn Input, from: Point, to: Point, way: Way) -> helios_core::Result<()> {
    let wait = |time| thread::sleep(Duration::from_millis(time));
    helios_mac::TRY_SOURCE.store(way.source, std::sync::atomic::Ordering::SeqCst);
    input.move_to(from)?;
    wait(60);
    input.press(Held::Left, true)?;
    wait(way.after_press);
    for nudge in 1..=3 {
        input.move_to(Point { x: from.x + 3.0 * f64::from(nudge), y: from.y + 1.0 })?;
        wait(16);
    }
    wait(way.after_start);
    for step in 1..=way.steps {
        let part = f64::from(step) / f64::from(way.steps);
        input.move_to(Point { x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part })?;
        wait(way.between);
    }
    for step in 0..way.at_end {
        input.move_to(Point { x: to.x + f64::from(step % 2), y: to.y })?;
        wait(30);
    }
    wait(way.before_up);
    input.press(Held::Left, false)?;
    helios_mac::TRY_SOURCE.store(0, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// A file into a folder, in a window of Finder that shows a folder of this trial. Taken at its name, its icon and the empty part of its row, and let go on the
/// name, the icon and the empty part of the other.
fn files(input: &dyn Input, file: &str) -> Result<(), String> {
    let folder = std::env::temp_dir().join(format!("helios-drag-pull-{}", std::process::id()));
    fs::create_dir_all(folder.join("Archive")).map_err(|problem| problem.to_string())?;
    fs::write(folder.join("report.txt"), "x").map_err(|problem| problem.to_string())?;
    MacApps.open_file(&folder).map_err(|problem| problem.message())?;
    thread::sleep(Duration::from_secs(2));
    let app = MacApps.running().into_iter().find(|app| app.id.0 == "com.apple.finder").ok_or("no Finder")?;
    let reader = MacReader::default();
    let mut report = String::new();
    let parts = |label: &str| {
        let tree = reader.read(&app, LIMITS).ok()?;
        let of = |role| tree.elements.iter().find(|one| one.role == role && one.label.starts_with(label)).and_then(|one| one.visible);
        let (row, name) = (of(helios_platform::Role::Row)?, of(helios_platform::Role::Field)?);
        let y = row.center().y;
        Some([
            ("name", Point { x: name.x + 12.0, y }),
            ("middle of its name", name.center()),
            ("icon", Point { x: name.x - 12.0, y }),
            ("empty part", Point { x: row.x + row.width * 0.6, y }),
        ])
    };
    let slow = Way { after_start: 250, at_end: 10, before_up: 400, ..TODAY };
    for (timing, way) in [("as today", TODAY), ("slow", slow), ("held first", Way { after_press: 700, ..TODAY })] {
        for taken in 0..4 {
            for onto in [0, 2, 3] {
                if taken != 1 && onto != 0 {
                    continue; // one thing at a time
                }
                let (Some(from), Some(to)) = (parts("report.txt"), parts("Archive")) else {
                    report += "the file or the folder is not to be found\n";
                    _ = fs::write(file, &report);
                    continue;
                };
                _ = MacApps.activate(&app);
                let told = pull(input, from[taken].1, to[onto].1, way);
                thread::sleep(Duration::from_millis(900));
                let moved = folder.join("Archive/report.txt");
                report += &format!(
                    "{timing}, by its {} onto the {}: {} {}\n",
                    from[taken].0,
                    to[onto].0,
                    if moved.exists() { "MOVED" } else { "nothing" },
                    told.err().map(|problem| problem.message()).unwrap_or_default()
                );
                _ = fs::write(file, &report);
                if moved.exists() {
                    _ = fs::rename(&moved, folder.join("report.txt"));
                    thread::sleep(Duration::from_millis(700));
                }
            }
        }
    }
    crate::mac::close_what_a_case_opened();
    _ = fs::remove_dir_all(&folder);
    Ok(())
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let file = std::env::args().nth(2).ok_or("helios --pull REPORT")?;
    let input = crate::parts::input()?;
    if std::env::args().nth(3).as_deref() == Some("files") {
        let work = thread::spawn(move || files(input.as_ref(), &file));
        while !work.is_finished() {
            helios_mac::run_main_loop(Duration::from_millis(20));
        }
        return work.join().map_err(|_| "it broke")?.map_err(Into::into);
    }
    let work = thread::spawn(move || {
        let (browser, app) = trial::begin(&["kinds:drag"], 0)?;
        _ = MacApps.activate(&app);
        // A browser tells of its page only after it was asked to.
        let reader = MacReader::default();
        reader.wake(&app);
        thread::sleep(Duration::from_secs(4));
        let mut report = String::new();
        for (name, way) in ways() {
            for _ in 0..4 {
                let is_done = title(&reader, &app).contains("column=done");
                // To the other column each time, into its empty part.
                let (Some(from), Some(column)) = (place(&reader, &app, "Water the plants"), place(&reader, &app, if is_done { "To do" } else { "Done" }))
                else {
                    report += &format!("{name}: the card or the column is not to be found\n");
                    _ = fs::write(&file, &report);
                    continue;
                };
                let to = Point { x: column.x + 20.0, y: column.y + 120.0 };
                // Far from both ends, as the pointer of somebody who works elsewhere.
                let before = Point { x: from.x + 300.0, y: from.y + 400.0 };
                let told = pull(input.as_ref(), from, to, way);
                thread::sleep(Duration::from_millis(way.until_back));
                _ = input.move_to(before);
                thread::sleep(Duration::from_millis(600));
                let has_moved = title(&reader, &app).contains("column=done") != is_done;
                report +=
                    &format!("{name}: {} {}\n", if has_moved { "MOVED" } else { "nothing" }, told.err().map(|problem| problem.message()).unwrap_or_default());
                _ = fs::write(&file, &report);
            }
        }
        drop(browser);
        Ok::<(), String>(())
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    work.join().map_err(|_| "it broke")?.map_err(Into::into)
}
