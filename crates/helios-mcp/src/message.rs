//! The messages of MCP: JSON-RPC 2.0, one on each line.
use crate::{Content, Tool};
use helios_core::Json;
use std::io::{self, BufRead};

/// The newest first.
pub const VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];
/// The longest line, either way.
pub const MOST_BYTES: usize = 4_000_000;
const MOST_SENTENCE: usize = 2000;

const PARSE: i64 = -32700;
const INVALID: i64 = -32600;
const NO_METHOD: i64 = -32601;
const PARAMS: i64 = -32602;
pub(crate) const INTERNAL: i64 = -32000;

pub(crate) enum Line {
    Whole(Vec<u8>),
    TooLong,
}

/// Lines that are never held longer than `MOST_BYTES`. A read that times out loses nothing: call `next` again.
pub(crate) struct Lines<R> {
    from: R,
    held: Vec<u8>,
    is_skipping: bool,
}

impl<R: BufRead> Lines<R> {
    pub(crate) fn new(from: R) -> Self {
        Self { from, held: vec![], is_skipping: false }
    }

    /// None at the end. What has no newline by then is dropped.
    pub(crate) fn next(&mut self) -> io::Result<Option<Line>> {
        loop {
            let buffer = match self.from.fill_buf() {
                Err(problem) if problem.kind() == io::ErrorKind::Interrupted => continue,
                other => other?,
            };
            if buffer.is_empty() {
                return Ok(None);
            }
            let newline = buffer.iter().position(|byte| *byte == b'\n');
            let part = newline.unwrap_or(buffer.len());
            let was_skipping = self.is_skipping;
            let is_too_long = !was_skipping && self.held.len() + part > MOST_BYTES;
            if is_too_long {
                self.held = vec![];
            } else if !was_skipping {
                self.held.extend_from_slice(&buffer[..part]);
            }
            self.from.consume(part + usize::from(newline.is_some()));
            self.is_skipping = (was_skipping || is_too_long) && newline.is_none();
            if is_too_long {
                return Ok(Some(Line::TooLong));
            }
            if !was_skipping && newline.is_some() {
                return Ok(Some(Line::Whole(std::mem::take(&mut self.held))));
            }
        }
    }
}

pub(crate) enum Message {
    Request {
        id: Json,
        method: String,
        params: Json,
    },
    Notification {
        method: String,
        params: Json,
    },
    /// Helios asks nothing, so there is nothing to do with one.
    Response,
    /// With the reply that says what is wrong.
    Bad(Json),
    Empty,
}

pub(crate) fn read(line: &[u8]) -> Message {
    if line.trim_ascii().is_empty() {
        return Message::Empty;
    }
    let Ok(json) = Json::parse(line) else { return Message::Bad(error(Json::Null, PARSE, "That is not JSON.")) };
    let id = json.get("id").filter(|id| matches!(id, Json::Int(_) | Json::Text(_))).cloned();
    let bad = |id: &Option<Json>| Message::Bad(error(id.clone().unwrap_or(Json::Null), INVALID, "That is not a request of JSON-RPC 2.0."));
    if json.get("jsonrpc").and_then(Json::as_str) != Some("2.0") {
        return bad(&id);
    }
    let Some(method) = json.get("method") else {
        return if json.get("result").is_some() || json.get("error").is_some() { Message::Response } else { bad(&id) };
    };
    let Some(method) = method.as_str().map(String::from) else { return bad(&id) };
    let params = json.get("params").cloned().unwrap_or(Json::Object(vec![]));
    match (json.get("id"), id) {
        (None, _) => Message::Notification { method, params },
        (Some(_), Some(id)) => Message::Request { id, method, params },
        (Some(_), None) => bad(&None),
    }
}

pub(crate) fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(members.map(|(name, value)| (name.to_string(), value)).into())
}

pub(crate) fn notification(method: &str, params: Json) -> Json {
    object([("jsonrpc", Json::text("2.0")), ("method", Json::text(method)), ("params", params)])
}

fn result(id: Json, result: Json) -> Json {
    object([("jsonrpc", Json::text("2.0")), ("id", id), ("result", result)])
}

pub(crate) fn error(id: Json, code: i64, message: &str) -> Json {
    let error = object([("code", Json::Int(code)), ("message", Json::text(message))]);
    object([("jsonrpc", Json::text("2.0")), ("id", id), ("error", error)])
}

pub(crate) fn too_long() -> Json {
    error(Json::Null, INVALID, "A message may not be larger than 4 MB.")
}

/// Every request but `tools/call`.
pub(crate) fn answer(id: Json, method: &str, params: &Json, tools: &[Tool]) -> Json {
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Json::as_str);
            let version = VERSIONS.iter().find(|version| Some(**version) == asked).unwrap_or(&VERSIONS[0]);
            let server = object([("name", Json::text("helios")), ("version", Json::text(env!("CARGO_PKG_VERSION")))]);
            result(
                id,
                object([
                    ("protocolVersion", Json::text(*version)),
                    ("capabilities", object([("tools", object([]))])),
                    ("serverInfo", server),
                    ("instructions", Json::text("Helios uses the apps of this Mac. The user decides whether you may, and can stop you at any time.")),
                ]),
            )
        }
        "ping" => result(id, object([])),
        "tools/list" => {
            let listed = tools.iter().map(|tool| {
                object([
                    ("name", Json::text(tool.name)),
                    ("description", Json::text(tool.description)),
                    ("inputSchema", tool.input_schema.clone()),
                    ("annotations", object([("readOnlyHint", Json::Bool(tool.reads_only))])),
                ])
            });
            result(id, object([("tools", Json::List(listed.collect()))]))
        }
        _ => error(id, NO_METHOD, "Helios does not know that method."),
    }
}

/// The tool and the arguments of a `tools/call`, or the reply that says what is wrong.
pub(crate) fn called<'a>(id: &Json, params: &Json, tools: &'a [Tool]) -> Result<(&'a Tool, Json), Json> {
    let wrong = |why| error(id.clone(), PARAMS, why);
    let name = params.get("name").and_then(Json::as_str).ok_or_else(|| wrong("A call needs the name of a tool."))?;
    let tool = tools.iter().find(|tool| tool.name == name).ok_or_else(|| wrong("Helios has no tool of that name."))?;
    match params.get("arguments") {
        None => Ok((tool, object([]))),
        Some(arguments @ Json::Object(_)) => Ok((tool, arguments.clone())),
        Some(_) => Err(wrong("The arguments have to be an object.")),
    }
}

/// The reply to a `tools/call`. A problem is a result too, so that the model reads the sentence.
pub(crate) fn outcome(id: Json, done: Result<Vec<Content>, String>) -> Json {
    let text = |text: String| object([("type", Json::text("text")), ("text", Json::Text(text))]);
    let picture = |bytes: &[u8], kind: &str| object([("type", Json::text("image")), ("data", Json::Text(base64(bytes))), ("mimeType", Json::text(kind))]);
    let is_error = done.is_err();
    let content = match done {
        Ok(content) => content
            .into_iter()
            .map(|content| match content {
                Content::Text(words) => text(words),
                Content::Png(bytes) => picture(&bytes, "image/png"),
                Content::Jpeg(bytes) => picture(&bytes, "image/jpeg"),
            })
            .collect(),
        // It is a sentence. A longer one is cut, so that the reply is never too large to arrive.
        Err(problem) => vec![text(problem.chars().take(MOST_SENTENCE).collect())],
    };
    let reply = result(id.clone(), object([("content", Json::List(content)), ("isError", Json::Bool(is_error))]));
    // An error is short, so this ends.
    if !is_error && reply.to_string().len() > MOST_BYTES { outcome(id, Err("The answer was too large to send.".into())) } else { reply }
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let all = part.iter().enumerate().fold(0u32, |all, (i, byte)| all | u32::from(*byte) << (16 - 8 * i));
        for i in 0..4 {
            text.push(if i <= part.len() { SIGNS[(all >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn pictures_are_written_as_the_standard_says() {
        for (bytes, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }

    #[test]
    fn a_line_that_is_too_long_is_dropped_and_the_next_one_is_read() {
        let input = [vec![b'a'; MOST_BYTES + 10], b"\nnext\n".to_vec(), vec![b'b'; MOST_BYTES], b"\nhalf".to_vec()].concat();
        let mut lines = Lines::new(BufReader::new(&input[..]));
        assert!(matches!(lines.next(), Ok(Some(Line::TooLong))));
        assert!(matches!(lines.next(), Ok(Some(Line::Whole(line))) if line == b"next"));
        assert!(matches!(lines.next(), Ok(Some(Line::Whole(line))) if line.len() == MOST_BYTES));
        assert!(matches!(lines.next(), Ok(None)));
    }

    #[test]
    fn what_is_wrong_is_answered_as_the_standard_says() {
        let code = |line: &str| match read(line.as_bytes()) {
            Message::Bad(reply) => reply.get("error").and_then(|e| e.get("code")).and_then(Json::as_int),
            _ => None,
        };
        assert_eq!(code("{broken"), Some(PARSE));
        assert_eq!(code("[]"), Some(INVALID), "batches are gone");
        assert_eq!(code(r#"{"id":1,"method":"ping"}"#), Some(INVALID));
        assert_eq!(code(r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#), Some(INVALID));
        assert_eq!(code(r#"{"jsonrpc":"2.0","id":1}"#), Some(INVALID));
        assert!(matches!(read(br#"{"jsonrpc":"2.0","method":"notifications/whatever"}"#), Message::Notification { .. }));
        assert!(matches!(read(br#"{"jsonrpc":"2.0","id":1,"result":{}}"#), Message::Response));
        let unknown = answer(Json::Int(1), "resources/list", &object([]), &[]);
        assert_eq!(unknown.get("error").and_then(|e| e.get("code")), Some(&Json::Int(NO_METHOD)));
    }

    #[test]
    fn the_version_asked_for_or_the_newest() {
        for (asked, given) in [("2025-06-18", "2025-06-18"), ("2025-11-25", "2025-11-25"), ("2030-01-01", "2025-11-25")] {
            let reply = answer(Json::Int(1), "initialize", &object([("protocolVersion", Json::text(asked))]), &[]);
            assert_eq!(reply.get("result").and_then(|r| r.get("protocolVersion")).and_then(Json::as_str), Some(given));
        }
    }

    #[test]
    fn a_picture_too_large_to_send_is_a_problem() {
        let reply = outcome(Json::Int(1), Ok(vec![Content::Png(vec![0; MOST_BYTES])]));
        assert_eq!(reply.get("result").and_then(|r| r.get("isError")), Some(&Json::Bool(true)));
        assert!(reply.to_string().len() < 1000);
        assert!(outcome(Json::Int(1), Err("x".repeat(MOST_BYTES))).to_string().len() < 3000);
    }
}
