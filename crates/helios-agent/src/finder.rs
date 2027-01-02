//! A small model that does one thing: it is shown the picture and told what is meant, and says where that is, or that it is not there. The
//! model that talks is good at knowing what it wants and bad at saying where that is: of 41 buttons with only a symbol on them it hit 9, and
//! this one 28. What lies at the place is judged afterwards like every other click in the picture.
use helios_core::{Json, Result, StopSignal, StopToken};
use helios_engine::{
    Keeper,
    chat::{Message, Part, Speaker},
};

pub trait Finder: Send + Sync {
    /// Whether there is a model for it. It is asked at the beginning of a task.
    fn is_there(&self) -> bool;
    /// From 0 to 1000 across and down the picture. None if it is not in it. `stop` is that of whoever asks: another program has its own, and a token says
    /// nothing to the signal of somebody else.
    fn find(&self, jpeg: &[u8], what: &str, stop: (&StopSignal, StopToken)) -> Result<Option<(u16, u16)>>;
}

/// The words these models were trained with. Others make them miss.
const ASKS: &str = "Localize an element on the GUI image according to the provided target and output a click position.\n * You must output a valid JSON \
following the format: {\"x\": integer in [0, 1000], \"y\": integer in [0, 1000]}\n * If the target is not visible on the screen, output \
{\"not_found\": true} instead.\n Your target is:\n";
const RULES: &str = r#"root ::= "{\"x\": " n ", \"y\": " n "}" | "{\"not_found\": true}"
n ::= [0-9] | [1-9] [0-9] | [1-9] [0-9] [0-9] | "1000"
"#;
const LONGEST: u32 = 40;

/// Runs on this computer only, so the picture stays here.
pub struct Pointer {
    keeper: Keeper,
}

impl Pointer {
    pub fn new(keeper: Keeper) -> Self {
        Self { keeper }
    }
}

impl Finder for Pointer {
    fn is_there(&self) -> bool {
        self.keeper.model().is_some_and(|model| model.vision.is_some())
    }
    fn find(&self, jpeg: &[u8], what: &str, stop: (&StopSignal, StopToken)) -> Result<Option<(u16, u16)>> {
        let parts = vec![Part::Jpeg(jpeg.to_vec()), Part::Text(format!("{ASKS}{what}"))];
        let answer = self.keeper.ask_by_rules(&[Message { speaker: Speaker::User, parts }], LONGEST, RULES, stop)?;
        Ok(read(&answer.text))
    }
}

/// What does not say a place clearly is none.
fn read(answer: &str) -> Option<(u16, u16)> {
    let json = Json::parse(answer.trim().as_bytes()).ok()?;
    let place = |name| json.get(name).and_then(Json::as_int).and_then(|place| u16::try_from(place).ok()).filter(|place| *place <= 1000);
    place("x").zip(place("y"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_engine::Model;
    use helios_test::ScriptedEngine;
    use std::sync::Arc;

    #[test]
    fn asks_with_the_picture_and_reads_the_place() {
        let engine = ScriptedEngine::new(&[r#"{"x": 212, "y": 7}"#, r#"{"not_found": true}"#]);
        let folder = std::env::temp_dir().join(format!("hf-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (keeper, signal) = (Keeper::new(Arc::new(engine.clone()), "/engine".into(), folder.clone(), |_| Ok(8192)), StopSignal::default());
        let pointer = Pointer::new(keeper.clone());
        assert!(!pointer.is_there(), "nobody has chosen a model");
        keeper.choose(Some(Model { name: "Deixis".into(), weights: "/w".into(), vision: Some("/v".into()), drafter: None, repairs: vec![] }));
        assert!(pointer.is_there());
        assert_eq!(pointer.find(b"picture", "the \"plus\" button", (&signal, signal.token())).unwrap(), Some((212, 7)));
        assert_eq!(pointer.find(b"picture", "the cat", (&signal, signal.token())).unwrap(), None);
        let asked = engine.asked.lock().unwrap();
        assert!(asked[0].contains("data:image/jpeg") && asked[0].contains(r#"Your target is:\nthe \"plus\" button"#), "{}", asked[0]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn half_a_place_is_none() {
        for answer in ["", "{", r#"{"x":5}"#, r#"{"x":5,"y":1001}"#, r#"{"x":-1,"y":5}"#, r#"{"not_found":true}"#, "[5,6]"] {
            assert_eq!(read(answer), None, "{answer}");
        }
    }
}
