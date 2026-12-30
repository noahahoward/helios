//! Leads the cursor Helios shows over other apps: where it is, when it has arrived, and that it stands still after a stop.
//! Knows no windows and no clock, so everything here can be tested.
use helios_core::{Point, Rect, settings::CursorMovement, tunables::*};
use helios_platform::{Cursor, Displays, Overlay};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// One glide of the cursor: where it is at any moment. Times are seconds of any clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glide {
    pub from: Point,
    pub to: Point,
    pub start: f64,
    pub seconds: f64,
}

impl Glide {
    pub fn seconds(distance: f64, movement: CursorMovement, reduce_motion: bool) -> f64 {
        let natural = (GLIDE_START + distance / GLIDE_SPEED).clamp(GLIDE_SHORTEST, GLIDE_LONGEST);
        match movement {
            _ if reduce_motion => 0.0,
            CursorMovement::Natural => natural,
            CursorMovement::Fast => natural / 2.0,
            CursorMovement::Instant => 0.0,
        }
    }
    pub fn is_over(&self, at: f64) -> bool {
        at >= self.start + self.seconds
    }
    pub fn position(&self, at: f64) -> Point {
        if self.is_over(at) {
            return self.to;
        }
        if at <= self.start {
            return self.from;
        }
        let part = (at - self.start) / self.seconds;
        let eased = if part < 0.5 { 4.0 * part.powi(3) } else { 1.0 - (2.0 - 2.0 * part).powi(3) / 2.0 };
        let (dx, dy) = (self.to.x - self.from.x, self.to.y - self.from.y);
        // A hand does not move in a straight line. The arc is 6% of the way at its highest, across the direction of travel.
        let arc = (eased * std::f64::consts::PI).sin() * 0.06;
        Point::new(self.from.x + dx * eased + dy * arc, self.from.y + dy * eased - dx * arc)
    }
}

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
    freeze: Freeze,
    state: Cursor,
    position: Option<Point>,
    glide: Option<Glide>,
    hide_at: Option<f64>,
}

impl<O: Overlay> Guide<O> {
    pub fn new(overlay: O, displays: Displays) -> Self {
        Self {
            overlay,
            displays,
            movement: CursorMovement::Natural,
            reduce_motion: false,
            freeze: Freeze::default(),
            state: Cursor::Hidden,
            position: None,
            glide: None,
            hide_at: None,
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
        if state == Cursor::Hidden {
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
    /// Sets off. It has arrived when `is_travelling` says no.
    pub fn travel(&mut self, to: Point, highlight: Option<Rect>, now: f64) {
        if self.freeze.is_frozen() {
            return;
        }
        (self.state, self.hide_at) = (Cursor::Moving, None);
        self.overlay.show(Cursor::Moving);
        self.overlay.ring(highlight);
        self.edges(Some(to));
        let from = self.position.unwrap_or(to);
        let seconds = Glide::seconds((to.x - from.x).hypot(to.y - from.y), self.movement, self.reduce_motion);
        self.glide = Some(Glide { from, to, start: now, seconds });
        if from == to || seconds == 0.0 {
            self.glide = None;
            self.place(to);
        }
    }
    pub fn is_travelling(&self) -> bool {
        self.glide.is_some()
    }
    /// Moves everything to where it belongs now. Says whether there is more to come.
    pub fn tick(&mut self, now: f64) -> bool {
        if self.freeze.is_frozen() {
            self.glide = None;
        }
        if let Some(glide) = self.glide {
            self.place(glide.position(now));
            self.glide = self.glide.filter(|glide| !glide.is_over(now));
        }
        if self.hide_at.is_some_and(|time| now >= time) {
            self.state = Cursor::Hidden;
            self.hide();
        }
        self.glide.is_some() || self.hide_at.is_some()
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
    }
    impl Overlay for Paper {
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

    const MOUSE: Point = Point::new(100.0, 300.0);
    const TARGET: Point = Point::new(700.0, 300.0);

    fn display(id: u32, x: f64) -> Display {
        Display { id, bounds: Rect::new(x, 0.0, 1000.0, 800.0), scale: 2.0, name: String::new(), is_main: x == 0.0 }
    }
    fn guide() -> Guide<Paper> {
        Guide::new(Paper::default(), Displays(vec![display(1, 0.0), display(2, 1000.0)]))
    }
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn travel_time() {
        use CursorMovement::*;
        for (distance, seconds) in [(0.0, 0.15), (960.0, 0.42), (5000.0, 0.45)] {
            assert!(close(Glide::seconds(distance, Natural, false), seconds), "{distance}");
            assert!(close(Glide::seconds(distance, Fast, false), seconds / 2.0));
            assert_eq!((Glide::seconds(distance, Instant, false), Glide::seconds(distance, Natural, true)), (0.0, 0.0));
        }
    }

    #[test]
    fn glides_from_start_to_end() {
        let glide = Glide { from: Point::new(0.0, 0.0), to: Point::new(960.0, 0.0), start: 10.0, seconds: 0.42 };
        assert_eq!((glide.position(9.0), glide.position(10.42), glide.position(99.0)), (glide.from, glide.to, glide.to));
        let xs: Vec<_> = (0..=21).map(|i| glide.position(10.0 + f64::from(i) * 0.02).x).collect();
        assert!(xs.windows(2).all(|pair| pair[0] <= pair[1]), "never backwards");
        let half = glide.position(10.21);
        assert!((half.x - 480.0).abs() < 1.0 && half.y != 0.0 && half.y.abs() < 80.0, "a slight arc: {half:?}");
        assert!(!glide.is_over(10.41) && glide.is_over(10.43));
        let none = Glide { seconds: 0.0, ..glide };
        assert!(none.is_over(10.0) && none.position(10.0) == none.to);
    }

    #[test]
    fn arrives_where_it_should_go() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        assert_eq!((guide.overlay.at, guide.overlay.edges), (Some(MOUSE), Some(1)), "it appears where the mouse is");
        let button = Rect::new(690.0, 290.0, 20.0, 20.0);
        guide.travel(TARGET, Some(button), 1.0);
        assert_eq!((guide.state(), guide.overlay.ring), (Cursor::Moving, Some(button)));
        assert!(guide.is_travelling() && guide.tick(1.1));
        let on_the_way = guide.position().unwrap();
        assert!(on_the_way.x > MOUSE.x && on_the_way.x < TARGET.x && guide.overlay.at == Some(on_the_way));
        assert!(!guide.tick(9.0) && !guide.is_travelling(), "late frames do no harm");
        assert_eq!((guide.position(), guide.overlay.at), (Some(TARGET), Some(TARGET)));
    }

    #[test]
    fn jumps_when_motion_is_reduced() {
        let mut guide = guide();
        guide.reduce_motion = true;
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(TARGET, None, 1.0);
        assert!(!guide.is_travelling() && guide.overlay.at == Some(TARGET));
    }

    #[test]
    fn ring_stays_only_for_the_click() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(TARGET, Some(Rect::new(1.0, 2.0, 3.0, 4.0)), 1.0);
        guide.tick(5.0);
        guide.show(Cursor::Clicking, MOUSE, 5.0);
        assert!(guide.overlay.ring.is_some() && guide.position() == Some(TARGET), "it does not jump back to the mouse");
        guide.show(Cursor::Observing, MOUSE, 5.1);
        assert_eq!(guide.overlay.ring, None);
    }

    #[test]
    fn stands_still_after_a_stop() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(TARGET, None, 1.0);
        guide.tick(1.1);
        let place = guide.position();
        let freezer = guide.freezer();
        std::thread::spawn(move || freezer.freeze()).join().unwrap();
        assert!(!guide.tick(1.2) && !guide.is_travelling(), "whoever waits for the cursor is let go");
        assert_eq!(guide.position(), place, "not one more step");
        guide.show(Cursor::Thinking, MOUSE, 1.3);
        guide.travel(TARGET, None, 1.3);
        guide.tick(3.0);
        assert_eq!(guide.position(), place, "nor for a task that has not noticed the stop");
        guide.freezer().thaw();
        guide.travel(TARGET, None, 4.0);
        guide.tick(6.0);
        assert_eq!(guide.position(), Some(TARGET));
    }

    #[test]
    fn result_goes_away_by_itself() {
        let mut guide = guide();
        guide.show(Cursor::Done, MOUSE, 1.0);
        assert!(guide.tick(2.0) && guide.state() == Cursor::Done);
        assert!(!guide.tick(2.3));
        assert_eq!((guide.state(), guide.overlay.state, guide.overlay.edges, guide.position()), (Cursor::Hidden, Some(Cursor::Hidden), None, None));
        guide.show(Cursor::Failed, MOUSE, 5.0);
        guide.show(Cursor::Thinking, MOUSE, 5.5);
        guide.tick(9.0);
        assert_eq!(guide.state(), Cursor::Thinking, "a new task keeps its cursor");
    }

    #[test]
    fn edges_show_the_display_it_goes_to() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, MOUSE, 1.0);
        guide.travel(Point::new(1500.0, 10.0), None, 1.0);
        assert_eq!(guide.overlay.edges, Some(2));
    }

    #[test]
    fn nothing_stays_where_a_display_was() {
        let mut guide = guide();
        guide.show(Cursor::Thinking, Point::new(1500.0, 10.0), 1.0);
        guide.travel(Point::new(1600.0, 10.0), Some(Rect::new(1590.0, 0.0, 20.0, 20.0)), 1.0);
        guide.displays_changed(Displays(vec![display(1, 0.0), display(7, 1000.0)]));
        assert_eq!((guide.overlay.edges, guide.overlay.ring), (Some(7), None), "another display is in its place");
        guide.displays_changed(Displays(vec![display(1, 0.0)]));
        assert_eq!((guide.state(), guide.overlay.edges, guide.position(), guide.is_travelling()), (Cursor::Hidden, None, None, false));
    }
}
