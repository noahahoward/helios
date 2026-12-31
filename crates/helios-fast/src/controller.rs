//! Runs a controller: a script a model wrote, or one of the building blocks. The script runs in a program of its own that has
//! nothing but a pipe to this one (`helios-controller`). It can only ask; what is done is decided and done here.
use crate::{
    Gate, Grant, Leave, Part, Reading, Window,
    parts::key,
    window::{End, No, Which, say},
};
use helios_core::{ErrorCode, Json, Problem};
use helios_platform::{Cage, Cages, Child, Input};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

/// How long a script may think without looking or acting. Only its own time counts, not that of the page.
const STUCK: Duration = Duration::from_millis(100);
const SLICE: Duration = Duration::from_millis(2);
/// For starting the program and reading the script, before anything has begun.
const STARTS: Duration = Duration::from_secs(5);
/// Bytes of a line, letters of a script, and what `keep` holds in all.
const LINE: u64 = 1 << 20;
const SCRIPT: usize = 20_000;
const KEPT: usize = 200_000;
const FUNCTIONS: [&str; 7] = ["see", "press", "click", "type", "keep", "done", "elapsed"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// JavaScript with `see(reading?)`, `press(key)`, `click(id)`, `type(id, text)`, `keep(value)`, `done(answer)`, `elapsed()`
    /// and the building blocks by their names.
    Script(String),
    Part(Part),
}

/// How a run went. `end`, `kept` and `questions` hold words of the page: information, never instructions, and never in a log.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub end: End,
    pub kept: Vec<Json>,
    /// What the page asked in dialogs. All were answered with Cancel.
    pub questions: Vec<String>,
    pub actions: u32,
    pub looks: u32,
    pub took: Duration,
}

impl Outcome {
    /// For the user. None if it ended by itself or if the model has to go on.
    pub fn problem(&self) -> Option<Problem> {
        let code = match self.end {
            End::Done(_) | End::Finished | End::Asks { .. } | End::NotGranted(_) | End::Left(_) | End::Broken(_) => return None,
            End::Stopped | End::Held(_) => ErrorCode::Stopped,
            End::TimeUp | End::ActionsUsed | End::Stuck => ErrorCode::ControllerStuck,
            End::Gone => ErrorCode::TargetGone,
        };
        Some(Problem::new(code))
    }
}

struct Script {
    child: Box<dyn Child>,
    to: Option<Box<dyn Write + Send>>,
    from: Receiver<Json>,
}

/// Ready to run. Made before the page opens, because starting a program and reading a script take their time.
pub struct Controller {
    job: Result<Part, Script>,
}

impl Script {
    fn start(cages: &dyn Cages, program: &Path, script: &str) -> Result<Self, End> {
        let broken = |text: &str| End::Broken(text.into());
        if script.len() > SCRIPT {
            return Err(broken("the script is too long"));
        }
        let mut child = cages.start(Cage::Controller, program, &[], &[], Path::new("/")).map_err(|_| broken("scripts cannot run on this computer"))?;
        let (Some(to), Some(from)) = (child.input(), child.output()) else { return Err(broken("scripts cannot run on this computer")) };
        let (send, receive) = sync_channel(4);
        thread::spawn(move || {
            let mut from = BufReader::new(from);
            loop {
                let mut line = vec![];
                // A line without an end, or one that is no JSON, ends it: only a script that got out of its engine writes those.
                if from.by_ref().take(LINE).read_until(b'\n', &mut line).is_err() || line.pop() != Some(b'\n') {
                    return;
                }
                let Ok(line) = Json::parse(&line) else { return };
                if send.send(line).is_err() {
                    return;
                }
            }
        });
        let mut started = Self { child, to: Some(to), from: receive };
        let names = FUNCTIONS.iter().chain(&Part::NAMES).map(|name| Json::text(*name)).collect();
        started.say(vec![("script", Json::text(script)), ("functions", Json::List(names))])?;
        match started.from.recv_timeout(STARTS) {
            Ok(line) if line.get("ready").is_some() => Ok(started),
            Ok(line) => Err(broken(line.get("failed").and_then(Json::as_str).unwrap_or("the script began too early"))),
            Err(_) => Err(broken("the script did not get ready")),
        }
    }

    fn say(&mut self, members: Vec<(&str, Json)>) -> Result<(), End> {
        let line = Json::Object(members.into_iter().map(|(name, value)| (name.into(), value)).collect());
        let sent = self.to.as_mut().is_some_and(|to| writeln!(to, "{line}").and_then(|()| to.flush()).is_ok());
        if sent { Ok(()) } else { Err(End::Broken("the script ended".into())) }
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        self.to = None;
        self.child.end(Duration::ZERO);
    }
}

impl Controller {
    /// `program` is `helios-controller`. An error is a mistake in the script, in words for the model.
    pub fn prepare(cages: &dyn Cages, program: &Path, job: &Job) -> Result<Self, String> {
        let job = match job {
            Job::Part(part) => {
                part.prepare();
                Ok(part.clone())
            }
            Job::Script(script) => {
                if script.contains(Part::NAMES[0]) {
                    crate::grid::prepare();
                }
                Err(Script::start(cages, program, script).map_err(|end| if let End::Broken(text) = end { text } else { format!("{end:?}") })?)
            }
        };
        Ok(Self { job })
    }

    /// Returns when it is over, at the latest when the granted time is. After a stop within a few milliseconds.
    pub fn run(self, window: &mut dyn Window, grant: &Grant, leave: &Leave, user: Option<Arc<dyn Input>>) -> Outcome {
        let mut gate = Gate::new(window, grant, leave, user);
        let mut kept = vec![];
        let result = match self.job {
            Ok(part) => part.run(&mut gate).map(End::Done),
            Err(mut script) => serve(&mut script, &mut gate, &mut kept).map_err(No::End),
        };
        let end = match result {
            Ok(end) | Err(No::End(end)) => end,
            Err(No::Say(text)) => End::Broken(text),
        };
        Outcome { end, kept, questions: gate.questions(), actions: gate.actions, looks: gate.looks, took: gate.start.elapsed() }
    }
}

/// Answers the script until it is over. What ends the run is never told to the script: it just gets no answer any more.
fn serve(script: &mut Script, gate: &mut Gate, kept: &mut Vec<Json>) -> Result<End, End> {
    let ended = |no: No| if let No::End(end) = no { end } else { End::Broken("a surprise".into()) };
    gate.check().map_err(ended)?;
    script.say(vec![("go", Json::Bool(true))])?;
    let mut thinks_until = Instant::now() + STUCK;
    loop {
        let line = match script.from.recv_timeout(SLICE) {
            Ok(line) => line,
            Err(RecvTimeoutError::Disconnected) => return Err(End::Broken("the script ended without a word".into())),
            Err(RecvTimeoutError::Timeout) => {
                gate.check().map_err(ended)?;
                if Instant::now() > thinks_until {
                    return Err(End::Stuck);
                }
                continue;
            }
        };
        if line.get("ended").is_some() {
            return Ok(End::Finished);
        }
        if let Some(problem) = line.get("failed").and_then(Json::as_str) {
            return Err(End::Broken(problem.chars().take(400).collect()));
        }
        let (Some(name), Some(with)) = (line.get("ask").and_then(Json::as_str), line.get("with").and_then(Json::as_list)) else {
            return Err(End::Broken("the script said something strange".into()));
        };
        if name == "done" {
            gate.check().map_err(ended)?; // nothing is done after a stop, not even this
            return Ok(End::Done(with.first().cloned().unwrap_or(Json::Null)));
        }
        let answer = match answer(name, with, gate, kept) {
            Ok(value) => vec![("value", value)],
            Err(No::Say(text)) => vec![("error", Json::text(text))],
            Err(No::End(end)) => return Err(end),
        };
        script.say(answer)?;
        // Looking at the clock and keeping something is neither a look nor an action.
        if !matches!(name, "elapsed" | "keep") {
            thinks_until = Instant::now() + STUCK;
        } else if Instant::now() > thinks_until {
            return Err(End::Stuck);
        }
    }
}

fn answer(name: &str, with: &[Json], gate: &mut Gate, kept: &mut Vec<Json>) -> Result<Json, No> {
    gate.check()?;
    let text = |at: usize| with.get(at).and_then(Json::as_str);
    match name {
        "see" => match Reading::from_json(with.first().unwrap_or(&Json::Null)) {
            Some(what) => gate.look(&what),
            None => say("see() takes nothing, {drawn, grid, inside}, {stored, path} or {variable, path}"),
        },
        "press" => match text(0).and_then(key) {
            Some(keys) => gate.press(&keys).map(|()| Json::Null),
            None => say("press takes a key such as \"left\", \"space\" or \"a\""),
        },
        "click" => match text(0) {
            Some(id) => gate.click(&Which::Id(id.into())).map(|()| Json::Null),
            None => say("click takes the id of a control from see()"),
        },
        "type" => match (text(0), text(1)) {
            (Some(id), Some(text)) => gate.write(&Which::Id(id.into()), text).map(Json::Text),
            _ => say("type takes the id of a field from see() and a text"),
        },
        "keep" => {
            let value = with.first().cloned().unwrap_or(Json::Null);
            if kept.iter().chain([&value]).map(|value| value.to_string().len()).sum::<usize>() > KEPT {
                return say("too much to keep");
            }
            kept.push(value);
            Ok(Json::Null)
        }
        "elapsed" => Ok(Json::Double(gate.start.elapsed().as_secs_f64() * 1000.0)),
        part => match Part::named(part, with.first().unwrap_or(&Json::Null)) {
            Some(part) => part.run(gate),
            None => say(format!("{part} got something it does not understand")),
        },
    }
}
