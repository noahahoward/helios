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
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread,
    time::Duration,
};

/// The name of the model that is switched on.
pub const MAIN: Key<String> = Key { name: "models.main", fallback: String::new };
/// Models the user wants although they are too big for this computer, one on each line.
pub const ANYWAY: Key<String> = Key { name: "models.anyway", fallback: String::new };

/// The model that is asked about hard jobs, if the user has chosen one. It may be the one that is switched on.
pub const THINKING: Key<String> = Key { name: "models.thinking", fallback: String::new };

/// The user does not want to be told about a stronger model.
pub const NO_SUGGESTION: Key<bool> = Key { name: "models.noSuggestion", fallback: || false };

/// A brief, the thought about it and the plan fit into this many tokens.
pub const THINKING_CONTEXT: u64 = 16_384;

/// The model that writes down speech, if one is switched on.
pub const DICTATION: Key<String> = Key { name: "models.dictation", fallback: String::new };
/// The model Helios speaks with, if the user has chosen one of its voices, and the name of that voice.
pub const SPEAKS_WITH: Key<String> = Key { name: "models.voice", fallback: String::new };
pub const SPEAKS_AS: Key<String> = Key { name: "voice.name", fallback: String::new };
/// The network that knows the voice of the user, once it is here.
pub const KNOWS_WITH: Key<String> = Key { name: "models.voiceprint", fallback: String::new };
/// Room for the longest sentence.
pub const SPEAKING_CONTEXT: u64 = 4096;
/// The longest thing somebody says at once has about 1100 tokens, with its text.
pub const DICTATION_CONTEXT: u64 = 4096;
/// The model that finds places, and what it keeps in mind: one picture and one line.
pub const POINTS_WITH: Key<String> = Key { name: "models.pointing", fallback: String::new };
pub const POINTING_CONTEXT: u64 = 4096;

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
    pub fit: Fit,
    /// It is asked about hard jobs.
    pub thinks: bool,
    pub is_recommended: bool,
    /// Helios downloaded it, so it may delete it.
    pub is_ours: bool,
    pub problem: Option<Problem>,
    /// It works, but a file of so many bytes that would make it faster is not here.
    pub faster: Option<u64>,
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
    /// Where the name of the one that is switched on is kept.
    chosen: &'static Key<String>,
    library: Library,
    keeper: Keeper,
    /// Holds the model that thinks, where there can be one.
    thinker: OnceLock<Keeper>,
    computer: Arc<dyn Computer>,
    fetch: Arc<dyn Fetch>,
    settings: Settings,
    coming: Mutex<HashMap<String, Coming>>,
    /// What the user has chosen last, although it may not be here yet. Empty for none of them.
    wanted: Mutex<Option<String>>,
    wake: Mutex<Box<dyn Fn() + Send>>,
    pause: Duration,
}

#[derive(Clone)]
pub struct Shelf(Arc<Shared>);

impl Shelf {
    pub fn new(library: Library, keeper: Keeper, computer: Arc<dyn Computer>, fetch: Arc<dyn Fetch>, settings: Settings) -> Self {
        Self::with((catalog::all(), &MAIN), library, keeper, computer, fetch, settings, Duration::from_secs(1))
    }

    /// Only the one model for dictation that suits this computer.
    pub fn dictation(library: Library, keeper: Keeper, computer: Arc<dyn Computer>, fetch: Arc<dyn Fetch>, settings: Settings) -> Self {
        let entry = catalog::dictation(computer.memory());
        Self::with((vec![entry], &DICTATION), library, keeper, computer, fetch, settings, Duration::from_secs(1))
    }

    /// The one model that finds places in a picture.
    pub fn pointing(library: Library, keeper: Keeper, computer: Arc<dyn Computer>, fetch: Arc<dyn Fetch>, settings: Settings) -> Self {
        Self::with((vec![catalog::pointing()], &POINTS_WITH), library, keeper, computer, fetch, settings, Duration::from_secs(1))
    }

    /// The network that tells the user from others. It never runs in an engine, so its keeper only remembers where it is.
    pub fn voiceprint(library: Library, keeper: Keeper, computer: Arc<dyn Computer>, fetch: Arc<dyn Fetch>, settings: Settings) -> Self {
        Self::with((vec![catalog::voiceprint()], &KNOWS_WITH), library, keeper, computer, fetch, settings, Duration::from_secs(1))
    }

    /// The models that speak. Without one the voice of the system does.
    pub fn voices(library: Library, keeper: Keeper, computer: Arc<dyn Computer>, fetch: Arc<dyn Fetch>, settings: Settings) -> Self {
        Self::with((catalog::voices(), &SPEAKS_WITH), library, keeper, computer, fetch, settings, Duration::from_secs(1))
    }

    fn with(
        (entries, chosen): (Vec<Entry>, &'static Key<String>),
        library: Library,
        keeper: Keeper,
        computer: Arc<dyn Computer>,
        fetch: Arc<dyn Fetch>,
        settings: Settings,
        pause: Duration,
    ) -> Self {
        let shelf = Self(Arc::new(Shared {
            entries,
            chosen,
            library,
            keeper,
            thinker: OnceLock::new(),
            computer,
            fetch,
            settings,
            coming: Mutex::default(),
            wanted: Mutex::default(),
            wake: Mutex::new(Box::new(|| {})),
            pause,
        }));
        shelf.put_on();
        shelf
    }

    /// With a second keeper the user can choose a model that thinks about hard jobs.
    pub fn with_thinking(self, keeper: Keeper) -> Self {
        let _ = self.0.thinker.set(keeper);
        self.put_on();
        self
    }

    pub fn thinker(&self) -> Option<Keeper> {
        self.0.thinker.get().cloned()
    }

    /// Chooses this model to think, or takes the choice back if it is the one already.
    pub fn think(&self, name: &str) {
        let is_chosen = self.0.settings.get(&THINKING) == name;
        if !is_chosen && self.entry(name).and_then(|entry| self.0.library.installed(entry)).is_none() {
            return;
        }
        let _ = self.0.settings.set(&THINKING, &if is_chosen { String::new() } else { name.to_string() });
        self.put_on();
        self.wake();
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

    /// The names of those on their way. Only looks at what is noted, so it may be asked often.
    pub fn downloading(&self) -> Vec<String> {
        let mut names: Vec<_> = self.coming().iter().filter(|(_, job)| job.is_running).map(|(name, _)| name.clone()).collect();
        names.sort();
        names
    }

    pub fn rows(&self) -> Vec<Row> {
        let machine = self.0.computer.memory();
        let recommended = catalog::recommended(&self.0.entries, machine).map(|entry| entry.name.clone());
        let on = self.0.settings.get(self.0.chosen);
        let thinking = self.0.thinker.get().map(|_| self.0.settings.get(&THINKING));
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
            let missing = installed.as_ref().and_then(|installed| entry.file(Role::Drafter).filter(|_| installed.drafter.is_none()));
            Row {
                faster: missing.filter(|_| entry.suits(machine) == Fit::Fits).map(|file| file.bytes),
                standing,
                fit: entry.suits(machine),
                thinks: installed.is_some() && thinking.as_ref() == Some(&entry.name),
                is_recommended: Some(&entry.name) == recommended.as_ref(),
                is_ours: installed.is_some_and(|installed| installed.is_ours),
                problem: job.and_then(|job| job.problem.clone()),
                entry: entry.clone(),
            }
        };
        self.0.entries.iter().map(row).collect()
    }

    /// The row of a stronger model to point to: a light one is on, and this computer has room for more.
    pub fn suggestion(&self) -> Option<usize> {
        if self.0.settings.get(&NO_SUGGESTION) {
            return None;
        }
        let rows = self.rows();
        let on = rows.iter().find(|row| row.standing == Standing::On)?;
        if !on.entry.is_light() {
            return None;
        }
        rows.iter().position(|row| {
            let is_free = !matches!(row.standing, Standing::On | Standing::Coming(_));
            row.entry.stronger && row.fit == Fit::Fits && is_free && row.entry.bytes() > on.entry.bytes()
        })
    }

    pub fn stop_suggesting(&self) {
        let _ = self.0.settings.set(&NO_SUGGESTION, &true);
        self.wake();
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
            let is_wanted = shelf.wanted().as_ref().map_or_else(|| shelf.on().is_none(), |wanted| *wanted == entry.name);
            if result.is_ok() && is_wanted {
                shelf.choose(&entry.name);
            } else if result.is_ok() {
                shelf.put_on(); // perhaps it was on already, and this was only the file that makes it faster
            }
            if let Some(job) = shelf.coming().get_mut(&entry.name) {
                job.is_running = false;
                job.problem = result.err().filter(|problem| problem.code != ErrorCode::Stopped);
            }
            shelf.wake();
        });
    }

    /// None if it can simply be downloaded. Otherwise the words of the warning.
    pub fn warning(&self, name: &str) -> Option<String> {
        let (entry, machine) = (self.entry(name)?, self.0.computer.memory());
        let Fit::TooBig { short } = entry.suits(machine) else { return None };
        let limit = machine.graphics.min(machine.physical) / GB;
        Some(format!(
            "{name} is about {} GB too big. This computer has {} GB of memory, and models can use up to {limit} GB of it. It may still run by reading \
             from the disk again and again, but then it is very slow, and other apps can get slow as well.",
            short.div_ceil(GB),
            machine.physical / GB
        ))
    }

    /// The user has read the warning and wants it all the same.
    pub fn download_anyway(&self, name: &str) {
        let mut names = self.0.settings.get(&ANYWAY);
        if !names.lines().any(|line| line == name) {
            names += &format!("{name}\n");
            let _ = self.0.settings.set(&ANYWAY, &names);
        }
        self.download(name);
    }

    /// What has arrived stays for the next time.
    pub fn pause(&self, name: &str) {
        if let Some(job) = self.coming().get(name) {
            job.stop.store(true, SeqCst);
        }
    }

    fn wanted(&self) -> MutexGuard<'_, Option<String>> {
        self.0.wanted.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Switches to this one as soon as it is here, and gets it if it is not. Until then the other one stays on. Empty for none.
    pub fn want(&self, name: &str) {
        *self.wanted() = Some(name.into());
        if name.is_empty() || self.entry(name).is_some_and(|entry| self.0.library.installed(entry).is_some()) {
            self.choose(name);
        } else {
            self.download(name);
        }
    }

    pub fn choose(&self, name: &str) {
        let _ = self.0.settings.set(self.0.chosen, &name.to_string());
        self.put_on();
        self.wake();
    }

    pub fn switch_off(&self) {
        self.choose("");
    }

    fn put_on(&self) {
        self.0.keeper.choose(self.model(self.0.settings.get(self.0.chosen)));
        if let Some(thinker) = self.0.thinker.get() {
            thinker.choose(self.model(self.0.settings.get(&THINKING)));
        }
    }

    /// The model with this name, if it is here.
    fn model(&self, name: String) -> Option<Model> {
        let entry = self.entry(&name)?;
        let installed = self.0.library.installed(entry)?;
        let header = Header::read(&installed.weights).unwrap_or_default();
        let mut repairs = launch::repairs(&header, &entry.name);
        if entry.hears && !entry.sees {
            repairs.extend(["--cache-ram".into(), "0".into()]); // nothing that was said comes twice
        }
        Some(Model { name, repairs, weights: installed.weights, vision: installed.vision, drafter: installed.drafter })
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
        if self.0.thinker.get().is_some() && self.0.settings.get(&THINKING) == name {
            let _ = self.0.settings.set(&THINKING, &String::new());
            self.put_on();
        }
        self.coming().insert(name.into(), Coming { problem, ..Coming::default() });
        self.wake();
    }

    /// Before Helios quits. Downloads go on the next time from where they are.
    pub fn end(&self) {
        for job in self.coming().values() {
            job.stop.store(true, SeqCst);
        }
        self.0.keeper.end();
        if let Some(thinker) = self.0.thinker.get() {
            thinker.end();
        }
    }

    pub fn keeper(&self) -> &Keeper {
        &self.0.keeper
    }

    /// Loads the model that is chosen before anybody needs it, if so much memory is free that nobody misses it. Then the very first wish is answered at once.
    pub fn load_if_plenty(&self) {
        let Some(model) = self.0.keeper.model() else { return };
        let length = |path: &std::path::Path| path.metadata().map_or(0, |facts| facts.len());
        let bytes: u64 = helios_engine::parts(&model.weights).iter().map(|part| length(part)).sum::<u64>() + model.vision.as_deref().map_or(0, length);
        // Of its size a fifth more, for what it keeps in mind.
        if bytes > 0 && memory::has_plenty_besides(self.0.computer.memory(), bytes + bytes / 5) {
            self.0.keeper.open();
            self.0.keeper.close(helios_core::tunables::MODEL_IDLE);
        }
    }
}

/// Whether a model fits into memory right now, and how much of a conversation it can keep then.
/// Those the user wants anyway are started with the shortest memory for conversations.
pub fn fits(computer: &dyn Computer, settings: &Settings, model: &Model) -> Result<u64> {
    let is_wanted_anyway = settings.get(&ANYWAY).lines().any(|line| line == model.name);
    plan(computer, model, is_wanted_anyway)
}

/// For a second model: it is only loaded if it really fits.
pub fn fits_beside(computer: &dyn Computer, model: &Model) -> Result<u64> {
    plan(computer, model, false)
}

fn plan(computer: &dyn Computer, model: &Model, anyway: bool) -> Result<u64> {
    let length = |path: &std::path::Path| path.metadata().map(|facts| facts.len());
    let moved = |_| Problem::about(ErrorCode::ModelMoved, &model.name);
    let weights = helios_engine::parts(&model.weights).iter().map(|part| length(part)).sum::<std::io::Result<u64>>().map_err(moved)?;
    let vision = model.vision.as_deref().map_or(Ok(0), length).map_err(moved)?;
    let drafter = model.drafter.as_deref().map_or(Ok(0), length).map_err(moved)?;
    let plan = memory::plan(weights + drafter, vision, &Header::read(&model.weights)?, computer.memory());
    match plan.fit {
        Fit::Fits | Fit::Tight => Ok(plan.context),
        Fit::TooBig { .. } if anyway => Ok(plan.context),
        Fit::TooBig { short } => Err(Problem::about(ErrorCode::NotEnoughMemory, &model.name).because(format!("{} GB short", short.div_ceil(GB)))),
    }
}

/// The parts of the page that are only words.
pub fn size(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

pub fn abilities(entry: &Entry) -> String {
    format!("{}, {}, by {}", size(entry.bytes()), if entry.sees { "sees pictures" } else { "text only" }, entry.maker)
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
        fn now(&self) -> helios_platform::Moment {
            helios_platform::Moment::default()
        }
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
    fn entry(name: &str) -> Entry {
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
            first: false,
            first_from: None,
            stronger: name == "large",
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
                (vec![entry("small"), entry("light"), entry("large")], &MAIN),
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

    /// Whoever has the model from before is offered the one file that is new, and uses the model meanwhile.
    #[test]
    fn a_model_that_is_here_can_be_made_faster() {
        let mut b = Bench::new("faster");
        let mut swift = entry("swift");
        swift.files.push(ModelFile { role: Role::Drafter, ..entry("guesses").files.remove(0) });
        let file = swift.files[2].clone();
        for file in &swift.files[..2] {
            fs::create_dir_all(b.shelf.0.library.place(file).parent().unwrap()).unwrap();
            fs::write(b.shelf.0.library.place(file), content(&file.path)).unwrap();
        }
        Arc::get_mut(&mut b.shelf.0).unwrap().entries.push(swift);
        let faster = |b: &Bench| b.shelf.rows().into_iter().find(|row| row.entry.name == "swift").unwrap().faster;
        b.shelf.choose("swift");
        assert_eq!((b.standing("swift"), faster(&b)), (Standing::On, Some(file.bytes)));
        assert!(b.shelf.rows().iter().filter(|row| row.entry.name != "swift").all(|row| row.faster.is_none()));
        b.shelf.download("swift");
        b.until("swift", |standing| *standing == Standing::On);
        assert_eq!((faster(&b), b.shelf.keeper().model().unwrap().drafter), (None, Some(b.shelf.0.library.place(&file))));
    }

    /// What was chosen last counts, not what arrives last. Until it is here, the one before stays on.
    #[test]
    fn what_is_wanted_is_switched_on_when_it_arrives() {
        let b = Bench::new("wanted");
        b.shelf.want("small");
        b.until("small", |standing| *standing == Standing::On);
        b.net.gate.store(false, SeqCst);
        b.shelf.want("light");
        assert_eq!(b.standing("small"), Standing::On);
        b.net.gate.store(true, SeqCst);
        b.until("light", |standing| *standing == Standing::On);
        assert_eq!(b.standing("small"), Standing::Here);
        // Changed their mind while it was on its way.
        b.net.gate.store(false, SeqCst);
        b.shelf.want("large");
        b.shelf.want("");
        assert_eq!(b.shelf.on(), None);
        b.net.gate.store(true, SeqCst);
        b.until("large", |standing| matches!(standing, Standing::Here | Standing::On));
        assert_eq!((b.standing("large"), b.shelf.on()), (Standing::Here, None));
    }

    /// Only where a light model is on, the stronger one fits well and nobody has waved it away.
    #[test]
    fn a_stronger_model_is_pointed_to_once_there_is_room() {
        let mut b = Bench::new("stronger");
        assert_eq!(b.shelf.suggestion(), None, "without a model there is nothing to improve on");
        b.shelf.download("light");
        b.until("light", |standing| *standing == Standing::On);
        assert_eq!(b.shelf.suggestion(), None, "the files of a test are tiny, so nothing is larger than the one that is on");
        let mut larger = entry("large");
        larger.files[0].bytes *= 100;
        let settings = Settings::open(&b.folder.join("settings.json"));
        let library = Library { own: b.folder.join("own"), shared: None };
        let keeper = Keeper::new(Arc::new(NoCages), "/engine".into(), b.folder.join("run"), |_| Ok(1));
        let entries = vec![entry("light"), larger];
        b.shelf = Shelf::with((entries, &MAIN), library, keeper, Arc::new(Small), b.net.clone(), settings, Duration::from_millis(1));
        assert_eq!(b.shelf.suggestion(), Some(1));
        b.shelf.stop_suggesting();
        assert_eq!(b.shelf.suggestion(), None);
        assert_eq!(Bench::shelf(&b.folder, b.net.clone()).suggestion(), None, "for good");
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

    /// Nothing thinks until the user says which. The choice is theirs alone and goes with the model.
    #[test]
    fn the_user_chooses_who_thinks() {
        let folder = std::env::temp_dir().join(format!("helios-shelf-thinks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let net = Arc::new(Net::default());
        net.gate.store(true, SeqCst);
        let thinker = Keeper::new(Arc::new(NoCages), "/engine".into(), folder.join("think"), |_| Ok(1));
        let b = Bench { shelf: Bench::shelf(&folder, net.clone()).with_thinking(thinker.clone()), net: net.clone(), folder: folder.clone() };
        let thinks = |shelf: &Shelf| shelf.rows().into_iter().filter(|row| row.thinks).map(|row| row.entry.name).collect::<Vec<_>>();
        b.shelf.think("light");
        assert_eq!((thinks(&b.shelf), thinker.model()), (vec![], None), "it is not here");
        b.shelf.think("light");
        b.shelf.download("light");
        b.until("light", |standing| *standing == Standing::On);
        b.shelf.download("small");
        b.until("small", |standing| *standing == Standing::Here);
        assert_eq!((thinks(&b.shelf), thinker.model()), (vec![], None), "none by itself");
        b.shelf.think("small");
        assert_eq!((thinks(&b.shelf), thinker.model().map(|model| model.name)), (vec!["small".to_string()], Some("small".into())));
        let again = Keeper::new(Arc::new(NoCages), "/engine".into(), folder.join("again"), |_| Ok(1));
        let _ = Bench::shelf(&folder, net).with_thinking(again.clone());
        assert_eq!(again.model().map(|model| model.name), Some("small".into()), "also after a restart");
        b.shelf.think("small");
        assert_eq!((thinks(&b.shelf), thinker.model()), (vec![], None), "once more takes it back");
        b.shelf.think("light"); // the one that is switched on may think too
        assert_eq!(thinker.model(), b.shelf.keeper().model());
        b.shelf.remove("light");
        assert_eq!((thinks(&b.shelf), thinker.model()), (vec![], None));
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

    /// The files of the tests are tiny, so their size is only claimed.
    #[test]
    fn warns_before_a_model_that_is_too_big() {
        let claimed = |name: &str, gb: u64| {
            let mut entry = entry(name);
            entry.files[0].bytes = gb * 1_000_000_000;
            entry
        };
        let folder = std::env::temp_dir().join(format!("helios-shelf-warns-{}", std::process::id()));
        let settings = Settings::open(&folder.join("settings.json"));
        let library = Library { own: folder.join("own"), shared: None };
        let keeper = Keeper::new(Arc::new(NoCages), "/engine".into(), folder.join("run"), |_| Ok(1));
        let net = Arc::new(Net::default());
        *net.problem.lock().unwrap() = Some(ErrorCode::NoInternet);
        let entries = vec![claimed("small", 2), claimed("light", 6), claimed("large", 40)];
        let shelf = Shelf::with((entries, &MAIN), library, keeper, Arc::new(Small), net, settings.clone(), Duration::from_millis(1));
        let seen: Vec<_> = shelf.rows().iter().map(|row| (matches!(row.fit, Fit::TooBig { .. }), row.is_recommended)).collect();
        assert_eq!(seen, [(false, false), (false, true), (true, false)]);
        assert!(shelf.warning("small").is_none() && shelf.warning("light").is_none());
        let words = shelf.warning("large").unwrap();
        assert!(words.starts_with("large is about 29 GB too big. This computer has 16 GB of memory, and models can use up to 12 GB"), "{words}");
        shelf.download_anyway("large");
        shelf.download_anyway("large");
        assert_eq!(settings.get(&ANYWAY), "large\n", "remembered once, for starting it later");
        // The download writes until it has given up.
        let end = Instant::now() + Duration::from_secs(5);
        while shelf.rows().iter().any(|row| matches!(row.standing, Standing::Coming(_))) && Instant::now() < end {
            thread::sleep(Duration::from_millis(1));
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn starts_a_model_that_is_too_big_only_if_the_user_wants_it() {
        struct Full;
        impl Computer for Full {
            fn now(&self) -> helios_platform::Moment {
                helios_platform::Moment::default()
            }
            fn memory(&self) -> Memory {
                Memory { physical: 16 * GB, used: 15 * GB, graphics: 12 * GB }
            }
            fn free_disk(&self, _: &Path) -> u64 {
                0
            }
        }
        let folder = std::env::temp_dir().join(format!("helios-shelf-anyway-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        // The smallest file that counts as a model: the mark, version 3, no parts, no facts.
        let weights = folder.join("w.gguf");
        fs::write(&weights, [&b"GGUF\x03\0\0\0"[..], &[0; 16]].concat()).unwrap();
        let settings = Settings::open(&folder.join("settings.json"));
        let model = Model { name: "x".into(), weights, vision: None, drafter: None, repairs: vec![] };
        assert_eq!(fits(&Full, &settings, &model).unwrap_err().code, ErrorCode::NotEnoughMemory);
        settings.set(&ANYWAY, &"x\n".to_string()).unwrap();
        assert_eq!(fits(&Full, &settings, &model), Ok(16_384));
        // Of a model in two parts both count. The second is as long as it says and holds nothing.
        struct Empty;
        impl Computer for Empty {
            fn now(&self) -> helios_platform::Moment {
                helios_platform::Moment::default()
            }
            fn memory(&self) -> Memory {
                Memory { physical: 32 * GB, used: 2 * GB, graphics: 24 * GB }
            }
            fn free_disk(&self, _: &Path) -> u64 {
                0
            }
        }
        let first = folder.join("w-00001-of-00002.gguf");
        fs::copy(folder.join("w.gguf"), &first).unwrap();
        fs::File::create(folder.join("w-00002-of-00002.gguf")).unwrap().set_len(40 * GB).unwrap();
        let split = Model { name: "split".into(), weights: first, ..model.clone() };
        assert!(fits(&Empty, &settings, &Model { name: "y".into(), ..model.clone() }).is_ok());
        assert_eq!(fits(&Empty, &settings, &split).unwrap_err().code, ErrorCode::NotEnoughMemory);
        // A second model is never loaded on top of what does not fit, whatever the user wants of the first.
        assert_eq!(fits_beside(&Full, &model).unwrap_err().code, ErrorCode::NotEnoughMemory);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn says_in_words_what_a_model_can_do() {
        let mut entry = entry("x");
        entry.files[0].bytes = 6_500_000_000;
        assert_eq!(abilities(&entry), "6.5 GB, sees pictures, by M");
        entry.sees = false;
        assert_eq!(abilities(&entry), "6.5 GB, text only, by M");
    }
}
