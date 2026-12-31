//! The second, short conversation, beside whatever else the model does: whether what the microphone heard is finished and meant
//! for Helios. It has no tools and cannot act. Only the model on this computer is asked, and only if it is loaded: what is
//! overheard goes to nobody else.
use crate::journal::Journal;
use helios_core::{Json, Settings, StopSignal, StopToken};
use helios_engine::{
    Keeper, State,
    chat::{Form, Message, Speaker},
};
use std::path::PathBuf;

/// What the words were.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// A request, a question or a useful remark.
    Go,
    /// The sentence is not finished.
    Wait,
    /// Mumbling, thinking aloud, talking to somebody else.
    Ignore,
}

const KINDS: [(&str, Heard); 3] = [("go", Heard::Go), ("wait", Heard::Wait), ("ignore", Heard::Ignore)];
const LONGEST_VERDICT: u32 = 16;
/// None of the examples names an app, because a small model would choose that one.
const LISTENS: &str = r#"A microphone is open for Helios, an assistant that controls the user's computer. It hears everything in the room: also what the user says to themselves, on the phone or to other people. You get what it has just heard. Decide what that was. Reply with JSON.
go: the user wants something from Helios, asks it something it can answer or do, answers it, or says how it is doing.
wait: the sentence breaks off, the next word is missing.
ignore: everything else. The user talks to themselves, to another person or on the phone, wonders where something in the room is, comments on something they see, or only makes sounds.
Examples:
"what is the weather tomorrow" -> {"heard":"go"}
"that is not what I meant" -> {"heard":"go"}
"make it louder" -> {"heard":"go"}
"wrong window" -> {"heard":"go"}
"thank you" -> {"heard":"go"}
"open the, uh" -> {"heard":"wait"}
"and then send it to" -> {"heard":"wait"}
"look for a good" -> {"heard":"wait"}
"hmm where did I put my wallet" -> {"heard":"ignore"}
"hold on somebody is at the door" -> {"heard":"ignore"}
"have you done your homework sweetie" -> {"heard":"ignore"}
"man I need a coffee" -> {"heard":"ignore"}
"wow this thing is huge" -> {"heard":"ignore"}
"what was his name again" -> {"heard":"ignore"}
"uh well hmm" -> {"heard":"ignore"}"#;

pub struct Aside {
    keeper: Keeper,
    journal: Journal,
}

impl Aside {
    pub fn new(keeper: Keeper, settings: Settings) -> Self {
        Self { keeper, journal: Journal::new(settings) }
    }

    /// Where whole conversations go if the user has switched that on.
    pub fn with_journal(mut self, folder: PathBuf) -> Self {
        self.journal = self.journal.into_folder(folder);
        self
    }

    pub fn is_ready(&self) -> bool {
        self.keeper.state() == State::Ready
    }

    /// None if nobody can say: no model, a failure, or a stop.
    pub fn judge(&self, words: &str, stop: (&StopSignal, StopToken)) -> Option<Heard> {
        let messages = [Message::new(Speaker::System, LISTENS), Message::new(Speaker::User, format!("Heard: {}", Json::text(words)))];
        let answer = self.keeper.ask_beside(&messages, LONGEST_VERDICT, &form(), stop, &mut |_| ());
        let heard = answer.ok().and_then(|answer| {
            let json = Json::parse(answer.text.trim().as_bytes()).ok()?;
            KINDS.iter().find(|(word, _)| json.get("heard").and_then(Json::as_str) == Some(*word)).map(|(_, heard)| *heard)
        });
        // What was not meant for Helios is not kept, not even here.
        let kept = if heard == Some(Heard::Ignore) { "(something that was not for Helios)" } else { words };
        self.journal.note("microphone", || format!("{kept}\njudged: {}", heard.map_or("no answer".into(), |heard| format!("{heard:?}"))));
        heard
    }
}

fn form() -> Form {
    let words = KINDS.map(|(word, _)| format!("\"{word}\"")).join(" | ");
    let listed = KINDS.map(|(word, _)| format!("\"{word}\"")).join(",");
    Form {
        start: "{\"heard\":\"".into(),
        rules: format!("root ::= ({words}) \"\\\"}}\"\n"),
        schema: format!(r#"{{"type":"object","properties":{{"heard":{{"enum":[{listed}]}}}},"required":["heard"],"additionalProperties":false}}"#),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::StopReason;
    use helios_engine::Model;
    use helios_test::ScriptedEngine;
    use std::{
        sync::{Arc, atomic::Ordering::SeqCst},
        thread,
        time::{Duration, Instant},
    };

    struct Bench {
        engine: ScriptedEngine,
        keeper: Keeper,
        aside: Aside,
        signal: StopSignal,
        folder: PathBuf,
    }
    impl Bench {
        fn new(name: &str, beside: &[&str]) -> Self {
            let bench = Self::unloaded(name, beside);
            bench.keeper.open();
            bench.keeper.ready((&bench.signal, bench.signal.token())).unwrap();
            bench
        }
        fn unloaded(name: &str, beside: &[&str]) -> Self {
            let engine = ScriptedEngine::new(&["{}"]);
            engine.beside.lock().unwrap().extend(beside.iter().map(|text| text.to_string()));
            let folder = std::env::temp_dir().join(format!("ha-{name}-{}", std::process::id()));
            let keeper = Keeper::new(Arc::new(engine.clone()), "/engine".into(), folder.clone(), |_| Ok(16_384)).with_beside();
            keeper.choose(Some(Model { name: "Holo".into(), weights: "/w".into(), vision: None, repairs: vec![] }));
            let settings = Settings::open(&folder.join("settings.json"));
            let aside = Aside::new(keeper.clone(), settings).with_journal(folder.join("logs"));
            Self { engine, keeper, aside, signal: StopSignal::default(), folder }
        }
        fn judge(&self, words: &str) -> Option<Heard> {
            self.aside.judge(words, (&self.signal, self.signal.token()))
        }
        fn asked(&self) -> Vec<String> {
            self.engine.asked.lock().unwrap().clone()
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            self.engine.busy.store(false, SeqCst);
            self.keeper.end();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn says_what_the_words_were() {
        let b = Bench::new("judge", &[r#"{"heard":"go"}"#, r#"{"heard":"wait"}"#, r#"{"heard":"ignore"}"#, "nonsense"]);
        let said = [b.judge("open Safari"), b.judge("open the, uh"), b.judge("where did I put that"), b.judge("hm what")];
        assert_eq!(said, [Some(Heard::Go), Some(Heard::Wait), Some(Heard::Ignore), None]);
        let asked = b.asked();
        assert!(asked[1].contains("open the, uh") && asked[1].contains("\"id_slot\":1,") && asked[1].contains("grammar"), "{}", asked[1]);
        assert!(!b.folder.join("logs").exists(), "nothing is written down unless the user has asked for it");
    }

    #[test]
    fn loads_no_model_to_judge() {
        let b = Bench::unloaded("unloaded", &[r#"{"heard":"ignore"}"#]);
        assert!(!b.aside.is_ready());
        assert_eq!(b.judge("open Safari"), None);
        assert_eq!((b.keeper.state(), b.asked().len()), (State::Off, 0));
    }

    #[test]
    fn judges_while_the_model_is_busy_with_a_task() {
        let b = Bench::new("busy", &[r#"{"heard":"ignore"}"#]);
        b.engine.busy.store(true, SeqCst);
        let (keeper, signal) = (b.keeper.clone(), b.signal.clone());
        let task = thread::spawn(move || keeper.ask(&[Message::new(Speaker::User, "a long one")], 10, None, (&signal, signal.token()), &mut |_| ()));
        let end = Instant::now() + Duration::from_secs(3);
        while b.asked().is_empty() {
            assert!(Instant::now() < end);
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(b.judge("no mom I already ate"), Some(Heard::Ignore));
        assert!(!task.is_finished(), "the long one still runs");
        b.engine.busy.store(false, SeqCst);
        assert!(task.join().unwrap().is_ok());
    }

    #[test]
    fn a_stop_breaks_off_the_judging() {
        let b = Bench::new("stop", &[r#"{"heard":"go"}"#]);
        let token = b.signal.token();
        b.signal.trip(StopReason::Hotkey);
        assert_eq!(b.aside.judge("open Safari", (&b.signal, token)), None);
    }
}
