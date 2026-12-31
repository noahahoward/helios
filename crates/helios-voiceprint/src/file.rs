//! Reads the numbers of a model out of an ONNX file. That is a file of fields inside fields, each with a number that says what it is.
use std::collections::HashMap;

/// One block of numbers and its measures.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub shape: Vec<usize>,
    pub values: Vec<f32>,
}

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// The fields of one level. Ends at the first that makes no sense.
struct Fields<'a>(&'a [u8]);

fn number(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for place in 0..10 {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & 0x7f).checked_shl(7 * place)?;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, Field<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        let key = number(&mut self.0)?;
        let mut take = |many: usize| {
            let (part, rest) = self.0.split_at_checked(many)?;
            self.0 = rest;
            Some(part)
        };
        let field = match key & 7 {
            1 => Field::Bytes(take(8)?),
            5 => Field::Bytes(take(4)?),
            0 => Field::Number(number(&mut self.0)?),
            2 => {
                let many = usize::try_from(number(&mut self.0)?).ok()?;
                let (part, rest) = self.0.split_at_checked(many)?;
                self.0 = rest;
                Field::Bytes(part)
            }
            _ => return None,
        };
        Some((key >> 3, field))
    }
}

/// One tensor: its measures are field 1, its kind 2 (1 is a number of 32 bits), its name 8 and its numbers 9.
fn block(bytes: &[u8]) -> Option<(String, Block)> {
    let (mut shape, mut name, mut values, mut kind) = (vec![], String::new(), vec![], 0);
    for (what, field) in Fields(bytes) {
        match (what, field) {
            (1, Field::Number(length)) => shape.push(usize::try_from(length).ok()?),
            (1, Field::Bytes(mut packed)) => {
                while !packed.is_empty() {
                    shape.push(usize::try_from(number(&mut packed)?).ok()?);
                }
            }
            (2, Field::Number(number)) => kind = number,
            (8, Field::Bytes(text)) => name = std::str::from_utf8(text).ok()?.into(),
            (9, Field::Bytes(raw)) => values = raw.as_chunks().0.iter().map(|four| f32::from_le_bytes(*four)).collect(),
            _ => {}
        }
    }
    let many = shape.iter().try_fold(1usize, |all, length| all.checked_mul(*length))?;
    (kind == 1 && many == values.len()).then_some((name, Block { shape, values }))
}

/// All blocks in the order of the file. The graph is field 7 of the file, and a block field 5 of the graph.
pub fn blocks(file: &[u8]) -> HashMap<String, Block> {
    let inner = |bytes, wanted| {
        Fields(bytes).filter_map(move |(what, field)| if let (true, Field::Bytes(bytes)) = (what == wanted, field) { Some(bytes) } else { None })
    };
    inner(file, 7).flat_map(|graph| inner(graph, 5)).filter_map(block).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(what: u8, bytes: &[u8]) -> Vec<u8> {
        [&[what << 3 | 2, bytes.len() as u8], bytes].concat()
    }

    #[test]
    fn reads_the_blocks_and_nothing_else() {
        let raw: Vec<u8> = [1.5f32, -2.0].iter().flat_map(|value| value.to_le_bytes()).collect();
        let tensor = [vec![1 << 3, 1, 1 << 3, 2, 2 << 3, 1], field(8, b"a.weight"), field(9, &raw)].concat();
        let file = [vec![1 << 3, 8], field(2, b"maker"), field(7, &[field(1, b"node"), field(5, &tensor)].concat())].concat();
        let found = blocks(&file);
        assert_eq!(found.len(), 1);
        assert_eq!(found["a.weight"], Block { shape: vec![1, 2], values: vec![1.5, -2.0] });
        // A file that was cut, or is another one, gives fewer blocks and never ends the program.
        for length in 0..file.len() {
            assert!(blocks(&file[..length]).is_empty());
        }
        assert!(blocks(&[0xff; 64]).is_empty() && blocks(b"GGUF\x03\0\0\0").is_empty());
    }
}
