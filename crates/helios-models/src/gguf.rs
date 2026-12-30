//! Reads the beginning of a model file. The file comes from the internet, so nothing in it is believed: every length is checked
//! before memory is taken for it.
use helios_core::{ErrorCode, Problem, Result};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufReader, Read, Seek},
    path::Path,
};

const MOST_KEYS: u64 = 100_000;
const LONGEST_KEY: u64 = 1_000;
/// Templates for chats are the longest texts that are kept.
const LONGEST_TEXT: u64 = 2_000_000;
/// All of them together, keys included. The largest real file has less than a tenth of it.
const MOST_TEXT: u64 = 64_000_000;

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Number(u64),
    Text(String),
}

#[derive(Debug, Clone, Default)]
pub struct Header {
    values: HashMap<String, Value>,
    keys: HashSet<String>,
}

struct Reader<R> {
    from: R,
    left: u64,
    /// Bytes of text that may still be kept.
    room: u64,
}

impl<R: Read + Seek> Reader<R> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        self.left = self.left.checked_sub(N as u64).ok_or_else(broken)?;
        self.from.read_exact(&mut bytes).map_err(|_| broken())?;
        Ok(bytes)
    }
    fn u32(&mut self) -> Result<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn skip(&mut self, bytes: u64) -> Result<()> {
        self.left = self.left.checked_sub(bytes).ok_or_else(broken)?;
        self.from.seek_relative(bytes.try_into().map_err(|_| broken())?).map_err(|_| broken())
    }
    fn text(&mut self, longest: u64) -> Result<String> {
        let length = self.u64()?;
        // Broken letters are replaced by a sign of three bytes.
        self.room = self.room.checked_sub(length.saturating_mul(3)).ok_or_else(broken)?;
        if length > longest || length > self.left {
            return Err(broken());
        }
        let mut bytes = vec![0; length as usize];
        self.left -= length;
        self.from.read_exact(&mut bytes).map_err(|_| broken())?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    /// None for what nobody asks about: lists, flags and fractions.
    fn value(&mut self, kind: u32) -> Result<Option<Value>> {
        Ok(match kind {
            0 | 1 | 7 => self.skip(1).map(|()| None)?,
            2 => Some(Value::Number(u16::from_le_bytes(self.take()?).into())),
            3 => self.skip(2).map(|()| None)?,
            4 => Some(Value::Number(self.u32()?.into())),
            5 => u64::try_from(i32::from_le_bytes(self.take()?)).ok().map(Value::Number),
            6 => self.skip(4).map(|()| None)?,
            8 => Some(Value::Text(self.text(LONGEST_TEXT)?)),
            9 => self.list().map(|()| None)?,
            10 => Some(Value::Number(self.u64()?)),
            11 | 12 => self.skip(8).map(|()| None)?,
            _ => return Err(broken()),
        })
    }
    fn list(&mut self) -> Result<()> {
        let (kind, count) = (self.u32()?, self.u64()?);
        let size = match kind {
            0 | 1 | 7 => 1,
            2 | 3 => 2,
            4..=6 => 4,
            10..=12 => 8,
            8 => {
                // Each text has at least its length, so a list cannot be longer than the file.
                if count > self.left / 8 {
                    return Err(broken());
                }
                for _ in 0..count {
                    let length = self.u64()?;
                    self.skip(length)?;
                }
                return Ok(());
            }
            _ => return Err(broken()), // lists of lists are not used by any model
        };
        self.skip(count.checked_mul(size).ok_or_else(broken)?)
    }
}

fn broken() -> Problem {
    Problem::new(ErrorCode::UnsupportedModel)
}

impl Header {
    pub fn read(file: &Path) -> Result<Header> {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let open = File::open(file).map_err(|_| Problem::about(ErrorCode::ModelMoved, &name))?;
        let length = open.metadata().map_or(0, |facts| facts.len());
        Self::parse(BufReader::with_capacity(1 << 20, open), length).map_err(|_| Problem::about(ErrorCode::UnsupportedModel, name))
    }

    pub fn parse(from: impl Read + Seek, length: u64) -> Result<Header> {
        let mut reader = Reader { from, left: length, room: MOST_TEXT };
        if reader.take::<4>()? != *b"GGUF" || !(2..=3).contains(&reader.u32()?) {
            return Err(broken());
        }
        let (_tensors, count) = (reader.u64()?, reader.u64()?);
        if count > MOST_KEYS {
            return Err(broken());
        }
        let mut header = Header::default();
        for _ in 0..count {
            let key = reader.text(LONGEST_KEY)?;
            let kind = reader.u32()?;
            if let Some(value) = reader.value(kind)? {
                header.values.insert(key.clone(), value);
            }
            header.keys.insert(key);
        }
        Ok(header)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        if let Some(Value::Text(text)) = self.values.get(key) { Some(text) } else { None }
    }
    pub fn architecture(&self) -> &str {
        self.text("general.architecture").unwrap_or_default()
    }
    /// A number that belongs to the architecture, such as `block_count`.
    pub fn number(&self, key: &str) -> Option<u64> {
        if let Some(Value::Number(number)) = self.values.get(&format!("{}.{key}", self.architecture())) { Some(*number) } else { None }
    }
    pub fn has(&self, key: &str) -> bool {
        self.keys.contains(key)
    }
    pub fn projector(&self) -> Option<&str> {
        self.text("clip.vision.projector_type").or_else(|| self.text("clip.projector_type"))
    }

    /// Bytes the engine needs to remember one token of a conversation.
    pub fn bytes_per_token(&self) -> u64 {
        let layers = self.number("block_count").unwrap_or(0);
        let layers = self.number("full_attention_interval").filter(|every| *every > 0).map_or(layers, |every| layers / every);
        let heads = self.number("attention.head_count").unwrap_or(1).max(1);
        let size = self.number("attention.key_length").unwrap_or_else(|| self.number("embedding_length").unwrap_or(0) / heads);
        let kept = self.number("attention.head_count_kv").unwrap_or(heads);
        [layers, 2, kept, size, 2].into_iter().fold(1u64, u64::saturating_mul)
    }
}

impl Header {
    /// For tests: a header with these numbers and texts.
    #[doc(hidden)]
    pub fn made(architecture: &str, numbers: &[(&str, u64)], texts: &[(&str, &str)]) -> Header {
        let mut header = Header::default();
        header.values.insert("general.architecture".into(), Value::Text(architecture.into()));
        header.values.extend(numbers.iter().map(|(key, number)| (format!("{architecture}.{key}"), Value::Number(*number))));
        header.values.extend(texts.iter().map(|(key, text)| (key.to_string(), Value::Text(text.to_string()))));
        header.keys = header.values.keys().cloned().collect();
        header
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, time::Instant};

    fn text(value: &str) -> Vec<u8> {
        [&(value.len() as u64).to_le_bytes()[..], value.as_bytes()].concat()
    }
    fn file(entries: &[(&str, u32, Vec<u8>)]) -> Vec<u8> {
        let mut bytes = [&b"GGUF"[..], &3u32.to_le_bytes(), &0u64.to_le_bytes(), &(entries.len() as u64).to_le_bytes()].concat();
        for (key, kind, value) in entries {
            bytes.extend([text(key), kind.to_le_bytes().to_vec(), value.clone()].concat());
        }
        bytes
    }
    fn parse(bytes: &[u8]) -> Result<Header> {
        Header::parse(Cursor::new(bytes), bytes.len() as u64)
    }

    #[test]
    fn reads_what_matters_and_skips_the_rest() {
        let words = [&8u32.to_le_bytes()[..], &2u64.to_le_bytes(), &text("a"), &text("bc")].concat();
        let scores = [&6u32.to_le_bytes()[..], &3u64.to_le_bytes(), &[0; 12]].concat();
        let header = parse(&file(&[
            ("general.architecture", 8, text("qwen35")),
            ("tokenizer.ggml.tokens", 9, words),
            ("tokenizer.ggml.scores", 9, scores),
            ("a.flag", 7, vec![1]),
            ("a.fraction", 6, vec![0; 4]),
            ("qwen35.block_count", 4, 32u32.to_le_bytes().to_vec()),
            ("qwen35.context_length", 10, 262_144u64.to_le_bytes().to_vec()),
        ]))
        .unwrap();
        assert_eq!((header.architecture(), header.number("block_count"), header.number("context_length")), ("qwen35", Some(32), Some(262_144)));
        assert!(header.has("tokenizer.ggml.tokens") && !header.has("something"));
    }

    /// Any file can be named .gguf. None of them may cost memory or time.
    #[test]
    fn refuses_nonsense_at_once() {
        let good = file(&[("general.architecture", 8, text("qwen35"))]);
        let with = |at: usize, value: u64| {
            let mut bytes = good.clone();
            bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
            bytes
        };
        let long_list = file(&[("x", 9, [&8u32.to_le_bytes()[..], &(1u64 << 60).to_le_bytes()].concat())]);
        let wide_list = file(&[("x", 9, [&12u32.to_le_bytes()[..], &(1u64 << 62).to_le_bytes()].concat())]);
        let start = Instant::now();
        for bad in [&b"GGML"[..], b"", &good[..good.len() - 1], &with(16, 1 << 40), &with(24, 1 << 60), &with(24, 900), &long_list, &wide_list] {
            assert!(parse(bad).is_err());
        }
        assert!(parse(&good).is_ok() && start.elapsed().as_millis() < 100);
    }

    /// Many texts, each of them allowed, are too much together.
    #[test]
    fn keeps_only_so_much() {
        let names: Vec<_> = (0..12).map(|i| format!("k{i}")).collect();
        let entries: Vec<_> = names.iter().map(|name| (name.as_str(), 8, text(&"x".repeat(1_900_000)))).collect();
        assert!(parse(&file(&entries)).is_err() && parse(&file(&entries[..8])).is_ok());
    }

    /// MiniCPM-o has 40 layers, of which only every fourth keeps everything.
    #[test]
    fn knows_what_a_conversation_costs() {
        let numbers = [("block_count", 40), ("full_attention_interval", 4), ("attention.head_count_kv", 2), ("attention.key_length", 256)];
        assert_eq!(Header::made("qwen35moe", &numbers, &[]).bytes_per_token(), 20_480);
        let plain = [("block_count", 32), ("attention.head_count", 16), ("attention.head_count_kv", 4), ("embedding_length", 2560)];
        assert_eq!(Header::made("qwen3", &plain, &[]).bytes_per_token(), 32 * 2 * 4 * 160 * 2);
    }
}
