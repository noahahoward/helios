//! The parts for macOS, put together.
use helios_core::{Settings, paths};
use helios_engine::{Engines, Keeper};
use helios_mac::{Keychain, MacApps, MacCages, MacComputer, MacDesk, MacListener, MacOverlay, MacPermissions, MacSession, MacShortcuts, MacSound, MacSpeaker};
use helios_models::{CagedFetch, Library, Outside, Search, outside::Job};
use helios_platform::AppId;
use helios_ui::{AppHands, Shelf, System, VoiceParts, shelf};
use std::{path::PathBuf, rc::Rc, sync::Arc};

/// A program that belongs to Helios: inside the app, or beside this program while it is being developed.
fn helper(name: &str) -> PathBuf {
    let own = std::env::current_exe().and_then(|path| path.canonicalize()).unwrap_or_default();
    let folder = own.parent().unwrap_or(&own);
    let inside = folder.join("../Helpers").join(name);
    if inside.exists() || !cfg!(debug_assertions) {
        return inside.canonicalize().unwrap_or(inside);
    }
    let beside = folder.join(name);
    if beside.exists() { beside } else { folder.join("../../Engines/out").join(name) }
}

pub fn system() -> Result<System, &'static str> {
    let main = objc2::MainThreadMarker::new().ok_or("Helios has to start on the main thread")?;
    Ok(System {
        desk: Rc::new(MacDesk::new(main)),
        permissions: Arc::new(MacPermissions),
        apps: Arc::new(MacApps),
        overlay: Box::new(MacOverlay::new(main)),
        session: Box::new(MacSession::default()),
        shortcuts: Box::new(MacShortcuts::new(main)),
        files: Some((AppId("com.apple.finder".into()), "Finder".into())),
        // Making them opens nothing and asks for nothing.
        voice: Some(VoiceParts { sound: Arc::new(MacSound::default()), listener: Box::new(MacListener::default()), speaker: Box::new(MacSpeaker::default()) }),
    })
}

pub fn shelf(settings: &Settings) -> Shelf {
    let kept = settings.clone();
    let cages = Arc::new(MacCages::new(helper("helios-guard")));
    let keeper = Keeper::new(cages.clone(), helper("llama-server"), paths::run(), move |model| shelf::fits(&MacComputer, &kept, model));
    let fetch = Arc::new(CagedFetch { cages, program: helper("helios-download") });
    Shelf::new(Library::usual(), keeper, Arc::new(MacComputer), fetch, settings.clone())
}

/// A server the user may connect under Advanced. Off until they do.
fn outside(job: Job, settings: &Settings) -> Outside {
    let cages = Arc::new(MacCages::new(helper("helios-guard")));
    Outside::new(job, cages, helper("helios-connect"), settings.clone(), Arc::new(Keychain::new("io.github.noahahoward.helios")))
}

pub fn engines(settings: &Settings, keeper: Keeper) -> Engines {
    Engines::new(keeper, outside(Job::Model, settings))
}

pub fn outside_search(settings: &Settings) -> Outside {
    outside(Job::Search, settings)
}

pub fn search() -> Search {
    let cages = Arc::new(MacCages::new(helper("helios-guard")));
    let fetch = Arc::new(CagedFetch { cages: cages.clone(), program: helper("helios-download") });
    Search::new(cages, fetch, Arc::new(MacComputer), paths::support().join("Search"), paths::run().join("search"))
}

pub fn hands(settings: &Settings, search: Search, ring: impl Fn(String) + Send + Sync + 'static) -> Arc<AppHands> {
    Arc::new(AppHands::new(Arc::new(MacApps), Arc::new(MacComputer), search, settings.clone(), ring))
}
