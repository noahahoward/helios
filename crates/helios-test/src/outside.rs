//! A keychain and a server outside that exist only in memory.
use crate::ScriptedEngine;
use helios_core::Result;
use helios_platform::{Cage, Cages, Child, Secrets};
use std::{
    collections::{HashMap, VecDeque},
    io::{BufRead, BufReader, Read, Write, pipe},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
    },
    thread,
    time::Duration,
};

#[derive(Clone, Default)]
pub struct FakeSecrets(pub Arc<Mutex<HashMap<String, String>>>);

impl Secrets for FakeSecrets {
    fn save(&self, name: &str, secret: &str) -> Result<()> {
        self.0.lock().unwrap().insert(name.into(), secret.into());
        Ok(())
    }
    fn load(&self, name: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

/// Stands in for `helios-connect` and the server behind it. Everything that is no outside connection goes to `here`.
#[derive(Clone, Default)]
pub struct ScriptedServer {
    /// What comes back next, with the word in the first line. With nothing left it says nothing at all.
    pub answers: Arc<Mutex<VecDeque<String>>>,
    /// What it got through the pipe: the head and what was sent.
    pub heard: Arc<Mutex<Vec<(String, String)>>>,
    /// With what the program was started.
    pub arguments: Arc<Mutex<Vec<String>>>,
    pub here: ScriptedEngine,
    pub starts_here: Arc<AtomicU32>,
    /// Connections that are open.
    pub open: Arc<AtomicU32>,
}

struct Connection {
    input: Option<Box<dyn Write + Send>>,
    output: Option<Box<dyn Read + Send>>,
    ends: Arc<AtomicBool>,
}

impl Child for Connection {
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
        self.ends.store(true, SeqCst);
    }
    fn is_running(&mut self) -> bool {
        !self.ends.load(SeqCst)
    }
    fn went_well(&mut self) -> bool {
        true
    }
    fn memory(&self) -> u64 {
        0
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.end(Duration::ZERO);
    }
}

impl ScriptedServer {
    pub fn new(answers: &[&str]) -> Self {
        Self { answers: Arc::new(Mutex::new(answers.iter().map(|text| text.to_string()).collect())), ..Self::default() }
    }
    /// How a model outside says this.
    pub fn says(text: &str) -> String {
        let event = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}", helios_core::Json::text(text));
        format!("ok\n{event}\n\ndata: [DONE]\n\n")
    }
    /// How often something went outside.
    pub fn count(&self) -> usize {
        self.heard.lock().unwrap().len()
    }
}

impl Cages for ScriptedServer {
    fn start(&self, cage: Cage, program: &Path, arguments: &[String], readable: &[PathBuf], own: &Path) -> Result<Box<dyn Child>> {
        if cage != Cage::Connect {
            self.starts_here.fetch_add(1, SeqCst);
            return self.here.start(cage, program, arguments, readable, own);
        }
        self.arguments.lock().unwrap().extend(arguments.iter().cloned());
        let (from_helios, input) = pipe().unwrap();
        let (output, mut to_helios) = pipe().unwrap();
        let ends = Arc::new(AtomicBool::new(false));
        let (server, over) = (self.clone(), ends.clone());
        server.open.fetch_add(1, SeqCst);
        thread::spawn(move || {
            let (mut from, mut head) = (BufReader::new(from_helios), String::new());
            from.read_line(&mut head).unwrap();
            let bytes = helios_core::Json::parse(head.as_bytes()).unwrap().get("bytes").and_then(helios_core::Json::as_int).unwrap_or(0);
            let mut body = vec![0; bytes as usize];
            from.read_exact(&mut body).unwrap();
            server.heard.lock().unwrap().push((head, String::from_utf8(body).unwrap()));
            let answer = server.answers.lock().unwrap().pop_front();
            let _ = to_helios.write_all(answer.as_deref().unwrap_or_default().as_bytes());
            while answer.is_none() && !over.load(SeqCst) {
                thread::sleep(Duration::from_millis(1));
            }
            server.open.fetch_sub(1, SeqCst);
        });
        Ok(Box::new(Connection { input: Some(Box::new(input)), output: Some(Box::new(output)), ends }))
    }
}
