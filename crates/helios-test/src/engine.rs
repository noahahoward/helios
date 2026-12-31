//! An engine that says what the test has prepared, over a real socket file.
use helios_core::{Json, Result};
use helios_platform::{Cage, Cages, Child};
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Default)]
pub struct ScriptedEngine {
    /// What it says next, one text for each question.
    pub answers: Arc<Mutex<VecDeque<String>>>,
    /// What it was asked, as sent.
    pub asked: Arc<Mutex<Vec<String>>>,
    /// So many questions end in an error of the engine first.
    pub fails: Arc<std::sync::atomic::AtomicU32>,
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
        0
    }
}
impl Drop for Program {
    fn drop(&mut self) {
        self.0.store(false, SeqCst);
    }
}

impl ScriptedEngine {
    pub fn new(answers: &[&str]) -> Self {
        Self { answers: Arc::new(Mutex::new(answers.iter().map(|text| text.to_string()).collect())), asked: Arc::default(), fails: Arc::default() }
    }

    fn reply(&self, body: String) -> String {
        // The question with which Helios finds out how a model takes a form is not part of the script.
        if body.contains("Answer with JSON") {
            return "{\"say\":\"hello\",\"ok\":true}".into();
        }
        self.asked.lock().unwrap().push(body);
        self.answers.lock().unwrap().pop_front().unwrap_or_default()
    }
}

impl Cages for ScriptedEngine {
    fn start(&self, _: Cage, _: &Path, arguments: &[String], _: &[PathBuf], own: &Path) -> Result<Box<dyn Child>> {
        fs::create_dir_all(own).unwrap();
        let socket = &arguments[arguments.iter().position(|word| word == "--host").unwrap() + 1];
        let _ = fs::remove_file(socket);
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let alive = Arc::new(AtomicBool::new(true));
        let (engine, runs) = (self.clone(), alive.clone());
        thread::spawn(move || {
            while runs.load(SeqCst) {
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
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let mut body = vec![0; length];
                from.read_exact(&mut body).unwrap();
                if engine.fails.load(SeqCst) > 0 {
                    engine.fails.fetch_sub(1, SeqCst);
                    let _ = stream.write_all(b"HTTP/1.1 500 Oh\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let text = engine.reply(String::from_utf8(body).unwrap());
                let event = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}\n\ndata: [DONE]\n\n", Json::text(text));
                let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\n\r\n{event}").as_bytes());
            }
        });
        Ok(Box::new(Program(alive)))
    }
}
