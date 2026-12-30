//! Helios. Puts the parts for this system together and runs until somebody quits.
#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(all(debug_assertions, target_os = "macos"))]
mod tour;

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use helios_core::{Settings, log, paths};
    use helios_mac::{MacApps, MacDesk, MacOverlay, MacPermissions, MacSession, MacShortcuts};
    use helios_platform::AppId;
    use helios_ui::{App, System};
    use std::{rc::Rc, sync::Arc};

    #[cfg(debug_assertions)]
    if let Some(folder) = tour::asked_for() {
        return tour::run(&folder);
    }

    let main = objc2::MainThreadMarker::new().ok_or("Helios has to start on the main thread")?;
    log::start(&paths::logs());
    let settings = Settings::open(&paths::support().join("settings.json"));
    let system = System {
        desk: Rc::new(MacDesk::new(main)),
        permissions: Arc::new(MacPermissions),
        apps: Arc::new(MacApps),
        overlay: Box::new(MacOverlay::new(main)),
        session: Box::new(MacSession::default()),
        shortcuts: Box::new(MacShortcuts::new(main)),
        files: Some((AppId("com.apple.finder".into()), "Finder".into())),
    };
    let app = App::new(system, settings, None)?;
    app.start();
    slint::run_event_loop_until_quit()?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Helios does not run on this system yet.");
    std::process::exit(1);
}
