//! A running picture that a test has painted.
use helios_core::{ErrorCode, Problem, Rect, Result};
use helios_platform::{App, Feed, Picture, WindowRef, feed::Hides};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

type Then = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    /// The part of the screen it shows, while it runs.
    shows: Option<Rect>,
    hides: Option<Hides>,
    /// Parts of the screen with their brightness. Everything else is grey.
    painted: Vec<(Rect, u8)>,
    /// Words that stand in the picture, how sure that is, and where on the screen.
    written: Vec<(String, f32, Rect)>,
    refuses: Option<ErrorCode>,
    lost: Option<ErrorCode>,
    then: Option<Then>,
    /// Run before the look with their number, counted from the beginning.
    later: Vec<(usize, Then)>,
    looks: usize,
    log: Vec<String>,
}

#[derive(Default)]
pub struct FakeFeed(Mutex<State>);

impl FakeFeed {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    pub fn new() -> Arc<Self> {
        Arc::default()
    }
    /// Whether the picture of the screen that runs now leaves this app out.
    pub fn hides(&self, pid: u32, id: &str) -> bool {
        self.state().hides.as_ref().is_some_and(|hides| hides(pid, id))
    }
    pub fn is_on(&self) -> bool {
        self.state().shows.is_some()
    }
    pub fn paint(&self, part: Rect, brightness: u8) {
        self.state().painted.push((part, brightness));
    }
    pub fn write(&self, words: &str, at: Rect) {
        self.state().written.push((words.into(), 0.9, at));
    }
    /// Runs this just before somebody looks for the `number`th time.
    pub fn before_look(&self, number: usize, run: impl FnOnce() + Send + 'static) {
        self.state().later = vec![(number, Box::new(run))];
    }
    /// The same beside what is set already.
    pub fn before_look_also(&self, number: usize, run: impl FnOnce() + Send + 'static) {
        self.state().later.push((number, Box::new(run)));
    }
    pub fn looks(&self) -> usize {
        self.state().looks
    }
    /// It cannot begin, for this reason. None: it can again.
    pub fn refuses(&self, why: Option<ErrorCode>) {
        self.state().refuses = why;
    }
    /// The system or the user ends the one that runs.
    pub fn ends(&self, why: ErrorCode) {
        self.state().lost = Some(why);
    }
    /// Runs this the next time it begins, just before it does.
    pub fn before_it_begins(&self, run: impl FnOnce() + Send + 'static) {
        self.state().then = Some(Box::new(run));
    }
    /// What has happened since the last look.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.state().log)
    }
}

impl Feed for FakeFeed {
    fn watch(&self, app: &App, window: &WindowRef) -> Result<()> {
        let then = self.state().then.take();
        if let Some(run) = then {
            run();
        }
        let mut state = self.state();
        let Rect { x, y, width, height } = window.frame;
        state.log.push(format!("watch {} {x} {y} {width} {height}", app.name));
        state.lost = None;
        if let Some(why) = state.refuses {
            state.shows = None;
            return Err(Problem::new(why));
        }
        state.shows = Some(window.frame);
        Ok(())
    }

    fn watch_screen(&self, display: Rect, hides: Hides) -> Result<()> {
        let then = self.state().then.take();
        if let Some(run) = then {
            run();
        }
        let mut state = self.state();
        state.hides = Some(hides);
        if state.shows == Some(display) && state.lost.is_none() && state.refuses.is_none() {
            return Ok(());
        }
        let Rect { x, y, width, height } = display;
        state.log.push(format!("screen {x} {y} {width} {height}"));
        state.lost = None;
        if let Some(why) = state.refuses {
            state.shows = None;
            return Err(Problem::new(why));
        }
        state.shows = Some(display);
        Ok(())
    }

    /// One pixel for every point.
    fn newest(&self, _: Instant) -> Result<Picture> {
        let mut state = self.state();
        state.looks += 1;
        let looks = state.looks;
        if let Some(at) = state.later.iter().position(|(number, _)| *number == looks) {
            let (_, run) = state.later.remove(at);
            drop(state);
            run();
            state = self.state();
        }
        if let Some(why) = state.lost.take() {
            state.shows = None;
            return Err(Problem::new(why));
        }
        let captured = state.shows.ok_or_else(|| Problem::new(ErrorCode::TargetGone))?;
        let (width, height) = (captured.width as usize, captured.height as usize);
        let mut rgba = [128, 128, 128, 255].repeat(width * height);
        for (part, brightness) in &state.painted {
            let Some(part) = part.overlap(&captured) else { continue };
            for y in (part.y - captured.y) as usize..((part.y + part.height - captured.y) as usize).min(height) {
                let row = (part.x - captured.x) as usize..((part.x + part.width - captured.x) as usize).min(width);
                rgba[(y * width + row.start) * 4..(y * width + row.end) * 4].as_chunks_mut::<4>().0.fill([*brightness, *brightness, *brightness, 255]);
            }
        }
        Ok(Picture { rgba, width: width as u32, height: height as u32, captured })
    }

    fn read_text(&self, picture: &Picture) -> Result<Vec<(String, f32, Rect)>> {
        Ok(self.state().written.iter().filter(|(_, _, at)| at.overlap(&picture.captured).is_some()).cloned().collect())
    }
    fn jpeg(&self, _: &Picture) -> Result<Vec<u8>> {
        Ok(b"\xff\xd8\xfffake".to_vec())
    }

    fn stop(&self) {
        let mut state = self.state();
        if state.shows.take().is_some() {
            state.log.push("stop".into());
        }
    }
}
