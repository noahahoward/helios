//! Loads the model when somebody needs it and lets it go soon afterwards. While the user just uses the computer, nothing is
//! loaded.
#[cfg(debug_assertions)]
use crate::replay::Replay;
use crate::{
    chat::{self, Answer, Form, Message, Speaker, Way},
    http,
    launch::{Launch, arguments},
};
use helios_core::{ErrorCode, Problem, Result, StopSignal, StopToken};
use helios_platform::{Cage, Cages, Child};
use std::{
    fs,
    io::Write,
    net::Shutdown,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

const LOAD_LIMIT: Duration = Duration::from_secs(180);
/// How long the engine may be silent. Reading a long request takes a while on small computers.
const SILENCE: Duration = Duration::from_secs(300);
/// Bytes. No token of any model is longer, so more than this times the limit is no honest answer.
const LONGEST_TOKEN: usize = 512;
const LOOK: Duration = Duration::from_millis(30);
/// So often it is asked whether an unused model may still stay.
const ASKS_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 40 } else { 20_000 });

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub name: String,
    pub weights: PathBuf,
    pub vision: Option<PathBuf>,
    /// Makes it faster. It is left out where there is no room for it.
    pub drafter: Option<PathBuf>,
    pub repairs: Vec<String>,
}

/// All files of a model that comes in several: "x-00001-of-00003.gguf" and the two that follow it.
pub fn parts(weights: &Path) -> Vec<PathBuf> {
    let split = || {
        let name = weights.file_name()?.to_str()?.strip_suffix(".gguf")?;
        let (start, count) = name.rsplit_once("-of-")?;
        let start = start.strip_suffix("-00001")?;
        let many: usize = count.parse().ok().filter(|many| count.len() == 5 && (2..=99).contains(many))?;
        Some((1..=many).map(|part| weights.with_file_name(format!("{start}-{part:05}-of-{count}.gguf"))).collect())
    };
    split().unwrap_or_else(|| vec![weights.into()])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Off,
    Loading,
    Ready,
    Failed(Problem),
}

struct Inner {
    model: Option<Model>,
    state: State,
    /// Rises with every start and end. A thread that finds another number has lost its job.
    run: u64,
    child: Option<Box<dyn Child>>,
    /// The bar that is open, the task that runs.
    users: u32,
    /// Without users, it goes then.
    until: Instant,
    /// How the model of this run takes a form. The inner None: not at all.
    way: Option<Option<Way>>,
    /// Rooms that are held. Nothing is loaded while there is one.
    rooms: u32,
    /// The run whose engine has ended by itself.
    fell: Option<u64>,
    /// What is loaded runs without the file that has come since and makes it faster. It is exchanged as soon as nobody uses it.
    is_slower: bool,
    /// A request was not among the kept answers, so from now on the model is loaded as always.
    #[cfg(debug_assertions)]
    is_missed: bool,
}

type Fits = Box<dyn Fn(&Model) -> Result<u64> + Send + Sync>;

struct Shared {
    cages: Arc<dyn Cages>,
    engine: PathBuf,
    folder: PathBuf,
    /// Asked just before loading: whether the model fits into memory right now, and how much of a conversation it can keep.
    fits: Fits,
    /// The engine gets a second slot.
    beside: bool,
    /// Asked when nobody has needed the model for a while: whether there is so much memory that it may stay all the same.
    may_stay: Box<dyn Fn() -> bool + Send + Sync>,
    #[cfg(debug_assertions)]
    replay: Option<Arc<Replay>>,
    inner: Mutex<Inner>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct Keeper(Arc<Shared>);

fn secret() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Keeper {
    /// `folder` is for the socket, the key and the log; `engine` is the program.
    pub fn new(cages: Arc<dyn Cages>, engine: PathBuf, folder: PathBuf, fits: impl Fn(&Model) -> Result<u64> + Send + Sync + 'static) -> Self {
        let inner = Inner {
            model: None,
            state: State::Off,
            run: 0,
            child: None,
            users: 0,
            until: Instant::now(),
            way: None,
            rooms: 0,
            fell: None,
            is_slower: false,
            #[cfg(debug_assertions)]
            is_missed: false,
        };
        Self(Arc::new(Shared {
            cages,
            engine,
            folder,
            fits: Box::new(fits),
            beside: false,
            may_stay: Box::new(|| false),
            #[cfg(debug_assertions)]
            replay: Replay::from_env(),
            inner: Mutex::new(inner),
            changed: Condvar::new(),
        }))
    }

    /// With a second slot, `ask_beside` is answered while `ask` still writes. Set it before the keeper is handed to anybody.
    pub fn with_beside(mut self) -> Self {
        Arc::get_mut(&mut self.0).expect("nobody else has it yet").beside = true;
        self
    }

    /// A model that nobody uses stays for as long as this says so, and whoever comes back after a break does not wait for it. Asked again and again, because another app may
    /// need the memory by then. Set it before the keeper is handed to anybody.
    pub fn with_stay(mut self, may_stay: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Arc::get_mut(&mut self.0).expect("nobody else has it yet").may_stay = Box::new(may_stay);
        self
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.inner.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Answers from this folder instead of the model where it can, see `replay`.
    #[cfg(debug_assertions)]
    pub fn with_replay(mut self, replay: Arc<Replay>) -> Self {
        Arc::get_mut(&mut self.0).expect("nobody else has it yet").replay = Some(replay);
        self
    }

    pub fn state(&self) -> State {
        let inner = self.inner();
        if self.pretends(&inner) { State::Ready } else { inner.state.clone() }
    }

    /// Whether answers may still all come from the kept ones, so that a model that is not loaded counts as ready.
    #[cfg(debug_assertions)]
    fn pretends(&self, inner: &Inner) -> bool {
        self.0.replay.is_some() && !inner.is_missed && inner.rooms == 0 && inner.model.is_some() && inner.state == State::Off
    }
    #[cfg(not(debug_assertions))]
    fn pretends(&self, _: &Inner) -> bool {
        false
    }
    pub fn model(&self) -> Option<Model> {
        self.inner().model.clone()
    }
    /// What the engine holds in memory right now.
    pub fn memory(&self) -> u64 {
        self.inner().child.as_ref().map_or(0, |child| child.memory())
    }

    /// Another model, or none. The one before goes at once.
    pub fn choose(&self, model: Option<Model>) {
        let mut inner = self.inner();
        let is_only_faster = |old: &Model, new: &Model| old.drafter.is_none() && *old == Model { drafter: None, ..new.clone() };
        if inner.model != model {
            if inner.model.as_ref().zip(model.as_ref()).is_some_and(|(old, new)| is_only_faster(old, new)) {
                inner.model = model;
                inner.is_slower = true;
                return; // the answer that is being written now goes on
            }
            inner.model = model;
            inner.way = None;
            #[cfg(debug_assertions)]
            {
                inner.is_missed = false;
            }
            self.let_go(inner);
        }
    }

    /// Somebody will probably ask something soon. Loading begins and nobody waits for it.
    pub fn open(&self) {
        let mut inner = self.inner();
        inner.users += 1;
        self.begin(inner);
    }

    /// The counterpart of `open`. After this time without anybody the model goes.
    pub fn close(&self, grace: Duration) {
        let mut inner = self.inner();
        inner.users = inner.users.saturating_sub(1);
        inner.until = Instant::now() + grace;
    }

    /// Ends the engine now, whoever uses it.
    pub fn end(&self) {
        self.let_go(self.inner());
    }

    /// Lets the model go and loads none until the room is given back: another model needs the memory.
    pub fn make_room(&self) -> Room {
        let mut inner = self.inner();
        inner.rooms += 1;
        self.let_go(inner);
        Room(self.clone())
    }

    fn let_go(&self, mut inner: MutexGuard<'_, Inner>) {
        inner.run += 1;
        inner.state = State::Off;
        let child = inner.child.take();
        drop(inner);
        self.0.changed.notify_all();
        drop(child); // ends it, which takes a moment
    }

    fn begin(&self, mut inner: MutexGuard<'_, Inner>) {
        if inner.rooms > 0 || matches!(inner.state, State::Loading | State::Ready) || self.pretends(&inner) {
            return;
        }
        let Some(model) = inner.model.clone() else { return };
        inner.run += 1;
        inner.state = State::Loading;
        inner.is_slower = false;
        let (run, keeper) = (inner.run, self.clone());
        drop(inner);
        thread::spawn(move || {
            let loaded = keeper.load(&model, run);
            let mut inner = keeper.inner();
            if inner.run != run {
                return; // somebody has ended it meanwhile
            }
            match loaded {
                Ok(()) => inner.state = State::Ready,
                Err(problem) => {
                    inner.state = State::Failed(problem);
                    let child = inner.child.take();
                    drop(inner);
                    keeper.0.changed.notify_all();
                    drop(child);
                    return;
                }
            }
            drop(inner);
            keeper.0.changed.notify_all();
            keeper.watch(run);
        });
    }

    fn own(&self) -> PathBuf {
        self.0.folder.join("main")
    }
    fn socket(&self) -> PathBuf {
        self.own().join("engine.sock")
    }
    fn key_file(&self) -> PathBuf {
        self.0.folder.join("main.key")
    }

    /// How much the model can keep in mind, and whether what makes it faster has room beside that. Keeping more in mind comes first.
    fn room(&self, model: &Model) -> Result<(u64, Option<PathBuf>)> {
        let alone = (self.0.fits)(&Model { drafter: None, ..model.clone() })?;
        let has_room = model.drafter.is_some() && (self.0.fits)(model).is_ok_and(|with| with >= alone);
        Ok((alone, model.drafter.clone().filter(|_| has_room)))
    }

    fn load(&self, model: &Model, run: u64) -> Result<()> {
        let (context, drafter) = self.room(model)?;
        let broken = |problem: std::io::Error| Problem::new(ErrorCode::EngineMissing).because(problem.kind());
        let (socket, key_file) = (self.socket(), self.key_file());
        helios_core::paths::private_folder(&self.0.folder).map_err(broken)?;
        let _ = fs::remove_file(&key_file);
        let key = secret();
        private_file(&key_file).and_then(|mut file| file.write_all(key.as_bytes())).map_err(broken)?;
        let launch = Launch {
            weights: &model.weights,
            vision: model.vision.as_deref(),
            drafter: drafter.as_deref(),
            socket: &socket,
            key: &key_file,
            context,
            beside: self.0.beside,
            repairs: model.repairs.clone(),
        };
        let readable: Vec<_> = parts(&model.weights).into_iter().chain(model.vision.clone()).chain(drafter.clone()).chain([key_file.clone()]).collect();
        let child = self.0.cages.start(Cage::Engine, &self.0.engine, &arguments(&launch), &readable, &self.own())?;
        {
            let mut inner = self.inner();
            if inner.run != run {
                return Err(Problem::new(ErrorCode::Stopped)); // the child ends here
            }
            inner.child = Some(child);
        }
        let end = Instant::now() + LOAD_LIMIT;
        while Instant::now() < end {
            let looked = http::connect(&socket, Duration::from_secs(2)).and_then(|stream| http::send(stream, &key, "/health", None));
            let healthy = looked.is_ok_and(|reply| reply.status == 200);
            let mut inner = self.inner();
            if inner.run != run {
                return Err(Problem::new(ErrorCode::Stopped));
            }
            if healthy {
                return Ok(());
            }
            if !inner.child.as_mut().is_some_and(|child| child.is_running()) {
                return Err(Problem::about(ErrorCode::EngineCrashed, &model.name));
            }
            drop(inner);
            thread::sleep(LOOK);
        }
        Err(Problem::about(ErrorCode::EngineLoadTimeout, &model.name))
    }

    /// Lets the model go when nobody has needed it for a while, and notices when the engine ends by itself.
    fn watch(&self, run: u64) {
        loop {
            thread::sleep(LOOK * 4);
            let mut inner = self.inner();
            if inner.run != run {
                return;
            }
            let is_running = inner.child.as_mut().is_some_and(|child| child.is_running());
            if !is_running {
                inner.fell = Some(run);
            }
            if !is_running {
                self.let_go(inner);
                return;
            }
            if inner.users == 0 && Instant::now() >= inner.until {
                // Without the lock: counting the memory takes a moment.
                drop(inner);
                let stays = (self.0.may_stay)();
                let mut inner = self.inner();
                if inner.run != run {
                    return;
                }
                if inner.users > 0 || Instant::now() < inner.until {
                    continue; // somebody has come meanwhile
                }
                if !stays || inner.is_slower {
                    self.let_go(inner);
                    return;
                }
                inner.until = Instant::now() + ASKS_AGAIN;
            }
        }
    }

    /// Asks the model. `tell` gets the whole answer so far, whenever something was added. A stop ends it within a moment.
    /// With a `form`, the answer is in it, or the problem says that this model cannot do that.
    pub fn ask(&self, messages: &[Message], limit: u32, form: Option<&Form>, stop: (&StopSignal, StopToken), tell: &mut dyn FnMut(&str)) -> Result<Answer> {
        self.open();
        let mut once = |run: &mut u64| {
            self.ready(stop)?;
            *run = self.inner().run;
            match form {
                None => self.talk(chat::body(messages, limit, None, self.slot(0)), limit, None, stop, tell),
                Some(form) => self.formed(messages, limit, form, self.slot(0), stop, tell),
            }
        };
        let mut run = 0;
        let mut answer = once(&mut run);
        if answer.as_ref().is_err_and(|problem| problem.code == ErrorCode::EngineCrashed) && self.has_fallen(run, stop) {
            // Nothing has been done with half an answer, so asking for it again is harmless.
            self.begin(self.inner());
            answer = once(&mut run);
        }
        self.close(helios_core::tunables::MODEL_IDLE);
        // Closing the connection looks like a dead engine from here. What counts is why.
        stop.0.check(stop.1)?;
        answer
    }

    /// Asks for a reply that follows these rules as a whole. Whether the model would write like that by itself is not tried out.
    pub fn ask_by_rules(&self, messages: &[Message], limit: u32, rules: &str, stop: (&StopSignal, StopToken)) -> Result<Answer> {
        self.open();
        let answer = self.ready(stop).and_then(|()| self.talk(chat::ruled(messages, limit, rules), limit, None, stop, &mut |_| ()));
        self.close(helios_core::tunables::MODEL_IDLE);
        stop.0.check(stop.1)?;
        answer
    }

    /// Something else than words, such as speech: the whole reply to one request, at most so many bytes.
    pub(crate) fn fetch(&self, path: &str, body: &str, most: u64, stop: (&StopSignal, StopToken)) -> Result<Vec<u8>> {
        self.open();
        let reply = self.really_ready(stop).and_then(|()| {
            let key = fs::read_to_string(self.key_file()).map_err(|problem| Problem::new(ErrorCode::EngineMissing).because(problem.kind()))?;
            let reply = http::send(http::connect(&self.socket(), SILENCE)?, &key, path, Some(body))?;
            if reply.status == 200 { crate::speech::read_all(reply, most) } else { Err(Problem::new(ErrorCode::EngineRefused).because(reply.status)) }
        });
        self.close(helios_core::tunables::MODEL_IDLE);
        reply
    }

    /// Asks the model to think before it answers, in its own words and in no form.
    pub fn think(&self, messages: &[Message], limit: u32, stop: (&StopSignal, StopToken)) -> Result<Answer> {
        self.open();
        let answer = self.ready(stop).and_then(|()| self.talk(chat::thinking(messages, limit, self.slot(0)), limit, None, stop, &mut |_| ()));
        self.close(helios_core::tunables::MODEL_IDLE);
        stop.0.check(stop.1)?;
        answer
    }

    /// Whether there is a second place in the engine. Without it a question beside another one would push that one's memory out.
    pub fn has_beside(&self) -> bool {
        self.slot(1).is_some()
    }

    /// A short question beside whatever is being asked. It loads nothing: without a model that is ready there is no answer.
    pub fn ask_beside(&self, messages: &[Message], limit: u32, form: &Form, stop: (&StopSignal, StopToken), tell: &mut dyn FnMut(&str)) -> Result<Answer> {
        let run = {
            let mut inner = self.inner();
            if inner.state != State::Ready && !self.pretends(&inner) {
                return Err(Problem::new(ErrorCode::NoModel));
            }
            inner.users += 1;
            inner.run
        };
        let answer = self.formed(messages, limit, form, self.slot(1), stop, tell);
        self.close(helios_core::tunables::MODEL_IDLE);
        stop.0.check(stop.1)?;
        // Let go meanwhile, to make room for another model: then there was no model for this, and nothing has crashed.
        answer.map_err(|problem| if self.inner().run == run { problem } else { Problem::new(ErrorCode::NoModel) })
    }

    /// Whether the engine of this run has ended by itself, and not because somebody wanted it. The connection closes a moment earlier.
    fn has_fallen(&self, run: u64, stop: (&StopSignal, StopToken)) -> bool {
        let end = Instant::now() + LOOK * 8;
        while Instant::now() < end && stop.0.check(stop.1).is_ok() {
            let inner = self.inner();
            if inner.run != run {
                return inner.fell == Some(run);
            }
            drop(inner);
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn slot(&self, slot: u8) -> Option<u8> {
        self.0.beside.then_some(slot)
    }

    fn formed(
        &self,
        messages: &[Message],
        limit: u32,
        form: &Form,
        slot: Option<u8>,
        stop: (&StopSignal, StopToken),
        tell: &mut dyn FnMut(&str),
    ) -> Result<Answer> {
        let way = self.way(slot, stop)?.ok_or_else(|| Problem::new(ErrorCode::BadReply).because("takes no form"))?;
        self.talk(chat::body(messages, limit, Some((form, way)), slot), limit, Some((form, way)), stop, tell)
    }

    /// Waits until the model is loaded.
    pub fn ready(&self, (signal, token): (&StopSignal, StopToken)) -> Result<()> {
        let mut inner = self.inner();
        if inner.model.is_none() {
            return Err(Problem::new(ErrorCode::NoModel));
        }
        loop {
            signal.check(token)?;
            if self.pretends(&inner) {
                return Ok(());
            }
            match &inner.state {
                State::Ready => return Ok(()),
                State::Failed(problem) => return Err(problem.clone()),
                State::Off if inner.rooms == 0 => return Err(Problem::new(ErrorCode::EngineCrashed)),
                State::Off | State::Loading => {}
            }
            let waited = self.0.changed.wait_timeout(inner, Duration::from_millis(50));
            inner = waited.unwrap_or_else(|broken| broken.into_inner()).0;
        }
    }

    /// Loads the model also where kept answers have made it look ready, and waits for it.
    fn really_ready(&self, stop: (&StopSignal, StopToken)) -> Result<()> {
        #[cfg(debug_assertions)]
        if self.0.replay.is_some() {
            let mut inner = self.inner();
            inner.is_missed = true;
            self.begin(inner);
        }
        self.ready(stop)
    }

    /// What tells one model's kept answers from another's: the request does not say which model it is for.
    #[cfg(debug_assertions)]
    fn identity(&self) -> String {
        let size = |file: &Path| fs::metadata(file).map_or(0, |file| file.len());
        let Some(model) = self.model() else { return String::new() };
        let weights: u64 = parts(&model.weights).iter().map(|part| size(part)).sum();
        let vision = model.vision.as_ref().map(|file| (file.file_name(), size(file)));
        format!("{} {:?} {weights} {vision:?} {:?} engine {}", model.name, model.weights.file_name(), model.repairs, size(&self.0.engine))
    }

    /// Tries out once how this model takes a form.
    fn way(&self, slot: Option<u8>, stop: (&StopSignal, StopToken)) -> Result<Option<Way>> {
        if let Some(way) = self.inner().way {
            return Ok(way);
        }
        let form = Form { start: "{\"say\":\"".into(), rules: "root ::= [a-z]{1,8} \"\\\",\\\"ok\\\":true}\"\n".into(), schema: String::new() };
        let question = [Message::new(Speaker::User, "Answer with JSON: {\"say\":\"hello\",\"ok\":true}")];
        let (mut found, mut failed) = (None, None);
        for way in [Way::Direct, Way::Continued] {
            let reply = self.talk(chat::body(&question, 40, Some((&form, way)), slot), 40, Some((&form, way)), stop, &mut |_| ());
            stop.0.check(stop.1)?;
            match reply {
                Ok(reply) if helios_core::Json::parse(reply.text.trim().as_bytes()).is_ok_and(|json| json.get("ok").is_some()) => {
                    found = Some(way);
                    break;
                }
                Ok(_) => {}
                Err(problem) => failed = Some(problem),
            }
        }
        // If the engine itself failed, nobody knows what the model can do. The next question finds out.
        if let (None, Some(problem)) = (found, failed) {
            return Err(problem);
        }
        self.inner().way = Some(found);
        Ok(found)
    }

    fn talk(
        &self,
        body: String,
        limit: u32,
        form: Option<(&Form, Way)>,
        (signal, token): (&StopSignal, StopToken),
        tell: &mut dyn FnMut(&str),
    ) -> Result<Answer> {
        #[cfg(debug_assertions)]
        if let Some(replay) = &self.0.replay {
            signal.check(token)?;
            if let Some(answer) = replay.find(&self.identity(), &body) {
                tell(&answer.text);
                return Ok(answer);
            }
            // One word is only ever asked for to read ahead, and it is thrown away: no reason to load anything.
            if limit == 1 && self.pretends(&self.inner()) {
                return Ok(Answer::default());
            }
            self.really_ready((signal, token))?;
        }
        let key = fs::read_to_string(self.key_file()).map_err(|problem| Problem::new(ErrorCode::EngineMissing).because(problem.kind()))?;
        let stream = http::connect(&self.socket(), SILENCE)?;
        // Before anything is sent: the engine reads for a while before it says its first word, and a stop must not wait for that.
        let handle = stream.try_clone().map_err(|problem| Problem::new(ErrorCode::EngineCrashed).because(problem.kind()))?;
        let _ends_with_a_stop = signal.on_trip(move |_| _ = handle.shutdown(Shutdown::Both));
        signal.check(token)?;
        let reply = http::send(stream, &key, "/v1/chat/completions", Some(&body))?;
        if reply.status != 200 {
            return Err(Problem::new(ErrorCode::EngineRefused).because(reply.status));
        }
        let mut answer = Answer::default();
        reply.events(|event| {
            let grew = chat::take(event, &mut answer)?;
            if answer.text.len() > limit as usize * LONGEST_TOKEN {
                return Err(Problem::new(ErrorCode::EngineRefused).because("longer than allowed"));
            }
            if grew {
                with_start(&mut answer.text, form);
                tell(&answer.text);
            }
            Ok(true)
        })?;
        #[cfg(debug_assertions)]
        {
            keep_turn(&body, &answer.text);
            if let Some(replay) = self.0.replay.as_ref().filter(|_| limit > 1) {
                replay.keep(&self.identity(), &body, &answer);
            }
        }
        Ok(answer)
    }
}

/// For tests of single decisions: everything that was asked, pictures included, and the reply. Never in a finished build.
#[cfg(debug_assertions)]
fn keep_turn(body: &str, reply: &str) {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let Some(folder) = std::env::var_os("HELIOS_KEEP_TURNS").map(PathBuf::from) else { return };
    let name = format!("{:05}", NUMBER.fetch_add(1, SeqCst));
    let _ = fs::write(folder.join(format!("{name}.json")), body);
    let _ = fs::write(folder.join(format!("{name}.txt")), reply);
}

/// Some templates give the handed-in beginning back and some do not. Afterwards it is always there, once.
fn with_start(text: &mut String, form: Option<(&Form, Way)>) {
    if let Some((form, Way::Continued)) = form
        && !text.starts_with(form.start.as_str())
        && !form.start.starts_with(text.as_str())
    {
        text.insert_str(0, &form.start);
    }
}

fn private_file(path: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

/// The memory is for somebody else as long as this lives.
pub struct Room(Keeper);

impl Drop for Room {
    fn drop(&mut self) {
        let mut inner = self.0.inner();
        inner.rooms -= 1;
        if inner.rooms == 0 && inner.users > 0 {
            self.0.begin(inner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::StopReason;
    use std::{
        io::{BufRead, BufReader, Read},
        os::unix::net::UnixListener,
        sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
    };

    /// An engine that answers slowly, word by word, until it is ended.
    #[derive(Default)]
    struct Pretend {
        starts: AtomicU32,
        alive: Arc<AtomicBool>,
        /// It takes this many looks at its health until it is ready.
        slow: u32,
        dies: bool,
        /// So many starts end by themselves in the middle of an answer.
        falls: u32,
        /// Connections that were closed in the middle of an answer.
        broken_off: Arc<AtomicU32>,
        /// Reads for this long before the first word.
        thinks: Duration,
        asked: Arc<Mutex<Vec<String>>>,
    }
    struct Program(Arc<AtomicBool>);
    impl Child for Program {
        fn id(&self) -> u32 {
            1
        }
        fn input(&mut self) -> Option<Box<dyn Write + Send>> {
            None
        }
        fn output(&mut self) -> Option<Box<dyn Read + Send>> {
            None
        }
        fn end(&mut self, _: Duration) {
            self.0.store(false, SeqCst);
        }
        fn is_running(&mut self) -> bool {
            self.0.load(SeqCst)
        }
        fn went_well(&mut self) -> bool {
            false
        }
        fn memory(&self) -> u64 {
            7
        }
    }
    impl Drop for Program {
        fn drop(&mut self) {
            self.0.store(false, SeqCst);
        }
    }
    impl Cages for Pretend {
        fn start(&self, cage: Cage, _: &Path, arguments: &[String], readable: &[PathBuf], own: &Path) -> Result<Box<dyn Child>> {
            assert!(cage == Cage::Engine && readable.iter().any(|path| path.ends_with("main.key")));
            self.starts.fetch_add(1, SeqCst);
            self.alive.store(!self.dies, SeqCst);
            fs::create_dir_all(own).unwrap();
            let socket = &arguments[arguments.iter().position(|word| word == "--host").unwrap() + 1];
            let _ = fs::remove_file(socket);
            let listener = UnixListener::bind(socket).unwrap();
            listener.set_nonblocking(true).unwrap();
            let (alive, broken_off, asked) = (self.alive.clone(), self.broken_off.clone(), self.asked.clone());
            let (mut slow, thinks, falls) = (self.slow, self.thinks, self.starts.load(SeqCst) <= self.falls);
            thread::spawn(move || {
                while alive.load(SeqCst) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    };
                    stream.set_nonblocking(false).unwrap();
                    let mut from = BufReader::new(stream.try_clone().unwrap());
                    let (mut first, mut line, mut length) = (String::new(), String::new(), 0);
                    from.read_line(&mut first).unwrap();
                    while from.read_line(&mut line).unwrap() > 2 {
                        if let Some(value) = line.strip_prefix("Content-Length: ") {
                            length = value.trim().parse().unwrap();
                        }
                        line.clear();
                    }
                    if first.contains("/health") {
                        let status = if slow > 0 { "503 Busy" } else { "200 OK" };
                        slow = slow.saturating_sub(1);
                        let _ = stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").as_bytes());
                        continue;
                    }
                    let mut body = vec![0; length];
                    from.read_exact(&mut body).unwrap();
                    asked.lock().unwrap().push(String::from_utf8(body).unwrap());
                    thread::sleep(thinks);
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
                    for word in ["It ", "is ", "441", "."] {
                        let event = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{word}\"}}}}]}}\n\n");
                        if stream.write_all(event.as_bytes()).is_err() {
                            broken_off.fetch_add(1, SeqCst);
                            break;
                        }
                        if falls {
                            alive.store(false, SeqCst);
                            return;
                        }
                        thread::sleep(Duration::from_millis(20));
                    }
                    let _ = stream.write_all(b"data: [DONE]\n\n");
                }
            });
            Ok(Box::new(Program(self.alive.clone())))
        }
    }

    struct Bench {
        keeper: Keeper,
        cages: Arc<Pretend>,
        folder: PathBuf,
        signal: StopSignal,
    }
    impl Bench {
        fn new(pretend: Pretend) -> Self {
            Self::fitting(pretend, |_| Ok(16_384))
        }
        fn fitting(pretend: Pretend, fits: impl Fn(&Model) -> Result<u64> + Send + Sync + 'static) -> Self {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let folder = std::env::temp_dir().join(format!("hk-{}-{}", std::process::id(), COUNT.fetch_add(1, SeqCst)));
            let cages = Arc::new(pretend);
            let keeper = Keeper::new(cages.clone(), "/engine".into(), folder.clone(), fits);
            keeper.choose(Some(model("Holo")));
            Self { keeper, cages, folder, signal: StopSignal::default() }
        }
        fn staying(pretend: Pretend, may_stay: impl Fn() -> bool + Send + Sync + 'static) -> Self {
            // One of its own for each: two tests with the same socket end each other's engine.
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let folder = std::env::temp_dir().join(format!("hk-{}-stays-{}", std::process::id(), COUNT.fetch_add(1, SeqCst)));
            let cages = Arc::new(pretend);
            let keeper = Keeper::new(cages.clone(), "/engine".into(), folder.clone(), |_| Ok(16_384)).with_stay(may_stay);
            keeper.choose(Some(model("Holo")));
            Self { keeper, cages, folder, signal: StopSignal::default() }
        }
        fn ask(&self, tell: &mut dyn FnMut(&str)) -> Result<Answer> {
            self.keeper.ask(&[Message::new(crate::Speaker::User, "18% of 2450?")], 100, None, (&self.signal, self.signal.token()), tell)
        }
        #[track_caller]
        fn until(&self, state: State) {
            let end = Instant::now() + Duration::from_secs(3);
            while self.keeper.state() != state {
                assert!(Instant::now() < end, "still {:?}", self.keeper.state());
                thread::sleep(Duration::from_millis(2));
            }
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            self.keeper.end();
            let _ = fs::remove_dir_all(&self.folder);
        }
    }
    fn model(name: &str) -> Model {
        Model { name: name.into(), weights: "/w".into(), vision: None, drafter: None, repairs: vec![] }
    }

    /// It guesses ahead, which is no reason to remember less, to be refused, or to be thrown out in the middle of an answer.
    #[test]
    fn what_makes_a_model_faster_is_used_where_it_has_room_and_never_disturbs() {
        let swift = || Model { drafter: Some("/d".into()), ..model("Holo") };
        for (fits, is_used) in [(Ok(16_384), true), (Ok(8_192), false), (Err(Problem::new(ErrorCode::NotEnoughMemory)), false)] {
            let b = Bench::fitting(Pretend::default(), move |model| if model.drafter.is_some() { fits.clone() } else { Ok(16_384) });
            assert_eq!(b.keeper.room(&swift()).unwrap(), (16_384, is_used.then(|| "/d".into())));
        }
        let b = Bench::staying(Pretend::default(), || true);
        b.keeper.open();
        b.until(State::Ready);
        b.keeper.choose(Some(swift()));
        thread::sleep(ASKS_AGAIN * 4);
        assert_eq!((b.keeper.state(), b.cages.starts.load(SeqCst)), (State::Ready, 1), "somebody uses it");
        b.keeper.close(Duration::ZERO);
        b.until(State::Off);
        b.keeper.open();
        b.until(State::Ready);
        b.keeper.close(Duration::ZERO);
        thread::sleep(ASKS_AGAIN * 4);
        assert_eq!((b.keeper.state(), b.cages.starts.load(SeqCst)), (State::Ready, 2), "and from then on it stays as before");
    }

    /// The launch switches thinking off, so each request that wants it has to say so itself.
    #[test]
    fn a_model_in_parts_is_read_whole() {
        let names = |path: &str| parts(Path::new(path)).iter().map(|part| part.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(names("/m/x-00001-of-00002.gguf"), ["/m/x-00001-of-00002.gguf", "/m/x-00002-of-00002.gguf"]);
        for whole in ["/m/x.gguf", "/m/x-00002-of-00002.gguf", "/m/x-00001-of-99999.gguf", "/m/x-00001-of-2.gguf"] {
            assert_eq!(names(whole), [whole]);
        }
    }

    #[test]
    fn a_thought_is_asked_for_with_thinking_on() {
        let b = Bench::new(Pretend::default());
        let ask = [Message::new(crate::Speaker::User, "Plan it.")];
        assert_eq!(b.keeper.think(&ask, 100, (&b.signal, b.signal.token())).unwrap().text, "It is 441.");
        b.ask(&mut |_| ()).unwrap();
        let asked = b.cages.asked.lock().unwrap().clone();
        assert!(asked[0].contains(r#""enable_thinking":true"#) && asked[0].contains(r#""reasoning_budget_tokens":2048"#), "{}", asked[0]);
        assert!(!asked[0].contains("reasoning_effort") && !asked[0].contains("grammar") && asked[0].contains(r#""max_tokens":2148"#));
        assert!(asked[1].contains(r#""enable_thinking":false"#) && asked[1].contains(r#""reasoning_effort":"none""#), "as before");
    }

    /// While another model needs the memory, nothing may load this one, not even the bar that opens.
    #[test]
    fn makes_room_and_comes_back() {
        let b = Bench::new(Pretend::default());
        b.keeper.open();
        b.until(State::Ready);
        let room = b.keeper.make_room();
        assert!(b.keeper.state() == State::Off && !b.cages.alive.load(SeqCst));
        b.keeper.open();
        let (keeper, signal) = (b.keeper.clone(), b.signal.clone());
        let waits = thread::spawn(move || keeper.ready((&signal, signal.token())));
        thread::sleep(Duration::from_millis(100));
        assert!(b.cages.starts.load(SeqCst) == 1 && !waits.is_finished(), "it waits and loads nothing");
        drop(room);
        assert_eq!(waits.join().unwrap(), Ok(()));
        assert_eq!(b.cages.starts.load(SeqCst), 2, "whoever still needs it gets it back");
    }

    #[test]
    fn answers_and_shows_every_word() {
        let b = Bench::new(Pretend { slow: 3, ..Pretend::default() });
        assert_eq!((b.keeper.state(), b.cages.starts.load(SeqCst), b.keeper.memory()), (State::Off, 0, 0), "nothing runs when idle");
        let mut seen = vec![];
        let answer = b.ask(&mut |text| seen.push(text.to_string())).unwrap();
        assert_eq!((answer.text.as_str(), seen), ("It is 441.", vec!["It ".to_string(), "It is ".into(), "It is 441".into(), "It is 441.".into()]));
        b.ask(&mut |_| ()).unwrap();
        assert_eq!((b.cages.starts.load(SeqCst), b.keeper.memory()), (1, 7), "it stays for the next question");
        assert!(b.cages.asked.lock().unwrap()[0].contains("18% of 2450?"));
    }

    /// With much memory it stays, and when another app needs that it goes.
    #[test]
    fn stays_as_long_as_there_is_plenty_of_memory() {
        let plenty = Arc::new(AtomicBool::new(true));
        let says = plenty.clone();
        let b = Bench::staying(Pretend::default(), move || says.load(SeqCst));
        b.keeper.open();
        b.until(State::Ready);
        b.keeper.close(Duration::from_millis(20));
        thread::sleep(Duration::from_millis(400));
        assert_eq!(b.keeper.state(), State::Ready);
        plenty.store(false, SeqCst);
        b.until(State::Off);
        assert!(!b.cages.alive.load(SeqCst) && b.cages.starts.load(SeqCst) == 1);
    }

    /// The model loads while the user is still typing, and goes if they change their mind.
    #[test]
    fn loads_with_the_bar_and_goes_with_it() {
        let b = Bench::new(Pretend { slow: 5, ..Pretend::default() });
        let start = Instant::now();
        b.keeper.open();
        assert!(start.elapsed() < Duration::from_millis(20), "typing is never blocked");
        b.until(State::Ready);
        thread::sleep(Duration::from_millis(300));
        assert_eq!(b.keeper.state(), State::Ready, "as long as the bar is open");
        b.keeper.close(Duration::from_millis(50));
        b.until(State::Off);
        assert!(!b.cages.alive.load(SeqCst));
    }

    #[test]
    fn a_stop_breaks_off_the_answer() {
        let b = Bench::new(Pretend::default());
        let (signal, mut stopped) = (b.signal.clone(), None);
        let problem = b.ask(&mut |_| {
            if stopped.is_none() {
                stopped = Some(Instant::now());
                signal.trip(StopReason::Hotkey);
            }
        });
        assert_eq!(problem.unwrap_err().code, ErrorCode::Stopped);
        assert!(stopped.unwrap().elapsed() < Duration::from_millis(100));
        b.ask(&mut |_| ()).unwrap();
        assert!(b.cages.broken_off.load(SeqCst) == 1 && b.cages.starts.load(SeqCst) == 1, "the engine heard it and goes on living");
    }

    /// With a long request the engine reads for seconds before the first word comes.
    #[test]
    fn a_stop_works_before_the_first_word() {
        let b = Bench::new(Pretend { thinks: Duration::from_secs(2), ..Pretend::default() });
        b.keeper.open();
        b.until(State::Ready);
        let signal = b.signal.clone();
        let stopped = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            signal.trip(StopReason::Hotkey);
            Instant::now()
        });
        assert_eq!(b.ask(&mut |_| ()).unwrap_err().code, ErrorCode::Stopped);
        assert!(stopped.join().unwrap().elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn a_stop_ends_the_waiting_too() {
        let b = Bench::new(Pretend { slow: 1000, ..Pretend::default() });
        let signal = b.signal.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            signal.trip(StopReason::Hotkey);
        });
        assert_eq!(b.ask(&mut |_| ()).unwrap_err().code, ErrorCode::Stopped);
    }

    #[test]
    fn says_why_it_does_not_work() {
        let code = |b: &Bench| b.ask(&mut |_| ()).unwrap_err();
        let dead = Bench::new(Pretend { dies: true, slow: 9, ..Pretend::default() });
        assert_eq!(code(&dead), Problem::about(ErrorCode::EngineCrashed, "Holo"));
        let full = Bench::fitting(Pretend::default(), |model| Err(Problem::about(ErrorCode::NotEnoughMemory, &model.name)));
        assert_eq!((code(&full).code, full.cages.starts.load(SeqCst)), (ErrorCode::NotEnoughMemory, 0), "asked before anything is loaded");
        full.keeper.choose(None);
        assert_eq!(code(&full).code, ErrorCode::NoModel);
    }

    #[test]
    fn another_model_takes_its_place() {
        let b = Bench::new(Pretend::default());
        b.ask(&mut |_| ()).unwrap();
        b.keeper.choose(Some(model("Holo")));
        assert_eq!(b.keeper.state(), State::Ready, "the same one stays");
        b.keeper.choose(Some(model("Qwen")));
        assert!(b.keeper.state() == State::Off && !b.cages.alive.load(SeqCst));
        b.ask(&mut |_| ()).unwrap();
        assert_eq!(b.cages.starts.load(SeqCst), 2);
    }

    /// The engine ends by itself. The next question starts it again.
    #[test]
    fn comes_back_after_a_crash() {
        let b = Bench::new(Pretend::default());
        b.ask(&mut |_| ()).unwrap();
        b.cages.alive.store(false, SeqCst);
        b.until(State::Off);
        assert_eq!(b.ask(&mut |_| ()).unwrap().text, "It is 441.");
    }

    /// It ends in the middle of an answer. Nobody has to ask again, but it is tried only once more.
    #[test]
    fn an_answer_that_breaks_off_with_the_engine_is_asked_for_once_more() {
        let b = Bench::new(Pretend { falls: 1, ..Pretend::default() });
        assert_eq!(b.ask(&mut |_| ()).unwrap().text, "It is 441.");
        assert_eq!(b.cages.starts.load(SeqCst), 2);
        let b = Bench::new(Pretend { falls: 9, ..Pretend::default() });
        assert_eq!(b.ask(&mut |_| ()).unwrap_err().code, ErrorCode::EngineCrashed);
        assert_eq!(b.cages.starts.load(SeqCst), 2);
    }

    /// The user has switched the model off. That is no crash.
    #[test]
    fn a_model_that_was_ended_is_not_loaded_again() {
        let b = Bench::new(Pretend { thinks: Duration::from_millis(200), ..Pretend::default() });
        let keeper = b.keeper.clone();
        thread::spawn(move || {
            while keeper.state() != State::Ready {
                thread::sleep(Duration::from_millis(1));
            }
            thread::sleep(Duration::from_millis(50));
            keeper.end();
        });
        let _ = b.ask(&mut |_| ());
        assert_eq!((b.cages.starts.load(SeqCst), b.keeper.state()), (1, State::Off));
    }
}
