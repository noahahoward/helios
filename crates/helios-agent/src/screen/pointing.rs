//! Marks on the window a model has seen, for a user who asked to be shown. What the model names is found as a click finds
//! it, nothing is pressed, and each mark can ask where its control is now.
use super::{Aim, Seat, aim_among};
use crate::{
    scene::Scene,
    tools::{self, Wanted, Where},
};
use helios_actions::{Action, Role, text::clean};
use helios_core::{Hold, Point, Rect};
use helios_platform::{
    App, Element, Vault,
    marks::{Look, Place, Pointed, Shape, may_say},
};

/// Nothing is drawn beside a question of the system.
pub(crate) const SYSTEM_ASKS: &str = "macOS is asking the user something. Nothing can be drawn until that is answered.";
/// The box around a place that is no control, in points.
const SPOT: f64 = 32.0;
/// So many lists and areas around a control are asked whether it is still in view.
const MOST_AROUND: usize = 3;

/// What is to be handed to the windows.
pub(crate) struct Drawing {
    pub marks: Vec<Pointed>,
    /// For the model.
    pub line: String,
    /// What was shown first, but only in words the user has said themselves. It goes into the history.
    pub name: Option<String>,
}

/// What one mark hangs on.
struct Aimed {
    app: App,
    element: Option<Element>,
    rect: Rect,
    around: Vec<Element>,
}

fn spot(at: Point) -> Rect {
    Rect::new(at.x - SPOT / 2.0, at.y - SPOT / 2.0, SPOT, SPOT)
}

fn shares_a_word(one: &str, other: &str) -> bool {
    let known = super::telling(other);
    super::telling(one).iter().any(|word| known.contains(word))
}

/// Whether these words say nothing that does not stand on the control already.
fn only_repeats(words: &str, label: &str) -> bool {
    let (said, known) = (super::telling(words), super::telling(label));
    !said.is_empty() && said.iter().all(|word| known.contains(word))
}

/// The lists and areas the control lies in. What is scrolled out of one of them is not seen, although its window is.
fn around(scene: &Scene, id: &str) -> Vec<Element> {
    let elements = &scene.tree.elements;
    let Some(place) = (0..elements.len()).find(|place| scene.id_at(*place) == id) else { return vec![] };
    let mut depth = elements[place].depth;
    let mut found = vec![];
    for element in elements[..place].iter().rev() {
        if element.depth >= depth {
            continue;
        }
        depth = element.depth;
        if matches!(element.role, Role::Area | Role::List | Role::Table) && found.len() < MOST_AROUND {
            found.push(element.clone());
        }
    }
    found
}

impl Seat<'_> {
    /// All of them or none: half of a way of numbered steps would lead somewhere else. The other side is why not.
    pub(crate) fn point_at(&self, wanted: &[Wanted]) -> Result<Drawing, String> {
        let Some((scene, ..)) = &self.now else { return Err("there is no window to draw on.".into()) };
        let hand = &self.screen.hand;
        if hand.arbiter.current() == Some(Hold::Locked) {
            return Err("the screen is locked.".into());
        }
        if hand.around.system_asks() {
            return Err(SYSTEM_ASKS.into());
        }
        let (mut marks, mut told, mut name, mut steps) = (vec![], vec![], None, 0);
        for one in wanted {
            let aimed = self.find(scene, &one.at)?;
            let is_its_window = aimed.app.pid == scene.tree.app.pid;
            if hand.is_out_of_reach(&aimed.app) || hand.vault_now(&aimed.app) != Vault::No || is_its_window && scene.tree.has_vault {
                return Err("nothing is drawn where passwords are kept.".into());
            }
            let says = aimed.element.as_ref().map(|element| element.label.clone()).unwrap_or_default();
            // Never words that could pass for a part of a question of the system. And "Total" beside the total tells nobody anything.
            let words = if may_say(&one.words) && !only_repeats(&one.words, &says) { one.words.clone() } else { String::new() };
            let shape = match one.shape {
                Shape::Step(_) => {
                    steps += 1;
                    Shape::Step(steps)
                }
                Shape::Label if words.trim().is_empty() => Shape::Box,
                shape => shape,
            };
            let called = aimed.element.as_ref().map(|element| clean(&element.label).chars().take(60).collect::<String>()).unwrap_or_default();
            if name.is_none() && !called.trim().is_empty() && may_say(&called) && tools::is_said(&called, &self.work.by_user) {
                name = Some(called.clone());
            }
            let mut look = self.look_at(aimed);
            let at = look().ok_or("what you marked is gone. Look at the screen as it is now.")?;
            told.push(if called.is_empty() { "a place in the picture".into() } else { format!("\"{called}\"") });
            marks.push(Pointed { shape, words, at, look });
        }
        let line = format!("Drawn on the screen at {}. Nothing was pressed. Now say it in words.", told.join(", "));
        Ok(Drawing { marks, line, name })
    }

    fn find(&self, scene: &Scene, at: &Where) -> Result<Aimed, String> {
        let control = |id: &str| {
            let element = scene.element(id).ok_or_else(|| format!("there is no {} in the list.", clean(id)))?;
            let app = scene.other(id).map_or(&scene.tree.app, |(app, _)| app);
            Ok(Aimed { app: app.clone(), rect: element.frame, around: around(scene, id), element: Some(element.clone()) })
        };
        let place = |x: u16, y: u16| {
            let view = scene.view.as_ref().ok_or("there is no picture, so only what is in the list can be marked.")?;
            let at = view.place(x, y);
            let hand = &self.screen.hand;
            // In a picture of the whole screen something of another app may lie there.
            let app = match hand.around.owner_at(at) {
                Some(owner) if view.is_screen && owner != scene.tree.app.pid => hand.apps.running().into_iter().find(|app| app.pid == owner),
                None if view.is_screen => None,
                _ => Some(scene.tree.app.clone()),
            };
            let app = app.ok_or("nobody knows what lies at that place.")?;
            let element = (app.pid == scene.tree.app.pid).then(|| scene.pressable_at(at)).flatten().cloned();
            let rect = element.as_ref().map_or_else(|| spot(at), |element| element.frame);
            Ok(Aimed { app, element, rect, around: vec![] })
        };
        match at {
            Where::Place { x, y } => place(*x, *y),
            Where::Control { label, on } => {
                control(on)?;
                // The name counts before the number, as for a click. Everything that is listed can be pointed at.
                match aim_among(scene, &Action::Click(on.clone()), Some(label), &scene.choices().any) {
                    Aim::Right => control(on),
                    Aim::At(Action::Click(other)) => control(&other),
                    Aim::At(Action::ClickAt { x, y }) => place(x, y),
                    Aim::At(_) => control(on),
                    // "Print the report" for the button "Print". Nothing is pressed here, so one word that stands on it is enough.
                    Aim::Wrong(_) if scene.element(on).is_some_and(|element| shares_a_word(label, &element.label)) => control(on),
                    Aim::Wrong(why) => Err(why.trim_start_matches("not done: ").to_string()),
                }
            }
        }
    }

    /// Asks where it is now and whether it can be seen there.
    fn look_at(&self, aimed: Aimed) -> Look {
        let hand = &self.screen.hand;
        let (reader, surroundings, own) = (hand.reader.clone(), hand.around.clone(), hand.own_pid);
        let Aimed { app, element, rect, around } = aimed;
        Box::new(move || {
            let rect = match &element {
                // A control that says something else now is not the one that was meant.
                Some(element) => reader.look_again(element).filter(|now| now.role == element.role && now.label == element.label)?.frame,
                None => rect,
            };
            let middle = rect.center();
            let is_in_view = around.iter().all(|area| reader.look_again(area).is_none_or(|area| area.frame.contains(middle)));
            // What Helios has on the screen itself does not count as lying over it.
            let is_on_top = surroundings.owner_at(middle).is_none_or(|owner| owner == app.pid || owner == own);
            Some(Place { rect, is_seen: is_in_view && is_on_top })
        })
    }
}
