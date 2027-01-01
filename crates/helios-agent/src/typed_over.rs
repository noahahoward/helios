//! What Helios has typed over, so that it can be taken back: "undo that", "put my text back". One step only, in memory only, and
//! gone after half an hour, with the history, and when Helios quits. Password fields, what the rules hold to be secret and very long
//! texts are never kept. The texts go nowhere but back into the field they came from, by the same hand as all other typing.
use crate::{act::point::without_clock, scene::Scene};
use helios_actions::{text, words};
use helios_platform::{App, Element, Role, ScreenReader, WindowMark};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

const KEPT_FOR: Duration = Duration::from_secs(30 * 60);
/// Letters of a text. A longer one is not kept.
const LONGEST: usize = 20_000;

/// The one field something was typed into, found again by all of this.
#[derive(Clone)]
struct Field {
    window: WindowMark,
    role: Role,
    label: String,
    identifier: Option<String>,
    in_page: bool,
    page: String,
    /// What is around it, from the window inwards.
    around: String,
}

impl Field {
    fn of(window: WindowMark, element: &Element) -> Self {
        let Element { role, label, identifier, in_page, page, around, .. } = element.clone();
        Self { window, role, label, identifier, in_page, page, around }
    }

    fn is(&self, element: &Element) -> bool {
        (self.role, &self.label, &self.identifier, self.in_page, &self.page, &self.around)
            == (element.role, &element.label, &element.identifier, element.in_page, &element.page, &element.around)
    }
}

/// So little text is found again in many places. Then only a window with a name of its own says that it is the same one.
const TELLS_NOTHING: usize = 4;

/// What the window is called and what stands in its address, as it was after the typing. The field "Message" is the same in every
/// conversation, and this is what tells them apart.
#[derive(Clone, PartialEq)]
struct Place {
    title: String,
    address: String,
}

impl Place {
    fn of(scene: &Scene, field: &Field) -> Self {
        let title = scene.tree.window.as_ref().map_or_else(String::new, |window| without_clock(&window.title));
        // Not the typed field itself: what it holds is what changes here.
        let is_address = |one: &&Element| !one.in_page && one.role == Role::Field && !field.is(one);
        let address = scene.tree.elements.iter().find(is_address).and_then(|one| one.value.clone());
        Self { title, address: address.unwrap_or_default() }
    }
}

/// What stood in it before, and what Helios has put there.
#[derive(Clone)]
struct Texts {
    field: Field,
    place: Place,
    before: String,
    after: String,
}

/// The step that can be taken back, or the news that it cannot be.
#[derive(Clone)]
pub(crate) struct Step {
    pub app: App,
    /// None once it was sent or submitted.
    texts: Option<Texts>,
    /// The order it belongs to.
    order: u64,
    /// Nothing else was done in an app since.
    is_last: bool,
    pub at: Instant,
}

impl Step {
    pub fn was_sent(&self) -> bool {
        self.texts.is_none()
    }
    /// Whether this is the window it was typed in.
    pub fn is_window(&self, scene: &Scene) -> bool {
        scene.tree.app.pid == self.app.pid && self.texts.as_ref().is_some_and(|texts| scene.window == Some(texts.field.window))
    }
    /// Whether the window still says that it is the same page, document or conversation. One that cannot be read well says nothing.
    pub fn is_place(&self, scene: &Scene) -> bool {
        let is_told = |texts: &Texts| texts.after.chars().count() >= TELLS_NOTHING || !texts.place.title.is_empty();
        !scene.tree.is_unsure && self.texts.as_ref().is_some_and(|texts| texts.place == Place::of(scene, &texts.field) && is_told(texts))
    }
    pub fn is_field(&self, element: &Element) -> bool {
        self.texts.as_ref().is_some_and(|texts| texts.field.is(element))
    }
    /// Whether the field still holds exactly what Helios has written.
    pub fn is_untouched(&self, holds: &str) -> bool {
        self.texts.as_ref().is_some_and(|texts| texts.after == holds)
    }
    pub fn before(&self) -> &str {
        self.texts.as_ref().map_or("", |texts| &texts.before)
    }
}

#[derive(Default)]
struct Memory {
    step: Option<Step>,
    /// How often everything was forgotten. A step that began before that is not kept.
    forgotten: u64,
    /// The number of the order that is being carried out.
    order: u64,
    keeps_for: Option<Duration>,
    has_eraser: bool,
}

impl Memory {
    fn lasts(&self) -> Duration {
        self.keeps_for.unwrap_or(KEPT_FOR)
    }
    fn drop_what_is_old(&mut self) {
        let lasts = self.lasts();
        self.step.take_if(|step| step.at.elapsed() >= lasts);
    }
}

/// A field that is about to be typed over.
pub(crate) struct Typing {
    app: App,
    element: Element,
    /// None if nothing of it may be kept.
    kept: Option<(Field, String)>,
    meant: String,
    /// It ends with the return key, which sends it.
    sends: bool,
    forgotten: u64,
}

/// Never a text that is a secret, that is very long, or that is in a field for a secret.
fn may_keep(text: &str) -> bool {
    text.chars().count() <= LONGEST && text::secrets(text).is_empty()
}
fn is_for_a_secret(element: &Element) -> bool {
    std::iter::once(&element.label).chain(&element.names).chain(&element.identifier).any(|name| words::says(name, words::SECRET_FIELDS))
}

#[derive(Clone, Default)]
pub struct TypedOver(Arc<Mutex<Memory>>);

impl TypedOver {
    fn lock(&self) -> MutexGuard<'_, Memory> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// History was deleted.
    pub fn forget(&self) {
        let mut memory = self.lock();
        (memory.step, memory.forgotten) = (None, memory.forgotten + 1);
    }

    /// A new order of the user begins.
    pub(crate) fn next_order(&self) {
        let mut memory = self.lock();
        memory.order += 1;
        memory.drop_what_is_old();
    }

    /// The step that is kept, and whether it is what was done last, in this order or the one before.
    pub(crate) fn step(&self) -> Option<(Step, bool)> {
        let mut memory = self.lock();
        memory.drop_what_is_old();
        let step = memory.step.clone()?;
        let is_last = step.is_last && step.order + 1 >= memory.order;
        Some((step, is_last))
    }

    /// Before a text goes into `element`. Reads what stands there, if that may be kept at all.
    pub(crate) fn begin(&self, reader: &dyn ScreenReader, scene: &Scene, element: &Element, (text, replace): (&str, bool)) -> Typing {
        let sends = element.role != Role::TextArea && text.ends_with('\n');
        let meant = if sends { text.trim_end_matches('\n') } else { text };
        let is_asked_of_the_user = crate::needs_user::lingers(std::slice::from_ref(element));
        let is_field = matches!(element.role, Role::Field | Role::TextArea) && !is_for_a_secret(element) && !is_asked_of_the_user;
        let kept = scene.window.filter(|_| replace && !sends && is_field && may_keep(meant)).and_then(|window| {
            let before = reader.whole_text(element)?;
            // A line break in a line of text would be typed as the return key.
            let fits = element.role == Role::TextArea || !before.contains(['\n', '\r']);
            (fits && may_keep(&before)).then(|| (Field::of(window, element), before))
        });
        let forgotten = self.lock().forgotten;
        Typing { app: scene.tree.app.clone(), element: element.clone(), kept, meant: meant.into(), sends, forgotten }
    }

    /// After it, once the app has shown what came of it. `is_whole`: it was carried out, and nobody has come in between.
    /// `now`: the window after it, if it could be read.
    pub(crate) fn settle(&self, reader: &dyn ScreenReader, typing: Typing, now: Option<&Scene>, is_whole: bool) {
        let Typing { app, element, kept, meant, sends, forgotten } = typing;
        if sends {
            return self.keep(app, None, forgotten);
        }
        let Some((field, before)) = kept else { return self.clear(forgotten) };
        let Some(after) = reader.whole_text(&element) else { return self.clear(forgotten) };
        if after == before {
            return; // nothing was typed over
        }
        if !(after == meant || is_whole) || !may_keep(&after) {
            return self.clear(forgotten);
        }
        // Without the window as it is now, nobody could tell later whether it is the same place.
        let Some(now) = now.filter(|now| now.tree.app.pid == app.pid && now.window == Some(field.window)) else { return self.clear(forgotten) };
        let place = Place::of(now, &field);
        // Written twice in a row, it is the user's own text that is to come back, and not what Helios had written first.
        let own = self.lock().step.as_ref().filter(|old| old.app.pid == app.pid).and_then(|old| old.texts.clone());
        let before = own.filter(|old| old.after == before && old.field.is(&element) && old.place == place).map_or(before, |old| old.before);
        self.keep(app, Some(Texts { field, place, before, after }), forgotten);
    }

    fn clear(&self, forgotten: u64) {
        let mut memory = self.lock();
        if memory.forgotten == forgotten {
            memory.step = None;
        }
    }

    fn keep(&self, app: App, texts: Option<Texts>, forgotten: u64) {
        let mut memory = self.lock();
        if memory.forgotten != forgotten {
            return;
        }
        memory.step = Some(Step { app, texts, order: memory.order, is_last: true, at: Instant::now() });
        if !std::mem::replace(&mut memory.has_eraser, true) {
            self.erase_in_time();
        }
    }

    /// Something was sent or submitted there. It cannot be taken back, and no text of it is needed.
    pub(crate) fn sent(&self, app: App) {
        let forgotten = self.lock().forgotten;
        self.keep(app, None, forgotten);
    }

    /// Something else was done in an app, so a bare "undo that" is no longer about the typing.
    pub(crate) fn did_something_else(&self) {
        if let Some(step) = &mut self.lock().step
            && !step.was_sent()
        {
            step.is_last = false;
        }
    }

    /// It was taken back.
    pub(crate) fn done(&self) {
        self.lock().step = None;
    }

    /// Erased when its time is over, also if nobody asks for it.
    fn erase_in_time(&self) {
        let memory = Arc::downgrade(&self.0);
        thread::spawn(move || {
            loop {
                let Some(memory) = memory.upgrade().map(TypedOver) else { return };
                let left = {
                    let mut memory = memory.lock();
                    memory.drop_what_is_old();
                    let left = memory.step.as_ref().map(|step| memory.lasts().saturating_sub(step.at.elapsed()));
                    memory.has_eraser = left.is_some();
                    left
                };
                drop(memory);
                let Some(left) = left else { return };
                thread::sleep(left);
            }
        });
    }

    #[cfg(test)]
    pub(crate) fn keeps_for(&self, time: Duration) {
        self.lock().keeps_for = Some(time);
    }
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.lock().step.is_none()
    }
}
