//! Looks at a picture before it is used for something. Helios once took a bicycle for the car it was looking for: it had seen a small picture in a file window,
//! called it "the car image" and went on. So the model says what is in the picture without being told what is wanted, and only then it is compared.
use helios_core::{StopSignal, StopToken};
use helios_engine::{Keeper, Message, Speaker, chat::Part};
use std::{path::Path, sync::Arc};

/// Opens a picture of the user large enough to see what is in it, or three moments of a film side by side. None for everything else, and for what cannot be opened.
pub type Opens = dyn Fn(&Path) -> Option<Vec<u8>> + Send + Sync;

const WHAT: &str = "What is in this picture? If it is three pictures side by side, they are three moments of one film: say what the film shows. Name the main thing first. At most twelve words. If you are not sure, say: not sure.";
const LONGEST: u32 = 60;
const FITS: &str = r#"root ::= "yes" | "no" | "not sure""#;

#[derive(Clone)]
pub struct Looker {
    opens: Arc<Opens>,
    asks: Option<(Keeper, StopSignal)>,
}

/// What was found out about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Looked {
    /// What is in it, in words.
    pub shows: String,
    /// Whether that is what is wanted. None if that is not sure.
    pub fits: Option<bool>,
}

impl Looker {
    pub fn new(opens: Arc<Opens>) -> Self {
        Self { opens, asks: None }
    }
    /// The model that is asked. It runs on this computer, so the picture stays here.
    pub(crate) fn asking(self, keeper: Keeper, signal: StopSignal) -> Self {
        Self { asks: Some((keeper, signal)), ..self }
    }

    /// For `helios --looks`: what is seen in a file, and whether it is what is wanted, in words.
    #[cfg(debug_assertions)]
    pub fn tell(&self, keeper: Keeper, file: &Path, wish: &str) -> String {
        let signal = StopSignal::default();
        let token = signal.token();
        format!("{:?}", self.clone().asking(keeper, signal).look(file, wish, token))
    }

    /// None if nobody can look: it is no picture, or the model sees nothing.
    pub(crate) fn look(&self, file: &Path, wish: &str, stop: StopToken) -> Option<Looked> {
        let (keeper, signal) = self.asks.as_ref()?;
        keeper.model().filter(|model| model.vision.is_some())?;
        let ask = |parts: Vec<Part>, longest, rules: &str| {
            let answer = keeper.ask_by_rules(&[Message { speaker: Speaker::User, parts }], longest, rules, (signal, stop)).ok()?;
            Some(answer.text.trim().trim_matches('"').trim_end_matches('.').to_string())
        };
        let picture = (self.opens)(file)?;
        // Without what is wanted: whoever is asked "is this a car?" easily says yes.
        let shows = ask(vec![Part::Jpeg(picture), Part::Text(WHAT.into())], LONGEST, "root ::= [^\\n]+")?;
        if shows.is_empty() || shows.to_lowercase().contains("not sure") {
            return Some(Looked { shows, fits: None });
        }
        // And without the picture: only the words are compared.
        let compares = format!(
            "Somebody wants: \"{wish}\"\nA picture shows: \"{shows}\"\nIs the main thing in the picture what they want to use for that? A similar thing is not the same: a motorcycle is no car, and \
             a toy or a drawing is not the real thing. Answer yes, no or not sure."
        );
        let fits = match ask(vec![Part::Text(compares)], 4, FITS)?.as_str() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        };
        Some(Looked { shows, fits })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_engine::Model;
    use helios_test::ScriptedEngine;

    #[test]
    fn says_what_it_sees_before_it_knows_what_is_wanted() {
        for (answers, fits) in [
            (&["A bicycle on grass.", "no"][..], Some(Looked { shows: "A bicycle on grass".into(), fits: Some(false) })),
            (&["A red car on a road", "yes"], Some(Looked { shows: "A red car on a road".into(), fits: Some(true) })),
            (&["A toy car", "not sure"], Some(Looked { shows: "A toy car".into(), fits: None })),
            (&["not sure"], Some(Looked { shows: "not sure".into(), fits: None })),
        ] {
            let engine = ScriptedEngine::new(answers);
            let folder = std::env::temp_dir().join(format!("hl-{}-{}", std::process::id(), answers[0].len()));
            std::fs::create_dir_all(&folder).unwrap();
            let (keeper, signal) = (Keeper::new(Arc::new(engine.clone()), "/engine".into(), folder.clone(), |_| Ok(8192)), StopSignal::default());
            keeper.choose(Some(Model { name: "Sees".into(), weights: "/w".into(), vision: Some("/v".into()), drafter: None, repairs: vec![] }));
            let looker =
                Looker::new(Arc::new(|file: &Path| (file.extension()? == "jpeg").then(|| b"\xff\xd8".to_vec()))).asking(keeper.clone(), signal.clone());
            assert_eq!(looker.look(Path::new("/p/a.txt"), "a car edit", signal.token()), None, "no picture");
            assert_eq!(looker.look(Path::new("/p/a.jpeg"), "a car edit", signal.token()), fits);
            let asked = engine.asked.lock().unwrap().clone();
            assert!(asked[0].contains("image/jpeg") && !asked[0].contains("car edit"), "it is not told what is wanted");
            assert!(asked.get(1).is_none_or(|second| second.contains("car edit") && !second.contains("image/jpeg")));
            keeper.end();
            std::fs::remove_dir_all(folder).unwrap();
        }
    }
}
