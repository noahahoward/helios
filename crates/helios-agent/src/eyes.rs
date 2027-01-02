//! Lets a model that sees look at the screen it works on: a running picture, of which it gets the newest frame with every turn.
//! If the whole screen cannot be had, it gets the window it works in.
//! It runs only while a task works in an app. A stop, a pause and a locked screen end it on the spot, and it begins again with
//! the next turn. Without the permission nothing is captured. No frame leaves the memory of Helios and of the engine here.
use crate::scene::Scene;
use helios_core::{Arbiter, ErrorCode, Hold, NormalizedPoint, Point, Problem, Rect, StopSignal, stop::Subscription};
use helios_platform::{
    Allowed, Feed, Permission, Permissions, Picture, Role,
    displays::point_in,
    feed::Hides,
    feed::{cut_out, same_around},
    picture::Fingerprint,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

/// Nobody clicks on a frame that is older. The slowest model that was measured needs about 10 seconds for a step.
const TOO_OLD: Duration = Duration::from_secs(30);
/// If the feed does not begin, it is not tried again with every single step: macOS may be asking the user something.
const TRY_AGAIN: Duration = Duration::from_secs(5);
/// Two frames of a window closer than this, in points, are the same.
const SAME_PLACE: f64 = 2.0;

/// So much around a place is read, in points: to both sides, up and down.
const READS: (f64, f64) = (260.0, 130.0);
/// A button is larger than the word on it.
const BESIDE: f64 = 14.0;
const SURE: f32 = 0.5;

const SHOWN: &str = "The picture shows this window as it is now.\n";
const SHOWN_SCREEN: &str = "The picture shows the whole screen as it is now.\n";
const NOT_ALLOWED: &str = "There is no picture: the user has not allowed Helios to see windows (System Settings, Privacy & Security, Screen Recording). You \
have only the list. If something is not in it, say that you cannot see it and why.\n";
const NO_PICTURE: &str = "There is no picture this time. You have only the list. If something is not in it, say that you cannot see it.\n";
const ENDED: &str = "There is no picture: the user has ended it. You have only the list. If something is not in it, say that you cannot see it.\n";

pub struct Eyes {
    feed: Arc<dyn Feed>,
    permissions: Arc<dyn Permissions>,
    /// macOS shows its question only once, and nobody wants to be asked with every task.
    was_asked: AtomicBool,
    /// It was there, so that its loss is worth waiting for again.
    was_there: AtomicBool,
    _ends_with_a_stop: Subscription,
}

/// Voice only waits for the end of a sentence. Everything else means that Helios has nothing to look at.
fn is_held(hold: Option<Hold>) -> bool {
    hold.is_some_and(|hold| hold != Hold::Voice)
}

impl Eyes {
    pub fn new(feed: Arc<dyn Feed>, permissions: Arc<dyn Permissions>, arbiter: &Arbiter, signal: &StopSignal) -> Self {
        // The first text that is read takes macOS more than twenty seconds, and every one after it a tenth of one. So that is done before anybody waits for it.
        let reads = feed.clone();
        std::thread::spawn(move || {
            let empty = Picture { rgba: [255; 4].repeat(64 * 64), width: 64, height: 64, captured: Rect::new(0.0, 0.0, 64.0, 64.0) };
            let _ = reads.read_text(&empty);
        });
        let (held, stopped) = (feed.clone(), feed.clone());
        arbiter.on_change(move |hold| {
            if is_held(hold) {
                held.stop();
            }
        });
        Self {
            feed,
            permissions,
            was_asked: AtomicBool::new(false),
            was_there: AtomicBool::new(false),
            _ends_with_a_stop: signal.on_trip(move |_| stopped.stop()),
        }
    }

    /// For one task. The feed ends with it.
    pub(crate) fn open(&self) -> Sight<'_> {
        Sight { eyes: self, shows: None, is_over: false, not_before: None }
    }
}

/// One frame, and everything that has to be known to click on it.
#[derive(Clone)]
pub struct View {
    pub picture: Picture,
    pub jpeg: Vec<u8>,
    /// Where the window was.
    pub window: Rect,
    /// The picture shows the whole display, so what it shows may belong to any app.
    pub is_screen: bool,
    /// The list was read after the model had chosen in this picture, so nothing in it has been seen.
    pub(crate) is_unlisted: bool,
    /// The window looked like this then, or a little later.
    at: Instant,
    feed: Arc<dyn Feed>,
}

impl View {
    /// The same picture, for a click into this window.
    pub(crate) fn of_window(&self, window: Rect) -> Self {
        Self { window, is_unlisted: true, ..self.clone() }
    }
    pub fn is_old(&self) -> bool {
        self.at.elapsed() > TOO_OLD
    }
    /// The place on the screen, whatever display it is on and however many pixels a point has there.
    pub fn place(&self, x: u16, y: u16) -> Point {
        point_in(NormalizedPoint { x: x.into(), y: y.into() }, &self.picture.captured)
    }
    /// The other way round. None outside the picture.
    pub(crate) fn thousandths(&self, at: Point) -> Option<(u16, u16)> {
        let all = &self.picture.captured;
        let part = |place: f64, start: f64, length: f64| ((place - start) / length * 1000.0).round() as u16;
        all.contains(at).then(|| (part(at.x, all.x, all.width), part(at.y, all.y, all.height)))
    }
    /// Whether the window is where it was when the picture was made.
    pub fn is_at(&self, window: &Rect) -> bool {
        is_same(&self.window, window)
    }
    /// Whether the same still lies around this place, `since` then or later. If nobody can say, it does not.
    pub fn still_shows(&self, at: Point, since: Instant) -> bool {
        self.feed.newest(since).is_ok_and(|now| same_around(&self.picture, &now, at))
    }
    /// Everything that can be read in this window, and where. Nothing if it cannot be read.
    pub(crate) fn words_on(&self, window: &Rect) -> Vec<(String, Rect)> {
        let part = cut_out(&self.picture, window.center(), (window.width / 2.0, window.height / 2.0));
        let lines = part.and_then(|part| self.feed.read_text(&part).ok()).unwrap_or_default();
        lines.into_iter().filter(|(text, sure, _)| *sure >= SURE && !text.trim().is_empty()).map(|(text, _, at)| (text, at)).collect()
    }
    /// The words drawn at this place, and the others around it. None if it could not be read, or if nobody can tell which words are
    /// meant. That nothing was read at the place itself is an answer: letters in a drawing are not always recognised.
    pub(crate) fn words_at(&self, at: Point) -> Option<(Option<String>, Vec<String>)> {
        self.words_in(&self.picture, at)
    }
    fn words_in(&self, picture: &Picture, at: Point) -> Option<(Option<String>, Vec<String>)> {
        let mut lines = self.feed.read_text(&cut_out(picture, at, READS)?).ok()?;
        let is_there = |(_, sure, frame): &(String, f32, Rect)| {
            let wide = Rect::new(frame.x - BESIDE, frame.y - BESIDE, frame.width + 2.0 * BESIDE, frame.height + 2.0 * BESIDE);
            *sure >= SURE && wide.contains(at)
        };
        let mut here = lines.extract_if(.., |line| is_there(line)).map(|(text, ..)| text).collect::<Vec<_>>().into_iter();
        let (one, None) = (here.next(), here.next()) else { return None };
        Some((one, lines.into_iter().map(|(text, ..)| text).collect()))
    }
    /// Whether what `words_at` read there still stands there, `since` then or later. Colours change with a hover and say nothing: then it is read again,
    /// and the very same words have to be there. Where no word was read at the place itself, only the looks can say: that the words around it stayed says
    /// nothing about what is drawn there. If nobody can say, it does not.
    pub(crate) fn still_says(&self, at: Point, (drawn, beside): (&Option<String>, &[String]), since: Instant) -> bool {
        let print = |picture: &Picture| cut_out(picture, at, READS).as_ref().and_then(Fingerprint::of);
        let sorted = |mut words: Vec<String>| {
            words.sort();
            words
        };
        self.feed.newest(since).is_ok_and(|now| {
            now.captured == self.picture.captured
                && (print(&self.picture).zip(print(&now)).is_some_and(|(before, now)| !before.differs(&now))
                    || drawn.is_some() && self.words_in(&now, at).is_some_and(|(here, around)| here == *drawn && sorted(around) == sorted(beside.to_vec())))
        })
    }
    /// Whether this place surely looks different now. If nobody can say, it does not.
    pub(crate) fn shows_another(&self, at: Point) -> bool {
        self.feed.newest(Instant::now()).is_ok_and(|now| now.captured == self.picture.captured && !same_around(&self.picture, &now, at))
    }
    /// Whether anything in the window looks different now. If nobody can say, it does not.
    pub fn has_changed(&self, at: Point) -> bool {
        self.feed.newest(Instant::now()).is_ok_and(|now| {
            let prints = Fingerprint::of(&self.picture).zip(Fingerprint::of(&now));
            now.captured == self.picture.captured && (!same_around(&self.picture, &now, at) || prints.is_some_and(|(one, other)| one.differs(&other)))
        })
    }
    #[cfg(test)]
    pub(crate) fn aged(mut self, by: Duration) -> Self {
        self.at -= by;
        self
    }
}

pub(crate) fn is_same(one: &Rect, other: &Rect) -> bool {
    [one.x - other.x, one.y - other.y, one.width - other.width, one.height - other.height].iter().all(|gap| gap.abs() <= SAME_PLACE)
}

/// What a feed was begun for. If any of it changes, the picture has other edges, and a new feed begins: so every frame belongs to
/// exactly one part of the screen.
struct Shows {
    pid: u32,
    window: Rect,
    /// An open menu may hang out of its window.
    menu: Option<Rect>,
}

impl Shows {
    fn is_for(&self, other: &Self) -> bool {
        let has_same_menu = match (&self.menu, &other.menu) {
            (Some(one), Some(other)) => is_same(one, other),
            (None, None) => true,
            _ => false,
        };
        self.pid == other.pid && is_same(&self.window, &other.window) && has_same_menu
    }
}

fn menu(scene: &Scene) -> Option<Rect> {
    let items = scene.tree.elements.iter().filter(|element| scene.tree.menu_is_open && element.role == Role::MenuItem).filter_map(|element| element.visible);
    items.reduce(|one, other| {
        let (left, top) = (one.x.min(other.x), one.y.min(other.y));
        Rect::new(left, top, (one.x + one.width).max(other.x + other.width) - left, (one.y + one.height).max(other.y + other.height) - top)
    })
}

/// Frames a second for something too quick for a model.
const QUICK: u32 = 120;

/// The feed while something is followed. It ends with it.
pub(crate) struct Follows(Arc<dyn Feed>);
impl Follows {
    /// Whether nothing is written at this place. Every line counts, however unsure it is, and if it cannot be read there may be something.
    pub fn has_no_words(&self, picture: &Picture, at: Point) -> bool {
        let wide = |frame: &Rect| Rect::new(frame.x - BESIDE, frame.y - BESIDE, frame.width + 2.0 * BESIDE, frame.height + 2.0 * BESIDE);
        let lines = cut_out(picture, at, READS).ok_or(()).and_then(|part| self.0.read_text(&part).map_err(|_| ()));
        lines.is_ok_and(|lines| lines.iter().all(|(words, _, frame)| words.trim().is_empty() || !wide(frame).contains(at)))
    }
}
impl helios_fast::blocks::Eyes for Follows {
    fn newest(&self, since: Instant) -> Result<Picture, Problem> {
        self.0.newest(since)
    }
}
impl Drop for Follows {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// The eyes during one task.
pub(crate) struct Sight<'a> {
    eyes: &'a Eyes,
    shows: Option<Shows>,
    /// The user has ended the pictures while Helios worked. They do not come back in this task.
    is_over: bool,
    not_before: Option<Instant>,
}

impl Drop for Sight<'_> {
    fn drop(&mut self) {
        self.eyes.feed.stop();
    }
}

impl Sight<'_> {
    /// Whether it is worth waiting for the permission to see: when it was taken away, and otherwise only the first time, or every
    /// task of a user who does not want pictures would stand still.
    pub fn is_waiting_for_permission(&mut self) -> bool {
        let Eyes { permissions, was_asked, was_there, .. } = self.eyes;
        if self.is_over {
            return false;
        }
        if permissions.state(Permission::Screen) == Allowed::All {
            was_there.store(true, SeqCst);
            return false;
        }
        was_there.swap(false, SeqCst) | !was_asked.swap(true, SeqCst)
    }

    /// Quick pictures of this window alone, for an eye that follows something in it. What was shown before ends, and the next look begins anew.
    pub fn follow(&mut self, app: &helios_platform::App, window: &helios_platform::WindowRef) -> helios_core::Result<Follows> {
        self.close();
        if self.is_over || self.eyes.permissions.state(Permission::Screen) != Allowed::All {
            return Err(Problem::new(ErrorCode::ScreenNotAllowed));
        }
        self.eyes.feed.watch_fast(app, window, QUICK)?;
        Ok(Follows(self.eyes.feed.clone()))
    }

    /// No pictures for now.
    pub fn close(&mut self) {
        self.eyes.feed.stop();
        self.shows = None;
    }

    /// The window that was just read, as it is at `since` or later, and what to tell the model about it. Call it only for a window
    /// that Helios may read.
    pub fn see(&mut self, scene: &Scene, since: Instant, arbiter: &Arbiter) -> (Option<Arc<View>>, &'static str) {
        self.show(scene, None, since, arbiter)
    }

    /// The whole of this display, without the apps that `hides` names. The window, if that cannot be had.
    pub fn see_screen(&mut self, scene: &Scene, screen: (Rect, Hides), since: Instant, arbiter: &Arbiter) -> (Option<Arc<View>>, &'static str) {
        self.show(scene, Some(screen), since, arbiter)
    }

    fn show(&mut self, scene: &Scene, screen: Option<(Rect, Hides)>, since: Instant, arbiter: &Arbiter) -> (Option<Arc<View>>, &'static str) {
        match self.try_to_see(scene, screen, since, arbiter) {
            Ok(view) => {
                let shown = if view.is_screen { SHOWN_SCREEN } else { SHOWN };
                (Some(Arc::new(view)), shown)
            }
            Err(why) => {
                self.eyes.feed.stop();
                self.shows = None;
                (None, why)
            }
        }
    }

    fn try_to_see(&mut self, scene: &Scene, screen: Option<(Rect, Hides)>, since: Instant, arbiter: &Arbiter) -> Result<View, &'static str> {
        let Eyes { permissions, was_asked, .. } = self.eyes;
        if self.is_over {
            return Err(ENDED);
        }
        if permissions.state(Permission::Screen) != Allowed::All {
            if !was_asked.swap(true, SeqCst) {
                permissions.ask(Permission::Screen, None);
            }
            return Err(NOT_ALLOWED);
        }
        if let Some((display, hides)) = screen
            && self.not_before.is_none_or(|then| Instant::now() >= then)
        {
            self.shows = None;
            // A second time if a new app has come up that has to be left out.
            for _ in 0..2 {
                if let Err(problem) = self.eyes.feed.watch_screen(display, hides.clone()) {
                    if problem.code == ErrorCode::ScreenNotAllowed {
                        return Err(self.failed(&problem));
                    }
                    break;
                }
                let picture = self.eyes.feed.newest(since);
                if is_held(arbiter.current()) {
                    return Err(NO_PICTURE);
                }
                match picture {
                    Ok(picture) => {
                        let window = scene.tree.window.as_ref().map(|window| window.frame).unwrap_or_default();
                        return self.view(picture, window, true, since);
                    }
                    Err(problem) if problem.code == ErrorCode::ScreenNotAllowed => return Err(self.failed(&problem)),
                    Err(_) => {}
                }
            }
        }
        let feed = self.eyes.feed.clone();
        let window = scene.tree.window.as_ref().ok_or(NO_PICTURE)?;
        // A second time if the feed has ended by itself since the last turn.
        for _ in 0..2 {
            let wanted = Shows { pid: scene.tree.app.pid, window: window.frame, menu: menu(scene) };
            if self.shows.as_ref().is_none_or(|shows| !shows.is_for(&wanted)) {
                if self.not_before.is_some_and(|then| Instant::now() < then) {
                    return Err(NO_PICTURE);
                }
                self.shows = None;
                feed.watch(&scene.tree.app, window).map_err(|problem| self.failed(&problem))?;
                self.shows = Some(wanted);
            }
            let picture = feed.newest(since);
            // Whoever has stopped or locked in the middle of the start has told a feed that did not run yet.
            if is_held(arbiter.current()) {
                return Err(NO_PICTURE);
            }
            match picture {
                Ok(picture) => return self.view(picture, window.frame, false, since),
                Err(problem) if problem.code == ErrorCode::ScreenNotAllowed => return Err(self.failed(&problem)),
                Err(_) => self.shows = None,
            }
        }
        self.not_before = Some(Instant::now() + TRY_AGAIN);
        Err(NO_PICTURE)
    }

    fn view(&self, picture: Picture, window: Rect, is_screen: bool, since: Instant) -> Result<View, &'static str> {
        let feed = &self.eyes.feed;
        let jpeg = feed.jpeg(&picture).map_err(|_| NO_PICTURE)?;
        Ok(View { picture, jpeg, window, is_screen, is_unlisted: false, at: since, feed: feed.clone() })
    }

    fn failed(&mut self, problem: &Problem) -> &'static str {
        // A permission that was taken away is waited for, and nobody has ended anything.
        self.is_over = problem.code == ErrorCode::ScreenNotAllowed && self.eyes.permissions.state(Permission::Screen) == Allowed::All;
        // A window that has just moved or closed is there again with the next turn.
        if problem.code != ErrorCode::TargetGone {
            self.not_before = Some(Instant::now() + TRY_AGAIN);
        }
        if self.is_over { ENDED } else { NO_PICTURE }
    }
}

#[cfg(test)]
#[path = "eyes_tests.rs"]
mod tests;
