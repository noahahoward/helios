//! Keeps Helios up to date, the way Anode does it: `update.sh` gets the source and builds it, and this follows what it says.
//! Nothing here goes online. The script does, and only after the user pressed a button or switched on automatic updates.
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// What fits into the small window: two ordinary sentences.
const LONGEST_NOTE: usize = 320;
const LONGEST_LOOK: Duration = Duration::from_secs(90);

/// What there is to update to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub version: String,
    /// What it brings, in the two sentences of whoever published it.
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Stage {
    #[default]
    Starting,
    Fetching,
    Engine,
    Building,
    Built,
    Installing,
    Opening,
}
impl Stage {
    pub fn words(self) -> &'static str {
        match self {
            Stage::Starting => "Starting…",
            Stage::Fetching => "Downloading changes…",
            Stage::Engine => "Building the engine. This takes a few minutes…",
            Stage::Building => "Building…",
            Stage::Built => "Ready…",
            Stage::Installing => "Installing…",
            Stage::Opening => "Opening…",
        }
    }
}

/// How far the script is, read from what it prints. A line nobody knows changes nothing, and the bar only moves forward.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Progress {
    pub stage: Stage,
    /// From 0 to 1.
    pub part: f32,
}
impl Progress {
    pub fn hear(&mut self, line: &str) {
        let line = line.trim();
        if let Some(stage) = line.strip_prefix('›') {
            let (stage, part) = match stage.trim() {
                "fetching…" => (Stage::Fetching, 0.03),
                "engine…" => (Stage::Engine, 0.06),
                "building…" => (Stage::Building, 0.1),
                "built" => (Stage::Built, 0.94),
                "installing…" => (Stage::Installing, 0.96),
                "opening…" => (Stage::Opening, 1.0),
                _ => return,
            };
            if stage > self.stage {
                (self.stage, self.part) = (stage, self.part.max(part));
            }
        } else if self.stage == Stage::Building
            && let Some(built) = built(line)
        {
            self.part = self.part.max(0.1 + 0.84 * built);
        }
    }
}

/// "Building [===>   ] 120/400: helios-ui" is less than a third.
fn built(line: &str) -> Option<f32> {
    let (done, all) = line.strip_prefix("Building [")?.split_once(']')?.1.split(':').next()?.trim().split_once('/')?;
    let (done, all): (f32, f32) = (done.parse().ok()?, all.parse().ok()?);
    (all > 0.0 && done <= all).then(|| done / all)
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.trim().split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
    parts.try_into().ok()
}
/// Something that is no version is never newer.
pub fn is_newer(there: &str, here: &str) -> bool {
    matches!((numbers(there), numbers(here)), (Some(there), Some(here)) if there > here)
}

/// What `update.sh check` has printed. None if there is no version yet.
pub fn news(said: &str) -> Option<News> {
    let line = |name: &str| said.lines().find_map(|line| line.strip_prefix(name)).unwrap_or_default().trim();
    numbers(line("version "))?;
    Some(News { version: line("version ").into(), note: shortened(line("note ")) })
}

/// Cut after the last whole sentence that fits, or else after the last word.
fn shortened(note: &str) -> String {
    let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
    if note.chars().count() <= LONGEST_NOTE {
        return note;
    }
    let head: String = note.chars().take(LONGEST_NOTE).collect();
    match head.rfind(". ").or_else(|| head.ends_with('.').then(|| head.len() - 1)) {
        Some(end) if end > 40 => head[..=end].into(),
        _ => format!("{}…", head.rsplit_once(' ').map_or(head.as_str(), |(words, _)| words)),
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum State {
    /// Nobody has looked yet.
    #[default]
    Unknown,
    Looking,
    Current,
    Ready(News),
    Updating(News, Progress),
    /// It lies ready. `install` ends this Helios and opens the new one.
    Built(News),
    /// A newer one lies in the place of this app already, and this one goes on running all the same: it only has to start again.
    Replaced(String),
    /// Looking or updating did not work, and why. Helios is still what it was.
    Failed(Option<News>, String),
}

pub struct Updater {
    script: PathBuf,
    app: PathBuf,
    log: PathBuf,
    here: String,
    state: State,
    running: Option<(Child, Instant)>,
    read: u64,
    line: Vec<u8>,
    /// The last thing the script complained about.
    complaint: String,
}

impl Updater {
    /// None if this copy cannot renew itself, because it is no app with the script in it.
    pub fn new(app: PathBuf, log: PathBuf, here: &str) -> Option<Self> {
        let script = app.join("Contents/Resources/update.sh");
        script.is_file().then(|| Self {
            script,
            app,
            log,
            here: here.into(),
            state: State::Unknown,
            running: None,
            read: 0,
            line: vec![],
            complaint: String::new(),
        })
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn log(&self) -> &std::path::Path {
        &self.log
    }
    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    /// The version of the app as it lies on the disk. Somebody may have put a newer one there while this one was running.
    fn on_the_disk(&self) -> Option<String> {
        let list = fs::read_to_string(self.app.join("Contents/Info.plist")).ok()?;
        let after = list.split_once("<key>CFBundleShortVersionString</key>")?.1;
        let (version, _) = after.split_once("<string>")?.1.split_once("</string>")?;
        numbers(version).map(|_| version.trim().to_string())
    }
    /// True if there is nothing to fetch, because the new one is there and only has to be started.
    fn is_replaced(&mut self) -> bool {
        let there = self.on_the_disk().filter(|there| is_newer(there, &self.here));
        let is_so = there.is_some();
        if let Some(there) = there {
            self.state = State::Replaced(there);
        }
        is_so
    }

    pub fn look(&mut self) {
        if !self.is_busy() && !self.is_replaced() {
            self.start("check", State::Looking);
        }
    }

    /// Builds what has been found. This app is not touched.
    pub fn update(&mut self) {
        let (State::Ready(news) | State::Failed(Some(news), _)) = &self.state else { return };
        let news = news.clone();
        if !self.is_busy() && !self.is_replaced() {
            self.start("build", State::Updating(news, Progress::default()));
        }
    }

    /// Ends this Helios and opens the new one. The script goes on without it.
    pub fn install(&mut self) {
        if let State::Built(news) = &self.state {
            let progress = Progress { stage: Stage::Built, part: 0.94 };
            self.start("install", State::Updating(news.clone(), progress));
        }
    }

    fn start(&mut self, what: &str, state: State) {
        (self.read, self.complaint) = (0, String::new());
        self.line.clear();
        let begun = (|| {
            fs::create_dir_all(self.log.parent().unwrap_or(&self.log))?;
            let output = File::create(&self.log)?;
            let mut command = Command::new("/bin/bash");
            // A file and no pipe: the script lives longer than this process, and writing into a pipe nobody reads would end it.
            command.arg(&self.script).arg(what).arg(&self.app).stdin(Stdio::null()).stderr(output.try_clone()?).stdout(output);
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            command.spawn()
        })();
        match begun {
            Ok(child) => (self.running, self.state) = (Some((child, Instant::now())), state),
            Err(problem) => self.state = State::Failed(None, format!("The update could not be started: {problem}")),
        }
    }

    /// Call it a few times a second while it is busy. True if there is something new to show.
    pub fn follow(&mut self) -> bool {
        let Some((child, since)) = &mut self.running else { return false };
        let is_late = self.state == State::Looking && since.elapsed() > LONGEST_LOOK;
        if is_late {
            let _ = child.kill();
        }
        // First whether it has ended, then what it said: this way nothing it said last is missed.
        let end = child.try_wait().ok().flatten();
        let before = self.state.clone();
        let said = self.read_log(end.is_some());
        if let Some(end) = end {
            self.running = None;
            let is_well = end.success() && !is_late;
            self.state = match std::mem::take(&mut self.state) {
                State::Looking if is_well => match news(&fs::read_to_string(&self.log).unwrap_or_default()) {
                    Some(news) if is_newer(&news.version, &self.here) => State::Ready(news),
                    _ => State::Current,
                },
                State::Looking => State::Failed(None, self.why("Helios could not look for a new version.")),
                State::Updating(news, progress) if is_well && progress.stage <= Stage::Built => State::Built(news),
                // The new one is open, and this one is about to go.
                State::Updating(news, progress) if is_well => State::Updating(news, progress),
                State::Updating(news, _) => State::Failed(Some(news), self.why("The update did not finish.")),
                other => other,
            };
        }
        said || self.state != before
    }

    fn why(&self, otherwise: &str) -> String {
        if self.complaint.is_empty() { otherwise.into() } else { self.complaint.clone() }
    }

    fn read_log(&mut self, is_over: bool) -> bool {
        let mut new = vec![];
        let read = File::open(&self.log).and_then(|mut log| log.seek(SeekFrom::Start(self.read)).and_then(|_| log.read_to_end(&mut new)));
        self.read += read.unwrap_or_default() as u64;
        if is_over {
            new.push(b'\n');
        }
        let mut is_new = false;
        for byte in new {
            // The bar of the compiler is one line that is written again and again.
            if !matches!(byte, b'\n' | b'\r') {
                self.line.push(byte);
                continue;
            }
            let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned();
            if let Some(complaint) = line.trim().strip_prefix('✗') {
                self.complaint = complaint.trim().into();
            }
            if let State::Updating(_, progress) = &mut self.state {
                let before = *progress;
                progress.hear(&line);
                is_new |= *progress != before;
            }
        }
        is_new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_newer() {
        for (there, here, newer) in
            [("0.6.1", "0.6.0", true), ("0.10.0", "0.9.9", true), ("1.0.0", "0.99.99", true), ("0.6.0", "0.6.0", false), ("0.5.9", "0.6.0", false)]
        {
            assert_eq!(is_newer(there, here), newer, "{there} {here}");
        }
        for nonsense in ["", "1.2", "1.2.x", "1.2.3.4", "latest"] {
            assert!(!is_newer(nonsense, "0.1.0"), "{nonsense}");
        }
    }

    #[test]
    fn reads_what_there_is() {
        let news = news("version 1.2.0\nnote It does a new thing. It fixes an old one.\n").unwrap();
        assert_eq!((news.version.as_str(), news.note.as_str()), ("1.2.0", "It does a new thing. It fixes an old one."));
        assert_eq!(super::news("version \nnote \n"), None);
        let first = "This is the first sentence, and it is about as long as such a sentence is.";
        assert_eq!(shortened(&format!("{first} {}", "word ".repeat(200))), first);
        let cut = shortened(&"word ".repeat(200));
        assert!(cut.ends_with("word…") && cut.chars().count() <= LONGEST_NOTE + 1);
    }

    #[test]
    fn the_bar_only_moves_forward() {
        let mut progress = Progress::default();
        let mut before = 0.0;
        for line in [
            "› fetching…",
            "› building…",
            "    Building [=>                 ] 40/400: helios-core",
            "   Compiling something [1/2] odd",
            "    Building [==========>        ] 200/400: helios-ui",
            "    Building [>                  ] 3/400: late",
            "› building…",
            "› built",
            "› installing…",
            "› opening…",
        ] {
            progress.hear(line);
            assert!(progress.part >= before, "{line}");
            before = progress.part;
        }
        assert_eq!((progress.stage, progress.part), (Stage::Opening, 1.0));
        let mut progress = Progress { stage: Stage::Building, part: 0.1 };
        progress.hear("Building [==>   ] 200/400: x");
        assert!((progress.part - 0.52).abs() < 0.001);
    }

    struct Place(PathBuf);
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    /// An app whose script does only this.
    fn updater(name: &str, script: &str) -> (Updater, Place) {
        let place = Place(std::env::temp_dir().join(format!("helios-update-{name}-{}", std::process::id())));
        let app = place.0.join("Helios.app");
        fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        assert!(Updater::new(app.clone(), place.0.join("update.log"), "1.0.0").is_none(), "without the script there is nothing to do it with");
        fs::write(app.join("Contents/Resources/update.sh"), script).unwrap();
        (Updater::new(app, place.0.join("logs/update.log"), "1.0.0").unwrap(), place)
    }
    fn wait(updater: &mut Updater) {
        let end = Instant::now() + Duration::from_secs(10);
        while updater.is_busy() {
            assert!(Instant::now() < end, "{:?}", updater.state());
            updater.follow();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn looks_and_updates_with_a_real_script() {
        let script = r#"case $1 in
            check) echo "version 1.1.0"; echo "note New. Fixed." ;;
            build) echo "› fetching…"; echo "› building…"; printf '  Building [=> ] 1/2: x\r  Building [==>] 2/2: y\r'; echo "› built" ;;
            install) echo "› installing…"; echo "› opening…"; echo "$2" > "$(dirname "$0")/ran" ;;
        esac"#;
        let (mut updater, _place) = updater("works", script);
        updater.update();
        assert_eq!(*updater.state(), State::Unknown, "nothing was found yet");
        updater.look();
        assert_eq!(*updater.state(), State::Looking);
        wait(&mut updater);
        let news = News { version: "1.1.0".into(), note: "New. Fixed.".into() };
        assert_eq!(*updater.state(), State::Ready(news.clone()));
        updater.install();
        assert!(!updater.is_busy(), "it is not built yet");
        updater.update();
        wait(&mut updater);
        assert_eq!(*updater.state(), State::Built(news.clone()));
        updater.install();
        wait(&mut updater);
        assert_eq!(*updater.state(), State::Updating(news, Progress { stage: Stage::Opening, part: 1.0 }));
        let ran = fs::read_to_string(updater.script.with_file_name("ran")).unwrap();
        assert_eq!(ran.trim(), updater.app.to_str().unwrap(), "it knows which app to replace");
    }

    #[test]
    fn says_why_it_did_not_work() {
        let script = r#"case $1 in
            check) echo "version 1.1.0"; echo "note New." ;;
            build) echo "› building…"; echo "error: a lot of words"; echo "✗ jq is not installed." >&2; exit 1 ;;
        esac"#;
        let (mut updater, _place) = updater("fails", script);
        updater.look();
        wait(&mut updater);
        updater.update();
        wait(&mut updater);
        assert!(matches!(updater.state(), State::Failed(Some(news), why) if news.version == "1.1.0" && why == "jq is not installed."), "{:?}", updater.state());
        assert!(fs::read_to_string(updater.log()).unwrap().contains("a lot of words"));
        let (mut updater, _place) = self::updater("offline", "echo '✗ No connection.' >&2; exit 1");
        updater.look();
        wait(&mut updater);
        assert_eq!(*updater.state(), State::Failed(None, "No connection.".into()));
        let (mut updater, _place) = self::updater("current", "echo 'version 1.0.0'");
        updater.look();
        wait(&mut updater);
        assert_eq!(*updater.state(), State::Current);
    }
}
