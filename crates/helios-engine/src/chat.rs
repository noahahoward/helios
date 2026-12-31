//! What is said to a model, and how its answer arrives.
use helios_core::{ErrorCode, Json, Problem, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    System,
    User,
    Model,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    /// JPEG or PNG.
    Jpeg(Vec<u8>),
    /// A JPEG from the camera. It goes to a model on this computer only: whatever asks another server refuses the message.
    Camera(Vec<u8>),
    /// Sound, for a model that hears.
    Wav(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub speaker: Speaker,
    pub parts: Vec<Part>,
}

impl Message {
    pub fn new(speaker: Speaker, text: impl Into<String>) -> Self {
        Self { speaker, parts: vec![Part::Text(text.into())] }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Answer {
    pub text: String,
    /// The model was not finished when it reached the limit.
    pub is_cut_off: bool,
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let number = three.iter().fold(0u32, |sum, byte| sum << 8 | u32::from(*byte)) << (8 * (3 - three.len()));
        for place in 0..4 {
            let letter = LETTERS[(number >> (18 - 6 * place)) as usize & 63] as char;
            text.push(if place <= three.len() { letter } else { '=' });
        }
    }
    text
}

pub(crate) fn object(members: Vec<(&str, Json)>) -> Json {
    Json::Object(members.into_iter().map(|(key, value)| (key.into(), value)).collect())
}

/// A strict form for the reply. The engine lets the model write nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// How every reply begins.
    pub start: String,
    /// What may follow, beginning with `root`.
    pub rules: String,
    /// The same as a JSON schema, for models outside.
    pub schema: String,
}

/// How a model takes a form. Found out by trying, because it depends on how its chat template begins a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// The model writes the whole reply.
    Direct,
    /// The model wants to write a head of its own first. So the beginning is handed in as a message to go on with.
    Continued,
}

/// One message as every server that speaks like OpenAI's wants it.
pub(crate) fn said(message: &Message) -> Json {
    let part = |part: &Part| match part {
        Part::Text(text) => object(vec![("type", Json::text("text")), ("text", Json::text(text))]),
        Part::Jpeg(bytes) | Part::Camera(bytes) => {
            // Strict servers look whether it is what it says.
            let kind = if bytes.starts_with(b"\x89PNG") { "png" } else { "jpeg" };
            let address = Json::text(format!("data:image/{kind};base64,{}", base64(bytes)));
            object(vec![("type", Json::text("image_url")), ("image_url", object(vec![("url", address)]))])
        }
        Part::Wav(bytes) => {
            let sound = object(vec![("data", Json::text(base64(bytes))), ("format", Json::text("wav"))]);
            object(vec![("type", Json::text("input_audio")), ("input_audio", sound)])
        }
    };
    let role = match message.speaker {
        Speaker::System => "system",
        Speaker::User => "user",
        Speaker::Model => "assistant",
    };
    // Some templates take only plain text when there is no picture.
    let content = if let [Part::Text(text)] = &message.parts[..] { Json::text(text) } else { Json::List(message.parts.iter().map(part).collect()) };
    object(vec![("role", Json::text(role)), ("content", content)])
}

/// Tokens a model may think for before it has to answer.
const THOUGHT: u32 = 2048;

/// What every request says. The engine is started without thinking, so a request that wants it says so.
fn start(limit: u32, thinks: bool) -> Vec<(&'static str, Json)> {
    let mut members = vec![
        ("model", Json::text("main")),
        ("stream", Json::Bool(true)),
        ("cache_prompt", Json::Bool(true)),
        ("temperature", Json::Int(0)),
        ("max_tokens", Json::Int((limit + if thinks { THOUGHT } else { 0 }).into())),
        ("chat_template_kwargs", object(vec![("enable_thinking", Json::Bool(thinks))])),
    ];
    members.push(if thinks { ("reasoning_budget_tokens", Json::Int(THOUGHT.into())) } else { ("reasoning_effort", Json::text("none")) });
    members
}

/// A request for a model that thinks first. `limit` is for what it says after that. There is no form.
pub fn thinking(messages: &[Message], limit: u32, slot: Option<u8>) -> String {
    let mut members = start(limit, true);
    members.extend(slot.map(|slot| ("id_slot", Json::Int(slot.into()))));
    members.push(("messages", Json::List(messages.iter().map(said).collect())));
    object(members).to_string()
}

/// The request as the engine wants it. `slot` is the place in the engine, if it has more than one.
pub fn body(messages: &[Message], limit: u32, form: Option<(&Form, Way)>, slot: Option<u8>) -> String {
    let mut said: Vec<_> = messages.iter().map(self::said).collect();
    let mut members = start(limit, false);
    if let Some(slot) = slot {
        members.push(("id_slot", Json::Int(slot.into())));
    }
    if let Some((form, way)) = form {
        let rules = match way {
            Way::Direct => format!("root ::= {} rest\n{}", Json::text(&form.start), form.rules.replacen("root ::=", "rest ::=", 1)),
            Way::Continued => {
                said.push(self::said(&Message::new(Speaker::Model, &form.start)));
                members.push(("continue_final_message", Json::text("content")));
                members.push(("add_generation_prompt", Json::Bool(false)));
                form.rules.clone()
            }
        };
        members.push(("grammar", Json::text(rules)));
    }
    members.push(("messages", Json::List(said)));
    object(members).to_string()
}

/// A request whose whole reply has to follow these rules, beginning with `root`.
pub fn ruled(messages: &[Message], limit: u32, rules: &str) -> String {
    let mut members = start(limit, false);
    members.push(("grammar", Json::text(rules)));
    members.push(("messages", Json::List(messages.iter().map(said).collect())));
    object(members).to_string()
}

/// Adds one event to the answer. True if text was added.
pub fn take(event: &str, answer: &mut Answer) -> Result<bool> {
    let strange = || Problem::new(ErrorCode::EngineRefused).because("unknown event");
    let event = Json::parse(event.as_bytes()).map_err(|_| strange())?;
    if event.get("error").is_some() {
        return Err(Problem::new(ErrorCode::EngineRefused).because("error event"));
    }
    let Some(Json::List(choices)) = event.get("choices") else { return Err(strange()) };
    let Some(choice) = choices.first() else { return Ok(false) };
    answer.is_cut_off |= choice.get("finish_reason").and_then(Json::as_str) == Some("length");
    let text = choice.get("delta").and_then(|delta| delta.get("content")).and_then(Json::as_str).unwrap_or_default();
    answer.text += text;
    Ok(!text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_the_engine_reads() {
        for (bytes, text) in [(&b""[..], ""), (b"f", "Zg=="), (b"fo", "Zm8="), (b"foo", "Zm9v"), (b"foobar", "Zm9vYmFy"), (&[255, 254, 253, 0], "//79AA==")] {
            assert_eq!(base64(bytes), text);
        }
        let picture = Message { speaker: Speaker::User, parts: vec![Part::Text("what \"is\" this?".into()), Part::Jpeg(b"foo".to_vec())] };
        let body = body(&[Message::new(Speaker::System, "Be brief."), picture], 50, None, None);
        assert!(!body.contains("id_slot"));
        let json = Json::parse(body.as_bytes()).unwrap();
        assert_eq!(json.get("max_tokens").and_then(Json::as_int), Some(50));
        assert!(body.contains(r#"{"role":"system","content":"Be brief."}"#), "{body}");
        assert!(body.contains(r#"what \"is\" this?"#) && body.contains("data:image/jpeg;base64,Zm9v"));
        let png = said(&Message { speaker: Speaker::User, parts: vec![Part::Jpeg(b"\x89PNG".to_vec())] }).to_string();
        assert!(png.contains("data:image/png;base64,"), "{png}");
    }

    #[test]
    fn a_form_is_sent_in_the_way_the_model_takes_it() {
        let form = Form { start: "{\"say\":\"".into(), rules: "root ::= char\nchar ::= [a-z]\n".into(), schema: String::new() };
        let sent = |way| Json::parse(body(&[Message::new(Speaker::User, "hi")], 9, Some((&form, way)), Some(1)).as_bytes()).unwrap();
        let text = |json: &Json, key: &str| json.get(key).and_then(Json::as_str).map(String::from);
        let count = |json: &Json| if let Some(Json::List(messages)) = json.get("messages") { messages.len() } else { 0 };
        let direct = sent(Way::Direct);
        assert_eq!(direct.get("id_slot").and_then(Json::as_int), Some(1));
        assert_eq!(text(&direct, "grammar").as_deref(), Some("root ::= \"{\\\"say\\\":\\\"\" rest\nrest ::= char\nchar ::= [a-z]\n"));
        assert_eq!((count(&direct), text(&direct, "continue_final_message")), (1, None));
        let continued = sent(Way::Continued);
        assert_eq!((text(&continued, "grammar"), count(&continued)), (Some(form.rules.clone()), 2));
        assert_eq!(text(&continued, "continue_final_message").as_deref(), Some("content"));
    }

    #[test]
    fn reads_the_answer_as_it_comes() {
        let mut answer = Answer::default();
        let mut add = |event: &str| take(event, &mut answer);
        assert_eq!(add(r#"{"choices":[{"delta":{"role":"assistant","content":null}}]}"#), Ok(false));
        assert_eq!(add(r#"{"choices":[{"delta":{"content":"It is "}}]}"#), Ok(true));
        assert_eq!(add(r#"{"choices":[{"delta":{"content":"441"},"finish_reason":"length"}]}"#), Ok(true));
        assert_eq!(add(r#"{"choices":[],"usage":{}}"#), Ok(false));
        assert!(add(r#"{"error":{"message":"x"}}"#).is_err() && add("nonsense").is_err());
        assert_eq!(answer, Answer { text: "It is 441".into(), is_cut_off: true });
    }
}
