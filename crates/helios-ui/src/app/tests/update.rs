//! Helios renews itself. The script is a real one that only writes down what it was asked.
use super::*;
use crate::update::{State, Updater};
use helios_core::settings::{AUTO_UPDATE, UPDATE_ASKED, UPDATE_FAILED};

const WORKS: &str = r#"echo "$1" >> "$(dirname "$0")/asked"
case $1 in
  check) echo "version 99.0.0"; echo "note It does a new thing. It fixes an old one." ;;
  build) echo "› fetching…"; echo "› building…"; echo "  Building [=> ] 1/2: x"; sleep 0.1; echo "› built" ;;
  install) echo "› installing…"; echo "› opening…" ;;
esac"#;

fn with(name: &str, script: &str, set: impl FnOnce(&Settings)) -> Bench {
    let app = std::env::temp_dir().join(format!("helios-app-{name}-{}", std::process::id())).join("Helios.app");
    std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    std::fs::write(app.join("Contents/Resources/update.sh"), script).unwrap();
    UPDATER.set(Updater::new(app.clone(), app.with_file_name("update.log"), "1.0.0"));
    Bench::with(name, true, true, |_, settings| {
        settings.set(&UPDATE_ASKED, &true).unwrap();
        set(settings);
        (None, None)
    })
}
impl Bench {
    fn asked(&self) -> Vec<String> {
        let list = std::fs::read_to_string(self.folder.join("Helios.app/Contents/Resources/asked")).unwrap_or_default();
        list.lines().map(String::from).collect()
    }
    fn update_state(&self) -> State {
        self.app.update_state()
    }
    fn follow_until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
        self.until(what, |b| {
            b.app.follow_update();
            is_so(b)
        });
    }
}

/// Look, read what it brings, press, and it restarts.
#[test]
fn an_update_on_request() {
    let b = with("update-asked", WORKS, |_| ());
    b.app.command(Command::Updates);
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    assert!(settings.get_can_update() && !settings.get_auto_update());
    b.follow_until("found", |b| matches!(b.update_state(), State::Ready(_)));
    assert_eq!(
        (settings.get_update_detail().as_str(), settings.get_update_button().as_str()),
        ("Version 99.0.0 is there. It does a new thing. It fixes an old one.", "Update now")
    );
    b.app.follow_update();
    assert_eq!(b.asked(), ["check"], "nothing is built without a yes");
    settings.invoke_press_update();
    let window = &b.app.update.window;
    b.until("the window", |_| window.window().is_visible());
    assert_eq!((window.get_headline().as_str(), window.get_note().as_str()), ("Updating to Helios 99.0.0…", "It does a new thing. It fixes an old one."));
    b.follow_until("building", |_| window.get_detail() == "Building… Helios will reopen on version 99.0.0." && window.get_part() > 0.5);
    b.follow_until("installed", |b| b.asked().len() == 3);
    assert_eq!(b.asked(), ["check", "build", "install"]);
}

/// Building takes minutes. Whatever the user begins meanwhile is not cut off.
#[test]
fn it_waits_until_nothing_is_going_on() {
    let b = with("update-waits", WORKS, |settings| settings.set(&AUTO_UPDATE, &true).unwrap());
    b.app.look_for_updates();
    b.follow_until("it builds", |b| b.asked().len() == 2);
    b.send("first");
    b.follow_until("built", |b| matches!(b.update_state(), State::Built(_)));
    for _ in 0..20 {
        b.app.follow_update();
        b.turn();
    }
    assert_eq!(b.asked().len(), 2, "a task runs");
    b.until("it runs", |b| b.seen().len() == 1);
    b.end.send(Phase::Done("There.".into())).unwrap();
    b.until("the answer", |b| b.status() == "There.");
    b.app.follow_update();
    assert_eq!(b.asked().len(), 2, "somebody may go on in the bar");
    b.app.leave_bar();
    b.follow_until("now", |b| b.asked().len() == 3);
}

#[test]
fn one_that_failed_is_not_tried_again_by_itself() {
    let script = WORKS.replace("sleep 0.1;", "echo '✗ jq is not installed.'; exit 1;");
    let b = with("update-fails", &script, |settings| settings.set(&AUTO_UPDATE, &true).unwrap());
    b.app.look_for_updates();
    b.follow_until("it fails", |b| matches!(b.update_state(), State::Failed(..)));
    let window = &b.app.update.window;
    assert!(window.get_failed() && window.get_detail().starts_with("jq is not installed. Helios is still version"));
    b.app.follow_update();
    assert_eq!(b.app.settings.get(&UPDATE_FAILED), "99.0.0");
    window.invoke_dismiss();
    assert!(!window.window().is_visible());
    b.app.look_for_updates();
    b.follow_until("found again", |b| matches!(b.update_state(), State::Ready(_)));
    b.app.follow_update();
    assert_eq!(b.asked(), ["check", "build", "check"]);
    b.app.press_update();
    b.follow_until("but if the user wants it", |b| b.asked().len() == 4);
}

/// Without a yes nothing goes online, and the question comes once.
#[test]
fn asks_once_whether_it_may() {
    let b = with("update-offer", WORKS, |settings| settings.set(&UPDATE_ASKED, &false).unwrap());
    b.desk.answers.borrow_mut().push(false);
    b.app.offer_updates();
    b.app.offer_updates();
    assert_eq!(b.desk.take_log().iter().filter(|line| line.starts_with("Keep Helios")).count(), 1);
    assert!(!b.app.settings.get(&AUTO_UPDATE) && b.asked().is_empty());
    let b = with("update-offer-yes", WORKS, |settings| settings.set(&UPDATE_ASKED, &false).unwrap());
    b.desk.answers.borrow_mut().push(true);
    b.app.offer_updates();
    assert!(b.app.settings.get(&AUTO_UPDATE));
    // A copy that cannot renew itself says where to look.
    let b = Bench::known("update-none");
    b.desk.take_log();
    b.app.command(Command::Updates);
    assert!(b.desk.take_log().iter().any(|line| line.ends_with("/releases")));
}

/// Seen on the computer of somebody who tries Helios: 0.33.0 lay there, 0.28.0 was running and said that there is nothing newer than 0.33.0.
#[test]
fn a_newer_one_that_is_installed_already_only_has_to_be_started() {
    let restarts = |b: &Bench| b.desk.take_log().iter().filter(|line| *line == "restart").count();
    let lies_there = |b: &Bench, version: &str| {
        let list = format!("<plist><dict><key>CFBundleShortVersionString</key>\n<string>{version}</string></dict></plist>");
        std::fs::write(b.folder.join("Helios.app/Contents/Info.plist"), list).unwrap();
    };
    // On request.
    let b = with("update-replaced", WORKS, |_| ());
    lies_there(&b, "1.5.0");
    b.app.command(Command::Updates);
    let settings = b.app.windows.borrow().settings.as_ref().unwrap().clone_strong();
    b.follow_until("noticed", |b| b.update_state() == State::Replaced("1.5.0".into()));
    assert_eq!(
        (settings.get_update_detail().as_str(), settings.get_update_button().as_str()),
        ("Version 1.5.0 is installed already. Helios only has to restart.", "Restart now")
    );
    assert_eq!((restarts(&b), b.asked().len()), (0, 0), "nothing without a yes, and nothing is fetched");
    settings.invoke_press_update();
    b.follow_until("started again", |b| restarts(b) == 1);
    // By itself, and only once for each version.
    let b = with("update-replaced-auto", WORKS, |settings| settings.set(&AUTO_UPDATE, &true).unwrap());
    lies_there(&b, "1.5.0");
    for times in [1, 0] {
        b.app.look_for_updates();
        for _ in 0..3 {
            b.app.follow_update();
            b.turn();
        }
        assert_eq!(restarts(&b), times);
    }
    // The same or an older one is no reason.
    for version in ["1.0.0", "0.9.0", "nonsense"] {
        let b = with(&format!("update-same-{version}"), WORKS, |_| ());
        lies_there(&b, version);
        b.app.look_for_updates();
        b.follow_until("looked", |b| matches!(b.update_state(), State::Ready(_)));
        assert_eq!(restarts(&b), 0, "{version}");
    }
}
