//! "Undo that" and "put my text back" after Helios has typed over a text: understood and done without a model, and nothing of the
//! texts is said, noted or kept.
use super::*;
use crate::screen::take_back::Back;

/// What the words name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Meant {
    /// The text, whatever was done since.
    Text,
    /// Whatever was done last.
    Last,
}

/// Only if the whole sentence says so, with polite words around it.
fn meant(words: &str) -> Option<Meant> {
    const EMPTY: [&str; 9] = ["please", "helios", "can", "could", "you", "thanks", "now", "just", "again"];
    const TEXT: [&str; 22] = [
        "put my text back",
        "put the text back",
        "put my old text back",
        "put the old text back",
        "put back my text",
        "put back the old text",
        "put my words back",
        "bring my text back",
        "bring back my text",
        "restore my text",
        "restore the old text",
        "take back what typed",
        "take back what wrote",
        "take back what typed there",
        "take that text back",
        "take your text back",
        "undo the typing",
        "undo your typing",
        "undo what typed",
        "undo what wrote",
        "undo that text",
        "undo the text",
    ];
    const LAST: [&str; 10] =
        ["undo", "undo that", "undo it", "undo this", "take that back", "take it back", "put it back", "put that back", "change it back", "change that back"];
    let words = words.to_lowercase();
    let said = words.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty() && !EMPTY.contains(word)).collect::<Vec<_>>().join(" ");
    // "Take back what you typed" has lost its "you" above.
    if TEXT.contains(&said.as_str()) { Some(Meant::Text) } else { LAST.contains(&said.as_str()).then_some(Meant::Last) }
}

impl Answers {
    /// None: the words are not about what was typed, or nothing of that is kept. Then the sentence goes the way of every other.
    pub(super) fn takes_back(&self, task: &NewTask, record: &mut Record, stop: StopToken) -> Result<Option<Phase>, Problem> {
        let Some(screen) = &self.screen else { return Ok(None) };
        let Some(meant) = meant(&task.request) else { return Ok(None) };
        let Some((old, is_last)) = screen.hand.typed_over.step() else { return Ok(None) };
        // The newest of the two is meant: a file that was changed after the typing is what "undo that" is about.
        let changed_since = lock(&self.changed_at).is_some_and(|at| at > old.at);
        if meant == Meant::Last && (!is_last || changed_since) {
            return Ok(None);
        }
        let app = old.app.name.clone();
        let not = |text: String| Phase::NotDone(text);
        let gone = || not("The field I typed in is not there any more, so I changed nothing.".into());
        let running = screen.hand.apps.running().iter().any(|one| one.pid == old.app.pid && one.id == old.app.id);
        let end = if old.was_sent() {
            not("That was sent or submitted already, so I cannot take it back.".into())
        } else if !running {
            gone()
        } else {
            let find = |name: &str| self.hands.find_app(name);
            match screen.sit(&app, &find, task, &task.request, false, stop)? {
                Sits { seat: Some(mut seat), .. } => {
                    seat.work.private = self.private();
                    match seat.take_back(&old, stop)? {
                        Back::Done => {
                            screen.hand.typed_over.done();
                            Phase::Done(format!("I took back what I typed: the text from before is in {app} again."))
                        }
                        Back::Declined => not("All right, I left the text as it is.".into()),
                        Back::Changed => not(format!("The text in {app} has changed since I typed it, so I left it as it is.")),
                        Back::Gone => gone(),
                        Back::Elsewhere => not(format!("I cannot tell that {app} still shows the place where I typed, so I changed nothing.")),
                        Back::Failed => not(format!("I could not put the old text back in {app}.")),
                    }
                }
                _ => gone(),
            }
        };
        lock(&self.talk).by_user += &format!("{}\n", task.request);
        let text = end.text();
        self.journal.note("helios", || format!("(without the model) {text}"));
        record.note(&text);
        let claim = if matches!(end, Phase::Done(_)) { Claim::Done } else { Claim::NotDone };
        self.keep(Message::new(Speaker::User, task.request.clone()), record, (text, claim), None);
        Ok(Some(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_sentence_takes_text_back() {
        for (words, meant_by_it) in [
            ("Undo that.", Some(Meant::Last)),
            ("Helios, put my text back please", Some(Meant::Text)),
            ("take back what you typed", Some(Meant::Text)),
            ("can you undo that?", Some(Meant::Last)),
        ] {
            assert_eq!(meant(words), meant_by_it, "{words}");
        }
        for words in ["undo the rename", "how do I undo that", "undo that and close the tab", "put the text back into the other file", "move them back"] {
            assert_eq!(meant(words), None, "{words}");
        }
    }
}
