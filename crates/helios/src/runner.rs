//! What the trials do around a case. Nothing is waited for longer than there is a reason to. Debug builds only.
use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// The longest that a wish is listened to before it counts: time enough to start reading ahead. The measured time starts after it, as it did after the words.
const LISTENS: Duration = Duration::from_millis(400);

/// What all models of this program have answered until now: from the kept answers, and by themselves.
pub fn answers() -> (u64, u64) {
    helios_engine::replay::Replay::from_env().map_or((0, 0), |replay| replay.counts())
}

/// Behind the line of a case, if answers are kept.
pub fn replayed_since((replayed, fresh): (u64, u64)) -> String {
    let Some(replay) = helios_engine::replay::Replay::from_env() else { return String::new() };
    let now = replay.counts();
    format!(" | replayed {}, model {}", now.0 - replayed, now.1 - fresh)
}

/// Under the report: such a run proves less, and never counts as a full one.
pub fn mark() -> String {
    let mut mark = String::new();
    if answers().0 > 0 {
        mark += &format!("REPLAYED: {} answers came from the folder and not from the model. This run does not count as a full run.\n", answers().0);
    }
    if kept_pages().is_some() {
        mark += "KEPT PAGES: copies stood in for live pages. This run does not count as a full run.\n";
    }
    mark
}

/// The name of the copy of a page, as `scripts/keep-pages.sh` gives it.
pub fn kept_name(address: &str) -> String {
    let bare = address.split_once("://").map_or(address, |(_, rest)| rest);
    let name: String = bare.chars().map(|sign| if sign.is_ascii_alphanumeric() { sign } else { '-' }).collect();
    format!("{}.html", name.trim_end_matches('-'))
}

/// The first pages of a case as they are to be opened: with `kept`, from the copies in that folder. An error: this case cannot be run from them.
pub fn pages_from(case: &str, pages: &[&str], kept: Option<&Path>) -> Result<Vec<String>, String> {
    let copy = |page: &&str| match kept {
        Some(folder) if page.starts_with("http") => {
            let file = folder.join(kept_name(page));
            if FROM_A_COPY.contains(&case) && file.is_file() { Ok(format!("file://{}", file.display())) } else { Err("needs the live page".to_string()) }
        }
        _ => Ok(page.to_string()),
    };
    pages.iter().map(copy).collect()
}

/// Where the pages are kept that stand in for live ones, if that is wanted. Live is the usual way.
pub fn kept_pages() -> Option<PathBuf> {
    std::env::var_os("HELIOS_KEPT_PAGES").map(PathBuf::from)
}

/// How long it takes to say it, as far as a trial waits for it.
pub fn spoken(words: &str) -> Duration {
    Duration::from_millis(600 + 300 * words.split_whitespace().count() as u64).min(LISTENS)
}

/// Waits until `look` has given the same for `quiet`, and no longer than `limit`. None: it is not there yet. Whether it became still.
pub fn wait_until_still(limit: Duration, quiet: Duration, mut look: impl FnMut() -> Option<String>) -> bool {
    let end = Instant::now() + limit;
    let mut last: Option<(String, Instant)> = None;
    while Instant::now() < end {
        match look() {
            Some(now) if last.as_ref().is_some_and(|(before, _)| *before == now) => {
                if last.as_ref().is_some_and(|(_, since)| since.elapsed() >= quiet) {
                    return true;
                }
            }
            now => last = now.map(|now| (now, Instant::now())),
        }
        thread::sleep((quiet / 4).min(end.saturating_duration_since(Instant::now())));
    }
    false
}

/// Looks at once and then again and again, until it is so or `limit` is over. What was seen last.
pub fn wait_for<T>(limit: Duration, mut look: impl FnMut() -> T, is_so: impl Fn(&T) -> bool) -> T {
    let end = Instant::now() + limit;
    let mut seen = look();
    while !is_so(&seen) && Instant::now() < end {
        thread::sleep(Duration::from_millis(100));
        seen = look();
    }
    seen
}

/// Whether the address bar shows this first page, as far as Chrome shows addresses.
pub fn is_there(page: &str, shown: &str) -> bool {
    if page.starts_with("chrome://") {
        return shown.is_empty();
    }
    // A file is shown with its whole address, a page of the web without its beginning. What the site adds behind its name does not matter.
    let part = match page.strip_prefix("file://") {
        Some(path) => path.split('?').next().and_then(|path| path.rsplit('/').next()),
        None => page.split("://").nth(1).and_then(|rest| rest.split('/').next()).map(|host| host.trim_start_matches("www.")),
    };
    part.is_some_and(|part| !part.is_empty() && shown.contains(part))
}

/// The cases that do as well from a kept copy of their pages: they look at nothing that only the live page has, such as the address of a page that a link leads
/// to, or what a search finds.
const FROM_A_COPY: &[&str] = &["read", "switch-tab", "day-table", "day-edited", "day-section", "day-close"];
/// So many windows are closed at most before the browser is given up: one that stays is one that asks something.
const MOST_WINDOWS: usize = 12;

/// The front window of the browser, as far as it matters for whether it is as new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub tabs: usize,
    /// Left, top, width and height.
    pub place: [i64; 4],
    /// A dialog or a menu is open.
    pub is_asking: bool,
}

/// What is done to the browser that all cases share, so that it can be tried out without one.
pub trait Browsing {
    fn runs(&mut self) -> bool;
    fn start(&mut self) -> Result<(), String>;
    fn end(&mut self);
    /// Closes the front window. False: there was none.
    fn close_window(&mut self) -> Result<bool, String>;
    /// A window of a profile of this name that was never there before: nothing is kept in it, nothing is allowed, and nothing is zoomed.
    fn open_window(&mut self, profile: &str, pages: &[&str]) -> Result<Window, String>;
}

/// One browser for all cases. Before each one it is as new, and if that cannot be had, it is started anew. Nothing of a page is cleared in place:
/// that would take a debugging port, and Helios has none. So each case gets a profile of its own instead.
pub struct OneBrowser<B> {
    pub browser: B,
    is_up: bool,
    profiles: u32,
    /// Why a browser that was running had to go at the last `fresh`. Without this nobody would see that it is started anew each time.
    pub fault: Option<String>,
    /// Where the first window stood. Every later one has to stand there.
    place: Option<[i64; 4]>,
}

impl<B: Browsing> OneBrowser<B> {
    pub fn new(browser: B) -> Self {
        Self { browser, is_up: false, profiles: 0, fault: None, place: None }
    }

    /// A window as new with these pages, for the next case.
    pub fn fresh(&mut self, pages: &[&str]) -> Result<(), String> {
        self.fault = None;
        if self.is_up {
            let renewed = if self.browser.runs() { self.renew(pages) } else { Err("it has died".into()) };
            match renewed {
                Ok(()) => return Ok(()),
                Err(why) => self.fault = Some(why),
            }
        }
        self.spoil();
        self.browser.start()?;
        self.is_up = true;
        self.renew(pages).inspect_err(|_| self.spoil())
    }

    fn renew(&mut self, pages: &[&str]) -> Result<(), String> {
        let mut closed = 0;
        while self.browser.close_window()? {
            closed += 1;
            if closed > MOST_WINDOWS {
                return Err("a window does not close".into());
            }
        }
        self.profiles += 1;
        let window = self.browser.open_window(&format!("case-{}", self.profiles), pages)?;
        if window.tabs != pages.len() {
            return Err(format!("{} tabs for {} pages", window.tabs, pages.len()));
        }
        if window.is_asking {
            return Err("the new window asks something".into());
        }
        let first = *self.place.get_or_insert(window.place);
        if window.place != first {
            return Err(format!("the window stands at {:?} and not at {first:?}", window.place));
        }
        Ok(())
    }

    /// After a case that went wrong nothing of this browser is taken over.
    pub fn spoil(&mut self) {
        if std::mem::take(&mut self.is_up) {
            self.browser.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOMENT: Duration = Duration::from_millis(60);

    /// A browser that keeps things per profile, as Chrome does.
    #[derive(Default)]
    struct Pretend {
        is_running: bool,
        starts: u32,
        /// Profile and tabs of each window, the front one last.
        windows: Vec<(String, usize)>,
        /// What pages and the user have left behind, by profile: cookies, zoom, permissions.
        kept: std::collections::HashMap<String, Vec<&'static str>>,
        /// A window that asks "Leave site?" and does not close.
        holds_on: bool,
        /// The next window stands somewhere else.
        moved: bool,
        /// A bubble in the next window.
        asks: bool,
        steps: Vec<String>,
    }
    impl Browsing for Pretend {
        fn runs(&mut self) -> bool {
            self.is_running
        }
        fn start(&mut self) -> Result<(), String> {
            *self = Self {
                is_running: true,
                starts: self.starts + 1,
                windows: vec![("base".into(), 1)],
                steps: std::mem::take(&mut self.steps),
                ..Self::default()
            };
            self.steps.push("start".into());
            Ok(())
        }
        fn end(&mut self) {
            self.is_running = false;
            self.windows.clear();
            self.steps.push("end".into());
        }
        fn close_window(&mut self) -> Result<bool, String> {
            if self.holds_on {
                return Ok(true);
            }
            let closed = self.windows.pop();
            self.steps.extend(closed.as_ref().map(|(profile, _)| format!("close {profile}")));
            Ok(closed.is_some())
        }
        fn open_window(&mut self, profile: &str, pages: &[&str]) -> Result<Window, String> {
            self.steps.push(format!("open {profile}"));
            self.windows.push((profile.into(), pages.len()));
            let left = if std::mem::take(&mut self.moved) { 40 } else { 0 };
            Ok(Window { tabs: pages.len(), place: [left, 25, 1500, 1000], is_asking: std::mem::take(&mut self.asks) })
        }
    }
    impl Pretend {
        /// What a case in the front window can see of anybody before it.
        fn sees(&self) -> (usize, usize, Vec<&'static str>) {
            let (profile, tabs) = self.windows.last().unwrap();
            (self.windows.len(), *tabs, self.kept.get(profile).cloned().unwrap_or_default())
        }
        /// A case that leaves all it can behind.
        fn dirty(&mut self) {
            let profile = self.windows.last().unwrap().0.clone();
            self.kept.insert(profile.clone(), vec!["cookie", "zoom 150 %", "may notify"]);
            self.windows.last_mut().unwrap().1 += 3;
            self.windows.push((profile, 2));
        }
    }

    #[test]
    fn a_case_sees_nothing_of_the_one_before() {
        let mut one = OneBrowser::new(Pretend::default());
        one.fresh(&["a"]).unwrap();
        assert_eq!(one.browser.sees(), (1, 1, vec![]));
        one.browser.dirty();
        one.fresh(&["b", "c"]).unwrap();
        assert_eq!(one.browser.sees(), (1, 2, vec![]), "one window with the new pages, and nothing kept");
        assert_eq!(one.browser.starts, 1, "and the same browser");
        assert_eq!(one.browser.steps, ["start", "close base", "open case-1", "close case-1", "close case-1", "open case-2"]);
    }

    #[test]
    fn a_browser_that_is_not_clean_or_has_died_is_started_anew() {
        let mut one = OneBrowser::new(Pretend::default());
        one.fresh(&["a"]).unwrap();
        for spoils in [
            (|pretend: &mut Pretend| pretend.holds_on = true) as fn(&mut Pretend),
            |pretend| pretend.is_running = false,
            |pretend| pretend.moved = true,
            |pretend| pretend.asks = true,
        ] {
            let before = one.browser.starts;
            spoils(&mut one.browser);
            one.fresh(&["b"]).unwrap();
            assert_eq!((one.browser.starts, one.browser.sees()), (before + 1, (1, 1, vec![])), "{:?}", one.browser.steps);
            assert!(one.fault.is_some(), "and it is said why");
        }
        let before = one.browser.starts;
        one.spoil();
        assert!(!one.browser.is_running, "a spoiled one goes at once");
        one.fresh(&["c"]).unwrap();
        assert_eq!((one.browser.starts, &one.fault), (before + 1, &None), "that one was wanted");
    }

    #[test]
    fn a_window_that_is_wrong_even_in_a_new_browser_is_no_test() {
        struct Wrong(Pretend);
        impl Browsing for Wrong {
            fn runs(&mut self) -> bool {
                self.0.runs()
            }
            fn start(&mut self) -> Result<(), String> {
                self.0.start()
            }
            fn end(&mut self) {
                self.0.end();
            }
            fn close_window(&mut self) -> Result<bool, String> {
                self.0.close_window()
            }
            fn open_window(&mut self, profile: &str, _: &[&str]) -> Result<Window, String> {
                self.0.open_window(profile, &["one too many", "and another"])
            }
        }
        let mut one = OneBrowser::new(Wrong(Pretend::default()));
        assert!(one.fresh(&["a"]).is_err());
        assert!(!one.browser.0.is_running);
    }

    #[test]
    fn a_kept_copy_stands_in_only_where_the_case_works_from_it() {
        assert_eq!(kept_name("https://en.wikipedia.org/wiki/Tide_pool"), "en-wikipedia-org-wiki-Tide-pool.html");
        assert_eq!(kept_name("https://example.com/"), "example-com.html");
        let folder = std::env::temp_dir().join(format!("helios-kept-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let pages = ["https://en.wikipedia.org/wiki/Tide_pool"];
        assert_eq!(pages_from("read", &pages, None).unwrap(), pages, "the live page is the usual one");
        assert!(pages_from("read", &pages, Some(&folder)).is_err(), "no copy yet");
        std::fs::write(folder.join("en-wikipedia-org-wiki-Tide-pool.html"), "").unwrap();
        let copy = format!("file://{}/en-wikipedia-org-wiki-Tide-pool.html", folder.display());
        assert_eq!(pages_from("read", &pages, Some(&folder)).unwrap(), [copy]);
        assert!(pages_from("follow-link", &pages, Some(&folder)).is_err(), "it looks for the address of the live page");
        assert!(pages_from("ways-docs", &pages, Some(&folder)).is_err(), "it searches a live site, also if there is a copy of its page");
        let ours = ["kinds:player", "chrome://newtab/"];
        assert_eq!(pages_from("day-start", &ours, Some(&folder)).unwrap(), ours, "no live page is in it");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_wish_is_not_spoken_in_full_length() {
        assert_eq!(spoken("mute it"), LISTENS);
        assert_eq!(spoken("Skip to the start of the film."), LISTENS);
    }

    #[test]
    fn waiting_ends_as_soon_as_the_page_is_still() {
        let (began, mut looks) = (Instant::now(), 0);
        let is_still = wait_until_still(Duration::from_secs(5), MOMENT, || {
            looks += 1;
            match looks {
                1 => None,
                2 => Some("half there".into()),
                _ => Some("there".into()),
            }
        });
        assert!(is_still && began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert!(looks >= 4, "the same at least twice, a moment apart: {looks}");
    }

    #[test]
    fn a_page_that_never_rests_or_never_comes_gets_the_limit() {
        for mut page in [Box::new(|number: u32| Some(number.to_string())) as Box<dyn Fn(u32) -> Option<String>>, Box::new(|_| None)] {
            let (began, mut number) = (Instant::now(), 0);
            let limit = Duration::from_millis(350);
            assert!(!wait_until_still(limit, MOMENT, || {
                number += 1;
                page(number)
            }));
            assert!(began.elapsed() >= limit && began.elapsed() < Duration::from_secs(2));
            _ = &mut page;
        }
    }

    #[test]
    fn the_result_is_looked_for_at_once_and_then_often() {
        let began = Instant::now();
        assert_eq!(wait_for(Duration::from_secs(4), || 7, |seen| *seen == 7), 7);
        assert!(began.elapsed() < Duration::from_millis(50), "the first look comes before any pause");
        let mut number = 0;
        let seen = wait_for(
            Duration::from_secs(4),
            || {
                number += 1;
                number
            },
            |seen| *seen == 3,
        );
        assert!(seen == 3 && began.elapsed() < Duration::from_millis(600), "{:?}", began.elapsed());
        assert_eq!(wait_for(Duration::from_millis(150), || 1, |_| false), 1, "the limit holds");
    }

    #[test]
    fn a_first_page_is_known_by_what_the_address_bar_shows() {
        assert!(is_there("chrome://newtab/", ""));
        assert!(!is_there("chrome://newtab/", "en.wikipedia.org/wiki/Mars"));
        assert!(is_there("https://en.wikipedia.org/wiki/Mars", "en.wikipedia.org/wiki/Mars"));
        assert!(is_there("https://www.youtube.com/watch?v=a", "youtube.com/watch?v=a&t=1s"));
        assert!(is_there("https://example.com/", "example.com"));
        assert!(!is_there("https://example.com/", ""), "not there yet");
        assert!(is_there("file:///tmp/web/kinds/video.html?name=Cats", "file:///tmp/web/kinds/video.html?name=Cats"));
        assert!(!is_there("file:///tmp/web/kinds/video.html", ""));
    }
}
