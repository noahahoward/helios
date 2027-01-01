//! Clicks the same kind of thing again and again, wherever it comes up in the window, as fast as the pictures come. The first place was found by a
//! model and is judged like every click in a picture, and the user is always asked, because the yes is for all that follow. After that an eye
//! follows it (`helios_fast::follow`). Before each click the window and what lies there are looked at once more: as soon as it is another window or
//! another kind of thing, it is over. If the eye loses it, it is over too: what looks different is something new, to be judged anew.
use super::{Assessment, Hand, HasDoubts, Work, never, point};
use crate::{
    approval::{Fact, REPEATS},
    eyes::Follows,
    scene::{Scene, as_target},
};
use helios_actions::{Action, Level, is_known_control};
use helios_core::{ErrorCode, Point, Problem, Result, StopToken};
use helios_fast::{
    blocks::Eyes as _,
    follow::{Chase, Look, chase},
};
use helios_platform::{App, Element, WindowRef, feed::alike_around};
use std::time::{Duration, Instant};

/// So long it may be out of sight.
const OUT_OF_SIGHT: Duration = Duration::from_millis(if cfg!(test) { 400 } else { 700 });
const HAS_WORDS: &str = "there are words on it, or nobody can tell. Click it with click_at, once at a time";
const EVERY_ONE: &str = "clicks again and again";

/// What came of it, or why not, for the model. `is_no`: the user did not want it.
pub(crate) enum Followed {
    /// `is_other`: something else lay there.
    Done {
        chase: Chase,
        time: Duration,
        is_other: bool,
    },
    Not {
        why: String,
        is_no: bool,
    },
}

/// Whether what lies there now is what was judged, or one just like it: every cell of a board is an element of its own. What nobody can say
/// anything about is only right if nobody could before.
fn is_of_the_kind(judged: Option<&Element>, now: Option<&Element>) -> bool {
    match (judged, now) {
        (None, None) => true,
        (Some(judged), Some(now)) => {
            let facts = |one: &Element| (one.role, one.label.clone(), one.names.clone(), one.leads_to.clone(), one.page.clone(), one.in_page, one.is_sure);
            facts(judged) == facts(now)
        }
        _ => false,
    }
}

impl Hand {
    pub(crate) fn keep_clicking(
        &self,
        work: &mut Work,
        mut scene: Scene,
        (first, seconds): (&Action, u8),
        stop: StopToken,
        sight: &mut dyn FnMut(&App, &WindowRef) -> Result<Follows>,
        has_doubts: &HasDoubts,
    ) -> Result<Followed> {
        let not = |why: &str| Ok(Followed::Not { why: why.into(), is_no: false });
        self.signal.check(stop)?;
        if self.approvals.is_open() {
            return Err(Problem::new(ErrorCode::Stopped));
        }
        let closed = || not(crate::sign_ins::CLOSED.trim_end());
        if scene.is_closed {
            return closed();
        }
        if let Err(why) = self.aim(&mut scene, first) {
            return not(&why);
        }
        if !scene.spot.as_ref().is_some_and(|spot| spot.is_ours) {
            return not("it does not lie in the window you work in");
        }
        // A control says itself what it is, before every click. What is only drawn is known by its looks alone, and by those "Try" is much like "Buy".
        let says_itself =
            scene.spot.as_ref().and_then(|spot| spot.hit.as_ref()).is_some_and(|hit| is_known_control(&as_target(hit)) && !hit.label.trim().is_empty());
        let has_no_words = |scene: &Scene| {
            let (Some(view), Some(spot)) = (&scene.view, &scene.spot) else { return false };
            view.words_at(spot.at).is_some_and(|(words, _)| words.is_none_or(|words| words.trim().is_empty()))
        };
        if !says_itself && !has_no_words(&scene) {
            return not(HAS_WORDS);
        }
        let assessed = self.weigh(work, &scene, first, has_doubts);
        let doubted = std::mem::take(&mut work.has_doubts);
        let (assessment, _) = assessed?;
        if assessment.level == Level::Never {
            return not(never(assessment.category));
        }
        let rule = if assessment.level == Level::Low { EVERY_ONE } else { assessment.rule };
        let mut request = self.request(work, &scene, first, Assessment { level: Level::Ask, rule, ..assessment });
        request.facts.push(Fact { name: REPEATS, value: format!("again wherever it comes up in this window, for up to {seconds} seconds") });
        if let Err(why) = self.agreed_to(work, request, stop) {
            return Ok(Followed::Not { why: why.into(), is_no: true });
        }
        self.signal.check(stop)?;
        let epoch = self.arbiter.epoch(); // the user has just been here, and everything is read anew
        if let Err(why) = point::looks_the_same(&scene, Instant::now()) {
            return not(&why);
        }
        let mut now = self.again(work, &scene)?;
        if now.is_closed {
            return closed();
        }
        if let Err(why) = self.aim_again(&scene, &mut now) {
            return not(&why);
        }
        work.has_doubts = doubted;
        let second = self.judge(work, &now, first);
        work.has_doubts = false;
        let second = second?;
        if !point::is_same_spot(&scene, &now)
            || (second.level, second.category) != (assessment.level, assessment.category)
            || now.agreed(first) != scene.agreed(first)
        {
            return not("what the user agreed to looks different now. Look at it again.");
        }
        let (Some(window), Some(mark), Some(spot)) = (now.tree.window.clone(), now.window, now.spot.as_ref()) else {
            return not("nobody can say which window this is");
        };
        let (judged, at) = (spot.hit.clone(), spot.at);
        self.to_front(work, Some(at))?;
        // The last look by the slow pictures. From here on only the quick ones count, which have another size.
        if let Err(why) = point::looks_the_same(&now, Instant::now()) {
            return not(&why);
        }
        let eyes = sight(&work.app, &window)?;
        let first_frame = eyes.newest(Instant::now())?;
        if !now.view.as_ref().is_some_and(|view| alike_around(&view.picture, &first_frame, at)) {
            return not("what the user agreed to looks different now. Look at it again.");
        }
        // It is learned from this one, so this one is read as strictly as can be. What has other dots on it later is something else for the eye.
        if !says_itself && !eyes.has_no_words(&first_frame, at) {
            return not(HAS_WORDS);
        }
        let Some((look, _)) = Look::learn(&first_frame, at) else {
            return not("it cannot be told from what is around it. Click it with click_at");
        };
        let (before, start, limit) = (self.fingers.pointer(), Instant::now(), Duration::from_secs(seconds.into()));
        let (mut all, mut is_other) = (Chase::default(), false);
        let mut click = |at: Point| {
            self.signal.check(stop)?;
            let there = self.reader.window_at(&work.app, at);
            let is_same_window = there.is_some_and(|there| there.mark == mark && !there.is_unsure && there.window.is_dialog == window.is_dialog);
            let lies_there = self.reader.at(&work.app, at);
            let is_same_kind = lies_there.is_ok_and(|now| is_of_the_kind(judged.as_ref(), now.as_ref()));
            if !is_same_window || !is_same_kind || self.around.owner_at(at) != Some(work.app.pid) {
                return Err(Problem::new(ErrorCode::TargetChanged));
            }
            self.fingers.strike(at, epoch)
        };
        match chase(&eyes, &look, OUT_OF_SIGHT, &mut |_| start.elapsed() < limit, &mut click, &mut all) {
            // What was clicked until then stays clicked.
            Err(problem) if problem.code == ErrorCode::TargetChanged => is_other = true,
            other => other?,
        }
        drop(eyes);
        let time = start.elapsed();
        if self.puts_back() {
            let _ = self.fingers.hover(before, epoch);
        }
        work.used.insert(work.app.id.clone());
        Ok(Followed::Done { chase: all, time, is_other })
    }
}

/// For the model, and through it for the user.
pub(crate) fn told(chase: &Chase, time: Duration, is_other: bool) -> String {
    let many = chase.clicks;
    if many == 0 {
        return "not done: it was gone before the first click. Look again.".into();
    }
    let mean = chase.reactions.iter().sum::<Duration>().as_millis() / u128::from(many);
    let why = match chase.is_lost {
        _ if is_other => "It ended because something else lay there. Look again.",
        true if chase.is_stuck => "It ended because the last clicks changed nothing: what it was for is probably over. Do not go on by yourself.",
        true => "It ended because it did not come up any more.",
        false => "The time was over.",
    };
    let missed = if chase.missed == 0 { String::new() } else { format!(" After {} of them it was still there.", chase.missed) };
    format!("clicked it {many} times in {:.1} seconds, each {mean} ms after it was seen.{missed} {why}", time.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_came_of_it() {
        let chase =
            |clicks, missed, is_lost| Chase { clicks, missed, reactions: vec![Duration::from_millis(30); clicks as usize], is_lost, ..Chase::default() };
        let time = Duration::from_millis(10_040);
        assert_eq!(told(&chase(53, 0, false), time, false), "clicked it 53 times in 10.0 seconds, each 30 ms after it was seen. The time was over.");
        assert!(
            told(&chase(3, 2, true), Duration::from_secs(2), false)
                .ends_with("After 2 of them it was still there. It ended because it did not come up any more.")
        );
        assert!(told(&Chase { is_stuck: true, ..chase(300, 4, true) }, time, false).contains("probably over"));
        assert!(told(&chase(0, 0, true), time, false).starts_with("not done"));
    }
}
