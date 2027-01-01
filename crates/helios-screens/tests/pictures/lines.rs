//! The small grey lines: folded and unfolded, with one step and many, with a very long name and in a narrow window.
use super::*;
use slint::platform::{Key, WindowEvent};

fn step(words: &str, sign: i32, took: &str) -> StepRow {
    StepRow { words: words.into(), sign, took: took.into() }
}

fn many() -> Vec<StepRow> {
    vec![
        step("Read a page", 0, "4 s"),
        step("Clicked a thing", 0, "3 s"),
        step("Wrote a text", 0, "5 s"),
        step("Pressed a key", 1, "8 s"),
        step("Clicked a thing", 2, "12 s"),
        step("Clicked a thing", 0, ""),
        step("Opened Mail", 0, "1 min"),
    ]
}

fn with(entry: HistoryRow, cause: &str, did: &str, missed: &str, steps: Vec<StepRow>, open: bool) -> HistoryRow {
    HistoryRow { cause: cause.into(), did: did.into(), missed: missed.into(), steps: list(steps), steps_open: open, ..entry }
}

fn running_rows() -> Vec<RunningRow> {
    let row = |id, words: &str, time: &str, can_stop| RunningRow { id, words: words.into(), time: time.into(), can_stop };
    vec![
        row(1, "Working: Put this month's invoices into a folder called Receipts", "42 s", true),
        row(2, "Waiting: Write Anna that I am late", "12 s", true),
        row(3, "Reminder: take the bread out of the oven", "in 14 min", true),
        row(4, "Downloading Holo 3.1 9B", "3 min", true),
        row(5, "Updating Helios", "1 min", false),
    ]
}

const LONG: &str = "Opened The Extraordinarily Long Named Appl…, wrote 12 texts, clicked 24 things, and more";

/// Where the lines stand in the main window.
pub fn history(dark: bool, scheme: slint::language::ColorScheme) {
    let answer = "Done. The three invoices are in the folder Receipts on your desktop.";
    let entry = |request: &str| task(request, answer, "Done", 1, "14:05 · Mail · 48 s");
    for (name, width, height, open, running) in [
        ("lines-closed", 900, 620, false, false),
        ("lines-open", 900, 760, true, false),
        ("lines-running-closed", 900, 620, false, true),
        ("lines-running-open", 900, 700, false, true),
        ("lines-narrow", 820, 560, true, true),
    ] {
        let main = MainWindow::new().unwrap();
        main.global::<Palette>().set_color_scheme(scheme);
        main.global::<Theme>().set_still(true);
        main.set_has_history(true);
        main.set_has_model(true);
        main.set_history(list(vec![
            day("Today"),
            with(entry("Send the invoices to Anna"), "Started by your voice", "Used Mail, wrote a text, clicked 2 things", "1 did not work", many(), open),
            with(entry("When is the library open?"), "", "Searched the web", "", vec![step("Searched the web", 0, "3 s")], false),
            with(entry("Sort it all"), "Started by a reminder", LONG, "3 did not work, you said no once", many()[..2].to_vec(), false),
            with(task("Put it away", "", "Stopped", 0, "09:00"), "", "", "1 step did not work", vec![step("Clicked a thing", 1, "2 s")], false),
        ]));
        if running {
            let all = main.global::<Running>();
            all.set_title("5 running tasks".into());
            all.set_rows(list(running_rows()));
            all.set_open(name != "lines-running-closed");
        }
        draw(name, dark, height, width, &main);
    }
}

pub fn status(dark: bool, scheme: slint::language::ColorScheme) {
    let forty: Vec<StepRow> = (0..6).flat_map(|_| many()).collect();
    for (name, height, words, did, missed, steps, open, running) in [
        ("lines-status-reading", 113, "Reading Safari", "Reading the page", "", vec![step("Read a page", 0, "2 s")], false, true),
        ("lines-status-working", 113, "Thinking…", "Reading the page, clicking 2 things", "", many(), false, true),
        ("lines-status-open", 263, "Thinking…", "Reading the page, clicking 2 things", "1 did not work", many(), true, true),
        ("lines-status-forty", 301, "Thinking…", "Reading the page, clicking 2 things", "", forty, true, true),
        ("lines-status-long-name", 113, "It is done.", LONG, "3 did not work, you said no once", many(), false, false),
    ] {
        let status = StatusWindow::new().unwrap();
        status.global::<Palette>().set_color_scheme(scheme);
        status.global::<Theme>().set_still(true);
        let doings = status.global::<Doings>();
        if name != "lines-status-reading" {
            doings.set_cause("Started by your voice".into());
        }
        doings.set_did(did.into());
        doings.set_missed(missed.into());
        doings.set_steps(list(steps));
        status.set_now(Line { words: words.into(), glow: if running { Glow::Working } else { Glow::Done } });
        status.set_running(running);
        status.set_open(open);
        draw(name, dark, height, 460, &status);
    }
}

/// With the keyboard alone: Tab finds the line, and Space and Return open and close it.
pub fn keyboard() {
    let status = StatusWindow::new().unwrap();
    status.global::<Theme>().set_still(true);
    status.global::<Doings>().set_did("Searched the web".into());
    status.set_now(Line { words: "It is done.".into(), glow: Glow::Done });
    draw("lines-keyboard", false, 140, 460, &status);
    let press = |key: slint::SharedString| {
        status.window().dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
        status.window().dispatch_event(WindowEvent::KeyReleased { text: key });
    };
    let opens = (0..6).any(|_| {
        press(Key::Tab.into());
        press(" ".into());
        status.get_open()
    });
    assert!(opens, "Tab never reached the line");
    press(Key::Return.into());
    assert!(!status.get_open(), "Return closes it again");
}
