//! What Helios has typed into a search field and not seen sent off. A click that means "search" is the return key there, and until the search
//! has started nobody calls it done.
use super::*;
use crate::shortcuts;

/// What a button or a plan calls sending off a search.
const SENDS_OFF: [&str; 10] =
    ["search", "go", "find", "submit search", "search button", "start search", "run search", "see results", "show results", "view results"];
/// Names of the parameter in an address that holds what was searched for.
const SEARCHED_FOR: [&str; 8] = ["q", "s", "query", "search", "search_query", "k", "keyword", "keywords"];

pub(crate) struct Typed {
    label: String,
    in_page: bool,
    words: String,
    /// The page it was typed on, and the one that is there now. Empty in an app.
    from: String,
    page: String,
    /// What else stood in the window of an app then, and what stands there now. A list that narrows while one types has been searched.
    listed: (Vec<String>, Vec<String>),
    /// Return was pressed, or a button that sends it off.
    is_sent: bool,
    /// Nothing else has been done since.
    is_fresh: bool,
}

/// A search that was typed and has not started. It is told to the model in the name of the user, so it holds no words of a page.
pub(crate) struct Unstarted {
    /// Only if the user has said them: the model may have typed what a page told it to.
    words: Option<String>,
    /// The results on the page are seen to be those of another search. If not, nobody can say.
    pub is_seen: bool,
}
impl Unstarted {
    pub fn told(&self) -> String {
        let words = self.words.as_ref().map_or_else(|| "What was typed".into(), |words| format!("\"{words}\""));
        let results = if self.is_seen { "; the results are those of an earlier search" } else { "" };
        format!("{words} stands in the field, but the search was not started{results}.")
    }
}

/// What a click that means "search" is to do.
pub(crate) enum SendsOff {
    /// The one button of that name.
    Press(String),
    /// The return key in the field.
    Return(Action),
    /// Return was pressed already.
    Done,
}

/// What stands in the window of an app besides what can be typed into.
fn listed(scene: &Scene) -> Vec<String> {
    scene.tree.elements.iter().filter(|element| !element.in_page && element.role != Role::Field).map(|element| element.label.clone()).collect()
}

fn means_sending_off(label: &str) -> bool {
    let label = clean(label).trim().trim_end_matches(['.', '…']).to_lowercase();
    SENDS_OFF.contains(&label.as_str())
}

/// What the address says was searched for.
pub(crate) fn searched_for(page: &str) -> Option<String> {
    let (_, _, query) = shortcuts::parts(page)?;
    let value = query.iter().find(|(name, _)| SEARCHED_FOR.contains(name))?.1;
    let value = crate::sites::decoded(value)?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!value.is_empty()).then_some(value)
}

impl Typed {
    /// Only a search field: what is typed into a form for a comment or an order is none of this, and nor is the address line of a browser.
    pub fn begin(scene: &Scene, field: &Element, typed: &str) -> Option<Self> {
        let is_search = field.role == Role::Field
            && (field.is_search || field.label.to_lowercase().contains("search"))
            && (field.in_page || Group::of(&scene.tree.app.id.0) != Some(Group::Browser));
        let words = typed.trim().to_string();
        let page = scene.page_in_front().to_string();
        (is_search && !words.is_empty()).then(|| Self {
            label: field.label.clone(),
            in_page: field.in_page,
            words,
            from: page.clone(),
            page,
            listed: (listed(scene), listed(scene)),
            is_sent: typed.ends_with('\n'),
            is_fresh: true,
        })
    }

    pub fn see(&mut self, scene: &Scene) {
        if !scene.page_in_front().is_empty() && !scene.is_loading() {
            self.page = scene.page_in_front().into();
        }
        if !self.in_page {
            self.listed.1 = listed(scene);
        }
    }

    /// Something was done after the typing. False: it is forgotten.
    pub fn then(&mut self, pressed: Option<&Element>, action: &Action, verdict: &Verdict) -> bool {
        if matches!(verdict, Verdict::Refused | Verdict::Declined) {
            return true;
        }
        let has_worked = matches!(verdict, Verdict::Confirmed | Verdict::Unexpected);
        match action {
            Action::Look(_) | Action::Wait { .. } | Action::Hover(_) | Action::Scroll { .. } => true,
            Action::Press { keys, .. } if keys.key == "return" => {
                self.is_sent = true;
                true
            }
            Action::Click(_) => match pressed {
                Some(pressed) if pressed.role == Role::Field && pressed.label == self.label => true,
                Some(pressed) if means_sending_off(&pressed.label) => {
                    self.is_sent |= has_worked;
                    true
                }
                // In an app, what was chosen of a list that narrows while one types has been found.
                _ => {
                    self.is_fresh = false;
                    self.in_page || !has_worked
                }
            },
            _ => {
                self.is_fresh = false;
                true
            }
        }
    }

    /// Whether it still stands there unsent, as far as anybody can tell.
    pub fn unstarted(&self, by_user: &str) -> Option<Unstarted> {
        let old = searched_for(&self.page).filter(|old| !old.eq_ignore_ascii_case(&self.words));
        let is_old = old.is_some() && old == searched_for(&self.from);
        let is_still = self.in_page || !self.listed.0.is_empty() && self.listed.0 == self.listed.1;
        let is_waiting = !self.is_sent && is_still && self.page == self.from && searched_for(&self.page).is_none();
        let is_theirs = shortcuts::run(&shortcuts::said(by_user), &self.words).is_some();
        (is_old || is_waiting).then(|| Unstarted { words: is_theirs.then(|| self.words.clone()), is_seen: is_old })
    }
}

impl Seat<'_> {
    /// For a click on something with this name, right after a search was typed. None: it is a click like any other.
    pub(crate) fn sends_off(&self, label: &str) -> Option<SendsOff> {
        let typed = self.typed.as_ref().filter(|typed| typed.is_fresh && means_sending_off(label))?;
        if typed.is_sent {
            return Some(SendsOff::Done);
        }
        let scene = self.scene()?;
        let editable = scene.choices().editable;
        let buttons: Vec<String> = self.all_named_exactly(label).into_iter().filter(|id| !editable.contains(id)).collect();
        if let [one] = &buttons[..] {
            return Some(SendsOff::Press(one.clone()));
        }
        // The field itself, as it is now: it has the words, and the keyboard is not anywhere else.
        let is_it = |element: &Element| element.role == Role::Field && element.in_page == typed.in_page && element.label == typed.label;
        let has_keyboard = |element: &&Element| element.states.contains(&State::Focused);
        let field = editable
            .iter()
            .find(|id| scene.element(id).is_some_and(|element| is_it(element) && element.value.as_deref().is_some_and(|value| value.trim() == typed.words)))?;
        let is_elsewhere = scene.tree.elements.iter().find(has_keyboard).is_some_and(|other| !is_it(other));
        // Writing it once more with a line break is the return key in that very field, and judged as that.
        (!is_elsewhere).then(|| SendsOff::Return(Action::Type { on: field.clone(), text: format!("{}\n", typed.words), replace: true }))
    }

    /// A click was answered with "done already", which presses nothing. It still counts as a step, and the next one is a click like any other.
    pub(crate) fn sent_already(&mut self) {
        if let Some(typed) = &mut self.typed {
            typed.is_fresh = false;
        }
        self.steps += 1;
        self.failures += if self.last_wrong.as_deref() == Some(SENT_ALREADY) { SAME_AGAIN } else { 1 };
        self.last_wrong = Some(SENT_ALREADY.into());
        (self.last, self.pressed_role) = (None, None);
    }

    /// What was typed into a search field for this order and has not started.
    pub(crate) fn unstarted(&self) -> Option<Unstarted> {
        self.typed.as_ref().filter(|_| goes_there(&self.work.by_user))?.unstarted(&self.work.by_user)
    }
}
