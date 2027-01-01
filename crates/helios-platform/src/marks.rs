//! Marks that Helios draws on the screen to point at something for the user: what they are, how long they stay, how they move
//! and what of them is seen at a moment. No windows and no clock here, so all of it can be tested. A system only strokes,
//! fills and writes what `Marks::sheets` hands it.
mod draw;
mod place;
#[cfg(test)]
mod tests;

use crate::Displays;
use helios_core::{Point, Rect};
use std::sync::Arc;

/// Signs of the words beside a mark.
pub const MOST_WORDS: usize = 60;
/// Marks at once. One more takes the place of the oldest.
pub const MOST_MARKS: usize = 16;
/// Seconds a mark stays unless something else is asked, and the least and most that can be asked.
pub const LIFE: f64 = 6.0;
pub const SHORTEST: f64 = 2.0;
pub const LONGEST: f64 = 30.0;
/// Seconds in which a stroke draws itself, and in which a mark fades away after its life.
pub const DRAWS: f64 = 0.35;
pub const FADES: f64 = 0.4;
/// Seconds between two looks at the controls that marks hang on.
pub const BETWEEN_LOOKS: f64 = 0.125;
const FRAME: f64 = 1.0 / 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Ring,
    Box,
    Arrow,
    Underline,
    /// A numbered badge.
    Step(u8),
    /// Only words.
    Label,
}

/// Bright colours only: each stroke has a dark edge under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ink {
    #[default]
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    White,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    At(Point),
    Area(Rect),
    /// A control that can be asked again where it is. `key` is whatever the asker knows it by.
    Control {
        key: u64,
        now: Rect,
    },
}

/// What a look at a control found. A control that no longer exists is none at all.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub rect: Rect,
    /// False while it is covered or its window is not in front.
    pub is_seen: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub target: Target,
    pub ink: Ink,
    pub words: String,
    /// Seconds. Kept between `SHORTEST` and `LONGEST`.
    pub life: f64,
}

impl Mark {
    pub fn new(shape: Shape, target: Target) -> Self {
        Self { shape, target, ink: Ink::default(), words: String::new(), life: LIFE }
    }
    pub fn inked(mut self, ink: Ink) -> Self {
        self.ink = ink;
        self
    }
    pub fn saying(mut self, words: &str) -> Self {
        self.words = words.into();
        self
    }
    pub fn lasting(mut self, seconds: f64) -> Self {
        self.life = seconds;
        self
    }
}

/// Red, green, blue and how much it covers.
pub type Rgba = [u8; 4];

/// One thing to draw, in points on the screen, in the order given.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A line through these points with round ends and joints.
    Stroke { points: Vec<Point>, width: f64, color: Rgba },
    /// A filled rectangle with round corners.
    Fill { rect: Rect, corner: f64, color: Rgba },
    /// One line of words in the system's own font, semibold, in the middle of `at`.
    Text { at: Rect, words: String, size: f64, color: Rgba },
    /// Drawn together and then seen this much, 0 to 1, so that what lies over each other does not show while it fades.
    Group { seen: f64, items: Vec<Item> },
}

/// What one display shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub display: u32,
    /// The part of the display that the items need, so that the window can be no larger.
    pub frame: Rect,
    pub items: Vec<Item>,
}

/// Looks where what a mark points at is now. None: it is gone. It may wait for the app it asks, so it never runs on the
/// thread of the windows.
pub type Look = Box<dyn FnMut() -> Option<Place> + Send>;

/// One mark as a task asks for it.
pub struct Pointed {
    pub shape: Shape,
    pub words: String,
    /// Where it is when it is asked for.
    pub at: Place,
    pub look: Look,
}

/// How a task shows the user where something is. The windows belong to the thread of the interface, so this only hands over.
pub trait Pointing: Send + Sync {
    /// Takes the place of all marks that are up. Waits until they are on the screen, but not long. The other side is why they
    /// are not: then they do not come up later either. Never from the thread of the interface, which has to answer.
    fn show(&self, marks: Vec<Pointed>) -> Result<(), &'static str>;
    fn clear(&self);
    fn is_up(&self) -> bool;
}

/// The windows that show marks, one for each display.
pub trait Slate {
    /// Shows these sheets and nothing else. With none, no window is left on the screen.
    fn draw(&mut self, sheets: &[Sheet]);
    /// To be on for as long as any question of Helios is open, so that no words of a model lie over it or beside it: hides
    /// every mark at once, without waiting for a `draw`, and shows none until it is lifted. Their time runs on.
    ///
    /// Lifting it shows what was handed to `draw` last. A question may have stopped the thread for long, so before lifting call
    /// `Marks::follow` and `Marks::tick`: what is over or has moved is then not shown where it was.
    fn hold_back(&mut self, on: bool);
}

/// The width of a line of words in the system's font at this size.
pub type Measure = Arc<dyn Fn(&str, f64) -> f64 + Send + Sync>;

struct Entry {
    id: u32,
    mark: Mark,
    born: f64,
    /// When its life is over and it starts to fade.
    ends: f64,
    is_hidden: bool,
    is_gone: bool,
    spot: Option<place::Spot>,
}

impl Entry {
    fn target(&self) -> Rect {
        match self.mark.target {
            Target::At(at) => Rect::new(at.x, at.y, 0.0, 0.0),
            Target::Area(rect) | Target::Control { now: rect, .. } => rect,
        }
    }
}

/// The marks that are up.
pub struct Marks {
    displays: Displays,
    measure: Measure,
    reduce_motion: bool,
    entries: Vec<Entry>,
    last_id: u32,
    looked_at: f64,
    /// Something was added, moved or taken away since the places were chosen.
    is_stale: bool,
    drawn: Vec<Sheet>,
}

/// Words that the system's own questions and buttons are made of. A mark that says one of them could pass for a part of such a
/// question or change what it seems to ask. This is a short list and no more: it does not know other languages or letters that
/// only look alike. What keeps marks off Helios' own questions is `Slate::hold_back`.
const NEVER_SAID: [&str; 7] = ["allow", "password", "touch id", "touch-id", "touchid", "cancel", "install"];
/// Only as a word of its own, because it is inside "look" and "book".
const NEVER_ALONE: &str = "ok";

/// Whether a mark may say this. Not: one of the words above, more than one line, signs that are not seen, or more than
/// `MOST_WORDS` signs, because words that are cut can say something else than was meant.
pub fn may_say(words: &str) -> bool {
    let is_break = |c: char| matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}');
    let is_unseen = |c: char| matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let said = tidy(words).to_lowercase();
    !words.chars().any(|c| is_break(c) || is_unseen(c))
        && said.chars().count() <= MOST_WORDS
        && !NEVER_SAID.iter().any(|never| said.contains(never))
        && !said.split(|c: char| !c.is_alphanumeric()).any(|word| word == NEVER_ALONE)
}

/// Single spaces, no control signs.
fn tidy(words: &str) -> String {
    words.split(|c: char| c.is_whitespace() || c.is_control()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

fn is_usable(r: &Rect) -> bool {
    [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite()) && r.width >= 0.0 && r.height >= 0.0
}

impl Marks {
    pub fn new(displays: Displays, measure: Measure) -> Self {
        Self { displays, measure, reduce_motion: false, entries: vec![], last_id: 0, looked_at: f64::NEG_INFINITY, is_stale: false, drawn: vec![] }
    }

    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
    }

    /// A display was unplugged, added or moved. All places are chosen anew.
    pub fn set_displays(&mut self, displays: Displays) {
        self.displays = displays;
        self.entries.iter_mut().for_each(|entry| entry.spot = None);
        self.is_stale = true;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Gives the number by which it can be taken away again. None if nothing is shown: words that `may_say` refuses, a `Label`
    /// without words, or numbers that are no place.
    pub fn add(&mut self, mut mark: Mark, now: f64) -> Option<u32> {
        if !may_say(&mark.words) {
            return None;
        }
        mark.words = tidy(&mark.words);
        mark.life = if mark.life.is_finite() { mark.life.clamp(SHORTEST, LONGEST) } else { LIFE };
        let entry = Entry { id: self.last_id + 1, born: now, ends: now + mark.life, is_hidden: false, is_gone: false, spot: None, mark };
        if !is_usable(&entry.target()) || entry.mark.shape == Shape::Label && entry.mark.words.is_empty() {
            return None;
        }
        self.expire(now);
        if self.entries.len() >= MOST_MARKS {
            self.entries.remove(0);
        }
        self.last_id = entry.id;
        self.entries.push(entry);
        self.is_stale = true;
        Some(self.last_id)
    }

    pub fn remove(&mut self, id: u32) {
        self.entries.retain(|entry| entry.id != id);
        self.is_stale = true;
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.is_stale = true;
    }

    /// Asks where the controls are now, at most every `BETWEEN_LOOKS` seconds. Marks move with them, hide while they are not
    /// seen, and fade away when `look` finds none. The life of a mark goes on while it is hidden.
    pub fn follow(&mut self, now: f64, mut look: impl FnMut(u64) -> Option<Place>) {
        if now - self.looked_at < BETWEEN_LOOKS - 0.001 {
            return;
        }
        for entry in &mut self.entries {
            let Target::Control { key, now: at } = entry.mark.target else { continue };
            if entry.is_gone {
                continue;
            }
            self.looked_at = now;
            match look(key) {
                Some(place) if is_usable(&place.rect) => {
                    if place.rect != at || place.is_seen == entry.is_hidden {
                        entry.mark.target = Target::Control { key, now: place.rect };
                        entry.is_hidden = !place.is_seen;
                        self.is_stale = true;
                    }
                }
                _ => {
                    entry.is_gone = true;
                    entry.ends = entry.ends.min(now);
                }
            }
        }
    }

    fn fade(&self) -> f64 {
        if self.reduce_motion { 0.0 } else { FADES }
    }

    fn expire(&mut self, now: f64) {
        let (before, fade) = (self.entries.len(), self.fade());
        self.entries.retain(|entry| now < entry.ends + fade);
        self.is_stale |= self.entries.len() != before;
    }

    /// What is to be seen at this moment.
    pub fn sheets(&mut self, now: f64) -> Vec<Sheet> {
        self.expire(now);
        if std::mem::take(&mut self.is_stale) {
            place::lay_out(&mut self.entries, &self.displays, &*self.measure);
        }
        let shown = self.entries.iter().filter(|entry| !entry.is_hidden).filter_map(|entry| {
            let spot = entry.spot.as_ref()?;
            let drawn = if self.reduce_motion { 1.0 } else { ((now - entry.born) / DRAWS).clamp(0.0, 1.0) };
            let drawn = 1.0 - (1.0 - drawn).powi(3); // fast at first, then settling
            let seen = if now <= entry.ends { 1.0 } else { (1.0 - (now - entry.ends) / self.fade()).clamp(0.0, 1.0) };
            Some((entry, spot, drawn, seen))
        });
        draw::sheets(shown.collect(), &self.displays, &*self.measure)
    }

    /// When the picture changes next, or the next look is due. None while there is nothing to do.
    pub fn next_call(&self, now: f64) -> Option<f64> {
        let changes = self.entries.iter().map(|entry| {
            let is_moving = !entry.is_hidden && !self.reduce_motion && (now < entry.born + DRAWS || now >= entry.ends);
            if is_moving { now + FRAME } else { entry.ends.max(now + FRAME) }
        });
        let looks = self.entries.iter().any(|entry| !entry.is_gone && matches!(entry.mark.target, Target::Control { .. }));
        let look = looks.then(|| (self.looked_at + BETWEEN_LOOKS).max(now + FRAME));
        changes.chain(look).min_by(f64::total_cmp)
    }

    /// Draws if anything looks different than before, and says when to call again. None means: not until a mark is added.
    pub fn tick(&mut self, now: f64, slate: &mut dyn Slate) -> Option<f64> {
        let sheets = self.sheets(now);
        if sheets != self.drawn {
            slate.draw(&sheets);
            self.drawn = sheets;
        }
        self.next_call(now)
    }
}
