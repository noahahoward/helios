use crate::text;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{
    App, AppId, Apps, Browsers,
    window::{Area, is_own},
};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSArray, NSBundle, NSURL};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime},
};

/// Which apps run and which are installed.
#[derive(Clone, Copy, Default)]
pub struct MacApps;

fn describe(app: &NSRunningApplication) -> Option<App> {
    let id = app.bundleIdentifier()?.to_string();
    let name = app.localizedName().map_or_else(|| id.clone(), |name| name.to_string());
    let file = app.bundleURL().and_then(|url| url.path()).and_then(|path| Some(Path::new(&path.to_string()).file_stem()?.to_string_lossy().into_owned()));
    let name = whole_name(name, file);
    Some(App { pid: app.processIdentifier().try_into().ok()?, id: AppId(id), name })
}

/// Some apps call themselves by half of their name while they run: "Code" is Visual Studio Code. In the list of installed apps, in the Finder and in the mouth of the user it has all of it.
fn whole_name(name: String, file: Option<String>) -> String {
    let is_part = |file: &String| file.len() > name.len() && file.split(' ').any(|word| word == name);
    file.filter(is_part).unwrap_or(name)
}

fn running(app: &App) -> Result<objc2::rc::Retained<NSRunningApplication>> {
    let gone = || Problem::about(ErrorCode::AppNotFound, &app.name);
    NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid.try_into().map_err(|_| gone())?).ok_or_else(gone)
}
/// Asked anew each time: macOS keeps nothing of an app that has ended.
pub(crate) fn runs(app: &App) -> bool {
    autoreleasepool(|_| running(app).is_ok_and(|app| !app.isTerminated()))
}

const FOLDERS: [&str; 4] = ["/Applications", "/Applications/Utilities", "/System/Applications", "/System/Applications/Utilities"];

impl MacApps {
    fn wait_for_front(&self, pid: u32, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        while self.front().is_none_or(|front| front.pid != pid) {
            if Instant::now() > end {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }
}

/// Whether the app is made of Chromium, like most browsers and everything made with Electron: they all bring the same helper.
pub(crate) fn shows_pages_only_when_asked(app: &App) -> bool {
    autoreleasepool(|_| {
        let place = running(app).ok()?.bundleURL()?.path()?.to_string();
        let mut parts = Path::new(&place).join("Contents/Frameworks").read_dir().ok()?.flatten();
        Some(parts.any(|part| part.path().join("Helpers/chrome_crashpad_handler").exists()))
    })
    .unwrap_or(false)
}

/// Whoever fills in passwords for other apps brings an extension for it, and says so in there. A problem if something is there
/// and cannot be read.
fn hands_out_passwords(app: &Path) -> io::Result<bool> {
    // What is not there says nothing.
    fn there<T>(read: io::Result<T>) -> io::Result<Option<T>> {
        match read {
            Err(problem) if matches!(problem.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
            read => read.map(Some),
        }
    }
    let list = |folder: PathBuf| -> io::Result<Vec<PathBuf>> {
        there(folder.read_dir())?.into_iter().flatten().map(|entry| entry.map(|entry| entry.path())).collect()
    };
    // Apps made for the iPhone lie in a wrapping and have no folder "Contents".
    let mut apps = vec![app.to_path_buf()];
    apps.extend(list(app.join("Wrapper"))?.into_iter().filter(|part| part.extension().is_some_and(|kind| kind == "app")));
    for app in apps {
        for folder in ["Contents/PlugIns", "Contents/Extensions", "PlugIns", "Extensions"] {
            for extension in list(app.join(folder))? {
                for about in ["Contents/Info.plist", "Info.plist"] {
                    let about = there(std::fs::read(extension.join(about)))?.unwrap_or_default();
                    if about.windows(PASSWORDS.len()).any(|part| part == PASSWORDS) {
                        return Ok(true);
                    }
                }
            }
        }
    }
    Ok(false)
}
/// Stands as it is in both forms of such a file, the written one and the packed one.
const PASSWORDS: &[u8] = b"com.apple.authentication-services-credential-provider";

impl Browsers for MacApps {
    fn usual(&self) -> Option<AppId> {
        autoreleasepool(|_| {
            let page = NSURL::URLWithString(&text("https://example.com"))?;
            let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&page)?;
            NSBundle::bundleWithURL(&app)?.bundleIdentifier().map(|id| AppId(id.to_string()))
        })
    }
    fn program(&self, app: &Path) -> Option<PathBuf> {
        autoreleasepool(|_| NSBundle::bundleWithPath(&text(&app.to_string_lossy()))?.executablePath().map(|path| path.to_string().into()))
    }
}

impl Apps for MacApps {
    fn front(&self) -> Option<App> {
        autoreleasepool(|_| describe(&*NSWorkspace::sharedWorkspace().frontmostApplication()?))
    }

    fn running(&self) -> Vec<App> {
        autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace().runningApplications().iter().filter_map(|app| describe(&app)).filter(|app| !is_own(app.pid)).collect()
        })
    }

    fn runs(&self, app: &App) -> bool {
        runs(app)
    }

    fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
        let own = std::env::home_dir().map(|home| home.join("Applications"));
        let folders = FOLDERS.iter().map(PathBuf::from).chain(own).chain([PathBuf::from("/System/Library/CoreServices/Finder.app/..")]);
        let mut found = vec![];
        for entry in folders.filter_map(|folder| folder.read_dir().ok()).flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|kind| kind == "app") && (!path.starts_with("/System/Library/CoreServices") || path.ends_with("Finder.app")) {
                let id = autoreleasepool(|_| NSBundle::bundleWithPath(&text(&path.to_string_lossy()))?.bundleIdentifier().map(|id| id.to_string()));
                let name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                found.extend(id.map(|id| (AppId(id), name, path)));
            }
        }
        found
    }

    fn quit(&self, app: &App) -> Result<()> {
        if running(app)?.terminate() { Ok(()) } else { Err(Problem::new(ErrorCode::Unsupported)) }
    }

    fn force_quit(&self, app: &App) -> Result<()> {
        if running(app)?.forceTerminate() { Ok(()) } else { Err(Problem::new(ErrorCode::Unsupported)) }
    }

    fn activate(&self, app: &App) -> Result<()> {
        #[allow(deprecated)] // the new way refuses to work while Helios is not in front itself
        running(app)?.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
        if self.wait_for_front(app.pid, Duration::from_millis(250)) {
            return Ok(());
        }
        // macOS does not let every app push itself forward. The permission to use apps includes this.
        crate::reader::bring_forward(app.pid);
        if self.wait_for_front(app.pid, Duration::from_millis(500)) { Ok(()) } else { Err(Problem::about(ErrorCode::AppDidNotOpen, &app.name)) }
    }

    fn open(&self, id: &AppId) -> Result<App> {
        let missing = || Problem::about(ErrorCode::AppNotFound, &id.0);
        let find = || self.running().into_iter().find(|app| app.id == *id);
        // With a window of Helios' own the same browser runs twice, and the system would take either. If the user's own copy does not
        // run, a new one is started, and if it does, that one is meant.
        let has_own = NSWorkspace::sharedWorkspace().runningApplications().iter().filter_map(|app| describe(&app)).any(|app| app.id == *id && is_own(app.pid));
        if has_own && let Some(app) = find() {
            return self.activate(&app).map(|()| app);
        }
        autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let url = workspace.URLForApplicationWithBundleIdentifier(&text(&id.0)).ok_or_else(missing)?;
            let configuration = NSWorkspaceOpenConfiguration::configuration();
            configuration.setActivates(true);
            configuration.setCreatesNewApplicationInstance(has_own);
            workspace.openApplicationAtURL_configuration_completionHandler(&url, &configuration, None);
            Ok(())
        })?;
        let end = Instant::now() + Duration::from_secs(8);
        while Instant::now() < end {
            if let Some(app) = find()
                && self.wait_for_front(app.pid, Duration::from_millis(500))
            {
                return Ok(app);
            }
            thread::sleep(Duration::from_millis(20));
        }
        Err(Problem::about(ErrorCode::AppDidNotOpen, find().map_or_else(|| id.0.clone(), |app| app.name)))
    }

    fn arrange(&self, app: &App, to: Area) -> Result<bool> {
        crate::reader::arrange(app, to)
    }

    fn open_file(&self, path: &Path) -> Result<()> {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        if !path.exists() {
            return Err(Problem::about(ErrorCode::FileNotFound, name));
        }
        let opened = autoreleasepool(|_| NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&text(&path.to_string_lossy()))));
        if opened { Ok(()) } else { Err(Problem::about(ErrorCode::AppDidNotOpen, name)) }
    }

    fn open_page(&self, address: &str) -> Result<()> {
        // Other kinds of addresses can start programs or change settings.
        let opened = address.starts_with("https://")
            && autoreleasepool(|_| NSURL::URLWithString(&text(address)).is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url)));
        if opened { Ok(()) } else { Err(Problem::about(ErrorCode::AppDidNotOpen, "The browser")) }
    }

    fn open_page_in(&self, browser: &App, address: &str) -> Result<()> {
        let failed = || Problem::about(ErrorCode::AppDidNotOpen, &browser.name);
        autoreleasepool(|_| {
            let place = running(browser)?.bundleURL().ok_or_else(failed)?;
            let page = NSURL::URLWithString(&text(address)).filter(|_| address.starts_with("https://")).ok_or_else(failed)?;
            let configuration = NSWorkspaceOpenConfiguration::configuration();
            configuration.setActivates(true);
            let pages = NSArray::from_retained_slice(&[page]);
            NSWorkspace::sharedWorkspace().openURLs_withApplicationAtURL_configuration_completionHandler(&pages, &place, &configuration, None);
            Ok(())
        })
    }

    fn usual_browser(&self) -> Option<AppId> {
        self.usual()
    }

    /// macOS has no such programs with windows.
    fn is_elevated(&self, _app: &App) -> bool {
        false
    }

    fn keeps_passwords(&self, app: &App) -> bool {
        /// Until the app is replaced by another version of itself.
        static KNOWN: Mutex<BTreeMap<(PathBuf, Option<SystemTime>), bool>> = Mutex::new(BTreeMap::new());
        let place = autoreleasepool(|_| Some(PathBuf::from(running(app).ok()?.bundleURL()?.path()?.to_string())));
        // A helper lies inside the app it belongs to. What belongs to no app at all, such as a tool of the system, has no extensions.
        let whole = place.and_then(|place| place.ancestors().filter(|part| part.extension().is_some_and(|kind| kind == "app")).last().map(PathBuf::from));
        let Some(whole) = whole else { return false };
        let changed = [whole.join("Contents"), whole.clone()].iter().find_map(|part| part.metadata().ok()?.modified().ok());
        let key = (whole, changed);
        let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(answer) = known.get(&key) {
            return *answer;
        }
        match hands_out_passwords(&key.0) {
            Ok(answer) => *known.entry(key).or_insert(answer),
            Err(_) => true, // nobody can say, so it stays hidden, and the next time it is looked at again
        }
    }
}

/// The Helios that was there first opens its window, as if its icon had been clicked.
pub fn show_the_first() {
    autoreleasepool(|_| {
        let me = NSRunningApplication::currentApplication();
        let Some(id) = me.bundleIdentifier() else { return };
        let others = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
        if let Some(place) = others.iter().find(|app| app.processIdentifier() != me.processIdentifier()).and_then(|app| app.bundleURL()) {
            NSWorkspace::sharedWorkspace().openURL(&place);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_runs_is_called_as_in_the_list_of_apps() {
        let whole = |name: &str, file: &str| whole_name(name.into(), Some(file.into()));
        assert_eq!(whole("Code", "Visual Studio Code"), "Visual Studio Code");
        assert_eq!(whole("Rechner", "Calculator"), "Rechner", "the name in the language of the user");
        assert_eq!((whole("Safari", "Safari"), whole("Code", "Xcode"), whole_name("Tool".into(), None)), ("Safari".into(), "Code".into(), "Tool".into()));
    }
    use std::fs;

    #[test]
    fn whoever_hands_out_passwords_is_known_by_what_it_brings() {
        let folder = std::env::temp_dir().join(format!("helios-apps-{}", std::process::id()));
        let app = |name: &str, place: &str, point: &str| {
            let app = folder.join(name);
            fs::create_dir_all(app.join(place)).unwrap();
            fs::write(app.join(place).join("Info.plist"), format!("<key>NSExtensionPointIdentifier</key><string>{point}</string>")).unwrap();
            app
        };
        let fills = "com.apple.authentication-services-credential-provider-ui";
        assert!(hands_out_passwords(&app("Vault.app", "Contents/PlugIns/Fill.appex/Contents", fills)).unwrap());
        assert!(hands_out_passwords(&app("Other.app", "Contents/Extensions/Fill.appex/Contents", fills)).unwrap());
        app("Phone.app", "Wrapper/Vault.app/PlugIns/Fill.appex", fills);
        assert!(hands_out_passwords(&folder.join("Phone.app")).unwrap(), "made for the iPhone");
        let notes = app("Notes.app", "Contents/PlugIns/Share.appex/Contents", "com.apple.share-services");
        assert!(!hands_out_passwords(&notes).unwrap());
        assert!(!hands_out_passwords(&folder.join("Nowhere.app")).unwrap());
        // What is there and cannot be read may be anything.
        let locked = notes.join("Contents/PlugIns");
        let may = |mode| fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        may(0o000);
        assert!(hands_out_passwords(&notes).is_err());
        may(0o755);
        fs::remove_dir_all(folder).unwrap();
    }
}
