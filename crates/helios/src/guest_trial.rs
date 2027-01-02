//! `helios --guest-trial FOLDER`: what another agent gets, tried out without one. The real server listens on a socket in the
//! folder, a browser that is thrown away shows a page of this repository, and a small client in here goes through a look, a
//! harmless click, a risky click and a page to open. Only the card that lets it in is answered with yes, every other one with
//! no, so nothing risky happens and nothing is fetched from the internet. What came back is in FOLDER/report.txt. Debug builds
//! only. Do not touch mouse or keyboard while it runs: Helios would take that as the user taking over, and wait.
use crate::{guests, parts, trial};
use helios_agent::{
    Answer, Approvals, Asks, Reply,
    guests::{Guests, Parts, Shows, Visit},
};
use helios_core::{Arbiter, Json, Settings, StopSignal, log, tunables};
use std::{
    error::Error,
    fs,
    io::{BufRead, BufReader, PipeWriter, Write},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

/// Longer than a card stays open.
const ANSWERS_IN: Duration = Duration::from_secs(90);
const BROWSER: &str = "Google Chrome";

#[derive(Clone, Default)]
pub(super) struct Report(Arc<Mutex<String>>);
impl Report {
    fn say(&self, line: &str) {
        println!("{line}");
        let mut text = self.0.lock().unwrap();
        text.push_str(line);
        text.push('\n');
    }
}
impl Shows for Report {
    fn acting(&self, _: u64, line: Option<String>) {
        if let Some(line) = line {
            self.say(&format!("  [status] {line}"));
        }
    }
    fn visited(&self, visit: Visit) {
        let steps: Vec<_> = visit.steps.iter().map(|step| format!("{:?} {:?}", step.kind, step.end)).collect();
        self.say(&format!("  [history] {}: {}", visit.name, steps.join(", ")));
    }
}

/// The program on the other side: `helios --mcp` runs in a thread of this one.
pub(super) struct Client {
    to: PipeWriter,
    from: mpsc::Receiver<Json>,
    next: i64,
    report: Report,
}
impl Client {
    pub(super) fn new(socket: PathBuf, report: Report) -> std::io::Result<Self> {
        let (input, to) = std::io::pipe()?;
        let (from, output) = std::io::pipe()?;
        thread::spawn(move || helios_mcp::relay(BufReader::new(input), output, &socket, &helios_mcp::tools()));
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(from).lines().map_while(Result::ok) {
                if let Ok(reply) = Json::parse(line.as_bytes()) {
                    let _ = send.send(reply);
                }
            }
        });
        Ok(Self { to, from: receive, next: 0, report })
    }

    pub(super) fn request(&mut self, method: &str, params: &str) -> Option<Json> {
        self.next += 1;
        let id = self.next;
        writeln!(self.to, r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#).ok()?;
        loop {
            let reply = self.from.recv_timeout(ANSWERS_IN).ok()?;
            if reply.get("id") == Some(&Json::Int(id)) {
                return Some(reply);
            }
        }
    }

    /// The text that came back, with a word before it if it was an error.
    pub(super) fn call(&mut self, tool: &str, arguments: &str) -> String {
        self.report.say(&format!("\n> {tool} {arguments}"));
        let reply = self.request("tools/call", &format!(r#"{{"name":"{tool}","arguments":{arguments}}}"#));
        let Some(result) = reply.as_ref().and_then(|reply| reply.get("result")) else {
            self.report.say(&format!("no result: {reply:?}"));
            return String::new();
        };
        let mut told = vec![];
        for part in result.get("content").and_then(Json::as_list).unwrap_or_default() {
            match part.get("text").and_then(Json::as_str) {
                Some(text) => told.push(text.to_string()),
                None => told.push("(a picture)".into()),
            }
        }
        let text = told.join("\n");
        let failed = if result.get("isError") == Some(&Json::Bool(true)) { "REFUSED: " } else { "" };
        self.report.say(&format!("{failed}{text}"));
        text
    }
}

/// The id before this label in what a look gave.
fn id_of(look: &str, label: &str) -> String {
    let line = look.lines().find(|line| line.contains(&format!("\"{label}\""))).unwrap_or_default();
    let is_id = |word: &&str| word.strip_prefix('e').is_some_and(|number| !number.is_empty() && number.bytes().all(|sign| sign.is_ascii_digit()));
    line.split_whitespace().find(is_id).unwrap_or("e0").into()
}

fn go_through(mut client: Client) {
    let report = client.report.clone();
    let hello = r#"{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"guest-trial","version":"1"}}"#;
    if client.request("initialize", hello).is_none() {
        return report.say("no answer to the handshake");
    }
    let listed = client.request("tools/list", "{}");
    let tools = listed.as_ref().and_then(|reply| reply.get("result")).and_then(|result| result.get("tools")).and_then(Json::as_list);
    let names: Vec<_> = tools.unwrap_or_default().iter().filter_map(|tool| tool.get("name").and_then(Json::as_str)).collect();
    report.say(&format!("tools: {}", names.join(", ")));
    let look = format!(r#"{{"app":"{BROWSER}"}}"#);
    let click = |id: String, label: &str| format!(r#"{{"app":"{BROWSER}","action":"click","on":"{id}","label":"{label}"}}"#);
    let seen = client.call("look", &look);
    client.call("act", &click(id_of(&seen, "Search the report"), "Search the report"));
    let seen = client.call("look", &look);
    client.call("act", &click(id_of(&seen, "Share"), "Share"));
    client.call("open_page", r#"{"url":"https://example.com/quarterly-report?from=guest-trial"}"#);
    report.say("\nThe page must still be called \"Quarterly report\" and not \"PRESSED Share\":");
    client.call("look", &look);
}

/// Yes at the door and no to everything else, as somebody would press it: after the card has been seen for a moment.
fn answer_cards(approvals: &Approvals, report: &Report) {
    let (cards, report) = (approvals.clone(), report.clone());
    let last = Mutex::new(0);
    approvals.on_change(move || {
        let Some(card) = cards.card() else { return };
        if std::mem::replace(&mut *last.lock().unwrap(), card.number) == card.number {
            return;
        }
        let from = card.from.clone().unwrap_or_else(|| "Helios itself".into());
        let (what, answer) = match &card.asks {
            Asks::Door { .. } => ("Let another program use Helios?".to_string(), Answer::Once),
            Asks::Approval(request) => {
                let facts: Vec<_> = request.facts.iter().map(|fact| format!("{}: {}", fact.name, fact.value)).collect();
                (format!("{} [{}]", request.title(), facts.join("; ")), Answer::No)
            }
            Asks::Question(question) => (question.text.clone(), Answer::No),
        };
        report.say(&format!("  [card] from {from}\n  [card] {what} -> {}", if answer.is_yes() { "allowed" } else { "not allowed" }));
        let cards = cards.clone();
        thread::spawn(move || {
            cards.shown(card.number);
            thread::sleep(tunables::ALLOW_WAITS + Duration::from_millis(50));
            cards.answer(card.number, answer);
            cards.reply(card.number, Reply::Words("Nobody is here.".into()));
        });
    });
}

/// A trial keeps nobody, and touches no keychain.
struct Nobody;
impl helios_agent::guests::Remembers for Nobody {
    fn holds(&self, _: &str) -> bool {
        false
    }
    fn keep(&self, _: &str, _: &str) {}
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args().nth(2).map(PathBuf::from).ok_or("helios --guest-trial FOLDER")?;
    fs::create_dir_all(&folder)?;
    let folder = folder.canonicalize()?;
    // The system takes no longer path for a socket.
    if helios_mcp::socket(&folder).as_os_str().len() > 100 {
        return Err("the folder's path is too long for a socket: take a short one".into());
    }
    if std::env::var_os("HELIOS_LAB").is_none() {
        return Err("set HELIOS_LAB to the Lab folder of the repository".into());
    }
    log::start(&folder);
    // macOS tells of new apps only while the main loop runs.
    let begins = thread::spawn(|| trial::begin(&["kinds:report"], 0));
    while !begins.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    let (browser, chrome) = begins.join().map_err(|_| "the browser did not start")??;
    let fence = trial::Fence::new(chrome.clone(), browser.profile.clone());
    let settings = Settings::open(&folder.join("settings.json"));
    settings.set(&helios_core::settings::POINTER_GOES_ALONG, &false)?;
    let report = Report::default();
    let signal = StopSignal::default();
    let approvals = Approvals::new(signal.clone());
    answer_cards(&approvals, &report);
    let mut screen = parts::screen(&settings, parts::input()?, &signal, approvals, Arbiter::default(), None);
    (screen.hand.reader, screen.hand.apps) = (Arc::new(fence.clone()), Arc::new(fence.clone()));
    let bridge = Arc::new(guests::Bridge::default());
    let server = guests::server(bridge.clone(), &folder);
    let keys = settings.clone();
    bridge.open(Guests::new(Parts {
        screen,
        files: None,
        moments: None,
        hands: None,
        shows: Arc::new(report.clone()),
        remembers: Arc::new(Nobody),
        is_ours: Arc::new(move |combo| guests::is_ours(&keys, combo)),
    }));
    server.switch(true)?;
    let client = Client::new(helios_mcp::socket(&folder), report.clone())?;
    let goes = thread::spawn(move || go_through(client));
    while !goes.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    server.switch(false)?;
    // The history is written when the last hand lets go of the connection.
    thread::sleep(Duration::from_millis(500));
    let outside = fence.outside.lock().unwrap().clone();
    report.say(&format!("\nother apps that were reached for: {outside:?}"));
    fs::write(folder.join("report.txt"), report.0.lock().unwrap().as_bytes())?;
    drop(browser);
    Ok(())
}
