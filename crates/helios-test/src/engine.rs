//! An engine that says what the test has prepared, over a real socket file.
use helios_core::{Json, Result};
use helios_platform::{Cage, Cages, Child};
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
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
    /// The same for questions to the second slot.
    pub beside: Arc<Mutex<VecDeque<String>>>,
    /// While true, answers to the first slot do not come.
    pub busy: Arc<AtomicBool>,
    /// While this is set, answers to questions that contain it do not come.
    pub slow: Arc<Mutex<Option<String>>>,
    /// What it was asked, as sent.
    pub asked: Arc<Mutex<Vec<String>>>,
    /// An answer with a "⏸" in it stops there while it is being written, until this is true.
    pub goes_on: Arc<AtomicBool>,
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
        Self { answers: Arc::new(Mutex::new(answers.iter().map(|text| text.to_string()).collect())), ..Self::default() }
    }

    fn reply(&self, body: String) -> String {
        // The question with which Helios finds out how a model takes a form is not part of the script.
        if body.contains("Answer with JSON") {
            return "{\"say\":\"hello\",\"ok\":true}".into();
        }
        let is_beside = body.contains("\"id_slot\":1,");
        self.asked.lock().unwrap().push(body);
        let answers = if is_beside { &self.beside } else { &self.answers };
        answers.lock().unwrap().pop_front().unwrap_or_default()
    }

    fn serve(&self, mut stream: UnixStream, runs: &AtomicBool) {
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
            return;
        }
        let mut body = vec![0; length];
        from.read_exact(&mut body).unwrap();
        if self.fails.load(SeqCst) > 0 {
            self.fails.fetch_sub(1, SeqCst);
            let _ = stream.write_all(b"HTTP/1.1 500 Oh\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        let body = String::from_utf8(body).unwrap();
        let waits = !body.contains("\"id_slot\":1,");
        let text = self.reply(body.clone());
        let is_slow = || self.slow.lock().unwrap().as_ref().is_some_and(|words| body.contains(words.as_str()));
        while (waits && self.busy.load(SeqCst) || is_slow()) && runs.load(SeqCst) {
            thread::sleep(Duration::from_millis(1));
        }
        if !runs.load(SeqCst) {
            return; // an engine that was ended says nothing any more
        }
        let event = |text: &str| format!("data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}\n\n", Json::text(text));
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
        let mut pieces = text.split('⏸');
        let _ = stream.write_all(event(pieces.next().unwrap_or_default()).as_bytes());
        for piece in pieces {
            while !self.goes_on.load(SeqCst) && runs.load(SeqCst) {
                thread::sleep(Duration::from_millis(1));
            }
            let _ = stream.write_all(event(piece).as_bytes());
        }
        let _ = stream.write_all(b"data: [DONE]\n\n");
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
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                let (engine, runs) = (engine.clone(), runs.clone());
                // A thread for each, like the slots of a real one.
                thread::spawn(move || engine.serve(stream, &runs));
            }
        });
        Ok(Box::new(Program(alive)))
    }
}
