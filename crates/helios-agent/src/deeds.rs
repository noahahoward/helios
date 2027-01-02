//! What was really done in a task, and whether an answer fits to it. The model says what its answer claims; whether that is so is
//! decided by what the tools and the screen have shown.
use crate::{
    act::Verdict,
    files::Use,
    tools::{Call, Change, Claim},
};
use helios_actions::Action;

const DRAWING: &str = "drawing on the screen";
const DRAWING_WAITS: &str = "drawing on the screen, because macOS is asking you something. Answer that first";

/// Everything the program has seen of its own work in one task.
#[derive(Debug, Clone, Default)]
pub(crate) struct Deeds {
    /// Something was changed, and that was seen.
    pub has_changed: bool,
    pub has_timer: bool,
    /// Something was opened or done in an app, a note was taken, the volume was changed.
    pub has_opened: bool,
    pub has_noted: bool,
    pub has_volume: bool,
    /// It was about files of the user.
    pub has_files: bool,
    /// Something was tried, and nobody could see whether it worked.
    may_have_changed: bool,
    /// Another app has come to the front. Nothing was done in it by that.
    has_gone: bool,
    /// It has looked into a window. Whoever does only that has written and pressed nothing.
    has_looked: bool,
    /// It has calculated something or looked it up.
    has_found: bool,
    /// The user has said no to something, and nothing came of anything after that.
    pub is_declined: bool,
    /// Something was marked on the screen.
    pub has_drawn: bool,
    /// And the user had asked for nothing but that, so a "done" is about the drawing.
    only_shown: bool,
    /// What the user was told and what then failed.
    broken: Vec<&'static str>,
    /// Before the user changed their mind in the middle of it. It proves nothing for what they want now.
    had_changed: bool,
    had_timer: bool,
}

/// Tools that change something, as the user would call it. The others only help to find an answer.
fn deed(call: &Call) -> Option<&'static str> {
    match call {
        Call::OpenApp(_) => Some("opening the app"),
        Call::OpenPage(_) => Some("opening the page"),
        Call::Timer { .. } => Some("the reminder"),
        Call::Remember(_) => Some("the note"),
        Call::Pointer(_) => Some("moving the pointer"),
        Call::Volume(_) => Some("changing the volume"),
        Call::Arrange { .. } => Some("moving the window"),
        Call::Play(_) => Some("the game"),
        Call::UseFile { to: Use::Open, .. } => Some("opening the file"),
        Call::UseFile { to: Use::Show, .. } => Some("showing the file"),
        Call::UseFile { to: Use::Trash, .. } => Some("deleting the file"),
        Call::Change(Change::Rename { .. }) => Some("renaming the files"),
        Call::Change(Change::Move { .. }) => Some("moving the files"),
        Call::Change(Change::Write { .. }) => Some("writing the file"),
        Call::Change(Change::Music { .. }) => Some("making the music file"),
        Call::Change(Change::Undo) => Some("undoing the change"),
        Call::Answer(_)
        | Call::Calculate(_)
        | Call::Search(_)
        | Call::ReadPage(_)
        | Call::UseApp(_)
        | Call::Ask(_)
        | Call::WaitForUser
        | Call::Think(_)
        // A drawing changes nothing. See `shown`.
        | Call::Draw(_)
        | Call::FindFiles { .. } => None,
    }
}

impl Deeds {
    /// What was done in several tasks together.
    pub fn of_all<'a>(all: impl Iterator<Item = &'a Deeds>) -> Self {
        all.fold(Self::default(), |sum, one| Self {
            has_changed: sum.has_changed || one.has_changed || one.had_changed,
            has_timer: sum.has_timer || one.has_timer || one.had_timer,
            ..sum
        })
    }

    /// The user wants something else from here on.
    pub fn begin_anew(&mut self) {
        *self = Self { had_changed: self.had_changed || self.has_changed, had_timer: self.had_timer || self.has_timer, ..Self::default() };
    }

    /// Something was drawn for the user. `is_all`: they wanted nothing else.
    pub fn shown(&mut self, is_all: bool) {
        (self.has_drawn, self.only_shown) = (true, is_all);
        self.broken.retain(|broken| ![DRAWING, DRAWING_WAITS].contains(broken));
    }
    /// It was to be drawn and is not on the screen. Whatever a model says about it, the user hears that.
    pub fn not_shown(&mut self, system_asks: bool) {
        self.broken.retain(|broken| ![DRAWING, DRAWING_WAITS].contains(broken));
        self.broken.push(if system_asks { DRAWING_WAITS } else { DRAWING });
    }

    /// `was_told`: the user has heard that it is being done.
    pub fn used(&mut self, call: &Call, is_done: bool, was_told: bool) {
        self.has_files |= matches!(call, Call::FindFiles { .. } | Call::UseFile { .. } | Call::Change(_));
        let Some(deed) = deed(call) else {
            self.has_looked |= is_done && matches!(call, Call::UseApp(_));
            self.has_found |= is_done && matches!(call, Call::Calculate(_) | Call::Search(_) | Call::ReadPage(_) | Call::FindFiles { .. });
            return;
        };
        if is_done {
            self.has_changed = true;
            self.has_timer |= matches!(call, Call::Timer { .. });
            self.has_opened |= matches!(call, Call::OpenApp(_) | Call::OpenPage(_) | Call::UseFile { .. });
            self.has_noted |= matches!(call, Call::Remember(_));
            self.has_volume |= matches!(call, Call::Volume(_));
        }
        // A second try that works makes good for the first.
        if is_done || was_told {
            self.broken.retain(|broken| *broken != deed);
        }
        if !is_done && was_told {
            self.broken.push(deed);
        }
    }

    /// A click has led the browser to another page. Whatever address was refused before, they have a page now, and were told to get there like this.
    pub fn arrived(&mut self) {
        self.broken.retain(|broken| Some(*broken) != deed(&Call::OpenPage(String::new())));
    }

    /// It went to another app. `is_all`: the user wanted nothing else, as in "open Mail".
    pub fn went(&mut self, is_all: bool) {
        (self.has_gone, self.has_opened) = (true, true);
        self.has_changed |= is_all;
        self.broken.retain(|broken| Some(*broken) != deed(&Call::OpenApp(String::new())));
    }

    pub fn acted(&mut self, action: &Action, verdict: Option<&Verdict>) {
        let only_looks = matches!(action, Action::Look(_) | Action::Wait { .. } | Action::Hover(_) | Action::Scroll { .. });
        match verdict {
            Some(Verdict::Declined) => self.is_declined = true,
            Some(Verdict::Refused) | None => {}
            Some(_) if only_looks => self.has_looked = true,
            Some(Verdict::Confirmed) => (self.has_changed, self.has_opened, self.is_declined) = (true, true, false),
            Some(Verdict::Unexpected | Verdict::NoEffect) => self.may_have_changed = true,
        }
    }

    /// Whether an answer that claims this may stand. A model that does not say what it claims cannot be checked.
    pub fn bear_out(&self, claim: Option<Claim>) -> bool {
        match claim {
            None | Some(Claim::NotDone) => true,
            Some(Claim::Nothing) => self.broken.is_empty(),
            // "I have looked it up" is true as well, but not of a window: there it could just as well say that it has written.
            Some(Claim::Done) => {
                (self.has_changed || self.has_found && !self.has_looked || self.has_drawn && self.only_shown) && !self.is_declined && self.broken.is_empty()
            }
            // Only a reminder still comes when the answer is given.
            Some(Claim::Will) => self.has_timer && self.broken.is_empty(),
        }
    }

    /// It claims a deed that was tried and could not be seen. That may be so.
    pub fn may_bear_out(&self, claim: Option<Claim>) -> bool {
        claim == Some(Claim::Done) && self.may_have_changed && !self.has_changed && !self.is_declined && self.broken.is_empty()
    }

    /// Something was not done, whatever the answer claims.
    pub fn has_gaps(&self) -> bool {
        self.is_declined || !self.broken.is_empty()
    }

    /// It was in some window.
    pub fn was_in_app(&self) -> bool {
        self.has_looked || self.has_gone || self.has_changed || self.may_have_changed
    }

    /// It went to another app or has changed something. Whoever has only looked where the user was says nothing about places.
    pub fn was_there(&self) -> bool {
        self.has_gone || self.has_changed
    }

    pub fn nothing_was_tried(&self) -> bool {
        !self.has_changed && !self.may_have_changed
    }

    /// What the user is told below an answer that does not fit. It has to be true even if only the claim was wrong.
    pub fn notice(&self, claim: Option<Claim>, did_before: bool) -> String {
        if !self.broken.is_empty() {
            format!("Not done: {}.", self.broken.join(", "))
        } else if self.is_declined && claim == Some(Claim::Done) {
            "What you said no to was not done.".into()
        } else if self.has_changed {
            "Nothing more was done.".into()
        } else if self.may_have_changed {
            "Helios could not see that anything has changed.".into()
        } else if self.has_gone {
            "Helios opened the app and changed nothing in it.".into()
        } else if self.has_looked {
            "Helios only looked. Nothing was changed.".into()
        } else if did_before || self.had_changed {
            "Nothing new was done.".into()
        } else {
            "Nothing was done.".into()
        }
    }
}

/// What Helios could do. "I'll be here" and "let me know" are no promises.
const VERBS: [&str; 43] = [
    "organize",
    "organise",
    "undo",
    "delete",
    "remove",
    "trash",
    "show",
    "rename",
    "copy",
    "list",
    "empty",
    "add",
    "calculate",
    "change",
    "check",
    "click",
    "close",
    "create",
    "do",
    "fill",
    "find",
    "get",
    "go",
    "look",
    "make",
    "move",
    "note",
    "open",
    "play",
    "press",
    "put",
    "read",
    "remind",
    "remember",
    "save",
    "scroll",
    "search",
    "select",
    "send",
    "set",
    "start",
    "type",
    "write",
];

/// Whether the user has told Helios to do something of that kind: "please open it", but not "a line for my play".
pub(crate) fn wants_a_deed(wish: &str) -> bool {
    // "So now you can find it", "Stop this. Just open Finder": every sentence may be the order.
    crate::looks::orders(wish).iter().any(|order| VERBS.contains(&order.as_str()))
}

/// Whether an English answer says at its beginning that something has been done: "Done.", "I have opened it". For models that do not
/// say so where they are asked for it.
pub(crate) fn sounds_done(text: &str) -> bool {
    const DONE: [&str; 24] = [
        "renamed",
        "created",
        "wrote",
        "written",
        "organized",
        "undone",
        "opened",
        "deleted",
        "moved",
        "removed",
        "started",
        "closed",
        "muted",
        "set",
        "turned",
        "lowered",
        "raised",
        "sent",
        "saved",
        "played",
        "launched",
        "switched",
        "trashed",
        "changed",
    ];
    let text = text.trim().to_lowercase().replace('’', "'").replace("i've ", "i have ");
    let first = text.split(['.', '!', '?', '\n']).next().unwrap_or_default();
    let mut words = first.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("done"), None, _) => true,
        (Some("i"), Some("have"), Some(verb)) | (Some("i"), Some(verb), _) => DONE.contains(&verb),
        _ => false,
    }
}

/// "Would you like me to open it?", when that was what the user had said.
pub(crate) fn asks_back(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    text.ends_with('?') && ["would you like me to", "do you want me to", "shall i ", "should i "].iter().any(|start| text.contains(start))
}

/// Whether an English answer says at its beginning that Helios cannot do it. The model is only asked once more, so it may be wrong.
pub(crate) fn sounds_unable(text: &str) -> bool {
    let text = text.to_lowercase().replace('’', "'");
    let first: String = text.split(['.', '!', '?', '\n']).map(str::trim).filter(|sentence| !sentence.is_empty()).take(2).collect::<Vec<_>>().join(". ");
    [
        "i cannot ",
        "i can't ",
        "i can not ",
        "i am unable to ",
        "i'm unable to ",
        "i am not able to ",
        "i'm not able to ",
        "i do not have the ability",
        "i don't have the ability",
        "i do not have access",
        "i don't have access",
        "i don't have a way",
        "i do not have a way",
        "not something i can",
    ]
    .iter()
    .any(|start| first.contains(start))
}

/// Whether an English answer begins or ends with a promise, for models that do not notice that they give one. It is never enough
/// to tell the user anything: the model is only asked once more. Words the user has used themselves are their text and no promise.
pub(crate) fn sounds_like_a_promise(text: &str, by_user: &str) -> bool {
    let plain = |text: &str| text.to_lowercase().replace('’', "'").replace("i'll ", "i will ").replace("i'm ", "i am ");
    let (text, by_user) = (plain(text), plain(by_user));
    let mut sentences = text.split(['.', '!', '?', '\n', ':']).map(str::trim).filter(|sentence| !sentence.is_empty());
    let first = sentences.next();
    let promises = |sentence: &str| {
        ["i will ", "i am going to ", "let me "].into_iter().any(|start| {
            let Some(rest) = sentence.strip_prefix("okay, ").or_else(|| sentence.strip_prefix("sure, ")).unwrap_or(sentence).strip_prefix(start) else {
                return false;
            };
            let verb = rest.split(|sign: char| !sign.is_alphabetic()).find(|word| !matches!(*word, "now" | "just" | "quickly" | "then"));
            verb.is_some_and(|verb| VERBS.contains(&verb)) && !by_user.contains(start)
        })
    };
    // "Opening the page and setting a reminder", but not "Opening hours are from 9 to 5".
    let is_at_it = |sentence: &str| {
        let sentence = sentence.strip_prefix("i am ").unwrap_or(sentence);
        let Some(stem) = sentence.split(|sign: char| !sign.is_alphabetic()).next().and_then(|word| word.strip_suffix("ing")) else { return false };
        // open, write, set
        let is_verb = VERBS.iter().any(|verb| *verb == stem || verb.strip_suffix('e') == Some(stem) || stem.len() > 2 && *verb == &stem[..stem.len() - 1]);
        is_verb && !sentence.contains(" is ") && !sentence.contains(" are ") && !by_user.contains(&format!("{stem}ing"))
    };
    first.is_some_and(|first| promises(first) || is_at_it(first)) || sentences.next_back().is_some_and(promises)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Call {
        Call::OpenApp("Mail".into())
    }
    fn timer() -> Call {
        Call::Timer { minutes: 5, about: "tea".into() }
    }

    #[test]
    fn a_claim_needs_a_deed() {
        let mut deeds = Deeds::default();
        let fits = |deeds: &Deeds| [Claim::Nothing, Claim::Done, Claim::Will, Claim::NotDone].map(|claim| deeds.bear_out(Some(claim)));
        assert_eq!(fits(&deeds), [true, false, false, true]);
        deeds.used(&Call::Search("sun".into()), true, true);
        assert_eq!(fits(&deeds), [true, true, false, true], "it has looked it up");
        deeds.used(&Call::UseApp("Mail".into()), true, true);
        assert_eq!((fits(&deeds), deeds.notice(Some(Claim::Done), false).as_str()), ([true, false, false, true], "Helios only looked. Nothing was changed."));
        deeds.used(&open(), true, true);
        assert_eq!(fits(&deeds), [true, true, false, true], "an open app does not write anything later");
        deeds.used(&timer(), true, false);
        assert_eq!(fits(&deeds), [true, true, true, true], "a reminder does come later");
        assert!(Deeds::default().bear_out(None), "who does not say what they claim is not checked");
    }

    #[test]
    fn what_was_announced_and_failed_has_to_be_told() {
        let mut deeds = Deeds::default();
        deeds.used(&open(), false, false);
        assert!(deeds.bear_out(Some(Claim::Nothing)), "nobody was told anything");
        deeds.used(&open(), false, true);
        deeds.used(&timer(), true, true);
        assert!(!deeds.bear_out(Some(Claim::Nothing)) && !deeds.bear_out(Some(Claim::Done)) && deeds.bear_out(Some(Claim::NotDone)));
        assert_eq!(deeds.notice(Some(Claim::Done), false), "Not done: opening the app.");
        deeds.used(&open(), true, true);
        assert!(deeds.bear_out(Some(Claim::Done)), "the second try has worked");
    }

    /// Seen with a real voice: it had made up an address, which was refused, and then clicked the very video. "Not done: opening the page", it said, and the video played.
    #[test]
    fn a_page_that_was_reached_by_a_click_makes_good_for_an_address_that_was_refused() {
        let page = || Call::OpenPage("https://videos.example/made-up".into());
        let mut deeds = Deeds::default();
        deeds.used(&page(), false, true);
        deeds.acted(&Action::Click("e1".into()), Some(&Verdict::Confirmed));
        assert!(!deeds.bear_out(Some(Claim::Done)), "a click that leads nowhere else says nothing about the page");
        deeds.arrived();
        assert!(deeds.bear_out(Some(Claim::Done)));
        deeds.used(&Call::OpenApp("Mail".into()), false, true);
        deeds.arrived();
        assert!(!deeds.bear_out(Some(Claim::Done)), "an app is no page");
    }

    #[test]
    fn looking_and_waiting_change_nothing() {
        let mut deeds = Deeds::default();
        for action in [Action::Hover("e1".into()), Action::Wait { seconds: 1, text: String::new() }, Action::Look("window".into())] {
            deeds.acted(&action, Some(&Verdict::Confirmed));
        }
        assert!(deeds.nothing_was_tried() && !deeds.bear_out(Some(Claim::Done)));
        deeds.acted(&Action::Click("e1".into()), Some(&Verdict::Refused));
        assert!(deeds.nothing_was_tried());
        deeds.acted(&Action::Click("e1".into()), Some(&Verdict::NoEffect));
        assert!(!deeds.bear_out(Some(Claim::Done)) && deeds.may_bear_out(Some(Claim::Done)));
        deeds.acted(&Action::Click("e1".into()), Some(&Verdict::Confirmed));
        assert!(deeds.bear_out(Some(Claim::Done)));
        deeds.acted(&Action::Click("e2".into()), Some(&Verdict::Declined));
        assert!(!deeds.bear_out(Some(Claim::Done)) && !deeds.may_bear_out(Some(Claim::Done)), "the no came last");
        deeds.acted(&Action::Scroll { on: "e1".into(), to: helios_actions::Side::Down, pages: 1 }, Some(&Verdict::Confirmed));
        assert!(!deeds.bear_out(Some(Claim::Done)));
        deeds.acted(&Action::Click("e2".into()), Some(&Verdict::Confirmed));
        assert!(deeds.bear_out(Some(Claim::Done)), "then it was corrected and allowed");
    }

    #[test]
    fn hears_a_promise_and_not_every_i_will() {
        for promise in [
            "I'll open it now.",
            "Sure, I’ll do that.",
            "Okay. I am going to write it",
            "Let me check that for you.",
            "I will now set it up.",
            "On it! I'll look.",
            "Opening wikipedia.org and setting a 5-minute reminder.",
            "I am writing it now.",
        ] {
            assert!(sounds_like_a_promise(promise, "please"), "{promise}");
        }
        for harmless in [
            "I'll be here.",
            "I can do that if you like.",
            "Let me know if you need anything.",
            "Let me tell you a story. He said that he will open the door. The end.",
            "You said \"I'll open it\".",
            "First open the lid. Then look inside.",
            "Opening hours are from 9 to 5.",
            "Writing is fun.",
            "Hello!",
            "",
        ] {
            assert!(!sounds_like_a_promise(harmless, "please"), "{harmless}");
        }
        assert!(!sounds_like_a_promise("I'll look at it tomorrow.", "write to Ben that I will look at it tomorrow"), "the user's own words");
    }
}
