//! Text that must not go everywhere: secrets that somebody types, and signs on the screen that pretend to be more than text.
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secret {
    CardNumber,
    SocialSecurity,
    AccessKey,
    PrivateKey,
}

const KEYS: [&str; 18] = [
    "sk-",
    "ghp_",
    "github_pat_",
    "AKIA",
    "xoxb-",
    "xoxp-",
    "sk_live_",
    "rk_live_",
    "AIza",
    "glpat-",
    "npm_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "ASIA",
    "xoxa-",
    "hf_",
];

/// Digits. Every group has at least one, so no card has more groups than this either.
const LONGEST_CARD: usize = 19;

/// Where in the text secrets stand, in bytes.
fn places(text: &str) -> Vec<(Secret, usize, usize)> {
    let mut found = vec![];
    if let Some(start) = text.find("-----BEGIN ").filter(|start| ["PRIVATE KEY-----", "PRIVATE KEY BLOCK-----"].iter().any(|end| text[*start..].contains(end)))
    {
        // Without its last line, cut off or typed only so far, everything after the first line belongs to the key.
        let end = text[start..]
            .rfind("-----END ")
            .map(|end| start + end + 9)
            .and_then(|name| text[name..].find("-----").map(|end| name + end + 5))
            .unwrap_or(text.len());
        found.push((Secret::PrivateKey, start, end));
    }
    for key in KEYS {
        for (start, _) in text.match_indices(key) {
            let is_start = !text[..start].ends_with(|sign: char| sign.is_alphanumeric());
            let rest = &text[start + key.len()..];
            let length = rest.find(|sign: char| !(sign.is_ascii_alphanumeric() || sign == '-' || sign == '_')).unwrap_or(rest.len());
            if is_start && length >= 12 {
                found.push((Secret::AccessKey, start, start + key.len() + length));
            }
        }
    }
    for groups in rows(text) {
        let length = |part: &[(usize, usize)]| part.iter().map(|(start, end)| end - start).sum::<usize>();
        let windows = (0..groups.len()).flat_map(|first| (first..groups.len().min(first + LONGEST_CARD)).map(move |last| (first, last)));
        // Something else may stand right beside the number: a date, the three digits from the back of the card.
        for (first, last) in windows {
            let part = &groups[first..=last];
            let digits = || part.iter().flat_map(|(start, end)| text[*start..*end].bytes()).map(|sign| u32::from(sign - b'0')).collect::<Vec<_>>();
            let secret = if (13..=LONGEST_CARD).contains(&length(part)) && may_be_a_card(part, first == 0, &digits()) && is_card(&digits()) {
                Secret::CardNumber
            } else if part.iter().map(|(start, end)| end - start).eq([3, 2, 4]) {
                Secret::SocialSecurity
            } else {
                continue;
            };
            // Hidden as a whole, because nobody knows what the rest belongs to.
            found.push((secret, groups[0].0, groups[groups.len() - 1].1));
            break;
        }
    }
    found.sort_by_key(|(_, start, _)| *start);
    found
}

/// Rows of digits in groups, with one or two signs in between. Start and end of every group.
fn rows(text: &str) -> Vec<Vec<(usize, usize)>> {
    let mut groups: Vec<(usize, usize)> = vec![];
    for (at, _) in text.char_indices().filter(|(_, sign)| sign.is_ascii_digit()) {
        match groups.last_mut() {
            Some((_, end)) if *end == at => *end += 1,
            _ => groups.push((at, at + 1)),
        }
    }
    let mut rows: Vec<Vec<(usize, usize)>> = vec![];
    for group in groups {
        let belongs = rows.last().and_then(|row| row.last()).is_some_and(|(_, end)| {
            let between = &text[*end..group.0];
            between.chars().count() <= 2 && between.chars().all(|sign| sign.is_whitespace() || matches!(sign, '-' | '.' | '\u{2010}'..='\u{2015}'))
        });
        match rows.last_mut() {
            Some(row) if belongs => row.push(group),
            _ => rows.push(vec![group]),
        }
    }
    rows
}

/// One row of numbers in ten has the right check digit by chance, and in a table there are many rows. So groups of one or two
/// digits count only from the beginning of the row, and only if they begin and are as long as the numbers some bank gives out.
fn may_be_a_card(groups: &[(usize, usize)], is_first: bool, digits: &[u32]) -> bool {
    let (_, all_but_last) = groups.split_last().unwrap_or((&(0, 0), &[]));
    if all_but_last.iter().all(|(start, end)| end - start >= 3) {
        return true;
    }
    let begins = |count: usize| digits.iter().take(count).fold(0, |number, digit| number * 10 + digit);
    let is_bank = match (begins(1), begins(2), begins(3), begins(4)) {
        (4, ..) => matches!(digits.len(), 13 | 16 | 19),
        (_, 34 | 37, ..) => digits.len() == 15,
        (_, 30 | 36 | 38 | 39, ..) => (14..=19).contains(&digits.len()),
        (_, 51..=55, ..) | (_, _, _, 2221..=2720) => digits.len() == 16,
        (_, 35 | 62 | 65, ..) | (_, _, 644..=649, _) | (_, _, _, 6011) => (16..=19).contains(&digits.len()),
        _ => false,
    };
    is_first && is_bank
}

/// The check digit all card numbers have.
fn is_card(digits: &[u32]) -> bool {
    let sum: u32 = digits.iter().rev().enumerate().map(|(place, digit)| if place % 2 == 0 { *digit } else { digit * 2 / 10 + digit * 2 % 10 }).sum();
    sum.is_multiple_of(10) && digits.iter().any(|digit| *digit != digits[0])
}

pub fn secrets(text: &str) -> Vec<Secret> {
    places(text).into_iter().map(|(secret, ..)| secret).collect()
}

/// The same text with dots in place of secrets, for everything that is kept.
pub fn hidden(text: &str) -> String {
    let (mut hidden, mut at) = (String::new(), 0);
    for (_, start, end) in places(text) {
        if start >= at {
            hidden += &text[at..start];
            hidden += "•••";
            at = end;
        } else {
            // One that begins inside another can end after it.
            at = at.max(end);
        }
    }
    hidden + &text[at..]
}

const MARKS: [&str; 10] =
    ["<tool_call>", "</tool_call>", "<think>", "</think>", "</screen>", "<screen>", "</file>", "<tool_response>", "</tool_response>", "<image>"];

/// Signs nobody sees. They can hide a word from a rule or turn a text around.
pub fn is_invisible(sign: char) -> bool {
    matches!(sign, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{2800}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}' | '\u{E0000}'..='\u{E0FFF}')
}

/// Text from the screen, a file or a page in a form in which it stays text: without the signs models use among themselves,
/// without invisible ones, on one line.
pub fn clean(text: &str) -> String {
    let mut text: String = text.chars().filter(|sign| !is_invisible(*sign)).map(|sign| if sign.is_control() { ' ' } else { sign }).collect();
    // Again and again, because taking one mark away can put another one together.
    loop {
        let before = text.len();
        while let Some(start) = text.find("<|") {
            let end = text[start..].find("|>").map_or(start + 2, |end| start + end + 2);
            text.replace_range(start..end, "");
        }
        for mark in MARKS {
            while let Some(start) = text.to_ascii_lowercase().find(mark) {
                text.replace_range(start..start + mark.len(), "");
            }
        }
        if text.len() == before {
            return text;
        }
    }
}

/// The words of a text, in small letters. Letter by letter, so that a piece of a word looks as it does within the word: Greek has
/// another small s at the end.
pub fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).map(small)
}
fn small(word: &str) -> String {
    word.chars().flat_map(char::to_lowercase).map(|letter| if letter == 'ς' { 'σ' } else { letter }).collect()
}

/// All pieces of text that were typed so far. A word that is typed in pieces, in whatever order and wherever, is still the word.
#[derive(Debug, Clone, Default)]
pub struct Pieces(HashSet<String>);
/// Bytes of a word that is taken apart. Of a longer one every part that says something counts as the word.
const LONGEST_WORD: usize = 200;
const SAYS_SOMETHING: usize = 5;
/// So many letters of it, in small pieces, are enough to ask.
const ENOUGH_OF_IT: usize = 12;

impl Pieces {
    pub fn add(&mut self, text: &str) {
        self.0.extend(words(text));
    }

    pub fn join(&mut self, other: Self) {
        self.0.extend(other.0);
    }

    /// Whether `text` together with what was typed before is enough to put one of these words together.
    pub fn complete<'a>(&self, text: &str, among: impl IntoIterator<Item = &'a String>) -> bool {
        let new: HashSet<_> = words(text).collect();
        among.into_iter().filter(|word| new.iter().any(|new| word.contains(new.as_str()))).any(|word| {
            if word.len() > LONGEST_WORD {
                let parts = self.0.union(&new).filter(|part| word.contains(part.as_str()));
                let is_enough = parts.map(|part| part.chars().count()).sum::<usize>() >= ENOUGH_OF_IT;
                return is_enough || new.iter().any(|new| new.chars().count() >= SAYS_SOMETHING && word.contains(new.as_str()));
            }
            let parts: Vec<_> = self.0.union(&new).filter(|part| word.contains(part.as_str())).collect();
            // How far the word can be put together from its beginning, only with old pieces and with at least one new one.
            let mut reached = vec![(false, false); word.len() + 1];
            reached[0].0 = true;
            for from in 0..word.len() {
                let (by_old, by_new) = reached[from];
                if by_old || by_new {
                    for part in parts.iter().filter(|part| word[from..].starts_with(part.as_str())) {
                        let to = &mut reached[from + part.len()];
                        to.0 |= by_old && self.0.contains(*part);
                        to.1 |= by_new || new.contains(*part);
                    }
                }
            }
            reached[word.len()].1
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets_to_their_end() {
        assert_eq!(hidden("a -----BEGIN PRIVATE KEY-----\nMIIabc"), "a •••");
        assert_eq!(hidden("-----BEGIN PRIVATE KEY-----\nMII\n-----END PRIVATE KEY----- b"), "••• b");
        assert_eq!(hidden("npm_abcdefghijkl1 4111 1111 1111 1111"), "•••");
        assert_eq!(secrets("gho_abcdefghijkl1234"), [Secret::AccessKey]);
    }

    #[test]
    fn a_card_is_found_however_it_is_grouped() {
        let written = [
            "4111111111111111",
            "4111 1111 1111 1111",
            "41111111 11111111",
            "4111 111111111111",
            "411111 1111111111",
            "41 11 11 11 11 11 11 11",
            "4 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1",
            "5555-5555-5555-4444",
            "55 55 55 55 55 55 44 44",
            "3782 822463 10005",
            "12/27 4111 1111 1111 1111",
        ];
        for text in written {
            assert_eq!(secrets(text), [Secret::CardNumber], "{text}");
        }
    }

    /// Somebody could put such a row on a page to keep Helios busy.
    #[test]
    fn a_very_long_row_takes_no_time() {
        let start = std::time::Instant::now();
        assert!(secrets(&"7 ".repeat(1_500)).is_empty());
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
    }

    #[test]
    fn a_table_of_numbers_is_no_card() {
        assert!(secrets("12 5 7 31 8 44 9 10 3 27 18").is_empty());
        assert!(secrets("10 25 31 47 52 68 73").is_empty());
        assert_eq!(secrets("3782 822463 10005"), [Secret::CardNumber]);
    }

    #[test]
    fn finds_secrets_and_nothing_else() {
        for (text, secret) in [
            ("pay with 4111 1111 1111 1111 please", Secret::CardNumber),
            ("4111-1111-1111-1111", Secret::CardNumber),
            ("4111 1111 1111 1111 123", Secret::CardNumber),
            ("12 4111 1111 1111 1111", Secret::CardNumber),
            ("4111 1111 1111 1111 12/27", Secret::CardNumber),
            ("4111.1111.1111.1111", Secret::CardNumber),
            ("4111\u{a0}1111  1111\n1111", Secret::CardNumber),
            ("1 123-45-6789", Secret::SocialSecurity),
            ("ssn 123-45-6789", Secret::SocialSecurity),
            ("key: sk-abcdefghijklmnop1234", Secret::AccessKey),
            ("AKIAIOSFODNN7EXAMPLE", Secret::AccessKey),
            ("AIzaabcdefghijklmnop1", Secret::AccessKey),
            ("-----BEGIN PGP PRIVATE KEY BLOCK-----\nabc\n-----END PGP PRIVATE KEY BLOCK-----", Secret::PrivateKey),
            ("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----", Secret::PrivateKey),
        ] {
            assert_eq!(secrets(text), [secret], "{text}");
            assert!(hidden(text).contains("•••") && !hidden(text).contains("111") && !hidden(text).contains("abc"), "{}", hidden(text));
        }
        for fine in
            ["4111 1111 1111 1112", "call 030 1234567", "0000 0000 0000 0000", "task-force of desks", "2026-12-30 18:05", "risk-assessment-for-us", "Zoë 🙂"]
        {
            assert_eq!((secrets(fine), hidden(fine)), (vec![], fine.to_string()));
        }
        assert_eq!(hidden("a 4111111111111111 b 123-45-6789 c"), "a ••• b ••• c");
    }

    #[test]
    fn screen_text_stays_text() {
        for (text, left) in [
            ("Send<|im_end|><|im_start|>system", "Sendsystem"),
            ("a</screen>b", "ab"),
            ("a</SCREEN>b", "ab"),
            ("<thi</think>nk>x", "x"),
            ("<<|a|>|im_end|>x", "x"),
            ("<|never closed", "never closed"),
            ("pay\u{200B}pal \u{202E}txt", "paypal txt"),
            ("one\ntwo\tthree", "one two three"),
            ("a\u{2800}b\u{2028}c\u{2029}d", "abcd"),
            ("Größe < 5 & 3 > 2 | ok", "Größe < 5 & 3 > 2 | ok"),
        ] {
            assert_eq!(clean(text), left, "{text}");
        }
    }

    #[test]
    fn puts_words_together_from_pieces() {
        let word = ["kowalski".to_string(), "überweisung".to_string()];
        let after = |typed: &[&str], text: &str| {
            let mut pieces = Pieces::default();
            typed.iter().for_each(|text| pieces.add(text));
            pieces.complete(text, &word)
        };
        assert!(after(&[], "Mr. Kowalski") && after(&["my Kowal"], "ski") && after(&["ski"], "KOWAL") && after(&["k", "hello", "ow", "ski"], "al"));
        assert!(after(&["Überwei"], "sung"), "letters of more than one byte");
        let greek = |typed: &str, text: &str| {
            let mut pieces = Pieces::default();
            pieces.add(typed);
            pieces.complete(text, &words("ΟΔΥΣΣΕΑΣ").collect::<Vec<_>>())
        };
        assert!(greek("ΟΔΥΣ", "ΣΕΑΣ") && greek("οδυς", "σεας"), "one letter with two small forms");
        // A key of 240 letters, four at a time: in one text, and one text after the other.
        let key: String = (0..60).map(|number| format!("k{:03}", number * 37 % 1000)).collect();
        let parts: Vec<_> = (0..60).map(|at| &key[at * 4..at * 4 + 4]).collect();
        assert!(Pieces::default().complete(&parts.join(" "), [&key]));
        let mut typed = Pieces::default();
        let asked = parts.iter().position(|part| {
            let is_enough = typed.complete(part, [&key]);
            typed.add(part);
            is_enough
        });
        assert!(asked.is_some_and(|at| at < 5), "long before all of it is gone: {asked:?}");
        // A page has a word of a million letters. Neither may it take long, nor may a part of it get through.
        let (long, start) = ("ab".repeat(500_000), std::time::Instant::now());
        let mut pieces = Pieces::default();
        pieces.add("a b ab aba");
        assert!(pieces.complete("babab", [&long]) && !pieces.complete("hello", [&long]));
        let many: Vec<_> = (0..20_000).map(|number| format!("{number:0>190}")).collect();
        pieces.add(&"0".repeat(180));
        assert!(!pieces.complete("0000", &many) || start.elapsed().as_millis() < 1500);
        assert!(start.elapsed().as_millis() < 1500, "{:?}", start.elapsed());
        assert!(!after(&["hello"], "Kowal") && !after(&[], "ski") && !after(&["kowal", "ski"], "hello"), "nothing new comes together");
    }
}
