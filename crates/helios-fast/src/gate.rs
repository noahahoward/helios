//! The only way from a controller to its window. Before every single action, in this order: was Helios stopped, does anything
//! hold it, did the user touch mouse or keyboard, was exactly this granted, and what do the rules say about what is really
//! there. The first no ends the run, and nothing comes after it.
use crate::{
    Reading,
    window::{End, Here, Leave, No, Spot, Which, Window, WindowTarget, say},
};
use helios_actions::{Action, Combo, Facts, Level, assess, text::Pieces};
use helios_core::{Hold, Json};
use helios_platform::{Input, UserEvents};
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long a look counts as what is there now.
const FRESH: Duration = Duration::from_millis(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verb {
    Press,
    Click,
    Type,
}

/// What a controller may do. Nothing in a script can make it more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub window: WindowTarget,
    pub verbs: Vec<Verb>,
    /// Exactly these, with their modifiers.
    pub keys: Vec<Combo>,
    pub actions: u32,
    pub time: Duration,
    /// Words the task has read somewhere else and the user has not said, in small letters. None if nobody has told; then every
    /// text could have some.
    pub private: Option<HashSet<String>>,
    /// A game Helios knows, on a page of its own list and in a profile without anything of the user. The keys are still only those
    /// that were granted, but what they mean there no rule has to guess.
    pub is_known_game: bool,
}
impl Grant {
    /// Looking only, with the usual limits.
    pub fn new(window: WindowTarget) -> Self {
        Self { window, verbs: vec![], keys: vec![], actions: 5_000, time: Duration::from_secs(60), private: None, is_known_game: false }
    }
    pub fn keys(mut self, keys: &[Combo]) -> Self {
        self.verbs.push(Verb::Press);
        self.keys.extend_from_slice(keys);
        self
    }
    pub fn private(mut self, words: impl IntoIterator<Item = String>) -> Self {
        self.private = Some(words.into_iter().collect());
        self
    }
    pub fn verb(mut self, verb: Verb) -> Self {
        self.verbs.push(verb);
        self
    }
}

pub struct Gate<'a> {
    window: &'a mut dyn Window,
    grant: &'a Grant,
    leave: Leave,
    user: Option<(Arc<dyn Input>, UserEvents)>,
    app: String,
    /// What has the keyboard and when that was seen, if nothing was done since.
    here: Option<(Here, Instant)>,
    has_typed: bool,
    typed: Pieces,
    over: Option<End>,
    pub start: Instant,
    pub actions: u32,
    pub looks: u32,
}

impl<'a> Gate<'a> {
    /// `user` tells of the user's own mouse and keys. None if the user does not want Helios to give way.
    pub fn new(window: &'a mut dyn Window, grant: &'a Grant, leave: &Leave, user: Option<Arc<dyn Input>>) -> Self {
        let start = Instant::now();
        let leave = leave.until(start + grant.time);
        let user = user.map(|input| {
            let now = input.user_events();
            (input, now)
        });
        let app = window.app().to_string();
        Self { window, grant, leave, user, app, here: None, has_typed: false, typed: Pieces::default(), over: None, start, actions: 0, looks: 0 }
    }

    /// Whether anything may go on. Looks at the user's hands itself, because at this speed 33 ms are many actions. Small
    /// movements of the mouse are left to `Takeover`, which knows a bumped desk from a hand.
    pub fn check(&mut self) -> Result<(), No> {
        if let Some(end) = &self.over {
            return Err(end.clone().into());
        }
        let user = |(input, before): &(Arc<dyn Input>, UserEvents)| {
            let now = input.user_events();
            (now.keys, now.buttons, now.wheel) != (before.keys, before.buttons, before.wheel)
        };
        let checked = self.leave.check();
        // A stop and the end of the time come first in what is reported.
        let checked = checked.and_then(|()| {
            if self.user.as_ref().is_some_and(user) {
                self.leave.hold(Hold::User);
                return Err(End::Held(Hold::User));
            }
            Ok(())
        });
        checked.or_else(|end| self.end(end))
    }

    /// Ends it for good. A script cannot catch this and go on.
    pub fn end<T>(&mut self, end: End) -> Result<T, No> {
        Err(self.over.get_or_insert(end).clone().into())
    }

    fn keep<T>(&mut self, result: Result<T, No>) -> Result<T, No> {
        if let Err(No::End(end)) = result { self.end(end) } else { result }
    }

    fn is_granted_window(&mut self, here: &Here) -> Result<(), No> {
        if self.window.is(&self.grant.window, here) { Ok(()) } else { self.end(End::Left(here.address.clone())) }
    }

    pub fn look(&mut self, what: &Reading) -> Result<Json, No> {
        self.check()?;
        self.looks += 1;
        // The page may change while the answer is on its way, so it is as old as the question.
        let asked = Instant::now();
        let looked = self.window.look(what, &self.leave);
        let (here, value) = self.keep(looked)?;
        self.is_granted_window(&here)?;
        self.here = Some((here, asked));
        Ok(value)
    }

    fn granted(&mut self, verb: Verb, keys: Option<&Combo>) -> Result<(), No> {
        self.check()?;
        self.here = self.here.take().filter(|_| verb == Verb::Press);
        if self.actions >= self.grant.actions {
            return self.end(End::ActionsUsed);
        }
        let is_granted = self.grant.verbs.contains(&verb) && keys.is_none_or(|keys| self.grant.keys.contains(keys));
        if is_granted { Ok(()) } else { self.end(End::NotGranted(keys.map_or_else(|| format!("{verb:?}").to_lowercase(), |keys| format!("press {keys}")))) }
    }

    fn has_private(&self) -> bool {
        self.grant.private.as_ref().is_none_or(|private| !private.is_empty())
    }

    fn assess(&mut self, action: &Action, here: &Here) -> Result<(), No> {
        self.is_granted_window(here)?;
        let facts = Facts {
            action,
            app: &self.app,
            target: here.target.as_ref(),
            drawn: None,
            drawn_around: &[],
            drawn_at_end: &[],
            is_drawing_read: false,
            is_only_drawn: false,
            wants_look: false,
            is_unsure: here.is_unsure,
            end: None,
            files: &[],
            place: None,
            save: None,
            clipboard: None,
            carries_private: match action {
                // A letter alone says nothing about the word it belongs to.
                Action::Type { text, .. } if text.trim().chars().count() == 1 => self.has_private(),
                Action::Press { keys, .. } if keys.key.chars().count() == 1 && !keys.cmd && !keys.ctrl => self.has_private(),
                Action::Type { text, .. } => self.grant.private.as_ref().is_none_or(|private| self.typed.complete(text, private)),
                _ => false,
            },
            default_button: here.default_button.as_deref(),
            default_names: &here.default_names,
            menu_is_open: false,
            nearby: &here.nearby,
            dialog: &here.dialog,
            is_half_read: here.is_half_read,
            in_dialog: here.in_dialog,
            in_web_page: true,
            page_address: Some(&here.address),
            is_known_address: false,
            // The text goes into this page and not through the keyboard, so a password read elsewhere does not matter.
            secure_input: false,
            has_typed_here: self.has_typed,
            is_beside_search: false,
            settings_page: None,
            is_own_window: false, // that means the windows with Helios' settings and questions
            is_expected_app: true,
            is_english: here.is_english,
            moves_window: false,
            stays_on_target: false,
            is_end_unknown: false,
        };
        let assessment = assess(&facts);
        if assessment.level == Level::Low {
            return Ok(());
        }
        let on = here.target.as_ref().map(|target| format!(" on \"{}\"", target.label.chars().take(80).collect::<String>())).unwrap_or_default();
        let what = match action {
            Action::Press { keys, .. } => format!("press {keys}{on}"),
            Action::Type { .. } => format!("type{on}"),
            _ => format!("click{on}"),
        };
        self.end(End::Asks { what, assessment })
    }

    pub fn press(&mut self, keys: &Combo) -> Result<(), No> {
        self.granted(Verb::Press, Some(keys))?;
        // What has the keyboard was seen in the last look, unless that is a while ago or something was done since.
        let here = match self.here.take() {
            Some((here, seen)) if seen.elapsed() < FRESH => here,
            _ => {
                let looked = self.window.look(&Reading::Keyboard, &self.leave);
                self.keep(looked)?.0
            }
        };
        if self.grant.is_known_game {
            self.is_granted_window(&here)?;
        } else {
            self.assess(&Action::Press { keys: keys.clone(), times: 1 }, &here)?;
        }
        self.check()?;
        self.actions += 1;
        let done = self.window.press(keys, &self.leave);
        self.keep(done)
    }

    fn find(&mut self, which: &Which) -> Result<Spot, No> {
        let found = self.window.find(which, &self.leave);
        let Some(spot) = self.keep(found)? else {
            return say(match which {
                Which::Id(id) => format!("there is no control {id} any more, see() again"),
                Which::Named(name, _) => format!("there is no control \"{name}\""),
            });
        };
        self.is_granted_window(&spot.here)?;
        if spot.is_disabled {
            return say("that control is switched off");
        }
        Ok(spot)
    }

    pub fn click(&mut self, which: &Which) -> Result<(), No> {
        self.granted(Verb::Click, None)?;
        let spot = self.find(which)?;
        self.assess(&Action::Click(spot.id.clone()), &spot.here)?;
        if !spot.is_free {
            return say("something else lies over that control");
        }
        self.check()?;
        self.actions += 1;
        let done = self.window.click(&spot, &self.leave);
        self.keep(done)
    }

    /// Replaces what stands in the field. What stands there afterwards.
    pub fn write(&mut self, which: &Which, text: &str) -> Result<String, No> {
        self.granted(Verb::Type, None)?;
        if text.chars().count() > 1900 || text.chars().any(|sign| sign.is_control() && sign != '\n') {
            return say("that text is too long or has signs that cannot be typed");
        }
        let spot = self.find(which)?;
        self.assess(&Action::Type { on: spot.id.clone(), text: text.into(), replace: true }, &spot.here)?;
        if !spot.here.target.as_ref().is_some_and(|target| matches!(target.role, helios_actions::Role::Field | helios_actions::Role::TextArea)) {
            return say("nothing can be written there");
        }
        self.check()?;
        self.actions += 1;
        self.has_typed = true;
        self.typed.add(text);
        let done = self.window.write(&spot, text, &self.leave);
        self.keep(done)
    }

    /// Waits, and notices a stop all the same.
    pub fn pause(&mut self, time: Duration) -> Result<(), No> {
        let end = Instant::now() + time;
        loop {
            self.check()?;
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(2)));
        }
    }

    pub fn questions(&mut self) -> Vec<String> {
        self.window.questions()
    }
}
