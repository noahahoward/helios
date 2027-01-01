//! The orb on its way out of the corner. It has a window of its own: the orb itself is on the screen exactly as long as Helios can hear, and here
//! nothing is heard yet.
use super::{voice::orb_middle, *};
use crate::pull::{Shape, pulling, slipping, tap};
use helios_screens::PullWindow;

const SIDE: f64 = 300.0;
/// So far the mouse may tremble in the corner.
const STAYS: f64 = 24.0;

pub(super) struct Pull {
    window: PullWindow,
    ticking: Timer,
    now: Cell<Option<Pulling>>,
}

#[derive(Clone, Copy)]
struct Pulling {
    began: Instant,
    corner: Point,
    still: bool,
    taps: usize,
    shape: Shape,
    /// The mouse has left before it came free.
    slips: Option<Instant>,
    is_free: bool,
}

impl Pull {
    pub(super) fn new() -> Result<Self, slint::PlatformError> {
        Ok(Self { window: PullWindow::new()?, ticking: Timer::default(), now: Cell::new(None) })
    }
}

impl App {
    /// The mouse was thrown into the corner for voice. Ending is done at once, beginning only if it stays there.
    pub(super) fn thrown_for_voice(&self) {
        let Some(voice) = self.voice.as_ref().filter(|voice| voice.state() == helios_voice::State::Off) else { return self.toggle_voice() };
        let corner = self.desk.mouse();
        let area = self.area_with_mouse();
        let Some((bounds, area)) = self.desk.displays().containing(corner).map(|display| display.bounds).zip(area) else { return self.toggle_voice() };
        if self.asks.get() || self.model.borrow().arbiter.is_locked() || voice.pull.now.get().is_some() {
            return;
        }
        let window = &voice.pull.window;
        self.follow_dock();
        let (right, bottom) = (bounds.x + bounds.width, bounds.y + bounds.height);
        let to = orb_middle(area, self.floor(area));
        // With a high Dock its place lies further up than this window reaches. Then the orb itself takes the last step.
        window.set_to_x((right - to.x).min(SIDE - 70.0) as f32);
        window.set_to_y((bottom - to.y).min(SIDE - 70.0) as f32);
        window.window().set_position(LogicalPosition::new((right - SIDE) as f32, (bottom - SIDE) as f32));
        let still = self.desk.reduces_motion();
        voice.pull.now.set(Some(Pulling { began: Instant::now(), corner, still, taps: 0, shape: Shape::default(), slips: None, is_free: false }));
        self.tick_pull(Instant::now());
        let typing_in = self.window_with_keyboard();
        let front = self.apps.front().map(|app| app.pid);
        if window.show().is_err() {
            voice.pull.now.set(None);
            return self.toggle_voice();
        }
        self.when_ready(window, move |app, pull| {
            app.desk.hover(&pull.window().window_handle());
            if let Some(name) = typing_in {
                app.bring_back(name, front);
            }
        });
        let me = self.me.clone();
        voice.pull.ticking.start(TimerMode::Repeated, tunables::PULL_TICK, move || {
            if let Some(app) = me.upgrade() {
                app.tick_pull(Instant::now());
            }
        });
    }

    pub(super) fn tick_pull(&self, now: Instant) {
        let Some(voice) = &self.voice else { return };
        let Some(mut pull) = voice.pull.now.get() else { return };
        let seconds = now.saturating_duration_since(pull.began).as_secs_f64();
        let at = self.desk.mouse();
        if !pull.is_free && pull.slips.is_none() && (at.x - pull.corner.x).hypot(at.y - pull.corner.y) > STAYS {
            pull.slips = Some(now);
        }
        let shape = match pull.slips {
            Some(since) => slipping(pull.shape, now.saturating_duration_since(since).as_secs_f64()),
            None => {
                // Several at once would be felt as one.
                let mut due = None;
                while let Some((_, how)) = tap(pull.taps).filter(|(when, _)| *when <= seconds) {
                    due = Some(how);
                    pull.taps += 1;
                }
                if let Some(how) = due {
                    self.desk.tap(how);
                }
                pulling(seconds, pull.still)
            }
        };
        if let Some(shape) = shape {
            let window = &voice.pull.window;
            window.set_reach(shape.reach as f32);
            window.set_size(shape.size as f32);
            window.set_band(shape.band as f32);
            if pull.slips.is_none() {
                pull.shape = shape;
            }
        }
        let comes_free = !pull.is_free && pull.slips.is_none() && seconds >= tunables::CORNER_HOLD;
        pull.is_free |= comes_free;
        voice.pull.now.set(shape.is_some().then_some(pull));
        if shape.is_none() {
            voice.pull.ticking.stop();
            let _ = voice.pull.window.hide();
        }
        // It may have been begun in another way meanwhile.
        if comes_free && voice.state() == helios_voice::State::Off {
            self.toggle_voice();
        }
    }
}
