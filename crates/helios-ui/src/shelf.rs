//! The page with the models: which there are, which are here, which one is switched on. Downloads run beside everything else.
use helios_core::{ErrorCode, Problem, Result, Settings, settings::Key};
use helios_engine::{Keeper, Model, launch};
use helios_models::{
    Entry, Fetch, Fit, Header, Library, Progress, Role, catalog,
    download::Job,
    memory::{self, GB},
};
use helios_platform::Computer;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread,
    time::Duration,
};

/// The name of the model that is switched on.
pub const MAIN: Key<String> = Key { name: "models.main", fallback: String::new };

#[derive(Debug, Clone, PartialEq)]
pub enum Standing {
    /// Not here.
    Away,
    Coming(Progress),
    /// Somebody paused it, or it broke off. This much is here.
    Paused(Progress),
    Here,
    On,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub entry: Entry,
    pub standing: Standing,
    pub fits: bool,
    pub is_recommended: bool,
    /// Helios downloaded it, so it may delete it.
    pub is_ours: bool,
    pub problem: Option<Problem>,
}

#[derive(Default)]
struct Coming {
    progress: Progress,
    stop: Arc<AtomicBool>,
    is_running: bool,
    problem: Option<Problem>,
}

struct Shared {
    entries: Vec<Entry>,
    library: Library,
    keeper: Keeper,
    computer: Arc<dyn Computer>,
    fetch: Arc<dyn Fetch>,
    settings: Settings,
    coming: Mutex<HashMap<String, Coming>>,
    wake: Mutex<Box<dyn Fn() + Send>>,
    pause: Duration,
}

#[derive(Clone)]
pub struct Shelf(Arc<Shared>);

impl Shelf {
    pub fn new(library: Library, keeper: Keeper, computer: Arc<dyn Computer>, fetch: Arc<dyn Fetch>, settings: Settings) -> Self {
        Self::with(catalog::all(), library, keeper, computer, fetch, settings, Duration::from_secs(1))
    }

    fn with(
        entries: Vec<Entry>,
        library: Library,
        keeper: Keeper,
        computer: Arc<dyn Computer>,
        fetch: Arc<dyn Fetch>,
        settings: Settings,
        pause: Duration,
    ) -> Self {
        let shelf =
            Self(Arc::new(Shared { entries, library, keeper, computer, fetch, settings, coming: Mutex::default(), wake: Mutex::new(Box::new(|| {})), pause }));
        shelf.put_on();
        shelf
    }

    /// `wake` runs on any thread whenever the page has to be drawn again.
    pub fn on_news(&self, wake: impl Fn() + Send + 'static) {
        *self.0.wake.lock().unwrap_or_else(|broken| broken.into_inner()) = Box::new(wake);
    }
    fn wake(&self) {
        (self.0.wake.lock().unwrap_or_else(|broken| broken.into_inner()))();
    }
    fn coming(&self) -> MutexGuard<'_, HashMap<String, Coming>> {
        self.0.coming.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    fn entry(&self, name: &str) -> Option<&Entry> {
        self.0.entries.iter().find(|entry| entry.name == name)
    }

    pub fn rows(&self) -> Vec<Row> {
        let physical = self.0.computer.memory().physical;
        let recommended = catalog::recommended(&self.0.entries, physical).map(|entry| entry.name.clone());
        let on = self.0.settings.get(&MAIN);
        let coming = self.coming();
        let row = |entry: &Entry| {
            let (installed, job) = (self.0.library.installed(entry), coming.get(&entry.name));
            let begun = Progress { done: self.0.library.begun(entry), total: entry.bytes() };
            let standing = match (&installed, job) {
                (_, Some(job)) if job.is_running => Standing::Coming(job.progress),
                (Some(_), _) if entry.name == on => Standing::On,
                (Some(_), _) => Standing::Here,
                (None, _) if begun.done > 0 => Standing::Paused(begun),
                (None, _) => Standing::Away,
            };
            Row {
                standing,
                fits: entry.suits(physical) == Fit::Fits,
                is_recommended: Some(&entry.name) == recommended.as_ref(),
                is_ours: installed.is_some_and(|installed| installed.is_ours),
                problem: job.and_then(|job| job.problem.clone()),
                entry: entry.clone(),
            }
        };
        self.0.entries.iter().map(row).collect()
    }

    /// The model that is switched on and here.
    pub fn on(&self) -> Option<String> {
        self.0.keeper.model().map(|model| model.name)
    }

    /// Starts or continues. The first model that arrives is switched on by itself.
    pub fn download(&self, name: &str) {
        let Some(entry) = self.entry(name).cloned() else { return };
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut coming = self.coming();
            let job = coming.entry(name.into()).or_default();
            if job.is_running {
                return;
            }
            *job =
                Coming { progress: Progress { done: self.0.library.begun(&entry), total: entry.bytes() }, stop: stop.clone(), is_running: true, problem: None };
        }
        self.wake();
        let shelf = self.clone();
        thread::spawn(move || {
            let shared = &shelf.0;
            let tell = |progress| {
                if let Some(job) = shelf.coming().get_mut(&entry.name) {
                    job.progress = progress;
                }
                shelf.wake();
            };
            let free = shared.computer.free_disk(&shared.library.own);
            let job = Job { library: &shared.library, fetch: &*shared.fetch, free, stop: &stop, tell: &tell, pause: shared.pause };
            let result = job.get(&entry);
            if result.is_ok() && shelf.on().is_none() {
                shelf.choose(&entry.name);
            }
            if let Some(job) = shelf.coming().get_mut(&entry.name) {
                job.is_running = false;
                job.problem = result.err().filter(|problem| problem.code != ErrorCode::Stopped);
            }
            shelf.wake();
        });
    }

    /// What has arrived stays for the next time.
    pub fn pause(&self, name: &str) {
        if let Some(job) = self.coming().get(name) {
            job.stop.store(true, SeqCst);
        }
    }

    pub fn choose(&self, name: &str) {
        let _ = self.0.settings.set(&MAIN, &name.to_string());
        self.put_on();
        self.wake();
    }

    pub fn switch_off(&self) {
        self.choose("");
    }

    fn put_on(&self) {
        let name = self.0.settings.get(&MAIN);
        let model = self.entry(&name).and_then(|entry| {
            let installed = self.0.library.installed(entry)?;
            let header = Header::read(&installed.weights).unwrap_or_default();
            Some(Model { name, repairs: launch::repairs(&header, &entry.name), weights: installed.weights, vision: installed.vision })
        });
        self.0.keeper.choose(model);
    }

    /// Deletes what Helios downloaded for it, also a half-finished download. Files of other programs stay.
    pub fn remove(&self, name: &str) {
        let Some(entry) = self.entry(name) else { return };
        if self.coming().get(name).is_some_and(|job| job.is_running) {
            return;
        }
        if self.on().as_deref() == Some(name) {
            self.switch_off();
        }
        let problem = self.0.library.remove(entry, &self.0.entries).err().map(|problem| Problem::new(ErrorCode::DownloadFailed).because(problem.kind()));
        self.coming().insert(name.into(), Coming { problem, ..Coming::default() });
        self.wake();
    }

    /// Before Helios quits. Downloads go on the next time from where they are.
    pub fn end(&self) {
        for job in self.coming().values() {
            job.stop.store(true, SeqCst);
        }
        self.0.keeper.end();
    }

    pub fn keeper(&self) -> &Keeper {
        &self.0.keeper
    }
}

/// Whether a model fits into memory right now, and how much of a conversation it can keep then.
pub fn fits(computer: &dyn Computer, model: &Model) -> Result<u64> {
    let length = |path: &std::path::Path| path.metadata().map(|facts| facts.len());
    let moved = |_| Problem::about(ErrorCode::ModelMoved, &model.name);
    let weights = length(&model.weights).map_err(moved)?;
    let vision = model.vision.as_deref().map_or(Ok(0), length).map_err(moved)?;
    let plan = memory::plan(weights, vision, &Header::read(&model.weights)?, computer.memory());
    match plan.fit {
        Fit::Fits | Fit::Tight => Ok(plan.context),
        Fit::TooBig { short } => Err(Problem::about(ErrorCode::NotEnoughMemory, &model.name).because(format!("{} GB short", short.div_ceil(GB)))),
    }
}

/// The parts of the page that are only words.
pub fn size(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

pub fn abilities(entry: &Entry) -> String {
    let mut words = vec![size(entry.bytes())];
    words.push(if entry.sees { "sees pictures" } else { "text only" }.into());
    if entry.file(Role::Vision).is_some() && entry.hears {
        words.push("can hear, from a later version on".into());
    }
    format!("{}, by {}", words.join(", "), entry.maker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_models::ModelFile;
    use helios_platform::{Cage, Cages, Child, Memory};
    use std::{
        fs,
        io::{Cursor, Read},
        path::{Path, PathBuf},
        time::Instant,
    };

    struct NoCages;
    impl Cages for NoCages {
        fn start(&self, _: Cage, _: &Path, _: &[String], _: &[PathBuf], _: &Path) -> Result<Box<dyn Child>> {
            Err(Problem::new(ErrorCode::EngineMissing))
        }
    }
    struct Small;
    impl Computer for Small {
        fn memory(&self) -> Memory {
            Memory { physical: 16 * GB, used: 0, graphics: 12 * GB }
        }
        fn free_disk(&self, _: &Path) -> u64 {
            u64::MAX
        }
    }
    /// Lets the bytes through only while the gate is open.
    #[derive(Default)]
    struct Net {
        gate: Arc<AtomicBool>,
        problem: Mutex<Option<ErrorCode>>,
    }
    struct Slow(Cursor<Vec<u8>>, Arc<AtomicBool>);
    impl Read for Slow {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            while !self.1.load(SeqCst) && self.0.position() >= 4 {
                thread::sleep(Duration::from_millis(1));
            }
            let most = buffer.len().min(4);
            self.0.read(&mut buffer[..most])
        }
    }
    impl Fetch for Net {
        fn open(&self, address: &str, from: u64) -> Result<Box<dyn Read + Send>> {
            if let Some(code) = *self.problem.lock().unwrap() {
                return Err(Problem::new(code));
            }
            let content = content(address.rsplit('/').next().unwrap());
            Ok(Box::new(Slow(Cursor::new(content[from as usize..].to_vec()), self.gate.clone())))
        }
    }
    fn content(name: &str) -> Vec<u8> {
        name.repeat(3).into_bytes()
    }
    fn entry(name: &str, memory: u64) -> Entry {
        let file = |role, ending: &str| {
            let path = format!("{name}.{ending}");
            let bytes = content(&path);
            ModelFile { role, repo: "a/b".into(), revision: "r".into(), bytes: bytes.len() as u64, sha256: helios_models::download::sum(&bytes), path }
        };
        Entry {
            name: name.into(),
            line: "A model.".into(),
            maker: "M".into(),
            sees: true,
            hears: false,
            licence: "MIT".into(),
            memory,
            architecture: "qwen35".into(),
            files: vec![file(Role::Weights, "w"), file(Role::Vision, "v")],
        }
    }

    struct Bench {
        shelf: Shelf,
        net: Arc<Net>,
        folder: PathBuf,
    }
    impl Bench {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("helios-shelf-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            let net = Arc::new(Net::default());
            net.gate.store(true, SeqCst);
            Self { shelf: Self::shelf(&folder, net.clone()), net, folder }
        }
        fn shelf(folder: &Path, net: Arc<Net>) -> Shelf {
            let library = Library { own: folder.join("own"), shared: None };
            let keeper = Keeper::new(Arc::new(NoCages), "/engine".into(), folder.join("run"), |_| Ok(1));
            let settings = Settings::open(&folder.join("settings.json"));
            Shelf::with(
                vec![entry("small", 8), entry("light", 16), entry("large", 64)],
                library,
                keeper,
                Arc::new(Small),
                net,
                settings,
                Duration::from_millis(1),
            )
        }
        fn standing(&self, name: &str) -> Standing {
            self.shelf.rows().into_iter().find(|row| row.entry.name == name).unwrap().standing
        }
        #[track_caller]
        fn until(&self, name: &str, is_so: impl Fn(&Standing) -> bool) {
            let end = Instant::now() + Duration::from_secs(3);
            while !is_so(&self.standing(name)) {
                assert!(Instant::now() < end, "still {:?}", self.standing(name));
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            self.net.gate.store(true, SeqCst);
            self.shelf.end();
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    /// One click, and Helios can answer.
    #[test]
    fn the_first_model_is_switched_on_by_itself() {
        let b = Bench::new("first");
        assert_eq!((b.standing("light"), b.shelf.on()), (Standing::Away, None));
        b.shelf.download("light");
        b.until("light", |standing| *standing == Standing::On);
        assert_eq!(b.shelf.on().as_deref(), Some("light"));
        b.shelf.download("small");
        b.until("small", |standing| *standing == Standing::Here);
        assert_eq!(b.shelf.on().as_deref(), Some("light"), "the second one waits to be chosen");
        b.shelf.choose("small");
        assert_eq!([b.standing("small"), b.standing("light")], [Standing::On, Standing::Here]);
        let again = Bench::shelf(&b.folder, b.net.clone());
        assert_eq!(again.on().as_deref(), Some("small"), "also after a restart");
    }

    #[test]
    fn a_download_can_be_paused_and_goes_on() {
        let b = Bench::new("pause");
        b.net.gate.store(false, SeqCst);
        b.shelf.download("light");
        b.until("light", |standing| matches!(standing, Standing::Coming(progress) if progress.done > 0));
        b.shelf.pause("light");
        b.net.gate.store(true, SeqCst);
        b.until("light", |standing| matches!(standing, Standing::Paused(progress) if progress.done > 0 && progress.done < progress.total));
        assert!(b.shelf.rows()[1].problem.is_none(), "that was no failure");
        b.shelf.download("light");
        b.until("light", |standing| *standing == Standing::On);
    }

    #[test]
    fn says_why_a_download_failed() {
        let b = Bench::new("failed");
        *b.net.problem.lock().unwrap() = Some(ErrorCode::NoInternet);
        b.shelf.download("light");
        b.until("light", |standing| *standing == Standing::Away);
        assert_eq!(b.shelf.rows()[1].problem.as_ref().map(|problem| problem.code), Some(ErrorCode::NoInternet));
    }

    #[test]
    fn a_removed_model_is_switched_off() {
        let b = Bench::new("remove");
        b.shelf.download("light");
        b.until("light", |standing| *standing == Standing::On);
        assert!(b.shelf.rows()[1].is_ours);
        b.shelf.remove("light");
        assert_eq!((b.standing("light"), b.shelf.on()), (Standing::Away, None));
        assert!(!b.folder.join("own/a").exists());
    }

    #[test]
    fn recommends_what_fits() {
        let b = Bench::new("fits");
        let seen: Vec<_> = b.shelf.rows().iter().map(|row| (row.fits, row.is_recommended)).collect();
        assert_eq!(seen, [(true, false), (true, true), (false, false)]);
    }

    #[test]
    fn says_in_words_what_a_model_can_do() {
        let mut entry = entry("x", 8);
        entry.files[0].bytes = 6_500_000_000;
        assert_eq!(abilities(&entry), "6.5 GB, sees pictures, by M");
        entry.sees = false;
        assert_eq!(abilities(&entry), "6.5 GB, text only, by M");
    }
}
