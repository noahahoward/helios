//! What Helios does for a model that talks: opens apps and pages, reminds, remembers. Which of it is allowed has been decided
//! before, in `helios-agent`.
use helios_agent::{answers::Hands, tools::Tool};
use helios_core::{ErrorCode, Problem, Result, Settings, settings::USER_NOTES};
use helios_models::{Search, search::Hit};
use helios_platform::{AppId, Apps, Computer};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

/// Characters of all notes together. The oldest go first.
const MOST_NOTES: usize = 4000;

type Ring = Arc<dyn Fn(String) + Send + Sync>;

pub struct AppHands {
    apps: Arc<dyn Apps>,
    computer: Arc<dyn Computer>,
    search: Search,
    settings: Settings,
    /// Runs when a timer is over, on any thread.
    ring: Ring,
    /// One minute. Shorter in tests.
    minute: Duration,
    /// So that two notes at once do not overwrite each other.
    notes: Mutex<()>,
}

impl AppHands {
    pub fn new(apps: Arc<dyn Apps>, computer: Arc<dyn Computer>, search: Search, settings: Settings, ring: impl Fn(String) + Send + Sync + 'static) -> Self {
        Self { apps, computer, search, settings, ring: Arc::new(ring), minute: Duration::from_secs(60), notes: Mutex::default() }
    }

    fn installed(&self) -> Vec<(AppId, String)> {
        self.apps.installed().into_iter().map(|(id, name, _)| (id, name)).collect()
    }
}

/// The app somebody means: exactly this name, or the only one that begins with it or has it as a word.
fn find<'a>(name: &str, apps: &'a [(AppId, String)]) -> Option<&'a (AppId, String)> {
    let name = name.trim().to_lowercase();
    let name = name.strip_suffix(".app").unwrap_or(&name);
    let only = |fits: &dyn Fn(&str) -> bool| {
        let mut found = apps.iter().filter(|(_, app)| fits(&app.to_lowercase()));
        found.next().filter(|_| found.next().is_none())
    };
    if name.is_empty() {
        return None;
    }
    apps.iter()
        .find(|(_, app)| app.to_lowercase() == name)
        .or_else(|| only(&|app| app.starts_with(name)))
        .or_else(|| only(&|app| app.split(' ').any(|word| word == name)))
}

/// What a search found, for the model.
fn found(hits: &[Hit]) -> String {
    if hits.is_empty() {
        return "Nothing was found. Try other words, or say that you found nothing.".into();
    }
    let hit = |(number, hit): (usize, &Hit)| {
        let more = if hit.text.is_empty() { String::new() } else { format!("\nFrom the page:\n{}", hit.text) };
        format!("{}. {}\n{}\n{}{more}", number + 1, hit.title, hit.address, hit.snippet)
    };
    hits.iter().enumerate().map(hit).collect::<Vec<_>>().join("\n\n")
}

impl Hands for AppHands {
    fn tools(&self) -> Vec<Tool> {
        vec![Tool::Calculate, Tool::OpenApp, Tool::OpenPage, Tool::Timer, Tool::Remember, Tool::Search]
    }

    fn find_app(&self, name: &str) -> Option<String> {
        find(name, &self.installed()).map(|(_, name)| name.clone())
    }

    fn open_app(&self, name: &str) -> Result<String> {
        let apps = self.installed();
        let (id, name) = apps.iter().find(|(_, app)| app == name).ok_or_else(|| Problem::about(ErrorCode::AppNotFound, name))?;
        self.apps.open(id)?;
        Ok(format!("{name} is open and in front."))
    }

    fn open_page(&self, address: &str) -> Result<String> {
        self.apps.open_page(address)?;
        Ok("The page is open in the user's browser.".into())
    }

    fn timer(&self, minutes: u32, about: &str) -> Result<String> {
        let (ring, about, time) = (self.ring.clone(), about.trim().to_string(), self.minute * minutes);
        thread::spawn(move || {
            thread::sleep(time);
            ring(about);
        });
        Ok(format!("The user will be reminded in {minutes} minutes, if Helios is still running then."))
    }

    fn remember(&self, text: &str) -> Result<String> {
        let _one_at_a_time = self.notes.lock().unwrap_or_else(|broken| broken.into_inner());
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let old = self.settings.get(&USER_NOTES);
        let mut lines: Vec<_> = old.lines().filter(|old| *old != line).chain([line.as_str()]).collect();
        while lines.iter().map(|line| line.chars().count() + 1).sum::<usize>() > MOST_NOTES && lines.len() > 1 {
            lines.remove(0);
        }
        let saved = self.settings.set(&USER_NOTES, &lines.join("\n"));
        Ok(if saved.is_ok() { "It is noted. The user finds it under their account." } else { "It is noted, but only until Helios quits." }.into())
    }

    fn search(&self, query: &str, is_stopped: &dyn Fn() -> bool) -> Result<String> {
        Ok(found(&self.search.search(query, is_stopped)?))
    }

    fn now(&self) -> String {
        self.computer.now().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::App;
    use helios_test::{FakeApps, FakeComputer};
    use std::sync::mpsc;

    fn hands(name: &str) -> (AppHands, Settings, mpsc::Receiver<String>) {
        let settings = Settings::open(&std::env::temp_dir().join(format!("helios-hands-{name}-{}/settings.json", std::process::id())));
        let apps = Arc::new(FakeApps(Mutex::new(App { pid: 1, id: AppId("x".into()), name: "X".into() })));
        let (send, rings) = mpsc::channel();
        let hands = AppHands {
            minute: Duration::from_millis(5),
            ..AppHands::new(apps, Arc::new(FakeComputer), crate::no_search(&std::env::temp_dir()), settings.clone(), move |about| _ = send.send(about))
        };
        (hands, settings, rings)
    }

    #[test]
    fn finds_the_app_that_is_meant() {
        let apps: Vec<_> =
            ["Mail", "Mailbox", "Google Chrome", "Calendar", "Notes", "Visual Studio Code", "Xcode"].map(|name| (AppId(name.into()), name.to_string())).into();
        let found = |name| find(name, &apps).map(|(_, name)| name.as_str());
        assert_eq!(
            [found("mail"), found("Chrome"), found("calen"), found("notes.app"), found("code")],
            [Some("Mail"), Some("Google Chrome"), Some("Calendar"), Some("Notes"), Some("Visual Studio Code")]
        );
        assert_eq!([found("Mai"), found(""), found("Photoshop")], [None, None, None], "never a guess between two");
    }

    #[test]
    fn says_what_was_found_and_where() {
        let hit = |title: &str, text: &str| Hit { title: title.into(), address: "https://a.example/x".into(), snippet: "short".into(), text: text.into() };
        assert_eq!(
            found(&[hit("One", "17 degrees"), hit("Two", "")]),
            "1. One\nhttps://a.example/x\nshort\nFrom the page:\n17 degrees\n\n2. Two\nhttps://a.example/x\nshort"
        );
        assert!(found(&[]).starts_with("Nothing was found"));
        let (hands, ..) = hands("search");
        assert!(hands.tools().contains(&Tool::Search), "otherwise no model ever searches");
        assert_eq!(hands.search("sun", &|| false).unwrap_err().code, ErrorCode::SearchNotInstalled);
        assert_eq!(hands.now(), "Sunday, 1 March 2026, 09:05");
    }

    #[test]
    fn reminds_when_the_time_has_come() {
        let (hands, _, rings) = hands("timer");
        hands.timer(20, " pizza ").unwrap();
        assert!(rings.recv_timeout(Duration::from_millis(50)).is_err());
        assert_eq!(rings.recv_timeout(Duration::from_secs(2)).as_deref(), Ok("pizza"));
    }

    #[test]
    fn remembers_each_thing_once_and_forgets_the_oldest() {
        let (hands, settings, _) = hands("notes");
        for text in ["locker 212", "likes\n tea", "locker 212"] {
            hands.remember(text).unwrap();
        }
        assert_eq!(settings.get(&USER_NOTES), "likes tea\nlocker 212");
        for number in 0..30 {
            hands.remember(&format!("{number} {}", "x".repeat(300))).unwrap();
        }
        let notes = settings.get(&USER_NOTES);
        assert!(notes.chars().count() <= MOST_NOTES && notes.lines().last().unwrap().starts_with("29 ") && !notes.contains("tea"));
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("helios-hands-notes-{}", std::process::id())));
    }
}
