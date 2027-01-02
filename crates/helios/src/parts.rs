//! The parts for macOS, put together.
use helios_agent::{
    Approvals, Eyes, Screen,
    act::{Hand, Leads},
    history::History,
};
use helios_core::{Arbiter, Settings, StopSignal, paths};
use helios_engine::{Dictation, Engines, Keeper, Speech};
use helios_fast::{Fingers, Takeover};
use helios_mac::{
    Keychain, MacApps, MacCages, MacCamera, MacComputer, MacDesk, MacFeed, MacInput, MacListener, MacMarks, MacOverlay, MacReader, MacSession, MacShortcuts,
    MacSound, MacSpeaker, MacSurroundings,
};
use helios_models::{CagedFetch, Library, Outside, Search, outside::Job};
use helios_platform::AppId;
use helios_ui::{AppHands, Knows, Shelf, System, VoiceParts, languages, shelf};
use helios_voice::{Acquaintance, Knowing};
use std::{path::PathBuf, rc::Rc, sync::Arc};

/// A program that belongs to Helios: inside the app, or beside this program while it is being developed.
/// What comes along inside the app besides programs.
fn resources() -> PathBuf {
    let own = std::env::current_exe().and_then(|path| path.canonicalize()).unwrap_or_default();
    let inside = own.parent().unwrap_or(&own).join("../Resources");
    // The address of a page in there is compared with what the browser makes of it, and that has no "..".
    inside.canonicalize().unwrap_or(inside)
}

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

/// Only an app can renew itself, and only one with the script for it inside.
fn updater() -> Option<helios_ui::update::Updater> {
    let own = std::env::current_exe().and_then(|path| path.canonicalize()).ok()?;
    let app = own.ancestors().find(|folder| folder.extension().is_some_and(|kind| kind == "app"))?;
    helios_ui::update::Updater::new(app.into(), paths::logs().join("update.log"), env!("CARGO_PKG_VERSION"))
}

/// Only the Helios that people use. One that is being developed keeps its files elsewhere, and the script would take away those of the
/// other one.
fn leaver() -> Option<helios_ui::Leaver> {
    let own = std::env::current_exe().and_then(|path| path.canonicalize()).ok()?;
    let app = own.ancestors().find(|folder| folder.extension().is_some_and(|kind| kind == "app"))?;
    let script = app.join("Contents/Resources/uninstall.sh");
    (!cfg!(debug_assertions) && script.is_file()).then(|| helios_ui::Leaver { script, app: app.into(), models: paths::models() })
}

/// Whether an unused model may stay in memory right now.
fn has_plenty() -> bool {
    helios_models::memory::is_plenty(helios_platform::Computer::memory(&MacComputer))
}

fn microphone() -> Arc<dyn helios_platform::Sound> {
    #[cfg(debug_assertions)]
    if let Some(file) = crate::from_file::FromFile::wanted() {
        return Arc::new(file);
    }
    Arc::new(MacSound::default())
}

/// The dictation of macOS listens until the user has fetched the model that does it better.
pub fn voice(settings: &Settings) -> VoiceParts {
    let cages = Arc::new(MacCages::new(helper("helios-guard")));
    let kept = settings.clone();
    let fits = move |model: &helios_engine::Model| shelf::fits(&MacComputer, &kept, model).map(|_| shelf::DICTATION_CONTEXT);
    let keeper = Keeper::new(cages.clone(), helper("llama-server"), paths::run().join("ear"), fits).with_stay(has_plenty);
    let fetch = Arc::new(CagedFetch { cages: cages.clone(), program: helper("helios-download") });
    let dictation = Shelf::dictation(Library::usual(), keeper.clone(), Arc::new(MacComputer), fetch.clone(), settings.clone());
    let kept = settings.clone();
    let fits = move |model: &helios_engine::Model| shelf::fits(&MacComputer, &kept, model).map(|_| shelf::SPEAKING_CONTEXT);
    let speaks = Keeper::new(cages.clone(), helper("llama-server"), paths::run().join("say"), fits);
    // Runs inside Helios and not in an engine, so nothing is ever started here.
    let nowhere = Keeper::new(cages.clone(), helper("llama-server"), paths::run().join("who"), |_| Ok(0));
    let knows = Knows {
        shelf: Shelf::voiceprint(Library::usual(), nowhere, Arc::new(MacComputer), fetch.clone(), settings.clone()),
        who: Acquaintance::default(),
        file: paths::support().join("voiceprint.txt"),
    };
    let mouth = Shelf::voices(Library::usual(), speaks.clone(), Arc::new(MacComputer), fetch, settings.clone());
    let toned = settings.clone();
    // The first one goes to the dictation of macOS, which listens for one language only.
    let chosen = settings.clone();
    let system = MacListener::choosing(move || languages::chosen(&chosen).into_iter().next());
    let kept = settings.clone();
    VoiceParts {
        sound: microphone(),
        listener: Box::new(Knowing::new(
            Box::new(Dictation::new(keeper, Box::new(system), move || languages::spoken(&kept, &helios_mac::languages()))),
            knows.who.clone(),
        )),
        languages: helios_mac::languages(),
        speaker: Box::new(Speech::new(speaks, Box::new(MacSpeaker::default()), move |model| helios_ui::tone(&toned, model))),
        dictation: Some(dictation),
        mouth: Some(mouth),
        knows: Some(knows),
    }
}

pub fn system(settings: &Settings) -> Result<System, &'static str> {
    let main = objc2::MainThreadMarker::new().ok_or("Helios has to start on the main thread")?;
    Ok(System {
        desk: Rc::new(MacDesk::new(main)),
        permissions: helios_mac::permissions(),
        apps: Arc::new(MacApps),
        overlay: Box::new(MacOverlay::new(main)),
        session: Box::new(MacSession::default()),
        shortcuts: Box::new(MacShortcuts::new(main)),
        files: Some((AppId("com.apple.finder".into()), "Finder".into())),
        reader: Some(Arc::new(MacReader::default())),
        // Making them opens nothing and asks for nothing.
        voice: Some(voice(settings)),
        pointer: Some(pointer(settings)),
        camera: Some(Arc::new(MacCamera::default())),
        updater: updater(),
        leaver: leaver(),
        marks: Some((Box::new(MacMarks::new(main)), Arc::new(helios_mac::marks_width), Arc::new(MacSurroundings))),
    })
}

pub fn history() -> History {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs() as i64);
    History::open(&paths::support().join("history.jsonl"), now)
}

pub fn computer() -> Arc<dyn helios_platform::Computer> {
    Arc::new(MacComputer)
}

/// The version of the system and the model of the Mac, for the report of a bug. Read from the files of the system, because
/// Helios starts no other programs.
pub fn about() -> Vec<String> {
    let value = |file: &str, key: &str| {
        let text = std::fs::read_to_string(file).ok()?;
        let after = text.split_once(&format!("<key>{key}</key>"))?.1.trim_start().strip_prefix("<string>")?;
        Some(after.split_once('<')?.0.to_string())
    };
    let system = value("/System/Library/CoreServices/SystemVersion.plist", "ProductVersion");
    let model = value("/Library/Preferences/SystemConfiguration/preferences.plist", "Model");
    let unknown = || "unknown".to_string();
    vec![format!("macOS {}", system.unwrap_or_else(unknown)), format!("Model {}", model.unwrap_or_else(unknown))]
}

pub fn shelf(settings: &Settings) -> Shelf {
    let kept = settings.clone();
    let cages = Arc::new(MacCages::new(helper("helios-guard")));
    let keeper = Keeper::new(cages.clone(), helper("llama-server"), paths::run(), move |model| shelf::fits(&MacComputer, &kept, model))
        .with_beside()
        .with_stay(has_plenty);
    let fetch = Arc::new(CagedFetch { cages, program: helper("helios-download") });
    Shelf::new(Library::usual(), keeper, Arc::new(MacComputer), fetch, settings.clone()).with_thinking(thinker())
}

/// The model that finds places in a picture. There is one engine for it, whoever asks.
pub fn pointer(settings: &Settings) -> Shelf {
    static POINTER: std::sync::OnceLock<Shelf> = std::sync::OnceLock::new();
    let new = || {
        let cages = Arc::new(MacCages::new(helper("helios-guard")));
        let fits = |model: &helios_engine::Model| shelf::fits_beside(&MacComputer, model).map(|context| context.min(shelf::POINTING_CONTEXT));
        let keeper = Keeper::new(cages.clone(), helper("llama-server"), paths::run().join("p"), fits);
        let fetch = Arc::new(CagedFetch { cages, program: helper("helios-download") });
        Shelf::pointing(Library::usual(), keeper, Arc::new(MacComputer), fetch, settings.clone())
    };
    POINTER.get_or_init(new).clone()
}

/// Holds the model that is asked about hard jobs. It loads only what fits, and with no more memory for talk than it needs.
fn thinker() -> Keeper {
    let cages = Arc::new(MacCages::new(helper("helios-guard")));
    let fits = |model: &helios_engine::Model| shelf::fits_beside(&MacComputer, model).map(|context| context.min(shelf::THINKING_CONTEXT));
    Keeper::new(cages, helper("llama-server"), paths::run().join("t"), fits) // a socket path has little room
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
    Arc::new(
        AppHands::new(Arc::new(MacApps), Arc::new(MacComputer), search, settings.clone(), ring)
            .with_files(Arc::new(helios_mac::MacFiles))
            .with_changes(Arc::new(helios_mac::MacChanges)),
    )
}

/// Plays games it knows in a browser window of its own.
pub fn arcade(input: Arc<MacInput>) -> helios_fast::Arcade {
    let run = paths::run().join("play");
    helios_fast::own::remove_leftovers(&run);
    helios_fast::Arcade::new(Arc::new(MacCages::new(helper("helios-guard"))), Arc::new(MacApps), Arc::new(MacApps), input, run)
        .with_pages(resources().join("Play"))
        .with_eyes(Arc::new(MacReader::default()), Arc::new(MacFeed::default()))
}

/// Mouse and keyboard. On the main thread, because only there macOS tells which key has which letter.
pub fn input() -> Result<Arc<MacInput>, &'static str> {
    Ok(Arc::new(MacInput::new(objc2::MainThreadMarker::new().ok_or("Helios has to start on the main thread")?)))
}

/// Whether a hand on the mouse means that the user takes over. Not while they answer a card, and not in the moment after.
fn watches(approvals: Approvals) -> impl Fn() -> bool + Send + Sync {
    move || !approvals.is_in_use()
}

/// What it takes to work in apps.
pub fn screen(
    settings: &Settings,
    input: Arc<MacInput>,
    signal: &StopSignal,
    approvals: Approvals,
    arbiter: Arbiter,
    cursor: Option<Arc<dyn Leads>>,
) -> Screen {
    let fingers = Arc::new(Fingers::new(input.clone(), arbiter.clone()));
    let kept = settings.clone();
    let named = settings.clone();
    let logins = helios_agent::Logins::new(move || kept.get(&helios_core::settings::FILLS_LOGINS), move || named.get(&helios_core::settings::LOGIN_KEYS));
    let keeps = logins.clone();
    fingers.keep_back(move |keys| keeps.keeps(&MacApps, keys));
    // Whatever holds Helios also takes its hands off the keys, on the thread that holds it.
    let held = fingers.clone();
    arbiter.on_change(move |hold| {
        if hold.is_some_and(|hold| hold != helios_core::Hold::Voice) {
            held.let_go();
        }
    });
    let takeover = Takeover::new(input, fingers.clone(), arbiter.clone(), watches(approvals.clone()));
    // Runs only while a model that sees works in an app, and asks for its permission only then.
    let eyes = Eyes::new(Arc::new(MacFeed::default()), helios_mac::permissions(), &arbiter, signal);
    let kept = settings.clone();
    approvals.free_if(move || kept.get(&helios_core::settings::FULL_AUTONOMY));
    let kept = settings.clone();
    approvals.ask_always_if(move || kept.get(&helios_core::settings::ASKS_ALWAYS));
    let finds_with = settings.clone();
    let settings = settings.clone();
    let hand = Hand {
        cursor,
        reader: Arc::new(MacReader::default()),
        apps: Arc::new(MacApps),
        around: Arc::new(MacSurroundings),
        fingers,
        approvals,
        arbiter,
        signal: signal.clone(),
        goes_along: Arc::new(move || settings.get(&helios_core::settings::POINTER_GOES_ALONG)),
        own_pid: std::process::id(),
        typed_over: Default::default(),
        signed_in: Default::default(),
        logins,
        allowance: helios_agent::Allowance::new(helios_mac::permissions()),
    };
    let finder = helios_agent::finder::Pointer::new(pointer(&finds_with).keeper().clone());
    Screen {
        hand,
        takeover: Some(Arc::new(takeover)),
        eyes: Some(Arc::new(eyes)),
        finder: Some(Arc::new(finder)),
        looker: Some(helios_agent::lookup::Looker::new(Arc::new(helios_mac::preview))),
    }
}

/// What finds a moment in a film file.
pub fn cinema() -> helios_agent::Cinema {
    helios_agent::Cinema { films: std::sync::Arc::new(helios_mac::MacFilms), jpeg: std::sync::Arc::new(helios_mac::jpeg) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_agent::approval::{Question, Reply};
    use std::{thread, time::Duration};

    #[test]
    fn the_system_tells_about_itself() {
        let about = about();
        assert!(about[0].starts_with("macOS 2") && about[1].starts_with("Model Mac"), "{about:?}");
    }

    /// The hand that has just pressed "Allow" still moves. That is no reason to stop what was allowed.
    #[test]
    fn answering_a_card_is_not_taking_over() {
        let signal = StopSignal::default();
        let approvals = Approvals::new(signal.clone());
        let (watches, asks, stop) = (watches(approvals.clone()), approvals.clone(), signal.token());
        assert!(watches());
        let asking = thread::spawn(move || asks.question(Question { text: "Which one?".into(), options: vec![] }, stop));
        while approvals.card().is_none() {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(!watches(), "while it is open");
        approvals.reply(approvals.card().unwrap().number, Reply::Words("this".into()));
        asking.join().unwrap();
        assert!(!approvals.is_open() && !watches(), "right after it");
        thread::sleep(helios_core::tunables::AFTER_CARD);
        assert!(watches());
    }
}
