//! Servers outside that the user connects under Advanced: one with a model, one for the web search. Both are off until the user
//! has entered an address, read one sentence about what is sent there, and said yes to exactly that sentence.
//!
//! Helios itself does not go online. Everything goes through `helios-connect`, which gets one address and one request.
use crate::search::Hit;
use helios_core::{Address, ErrorCode, Json, Problem, Result, Settings, settings::Key};
use helios_platform::{Cage, Cages, Secrets};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Model,
    Search,
}

struct Names {
    on: Key<bool>,
    address: Key<String>,
    /// The sentence the user said yes to. If it would say something else now, nobody has said yes.
    agreed: Key<String>,
    /// Which server the key belongs to. It never goes to another one. The key itself is in the system's store.
    key_for: Key<String>,
    secret: &'static str,
}

fn off() -> bool {
    false
}

const MODEL: Names = Names {
    on: Key { name: "outside.model.on", fallback: off },
    address: Key { name: "outside.model.address", fallback: String::new },
    agreed: Key { name: "outside.model.agreed", fallback: String::new },
    key_for: Key { name: "outside.model.keyFor", fallback: String::new },
    secret: "outside.model",
};
const SEARCH: Names = Names {
    on: Key { name: "outside.search.on", fallback: off },
    address: Key { name: "outside.search.address", fallback: String::new },
    agreed: Key { name: "outside.search.agreed", fallback: String::new },
    key_for: Key { name: "outside.search.keyFor", fallback: String::new },
    secret: "outside.search",
};
const MODEL_NAME: Key<String> = Key { name: "outside.model.name", fallback: String::new };
const MODEL_SEES: Key<bool> = Key { name: "outside.model.sees", fallback: off };
const MODEL_WORKS: Key<bool> = Key { name: "outside.model.works", fallback: off };
/// So long a server of the user's own may take to let somebody in, in seconds. It is near, and a model here may be waiting.
const OWN_CONNECT: i64 = 3;

/// How often somebody looks whether the user said stop.
const LOOK: Duration = Duration::from_millis(15);
const SEARCH_LIMIT: Duration = Duration::from_secs(12);
const LONGEST_SEARCH: usize = 4_000_000;
const MOST_HITS: usize = 10;

struct Shared {
    job: Job,
    cages: Arc<dyn Cages>,
    program: PathBuf,
    settings: Settings,
    secrets: Arc<dyn Secrets>,
}

#[derive(Clone)]
pub struct Outside(Arc<Shared>);

impl Outside {
    /// `program` is `helios-connect`.
    pub fn new(job: Job, cages: Arc<dyn Cages>, program: PathBuf, settings: Settings, secrets: Arc<dyn Secrets>) -> Self {
        Self(Arc::new(Shared { job, cages, program, settings, secrets }))
    }

    fn names(&self) -> &'static Names {
        match self.0.job {
            Job::Model => &MODEL,
            Job::Search => &SEARCH,
        }
    }

    // What the user has entered

    /// As it was written.
    pub fn address(&self) -> String {
        self.0.settings.get(&self.names().address)
    }
    pub fn set_address(&self, address: &str) -> io::Result<()> {
        self.0.settings.set(&self.names().address, &address.trim().to_string())
    }
    /// None as long as it is no address.
    pub fn place(&self) -> Option<Address> {
        Address::parse(&self.address())
    }
    /// The name of the model, as the server knows it.
    pub fn name(&self) -> String {
        self.0.settings.get(&MODEL_NAME)
    }
    pub fn set_name(&self, name: &str) -> io::Result<()> {
        self.0.settings.set(&MODEL_NAME, &name.trim().to_string())
    }
    /// It can see pictures, and it may get them.
    pub fn sees(&self) -> bool {
        self.0.settings.get(&MODEL_SEES)
    }
    pub fn set_sees(&self, sees: bool) -> io::Result<()> {
        self.0.settings.set(&MODEL_SEES, &sees)
    }

    /// The user says that the model runs on a server of their own. Then it is shown the screen and works in apps.
    pub fn works(&self) -> bool {
        self.0.job == Job::Model && self.0.settings.get(&MODEL_WORKS)
    }
    pub fn set_works(&self, works: bool) -> io::Result<()> {
        self.0.settings.set(&MODEL_WORKS, &works)
    }

    /// There is a key, and it belongs to the server that is entered now.
    pub fn has_key(&self) -> bool {
        self.place().is_some_and(|place| self.0.settings.get(&self.names().key_for) == place.origin())
    }
    /// Needs an address, because a key belongs to one server.
    pub fn set_key(&self, key: &str) -> Result<()> {
        let place = self.place().ok_or(Problem::new(ErrorCode::OutsideBlocked))?;
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Problem::about(ErrorCode::OutsideKey, place.host).because("signs that no key has"));
        }
        self.0.secrets.save(self.names().secret, key)?;
        let _ = self.0.settings.set(&self.names().key_for, &place.origin());
        Ok(())
    }
    pub fn forget_key(&self) -> Result<()> {
        let _ = self.0.settings.set(&self.names().key_for, &String::new());
        self.0.secrets.delete(self.names().secret)
    }
    fn key(&self, place: &Address) -> Result<String> {
        if self.0.settings.get(&self.names().key_for) != place.origin() {
            return Ok(String::new());
        }
        let missing = || Problem::about(ErrorCode::OutsideNoKey, &place.host);
        self.0.secrets.load(self.names().secret).map_err(|problem| missing().because(problem.detail))?.ok_or_else(missing)
    }

    // On and off

    /// What is sent where, in one sentence. None as long as something is missing.
    pub fn notice(&self) -> Option<String> {
        let place = self.place()?;
        let to = place.origin();
        match self.0.job {
            Job::Search => Some(format!("The words of every web search go to {to}, and nothing else.")),
            Job::Model if self.name().is_empty() => None,
            Job::Model => {
                let what = match (self.works(), self.sees()) {
                    (false, true) => "Pictures are sent too.",
                    (false, false) => "Pictures stay here.",
                    (true, true) => {
                        "So that it can work in apps, Helios also sends it the text in your windows and web pages, already while you speak or type, \
                         pictures of your screen, frames of films you ask about, what is said in a video you ask about, and the names of files it looks for. Only a server of your \
                         own should get that."
                    }
                    (true, false) => {
                        "So that it can work in apps, Helios also sends it the text in your windows and web pages, already while you speak or type, \
                         and the names of files it looks for. Pictures stay here. Only a server of your own should get that."
                    }
                };
                Some(format!(
                    "Everything you ask goes to {to}, together with the talk so far, attached files, what Helios found, and your name, notes and \
                     instructions. {what}"
                ))
            }
        }
    }

    /// Where it goes, if it is on and the user has said yes to what is sent there now.
    pub fn on(&self) -> Option<Address> {
        let (settings, names) = (&self.0.settings, self.names());
        let notice = self.notice().filter(|_| settings.get(&names.on))?;
        self.place().filter(|_| settings.get(&names.agreed) == notice)
    }
    /// False if the user has to read the sentence first.
    pub fn switch_on(&self) -> bool {
        let _ = self.0.settings.set(&self.names().on, &true);
        if self.on().is_none() {
            self.switch_off();
        }
        self.on().is_some()
    }
    /// The user has read this sentence and said yes to it.
    pub fn agree(&self, notice: &str) -> bool {
        if self.notice().as_deref() == Some(notice) {
            let _ = self.0.settings.set(&self.names().agreed, &notice.to_string());
        }
        self.switch_on()
    }
    pub fn switch_off(&self) {
        let _ = self.0.settings.set(&self.names().on, &false);
    }

    // Sending

    /// Sends one request to exactly this place and hands the answer over piece by piece, until `tell` has enough. `quiet` is how
    /// long the server may say nothing. When `is_stopped` says so, the connection ends in the same moment.
    pub fn send(
        &self,
        to: &Address,
        body: Option<String>,
        quiet: Duration,
        is_stopped: &dyn Fn() -> bool,
        tell: &mut dyn FnMut(&[u8]) -> Result<bool>,
    ) -> Result<()> {
        let about = |code| Problem::about(code, &to.host);
        let mut head = vec![("address".to_string(), Json::text(to.to_string())), ("key".into(), Json::text(self.key(to)?))];
        if self.0.job == Job::Search {
            head.push(("token".into(), Json::Bool(true)));
        }
        if self.works() {
            head.push(("connect".into(), Json::Int(OWN_CONNECT)));
        }
        if let Some(body) = &body {
            head.push(("bytes".into(), Json::Int(body.len() as i64)));
        }
        let head = format!("{}\n", Json::Object(head));
        if is_stopped() {
            return Err(Problem::new(ErrorCode::Stopped));
        }
        let mut child = self.0.cages.start(Cage::Connect, &self.0.program, &[], &[], Path::new("/"))?;
        let (Some(mut input), Some(mut output)) = (child.input(), child.output()) else { return Err(Problem::new(ErrorCode::EngineMissing)) };
        // The program ends when its input ends. So that stays open until somebody lets go of `_holds`.
        let (_holds, held) = mpsc::channel::<()>();
        thread::spawn(move || {
            let sent = input.write_all(head.as_bytes()).and_then(|()| input.write_all(body.unwrap_or_default().as_bytes()));
            if sent.and_then(|()| input.flush()).is_ok() {
                let _ = held.recv();
            }
        });
        let (give, pieces) = mpsc::sync_channel::<Vec<u8>>(16);
        thread::spawn(move || {
            let mut buffer = vec![0; 1 << 16];
            while let Ok(read) = output.read(&mut buffer) {
                if read == 0 || give.send(buffer[..read].to_vec()).is_err() {
                    return;
                }
            }
        });
        let (mut word, mut last) = (Some(vec![]), Instant::now());
        let result = loop {
            if is_stopped() {
                break Err(Problem::new(ErrorCode::Stopped));
            }
            let mut piece = match pieces.recv_timeout(LOOK) {
                Ok(piece) => piece,
                Err(mpsc::RecvTimeoutError::Timeout) if last.elapsed() < quiet => continue,
                Err(mpsc::RecvTimeoutError::Timeout) => break Err(about(ErrorCode::OutsideUnreachable).because("silent for too long")),
                Err(mpsc::RecvTimeoutError::Disconnected) if word.is_some() => break Err(Problem::new(ErrorCode::EngineMissing)),
                Err(mpsc::RecvTimeoutError::Disconnected) if child.went_well() => break Ok(()),
                Err(mpsc::RecvTimeoutError::Disconnected) => break Err(about(ErrorCode::OutsideUnreachable).because("broke off")),
            };
            last = Instant::now();
            // The first line is one word.
            if let Some(begun) = &mut word {
                begun.append(&mut piece);
                let Some(end) = begun.iter().position(|byte| *byte == b'\n') else { continue };
                piece = begun.split_off(end + 1);
                match &begun[..end] {
                    b"ok" => {}
                    b"key" => break Err(about(ErrorCode::OutsideKey)),
                    b"limit" => break Err(about(ErrorCode::OutsideLimit)),
                    b"offline" => break Err(about(ErrorCode::OutsideUnreachable)),
                    b"blocked" => break Err(about(ErrorCode::OutsideBlocked)),
                    b"moved" => break Err(about(ErrorCode::OutsideMoved)),
                    _ => break Err(about(ErrorCode::OutsideRefused)),
                }
                word = None;
            }
            if !piece.is_empty() {
                match tell(&piece) {
                    Ok(true) => {}
                    Ok(false) => break Ok(()),
                    Err(problem) => break Err(problem),
                }
            }
        };
        child.end(Duration::ZERO);
        result
    }

    // Searching

    /// The same as the search on this computer, only from the server of the user. What it finds is text from outside as well.
    /// Works in the way of SearXNG; a service with a key may also call the list `web`.
    pub fn search(&self, question: &str, is_stopped: &dyn Fn() -> bool) -> Result<Vec<Hit>> {
        let place = self.on().ok_or(Problem::new(ErrorCode::Stopped))?;
        self.look_up(&place, question, &|| is_stopped() || self.on().as_ref() != Some(&place))
    }

    /// Without a yes, because these words are not the user's.
    pub fn try_search(&self, is_stopped: &dyn Fn() -> bool) -> Result<()> {
        let place = self.place().ok_or(Problem::new(ErrorCode::OutsideBlocked))?;
        let hits = self.look_up(&place, crate::search::FIRST_QUESTION, is_stopped)?;
        if hits.is_empty() { Err(Problem::about(ErrorCode::OutsideRefused, &place.host).because("nothing found")) } else { Ok(()) }
    }

    fn look_up(&self, place: &Address, question: &str, is_stopped: &dyn Fn() -> bool) -> Result<Vec<Hit>> {
        let has_key = self.has_key();
        let to = Address { path: search_path(&place.path, question, has_key), ..place.clone() };
        let refused = |why: &'static str| Problem::about(ErrorCode::OutsideRefused, &place.host).because(why);
        let mut text = vec![];
        let sent = self.send(&to, None, SEARCH_LIMIT, is_stopped, &mut |piece| {
            text.extend(piece);
            if text.len() > LONGEST_SEARCH { Err(refused("endless answer")) } else { Ok(true) }
        });
        // SearXNG says the same when it is not set up to answer in JSON. Without a key it cannot be the key.
        sent.map_err(|problem| if problem.code == ErrorCode::OutsideKey && !has_key { refused("forbidden") } else { problem })?;
        let json = Json::parse(&text).map_err(|_| refused("no JSON"))?;
        let hits = json.get("results").or_else(|| json.get("web")?.get("results")).and_then(Json::as_list).ok_or_else(|| refused("no results in it"))?;
        let word = |hit: &Json, keys: &[&str], most: usize| {
            let text = keys.iter().find_map(|key| hit.get(key).and_then(Json::as_str)).unwrap_or_default();
            text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect::<String>()
        };
        let hit = |hit: &Json| Hit {
            title: word(hit, &["title"], 200),
            address: word(hit, &["url"], 500),
            snippet: word(hit, &["content", "description"], 1000),
            text: String::new(),
        };
        Ok(hits.iter().map(hit).filter(|hit| !hit.address.is_empty()).take(MOST_HITS).collect())
    }
}

fn search_path(path: &str, question: &str, has_key: bool) -> String {
    let (path, more) = path.split_once('?').map_or((path, String::new()), |(path, more)| (path, format!("{more}&")));
    // Whoever enters no more than the server has a SearXNG in mind, and so has whoever has no key.
    let is_searxng = path.is_empty() || path.ends_with('/') || !has_key;
    let path = if path.is_empty() || path.ends_with('/') { format!("{}/search", path.trim_end_matches('/')) } else { path.into() };
    let plain = |byte: u8| if byte.is_ascii_alphanumeric() { char::from(byte).to_string() } else { format!("%{byte:02X}") };
    let words: String = question.bytes().map(plain).collect();
    let form = if !is_searxng || more.contains("format=") { "" } else { "&format=json" };
    format!("{path}?{more}q={words}{form}")
}

#[cfg(test)]
mod tests;
