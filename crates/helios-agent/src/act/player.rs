//! Puts a film player at the very frame that was found, the way a person does it: by its time line, and from there frame by frame with the arrow
//! keys. Its own frame counter says where it stands. The time line alone only goes to a place nearby.
use super::{Hand, seconds_in};
use helios_actions::Combo;
use helios_core::{Epoch, ErrorCode, Point, Problem, Result, StopToken};
use helios_platform::{Action as Native, App, Element, Role, State, Value};
use std::{
    cell::Cell,
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// Where the player stands after all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// At the very frame.
    There,
    /// Somewhere close to it.
    Near,
    /// Nobody knows: it has no time line, or the user has taken over.
    No,
}

/// So long a player may take to go to another place.
const GOES_THERE: Duration = Duration::from_millis(2000);
/// So long the switch between time and frames may take.
const SWITCHES: Duration = Duration::from_millis(1000);
/// So long after a step the player still draws the picture before.
const FOLLOWS: Duration = Duration::from_millis(120);
/// So many frames are gone one by one at most. Ten seconds of a usual film.
const MOST_STEPS: u64 = 600;
/// So many key presses at a time. In between it is looked whether the user has taken over.
const AT_ONCE: u64 = 20;
/// So long all of it may take. It ends near the frame then.
const MOST_TIME: Duration = Duration::from_secs(8);
/// So often the way is corrected.
const CORRECTIONS: usize = 4;

/// The widest slider that is not for the volume.
fn time_line(elements: &[Element]) -> Option<&Element> {
    let sliders = elements.iter().filter(|element| element.role == Role::Slider && !element.label.to_lowercase().contains("volume"));
    sliders.max_by(|one, other| one.frame.width.total_cmp(&other.frame.width))
}
/// "23448 F", left of the time line. At its right the player writes how many there are.
fn frame_shown(elements: &[Element]) -> Option<u64> {
    let line = time_line(elements)?;
    let number = |element: &Element| element.label.trim().strip_suffix(" F")?.parse().ok();
    elements.iter().filter(|element| element.role == Role::Text && element.frame.x < line.frame.x).find_map(number)
}
/// What changes the time into the number of the frame and back.
fn counter(elements: &[Element]) -> Option<&Element> {
    elements.iter().find(|element| element.role == Role::Checkbox && element.label.to_lowercase().contains("framecount"))
}
/// What has to be pressed so that the film stands still.
fn what_plays(elements: &[Element]) -> Option<&Element> {
    elements.iter().find(|element| {
        let label = element.label.to_lowercase();
        element.role == Role::Button && label.starts_with("pause")
            || element.role == Role::Checkbox && label == "play/pause" && element.states.contains(&State::On)
    })
}

/// A film or a song that runs in this window: it has a time line, and what it offers is to pause. A game has such a button too, but no time line.
pub(crate) fn runs_here(elements: &[Element]) -> bool {
    time_line(elements).is_some() && what_plays(elements).is_some()
}

/// A film or a song that does not run: it has a time line, and what it offers is to play.
pub(crate) fn stands_here(elements: &[Element]) -> bool {
    let plays = |element: &Element| element.role == Role::Button && crate::screen::is_button(&element.label, "play");
    time_line(elements).is_some() && what_plays(elements).is_none() && elements.iter().any(plays)
}

/// Goes from the frame that is shown to this one. `shown` waits until the player stands still. `press` is told whether to go forward and how often, and
/// says false if it may not.
fn steps_to(wanted: u64, shown: &dyn Fn() -> Result<Option<u64>>, press: &dyn Fn(bool, u8) -> Result<bool>) -> Result<Stands> {
    for _ in 0..CORRECTIONS {
        let Some(now) = shown()? else { return Ok(Stands::Near) };
        if now == wanted {
            return Ok(Stands::There);
        }
        let mut left = now.abs_diff(wanted);
        if left > MOST_STEPS {
            return Ok(Stands::Near);
        }
        while left > 0 {
            let some = left.min(AT_ONCE);
            if !press(wanted > now, some as u8)? {
                return Ok(Stands::No);
            }
            left -= some;
        }
    }
    Ok(if shown()? == Some(wanted) { Stands::There } else { Stands::Near })
}

impl Hand {
    /// Stops the player and puts it at this second, and then at the very frame, if it says which one it shows. `film` and `epoch` are from the moment the
    /// user asked: if they have taken over since then, or another film is open, nothing is touched.
    pub fn show_moment(&self, (app, film): (&App, &Path), (at, frame): (f64, Option<u64>), epoch: Epoch, stop: StopToken) -> Result<Stands> {
        let may_go_on = || {
            self.signal.check(stop)?;
            let is_free = self.arbiter.epoch() == epoch && self.arbiter.current().is_none() && !self.approvals.is_open();
            Ok::<_, Problem>(is_free && self.film_in(app).as_deref() == Some(film))
        };
        let all = || Ok::<_, Problem>(self.read(app)?.tree.elements);
        if !may_go_on()? {
            return Ok(Stands::No);
        }
        let _ = self.apps.activate(app);
        self.reader.wake(app);
        let elements = all()?;
        if let Some(playing) = what_plays(&elements) {
            if !may_go_on()? {
                return Ok(Stands::No);
            }
            self.reader.perform(playing, Native::Press)?;
        }
        let Some(line) = time_line(&elements).cloned() else { return Ok(Stands::No) };
        // QuickTime steps with the arrow keys only while it shows the time, and says which frame it is only while it does not. So the number is looked at
        // for a moment, and at the end it shows again what the user had.
        let had_frames = frame_shown(&elements).is_some();
        let can_count = frame.is_some() && counter(&elements).is_some();
        // False if it does not react.
        let shows_frames = |wanted: bool| {
            let end = Instant::now() + SWITCHES;
            let mut is_pressed = false;
            while Instant::now() < end {
                let now = all()?;
                if frame_shown(&now).is_some() == wanted {
                    return Ok(true);
                }
                if !is_pressed {
                    let Some(switch) = counter(&now) else { return Ok(false) };
                    if !may_go_on()? {
                        return Ok(false);
                    }
                    self.reader.perform(switch, Native::Press)?;
                    is_pressed = true;
                }
                thread::sleep(Duration::from_millis(40));
            }
            Ok::<_, Problem>(false)
        };
        if can_count && !shows_frames(false)? {
            return Ok(Stands::No);
        }
        if !may_go_on()? {
            return Ok(Stands::No);
        }
        self.reader.set(&line, Value::Number(at))?;
        let end = Instant::now() + GOES_THERE;
        let is_near =
            || self.reader.look_again(&line).and_then(|line| line.value).and_then(|value| seconds_in(&value)).is_some_and(|now| (now - at).abs() < 1.1);
        let mut stands = Stands::No;
        while stands == Stands::No && Instant::now() < end {
            self.signal.check(stop)?;
            thread::sleep(Duration::from_millis(40));
            stands = if is_near() { Stands::Near } else { Stands::No };
        }
        if let Some(wanted) = frame.filter(|_| can_count && stands == Stands::Near) {
            let middle = line.frame.center();
            let (pointer, side, until) = (self.fingers.pointer(), Cell::new(0.0), Instant::now() + MOST_TIME);
            let shown = || {
                if !may_go_on()? || Instant::now() > until {
                    return Ok(None);
                }
                // The player renews the number only while its bar can be seen, and that is while the mouse moves over the film.
                side.set(4.0 - side.get());
                self.fingers.hover(Point { x: middle.x + side.get(), y: middle.y }, epoch)?;
                thread::sleep(FOLLOWS);
                let number = if shows_frames(true)? { frame_shown(&all()?) } else { None };
                Ok(number.filter(|_| shows_frames(false).unwrap_or_default()))
            };
            let press = |forward: bool, times: u8| {
                // The keys go to whatever is in front.
                if !may_go_on()? || Instant::now() > until || self.apps.front().map(|front| front.pid) != Some(app.pid) {
                    return Ok(false);
                }
                let key = Combo::parse(if forward { "right" } else { "left" }).ok_or_else(|| Problem::new(ErrorCode::Unsupported))?;
                self.fingers.press(&key, times, epoch).map(|()| true)
            };
            stands = steps_to(wanted, &shown, &press)?;
            if may_go_on()? {
                self.fingers.hover(pointer, epoch)?;
            }
        }
        if can_count && had_frames {
            shows_frames(true)?;
        }
        Ok(stands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::Rect;
    use helios_test::control;
    use std::cell::RefCell;

    fn at(element: Element, x: f64, width: f64) -> Element {
        Element { frame: Rect { x, width, ..element.frame }, ..element }
    }
    /// As QuickTime lists them.
    fn bar(time: &str) -> Vec<Element> {
        vec![
            control(Role::Checkbox, "play/pause", 0),
            at(control(Role::Slider, "Volume", 1), 10.0, 60.0),
            at(control(Role::Text, time, 2), 825.0, 50.0),
            at(control(Role::Checkbox, "toggle elapsed time, timecode, and framecount", 2), 825.0, 50.0),
            at(control(Role::Slider, "timeline", 2), 884.0, 310.0),
            at(control(Role::Text, "36000 F", 2), 1202.0, 50.0),
        ]
    }

    #[test]
    fn reads_the_frame_from_the_bar_of_the_player() {
        assert_eq!(frame_shown(&bar("23448 F")), Some(23448));
        assert_eq!(frame_shown(&bar("06:31")), None, "the number at the right is how many there are");
        assert_eq!(time_line(&bar("")).unwrap().label, "timeline");
        assert!(counter(&bar("")).is_some());
        let mut playing = bar("06:31");
        assert!(what_plays(&playing).is_none());
        playing[0].states.push(State::On);
        assert_eq!(what_plays(&playing).unwrap().label, "play/pause");
    }

    /// A player that stands at this frame and loses every so many-th press.
    fn goes(from: u64, to: u64, loses: u64) -> (Stands, u64, usize) {
        let (stands, presses, batches) = (Cell::new(from), Cell::new(0), RefCell::new(0));
        let press = |forward: bool, times: u8| {
            *batches.borrow_mut() += 1;
            for _ in 0..times {
                presses.set(presses.get() + 1);
                if loses == 0 || presses.get() % loses != 0 {
                    stands.set(if forward { stands.get() + 1 } else { stands.get().saturating_sub(1) });
                }
            }
            Ok(true)
        };
        let result = steps_to(to, &|| Ok(Some(stands.get())), &press).unwrap();
        (result, stands.get(), batches.into_inner())
    }

    #[test]
    fn goes_to_the_very_frame_one_by_one() {
        assert_eq!(goes(23448, 23456, 0), (Stands::There, 23456, 1));
        assert_eq!(goes(23460, 23456, 0), (Stands::There, 23456, 1));
        assert_eq!(goes(100, 100, 0), (Stands::There, 100, 0));
        assert_eq!(goes(0, 250, 0), (Stands::There, 250, 13));
        let (stands, frame, _) = goes(0, 100, 10);
        assert_eq!((stands, frame), (Stands::There, 100), "lost presses are made up for");
        assert_eq!(goes(0, 5000, 0), (Stands::Near, 0, 0), "that would take too long");
    }

    #[test]
    fn never_says_there_if_it_does_not_know() {
        assert_eq!(steps_to(5, &|| Ok(None), &|_, _| panic!("nothing is pressed")).unwrap(), Stands::Near);
        assert_eq!(steps_to(5, &|| Ok(Some(1)), &|_, _| Ok(false)).unwrap(), Stands::No, "the user has taken over");
        assert_eq!(steps_to(5, &|| Ok(Some(1)), &|_, _| Ok(true)).unwrap(), Stands::Near, "it does not react to the keys");
    }
}
