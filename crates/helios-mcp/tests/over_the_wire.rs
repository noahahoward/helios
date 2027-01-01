//! A pretended client talks to a pretended Helios: over real pipes to the relay, and over a real Unix socket to the server.
#![cfg(unix)]
use helios_core::Json;
use helios_mcp::{AWAY, Allow, Content, Limits, MOST_BYTES, Program, Refusal, Server, Serves, Stop, Tool, Who, relay, tools};
use std::{
    fs,
    io::{BufRead, BufReader, PipeWriter, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// `wait_for` runs until it is stopped, everything else ends at once.
struct Pretended {
    answer: Mutex<Allow>,
    asked: AtomicU32,
    waits: AtomicU32,
    stopped: AtomicU32,
    /// Lets `open_page` end, which takes its time about a stop.
    is_released: AtomicBool,
    /// The question stays open while this is set.
    is_held: AtomicBool,
    seen: Mutex<Vec<Who>>,
    gone: Mutex<Vec<u64>>,
}

impl Serves for Pretended {
    fn gone(&self, connection: u64) {
        self.gone.lock().unwrap().push(connection);
    }

    fn tools(&self) -> Vec<Tool> {
        tools()
    }

    fn ask(&self, _who: &Who, _stop: &Stop) -> Allow {
        self.asked.fetch_add(1, SeqCst);
        until(|| !self.is_held.load(SeqCst) || _stop.stopped());
        *self.answer.lock().unwrap()
    }

    fn call(&self, name: &str, arguments: &Json, who: &Who, stop: &Stop) -> Result<Vec<Content>, String> {
        self.seen.lock().unwrap().push(who.clone());
        match name {
            "look" => Ok(vec![Content::Text("e1 \"Save\"".into()), Content::Png(b"foo".to_vec())]),
            "wait_for" => {
                self.waits.fetch_add(1, SeqCst);
                until(|| stop.stopped());
                self.stopped.fetch_add(1, SeqCst);
                Ok(vec![Content::Text("seen".into())])
            }
            "open_page" => {
                self.waits.fetch_add(1, SeqCst);
                until(|| self.is_released.load(SeqCst));
                self.stopped.fetch_add(u32::from(stop.stopped()), SeqCst);
                Ok(vec![Content::Text("opened".into())])
            }
            "open_app" => Err("There is no such app.".into()),
            _ => Ok(vec![Content::Text(arguments.to_string())]),
        }
    }
}

fn until(mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(10), "it did not happen");
        thread::sleep(Duration::from_millis(5));
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!("hmcp-{}-{}", std::process::id(), NUMBER.fetch_add(1, SeqCst)));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
    fn socket(&self) -> PathBuf {
        helios_mcp::socket(&self.0)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn helios(folder: &Folder, limits: Limits) -> (Arc<Pretended>, Server) {
    let pretended = Arc::new(Pretended {
        answer: Mutex::new(Allow::Yes),
        asked: AtomicU32::new(0),
        waits: AtomicU32::new(0),
        stopped: AtomicU32::new(0),
        is_released: AtomicBool::new(false),
        is_held: AtomicBool::new(false),
        seen: Mutex::default(),
        gone: Mutex::default(),
    });
    let server = Server::new(pretended.clone(), Box::new(|_| Some(claude())), folder.socket(), limits);
    server.switch(true).unwrap();
    (pretended, server)
}

fn claude() -> Program {
    Program { name: "claude".into(), path: "/x/claude".into(), signature: Some("X:claude".into()), identifier: None }
}

/// The program that started `helios --mcp`.
struct Client {
    to: Option<PipeWriter>,
    from: mpsc::Receiver<Json>,
    relay: Option<thread::JoinHandle<()>>,
    next: i64,
}

impl Client {
    fn new(folder: &Folder) -> Self {
        let (input, to) = std::io::pipe().unwrap();
        let (from, output) = std::io::pipe().unwrap();
        let socket = folder.socket();
        let relay = thread::spawn(move || relay(BufReader::new(input), output, &socket, &tools()));
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(from).lines().map_while(Result::ok) {
                let _ = send.send(Json::parse(line.as_bytes()).unwrap());
            }
        });
        let mut client = Self { to: Some(to), from: receive, relay: Some(relay), next: 0 };
        let hello = client.request("initialize", r#"{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"tester\u0007","version":"1"}}"#);
        assert_eq!(at(&hello, "result.protocolVersion").and_then(Json::as_str), Some("2025-06-18"));
        client.line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        client
    }

    fn line(&mut self, line: &str) {
        writeln!(self.to.as_mut().unwrap(), "{line}").unwrap();
    }

    fn reply(&self) -> Json {
        self.from.recv_timeout(Duration::from_secs(10)).expect("a reply")
    }

    fn send(&mut self, method: &str, params: &str) -> i64 {
        self.next += 1;
        let id = self.next;
        self.line(&format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#));
        id
    }

    fn request(&mut self, method: &str, params: &str) -> Json {
        let id = self.send(method, params);
        let reply = self.reply();
        assert_eq!(reply.get("id"), Some(&Json::Int(id)), "{reply}");
        reply
    }

    fn call(&mut self, name: &str) -> (bool, String) {
        said(&self.request("tools/call", &format!(r#"{{"name":"{name}","arguments":{{}}}}"#)))
    }

    fn start_waiting(&mut self) -> i64 {
        self.send("tools/call", r#"{"name":"wait_for","arguments":{"text":"done","seconds":30}}"#)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.to = None;
        if let Some(relay) = self.relay.take() {
            relay.join().unwrap();
        }
    }
}

fn at<'a>(json: &'a Json, path: &str) -> Option<&'a Json> {
    path.split('.').try_fold(json, |json, part| match part.parse::<usize>() {
        Ok(index) => json.as_list()?.get(index),
        Err(_) => json.get(part),
    })
}

/// Whether it is a problem, and the first words.
fn said(reply: &Json) -> (bool, String) {
    let is_error = at(reply, "result.isError").and_then(Json::as_bool).unwrap_or_else(|| panic!("{reply}"));
    (is_error, at(reply, "result.content.0.text").and_then(Json::as_str).unwrap_or_default().into())
}

fn code(reply: &Json) -> Option<i64> {
    at(reply, "error.code").and_then(Json::as_int)
}

#[test]
fn handshake_list_and_calls_with_text_and_picture() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    let listed = client.request("tools/list", "{}");
    assert_eq!(at(&listed, "result.tools.0.name").and_then(Json::as_str), Some("look"));
    assert_eq!(at(&listed, "result.tools.0.annotations.readOnlyHint"), Some(&Json::Bool(true)));
    let looked = client.request("tools/call", r#"{"name":"look","arguments":{}}"#);
    assert_eq!(said(&looked), (false, "e1 \"Save\"".into()));
    assert_eq!(at(&looked, "result.content.1.data").and_then(Json::as_str), Some("Zm9v"));
    assert_eq!(at(&looked, "result.content.1.mimeType").and_then(Json::as_str), Some("image/png"));
    assert_eq!(client.call("open_app"), (true, "There is no such app.".into()));
    assert_eq!(pretended.asked.load(SeqCst), 1, "only the first time");
    let who = pretended.seen.lock().unwrap()[0].clone();
    assert_eq!((who.program, who.claims.as_deref()), (claude(), Some("tester")));
    assert_eq!(server.connected().len(), 1);
    drop(client);
    until(|| server.connected().is_empty());
}

#[test]
fn what_is_wrong_is_said_and_the_next_message_still_works() {
    let folder = Folder::new();
    for is_running in [true, false] {
        let _helios = is_running.then(|| helios(&folder, Limits::default()));
        let mut client = Client::new(&folder);
        assert_eq!(code(&client.request("tools/call", r#"{"name":"format_disk"}"#)), Some(-32602));
        assert_eq!(code(&client.request("tools/call", r#"{"name":"look","arguments":[]}"#)), Some(-32602));
        assert_eq!(code(&client.request("resources/list", "{}")), Some(-32601));
        client.line("{broken");
        assert_eq!(code(&client.reply()), Some(-32700));
        client.line(&"x".repeat(MOST_BYTES + 1));
        assert_eq!(code(&client.reply()), Some(-32600));
        client.line(r#"{"jsonrpc":"2.0","method":"notifications/unheard_of"}"#);
        assert!(at(&client.request("ping", "{}"), "result").is_some());
    }
}

#[test]
fn a_cancelled_call_is_stopped_and_gets_no_reply() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    let waiting = client.start_waiting();
    until(|| pretended.waits.load(SeqCst) == 1);
    assert!(at(&client.request("ping", "{}"), "result").is_some(), "a ping gets through during a call");
    client.line(&format!(r#"{{"jsonrpc":"2.0","method":"notifications/cancelled","params":{{"requestId":{waiting}}}}}"#));
    until(|| pretended.stopped.load(SeqCst) == 1);
    // The next reply is that of the next call.
    assert!(!client.call("look").0);
    assert!(server.take_screen());
    assert_eq!(client.call("look"), (true, Refusal::Busy.sentence().into()));
    server.give_screen();
}

#[test]
fn a_task_of_helios_ends_the_outside_call_and_takes_the_screen() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    let waiting = client.start_waiting();
    until(|| pretended.waits.load(SeqCst) == 1);
    assert!(!server.take_screen(), "not before the call has returned");
    let reply = client.reply();
    assert_eq!(reply.get("id"), Some(&Json::Int(waiting)));
    assert!(said(&reply).0);
    until(|| server.take_screen());
    assert_eq!(client.call("look"), (true, Refusal::Busy.sentence().into()));
    server.give_screen();
    assert!(!client.call("look").0, "the program is not thrown out");
}

/// The screen is free then, but a card is up: the task of Helios must not begin under it.
#[test]
fn a_task_of_helios_ends_an_open_question_before_it_takes_the_screen() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    pretended.is_held.store(true, SeqCst);
    let mut client = Client::new(&folder);
    client.send("tools/call", r#"{"name":"find_files","arguments":{}}"#);
    until(|| pretended.asked.load(SeqCst) == 1);
    assert!(!server.take_screen(), "the question is still open");
    assert!(said(&client.reply()).0, "its call has been ended");
    until(|| server.take_screen());
    server.give_screen();
}

#[test]
fn what_is_kept_for_a_connection_is_let_go_when_it_ends() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    assert!(!client.call("look").0);
    let first = server.connected()[0].connection;
    drop(client);
    until(|| *pretended.gone.lock().unwrap() == [first]);
    let mut client = Client::new(&folder);
    assert!(!client.call("look").0);
    server.switch(false).unwrap();
    until(|| pretended.gone.lock().unwrap().len() == 2);
    thread::sleep(Duration::from_millis(50));
    assert_eq!(pretended.gone.lock().unwrap().len(), 2, "said once each");
}

#[test]
fn calls_of_one_connection_run_one_after_the_other() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    let waiting = client.start_waiting();
    let next = client.send("tools/call", r#"{"name":"find_files","arguments":{"kind":"pdf"}}"#);
    until(|| pretended.waits.load(SeqCst) == 1);
    thread::sleep(Duration::from_millis(50));
    assert_eq!(pretended.seen.lock().unwrap().len(), 1);
    server.end(server.connected()[0].connection);
    for (id, sentence) in [(waiting, "The user ended this call."), (next, Refusal::Refused.sentence())] {
        let reply = client.reply();
        assert_eq!((reply.get("id"), said(&reply)), (Some(&Json::Int(id)), (true, sentence.into())));
    }
}

#[test]
fn two_clients_share_the_screen_and_the_stop_key_ends_both() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let (mut first, mut second) = (Client::new(&folder), Client::new(&folder));
    first.start_waiting();
    until(|| pretended.waits.load(SeqCst) == 1);
    assert_eq!(second.call("look"), (true, Refusal::Busy.sentence().into()));
    assert!(!second.call("find_files").0, "needs no screen");
    server.stop();
    assert_eq!(said(&first.reply()), (true, Refusal::Stopped.sentence().into()));
    assert!(server.is_stopped());
    assert_eq!(second.call("find_files"), (true, Refusal::Stopped.sentence().into()));
    server.allow_again();
    assert!(!second.call("look").0);
}

#[test]
fn switched_off_in_the_middle_and_on_again() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    client.start_waiting();
    until(|| pretended.waits.load(SeqCst) == 1);
    server.switch(false).unwrap();
    assert_eq!(said(&client.reply()), (true, AWAY.into()));
    until(|| pretended.stopped.load(SeqCst) == 1);
    assert!(!folder.socket().exists());
    assert_eq!(client.call("look"), (true, AWAY.into()));
    server.switch(true).unwrap();
    assert!(!client.call("look").0, "it connects again by itself");
    assert_eq!(pretended.seen.lock().unwrap().last().unwrap().claims.as_deref(), Some("tester"), "the handshake is heard again");
    assert_eq!(pretended.asked.load(SeqCst), 2, "the yes is forgotten");
}

#[test]
fn a_client_that_goes_away_ends_its_call() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    client.start_waiting();
    until(|| pretended.waits.load(SeqCst) == 1);
    drop(client);
    until(|| pretended.stopped.load(SeqCst) == 1);
    until(|| server.take_screen());
}

#[test]
fn a_stop_with_nobody_connected_holds_until_the_user_allows_again() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    server.stop();
    let mut client = Client::new(&folder);
    assert_eq!(client.call("look"), (true, Refusal::Stopped.sentence().into()));
    drop(client);
    server.switch(false).unwrap();
    server.switch(true).unwrap();
    let mut client = Client::new(&folder);
    assert_eq!(client.call("look"), (true, Refusal::Stopped.sentence().into()), "neither connecting anew nor the switch lifts it");
    assert_eq!((pretended.asked.load(SeqCst), pretended.seen.lock().unwrap().len()), (0, 0));
    assert!(server.is_blocked());
    server.allow_again();
    assert!(!client.call("look").0);
}

#[test]
fn every_connection_is_asked_about_once_and_the_fourth_question_in_a_row_is_not_asked() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    for asked in 1..=3 {
        let mut client = Client::new(&folder);
        assert!(!client.call("look").0 && !client.call("look").0);
        assert_eq!(pretended.asked.load(SeqCst), asked);
        drop(client);
        until(|| server.connected().is_empty());
    }
    let mut client = Client::new(&folder);
    assert_eq!(client.call("look"), (true, Refusal::TooMany.sentence().into()));
    assert_eq!(pretended.asked.load(SeqCst), 3);
    server.allow_again();
    assert!(!client.call("look").0);
}

#[test]
fn a_no_is_not_asked_again_by_connecting_anew() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    drop(server);
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    // Two that cannot be identified, under other names.
    let callers = |_: &UnixStream| {
        let name = format!("tool{}", NUMBER.fetch_add(1, SeqCst));
        Some(Program { name, ..Program::unknown() })
    };
    let server = Server::new(pretended.clone(), Box::new(callers), folder.socket(), Limits::default());
    server.switch(true).unwrap();
    *pretended.answer.lock().unwrap() = Allow::No;
    for _ in 0..3 {
        let mut client = Client::new(&folder);
        assert_eq!(client.call("look"), (true, Refusal::Refused.sentence().into()));
    }
    assert_eq!((pretended.asked.load(SeqCst), pretended.seen.lock().unwrap().len()), (1, 0));
    server.allow_again();
    *pretended.answer.lock().unwrap() = Allow::Yes;
    assert!(!Client::new(&folder).call("look").0);
}

#[test]
fn another_connection_waits_for_the_open_question() {
    let folder = Folder::new();
    let (pretended, _server) = helios(&folder, Limits::default());
    pretended.is_held.store(true, SeqCst);
    let (mut first, mut second) = (Client::new(&folder), Client::new(&folder));
    first.send("tools/call", r#"{"name":"find_files","arguments":{}}"#);
    until(|| pretended.asked.load(SeqCst) == 1);
    second.send("tools/call", r#"{"name":"find_files","arguments":{}}"#);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(pretended.asked.load(SeqCst), 1, "no second question beside the first");
    pretended.is_held.store(false, SeqCst);
    assert!(!said(&first.reply()).0 && !said(&second.reply()).0);
    assert_eq!(pretended.asked.load(SeqCst), 2);
}

#[test]
fn a_question_that_stays_open_too_long_refuses_the_others() {
    let folder = Folder::new();
    let limits = Limits { question: Duration::from_millis(100), ..Limits::default() };
    let (pretended, _server) = helios(&folder, limits);
    pretended.is_held.store(true, SeqCst);
    let (mut first, mut second) = (Client::new(&folder), Client::new(&folder));
    first.send("tools/call", r#"{"name":"find_files","arguments":{}}"#);
    until(|| pretended.asked.load(SeqCst) == 1);
    assert_eq!(second.call("find_files"), (true, Refusal::Asking.sentence().into()));
    pretended.is_held.store(false, SeqCst);
    assert!(!said(&first.reply()).0);
}

#[test]
fn a_stop_reaches_a_call_whose_client_has_left() {
    let folder = Folder::new();
    let (pretended, server) = helios(&folder, Limits::default());
    let mut client = Client::new(&folder);
    client.send("tools/call", r#"{"name":"open_page","arguments":{"game":"2048"}}"#);
    until(|| pretended.waits.load(SeqCst) == 1);
    drop(client);
    until(|| server.connected().is_empty());
    server.stop();
    assert!(!server.take_screen(), "it still runs");
    pretended.is_released.store(true, SeqCst);
    until(|| pretended.stopped.load(SeqCst) == 1 && server.take_screen());
    server.give_screen();
    let mut client = Client::new(&folder);
    assert_eq!(client.call("look"), (true, Refusal::Stopped.sentence().into()));
    server.allow_again();
    assert!(!client.call("look").0);
}

#[test]
fn without_helios_it_still_answers_and_says_what_to_do() {
    let folder = Folder::new();
    let mut client = Client::new(&folder);
    let listed = client.request("tools/list", "{}");
    assert_eq!(at(&listed, "result.tools").and_then(Json::as_list).map(<[Json]>::len), Some(tools().len()));
    assert_eq!(client.call("look"), (true, AWAY.into()));
}

#[test]
fn a_socket_left_over_by_a_crash_is_replaced() {
    let folder = Folder::new();
    drop(UnixListener::bind(folder.socket()).unwrap());
    assert!(folder.socket().exists());
    let mut client = Client::new(&folder);
    assert_eq!(client.call("look"), (true, AWAY.into()));
    let (pretended, _server) = helios(&folder, Limits::default());
    assert!(!client.call("look").0);
    let mode = |path: &PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&folder.0), mode(&folder.socket())), (0o700, 0o600));
    let second = Server::new(pretended, Box::new(|_| None), folder.socket(), Limits::default());
    assert!(second.switch(true).is_err(), "a socket in use is not taken away");
    assert!(!client.call("look").0);
}

#[test]
fn three_connections_at_most() {
    let folder = Folder::new();
    let (_pretended, server) = helios(&folder, Limits::default());
    let mut clients: Vec<_> = (0..3).map(|_| Client::new(&folder)).collect();
    let mut fourth = Client::new(&folder);
    let (is_error, sentence) = fourth.call("look");
    assert!(is_error && sentence.contains("three agents"), "{sentence}");
    assert_eq!(server.connected().len(), 3);
    clients.pop();
    until(|| server.connected().len() == 2);
    assert!(!fourth.call("look").0);
}

#[test]
fn an_idle_connection_is_closed_and_opened_again_when_needed() {
    let folder = Folder::new();
    let limits = Limits { idle: Duration::from_millis(200), ..Limits::default() };
    let (pretended, server) = helios(&folder, limits);
    let mut client = Client::new(&folder);
    client.start_waiting();
    until(|| pretended.waits.load(SeqCst) == 1);
    thread::sleep(Duration::from_millis(600));
    assert_eq!(server.connected().len(), 1, "not during a call");
    server.stop();
    client.reply();
    server.allow_again();
    until(|| server.connected().is_empty());
    // Also a stop while it is away holds.
    server.stop();
    assert_eq!(client.call("look"), (true, Refusal::Stopped.sentence().into()));
    server.allow_again();
    assert!(!client.call("look").0);
}

/// Without the relay in between.
#[test]
fn the_server_keeps_its_own_limits() {
    let folder = Folder::new();
    let limits = Limits { hello: Duration::from_millis(200), ..Limits::default() };
    let (_pretended, server) = helios(&folder, limits);
    let connect = || {
        let stream = UnixStream::connect(folder.socket()).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let lines = BufReader::new(stream.try_clone().unwrap()).lines();
        (stream, lines)
    };
    let (mut stream, mut lines) = connect();
    assert!(lines.next().unwrap().unwrap().contains("hello"));
    stream.write_all(&[vec![b'x'; MOST_BYTES + 1], b"\n".to_vec()].concat()).unwrap();
    assert!(lines.next().unwrap().unwrap().contains("-32600"));
    writeln!(stream, r#"{{"jsonrpc":"2.0","id":"a","method":"ping"}}"#).unwrap();
    assert!(lines.next().unwrap().unwrap().contains(r#""id":"a""#));
    let (_silent, mut lines) = connect();
    assert!(lines.next().unwrap().unwrap().contains("hello"));
    assert!(lines.next().is_none(), "closed because it never began");
    until(|| server.connected().is_empty());
}

#[test]
fn another_user_is_not_let_in() {
    let folder = Folder::new();
    let (pretended, _server) = helios(&folder, Limits::default());
    let _server = {
        drop(_server);
        let server = Server::new(pretended.clone(), Box::new(|_| None), folder.socket(), Limits::default());
        server.switch(true).unwrap();
        server
    };
    let mut client = Client::new(&folder);
    assert_eq!(client.call("look"), (true, AWAY.into()));
}
