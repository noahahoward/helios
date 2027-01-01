//! Leads the cursor Helios shows over other apps, or the ring around the real pointer if that goes along: where it is, when it has arrived, and that it stands still after a stop.
//! Knows no windows and no clock, so everything here can be tested.
use helios_core::{Glide, Point, Rect, settings::CursorMovement, tunables::*};
use helios_platform::{Cursor, Displays, Overlay};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Stops the cursor from any thread, at once.
#[derive(Clone, Default)]
pub struct Freeze(Arc<AtomicBool>);

impl Freeze {
    pub fn freeze(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    /// Only for what the user started or continued. A task that was stopped must not get the cursor going again.
    pub fn thaw(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
    pub fn is_frozen(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub struct Guide<O> {
    pub overlay: O,
    pub displays: Displays,
    pub movement: CursorMovement,
    pub reduce_motion: bool,
    /// The task moves the real pointer, and what is drawn here surrounds it.
    goes_along: bool,
    freeze: Freeze,
    state: Cursor,
    position: Option<Point>,
    glide: Option<Glide>,
    hide_at: Option<f64>,
}

/// A window is seen a moment after it was moved, the real pointer at once. So the ring is moved to where the pointer will be then.
const AHEAD: f64 = 0.012;
/// If the pointer is this far from the common way, somebody else has it. In points.
const ASTRAY: f64 = 150.0;

impl<O: Overlay> Guide<O> {
    pub fn new(overlay: O, displays: Displays) -> Self {
        Self {
            overlay,
            displays,
            movement: CursorMovement::Natural,
            reduce_motion: false,
            goes_along: false,
            freeze: Freeze::default(),
            state: Cursor::Hidden,
            position: None,
            glide: None,
            hide_at: None,
        }
    }
    pub fn set_goes_along(&mut self, on: bool) {
        if std::mem::replace(&mut self.goes_along, on) != on {
            self.overlay.with_pointer(on);
        }
    }
    pub fn freezer(&self) -> Freeze {
        self.freeze.clone()
    }
    pub fn state(&self) -> Cursor {
        self.state
    }
    pub fn position(&self) -> Option<Point> {
        self.position
    }
    /// `mouse` is where the cursor appears if it was hidden.
    pub fn show(&mut self, state: Cursor, mouse: Point, now: f64) {
        self.state = state;
        self.hide_at = matches!(state, Cursor::Done | Cursor::Failed).then(|| now + RESULT_SHOWN.as_secs_f64());
        // The colour of Helios means that it has the pointer. In a pause and before a question the user has it.
        if state == Cursor::Hidden || self.goes_along && matches!(state, Cursor::Paused | Cursor::Approval) {
            self.hide();
            return;
        }
        if self.position.is_none() {
            self.place(mouse);
        }
        if !matches!(state, Cursor::Clicking | Cursor::Moving) {
            self.overlay.ring(None);
        }
        self.overlay.show(state);
        self.edges(self.position);
    }
    /// Sets off, and says how many seconds the way takes.
    pub fn travel(&mut self, to: Point, highlight: Option<Rect>, mouse: Point, now: f64) -> f64 {
        if self.freeze.is_frozen() {
            return 0.0;
        }
        (self.state, self.hide_at) = (Cursor::Moving, None);
        self.overlay.show(Cursor::Moving);
        self.overlay.ring(highlight);
        self.edges(Some(to));
        let from = if self.goes_along { mouse } else { self.position.unwrap_or(to) };
        let seconds = Glide::seconds((to.x - from.x).hypot(to.y - from.y), self.movement, self.reduce_motion);
        self.glide = Some(Glide { from, to, start: now, seconds });
        if from == to || seconds == 0.0 {
            self.glide = None;
            self.place(to);
        }
        if from == to { 0.0 } else { seconds }
    }
    pub fn is_travelling(&self) -> bool {
        self.glide.is_some()
    }
    /// Moves everything to where it belongs now. Says whether there is more to come.
    pub fn tick(&mut self, mouse: Point, now: f64) -> bool {
        if self.freeze.is_frozen() {
            self.glide = None;
        }
        if let Some(glide) = self.glide {
            let there = glide.position(now);
            let is_astray = self.goes_along && (there.x - mouse.x).hypot(there.y - mouse.y) > ASTRAY;
            self.place(if self.goes_along { glide.position(now + AHEAD) } else { there });
            self.glide = self.glide.filter(|glide| !glide.is_over(now) && !is_astray);
        }
        if self.goes_along && self.glide.is_none() && self.position.is_some_and(|at| at != mouse) {
            self.place(mouse);
        }
        if self.hide_at.is_some_and(|time| now >= time) {
            self.state = Cursor::Hidden;
            self.hide();
        }
        self.glide.is_some() || self.hide_at.is_some() || self.goes_along && self.position.is_some()
    }
    /// A display was unplugged, added or moved. Nothing may be left hanging where a display used to be.
    pub fn displays_changed(&mut self, displays: Displays) {
        self.displays = displays;
        self.overlay.ring(None);
        match self.position {
            Some(at) if self.displays.containing(at).is_some() => self.edges(Some(at)),
            Some(_) => {
                self.state = Cursor::Hidden;
                self.hide();
            }
            None => {}
        }
    }

    fn place(&mut self, at: Point) {
        self.position = Some(at);
        self.overlay.place(at);
    }

    fn edges(&mut self, at: Option<Point>) {
        self.overlay.edges(at.and_then(|at| self.displays.containing(at)).map(|display| display.id));
    }

    fn hide(&mut self) {
        (self.position, self.glide, self.hide_at) = (None, None, None);
        self.overlay.ring(None);
        self.overlay.edges(None);
        self.overlay.show(Cursor::Hidden);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::Display;

    #[derive(Default)]
    struct Paper {
        state: Option<Cursor>,
        at: Option<Point>,
        ring: Option<Rect>,
        edges: Option<u32>,
        with_pointer: bool,
    }
    impl Overlay for Paper {
        fn with_pointer(&mut self, on: bool) {
            self.with_pointer = on;
        }
        fn show(&mut self, state: Cursor) {
            self.state = Some(state);
        }
        fn place(&mut self, at: Point) {
            self.at = Some(at);
        }
        fn ring(&mut self, around: Option<Rect>) {
            self.ring = around;
        }
        fn edges(&mut self, display: Option<u32>) {
            self.edges = display;
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.001
    }

    const MOUSE: Point = Point::new(100.0, 300.0);
    const TARGET: Point = Point::new(700.0, 300.0);

    fn display(id: u32, x: f64) -> Display {
        Display { id, bounds: Rect::new(x, 0.0, 1000.0, 800.0), scale: 2.0, name: String::new(), is_main: x == 0.0 }
    }
    fn guide() -> Guide<Paper> {
        Guide::new(Paper::default(), Displays(vec![display(1, 0.0), display(2, 1000.0)]))
    }

    #[test]
    fn arrives_where_it_should_go() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        assert_eq!((guide.overlay.at, guide.overlay.edges), (Some(MOUSE), Some(1)), "it appears where the mouse is");
        let button = Rect::new(690.0, 290.0, 20.0, 20.0);
        guide.travel(TARGET, Some(button), MOUSE, 1.0);
        assert_eq!((guide.state(), guide.overlay.ring), (Cursor::Moving, Some(button)));
        assert!(guide.is_travelling() && guide.tick(MOUSE, 1.1));
        let on_the_way = guide.position().unwrap();
        assert!(on_the_way.x > MOUSE.x && on_the_way.x < TARGET.x && guide.overlay.at == Some(on_the_way));
        assert!(!guide.tick(MOUSE, 9.0) && !guide.is_travelling(), "late frames do no harm");
        assert_eq!((guide.position(), guide.overlay.at), (Some(TARGET), Some(TARGET)));
    }

    /// The ring and the real pointer take the same way, and it stays with the pointer until that belongs to the user again.
    #[test]
    fn stays_with_the_real_pointer() {
        let mut guide = guide();
        guide.set_goes_along(true);
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        assert!(guide.overlay.with_pointer && guide.overlay.at == Some(MOUSE));
        assert!(guide.tick(Point::new(130.0, 300.0), 1.0) && guide.overlay.at == Some(Point::new(130.0, 300.0)), "for as long as it is seen");
        let seconds = guide.travel(TARGET, None, MOUSE, 2.0);
        let way = Glide { from: MOUSE, to: TARGET, start: 2.0, seconds };
        for now in [2.05, 2.15, 2.25] {
            assert!(guide.tick(way.position(now), now));
            let (ring, next) = (guide.overlay.at.unwrap(), way.position(now + AHEAD));
            assert!(close(ring.x, next.x) && close(ring.y, next.y), "a little ahead, because a window is seen later");
        }
        assert!(guide.tick(TARGET, 9.0) && guide.overlay.at == Some(TARGET));
        // The user pulls it away in the middle of the next one.
        guide.travel(MOUSE, None, TARGET, 10.0);
        guide.tick(Point::new(900.0, 700.0), 10.2);
        assert!(guide.overlay.at == Some(Point::new(900.0, 700.0)) && !guide.is_travelling());
        for state in [Cursor::Paused, Cursor::Approval] {
            guide.show(Cursor::Thinking, MOUSE, 11.0);
            guide.show(state, MOUSE, 11.0);
            assert!(guide.position().is_none() && guide.overlay.state == Some(Cursor::Hidden) && !guide.tick(MOUSE, 11.1), "{state:?}");
        }
    }

    #[test]
    fn jumps_when_motion_is_reduced() {
        let mut guide = guide();
        guide.reduce_motion = true;
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(TARGET, None, MOUSE, 1.0);
        assert!(!guide.is_travelling() && guide.overlay.at == Some(TARGET));
    }

    #[test]
    fn ring_stays_only_for_the_click() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(TARGET, Some(Rect::new(1.0, 2.0, 3.0, 4.0)), MOUSE, 1.0);
        guide.tick(MOUSE, 5.0);
        guide.show(Cursor::Clicking, MOUSE, 5.0);
        assert!(guide.overlay.ring.is_some() && guide.position() == Some(TARGET), "it does not jump back to the mouse");
        guide.show(Cursor::Observing, MOUSE, 5.1);
        assert_eq!(guide.overlay.ring, None);
    }

    #[test]
    fn stands_still_after_a_stop() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(TARGET, None, MOUSE, 1.0);
        guide.tick(MOUSE, 1.1);
        let place = guide.position();
        let freezer = guide.freezer();
        std::thread::spawn(move || freezer.freeze()).join().unwrap();
        assert!(!guide.tick(MOUSE, 1.2) && !guide.is_travelling(), "whoever waits for the cursor is let go");
        assert_eq!(guide.position(), place, "not one more step");
        guide.show(Cursor::Thinking, MOUSE, 1.3);
        guide.travel(TARGET, None, MOUSE, 1.3);
        guide.tick(MOUSE, 3.0);
        assert_eq!(guide.position(), place, "nor for a task that has not noticed the stop");
        guide.freezer().thaw();
        guide.travel(TARGET, None, MOUSE, 4.0);
        guide.tick(MOUSE, 6.0);
        assert_eq!(guide.position(), Some(TARGET));
    }

    #[test]
    fn result_goes_away_by_itself() {
        let mut guide = guide();
        guide.show(Cursor::Done, MOUSE, 1.0);
        assert!(guide.tick(MOUSE, 2.0) && guide.state() == Cursor::Done);
        assert!(!guide.tick(MOUSE, 2.3));
        assert_eq!((guide.state(), guide.overlay.state, guide.overlay.edges, guide.position()), (Cursor::Hidden, Some(Cursor::Hidden), None, None));
        guide.show(Cursor::Failed, MOUSE, 5.0);
        guide.show(Cursor::Thinking, MOUSE, 5.5);
        guide.tick(MOUSE, 9.0);
        assert_eq!(guide.state(), Cursor::Thinking, "a new task keeps its cursor");
    }

    #[test]
    fn edges_show_the_display_it_goes_to() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(Point::new(1500.0, 10.0), None, MOUSE, 1.0);
        assert_eq!(guide.overlay.edges, Some(2));
    }

    #[test]
    fn nothing_stays_where_a_display_was() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, Point::new(1500.0, 10.0), 1.0);
        guide.travel(Point::new(1600.0, 10.0), Some(Rect::new(1590.0, 0.0, 20.0, 20.0)), MOUSE, 1.0);
        guide.displays_changed(Displays(vec![display(1, 0.0), display(7, 1000.0)]));
        assert_eq!((guide.overlay.edges, guide.overlay.ring), (Some(7), None), "another display is in its place");
        guide.displays_changed(Displays(vec![display(1, 0.0)]));
        assert_eq!((guide.state(), guide.overlay.edges, guide.position(), guide.is_travelling()), (Cursor::Hidden, None, None, false));
    }
}
