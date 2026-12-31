//! The side of `helios --mcp`: passes lines between the program that started it and the running Helios. Without Helios it still
//! answers, and every call says what the user has to do.
use crate::{
    Tool,
    message::{self, Line, Lines, Message},
    server::{FULL, HELLO},
};
use helios_core::Json;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, mpsc},
    thread,
    time::Duration,
};

/// What a call says while Helios is not there or the switch is off, which look the same from here.
pub const AWAY: &str = "Ask the user to open Helios and to turn on the use by other agents in its settings.";
const FULL_UP: &str = "Helios already serves three agents; ask the user to close one of them.";
const PATIENCE: Duration = Duration::from_secs(5);
/// For the greeting: Helios reads the signature of the program that asks first.
const GREETING: Duration = Duration::from_secs(20);

type Output = Arc<Mutex<Box<dyn Write + Send>>>;
/// The requests Helios has not answered yet, by their id, and whether each is a call. None once the connection is gone.
type Open = Arc<Mutex<Option<BTreeMap<String, (Json, bool)>>>>;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// If the program that reads is gone, its input ends too, and with it the relay.
fn write(output: &Output, line: &[u8]) {
    let mut output = locked(output);
    let _ = output.write_all(line).and_then(|()| output.write_all(b"\n")).and_then(|()| output.flush());
}

struct Link {
    stream: UnixStream,
    open: Open,
    done: mpsc::Receiver<()>,
}

impl Link {
    /// `replay`: the handshake the client made before, which a new connection has to hear again.
    fn new(socket: &Path, replay: Option<&[u8]>, output: &Output) -> Result<Link, &'static str> {
        let away = |_| AWAY;
        let stream = UnixStream::connect(socket).map_err(away)?;
        let _ = stream.set_read_timeout(Some(GREETING));
        let _ = stream.set_write_timeout(Some(PATIENCE));
        let mut lines = Lines::new(BufReader::new(stream.try_clone().map_err(away)?));
        match said(&mut lines)?.get("method").and_then(Json::as_str) {
            Some(HELLO) => {}
            Some(FULL) => return Err(FULL_UP),
            _ => return Err(AWAY),
        }
        if let Some(initialize) = replay {
            (&stream).write_all(&[initialize, b"\n"].concat()).map_err(away)?;
            said(&mut lines)?;
        }
        let _ = stream.set_read_timeout(None);
        let open: Open = Arc::new(Mutex::new(Some(BTreeMap::new())));
        let (finished, done) = mpsc::channel();
        let (waiting, out) = (open.clone(), output.clone());
        thread::spawn(move || {
            pass_back(lines, &waiting, &out);
            let _ = finished.send(());
        });
        Ok(Link { stream, open, done })
    }

    /// False if the connection is gone and the line has to be answered here.
    fn pass(&self, line: &[u8], message: &Message) -> bool {
        {
            let mut open = locked(&self.open);
            let Some(open) = open.as_mut() else { return false };
            match message {
                Message::Request { id, method, .. } => {
                    open.insert(id.to_string(), (id.clone(), method == "tools/call"));
                }
                // No reply will come for it.
                Message::Notification { method, params } if method == "notifications/cancelled" => {
                    if let Some(id) = params.get("requestId") {
                        open.remove(&id.to_string());
                    }
                }
                _ => {}
            }
        }
        // If it cannot be written, the other thread sees the end and answers what is open.
        if (&self.stream).write_all(&[line, b"\n"].concat()).is_err() {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        true
    }
}

fn said(lines: &mut Lines<BufReader<UnixStream>>) -> Result<Json, &'static str> {
    match lines.next() {
        Ok(Some(Line::Whole(line))) => Json::parse(&line).map_err(|_| AWAY),
        _ => Err(AWAY),
    }
}

fn pass_back(mut lines: Lines<BufReader<UnixStream>>, open: &Open, output: &Output) {
    while let Ok(Some(line)) = lines.next() {
        let Line::Whole(line) = line else { continue };
        if let Some(id) = Json::parse(&line).ok().as_ref().and_then(|reply| reply.get("id"))
            && let Some(open) = locked(open).as_mut()
        {
            open.remove(&id.to_string());
        }
        write(output, &line);
    }
    // Nobody is left waiting for Helios.
    let left = locked(open).take().unwrap_or_default();
    for (id, is_call) in left.into_values() {
        let reply = if is_call { message::outcome(id, Err(AWAY.into())) } else { message::error(id, message::INTERNAL, AWAY) };
        write(output, reply.to_string().as_bytes());
    }
}

/// The answer of this process itself.
fn answer_here(message: Message, why: &str, tools: &[Tool], output: &Output) {
    let Message::Request { id, method, params } = message else { return };
    let reply = if method == "tools/call" {
        match message::called(&id, &params, tools) {
            Ok(_) => message::outcome(id, Err(why.into())),
            Err(reply) => reply,
        }
    } else {
        message::answer(id, &method, &params, tools)
    };
    write(output, reply.to_string().as_bytes());
}

/// Runs until `input` ends. `tools`: what to list while Helios cannot be reached, because a client often asks only once.
pub fn relay(input: impl BufRead, output: impl Write + Send + 'static, socket: &Path, tools: &[Tool]) {
    let output: Output = Arc::new(Mutex::new(Box::new(output)));
    let mut lines = Lines::new(input);
    let (mut link, mut initialize): (Option<Link>, Option<Vec<u8>>) = (None, None);
    while let Ok(Some(line)) = lines.next() {
        let Line::Whole(line) = line else {
            write(&output, message::too_long().to_string().as_bytes());
            continue;
        };
        let message = message::read(&line);
        let is_initialize = matches!(&message, Message::Request { method, .. } if method == "initialize");
        match &message {
            Message::Bad(reply) => {
                write(&output, reply.to_string().as_bytes());
                continue;
            }
            Message::Response | Message::Empty => continue,
            _ => {}
        }
        if is_initialize {
            initialize = Some(line.clone());
        }
        if link.as_ref().is_some_and(|link| link.pass(&line, &message)) {
            continue;
        }
        let replay = initialize.as_deref().filter(|_| !is_initialize);
        match Link::new(socket, replay, &output) {
            Ok(new) => {
                if !new.pass(&line, &message) {
                    answer_here(message, AWAY, tools, &output);
                }
                link = Some(new);
            }
            Err(why) => answer_here(message, why, tools, &output),
        }
    }
    // What is still on its way is waited for a moment.
    if let Some(link) = link {
        let _ = link.stream.shutdown(Shutdown::Write);
        let _ = link.done.recv_timeout(PATIENCE);
    }
}

/// `helios --mcp`. Only messages go to the output.
pub fn relay_stdio(socket: &Path, tools: &[Tool]) {
    relay(io::stdin().lock(), io::stdout(), socket, tools);
}
