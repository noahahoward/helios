//! Web search on this computer: SearXNG without a server. One button fetches it from its makers, checks every file, tries it
//! out and takes everything back if something is wrong. It runs only while it is needed and in a cage of its own.
use crate::{Fetch, Outside, Progress};
use helios_core::{ErrorCode, Json, Problem, Result, paths::private_folder};
use helios_platform::{Cage, Cages, Child, Computer};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const PARTS: &str = include_str!("../search.json");
const PROGRAM: &str = include_str!("../search.py");
const PYTHON: &str = "python/bin/python3.13";
/// Unpacks tar and zip. It belongs to macOS and to Windows.
const TAR: &str = if cfg!(windows) { "C:/Windows/System32/tar.exe" } else { "/usr/bin/tar" };
/// Bytes on the disk while it is being installed.
const ROOM: u64 = 1_000_000_000;
const AT_ONCE: usize = 4;
const TRIES: u32 = 4;
/// It goes this long after the last search.
const IDLE: Duration = Duration::from_secs(300);
const START_LIMIT: Duration = Duration::from_secs(30);
const ANSWER_LIMIT: Duration = Duration::from_secs(12);
/// Any question everybody can answer. It shows that searching works on this computer.
pub(crate) const FIRST_QUESTION: &str = "Helios sun god";
const LONGEST_QUESTION: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub licence: String,
    pub address: String,
    pub bytes: u64,
    pub sha256: String,
    into: String,
    strip: i64,
}

/// Everything that belongs to it, from the list that is part of Helios.
pub fn parts() -> Vec<Part> {
    let json = Json::parse(PARTS.as_bytes()).unwrap_or(Json::Null);
    let part = |json: &Json| {
        let word = |key: &str| json.get(key).and_then(Json::as_str).map(String::from);
        let number = |key: &str| json.get(key).and_then(Json::as_int);
        Some(Part {
            name: word("name")?,
            licence: word("licence")?,
            address: word("address")?,
            bytes: number("bytes")?.try_into().ok()?,
            sha256: word("sha256")?,
            into: word("into")?,
            strip: number("strip")?,
        })
    };
    json.as_list().unwrap_or_default().iter().filter_map(part).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hit {
    pub title: String,
    pub address: String,
    pub snippet: String,
    /// The lines of the page that fit the question. Only for the first few.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Standing {
    Away,
    Coming(Progress),
    /// Everything has arrived and is being unpacked and tried out.
    Preparing,
    Here,
}

struct Running {
    child: Box<dyn Child>,
    questions: Box<dyn Write + Send>,
    answers: mpsc::Receiver<String>,
}

#[derive(Default)]
struct Install {
    standing: Option<Standing>,
    stop: Arc<AtomicBool>,
    problem: Option<Problem>,
}

struct Shared {
    cages: Arc<dyn Cages>,
    fetch: Arc<dyn Fetch>,
    computer: Arc<dyn Computer>,
    folder: PathBuf,
    own: PathBuf,
    parts: Vec<Part>,
    install: Mutex<Install>,
    /// Held during a search, so there is only one at a time.
    running: Mutex<Option<Running>>,
    /// When it goes. None while somebody searches.
    until: Mutex<Option<Instant>>,
    /// Somebody wanted to search and could not.
    was_missed: AtomicBool,
    wake: Mutex<Box<dyn Fn() + Send>>,
    idle: Duration,
    pause: Duration,
    /// The server of the user, if they have entered one under Advanced.
    outside: OnceLock<Outside>,
}

#[derive(Clone)]
pub struct Search(Arc<Shared>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn failed(problem: std::io::Error) -> Problem {
    Problem::new(ErrorCode::SearchFailed).because(problem.kind())
}

impl Search {
    /// `folder` is where it gets installed, `own` the only place it may write to while it runs.
    pub fn new(cages: Arc<dyn Cages>, fetch: Arc<dyn Fetch>, computer: Arc<dyn Computer>, folder: PathBuf, own: PathBuf) -> Self {
        Self::with(cages, fetch, computer, (folder, own), parts(), IDLE, Duration::from_millis(500))
    }

    fn with(
        cages: Arc<dyn Cages>,
        fetch: Arc<dyn Fetch>,
        computer: Arc<dyn Computer>,
        (folder, own): (PathBuf, PathBuf),
        parts: Vec<Part>,
        idle: Duration,
        pause: Duration,
    ) -> Self {
        // If Helios ended in the middle of an installation, this is what it left.
        let _ = fs::remove_dir_all(folder.with_extension("new"));
        Self(Arc::new(Shared {
            cages,
            fetch,
            computer,
            folder,
            own,
            parts,
            install: Mutex::default(),
            running: Mutex::default(),
            until: Mutex::default(),
            was_missed: AtomicBool::new(false),
            wake: Mutex::new(Box::new(|| {})),
            idle,
            pause,
            outside: OnceLock::new(),
        }))
    }

    /// While this one is switched on, it is asked instead of the one on this computer.
    pub fn with_outside(self, outside: Outside) -> Self {
        let _ = self.0.outside.set(outside);
        self
    }

    /// `wake` runs on any thread whenever the page has to be drawn again.
    pub fn on_news(&self, wake: impl Fn() + Send + 'static) {
        *lock(&self.0.wake) = Box::new(wake);
    }
    fn wake(&self) {
        (lock(&self.0.wake))();
    }

    /// Bytes to download.
    pub fn size(&self) -> u64 {
        self.0.parts.iter().map(|part| part.bytes).sum()
    }

    /// Changes with every new list of parts and every new program, so an old installation is replaced and not used.
    fn version(&self) -> String {
        let all: String = self.0.parts.iter().map(|part| format!("{}\n{}\n{}\n", part.sha256, part.into, part.strip)).collect();
        crate::download::sum((all + PROGRAM).as_bytes())
    }

    pub fn is_installed(&self) -> bool {
        fs::read_to_string(self.0.folder.join("version")).is_ok_and(|version| version == self.version())
    }

    pub fn standing(&self) -> Standing {
        let now = lock(&self.0.install).standing.clone();
        now.unwrap_or_else(|| if self.is_installed() { Standing::Here } else { Standing::Away })
    }
    pub fn problem(&self) -> Option<Problem> {
        lock(&self.0.install).problem.clone()
    }
    /// Whether somebody wanted to search since the last `forget_miss` and it was not installed.
    pub fn was_missed(&self) -> bool {
        self.0.was_missed.load(SeqCst)
    }
    pub fn forget_miss(&self) {
        self.0.was_missed.store(false, SeqCst);
    }

    // Installing

    /// Beside everything else. `on_news` tells how it goes on.
    pub fn install(&self) {
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut install = lock(&self.0.install);
            if install.standing.is_some() || self.is_installed() {
                return;
            }
            let start = Standing::Coming(Progress { done: 0, total: self.size() });
            *install = Install { standing: Some(start), stop: stop.clone(), problem: None };
        }
        self.wake();
        let search = self.clone();
        thread::spawn(move || {
            let result = search.put_together(&stop);
            let _ = fs::remove_dir_all(search.half_done());
            {
                let mut install = lock(&search.0.install);
                install.standing = None;
                install.problem = result.err().filter(|problem| problem.code != ErrorCode::Stopped);
            }
            search.wake();
        });
    }

    pub fn cancel(&self) {
        lock(&self.0.install).stop.store(true, SeqCst);
    }

    /// Only what `install` has put there. It counts as gone at once; deleting the many files goes on in the background.
    pub fn remove(&self) {
        if lock(&self.0.install).standing.is_some() {
            return;
        }
        self.end();
        let gone = self.half_done();
        let _ = fs::remove_dir_all(&gone);
        let moved = fs::rename(&self.0.folder, &gone).map_err(failed);
        lock(&self.0.install).problem = moved.err().filter(|_| self.0.folder.exists());
        self.wake();
        thread::spawn(move || fs::remove_dir_all(gone));
    }

    fn half_done(&self) -> PathBuf {
        self.0.folder.with_extension("new")
    }

    fn put_together(&self, stop: &AtomicBool) -> Result<()> {
        if self.0.computer.free_disk(&self.0.folder) < ROOM {
            return Err(Problem::about(ErrorCode::NotEnoughDisk, "1 GB"));
        }
        let new = self.half_done();
        let _ = fs::remove_dir_all(&new);
        let archives = new.join("parts");
        private_folder(&archives).map_err(failed)?;
        self.fetch_all(&archives, stop)?;
        lock(&self.0.install).standing = Some(Standing::Preparing);
        self.wake();
        for (number, part) in self.0.parts.iter().enumerate() {
            let (archive, into) = (archives.join(number.to_string()), new.join(&part.into));
            private_folder(&into).map_err(failed)?;
            let words = ["-xf", &archive.to_string_lossy(), "-C", &into.to_string_lossy(), "--strip-components", &part.strip.to_string()].map(String::from);
            self.build(Path::new(TAR), &words, &new, stop)?;
        }
        fs::remove_dir_all(&archives).map_err(failed)?;
        fs::write(new.join("search.py"), PROGRAM).map_err(failed)?;
        // Once now instead of at every start. Some parts have test files that are wrong on purpose, so its verdict does not count.
        let words = ["-I", "-m", "compileall", "-q", "python/lib/python3.13", "site", "searxng/searx"].map(String::from);
        let _ = self.build(&new.join(PYTHON), &words, &new, stop);
        check(stop)?;
        let mut running = self.start(&new)?;
        let hits = ask(&mut running, FIRST_QUESTION, &|| stop.load(SeqCst));
        drop(running);
        if hits?.is_empty() {
            return Err(Problem::new(ErrorCode::SearchFailed).because("nothing found"));
        }
        fs::write(new.join("version"), self.version()).map_err(failed)?;
        let _ = fs::remove_dir_all(&self.0.folder); // an older one
        fs::rename(&new, &self.0.folder).map_err(failed)?;
        self.forget_miss();
        Ok(())
    }

    fn fetch_all(&self, archives: &Path, stop: &AtomicBool) -> Result<()> {
        let (next, done, broken) = (AtomicUsize::new(0), Mutex::new(0), Mutex::new(None));
        let total = self.size();
        let arrived = |bytes: u64| {
            let done = {
                let mut done = lock(&done);
                *done += bytes;
                *done
            };
            lock(&self.0.install).standing = Some(Standing::Coming(Progress { done, total }));
            self.wake();
        };
        thread::scope(|scope| {
            for _ in 0..AT_ONCE {
                scope.spawn(|| {
                    while lock(&broken).is_none() {
                        let number = next.fetch_add(1, SeqCst);
                        let Some(part) = self.0.parts.get(number) else { return };
                        match self.fetch(part, &archives.join(number.to_string()), stop) {
                            Ok(()) => arrived(part.bytes),
                            Err(problem) => _ = lock(&broken).get_or_insert(problem),
                        }
                    }
                });
            }
        });
        broken.into_inner().unwrap_or_else(|broken| broken.into_inner()).map_or(Ok(()), Err)
    }

    fn fetch(&self, part: &Part, to: &Path, stop: &AtomicBool) -> Result<()> {
        let mut problem = Problem::new(ErrorCode::DownloadFailed);
        for again in 0..TRIES {
            if again > 0 {
                thread::sleep(self.0.pause * again);
            }
            check(stop)?;
            match self.fetch_once(part, to, stop) {
                Ok(()) => return Ok(()),
                Err(new) if matches!(new.code, ErrorCode::NoInternet | ErrorCode::DownloadFailed | ErrorCode::DownloadCorrupt) => problem = new,
                Err(new) => return Err(new),
            }
        }
        Err(problem)
    }

    fn fetch_once(&self, part: &Part, to: &Path, stop: &AtomicBool) -> Result<()> {
        let mut from = self.0.fetch.open(&part.address, 0)?;
        let (mut file, mut hash, mut length, mut buffer) = (File::create(to).map_err(failed)?, Sha256::new(), 0, vec![0; 1 << 18]);
        loop {
            check(stop)?;
            let read = from.read(&mut buffer).map_err(|problem| Problem::new(ErrorCode::DownloadFailed).because(problem.kind()))?;
            length += read as u64;
            if read == 0 || length > part.bytes {
                break;
            }
            hash.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(failed)?;
        }
        let sum: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        if length < part.bytes {
            Err(Problem::new(ErrorCode::DownloadFailed).because("ended too early"))
        } else if length > part.bytes || sum != part.sha256 {
            Err(Problem::about(ErrorCode::DownloadCorrupt, &part.name))
        } else {
            Ok(())
        }
    }

    fn build(&self, program: &Path, words: &[String], new: &Path, stop: &AtomicBool) -> Result<()> {
        let mut child = self.0.cages.start(Cage::Build, program, words, &[], new)?;
        while child.is_running() {
            check(stop)?; // the child ends here
            thread::sleep(Duration::from_millis(5));
        }
        if child.went_well() { Ok(()) } else { Err(Problem::new(ErrorCode::SearchFailed).because("a part could not be unpacked")) }
    }

    // Searching

    fn start(&self, package: &Path) -> Result<Running> {
        let words = ["-I", "-B", &package.join("search.py").to_string_lossy(), &package.to_string_lossy(), &self.0.own.to_string_lossy()].map(String::from);
        if let Some(run) = self.0.own.parent() {
            private_folder(run).map_err(failed)?;
        }
        let mut child = self.0.cages.start(Cage::Search, &package.join(PYTHON), &words, &[package.into()], &self.0.own)?;
        let broken = || Problem::new(ErrorCode::SearchFailed).because("it does not start");
        let (questions, output) = (child.input().ok_or_else(broken)?, child.output().ok_or_else(broken)?);
        let (send, answers) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                // An error that stays would come again and again.
                if line.map_or(true, |line| send.send(line).is_err()) {
                    return;
                }
            }
        });
        let running = Running { child, questions, answers };
        match running.answers.recv_timeout(START_LIMIT) {
            Ok(line) if line.contains("\"ready\"") => Ok(running),
            _ => Err(broken()),
        }
    }

    /// The pages that fit best. The first search starts the program, which takes less than a second. When `is_stopped` says so,
    /// it ends in the same moment, with everything it was loading.
    pub fn search(&self, question: &str, is_stopped: &dyn Fn() -> bool) -> Result<Vec<Hit>> {
        let question: String = question.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_QUESTION).collect();
        // Never one after the other: if the one the user chose gives no answer, that is the answer.
        if let Some(outside) = self.0.outside.get().filter(|outside| outside.on().is_some()) {
            return outside.search(&question, is_stopped);
        }
        if !self.is_installed() {
            self.0.was_missed.store(true, SeqCst);
            return Err(Problem::new(ErrorCode::SearchNotInstalled));
        }
        let mut place = lock(&self.0.running);
        *lock(&self.0.until) = None;
        let mut old = place.take();
        let is_running = old.as_mut().is_some_and(|running| running.child.is_running());
        let mut running = match old {
            Some(running) if is_running => running,
            _ => self.start(&self.0.folder)?,
        };
        let hits = ask(&mut running, &question, is_stopped)?; // if not, the program ends here and the next search starts a new one
        *place = Some(running);
        *lock(&self.0.until) = Some(Instant::now() + self.0.idle);
        drop(place);
        self.watch();
        Ok(hits)
    }

    /// Ends the program when nobody has searched for a while. Every search leaves a watcher behind; only the last one finds the
    /// time over.
    fn watch(&self) {
        let (search, idle) = (Arc::downgrade(&self.0), self.0.idle);
        thread::spawn(move || {
            thread::sleep(idle + Duration::from_millis(5));
            let Some(shared) = search.upgrade() else { return };
            let is_over = lock(&shared.until).is_some_and(|until| Instant::now() >= until);
            if is_over && let Ok(mut running) = shared.running.try_lock() {
                *running = None;
            }
        });
    }

    /// Before Helios quits.
    pub fn end(&self) {
        self.cancel();
        if let Ok(mut running) = self.0.running.try_lock() {
            *running = None;
        }
    }
}

fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(SeqCst) { Err(Problem::new(ErrorCode::Stopped)) } else { Ok(()) }
}

fn ask(running: &mut Running, question: &str, is_stopped: &dyn Fn() -> bool) -> Result<Vec<Hit>> {
    let broken = |why: &'static str| Problem::new(ErrorCode::SearchFailed).because(why);
    writeln!(running.questions, "{}", Json::text(question)).and_then(|()| running.questions.flush()).map_err(failed)?;
    let end = Instant::now() + ANSWER_LIMIT;
    let line = loop {
        if is_stopped() {
            return Err(Problem::new(ErrorCode::Stopped));
        }
        match running.answers.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => break line,
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < end => {}
            Err(_) => return Err(broken("no answer")),
        }
    };
    let json = Json::parse(line.as_bytes()).map_err(|_| broken("no JSON"))?;
    let hits = json.get("results").and_then(Json::as_list).ok_or_else(|| broken("it reports a problem"))?;
    let word = |hit: &Json, key: &str| hit.get(key).and_then(Json::as_str).unwrap_or_default().trim().to_string();
    Ok(hits.iter().map(|hit| Hit { title: word(hit, "title"), address: word(hit, "url"), snippet: word(hit, "content"), text: word(hit, "text") }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Unpacks by writing a file, and searches by saying what the test wants.
    #[derive(Default)]
    struct Pretend {
        /// Every start: which cage, and the first words.
        starts: Mutex<Vec<(Cage, String)>>,
        /// What the search says to each question. Empty: nothing at all.
        says: Mutex<String>,
        asked: Arc<Mutex<Vec<String>>>,
        tar_fails: AtomicBool,
        alive: Arc<AtomicUsize>,
    }
    struct Program {
        input: Option<Box<dyn Write + Send>>,
        output: Option<Box<dyn Read + Send>>,
        alive: Option<Arc<AtomicUsize>>,
        went_well: bool,
    }
    impl Child for Program {
        fn id(&self) -> u32 {
            1
        }
        fn input(&mut self) -> Option<Box<dyn Write + Send>> {
            self.input.take()
        }
        fn output(&mut self) -> Option<Box<dyn Read + Send>> {
            self.output.take()
        }
        fn end(&mut self, _: Duration) {
            if let Some(alive) = self.alive.take() {
                alive.fetch_sub(1, SeqCst);
            }
        }
        fn is_running(&mut self) -> bool {
            self.alive.is_some()
        }
        fn went_well(&mut self) -> bool {
            self.went_well
        }
        fn memory(&self) -> u64 {
            0
        }
    }
    impl Drop for Program {
        fn drop(&mut self) {
            self.end(Duration::ZERO);
        }
    }
    impl Cages for Pretend {
        fn start(&self, cage: Cage, _: &Path, words: &[String], _: &[PathBuf], own: &Path) -> Result<Box<dyn Child>> {
            self.starts.lock().unwrap().push((cage, words[..2].join(" ")));
            if cage == Cage::Build {
                if words[0] == "-xf" {
                    fs::write(Path::new(&words[3]).join("unpacked"), "x").unwrap();
                }
                assert!(own.exists());
                return Ok(Box::new(Program { input: None, output: None, alive: None, went_well: !self.tar_fails.load(SeqCst) }));
            }
            let (from_helios, questions) = std::io::pipe().unwrap();
            let (answers, mut to_helios) = std::io::pipe().unwrap();
            let (says, asked) = (self.says.lock().unwrap().clone(), self.asked.clone());
            thread::spawn(move || {
                let _ = writeln!(to_helios, "{{\"ready\": true}}");
                for line in BufReader::new(from_helios).lines().map_while(std::io::Result::ok) {
                    asked.lock().unwrap().push(line);
                    if !says.is_empty() && writeln!(to_helios, "{says}").is_err() {
                        return;
                    }
                }
            });
            self.alive.fetch_add(1, SeqCst);
            Ok(Box::new(Program { input: Some(Box::new(questions)), output: Some(Box::new(answers)), alive: Some(self.alive.clone()), went_well: true }))
        }
    }

    /// The address is the content. "bad" gives these one after the other, then only wrong ones.
    struct Net(Mutex<Vec<&'static [u8]>>);
    impl Fetch for Net {
        fn open(&self, address: &str, _: u64) -> Result<Box<dyn Read + Send>> {
            let content = if address == "bad" { self.0.lock().unwrap().pop().unwrap_or(b"wrong") } else { address.as_bytes() };
            Ok(Box::new(Cursor::new(content.to_vec())))
        }
    }

    struct Disk(u64);
    impl Computer for Disk {
        fn now(&self) -> helios_platform::Moment {
            helios_platform::Moment::default()
        }
        fn memory(&self) -> helios_platform::Memory {
            helios_platform::Memory::default()
        }
        fn free_disk(&self, _: &Path) -> u64 {
            self.0
        }
    }

    const FOUND: &str =
        r#"{"results":[{"title":"Helios","url":"https://a.example/h","content":"god of the sun","text":" Rhodes "}],"answers":[],"silent":["brave"]}"#;

    struct Bench {
        folder: PathBuf,
        cages: Arc<Pretend>,
        search: Search,
    }
    impl Bench {
        fn new(name: &str, addresses: &[&str]) -> Self {
            Self::with(name, addresses, vec![], ROOM)
        }
        fn with(name: &str, addresses: &[&str], bad: Vec<&'static [u8]>, free: u64) -> Self {
            let folder = std::env::temp_dir().join(format!("helios-search-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            let part = |address: &&str| {
                let good = if *address == "bad" { "good" } else { address };
                let (bytes, sha256) = (good.len() as u64, crate::download::sum(good.as_bytes()));
                Part { name: format!("part {address}"), licence: "MIT".into(), address: address.to_string(), bytes, sha256, into: "site".into(), strip: 0 }
            };
            let cages = Arc::new(Pretend { says: Mutex::new(FOUND.into()), ..Pretend::default() });
            let parts = addresses.iter().map(part).collect();
            let (idle, pause) = (Duration::from_millis(60), Duration::from_millis(1));
            let search = Search::with(
                cages.clone(),
                Arc::new(Net(Mutex::new(bad))),
                Arc::new(Disk(free)),
                (folder.join("Search"), folder.join("run/search")),
                parts,
                idle,
                pause,
            );
            Self { folder, cages, search }
        }
        fn install(&self) -> Standing {
            self.search.install();
            self.settled()
        }
        fn settled(&self) -> Standing {
            let end = Instant::now() + Duration::from_secs(5);
            while matches!(self.search.standing(), Standing::Coming(_) | Standing::Preparing) && Instant::now() < end {
                thread::sleep(Duration::from_millis(1));
            }
            self.search.standing()
        }
        fn left(&self) -> bool {
            self.folder.join("Search").exists() || self.folder.join("Search.new").exists()
        }
        fn alive(&self) -> usize {
            self.cages.alive.load(SeqCst)
        }
        fn search(&self) -> Result<Vec<Hit>> {
            self.search.search("  sun\n god ", &|| false)
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn every_part_has_an_exact_version() {
        let parts = parts();
        assert!(parts.len() > 30 && parts[0].name.starts_with("Python 3.13") && parts[1].name.starts_with("SearXNG"));
        assert_eq!(parts.len(), PARTS.matches("\"address\"").count(), "none was left out");
        for part in &parts {
            assert!(part.address.starts_with("https://") && part.sha256.len() == 64 && part.bytes > 0 && !part.licence.is_empty(), "{part:?}");
            assert!(!part.into.contains("..") && !part.into.starts_with('/'), "{part:?}");
        }
    }

    #[test]
    fn one_button_and_it_searches() {
        let b = Bench::new("install", &["one", "two", "three"]);
        assert_eq!((b.search.standing(), b.search().unwrap_err().code, b.search.was_missed()), (Standing::Away, ErrorCode::SearchNotInstalled, true));
        assert_eq!((b.install(), b.search.problem(), b.search.was_missed()), (Standing::Here, None, false));
        assert_eq!(*b.cages.asked.lock().unwrap(), ["\"Helios sun god\""], "tried out before it counts");
        assert!(b.folder.join("Search/site/unpacked").exists() && !b.folder.join("Search/parts").exists() && !b.folder.join("Search.new").exists());
        let hit = Hit { title: "Helios".into(), address: "https://a.example/h".into(), snippet: "god of the sun".into(), text: "Rhodes".into() };
        assert_eq!(b.search().unwrap(), [hit]);
        assert_eq!(b.cages.asked.lock().unwrap()[1], "\"sun god\"");
        b.search.remove();
        assert_eq!((b.search.standing(), b.alive(), b.folder.join("Search").exists()), (Standing::Away, 0, false));
    }

    #[test]
    fn failed_install_leaves_nothing() {
        let b = Bench::new("damaged", &["one", "bad"]);
        assert_eq!((b.install(), b.left()), (Standing::Away, false));
        let problem = b.search.problem().unwrap();
        assert_eq!((problem.code, problem.subject.as_deref()), (ErrorCode::DownloadCorrupt, Some("part bad")));
        assert!(b.cages.starts.lock().unwrap().is_empty(), "nothing damaged is ever unpacked");

        let b = Bench::new("unpack", &["one"]);
        b.cages.tar_fails.store(true, SeqCst);
        assert_eq!((b.install(), b.left(), b.search.problem().unwrap().code), (Standing::Away, false, ErrorCode::SearchFailed));

        for says in [r#"{"results":[]}"#, r#"{"problem":"KeyError"}"#] {
            let b = Bench::new("nothing-found", &["one"]);
            *b.cages.says.lock().unwrap() = says.into();
            assert_eq!((b.install(), b.left(), b.alive(), b.search.problem().unwrap().code), (Standing::Away, false, 0, ErrorCode::SearchFailed), "{says}");
        }

        let b = Bench::with("full", &["one"], vec![], ROOM - 1);
        assert_eq!((b.install(), b.left(), b.search.problem().unwrap().code), (Standing::Away, false, ErrorCode::NotEnoughDisk));
    }

    #[test]
    fn a_file_that_arrived_damaged_comes_again() {
        let b = Bench::with("again", &["bad", "one"], vec![b"good", b"g", b"evil"], ROOM);
        assert_eq!((b.install(), b.search.problem()), (Standing::Here, None));
    }

    #[test]
    fn can_be_cancelled_and_that_is_no_problem() {
        let b = Bench::new("cancel", &["one"]);
        *b.cages.says.lock().unwrap() = String::new(); // it hangs in the last step
        b.search.install();
        while b.cages.asked.lock().unwrap().is_empty() {
            thread::sleep(Duration::from_millis(1));
        }
        b.search.cancel();
        assert_eq!((b.settled(), b.left(), b.alive(), b.search.problem()), (Standing::Away, false, 0, None));
    }

    #[test]
    fn an_older_version_is_replaced() {
        let b = Bench::new("older", &["one"]);
        fs::create_dir_all(b.folder.join("Search")).unwrap();
        fs::write(b.folder.join("Search/version"), "older").unwrap();
        fs::write(b.folder.join("Search/old"), "x").unwrap();
        assert_eq!(b.search.standing(), Standing::Away);
        assert_eq!((b.install(), b.folder.join("Search/old").exists()), (Standing::Here, false));
    }

    #[test]
    fn it_goes_when_nobody_searches() {
        let b = Bench::new("idle", &["one"]);
        b.install();
        for _ in 0..4 {
            b.search().unwrap();
            thread::sleep(Duration::from_millis(30));
        }
        assert_eq!((b.alive(), b.cages.starts.lock().unwrap().iter().filter(|(cage, _)| *cage == Cage::Search).count()), (1, 2), "the same one all the time");
        let end = Instant::now() + Duration::from_secs(3);
        while b.alive() > 0 && Instant::now() < end {
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(b.alive(), 0);
        assert_eq!(b.search().unwrap().len(), 1, "and comes back");
    }

    /// Neither helps out for the other.
    #[test]
    fn no_fallback() {
        let b = Bench::new("fallback", &["one"]);
        b.install();
        let server = helios_test::ScriptedServer::new(&["offline\n", "ok\n{\"results\":[]}"]);
        let settings = helios_core::Settings::open(&b.folder.join("settings.json"));
        let outside = Outside::new(crate::outside::Job::Search, Arc::new(server.clone()), "/x".into(), settings, Arc::new(helios_test::FakeSecrets::default()));
        let search = b.search.clone().with_outside(outside.clone());
        let asked_here = || b.cages.asked.lock().unwrap().len();
        outside.set_address("https://search.example.com").unwrap();
        *b.cages.says.lock().unwrap() = r#"{"problem":"x"}"#.into();
        assert_eq!(search.search("sun", &|| false).unwrap_err().code, ErrorCode::SearchFailed);
        assert_eq!((asked_here(), server.count()), (2, 0), "entered, but not switched on");
        assert!(outside.agree(&outside.notice().unwrap()));
        assert_eq!(search.search("sun", &|| false).unwrap_err().code, ErrorCode::OutsideUnreachable);
        assert_eq!((search.search("  sun\n god ", &|| false), asked_here(), server.count()), (Ok(vec![]), 2, 2));
        assert!(server.heard.lock().unwrap()[1].0.contains("q=sun%20god&"));
        search.remove();
        server.answers.lock().unwrap().push_back("limit\n".into());
        assert_eq!(search.search("sun", &|| false).unwrap_err().code, ErrorCode::OutsideLimit);
        assert!(!search.was_missed(), "nobody needs the one here");
    }

    #[test]
    fn a_stop_ends_a_search_at_once() {
        let b = Bench::new("stop", &["one"]);
        b.install();
        *b.cages.says.lock().unwrap() = String::new();
        let start = Instant::now();
        let stopped = b.search.search("sun", &|| start.elapsed() > Duration::from_millis(50));
        assert_eq!(stopped.unwrap_err().code, ErrorCode::Stopped);
        assert!(start.elapsed() < Duration::from_millis(500) && b.alive() == 0, "{:?}", start.elapsed());
    }
}
