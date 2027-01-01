//! A running picture of the window Helios works in. The system sends a new frame whenever something has changed there, and only
//! the newest is kept, in memory. What is the same on every system stands here: which frame may be used, how old it is, and that
//! nothing which comes after a stop is kept.
use crate::{App, Picture, Rect, WindowRef};
use helios_core::{ErrorCode, Point, Problem, Result};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// So often a second at most. One step of a model takes a second or more and needs one frame, so what counts is only that the
/// frame it gets is young. While nothing changes, the system sends none at all.
pub const FRAMES_A_SECOND: u32 = 10;
/// Pixels of a frame, 1280 × 800. In pictures of this size the models hit 12 of 12 buttons (docs/findings/runtime-proof.md). A
/// larger one costs memory with every frame and time with every step, because the engine has to read it.
pub const FRAME_PIXELS: u32 = 1_024_000;
/// If the system is silent for this long, nothing has changed: a change would have come by now.
fn quiet(pace: u32) -> Duration {
    Duration::from_millis(1500 / u64::from(pace.max(1)))
}

/// Which apps may never be in a picture, by their process and identifier: Helios itself, password managers, questions of the system.
pub type Hides = Arc<dyn Fn(u32, &str) -> bool + Send + Sync>;

pub trait Feed: Send + Sync {
    /// From now on shows this window, with the menus of its app and without anything of any other app. What was shown before ends.
    /// Returns when it runs. A stop that comes meanwhile wins. `ScreenNotAllowed` without the permission, and nothing is asked.
    fn watch(&self, app: &App, window: &WindowRef) -> Result<()>;
    /// The same for what is too quick for a model: up to so many frames a second.
    fn watch_fast(&self, app: &App, window: &WindowRef, _frames: u32) -> Result<()> {
        self.watch(app, window)
    }
    /// From now on shows the whole of this display, with the Dock and the menu bar, and without anything of the apps that `hides`
    /// names, also when they come up later. Otherwise like `watch`, except that one that already shows this goes on.
    fn watch_screen(&self, display: Rect, hides: Hides) -> Result<()>;
    /// What is shown, as it is at `since` or later. `ScreenNotAllowed` if the user has ended the pictures.
    fn newest(&self, since: Instant) -> Result<Picture>;
    /// The way models take it.
    fn jpeg(&self, picture: &Picture) -> Result<Vec<u8>>;
    /// The lines of text in it: what stands there, how sure that is, and where on the screen.
    fn read_text(&self, _picture: &Picture) -> Result<Vec<(String, f32, Rect)>> {
        Ok(vec![])
    }
    /// Ends it and forgets the last frame. Does not wait, from any thread.
    fn stop(&self);
}

struct State<T> {
    /// Rises with every start and stop. Whatever comes with another number comes too late.
    run: u64,
    /// See `quiet`.
    quiet: Duration,
    is_on: bool,
    frame: Option<T>,
    /// When the system last said how the window looks: with a frame, or that nothing has changed.
    heard: Option<Instant>,
    ended: Option<Problem>,
}

/// Keeps the newest frame of the feed that runs now.
pub struct Newest<T>(Arc<(Mutex<State<T>>, Condvar)>);

impl<T> Clone for Newest<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T> Default for Newest<T> {
    fn default() -> Self {
        Self(Arc::new((Mutex::new(State { run: 0, quiet: quiet(FRAMES_A_SECOND), is_on: false, frame: None, heard: None, ended: None }), Condvar::new())))
    }
}

impl<T> Newest<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.0.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    /// What was there before is let go outside the lock.
    fn change(&self, run: Option<u64>, change: impl FnOnce(&mut State<T>) -> Option<T>) -> bool {
        let mut state = self.state();
        if run.is_some_and(|run| run != state.run || !state.is_on) {
            return false;
        }
        let old = change(&mut state);
        drop(state);
        self.0.1.notify_all();
        drop(old);
        true
    }

    /// A new feed begins. Its number goes with everything it sends.
    pub fn begin(&self) -> u64 {
        self.begin_at(FRAMES_A_SECOND)
    }

    /// The same with so many frames a second.
    pub fn begin_at(&self, pace: u32) -> u64 {
        let mut run = 0;
        self.change(None, |state| {
            (state.run, state.is_on, state.heard, state.ended) = (state.run + 1, true, None, None);
            run = state.run;
            state.quiet = quiet(pace);
            state.frame.take()
        });
        run
    }
    pub fn stop(&self) {
        self.change(None, |state| {
            (state.run, state.is_on, state.heard, state.ended) = (state.run + 1, false, None, None);
            state.frame.take()
        });
    }
    /// Whether a feed runs that nobody has ended.
    pub fn is_running(&self) -> bool {
        self.state().is_on
    }
    /// False if it was stopped, or another one has begun.
    pub fn is_on(&self, run: u64) -> bool {
        let state = self.state();
        state.is_on && state.run == run
    }

    pub fn frame(&self, run: u64, frame: T, at: Instant) {
        self.change(Some(run), |state| {
            state.heard = Some(at);
            state.frame.replace(frame)
        });
    }
    /// Nothing has changed since the last frame.
    pub fn same(&self, run: u64, at: Instant) {
        self.change(Some(run), |state| {
            state.heard = Some(at);
            None
        });
    }
    /// The display has gone dark, or the system sends nothing for a while. The last frame proves nothing any more.
    pub fn nothing(&self, run: u64) {
        self.change(Some(run), |state| {
            state.heard = None;
            state.frame.take()
        });
    }
    /// The system or the user has ended it.
    pub fn ended(&self, run: u64, why: Problem) {
        self.change(Some(run), |state| {
            (state.is_on, state.ended) = (false, Some(why));
            state.frame.take()
        });
    }

    /// See `Feed::newest`. Waits until the system has said something after `since`, or was silent long enough. The first frame of
    /// a feed may take as long as `patience`.
    pub fn newest<R>(&self, since: Instant, patience: Duration, read: impl FnOnce(&T) -> R) -> Result<R>
    where
        T: Clone,
    {
        let start = Instant::now();
        let mut state = self.state();
        loop {
            if let Some(why) = &state.ended {
                return Err(why.clone());
            }
            if !state.is_on {
                return Err(Problem::new(ErrorCode::TargetGone).because("no feed"));
            }
            let is_new = state.heard.is_some_and(|heard| heard >= since) || since.elapsed() >= state.quiet;
            if let Some(frame) = state.frame.as_ref().filter(|_| is_new) {
                let frame = frame.clone();
                drop(state); // reading takes a moment, and the next frame may come
                return Ok(read(&frame));
            }
            let left = patience.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(Problem::new(ErrorCode::Unsupported).because("no frame"));
            }
            state = self.0.1.wait_timeout(state, left.min(Duration::from_millis(10))).unwrap_or_else(|broken| broken.into_inner()).0;
        }
    }
}

/// Side of the part around a point that is compared, in points. A button is about as large.
const AROUND: f64 = 32.0;
const CELLS: usize = 8;
/// So many of its 64 cells have to differ by so much in brightness, of 255.
const OTHER_CELLS: usize = 12;
const OTHER_BRIGHTNESS: u64 = 28;

/// Whether both show the same around this place on the screen. Not if one of them does not have it, or if they show different
/// parts of the screen.
pub fn same_around(one: &Picture, other: &Picture, at: Point) -> bool {
    one.captured == other.captured && alike_around(one, other, at)
}

/// The same for two pictures of different parts or sizes, such as one of the whole screen and one of a window.
pub fn alike_around(one: &Picture, other: &Picture, at: Point) -> bool {
    let (Some(one), Some(other)) = (around(one, at), around(other, at)) else { return false };
    one.iter().zip(&other).filter(|(one, other)| one.abs_diff(**other) >= OTHER_BRIGHTNESS).count() < OTHER_CELLS
}

/// The part of a picture around this place, as far as it goes. None if the place is not in it.
pub fn cut_out(picture: &Picture, at: Point, (wide, high): (f64, f64)) -> Option<Picture> {
    let (width, height, seen) = (picture.width as usize, picture.height as usize, picture.captured);
    if width == 0 || height == 0 || picture.rgba.len() != width * height * 4 || !seen.contains(at) {
        return None;
    }
    let (across, down) = (seen.width / width as f64, seen.height / height as f64);
    let pixel = |place: f64, start: f64, size: f64, most: usize| (((place - start) / size).max(0.0) as usize).min(most);
    let (left, right) = (pixel(at.x - wide, seen.x, across, width), pixel(at.x + wide, seen.x, across, width));
    let (top, bottom) = (pixel(at.y - high, seen.y, down, height), pixel(at.y + high, seen.y, down, height));
    let rgba = (top..bottom).flat_map(|row| &picture.rgba[(row * width + left) * 4..(row * width + right) * 4]).copied().collect();
    let captured = Rect::new(seen.x + left as f64 * across, seen.y + top as f64 * down, (right - left) as f64 * across, (bottom - top) as f64 * down);
    (right > left && bottom > top).then(|| Picture { rgba, width: (right - left) as u32, height: (bottom - top) as u32, captured })
}

/// How bright the cells around it are. At the edge the same pixels count more than once.
fn around(picture: &Picture, at: Point) -> Option<Vec<u64>> {
    let (width, height, seen) = (picture.width as usize, picture.height as usize, picture.captured);
    if width == 0 || height == 0 || picture.rgba.len() != width * height * 4 || !seen.contains(at) {
        return None;
    }
    let cell = AROUND / CELLS as f64;
    let pixel = |place: f64, start: f64, length: f64, pixels: usize| (((place - start) / length * pixels as f64).max(0.0) as usize).min(pixels - 1);
    let mut cells = Vec::with_capacity(CELLS * CELLS);
    for down in 0..CELLS {
        for across in 0..CELLS {
            let corner = Rect::new(at.x - AROUND / 2.0 + across as f64 * cell, at.y - AROUND / 2.0 + down as f64 * cell, cell, cell);
            let (left, right) = (pixel(corner.x, seen.x, seen.width, width), pixel(corner.x + cell, seen.x, seen.width, width));
            let (top, bottom) = (pixel(corner.y, seen.y, seen.height, height), pixel(corner.y + cell, seen.y, seen.height, height));
            let (mut sum, mut count) = (0, 0);
            for row in top..bottom.max(top + 1) {
                for p in picture.rgba[(row * width + left) * 4..(row * width + right.max(left + 1)) * 4].as_chunks::<4>().0 {
                    sum += u64::from(p[0]) * 299 + u64::from(p[1]) * 587 + u64::from(p[2]) * 114;
                    count += 1000;
                }
            }
            cells.push(sum / count);
        }
    }
    Some(cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    const SHORT: Duration = Duration::from_millis(400);

    fn get(newest: &Newest<u32>, since: Instant) -> std::result::Result<u32, ErrorCode> {
        newest.newest(since, SHORT, |frame| *frame).map_err(|problem| problem.code)
    }

    #[test]
    fn only_the_newest_frame_is_kept() {
        let (newest, held) = (Newest::default(), Arc::new(()));
        let run = newest.begin();
        for _ in 0..50 {
            newest.frame(run, held.clone(), Instant::now());
        }
        assert_eq!(Arc::strong_count(&held), 2, "one frame, however many have come");
        newest.stop();
        assert_eq!(Arc::strong_count(&held), 1, "and none after the stop");
        newest.frame(run, held.clone(), Instant::now());
        assert_eq!(Arc::strong_count(&held), 1, "what comes too late is not kept");
    }

    #[test]
    fn a_frame_from_before_does_not_count() {
        let newest = Newest::default();
        let run = newest.begin();
        newest.frame(run, 1, Instant::now());
        let clicked = Instant::now() + Duration::from_millis(1);
        let later = newest.clone();
        let sender = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            later.frame(run, 2, Instant::now());
        });
        assert_eq!(get(&newest, clicked), Ok(2), "it waits for the picture after the click");
        sender.join().unwrap();
        newest.same(run, Instant::now() + Duration::from_millis(5));
        assert_eq!(get(&newest, Instant::now()), Ok(2), "the system says that nothing has changed");
    }

    /// A still window sends nothing. Its last frame is old and shows the present all the same, as long as the feed runs.
    #[test]
    fn silence_means_that_nothing_has_changed() {
        let newest = Newest::default();
        let run = newest.begin();
        newest.frame(run, 7, Instant::now());
        thread::sleep(Duration::from_millis(5));
        let start = Instant::now();
        assert_eq!(get(&newest, start), Ok(7));
        assert!(start.elapsed() >= quiet(FRAMES_A_SECOND), "only after a change would have come: {:?}", start.elapsed());
        newest.nothing(run);
        assert_eq!(get(&newest, start), Err(ErrorCode::Unsupported), "the display is dark");
    }

    #[test]
    fn a_feed_that_has_ended_shows_nothing() {
        let newest = Newest::default();
        assert_eq!(get(&newest, Instant::now()), Err(ErrorCode::TargetGone), "none has begun");
        assert!(!newest.is_running());
        let first = newest.begin();
        newest.frame(first, 1, Instant::now());
        let second = newest.begin();
        assert!(!newest.is_on(first) && newest.is_on(second));
        newest.frame(first, 1, Instant::now());
        newest.ended(first, Problem::new(ErrorCode::Unsupported));
        assert_eq!(get(&newest, Instant::now()), Err(ErrorCode::Unsupported), "nothing of the first one counts for the second");
        assert!(newest.is_on(second));
        newest.frame(second, 2, Instant::now());
        newest.ended(second, Problem::new(ErrorCode::ScreenNotAllowed));
        assert_eq!((get(&newest, Instant::now()), newest.is_on(second)), (Err(ErrorCode::ScreenNotAllowed), false));
        let third = newest.begin();
        newest.frame(third, 3, Instant::now());
        assert_eq!(get(&newest, Instant::now() - Duration::from_millis(50)), Ok(3), "a new one begins clean");
    }

    #[test]
    fn a_stop_ends_the_waiting() {
        let newest: Newest<u32> = Newest::default();
        newest.begin();
        let stopper = newest.clone();
        let start = Instant::now();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            stopper.stop();
        });
        assert_eq!(get(&newest, start), Err(ErrorCode::TargetGone));
        assert!(start.elapsed() < SHORT / 2);
    }

    /// A window of 400 × 300 points on a display to the left, in twice as many pixels, with a button of this grey at 100, 100.
    fn window(button: u8, elsewhere: u8) -> Picture {
        let (width, height) = (800u32, 600u32);
        let color = |x: u32, y: u32| match (x, y) {
            (180..=220, 180..=220) => button,
            (400.., _) => elsewhere,
            _ => 128,
        };
        let rgba = (0..height).flat_map(|y| (0..width).flat_map(move |x| [color(x, y), color(x, y), color(x, y), 255])).collect();
        Picture { rgba, width, height, captured: Rect::new(-1000.0, 50.0, 400.0, 300.0) }
    }

    #[test]
    fn sees_whether_the_same_lies_there() {
        let at = Point::new(-900.0, 150.0);
        let before = window(255, 0);
        assert!(same_around(&before, &window(255, 0), at));
        assert!(same_around(&before, &window(255, 200), at), "a film that runs beside it does not matter");
        assert!(same_around(&before, &window(240, 0), at), "nor does a shade");
        assert!(!same_around(&before, &window(0, 0), at), "another button, or none");
        let moved = Picture { captured: Rect::new(-990.0, 50.0, 400.0, 300.0), ..window(255, 0) };
        assert!(!same_around(&before, &moved, at), "another part of the screen");
        assert!(!same_around(&before, &before, Point::new(0.0, 0.0)), "nobody has seen this place");
        for corner in [Point::new(-1000.0, 50.0), Point::new(-601.0, 349.0)] {
            assert!(same_around(&before, &window(255, 0), corner), "{corner:?}");
        }
        assert!(!same_around(&Picture { rgba: vec![], ..window(0, 0) }, &before, at));
    }
}
