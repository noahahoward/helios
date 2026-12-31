//! The whole way: Helios, the real program in its real cage, and a server that these tests open on this computer. Nothing here
//! leaves it, and the key is made up.
#![cfg(target_os = "macos")]
use helios_core::{ErrorCode, Json, Settings, StopReason, StopSignal, log};
use helios_engine::{
    Engines, Keeper,
    chat::{Form, Message, Speaker},
};
use helios_mac::MacCages;
use helios_models::{Outside, outside::Job};
use helios_platform::{Cage, Cages, Child, Result};
use helios_test::FakeSecrets;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

const KEY: &str = "made-up-key-4711";
const PROGRAM: &str = env!("CARGO_BIN_EXE_helios-connect");

/// The real cages, and what every program was started with.
struct Watched(MacCages, Arc<Mutex<Vec<String>>>);
impl Cages for Watched {
    fn start(&self, cage: Cage, program: &Path, arguments: &[String], readable: &[PathBuf], own: &Path) -> Result<Box<dyn Child>> {
        assert!(cage == Cage::Connect && readable.is_empty());
        self.1.lock().unwrap().push(arguments.join(" "));
        self.0.start(cage, program, arguments, readable, own)
    }
}

/// What it heard, and when its connection was over.
struct Server {
    port: u16,
    heard: Receiver<String>,
    ended: Receiver<Instant>,
}

/// Says these pieces one after the other, and then nothing until the other side has gone.
fn server(pieces: Vec<String>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let ((tell, heard), (over, ended)) = (channel(), channel());
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut from = BufReader::new(stream.try_clone().unwrap());
        let _ = tell.send(request(&mut from));
        for piece in pieces {
            let _ = stream.write_all(piece.as_bytes());
            thread::sleep(Duration::from_millis(10));
        }
        let _ = from.read(&mut [0]);
        let _ = over.send(Instant::now());
    });
    Server { port, heard, ended }
}

fn request(from: &mut BufReader<TcpStream>) -> String {
    let (mut said, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        if line.trim().is_empty() {
            break;
        }
        said += &line;
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).unwrap();
    said + &String::from_utf8(body).unwrap()
}

fn event(text: &str) -> String {
    let event = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}\n\n", Json::text(text));
    format!("{:x}\r\n{event}\r\n", event.len())
}

const STREAM: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";

struct Bench {
    engines: Engines,
    search: Outside,
    signal: StopSignal,
    arguments: Arc<Mutex<Vec<String>>>,
    folder: PathBuf,
}
impl Bench {
    fn new(name: &str, address: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("helios-whole-way-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let (settings, arguments) = (Settings::open(&folder.join("settings.json")), Arc::default());
        let cages = Arc::new(Watched(MacCages::new("/none".into()), Arc::clone(&arguments)));
        let outside = |job| {
            let outside = Outside::new(job, cages.clone(), PROGRAM.into(), settings.clone(), Arc::new(FakeSecrets::default()));
            outside.set_address(address).unwrap();
            outside.set_name("some-model").unwrap();
            outside.set_key(KEY).unwrap();
            assert!(outside.agree(&outside.notice().unwrap()));
            outside
        };
        let keeper = Keeper::new(cages.clone(), "/none".into(), folder.clone(), |_| Ok(1));
        Self { engines: Engines::new(keeper, outside(Job::Model)), search: outside(Job::Search), signal: StopSignal::default(), arguments, folder }
    }
    fn ask(&self, tell: &mut dyn FnMut(&str)) -> Result<String> {
        let form = Form { start: String::new(), rules: String::new(), schema: "{}".into() };
        let question = [Message::new(Speaker::User, "18% of 2450?")];
        self.engines.choose()?.ask(&question, 100, &form, (&self.signal, self.signal.token()), tell).map(|answer| answer.text)
    }
}
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn key_never_in_a_file_or_log_or_argument() {
    let pieces = [STREAM.into(), event("{\"say\":"), event("\"441\"}"), "e\r\ndata: [DONE]\n\n\r\n0\r\n\r\n".into()];
    let server = server(pieces.into());
    let b = Bench::new("key", &format!("http://127.0.0.1:{}/v1", server.port));
    log::start(&b.folder.join("logs"));
    log::event("test", &[]);
    let mut seen = vec![];
    assert_eq!(b.ask(&mut |text| seen.push(text.to_string())).as_deref(), Ok("{\"say\":\"441\"}"));
    assert_eq!(seen, ["{\"say\":", "{\"say\":\"441\"}"], "every piece as soon as it comes");
    let heard = server.heard.recv().unwrap();
    assert!(heard.starts_with("POST /v1/chat/completions HTTP/1.1") && heard.contains(&format!("Bearer {KEY}")) && heard.contains("18% of 2450?"), "{heard}");
    assert_eq!(*b.arguments.lock().unwrap(), [""], "started with nothing that others could read");
    let (mut folders, mut files) = (vec![b.folder.clone()], 0);
    while let Some(folder) = folders.pop() {
        for path in fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
            if path.is_dir() {
                folders.push(path);
            } else {
                files += 1;
                assert!(!String::from_utf8_lossy(&fs::read(&path).unwrap()).contains(KEY), "{}", path.display());
            }
        }
    }
    assert!(files >= 2, "the settings and the log are there to look at");
}

#[test]
fn stop_ends_it() {
    // Before the first word, and in the middle of the answer.
    for pieces in [vec![], vec![STREAM.to_string(), event("{\"say\"")]] {
        let (server, is_late) = (server(pieces.clone()), !pieces.is_empty());
        let b = Bench::new(if is_late { "stop-late" } else { "stop" }, &format!("http://127.0.0.1:{}", server.port));
        let (signal, heard) = (b.signal.clone(), server.heard);
        let stopped = thread::spawn(move || {
            heard.recv_timeout(Duration::from_secs(5)).expect("it arrives");
            thread::sleep(Duration::from_millis(100));
            let now = Instant::now();
            signal.trip(StopReason::Hotkey);
            now
        });
        let mut seen = 0;
        assert_eq!(b.ask(&mut |_| seen += 1).unwrap_err().code, ErrorCode::Stopped);
        let (returned, stopped) = (Instant::now(), stopped.join().unwrap());
        let ended = server.ended.recv_timeout(Duration::from_secs(2)).expect("the connection ends");
        println!("late {is_late}: back after {:?}, connection over after {:?}", returned - stopped, ended - stopped);
        assert!(returned - stopped < Duration::from_millis(100) && ended - stopped < Duration::from_millis(100));
        assert_eq!(seen, usize::from(is_late));
    }
}

/// Even if Helios is killed and cannot end anything itself.
#[test]
fn ends_when_nobody_holds_the_other_end() {
    let server = server(vec![]);
    let mut child = MacCages::new("/none".into()).start(Cage::Connect, PROGRAM.as_ref(), &[], &[], "/".as_ref()).unwrap();
    let mut input = child.input().unwrap();
    writeln!(input, "{{\"address\":\"http://127.0.0.1:{}/\"}}", server.port).unwrap();
    assert!(server.heard.recv_timeout(Duration::from_secs(5)).unwrap().starts_with("GET / "));
    assert!(server.ended.recv_timeout(Duration::from_millis(100)).is_err());
    drop(input);
    server.ended.recv_timeout(Duration::from_secs(1)).expect("the connection ends");
    assert!(!child.went_well());
}

#[test]
fn http_only_at_home_and_no_redirect_elsewhere() {
    // This address is only for examples in books. Nothing is sent there: it is refused before.
    let b = Bench::new("away", "http://203.0.113.7/v1");
    let problem = b.ask(&mut |_| ()).unwrap_err();
    assert_eq!((problem.code, problem.subject.as_deref()), (ErrorCode::OutsideBlocked, Some("203.0.113.7")));

    let other = server(vec![]);
    let first = server(vec![format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{}/\r\nContent-Length: 0\r\n\r\n", other.port)]);
    let b = Bench::new("moved", &format!("http://127.0.0.1:{}", first.port));
    assert_eq!(b.ask(&mut |_| ()).unwrap_err().code, ErrorCode::OutsideMoved);
    assert!(other.heard.recv_timeout(Duration::from_millis(50)).is_err());
}

#[test]
fn searches_on_the_server_of_the_user() {
    let found = r#"{"results":[{"title":"Helios","url":"https://a.example/h","content":"god of the sun"}]}"#;
    let server = server(vec![format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{found}", found.len())]);
    let b = Bench::new("search", &format!("http://127.0.0.1:{}/search?format=json", server.port));
    let hits = b.search.search("sun god", &|| false).unwrap();
    assert_eq!((hits.len(), hits[0].title.as_str(), hits[0].snippet.as_str()), (1, "Helios", "god of the sun"));
    assert!(server.heard.recv().unwrap().starts_with("GET /search?format=json&q=sun%20god HTTP/1.1"));
}

#[test]
fn a_connection_that_breaks_off_is_no_answer() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        request(&mut BufReader::new(stream.try_clone().unwrap()));
        stream.write_all(format!("{STREAM}{}", event("{\"say\":\"half\"}")).as_bytes()).unwrap();
    });
    let b = Bench::new("breaks", &format!("http://127.0.0.1:{port}"));
    assert_eq!(b.ask(&mut |_| ()).unwrap_err().code, ErrorCode::OutsideUnreachable);
}
