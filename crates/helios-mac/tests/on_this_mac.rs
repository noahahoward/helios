//! Asks the real macOS. Nothing here shows a window, moves the pointer or needs a permission.
#![cfg(target_os = "macos")]
use helios_mac::*;
use helios_platform::*;

#[test]
fn knows_the_apps() {
    let running = MacApps.running();
    let finder = running.iter().find(|app| app.id.0 == "com.apple.finder").expect("Finder always runs");
    assert!(finder.pid > 0 && !finder.name.is_empty());
    let installed = MacApps.installed();
    for id in ["com.apple.finder", "com.apple.TextEdit", "com.apple.Terminal"] {
        assert_eq!(installed.iter().filter(|(found, ..)| found.0 == id).count(), 1, "{id}");
    }
    let nowhere = MacApps.open(&AppId("no.such.app".into())).unwrap_err();
    assert_eq!(nowhere.code, helios_core::ErrorCode::AppNotFound);
    assert_eq!(MacApps.open_file(std::path::Path::new("/no/such/file.txt")).unwrap_err().code, helios_core::ErrorCode::FileNotFound);
}

#[test]
fn knows_the_usual_browser() {
    let usual = MacApps.usual().expect("a Mac always has a browser");
    assert!(usual.0.contains('.'), "{}", usual.0);
    assert_eq!(
        MacApps.program("/System/Applications/TextEdit.app".as_ref()).unwrap(),
        std::path::Path::new("/System/Applications/TextEdit.app/Contents/MacOS/TextEdit")
    );
    assert_eq!(MacApps.program("/no/such.app".as_ref()), None);
}

/// A test program has no permission, or all of them if the terminal has. Either way the answers have to fit together.
#[test]
fn permissions_answer_without_a_dialog() {
    let finder = AppId("com.apple.finder".into());
    match MacPermissions.state(Permission::Control) {
        Allowed::All => assert!(MacPermissions.may_control(&finder)),
        Allowed::No => assert!(!MacPermissions.may_control(&finder)),
        _ => {}
    }
}

#[test]
fn keeps_a_secret() {
    let keychain = Keychain::new(format!("io.github.noahahoward.helios.test.{}", std::process::id()));
    assert_eq!(keychain.load("server").unwrap(), None);
    keychain.save("server", "first").unwrap();
    keychain.save("server", "zweiter Schlüssel").unwrap();
    assert_eq!(keychain.load("server").unwrap().as_deref(), Some("zweiter Schlüssel"));
    keychain.delete("server").unwrap();
    keychain.delete("server").unwrap();
    assert_eq!(keychain.load("server").unwrap(), None);
}

#[test]
fn says_what_is_true_about_the_session() {
    let (tell, told) = std::sync::mpsc::channel();
    let tell = std::sync::Mutex::new(tell);
    let mut session = MacSession::default();
    session.listen(std::sync::Arc::new(move |cause, active| tell.lock().unwrap().send((cause, active)).unwrap()));
    assert_eq!(told.try_iter().count(), 2, "locked or not, this user or another one");
}
