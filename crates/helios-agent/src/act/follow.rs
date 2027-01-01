//! Clicks the same kind of thing again and again, wherever it comes up in the window, as fast as the pictures come. The first place was found by a
//! model and is judged like every click in a picture. After that an eye follows it (`helios_fast::follow`). Before each click the window and
//! what lies there are looked at once more: as soon as it is another window or another kind of thing, it is over.
use super::{Assessment, Hand, Work, never};
use crate::{
    approval::Fact,
    eyes::Follows,
    finder::Finder,
    scene::{Scene, as_target},
};
use helios_actions::{Action, Level, is_known_control};
use helios_core::{Epoch, ErrorCode, Point, Problem, Result, StopToken};
use helios_fast::{
    blocks::Eyes as _,
    follow::{Chase, Look, chase},
};
use helios_platform::{Element, WindowRef};
use std::time::{Duration, Instant};

/// So long it may be out of sight before a model looks for it again, and so often that happens.
const OUT_OF_SIGHT: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 700 });
const LOOKS_AGAIN: usize = 3;

pub(crate) struct Wish<'a> {
    pub what: &'a str,
    pub seconds: u8,
    /// Where the model has found the first one, as a click.
    pub first: Action,
}

/// What came of it, or why not, for the model. `is_no`: the user did not want it.
pub(crate) enum Followed {
    Done { chase: Chase, time: Duration },
    Not { why: String, is_no: bool },
}

/// Whether what lies there now is of the kind that was judged: it says the same, or it is a mere part of a drawing or a page without a name. If
/// nobody can say what lies there, that is only right if nobody could before.
fn is_of_the_kind(judged: Option<&Element>, now: Option<&Element>) -> bool {
    let is_mere = |element: &Element| element.label.trim().is_empty() && element.leads_to.is_empty() && !is_known_control(&as_target(element));
    match (judged, now) {
        (judged, None) => judged.is_none(),
        (Some(judged), Some(now)) => judged.role == now.role && judged.label == now.label && judged.leads_to == now.leads_to || is_mere(now),
        (None, Some(now)) => is_mere(now),
    }
}

impl Hand {
    pub(crate) fn keep_clicking(
        &self,
        work: &mut Work,
        mut scene: Scene,
        wish: &Wish,
        (epoch, stop): (Epoch, StopToken),
        sight: &mut dyn FnMut(&helios_platform::App, &WindowRef) -> Result<Follows>,
        finder: &dyn Finder,
    ) -> Result<Followed> {
        let not = |why: &str| Ok(Followed::Not { why: why.into(), is_no: false });
        self.signal.check(stop)?;
        if let Err(why) = self.aim(&mut scene, &wish.first) {
            return not(&why);
        }
        let Some((window, mark)) = scene.tree.window.clone().zip(scene.window) else { return not("nobody can say which window this is") };
        let Some(spot) = scene.spot.as_ref().filter(|spot| spot.is_ours) else { return not("it does not lie in the window you work in") };
        let (judged, at) = (spot.hit.clone(), spot.at);
        let (assessment, _) = self.weigh(work, &scene, &wish.first, &|_, _, _| false)?;
        let epoch = match assessment.level {
            Level::Low => epoch,
            Level::Never => return not(never(assessment.category)),
            Level::Ask => {
                work.has_asked = true;
                let mut request = self.request(work, &scene, &wish.first, Assessment { ..assessment });
                request.facts.push(Fact { name: "And then", value: format!("again wherever it comes up in this window, for up to {} seconds", wish.seconds) });
                if !self.approvals.ask(request, stop).is_yes() {
                    return Ok(Followed::Not { why: "the user said no to this".into(), is_no: true });
                }
                self.signal.check(stop)?;
                self.arbiter.epoch()
            }
        };
        self.to_front(work, Some(at))?;
        let eyes = sight(&work.app, &window)?;
        // Learned from the first of the quick pictures, which have another size than the one the model has seen.
        let Some((mut look, _)) = Look::learn(&eyes.newest(Instant::now())?, at) else {
            return not("it cannot be told from what is around it. Click it with click_at");
        };
        let before = self.fingers.pointer();
        let (start, limit) = (Instant::now(), Duration::from_secs(wish.seconds.into()));
        let mut click = |at: Point| {
            self.signal.check(stop)?;
            let gone = || Problem::new(ErrorCode::TargetChanged);
            let there = self.reader.window_at(&work.app, at).ok_or_else(gone)?;
            if there.mark != mark || there.is_unsure || there.window.is_dialog != window.is_dialog {
                return Err(gone());
            }
            let now = self.reader.at(&work.app, at).ok().flatten();
            if !is_of_the_kind(judged.as_ref(), now.as_ref()) || self.around.owner_at(at) != Some(work.app.pid) {
                return Err(gone());
            }
            self.fingers.strike(at, epoch)
        };
        let mut all = Chase::default();
        for round in 0..=LOOKS_AGAIN {
            let chase = chase(&eyes, &look, OUT_OF_SIGHT, &mut |_| start.elapsed() < limit, &mut click);
            let chase = match chase {
                // What was clicked until then stays clicked.
                Err(problem) if problem.code == ErrorCode::TargetChanged => {
                    all.is_lost = true;
                    break;
                }
                other => other?,
            };
            (all.clicks, all.missed, all.is_lost) = (all.clicks + chase.clicks, all.missed + chase.missed, chase.is_lost);
            all.reactions.extend(chase.reactions);
            if !all.is_lost || round == LOOKS_AGAIN {
                break;
            }
            // The eye has lost it. Perhaps it looks a little different now, and only a model can say so.
            let picture = eyes.newest(Instant::now())?;
            let found = finder.find(&eyes.jpeg(&picture)?, wish.what, stop).ok().flatten();
            let learned = found.and_then(|(x, y)| {
                Look::learn(&picture, helios_platform::displays::point_in(helios_core::NormalizedPoint { x: x.into(), y: y.into() }, &picture.captured))
            });
            let Some((again, _)) = learned else { break };
            look = again;
        }
        drop(eyes);
        if self.puts_back() {
            let _ = self.fingers.hover(before, epoch);
        }
        work.used.insert(work.app.id.clone());
        Ok(Followed::Done { chase: all, time: start.elapsed() })
    }
}

/// For the model, and through it for the user.
pub(crate) fn told(chase: &Chase, time: Duration, seconds: u8) -> String {
    let many = chase.clicks;
    if many == 0 {
        return "not done: it was gone before the first click. Look again.".into();
    }
    let mean = chase.reactions.iter().sum::<Duration>().as_millis() / u128::from(many);
    let why = if chase.is_lost && time < Duration::from_secs(seconds.into()) { "It ended because it did not come up any more." } else { "The time was over." };
    let missed = if chase.missed == 0 { String::new() } else { format!(" After {} of them it was still there.", chase.missed) };
    format!("clicked it {many} times in {:.1} seconds, each {mean} ms after it was seen.{missed} {why}", time.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_came_of_it() {
        let chase = |clicks, missed, is_lost| Chase { clicks, missed, reactions: vec![Duration::from_millis(30); clicks as usize], is_lost };
        let time = Duration::from_millis(10_040);
        assert_eq!(told(&chase(53, 0, false), time, 10), "clicked it 53 times in 10.0 seconds, each 30 ms after it was seen. The time was over.");
        assert!(
            told(&chase(3, 2, true), Duration::from_secs(2), 10).ends_with("After 2 of them it was still there. It ended because it did not come up any more.")
        );
        assert!(told(&chase(0, 0, true), time, 10).starts_with("not done"));
    }
}
