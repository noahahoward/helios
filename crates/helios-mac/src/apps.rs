use crate::text;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{App, AppId, Apps, Browsers};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSBundle, NSURL};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

/// Which apps run and which are installed.
#[derive(Clone, Copy, Default)]
pub struct MacApps;

fn describe(app: &NSRunningApplication) -> Option<App> {
    let id = app.bundleIdentifier()?.to_string();
    let name = app.localizedName().map_or_else(|| id.clone(), |name| name.to_string());
    Some(App { pid: app.processIdentifier().try_into().ok()?, id: AppId(id), name })
}

fn running(app: &App) -> Result<objc2::rc::Retained<NSRunningApplication>> {
    let gone = || Problem::about(ErrorCode::AppNotFound, &app.name);
    NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid.try_into().map_err(|_| gone())?).ok_or_else(gone)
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

/// Whoever fills in passwords for other apps brings an extension for it, and says so in there.
fn hands_out_passwords(app: &Path) -> bool {
    let point = |extension: PathBuf| {
        let about = std::fs::read(extension.join("Contents/Info.plist")).ok()?;
        Some(about.windows(PASSWORDS.len()).any(|part| part == PASSWORDS))
    };
    let folders = ["Contents/PlugIns", "Contents/Extensions"].into_iter().filter_map(|folder| app.join(folder).read_dir().ok());
    folders.flatten().flatten().any(|entry| point(entry.path()).unwrap_or(false))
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
        autoreleasepool(|_| NSWorkspace::sharedWorkspace().runningApplications().iter().filter_map(|app| describe(&app)).collect())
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
        autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let url = workspace.URLForApplicationWithBundleIdentifier(&text(&id.0)).ok_or_else(missing)?;
            let configuration = NSWorkspaceOpenConfiguration::configuration();
            configuration.setActivates(true);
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

    /// macOS has no such programs with windows.
    fn is_elevated(&self, _app: &App) -> bool {
        false
    }

    fn keeps_passwords(&self, app: &App) -> bool {
        static KNOWN: Mutex<BTreeMap<PathBuf, bool>> = Mutex::new(BTreeMap::new());
        let place = autoreleasepool(|_| Some(PathBuf::from(running(app).ok()?.bundleURL()?.path()?.to_string())));
        // A helper lies inside the app it belongs to.
        let whole = place.and_then(|place| place.ancestors().filter(|part| part.extension().is_some_and(|kind| kind == "app")).last().map(PathBuf::from));
        let Some(whole) = whole else { return false };
        let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
        *known.entry(whole).or_insert_with_key(|whole| hands_out_passwords(whole))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(hands_out_passwords(&app("Vault.app", "Contents/PlugIns/Fill.appex/Contents", fills)));
        assert!(hands_out_passwords(&app("Other.app", "Contents/Extensions/Fill.appex/Contents", fills)));
        assert!(!hands_out_passwords(&app("Notes.app", "Contents/PlugIns/Share.appex/Contents", "com.apple.share-services")));
        assert!(!hands_out_passwords(&folder.join("Nowhere.app")));
        fs::remove_dir_all(folder).unwrap();
    }
}
