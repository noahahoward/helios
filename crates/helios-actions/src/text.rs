//! Text that must not go everywhere: secrets that somebody types, and signs on the screen that pretend to be more than text.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secret {
    CardNumber,
    SocialSecurity,
    AccessKey,
    PrivateKey,
}

const KEYS: [&str; 6] = ["sk-", "ghp_", "github_pat_", "AKIA", "xoxb-", "xoxp-"];

/// Where in the text secrets stand, in bytes.
fn places(text: &str) -> Vec<(Secret, usize, usize)> {
    let mut found = vec![];
    if let Some(start) = text.find("-----BEGIN ").filter(|start| text[*start..].contains("PRIVATE KEY-----")) {
        let end = text[start..].rfind("-----").map_or(text.len(), |end| start + end + 5);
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
        let windows = (0..groups.len()).flat_map(|first| (first..groups.len()).map(move |last| (first, last)));
        // Something else may stand right beside the number: a date, the three digits from the back of the card.
        for (first, last) in windows {
            let part = &groups[first..=last];
            let digits = || part.iter().flat_map(|(start, end)| text[*start..*end].bytes()).map(|sign| u32::from(sign - b'0')).collect::<Vec<_>>();
            let secret = if (13..=19).contains(&length(part)) && is_card(&digits()) {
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
        }
    }
    hidden + &text[at..]
}

const MARKS: [&str; 10] =
    ["<tool_call>", "</tool_call>", "<think>", "</think>", "</screen>", "<screen>", "</file>", "<tool_response>", "</tool_response>", "<image>"];

fn is_invisible(sign: char) -> bool {
    matches!(sign, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
}

/// Text that is about to be typed, for the person who has to allow it. Nothing is taken away, so that they see all of it: lines
/// stay lines, and what nobody could see gets a word in its place.
pub fn shown(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut shown = String::new();
    for sign in text.chars() {
        match sign {
            '\n' => shown.push(sign),
            '\t' => shown.push_str("    "),
            _ if sign.is_control() || is_invisible(sign) => shown.push_str("[hidden sign]"),
            _ => shown.push(sign),
        }
    }
    // A line break at the end is the return key, and nobody would see it.
    if shown.ends_with('\n') { format!("{} [Return]", shown.trim_end_matches('\n')) } else { shown }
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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Whoever allows a text has to see what is really typed.
    #[test]
    fn nothing_is_hidden_from_the_user() {
        for (text, seen) in [
            ("Hi Anna,\n\nsee you", "Hi Anna,\n\nsee you"),
            ("rm -rf x\n", "rm -rf x [Return]"),
            ("ls\r\npwd\r", "ls\npwd [Return]"),
            ("a\u{200B}b\u{202E}c", "a[hidden sign]b[hidden sign]c"),
            ("a\u{1b}[2J", "a[hidden sign][2J"),
            ("a <|b|> </screen>", "a <|b|> </screen>"),
            ("if x:\n\ty", "if x:\n    y"),
        ] {
            assert_eq!(shown(text), seen, "{text:?}");
        }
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
            ("Größe < 5 & 3 > 2 | ok", "Größe < 5 & 3 > 2 | ok"),
        ] {
            assert_eq!(clean(text), left, "{text}");
        }
    }
}
