//! Building blocks: fast, tested parts that a model or a script only has to name. They say how to read the page and which keys
//! to press; the thinking and the speed are here. Every action goes through the gate like any other.
use crate::{
    Gate, Reading, grid,
    reading::members,
    window::{No, Which, say},
};
use helios_actions::Combo;
use helios_core::Json;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// `{"merge_grid":{"read":…,"keys":["left","right","up","down"],"goal":2048}}`
    MergeGrid { read: Reading, keys: [Combo; grid::WAYS], goal: u64 },
    /// `{"repeat":{"steps":[{"press":"space"},{"click":"Next"},{"type":["Name","Ada"]}],"until":{"text":"Done"},"most":100,"wait":50}}`
    /// or `"until":{"read":…,"is":"7"}`, which compares the first thing that is read.
    Repeat { steps: Vec<Step>, until: Until, most: u32, wait: Duration },
    /// `{"fill":[["Name","Ada"],["Name","Bob"]]}`: the second "Name" is the second field of that name.
    Fill(Vec<(String, String)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Press(Combo),
    Click(String),
    Type(String, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Until {
    Text(String),
    Reads(Reading, String),
}

/// What Helios calls a key, or what a page calls it.
pub fn key(name: &str) -> Option<Combo> {
    let name = if name == " " { "space" } else { name };
    Combo::parse(name.strip_prefix("Arrow").unwrap_or(name))
}

fn pair(json: &Json) -> Option<(String, String)> {
    let [name, text] = json.as_list()? else { return None };
    Some((name.as_str()?.into(), text.as_str()?.into()))
}

fn step(json: &Json) -> Option<Step> {
    match members(json, &["press", "click", "type"])? {
        [(what, with)] => match what.as_str() {
            "press" => key(with.as_str()?).map(Step::Press),
            "click" => with.as_str().map(|name| Step::Click(name.into())),
            _ => pair(with).map(|(name, text)| Step::Type(name, text)),
        },
        _ => None,
    }
}

impl Part {
    pub const NAMES: [&'static str; 3] = ["merge_grid", "repeat", "fill"];

    /// None if it is no such part. Nothing is guessed.
    pub fn from_json(json: &Json) -> Option<Self> {
        match members(json, &Self::NAMES)? {
            [(name, with)] => Self::named(name, with),
            _ => None,
        }
    }

    pub fn named(name: &str, with: &Json) -> Option<Self> {
        let whole = |name: &str, usual: i64, most: i64| with.get(name).map_or(Some(usual), Json::as_int).filter(|number| (0..=most).contains(number));
        match name {
            "merge_grid" => {
                members(with, &["read", "keys", "goal"])?;
                let read = Reading::from_json(with.get("read")?).filter(|read| *read != Reading::Page)?;
                let keys: Vec<_> = with.get("keys")?.as_list()?.iter().map(|name| key(name.as_str()?)).collect::<Option<_>>()?;
                let goal = u64::try_from(whole("goal", 2048, 32768)?).ok().filter(|goal| *goal >= 4 && goal.is_power_of_two())?;
                Some(Part::MergeGrid { read, keys: keys.try_into().ok()?, goal })
            }
            "repeat" => {
                members(with, &["steps", "until", "most", "wait"])?;
                let steps: Vec<_> = with.get("steps")?.as_list()?.iter().map(step).collect::<Option<_>>()?;
                let until = with.get("until")?;
                let until = match members(until, &["text", "read", "is"])?.len() {
                    1 => Until::Text(until.get("text")?.as_str().filter(|text| !text.is_empty())?.into()),
                    2 => Until::Reads(Reading::from_json(until.get("read")?).filter(|read| *read != Reading::Page)?, until.get("is")?.as_str()?.into()),
                    _ => return None,
                };
                let (most, wait) = (u32::try_from(whole("most", 1000, 100_000)?).ok()?, u64::try_from(whole("wait", 0, 5000)?).ok()?);
                (!steps.is_empty()).then_some(Part::Repeat { steps, until, most, wait: Duration::from_millis(wait) })
            }
            "fill" => with.as_list()?.iter().map(pair).collect::<Option<Vec<_>>>().filter(|fields| !fields.is_empty()).map(Part::Fill),
            _ => None,
        }
    }

    /// What takes a moment and needs no page.
    pub fn prepare(&self) {
        if matches!(self, Part::MergeGrid { .. }) {
            grid::prepare();
        }
    }

    pub fn run(&self, gate: &mut Gate) -> Result<Json, No> {
        match self {
            Part::MergeGrid { read, keys, goal } => merge_grid(gate, read, keys, *goal),
            Part::Repeat { steps, until, most, wait } => repeat(gate, steps, until, *most, *wait),
            Part::Fill(fields) => fill(gate, fields),
        }
    }
}

fn object(members: Vec<(&str, Json)>) -> Json {
    Json::Object(members.into_iter().map(|(name, value)| (name.into(), value)).collect())
}

fn text_of(json: &Json) -> String {
    if let Json::Text(text) = json { text.clone() } else { json.to_string() }
}

/// How long a game may take to appear.
const APPEARS: Duration = Duration::from_secs(5);
/// How long the board may take to change after a key. The page has dealt with the key by then, so what it stores is there at
/// once. What it draws comes with the next picture, or later if it slides.
const STORES: Duration = Duration::from_millis(20);
const DRAWS: Duration = Duration::from_millis(150);
/// So many keys in a row may do something else than the reading says.
const SURPRISES: u32 = 8;

/// The board. None if there is none (yet).
fn read_board(gate: &mut Gate, read: &Reading, is_turned: bool) -> Result<Option<u64>, No> {
    let value = gate.look(read)?;
    let cells = value.as_list().unwrap_or_default();
    let number = |cell: &Json| match cell {
        Json::Null | Json::Bool(false) => Some(0),
        Json::Int(number) => u64::try_from(*number).ok(),
        Json::Text(text) if text.trim().is_empty() => Some(0),
        Json::Text(text) => text.trim().parse().ok(),
        _ => None,
    };
    let numbers: Option<Vec<u64>> = cells.iter().map(number).collect();
    if cells.len() != 16 {
        // Before it begins and after it is lost many pages have no board. Another size is a mistake in the reading.
        return if cells.len() <= 1 { Ok(None) } else { say(format!("the reading must give 16 cells, row by row, but gave {}", cells.len())) };
    }
    let Some(board) = numbers.and_then(|numbers| grid::board(&numbers)) else {
        let shown: String = value.to_string().chars().take(160).collect();
        return say(format!("the reading must give powers of two, and 0 or nothing for an empty cell, but gave {shown}"));
    };
    Ok(Some(if is_turned { grid::turned(board) } else { board }).filter(|board| *board != 0))
}

fn merge_grid(gate: &mut Gate, read: &Reading, keys: &[Combo; grid::WAYS], goal: u64) -> Result<Json, No> {
    let (goal, begins) = (goal.trailing_zeros(), Instant::now());
    let mut board = loop {
        if let Some(board) = read_board(gate, read, false)? {
            break board;
        }
        if begins.elapsed() > APPEARS {
            return say("the reading gives nothing");
        }
        gate.pause(Duration::from_millis(1))?;
    };
    let (mut is_turned, mut surprises, mut moves) = (false, 0, 0);
    let result = |how: &str, board: u64, moves: i64| {
        object(vec![("result", Json::text(how)), ("highest", Json::Int(1 << grid::highest(board))), ("moves", Json::Int(moves))])
    };
    let answers = if matches!(read, Reading::Drawn { .. }) { DRAWS } else { STORES };
    // The page adds one new number and nothing else. Without any change the key did nothing.
    let fits = |before: u64, way: usize, now: u64| {
        let expected = grid::after(before, way);
        if now == before { expected == before } else { (0..16).filter(|at| (expected ^ now) >> (4 * at) & 15 != 0).count() <= 1 }
    };
    loop {
        if grid::highest(board) >= goal {
            return Ok(result("reached", board, moves));
        }
        let Some(way) = grid::choose(board) else { return Ok(result("lost", board, moves)) };
        gate.press(&keys[way])?;
        moves += 1;
        let pressed = Instant::now();
        let next = loop {
            match read_board(gate, read, is_turned)? {
                None => return Ok(result("lost", board, moves)),
                Some(next) if next != board || pressed.elapsed() > answers => break next,
                Some(_) => gate.pause(Duration::from_micros(200))?,
            }
        };
        if fits(board, way, next) {
            (surprises, board) = (0, next);
            continue;
        }
        // A page that is just opening loses keys, then the same one is pressed again. Perhaps the cells come column by column.
        surprises += 1;
        if surprises > SURPRISES {
            return say("the page does not move as the reading says. The cells must come row by row from the top left, the keys as left, right, up, down");
        }
        let explains = fits(grid::turned(board), way, grid::turned(next));
        is_turned ^= explains;
        board = if explains { grid::turned(next) } else { next };
    }
}

fn repeat(gate: &mut Gate, steps: &[Step], until: &Until, most: u32, wait: Duration) -> Result<Json, No> {
    for round in 0..=most {
        let is_done = match until {
            Until::Text(text) => gate.look(&Reading::Page)?.get("text").and_then(Json::as_str).is_some_and(|page| page.contains(text.as_str())),
            Until::Reads(read, wanted) => gate.look(read)?.as_list().and_then(<[Json]>::first).is_some_and(|value| text_of(value) == *wanted),
        };
        if is_done {
            return Ok(object(vec![("result", Json::text("reached")), ("rounds", Json::Int(round.into()))]));
        }
        if round == most {
            break;
        }
        for step in steps {
            match step {
                Step::Press(keys) => gate.press(keys)?,
                Step::Click(name) => gate.click(&Which::Named(name.clone(), 0))?,
                Step::Type(name, text) => gate.write(&Which::Named(name.clone(), 0), text).map(|_| ())?,
            }
        }
        gate.pause(wait)?;
    }
    say(format!("not reached after {most} rounds"))
}

fn fill(gate: &mut Gate, fields: &[(String, String)]) -> Result<Json, No> {
    for (at, (name, text)) in fields.iter().enumerate() {
        let nth = fields[..at].iter().filter(|(other, _)| other.eq_ignore_ascii_case(name)).count() as u32;
        let stands = gate.write(&Which::Named(name.clone(), nth), text)?;
        if stands != *text {
            return say(format!("\"{name}\" now says \"{}\"", stands.chars().take(80).collect::<String>()));
        }
    }
    Ok(object(vec![("result", Json::text("filled")), ("fields", Json::Int(fields.len() as i64))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_only_data() {
        let read = |text: &str| Part::from_json(&Json::parse(text.as_bytes()).unwrap());
        let Some(Part::MergeGrid { keys, goal: 2048, .. }) = read(r#"{"merge_grid":{"read":{"drawn":".c"},"keys":["ArrowLeft","right","w","s"]}}"#) else {
            panic!()
        };
        assert_eq!(keys.map(|key| key.to_string()), ["left", "right", "w", "s"]);
        assert_eq!(
            read(r#"{"repeat":{"steps":[{"press":" "},{"click":"Next"},{"type":["Name","Ada"]}],"until":{"text":"Done"},"most":3,"wait":7}}"#),
            Some(Part::Repeat {
                steps: vec![Step::Press(key("space").unwrap()), Step::Click("Next".into()), Step::Type("Name".into(), "Ada".into())],
                until: Until::Text("Done".into()),
                most: 3,
                wait: Duration::from_millis(7)
            })
        );
        assert_eq!(read(r#"{"fill":[["Name","Ada"]]}"#), Some(Part::Fill(vec![("Name".into(), "Ada".into())])));
        for bad in [
            r#"{"merge_grid":{"read":{"drawn":".c"},"keys":["left","right","up"]}}"#,
            r#"{"merge_grid":{"read":{"drawn":".c"},"keys":["left","right","up","down"],"goal":2047}}"#,
            r#"{"merge_grid":{"read":{"drawn":".c"},"keys":["left","right","up","down"],"code":"x"}}"#,
            r#"{"merge_grid":{"read":"document.title","keys":["left","right","up","down"]}}"#,
            r#"{"repeat":{"steps":[],"until":{"text":"Done"}}}"#,
            r#"{"repeat":{"steps":[{"press":"x","click":"y"}],"until":{"text":"Done"}}}"#,
            r#"{"repeat":{"steps":[{"press":"x"}],"until":{"text":""}}}"#,
            r#"{"repeat":{"steps":[{"press":"x"}]}}"#,
            r#"{"fill":[]}"#,
            r#"{"fill":[["Name"]]}"#,
            r#"{"fill":[["a","b"]],"repeat":{}}"#,
            r#"{"other":{}}"#,
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
