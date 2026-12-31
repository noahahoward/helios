//! A model outside, if the user has connected one under Advanced: any server that speaks like OpenAI's. And the choice between
//! it and the model on this computer. That choice is made once for every question and is the user's alone: if the chosen one
//! fails, the other one is not asked.
use crate::{
    Keeper, State,
    chat::{self, Answer, Form, Message, Part, Speaker},
};
use helios_core::{Address, ErrorCode, Json, Problem, Result, StopSignal, StopToken};
use helios_models::Outside;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// How long the server may be silent. A small one at home reads a long request for a while.
const SILENCE: Duration = Duration::from_secs(300);
/// Bytes of one line and of a whole answer. An honest one has a hundredth of it.
const LONGEST_LINE: usize = 4_000_000;
const LONGEST_ANSWER: usize = 64_000_000;

/// The models Helios can ask.
#[derive(Clone)]
pub struct Engines {
    pub keeper: Keeper,
    pub outside: Option<Outside>,
    answering: Arc<Mutex<Option<String>>>,
}

impl From<Keeper> for Engines {
    fn from(keeper: Keeper) -> Self {
        Self { keeper, outside: None, answering: Arc::default() }
    }
}

impl Engines {
    pub fn new(keeper: Keeper, outside: Outside) -> Self {
        Self { outside: Some(outside), ..keeper.into() }
    }

    /// Who answers this question, from its beginning to its end.
    pub fn choose(&self) -> Result<Engine> {
        let distant = self.outside.as_ref().and_then(Distant::now);
        *self.answering.lock().unwrap_or_else(|broken| broken.into_inner()) = distant.as_ref().map(|distant| distant.name.clone());
        match distant {
            Some(distant) => Ok(Engine::Outside(distant)),
            None if self.keeper.model().is_some() => Ok(Engine::Here(self.keeper.clone())),
            None => Err(Problem::new(ErrorCode::NoModel)),
        }
    }

    /// The name of the outside model that has the last question. None if it stayed on this computer.
    pub fn answering_outside(&self) -> Option<String> {
        self.answering.lock().unwrap_or_else(|broken| broken.into_inner()).clone()
    }
}

pub enum Engine {
    Here(Keeper),
    Outside(Distant),
}

impl Engine {
    pub fn name(&self) -> String {
        match self {
            Self::Here(keeper) => keeper.model().map(|model| model.name).unwrap_or_default(),
            Self::Outside(distant) => distant.name.clone(),
        }
    }

    pub fn sees(&self) -> bool {
        match self {
            Self::Here(keeper) => keeper.model().is_some_and(|model| model.vision.is_some()),
            Self::Outside(distant) => distant.sees,
        }
    }

    /// Why a question with a picture does not work.
    pub fn cannot_see(&self) -> Problem {
        match self {
            Self::Here(_) => Problem::new(ErrorCode::ModelCannotSee),
            Self::Outside(distant) => Problem::about(ErrorCode::OutsideNoPictures, &distant.name),
        }
    }

    pub fn is_ready(&self) -> bool {
        match self {
            Self::Here(keeper) => keeper.state() == State::Ready,
            Self::Outside(_) => true,
        }
    }

    /// Loads it, if there is something to load.
    pub fn get_ready(&self, stop: (&StopSignal, StopToken)) -> Result<()> {
        let Self::Here(keeper) = self else { return Ok(()) };
        keeper.open();
        let ready = keeper.ready(stop);
        keeper.close(helios_core::tunables::MODEL_IDLE);
        ready
    }

    /// Who gets the question if it leaves this computer: the whole address, the model there, and what the user has agreed to.
    /// Whoever differs in any of it is somebody else.
    pub fn recipient(&self) -> Option<String> {
        if let Self::Outside(distant) = self { Some(format!("{}\n{}\n{}", distant.to, distant.name, distant.notice)) } else { None }
    }

    pub fn ask(&self, messages: &[Message], limit: u32, form: &Form, stop: (&StopSignal, StopToken), tell: &mut dyn FnMut(&str)) -> Result<Answer> {
        match self {
            Self::Here(keeper) => keeper.ask(messages, limit, Some(form), stop, tell),
            Self::Outside(distant) => {
                let is_stopped = || stop.0.is_tripped(stop.1) || !distant.is_still_wanted();
                distant.ask(messages, limit, &form.schema, &is_stopped, tell)
            }
        }
    }
}

/// An outside model as it was when the question began.
pub struct Distant {
    outside: Outside,
    to: Address,
    name: String,
    sees: bool,
    notice: String,
}

impl Distant {
    fn now(outside: &Outside) -> Option<Self> {
        let to = outside.on()?;
        Self::entered(outside).filter(|distant| distant.to == to)
    }
    /// Whether it is switched on or not.
    fn entered(outside: &Outside) -> Option<Self> {
        Some(Self { to: outside.place()?, name: outside.name(), sees: outside.sees(), notice: outside.notice()?, outside: outside.clone() })
    }
    /// The user may switch it off or change something while it answers. Then nothing more is sent.
    fn is_still_wanted(&self) -> bool {
        self.outside.on().as_ref() == Some(&self.to) && self.outside.name() == self.name && self.outside.notice().as_deref() == Some(&self.notice)
    }

    fn ask(&self, messages: &[Message], limit: u32, schema: &str, is_stopped: &dyn Fn() -> bool, tell: &mut dyn FnMut(&str)) -> Result<Answer> {
        // The last wall: whatever built these messages, a frame of the camera is never sent to a server.
        if messages.iter().flat_map(|message| &message.parts).any(|part| matches!(part, Part::Camera(_))) {
            return Err(Problem::new(ErrorCode::CameraStaysHere));
        }
        let has_picture = messages.iter().any(|message| message.parts.iter().any(|part| matches!(part, Part::Jpeg(_))));
        if has_picture && !self.sees {
            return Err(Problem::about(ErrorCode::OutsideNoPictures, &self.name));
        }
        let refused = |why: &'static str| Problem::about(ErrorCode::OutsideRefused, &self.to.host).because(why);
        let schema = Json::parse(schema.as_bytes()).map_err(|_| refused("the form is broken"))?;
        let to = Address { path: chat_path(&self.to.path), ..self.to.clone() };
        let (mut answer, mut tight, mut line, mut all, mut is_over) = (Answer::default(), Tight::default(), vec![], 0, false);
        self.outside.send(&to, Some(body(&self.name, messages, limit, schema)), SILENCE, is_stopped, &mut |piece| {
            all += piece.len();
            for byte in piece {
                if *byte != b'\n' {
                    line.push(*byte);
                    continue;
                }
                let whole = String::from_utf8(std::mem::take(&mut line)).map_err(|_| refused("no text"))?;
                let Some(event) = whole.strip_prefix("data:").map(str::trim) else { continue };
                if event == "[DONE]" {
                    is_over = true;
                    return Ok(false);
                }
                let mut new = Answer::default();
                let grew = chat::take(event, &mut new).map_err(|problem| refused("an event").because(problem.detail))?;
                answer.is_cut_off |= new.is_cut_off;
                if grew {
                    tight.add(&new.text, &mut answer.text);
                    tell(&answer.text);
                }
            }
            if line.len() > LONGEST_LINE || all > LONGEST_ANSWER { Err(refused("endless answer")) } else { Ok(true) }
        })?;
        if is_over { Ok(answer) } else { Err(Problem::about(ErrorCode::OutsideUnreachable, &self.to.host).because("ended too early")) }
    }
}

/// Asks the model that is entered something that means nothing, switched on or not. It tells whether the address, the key and
/// the name are right, and whether the server keeps to a form.
pub fn try_model(outside: &Outside, is_stopped: &dyn Fn() -> bool) -> Result<()> {
    let distant = Distant::entered(outside).ok_or(Problem::new(ErrorCode::OutsideBlocked))?;
    let schema = r#"{"type":"object","properties":{"say":{"type":"string"},"ok":{"type":"boolean"}},"required":["say","ok"],"additionalProperties":false}"#;
    let question = [Message::new(Speaker::User, "Answer with JSON: {\"say\":\"hello\",\"ok\":true}")];
    let answer = distant.ask(&question, 2000, schema, is_stopped, &mut |_| ())?;
    let json = Json::parse(answer.text.as_bytes()).ok();
    let fits = json.is_some_and(|json| json.get("say").and_then(Json::as_str).is_some() && json.get("ok").and_then(Json::as_bool).is_some());
    if fits { Ok(()) } else { Err(Problem::about(ErrorCode::BadReply, &distant.name)) }
}

/// People enter what their server calls its address: with `/v1`, without, or the whole one.
fn chat_path(path: &str) -> String {
    let path = path.trim_end_matches('/');
    match path {
        "" => "/v1/chat/completions".into(),
        _ if path.ends_with("/chat/completions") => path.into(),
        _ => format!("{path}/chat/completions"),
    }
}

/// Only what every such server knows. The names of the user, of Helios or of this computer are not in it.
fn body(name: &str, messages: &[Message], limit: u32, schema: Json) -> String {
    let object = chat::object;
    let form = object(vec![("name", Json::text("reply")), ("strict", Json::Bool(true)), ("schema", schema)]);
    object(vec![
        ("model", Json::text(name)),
        ("stream", Json::Bool(true)),
        ("max_completion_tokens", Json::Int(limit.into())),
        ("response_format", object(vec![("type", Json::text("json_schema")), ("json_schema", form)])),
        ("messages", Json::List(messages.iter().map(chat::said).collect())),
    ])
    .to_string()
}

/// Leaves out the space between the parts of JSON, which some servers write and which means nothing. So a reply can be read
/// along while it grows. What stands inside quotes is not touched.
#[derive(Default)]
struct Tight {
    in_quotes: bool,
    is_escaped: bool,
}

impl Tight {
    fn add(&mut self, new: &str, to: &mut String) {
        for sign in new.chars() {
            if self.in_quotes || !matches!(sign, ' ' | '\n' | '\r' | '\t') {
                to.push(sign);
            }
            match sign {
                _ if self.is_escaped => self.is_escaped = false,
                '\\' => self.is_escaped = self.in_quotes,
                '"' => self.in_quotes = !self.in_quotes,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::{Settings, StopReason};
    use helios_models::outside::Job;
    use helios_test::{FakeSecrets, ScriptedServer};
    use std::{path::PathBuf, time::Instant};

    struct Bench {
        server: ScriptedServer,
        engines: Engines,
        signal: StopSignal,
        folder: PathBuf,
    }
    impl Bench {
        /// Everything is entered, and nothing is switched on.
        fn new(name: &str, answers: &[&str]) -> Self {
            let folder = std::env::temp_dir().join(format!("ho-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            let server = ScriptedServer::new(answers);
            let cages = Arc::new(server.clone());
            let settings = Settings::open(&folder.join("settings.json"));
            let outside = Outside::new(Job::Model, cages.clone(), "/helios-connect".into(), settings, Arc::new(FakeSecrets::default()));
            outside.set_address("https://api.example.com/v1").unwrap();
            outside.set_name("some-model").unwrap();
            outside.set_key("made-up-key").unwrap();
            let keeper = Keeper::new(cages, "/engine".into(), folder.clone(), |_| Ok(16_384));
            keeper.choose(Some(crate::Model { name: "Holo".into(), weights: "/w".into(), vision: None, repairs: vec![] }));
            Self { server, engines: Engines::new(keeper, outside), signal: StopSignal::default(), folder }
        }
        fn outside(&self) -> &Outside {
            self.engines.outside.as_ref().unwrap()
        }
        fn switched_on(name: &str, answers: &[&str]) -> Self {
            let b = Self::new(name, answers);
            assert!(b.outside().agree(&b.outside().notice().unwrap()));
            b
        }
        fn ask(&self, parts: Vec<Part>, tell: &mut dyn FnMut(&str)) -> Result<Answer> {
            let form = Form { start: "{".into(), rules: "root ::= \"}\"\n".into(), schema: "{\"type\":\"object\"}".into() };
            self.engines.choose()?.ask(&[Message { speaker: Speaker::User, parts }], 100, &form, (&self.signal, self.signal.token()), tell)
        }
        fn hello(&self) -> Result<String> {
            self.ask(vec![Part::Text("hello".into())], &mut |_| ()).map(|answer| answer.text)
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            self.engines.keeper.end();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn off_by_default() {
        let b = Bench::new("off", &[&ScriptedServer::says("{}")]);
        b.server.here.answers.lock().unwrap().push_back("{}".into());
        assert_eq!((b.hello().as_deref(), b.server.count(), b.engines.answering_outside()), (Ok("{}"), 0, None));
        assert!(b.outside().agree(&b.outside().notice().unwrap()));
        assert_eq!((b.hello().as_deref(), b.server.count(), b.engines.answering_outside().as_deref()), (Ok("{}"), 1, Some("some-model")));
        assert_eq!(b.server.starts_here.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn asks_like_every_such_server_wants_it() {
        let b = Bench::switched_on("asks", &[&ScriptedServer::says("{ \"say\": \"a  b\\\" c\",\n \"ok\" : true }")]);
        let mut seen = String::new();
        let answer = b.ask(vec![Part::Text("18% of 2450?".into())], &mut |text| seen = text.into()).unwrap();
        assert_eq!((answer.text.as_str(), seen.as_str()), (r#"{"say":"a  b\" c","ok":true}"#, r#"{"say":"a  b\" c","ok":true}"#));
        let (head, body) = b.server.heard.lock().unwrap()[0].clone();
        assert!(head.contains("\"https://api.example.com/v1/chat/completions\"") && head.contains("made-up-key") && !body.contains("made-up-key"));
        let body = Json::parse(body.as_bytes()).unwrap();
        let Json::Object(members) = &body else { panic!() };
        let names: Vec<_> = members.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["model", "stream", "max_completion_tokens", "response_format", "messages"], "a strict server refuses what it does not know");
        assert!(body.to_string().contains(r#""json_schema":{"name":"reply","strict":true,"schema":{"type":"object"}}"#));
        for (path, whole) in
            [("", "/v1/chat/completions"), ("/", "/v1/chat/completions"), ("/v1/", "/v1/chat/completions"), ("/a/chat/completions", "/a/chat/completions")]
        {
            assert_eq!(chat_path(path), whole);
        }
    }

    /// The model here could answer, and the one outside could answer. Neither is asked in place of the other.
    #[test]
    fn no_fallback() {
        let b = Bench::switched_on("fallback", &["offline\n", "key\n", "limit\n", "ok\ndata: {\"error\":{}}\n\n", "ok\ndata: {\"choices\":[]}\n\n"]);
        b.server.here.answers.lock().unwrap().push_back("{}".into());
        use ErrorCode::*;
        for code in [OutsideUnreachable, OutsideKey, OutsideLimit, OutsideRefused, OutsideUnreachable] {
            let problem = b.hello().unwrap_err();
            assert_eq!((problem.code, problem.subject.as_deref()), (code, Some("api.example.com")));
        }
        let here = || b.server.starts_here.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!((b.server.count(), here()), (5, 0));
        b.outside().switch_off();
        b.engines.keeper.choose(None);
        b.server.answers.lock().unwrap().push_back(ScriptedServer::says("{}"));
        assert_eq!((b.hello().unwrap_err().code, b.server.count()), (NoModel, 5));
    }

    #[test]
    fn pictures_can_be_off() {
        let b = Bench::switched_on("pictures", &[&ScriptedServer::says("{}")]);
        let picture = || vec![Part::Jpeg(b"foo".to_vec()), Part::Text("what is this?".into())];
        let engine = b.engines.choose().unwrap();
        assert!(!engine.sees() && engine.cannot_see().code == ErrorCode::OutsideNoPictures);
        assert_eq!(b.ask(picture(), &mut |_| ()).unwrap_err().code, ErrorCode::OutsideNoPictures);
        assert_eq!(b.server.count(), 0, "not even the words went out");
        b.outside().set_sees(true).unwrap();
        assert!(b.outside().agree(&b.outside().notice().unwrap()));
        b.ask(picture(), &mut |_| ()).unwrap();
        assert!(b.server.heard.lock().unwrap()[0].1.contains("data:image/jpeg;base64,Zm9v"));
    }

    /// "Never upload frames": also a server that takes pictures, and also next to words that may go.
    #[test]
    fn a_camera_picture_never_leaves() {
        let b = Bench::switched_on("camera", &[&ScriptedServer::says("{}")]);
        b.outside().set_sees(true).unwrap();
        assert!(b.outside().agree(&b.outside().notice().unwrap()));
        let frame = vec![Part::Text("what is this?".into()), Part::Camera(b"foo".to_vec())];
        assert_eq!(b.ask(frame, &mut |_| ()).unwrap_err().code, ErrorCode::CameraStaysHere);
        assert_eq!(b.server.count(), 0, "not even the words went out");
    }

    #[test]
    fn stop_ends_it() {
        let b = Bench::switched_on("stop", &[]);
        let after = |act: Box<dyn Fn() + Send>| {
            let begin = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                let now = Instant::now();
                act();
                now
            });
            assert_eq!(b.hello().unwrap_err().code, ErrorCode::Stopped);
            let took = begin.join().unwrap().elapsed();
            assert!(took < Duration::from_millis(100), "{took:?}");
        };
        let (signal, outside) = (b.signal.clone(), b.outside().clone());
        after(Box::new(move || signal.trip(StopReason::Hotkey)));
        after(Box::new(move || outside.switch_off()));
        assert_eq!(b.server.count(), 2);
    }

    #[test]
    fn tries_a_connection_without_a_word_of_the_user() {
        let b = Bench::new("tries", &[&ScriptedServer::says("{\"say\":\"hello\",\"ok\":true}"), &ScriptedServer::says("Hello!"), "key\n"]);
        assert_eq!(try_model(b.outside(), &|| false), Ok(()));
        assert_eq!(try_model(b.outside(), &|| false).unwrap_err(), Problem::about(ErrorCode::BadReply, "some-model"));
        assert_eq!(try_model(b.outside(), &|| false).unwrap_err().code, ErrorCode::OutsideKey);
        assert!(b.outside().on().is_none(), "trying it does not switch it on");
    }
}
