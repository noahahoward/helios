//! A model outside, if the user has connected one under Advanced: any server that speaks like OpenAI's. And the choice between
//! it and the model on this computer. That choice is made once for every question and is the user's alone: if the chosen one
//! fails, the other one is not asked. There is one exception. A server of the user's own that cannot be reached is stood in for
//! by the model on this computer. It never goes the other way.
use crate::{
    Keeper, State,
    chat::{self, Answer, Form, Message, Part, Speaker},
};
use helios_core::{Address, ErrorCode, Json, Problem, Result, StopSignal, StopToken};
use helios_models::Outside;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// So long a server of the user's own that could not be reached is not tried again.
const AWAY: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 30_000 });
/// How long the server may be silent. A small one at home reads a long request for a while.
const SILENCE: Duration = Duration::from_secs(300);
/// The same for a server of the user's own while a model here could do it. Whoever depends on Helios must not sit before a dead one for minutes.
const OWN_SILENCE: Duration = Duration::from_millis(if cfg!(test) { 150 } else { 20_000 });
/// Bytes of one line and of a whole answer. An honest one has a hundredth of it.
const LONGEST_LINE: usize = 4_000_000;
const LONGEST_ANSWER: usize = 64_000_000;

/// The models Helios can ask.
#[derive(Clone)]
pub struct Engines {
    pub keeper: Keeper,
    pub outside: Option<Outside>,
    answering: Arc<Mutex<Option<String>>>,
    own: Arc<Mutex<Own>>,
}

/// How it stands with a server of the user's own.
#[derive(Default)]
struct Own {
    /// Which one could not be reached, and when.
    gone: Option<(String, Instant)>,
    /// The user has heard that the model here stands in for it.
    is_told: bool,
    /// How many answers have come from it.
    replies: u64,
    /// So long it is left alone, if a test wants another time than `AWAY`.
    away: Option<Duration>,
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl From<Keeper> for Engines {
    fn from(keeper: Keeper) -> Self {
        Self { keeper, outside: None, answering: Arc::default(), own: Arc::default() }
    }
}

impl Engines {
    pub fn new(keeper: Keeper, outside: Outside) -> Self {
        Self { outside: Some(outside), ..keeper.into() }
    }

    /// Who answers this question, from its beginning to its end.
    pub fn choose(&self) -> Result<Engine> {
        let is_here = self.keeper.model().is_some();
        // Without a model here there is nothing to wait with, and the server is tried.
        let mut distant = self.outside.as_ref().and_then(Distant::now).filter(|distant| !(is_here && self.is_gone(distant, self.away())));
        *lock(&self.answering) = distant.as_ref().map(|distant| distant.name.clone());
        match distant.take() {
            Some(mut distant) => {
                distant.own = distant.works.then(|| self.own.clone());
                if distant.works && is_here {
                    distant.patience = OWN_SILENCE;
                }
                Ok(Engine::Outside(distant))
            }
            None => self.here(),
        }
    }

    fn away(&self) -> Duration {
        lock(&self.own).away.unwrap_or(AWAY)
    }

    /// For tests, which do not wait half a minute.
    #[doc(hidden)]
    pub fn stay_away(&self, long: Duration) {
        lock(&self.own).away = Some(long);
    }

    /// The model on this computer, whatever is entered under Advanced.
    pub fn here(&self) -> Result<Engine> {
        *lock(&self.answering) = None;
        if self.keeper.model().is_some() { Ok(Engine::Here(self.keeper.clone())) } else { Err(Problem::new(ErrorCode::NoModel)) }
    }

    /// It could not be reached, and that is less than this long ago.
    fn is_gone(&self, distant: &Distant, long: Duration) -> bool {
        distant.works && lock(&self.own).gone.as_ref().is_some_and(|(who, when)| *who == distant.recipient() && when.elapsed() < long)
    }

    /// The user's own server is switched on and could not be reached when it was asked last, and a model here can do it.
    pub fn stands_in(&self) -> bool {
        let entered = self.outside.as_ref().and_then(Distant::now);
        self.keeper.model().is_some() && entered.is_some_and(|distant| self.is_gone(&distant, Duration::MAX))
    }

    /// True once for each time that the server is gone: then the user is to hear that the model here stands in.
    pub fn tells_stand_in(&self) -> bool {
        self.stands_in() && !std::mem::replace(&mut lock(&self.own).is_told, true)
    }

    /// How many answers have come from a server of the user's own.
    pub fn replies(&self) -> u64 {
        lock(&self.own).replies
    }

    /// The name of the outside model that has the last question. None if it stayed on this computer.
    pub fn answering_outside(&self) -> Option<String> {
        lock(&self.answering).clone()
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

    /// Whether this one may see the screen and work in apps: the model here, and a server only if the user says that it is their
    /// own.
    pub fn works(&self) -> bool {
        match self {
            Self::Here(_) => true,
            Self::Outside(distant) => distant.works,
        }
    }

    /// Who gets the question if it leaves this computer: the whole address, the model there, and what the user has agreed to.
    /// Whoever differs in any of it is somebody else.
    pub fn recipient(&self) -> Option<String> {
        if let Self::Outside(distant) = self { Some(distant.recipient()) } else { None }
    }

    pub fn ask(&self, messages: &[Message], limit: u32, form: &Form, stop: (&StopSignal, StopToken), tell: &mut dyn FnMut(&str)) -> Result<Answer> {
        let patience = if let Self::Outside(distant) = self { distant.patience } else { SILENCE };
        self.ask_within(patience, messages, limit, form, stop, tell)
    }

    /// The same, but a server outside may be silent no longer than `quiet`.
    pub fn ask_within(
        &self,
        quiet: Duration,
        messages: &[Message],
        limit: u32,
        form: &Form,
        stop: (&StopSignal, StopToken),
        tell: &mut dyn FnMut(&str),
    ) -> Result<Answer> {
        match self {
            Self::Here(keeper) => keeper.ask(messages, limit, Some(form), stop, tell),
            Self::Outside(distant) => {
                let is_stopped = || stop.0.is_tripped(stop.1) || !distant.is_still_wanted();
                let answer = distant.ask(quiet, messages, limit, &form.schema, &is_stopped, tell);
                if let Some(own) = &distant.own {
                    let mut own = lock(own);
                    match &answer {
                        Ok(_) => (own.gone, own.is_told, own.replies) = (None, false, own.replies + 1),
                        // Who was given only a short while for one small thing may just be busy.
                        Err(problem) if problem.code == ErrorCode::OutsideUnreachable && quiet >= distant.patience => {
                            let who = distant.recipient();
                            // Another one than before is news to the user again.
                            own.is_told &= own.gone.as_ref().is_some_and(|(before, _)| *before == who);
                            own.gone = Some((who, Instant::now()));
                        }
                        Err(_) => {}
                    }
                }
                answer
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
    works: bool,
    notice: String,
    /// Where it is noted whether a server of the user's own answers.
    own: Option<Arc<Mutex<Own>>>,
    /// How long it may be silent.
    patience: Duration,
}

impl Distant {
    fn now(outside: &Outside) -> Option<Self> {
        let to = outside.on()?;
        Self::entered(outside).filter(|distant| distant.to == to)
    }
    /// Whether it is switched on or not.
    fn entered(outside: &Outside) -> Option<Self> {
        Some(Self {
            to: outside.place()?,
            name: outside.name(),
            sees: outside.sees(),
            works: outside.works(),
            patience: SILENCE,
            notice: outside.notice()?,
            outside: outside.clone(),
            own: None,
        })
    }
    fn recipient(&self) -> String {
        format!("{}\n{}\n{}", self.to, self.name, self.notice)
    }
    /// The user may switch it off or change something while it answers. Then nothing more is sent.
    fn is_still_wanted(&self) -> bool {
        self.outside.on().as_ref() == Some(&self.to) && self.outside.name() == self.name && self.outside.notice().as_deref() == Some(&self.notice)
    }

    fn ask(
        &self,
        quiet: Duration,
        messages: &[Message],
        limit: u32,
        schema: &str,
        is_stopped: &dyn Fn() -> bool,
        tell: &mut dyn FnMut(&str),
    ) -> Result<Answer> {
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
        self.outside.send(&to, Some(body(&self.name, messages, limit, schema, self.works)), quiet, is_stopped, &mut |piece| {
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
    let answer = distant.ask(SILENCE, &question, 2000, schema, is_stopped, &mut |_| ())?;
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

/// Only what every such server knows. The names of the user, of Helios or of this computer are not in it. A server of the
/// user's own is also asked not to think aloud first and not to vary, in the two words llama.cpp and vLLM know.
fn body(name: &str, messages: &[Message], limit: u32, schema: Json, is_own: bool) -> String {
    let object = chat::object;
    let form = object(vec![("name", Json::text("reply")), ("strict", Json::Bool(true)), ("schema", schema)]);
    let mut members = vec![
        ("model", Json::text(name)),
        ("stream", Json::Bool(true)),
        ("max_completion_tokens", Json::Int(limit.into())),
        ("response_format", object(vec![("type", Json::text("json_schema")), ("json_schema", form)])),
        ("messages", Json::List(messages.iter().map(chat::said).collect())),
    ];
    if is_own {
        members.push(("temperature", Json::Int(0)));
        members.push(("chat_template_kwargs", object(vec![("enable_thinking", Json::Bool(false))])));
    }
    object(members).to_string()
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
            keeper.choose(Some(crate::Model { name: "Holo".into(), weights: "/w".into(), vision: None, drafter: None, repairs: vec![] }));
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

    impl Bench {
        /// The user says that the server is their own, reads what is sent then, and agrees.
        fn own(name: &str, answers: &[&str]) -> Self {
            let b = Self::new(name, answers);
            b.outside().set_works(true).unwrap();
            assert!(b.outside().agree(&b.outside().notice().unwrap()));
            b
        }
    }

    #[test]
    fn only_a_server_of_ones_own_may_work_in_apps() {
        let b = Bench::switched_on("works", &[]);
        let plain = b.outside().notice().unwrap();
        assert!(!b.engines.choose().unwrap().works());
        b.outside().set_works(true).unwrap();
        assert!(b.outside().on().is_none(), "it says something else now, so nobody has said yes");
        let own = b.outside().notice().unwrap();
        assert!(own.starts_with(plain.trim_end_matches("Pictures stay here.")) && own.contains("your own"), "{own}");
        assert!(own.contains("Pictures stay here.") && !own.contains("pictures of your screen") && !own.contains("film"), "{own}");
        b.outside().set_sees(true).unwrap();
        let pictures = b.outside().notice().unwrap();
        assert!(pictures.contains("pictures of your screen") && pictures.contains("frames of films"), "{pictures}");
        assert!(b.outside().agree(&b.outside().notice().unwrap()));
        assert!(b.engines.choose().unwrap().works());
        b.outside().switch_off();
        assert!(b.engines.choose().unwrap().works(), "the model here may, as ever");
    }

    #[test]
    fn a_server_of_ones_own_is_asked_to_answer_at_once_and_waited_for_briefly() {
        let b = Bench::own("own-body", &[&ScriptedServer::says("{}")]);
        b.hello().unwrap();
        let (head, body) = b.server.heard.lock().unwrap()[0].clone();
        assert!(body.contains(r#""temperature":0"#) && body.contains(r#""chat_template_kwargs":{"enable_thinking":false}"#), "{body}");
        assert_eq!(Json::parse(head.as_bytes()).unwrap().get("connect").and_then(Json::as_int), Some(3), "{head}");
        let b = Bench::switched_on("plain-head", &[&ScriptedServer::says("{}")]);
        b.hello().unwrap();
        assert!(!b.server.heard.lock().unwrap()[0].0.contains("connect"), "a plain server is waited for as before");
    }

    #[test]
    fn the_camera_stays_here_also_with_a_server_of_ones_own() {
        let b = Bench::own("own-camera", &[&ScriptedServer::says("{}")]);
        b.outside().set_sees(true).unwrap();
        assert!(b.outside().agree(&b.outside().notice().unwrap()));
        let frame = vec![Part::Camera(b"foo".to_vec())];
        assert_eq!(b.ask(frame, &mut |_| ()).unwrap_err().code, ErrorCode::CameraStaysHere);
        assert_eq!(b.server.count(), 0);
    }

    #[test]
    fn a_server_of_ones_own_that_is_gone_is_left_alone_for_a_while() {
        let b = Bench::own("own-gone", &["offline\n", &ScriptedServer::says("{}")]);
        b.server.here.answers.lock().unwrap().push_back("{}".into());
        assert_eq!(b.hello().unwrap_err().code, ErrorCode::OutsideUnreachable);
        assert!(b.engines.stands_in() && b.engines.tells_stand_in() && !b.engines.tells_stand_in(), "once");
        b.hello().unwrap();
        assert_eq!((b.server.count(), b.engines.answering_outside()), (1, None), "the model here, and the server is not tried");
        std::thread::sleep(AWAY);
        b.hello().unwrap();
        assert_eq!((b.server.count(), b.engines.replies(), b.engines.stands_in()), (2, 1, false), "and then again");
    }

    #[test]
    fn another_address_is_tried_at_once_and_without_a_model_here_the_server_is() {
        let b = Bench::own("own-address", &["offline\n", &ScriptedServer::says("{}"), "offline\n", "offline\n"]);
        assert!(b.hello().is_err());
        b.outside().set_address("https://other.example.com/v1").unwrap();
        assert!(b.outside().agree(&b.outside().notice().unwrap()));
        b.hello().unwrap();
        assert_eq!(b.server.count(), 2);
        b.engines.keeper.choose(None);
        for _ in 0..2 {
            assert_eq!(b.hello().unwrap_err().code, ErrorCode::OutsideUnreachable);
        }
        assert_eq!((b.server.count(), b.engines.stands_in()), (4, false));
    }

    /// Another server that is gone is news again. A short wait for one small thing says nothing about the server.
    #[test]
    fn tells_of_each_server_that_is_gone_and_of_none_that_was_only_slow() {
        let b = Bench::own("own-news", &["offline\n", "offline\n"]);
        assert!(b.hello().is_err() && b.engines.tells_stand_in());
        b.outside().set_address("https://other.example.com/v1").unwrap();
        assert!(b.outside().agree(&b.outside().notice().unwrap()));
        assert!(b.hello().is_err() && b.engines.tells_stand_in(), "the new one");
        let b = Bench::own("own-slow", &[]);
        let form = Form { start: "{".into(), rules: String::new(), schema: "{\"type\":\"object\"}".into() };
        let (engine, stop) = (b.engines.choose().unwrap(), (&b.signal, b.signal.token()));
        let slow = engine.ask_within(Duration::from_millis(30), &[Message::new(Speaker::User, "x")], 10, &form, stop, &mut |_| ());
        assert_eq!((slow.unwrap_err().code, b.engines.stands_in()), (ErrorCode::OutsideUnreachable, false));
    }

    /// It takes the question and says nothing, like a machine that has hung itself up.
    #[test]
    fn a_server_of_ones_own_that_says_nothing_is_given_up_on_soon() {
        let b = Bench::own("own-silent", &[]);
        let began = Instant::now();
        assert_eq!(b.hello().unwrap_err().code, ErrorCode::OutsideUnreachable);
        assert!(began.elapsed() < Duration::from_secs(5) && b.engines.stands_in());
        // With nobody here who could do it, waiting is better than nothing.
        b.engines.keeper.choose(None);
        let Engine::Outside(distant) = b.engines.choose().unwrap() else { panic!() };
        assert_eq!(distant.patience, SILENCE);
    }

    #[test]
    fn a_plain_outside_model_is_never_stood_in_for() {
        let b = Bench::switched_on("plain-gone", &["offline\n", "offline\n"]);
        for _ in 0..2 {
            assert_eq!(b.hello().unwrap_err().code, ErrorCode::OutsideUnreachable);
            assert!(!b.engines.stands_in() && !b.engines.tells_stand_in());
        }
        assert_eq!((b.server.count(), b.server.starts_here.load(std::sync::atomic::Ordering::SeqCst)), (2, 0));
    }

    #[test]
    fn tries_a_server_of_ones_own_the_way_it_will_ask_it() {
        let b = Bench::new("tries-own", &[&ScriptedServer::says("{\"say\":\"hello\",\"ok\":true}")]);
        b.outside().set_works(true).unwrap();
        assert_eq!(try_model(b.outside(), &|| false), Ok(()));
        assert!(b.server.heard.lock().unwrap()[0].1.contains("enable_thinking"));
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
