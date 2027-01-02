//! The side of the running Helios: listens while the switch is on, and puts every call through the gate.
use crate::{
    Admit, Gate, Holder, Program, Refusal, Serves, Stop, Tool, Who,
    message::{self, Line, Lines, Message},
};
use helios_core::{Json, paths};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{self, BufReader, Write},
    net::Shutdown,
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

pub const MOST_CONNECTIONS: usize = 3;
/// Calls of one connection that may wait for the one before them.
const MOST_WAITING: usize = 8;

pub(crate) const HELLO: &str = "notifications/helios/hello";
pub(crate) const FULL: &str = "notifications/helios/full";

/// What has started the `helios --mcp` at the other end. None refuses the connection: another user, or not Helios. In the app this
/// is `helios_mac::other_end`.
pub type Callers = Box<dyn Fn(&UnixStream) -> Option<Program> + Send + Sync>;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// A connection that has not begun within this is closed.
    pub hello: Duration,
    /// And one that has had nothing to do for this long. `helios --mcp` connects again by itself.
    pub idle: Duration,
    /// How long the other end may take to accept a reply.
    pub write: Duration,
    /// How long a call waits for the question of another connection to be answered.
    pub question: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { hello: Duration::from_secs(10), idle: Duration::from_secs(600), write: Duration::from_secs(10), question: Duration::from_secs(60) }
    }
}

struct Waiting {
    id: Json,
    tool: Tool,
    arguments: Json,
}

struct Running {
    id: Json,
    stop: Stop,
    is_cancelled: bool,
}

struct Link {
    who: Who,
    stream: UnixStream,
    out: Out,
    waiting: VecDeque<Waiting>,
    running: Option<Running>,
    /// A thread is working through `waiting`.
    is_busy: bool,
    done_at: Instant,
}

#[derive(Default)]
struct State {
    gate: Gate,
    /// The number of the listener while the switch is on.
    listening: Option<u64>,
    links: BTreeMap<u64, Link>,
    /// The calls that run, by connection. They stay here until they return, also when their connection is long gone.
    calls: BTreeMap<u64, Stop>,
    last: u64,
}

struct Shared {
    state: Mutex<State>,
    serves: Arc<dyn Serves>,
    callers: Callers,
    limits: Limits,
}

#[derive(Clone)]
struct Out(Arc<Mutex<UnixStream>>);

impl Out {
    fn send(&self, message: &Json) {
        let mut stream = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        let line = format!("{message}\n");
        // Half a line must not be followed by another.
        if stream.write_all(line.as_bytes()).is_err() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// One for the whole app. Off until `switch(true)`. Dropping it switches it off.
pub struct Server {
    shared: Arc<Shared>,
    socket: PathBuf,
}

impl Server {
    /// `socket`: `helios_mcp::socket(&paths::run())`.
    pub fn new(serves: Arc<dyn Serves>, callers: Callers, socket: PathBuf, limits: Limits) -> Self {
        let state = State::default();
        Self { shared: Arc::new(Shared { state: Mutex::new(state), serves, callers, limits }), socket }
    }

    /// The switch of the settings. Off ends every connection and every call.
    pub fn switch(&self, on: bool) -> io::Result<()> {
        let mut state = self.shared.state();
        if on {
            if state.listening.is_none() {
                let listener = listen(&self.socket)?;
                state.last += 1;
                let number = state.last;
                state.listening = Some(number);
                state.gate.switch(true);
                let shared = self.shared.clone();
                thread::spawn(move || shared.accept(listener, number));
            }
            return Ok(());
        }
        state.gate.switch(false);
        if state.listening.take().is_none() {
            return Ok(());
        }
        let ended = state.running();
        let mut gone = vec![];
        for (connection, link) in std::mem::take(&mut state.links) {
            let _ = link.stream.shutdown(Shutdown::Both);
            gone.push(connection);
        }
        // Wakes the thread that waits for the next one, which then ends.
        let _ = UnixStream::connect(&self.socket);
        let _ = fs::remove_file(&self.socket);
        drop(state);
        ended.iter().for_each(Stop::trip);
        gone.into_iter().for_each(|connection| self.shared.serves.gone(connection));
        Ok(())
    }

    /// The stop key. Ends the running calls and, while the switch is on, every yes. Nothing runs, whoever is connected then, until
    /// the user allows it again (`allow_again`). Neither connecting anew nor the switch lifts that.
    pub fn stop(&self) {
        let ended = {
            let mut state = self.shared.state();
            if state.gate.is_on() {
                state.gate.stop();
            }
            state.running()
        };
        ended.iter().for_each(Stop::trip);
    }

    /// Only the user does this, in Helios: lifts a stop, every no and the limit of questions. Who wants in is asked about again.
    pub fn allow_again(&self) {
        self.shared.state().gate.allow_again();
    }

    /// Whether to show the user that `allow_again` would change something.
    pub fn is_blocked(&self) -> bool {
        self.shared.state().gate.is_blocked()
    }

    pub fn is_stopped(&self) -> bool {
        self.shared.state().gate.is_stopped()
    }

    /// The user ends the use by one of those `connected`. It counts as a no, so it ends all of the same `Program::key`.
    pub fn end(&self, connection: u64) {
        let ended = {
            let mut state = self.shared.state();
            let Some(key) = state.links.get(&connection).map(|link| link.who.program.key().to_string()) else { return };
            state.gate.end(connection, &key);
            let same = state.links.iter().filter(|(_, link)| link.who.program.key() == key);
            same.filter_map(|(number, _)| state.calls.get(number).cloned()).collect::<Vec<_>>()
        };
        ended.iter().for_each(Stop::trip);
    }

    pub fn connected(&self) -> Vec<Who> {
        self.shared.state().links.values().map(|link| link.who.clone()).collect()
    }

    /// Before a task of Helios uses the screen. The user's own request wins: the outside call that has it is ended, and so is the
    /// one whose question is open, and none gets in until `give_screen`. Nothing else of that program is taken back. False as long
    /// as that call has not returned or a card of that question is up; ask again in a moment.
    pub fn take_screen(&self) -> bool {
        let (is_ours, ended) = {
            let mut state = self.shared.state();
            let is_claimed = state.gate.claim();
            let holder = match state.gate.screen() {
                Some(Holder::Outside(connection)) => Some(connection),
                _ => None,
            };
            // A question can be open while nobody has the screen.
            let asking = state.gate.asking();
            let ended: Vec<Stop> = [holder, asking].into_iter().flatten().filter_map(|connection| state.calls.get(&connection).cloned()).collect();
            (is_claimed && asking.is_none(), ended)
        };
        ended.iter().for_each(Stop::trip);
        is_ours
    }

    pub fn give_screen(&self) {
        self.shared.state().gate.unclaim();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.switch(false);
    }
}

/// A socket only this user can reach. One left over by a crash is replaced.
fn listen(socket: &std::path::Path) -> io::Result<UnixListener> {
    if let Some(folder) = socket.parent() {
        paths::private_folder(folder)?;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    }
    let is_left_over = fs::symlink_metadata(socket).is_ok_and(|file| file.file_type().is_socket())
        && UnixStream::connect(socket).is_err_and(|problem| problem.kind() == io::ErrorKind::ConnectionRefused);
    if is_left_over {
        fs::remove_file(socket)?;
    }
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

impl State {
    fn running(&self) -> Vec<Stop> {
        self.calls.values().cloned().collect()
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn accept(self: Arc<Self>, listener: UnixListener, number: u64) {
        for stream in listener.incoming() {
            if self.state().listening != Some(number) {
                return;
            }
            let Ok(stream) = stream else {
                // Out of files, for example. Not a reason to spin.
                thread::sleep(Duration::from_millis(200));
                continue;
            };
            // Reading a signature takes a moment, and the next one should not wait for it.
            let shared = self.clone();
            thread::spawn(move || {
                if let Some(program) = (shared.callers)(&stream) {
                    shared.welcome(stream, program, number);
                }
            });
        }
    }

    fn welcome(self: Arc<Self>, stream: UnixStream, program: Program, number: u64) {
        let _ = stream.set_write_timeout(Some(self.limits.write));
        let _ = stream.set_read_timeout(Some(self.limits.hello));
        let (Ok(writes), Ok(reads)) = (stream.try_clone(), stream.try_clone()) else { return };
        let out = Out(Arc::new(Mutex::new(writes)));
        let mut state = self.state();
        if state.listening != Some(number) {
            return;
        }
        if state.links.len() >= MOST_CONNECTIONS {
            drop(state);
            out.send(&message::notification(FULL, message::object([])));
            return;
        }
        state.last += 1;
        let connection = state.last;
        let who = Who { program, claims: None, connection };
        let link = Link { who, stream, out: out.clone(), waiting: VecDeque::new(), running: None, is_busy: false, done_at: Instant::now() };
        state.links.insert(connection, link);
        drop(state);
        out.send(&message::notification(HELLO, message::object([])));
        thread::spawn(move || self.read(connection, reads, out));
    }

    /// Reads one connection to its end. Calls run on another thread, so that a ping or a cancel gets through meanwhile.
    fn read(self: Arc<Self>, connection: u64, stream: UnixStream, out: Out) {
        let mut lines = Lines::new(BufReader::new(&stream));
        let mut has_begun = false;
        loop {
            let line = match lines.next() {
                Ok(Some(line)) => line,
                Err(problem) if matches!(problem.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                    let state = self.state();
                    let is_needed = state.links.get(&connection).is_some_and(|link| link.is_busy || has_begun && link.done_at.elapsed() < self.limits.idle);
                    if is_needed {
                        continue;
                    }
                    break;
                }
                _ => break,
            };
            let Line::Whole(line) = line else {
                out.send(&message::too_long());
                continue;
            };
            match message::read(&line) {
                Message::Request { id, method, params } if method == "tools/call" => self.clone().line_up(connection, id, &params, &out),
                Message::Request { id, method, params } => {
                    if method == "initialize" {
                        has_begun = true;
                        let _ = stream.set_read_timeout(Some(self.limits.idle));
                        self.introduce(connection, &params);
                    }
                    out.send(&message::answer(id, &method, &params, &self.serves.tools()));
                }
                Message::Notification { method, params } if method == "notifications/cancelled" => {
                    if let Some(id) = params.get("requestId") {
                        self.cancel(connection, id);
                    }
                }
                Message::Bad(reply) => out.send(&reply),
                Message::Notification { .. } | Message::Response | Message::Empty => {}
            }
        }
        // The sending half by itself: macOS refuses to close both once the other end has closed one, and a running call still holds it.
        let _ = stream.shutdown(Shutdown::Write);
        let _ = stream.shutdown(Shutdown::Both);
        let gone = {
            let mut state = self.state();
            state.gate.close(connection);
            state.links.remove(&connection)
        };
        let Some(link) = gone else { return }; // the switch has told it already
        if let Some(running) = link.running {
            running.stop.trip();
        }
        self.serves.gone(connection);
    }

    /// Keeps what the other side calls itself, cut short and without signs that could disguise it.
    fn introduce(&self, connection: u64, params: &Json) {
        let name = params.get("clientInfo").and_then(|client| client.get("name")).and_then(Json::as_str);
        let name = name.map(|name| name.chars().filter(|sign| sign.is_alphanumeric() || " -_.".contains(*sign)).take(40).collect());
        let who = self.state().links.get_mut(&connection).map(|link| {
            link.who.claims = name;
            link.who.clone()
        });
        // Beside the reading of this connection, so that nothing it is asked for has to wait.
        if let Some(who) = who {
            let serves = self.serves.clone();
            thread::spawn(move || serves.comes(&who));
        }
    }

    fn line_up(self: Arc<Self>, connection: u64, id: Json, params: &Json, out: &Out) {
        let tools = self.serves.tools();
        let (tool, arguments) = match message::called(&id, params, &tools) {
            Ok((tool, arguments)) => (tool.clone(), arguments),
            Err(reply) => return out.send(&reply),
        };
        let mut state = self.state();
        let Some(link) = state.links.get_mut(&connection) else { return };
        if link.waiting.len() >= MOST_WAITING {
            drop(state);
            return out.send(&message::outcome(id, Err("Too many calls are waiting; send one at a time.".into())));
        }
        link.waiting.push_back(Waiting { id, tool, arguments });
        if !std::mem::replace(&mut link.is_busy, true) {
            drop(state);
            thread::spawn(move || self.work(connection));
        }
    }

    fn cancel(&self, connection: u64, id: &Json) {
        let stop = {
            let mut state = self.state();
            let Some(link) = state.links.get_mut(&connection) else { return };
            link.waiting.retain(|waiting| waiting.id != *id);
            let running = link.running.as_mut().filter(|running| running.id == *id);
            running.map(|running| {
                running.is_cancelled = true;
                running.stop.clone()
            })
        };
        if let Some(stop) = stop {
            stop.trip();
        }
    }

    /// One call after the other until none is waiting.
    fn work(&self, connection: u64) {
        loop {
            let stop = Stop::default();
            let (waiting, who, out) = {
                let mut state = self.state();
                let Some(link) = state.links.get_mut(&connection) else { return };
                let Some(waiting) = link.waiting.pop_front() else {
                    link.is_busy = false;
                    link.done_at = Instant::now();
                    return;
                };
                link.running = Some(Running { id: waiting.id.clone(), stop: stop.clone(), is_cancelled: false });
                let (who, out) = (link.who.clone(), link.out.clone());
                state.calls.insert(connection, stop.clone());
                (waiting, who, out)
            };
            let done = self.perform(&who, &waiting, &stop);
            let was = {
                let mut state = self.state();
                state.calls.remove(&connection);
                state.links.get_mut(&connection).and_then(|link| link.running.take())
            };
            // A cancelled call gets no reply.
            if was.is_some_and(|running| !running.is_cancelled) {
                out.send(&message::outcome(waiting.id, done));
            }
        }
    }

    fn perform(&self, who: &Who, waiting: &Waiting, stop: &Stop) -> Result<Vec<crate::Content>, String> {
        let ended = "The user ended this call.";
        let screen = waiting.tool.uses_screen.then_some(Holder::Outside(who.connection));
        let patience = Instant::now() + self.limits.question;
        loop {
            let question = {
                let mut state = self.state();
                if stop.stopped() {
                    let why = if state.gate.is_stopped() { Refusal::Stopped.sentence() } else { ended };
                    return Err(why.into());
                }
                match state.gate.admit(who.connection, who.program.key(), screen, Instant::now()) {
                    Admit::Run => break,
                    Admit::Refuse(why) => return Err(why.sentence().into()),
                    Admit::Ask(question) => Some(question),
                    Admit::Wait => None,
                }
            };
            let Some(question) = question else {
                if Instant::now() >= patience {
                    return Err(Refusal::Asking.sentence().into());
                }
                thread::sleep(Duration::from_millis(20));
                continue;
            };
            let allow = catch_unwind(AssertUnwindSafe(|| self.serves.ask(who, stop))).ok();
            self.state().gate.answer(question, allow.filter(|_| !stop.stopped()));
            if allow.is_none() {
                return Err("Helios could not ask the user.".into());
            }
        }
        let done = catch_unwind(AssertUnwindSafe(|| self.serves.call(waiting.tool.name, &waiting.arguments, who, stop)));
        let mut state = self.state();
        if let Some(holder) = screen {
            state.gate.give_screen(holder);
        }
        // What was seen or done before the stop is not handed out after it.
        if stop.stopped() {
            return Err(if state.gate.is_stopped() { Refusal::Stopped.sentence() } else { ended }.into());
        }
        done.unwrap_or_else(|_| Err("Helios could not do that.".into()))
    }
}
