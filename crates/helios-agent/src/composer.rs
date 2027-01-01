//! Has a model think up a short piece of music. It fills in a strict form of rows and steps of a scale, and `helios_fast::music` makes notes of it.
use helios_core::{Json, Problem, StopSignal, StopToken};
use helios_engine::{Engine, Form, Message, Speaker};
use helios_fast::music::{Piece, Voice};

const RULES: &str = r#"You compose short pieces of music as notes. Reply with one JSON object.
what: the kind of piece, by what the user says:
beat: "a beat", "a groove", techno, trap, house, lofi, drum and bass, something to rap, dance or study to
melody: "a riff", "a solo", "a melody", "a tune", for one instrument such as a guitar or a piano
song: only if they say song or everything. bass: a bass line. drums: only drums. chords: only chords. chords and melody: both, without drums
name: a short title for it, such as Night train.
bpm, root and mode fit the style. Every row is one bar of 16 sixteenth notes in 4 groups of 4, and has exactly 16 signs.
kick, snare and hat: x is a hit, . is silence.
bass and lead are two bars, so two rows: 1 to 7 are the steps of the scale, 8 and 9 the same as 1 and 2 an octave higher, - holds the note before it, . is silence.
chords: four steps of the scale, one for each bar.
Good music has a short idea that comes back and is changed a little the second time. Leave silence between the notes. The bass plays with the kick, mostly 1 and 5. The lead ends on 1, 3 or 5.
Examples, and yours are different ones:
house, 124: kick x...x...x...x... snare ....x.......x... hat ..x...x...x...x. bass ..1...1...1.3.1. and ..1...1...5.3.1.
hip hop, 90: kick x.....x...x..... snare ....x.......x... hat x.x.x.x.x.x.x.x. bass 1-----1...5-.... and 1-----1...3-4-5-
trap, 140: kick x......x..x..... snare ........x....... hat x.x.x.xxx.x.xxxx bass 1------1..1----- and 1------1..6-5---
rock riff, 120, minor: kick x.....x.x....... snare ....x.......x... hat x.x.x.x.x.x.x.x. lead 1.1.3.1.4-3.1... and 1.1.3.1.5-4.3.1-
slow melody, 75: lead 5---3-2-1---.... and 2---3-5-3-------"#;
const START: &str = r#"{"what": ""#;
const GRAMMAR: &str = r##"root ::= ("beat" | "song" | "melody" | "bass" | "drums" | "chords" | "chords and melody") "\", \"name\": \"" [A-Za-z0-9] [A-Za-z0-9 '-]{2,38} "\", \"bpm\": " ([6-9] [0-9] | "1" [0-7] [0-9]) ", \"root\": \"" ([CDFGA] "#"? | "E" | "B") "\", \"mode\": \"" ("minor" | "major" | "dorian" | "phrygian") "\", \"kick\": " hits ", \"snare\": " hits ", \"hat\": " hits ", \"chords\": [" [1-7] ", " [1-7] ", " [1-7] ", " [1-7] "], \"bass\": [" row ", " row "], \"lead\": [" row ", " row "]}"
hits ::= "\"" [x.]{16} "\""
row ::= "\"" [1-9.-]{16} "\""
"##;
const SCHEMA: &str = r#"{"type":"object","properties":{"name":{"type":"string","minLength":1,"maxLength":40},
"what":{"type":"string","enum":["beat","song","melody","bass","drums","chords","chords and melody"]},
"bpm":{"type":"integer","minimum":60,"maximum":179},"root":{"type":"string","enum":["C","C#","D","D#","E","F","F#","G","G#","A","A#","B"]},
"mode":{"type":"string","enum":["minor","major","dorian","phrygian"]},
"kick":{"type":"string","pattern":"^[x.]{16}$"},"snare":{"type":"string","pattern":"^[x.]{16}$"},"hat":{"type":"string","pattern":"^[x.]{16}$"},
"chords":{"type":"array","items":{"type":"integer","minimum":1,"maximum":7},"minItems":4,"maxItems":4},
"bass":{"type":"array","items":{"type":"string","pattern":"^[1-9.-]{16}$"},"minItems":2,"maxItems":2},
"lead":{"type":"array","items":{"type":"string","pattern":"^[1-9.-]{16}$"},"minItems":2,"maxItems":2}},
"required":["name","what","bpm","root","mode","kick","snare","hat","chords","bass","lead"],"additionalProperties":false}"#;
const LONGEST: u32 = 500;
/// A second try, because a part may have been left silent.
const TRIES: usize = 2;

/// To begin with, so that the same wish does not bring the same piece every time: a model left alone takes the key of C and the rows of the examples.
const KEYS: [&str; 8] = ["D", "E", "F", "F#", "G", "A", "A#", "B"];
const RHYTHMS: [&str; 9] = [
    "x..x..x...x.x...",
    "x...x..x..x.x...",
    "..x..x..x..x..x.",
    "x.x..x.x..x.....",
    "x..x.x..x..x.x..",
    "....x.x...x.x.x.",
    "x.....x..x..x...",
    "x..x....x.x.x...",
    "x.xx..x.x.x.....",
];
fn idea(chance: u64) -> String {
    let of = |all: &[&'static str], chance: u64| all[chance as usize % all.len()];
    let (key, lead) = (of(&KEYS, chance), of(&RHYTHMS, chance / 8));
    format!("A key and a rhythm to begin with, if nothing else fits better: {key}, {lead}\nWhat I want to hear: ")
}

/// A piece for what the user wants to hear. None if the model has written nothing that can be played.
pub(crate) fn compose(engine: &Engine, about: &str, chance: u64, stop: (&StopSignal, StopToken)) -> Result<Option<Piece>, Problem> {
    let form = Form { start: START.into(), rules: GRAMMAR.into(), schema: SCHEMA.into() };
    let mut messages = vec![Message::new(Speaker::System, RULES), Message::new(Speaker::User, format!("{}{about}", idea(chance)))];
    for _ in 0..TRIES {
        let reply = engine.ask(&messages, LONGEST, &form, stop, &mut |_| ())?.text;
        if let Some(piece) = Json::parse(reply.trim().as_bytes()).ok().and_then(|json| Piece::read(&json)) {
            return Ok(Some(piece));
        }
        messages.push(Message::new(Speaker::Model, reply));
        messages
            .push(Message::new(Speaker::User, "What you have written has no notes in one of its parts, or a row has not 16 signs. Write all of it once more."));
    }
    Ok(None)
}

/// One of these sounds for this part. None if the model has named none of them.
pub(crate) fn pick(engine: &Engine, (voice, about): (Voice, &str), names: &[String], stop: (&StopSignal, StopToken)) -> Result<Option<usize>, Problem> {
    let list: String = names.iter().enumerate().map(|(place, name)| format!("{} {name}\n", place + 1)).collect();
    let numbers = (1..=names.len()).map(|number| format!("\"{number}\"")).collect::<Vec<_>>().join(" | ");
    let form = Form {
        start: r#"{"choice": "#.into(),
        rules: format!("root ::= ({numbers}) \"}}\"\n"),
        schema: format!(
            r#"{{"type":"object","properties":{{"choice":{{"type":"integer","minimum":1,"maximum":{}}}}},"required":["choice"],"additionalProperties":false}}"#,
            names.len()
        ),
    };
    let rules = "You choose the sound for one part of a piece of music from a list. Reply with JSON, choice is its number.";
    let question = format!("The music: {about}\nThe part: {}\nThe list:\n{list}", voice.sound());
    let reply = engine.ask(&[Message::new(Speaker::System, rules), Message::new(Speaker::User, question)], 16, &form, stop, &mut |_| ())?.text;
    let choice = Json::parse(reply.trim().as_bytes()).ok().and_then(|json| json.get("choice")?.as_int());
    Ok(choice.and_then(|choice| usize::try_from(choice).ok()?.checked_sub(1)).filter(|place| *place < names.len()))
}

/// What a card and the model are told about it.
pub(crate) fn in_words(piece: &Piece) -> String {
    let parts: Vec<&str> = piece.parts.iter().map(|(voice, _)| voice.word()).collect();
    format!("{} at {} beats per minute, 8 bars", parts.join(", "), piece.bpm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_is_json_and_names_what_is_read() {
        let schema = Json::parse(SCHEMA.as_bytes()).expect("it is JSON").to_string();
        for field in ["name", "what", "bpm", "root", "mode", "kick", "snare", "hat", "chords", "bass", "lead"] {
            assert!(schema.contains(&format!("\"{field}\"")), "{field}");
        }
    }

    #[test]
    fn the_same_wish_gets_other_ideas() {
        let all: std::collections::HashSet<String> = (0..72).map(idea).collect();
        assert_eq!(all.len(), 72);
        assert!(RHYTHMS.iter().all(|row| row.len() == 16));
    }

    /// The rows in the rules are what the model goes by, so they have to be right themselves.
    #[test]
    fn every_row_of_the_examples_is_a_bar() {
        let is_row = |word: &&str| word.len() > 8 && word.chars().all(|sign| matches!(sign, 'x' | '.' | '-' | '1'..='9'));
        let rows: Vec<&str> = RULES.split_whitespace().filter(is_row).collect();
        assert!(rows.len() >= 20 && rows.iter().all(|row| row.len() == 16), "{rows:?}");
    }
}
