//! JSON that keeps the order of its members, because the order of a schema's properties is the order a model writes them in.
//!
//! The parser is strict: it takes what the JSON standard allows and nothing else, and refuses an object that names a member
//! twice. It never repairs anything, because its input is what a model or an engine wrote.
use std::{collections::HashSet, fmt};

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseProblem {
    pub offset: usize,
}

const DEPTH_LIMIT: usize = 64;

impl Json {
    pub fn parse(bytes: &[u8]) -> Result<Json, ParseProblem> {
        let mut parser = Parser { bytes, at: 0 };
        let value = parser.value(0)?;
        parser.skip_space();
        if parser.at == bytes.len() { Ok(value) } else { Err(parser.problem()) }
    }

    pub fn text(value: impl Into<String>) -> Json {
        Json::Text(value.into())
    }

    /// The member with that name. None for anything that is not an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members.iter().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Json::Text(text) = self { Some(text) } else { None }
    }

    pub fn as_list(&self) -> Option<&[Json]> {
        if let Json::List(items) = self { Some(items) } else { None }
    }
    pub fn as_int(&self) -> Option<i64> {
        if let Json::Int(value) = self { Some(*value) } else { None }
    }

    pub fn as_bool(&self) -> Option<bool> {
        if let Json::Bool(value) = self { Some(*value) } else { None }
    }
}

/// Compact JSON.
impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(value) => write!(f, "{value}"),
            Json::Int(value) => write!(f, "{value}"),
            Json::Double(value) if value.is_finite() => write!(f, "{value:?}"),
            Json::Double(_) => f.write_str("null"),
            Json::Text(value) => quote(value, f),
            Json::List(items) => {
                f.write_str("[")?;
                for (i, item) in items.iter().enumerate() {
                    write!(f, "{}{item}", if i > 0 { "," } else { "" })?;
                }
                f.write_str("]")
            }
            Json::Object(members) => {
                f.write_str("{")?;
                for (i, (key, value)) in members.iter().enumerate() {
                    f.write_str(if i > 0 { "," } else { "" })?;
                    quote(key, f)?;
                    write!(f, ":{value}")?;
                }
                f.write_str("}")
            }
        }
    }
}

fn quote(value: &str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("\"")?;
    for c in value.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\r' => f.write_str("\\r")?,
            '\t' => f.write_str("\\t")?,
            c if (c as u32) < 0x20 => write!(f, "\\u{:04x}", c as u32)?,
            c => write!(f, "{c}")?,
        }
    }
    f.write_str("\"")
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

type Parsed<T> = Result<T, ParseProblem>;

impl Parser<'_> {
    fn problem(&self) -> ParseProblem {
        ParseProblem { offset: self.at }
    }

    fn next(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn skip_space(&mut self) {
        while matches!(self.next(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        let found = self.next() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn need(&mut self, byte: u8) -> Parsed<()> {
        if self.take(byte) { Ok(()) } else { Err(self.problem()) }
    }

    fn word(&mut self, word: &str, value: Json) -> Parsed<Json> {
        if !self.bytes[self.at..].starts_with(word.as_bytes()) {
            return Err(self.problem());
        }
        self.at += word.len();
        Ok(value)
    }

    fn value(&mut self, depth: usize) -> Parsed<Json> {
        self.skip_space();
        match self.next() {
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.list(depth + 1),
            Some(b'"') => Ok(Json::Text(self.string()?)),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'n') => self.word("null", Json::Null),
            _ => self.number(),
        }
    }

    fn object(&mut self, depth: usize) -> Parsed<Json> {
        if depth > DEPTH_LIMIT {
            return Err(self.problem());
        }
        self.at += 1;
        let (mut members, mut names) = (vec![], HashSet::new());
        self.skip_space();
        if self.take(b'}') {
            return Ok(Json::Object(members));
        }
        loop {
            self.skip_space();
            if self.next() != Some(b'"') {
                return Err(self.problem());
            }
            let key = self.string()?;
            if !names.insert(key.clone()) {
                return Err(self.problem());
            }
            self.skip_space();
            self.need(b':')?;
            members.push((key, self.value(depth)?));
            self.skip_space();
            if !self.take(b',') {
                self.need(b'}')?;
                return Ok(Json::Object(members));
            }
        }
    }

    fn list(&mut self, depth: usize) -> Parsed<Json> {
        if depth > DEPTH_LIMIT {
            return Err(self.problem());
        }
        self.at += 1;
        let mut items = vec![];
        self.skip_space();
        if self.take(b']') {
            return Ok(Json::List(items));
        }
        loop {
            items.push(self.value(depth)?);
            self.skip_space();
            if !self.take(b',') {
                self.need(b']')?;
                return Ok(Json::List(items));
            }
        }
    }

    fn string(&mut self) -> Parsed<String> {
        self.at += 1;
        let mut text = vec![];
        while let Some(byte) = self.next() {
            self.at += 1;
            match byte {
                b'"' => return String::from_utf8(text).map_err(|_| self.problem()),
                b'\\' => {
                    let c = self.escape()?;
                    text.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                0..0x20 => return Err(self.problem()),
                _ => text.push(byte),
            }
        }
        Err(self.problem())
    }

    fn escape(&mut self) -> Parsed<char> {
        let letter = self.next().ok_or(self.problem())?;
        self.at += 1;
        Ok(match letter {
            b'"' | b'\\' | b'/' => letter as char,
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let mut code = self.hex()?;
                if (0xD800..0xDC00).contains(&code) {
                    // the first half of a pair
                    self.need(b'\\')?;
                    self.need(b'u')?;
                    let low = self.hex()?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(self.problem());
                    }
                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                }
                char::from_u32(code).ok_or(self.problem())?
            }
            _ => return Err(self.problem()),
        })
    }

    fn hex(&mut self) -> Parsed<u32> {
        let digits = self.bytes.get(self.at..self.at + 4).filter(|d| d.iter().all(u8::is_ascii_hexdigit)).ok_or(self.problem())?;
        let value = digits.iter().fold(0, |value, digit| value * 16 + (*digit as char).to_digit(16).unwrap_or(0));
        self.at += 4;
        Ok(value)
    }

    fn digits(&mut self) -> Parsed<()> {
        let start = self.at;
        while self.next().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        if self.at > start { Ok(()) } else { Err(self.problem()) }
    }

    fn number(&mut self) -> Parsed<Json> {
        let (start, mut whole) = (self.at, true);
        self.take(b'-');
        if !self.take(b'0') {
            self.digits()?;
        }
        if self.take(b'.') {
            whole = false;
            self.digits()?;
        }
        if self.take(b'e') || self.take(b'E') {
            whole = false;
            if !self.take(b'+') {
                self.take(b'-');
            }
            self.digits()?;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).map_err(|_| self.problem())?;
        if whole && let Ok(value) = text.parse() {
            return Ok(Json::Int(value));
        }
        match text.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(Json::Double(value)),
            _ => Err(self.problem()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Parsed<Json> {
        Json::parse(text.as_bytes())
    }

    #[test]
    fn json_keeps_order() {
        for text in [r#"{"b":1,"a":2}"#, "[]", "{}", r#"[true,false,null,-3,2.5,"x",{"y":[]}]"#, "9223372036854775807"] {
            assert_eq!(parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn reads_kinds_of_values() {
        assert_eq!(parse(" [ 1 , 1.0 , 1e3 , -0 ] "), Ok(Json::List(vec![Json::Int(1), Json::Double(1.0), Json::Double(1000.0), Json::Int(0)])));
        assert_eq!(parse(r#"{"a":{"b":"c"}}"#).unwrap().get("a").and_then(|a| a.get("b")), Some(&Json::text("c")));
        assert_eq!(parse(r#"{"a":1}"#).unwrap().get("b"), None);
        assert_eq!(parse("99999999999999999999"), Ok(Json::Double(1e20)));
        assert_eq!(parse(r#""\u0041\ud83d\ude00\/\b""#), Ok(Json::text("A😀/\u{8}")));
    }

    #[test]
    fn json_escapes() {
        for text in ["\"", "\\", "\n\r\t\u{8}\u{c}", "\0", "\u{1f}", "né😀", "</screen>", "\u{202e}"] {
            let written = Json::Object(vec![(text.into(), Json::text(text))]).to_string();
            assert_eq!(parse(&written).unwrap().get(text), Some(&Json::text(text)), "{written}");
            assert!(written.bytes().all(|b| b >= 0x20));
        }
    }

    #[test]
    fn json_rejects_depth_65() {
        assert!(parse(&("[".repeat(64) + &"]".repeat(64))).is_ok());
        assert!(parse(&("[".repeat(65) + &"]".repeat(65))).is_err());
    }

    #[test]
    fn json_rejects_what_is_not_json() {
        for text in [
            "",
            "{",
            "[1,]",
            "{\"a\":1,}",
            "{a:1}",
            "01",
            "1.",
            ".5",
            "+1",
            "1 2",
            "{} x",
            "nul",
            "'a'",
            "\"a\nb\"",
            r#""\x""#,
            r#""\ud83d""#,
            r#""\u12""#,
            "[1 2]",
            "NaN",
            r#"{"a":1,"a":2}"#,
            "1e999",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
        assert!(Json::parse(&[0x22, 0xff, 0x22]).is_err(), "broken text");
    }
}
