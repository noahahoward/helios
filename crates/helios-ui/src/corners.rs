//! Hot corners: throwing the mouse into a corner at the bottom opens Helios. Knows only where the mouse was and when.
use helios_core::{Point, tunables::*};
use helios_platform::Displays;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    BottomLeft,
    BottomRight,
}

#[derive(Default)]
pub struct Corners {
    /// Where the mouse was in the last moment, with the time in seconds.
    trail: VecDeque<(f64, Point)>,
    /// The corner that was used, until the mouse has left it.
    used: Option<Point>,
}

impl Corners {
    /// Call it for every movement of the user's own mouse. `dragging` is true while a button is down: whoever drags a file into
    /// a corner wants to drop it there.
    pub fn moved(&mut self, at: Point, now: f64, dragging: bool, displays: &Displays) -> Option<Corner> {
        while self.trail.front().is_some_and(|(time, _)| now - time > CORNER_MEMORY) {
            self.trail.pop_front();
        }
        if dragging {
            self.trail.clear();
        }
        self.trail.push_back((now, at));
        let away = |from: Point| (at.x - from.x).hypot(at.y - from.y);
        if self.used.is_some_and(|used| away(used) > CORNER_AWAY) {
            self.used = None;
        }
        let corner = corner_at(at, displays)?;
        let (start, from) = *self.trail.front()?;
        // The mouse often gives several places at one moment, so the time is never taken as shorter than one frame.
        let speed = away(from) / (now - start).max(1.0 / 60.0);
        if self.used.is_some() || dragging || speed < CORNER_SPEED {
            return None;
        }
        self.used = Some(at);
        Some(corner)
    }
}

/// Only where the mouse is really stopped: no other display may lie beside or below the corner.
fn corner_at(at: Point, displays: &Displays) -> Option<Corner> {
    let bounds = displays.containing(at)?.bounds;
    let (right, bottom) = (bounds.x + bounds.width, bounds.y + bounds.height);
    let (corner, beside) = if at.x < bounds.x + CORNER_SIZE {
        (Corner::BottomLeft, bounds.x - 1.0)
    } else if at.x >= right - CORNER_SIZE {
        (Corner::BottomRight, right + 1.0)
    } else {
        return None;
    };
    let is_free = |x, y| displays.containing(Point::new(x, y)).is_none();
    (at.y >= bottom - CORNER_SIZE && is_free(beside, at.y) && is_free(at.x, bottom + 1.0)).then_some(corner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::Rect;
    use helios_platform::Display;

    fn displays(bounds: &[(f64, f64, f64, f64)]) -> Displays {
        let one = |(i, b): (usize, &(f64, f64, f64, f64))| Display {
            id: i as u32,
            bounds: Rect::new(b.0, b.1, b.2, b.3),
            scale: 2.0,
            name: String::new(),
            is_main: i == 0,
        };
        Displays(bounds.iter().enumerate().map(one).collect())
    }
    fn one() -> Displays {
        displays(&[(0.0, 0.0, 1000.0, 800.0)])
    }

    /// Moves in a straight line in 10 steps and says what happened on the way.
    fn go(corners: &mut Corners, from: (f64, f64), to: (f64, f64), start: f64, seconds: f64, dragging: bool, displays: &Displays) -> Vec<Corner> {
        let step = |i: i32| {
            let part = f64::from(i) / 10.0;
            corners.moved(Point::new(from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part), start + seconds * part, dragging, displays)
        };
        (0..=10).filter_map(step).collect()
    }
    fn throw(from: (f64, f64), to: (f64, f64), displays: &Displays) -> Vec<Corner> {
        go(&mut Corners::default(), from, to, 0.0, 0.2, false, displays)
    }

    #[test]
    fn a_throw_into_a_bottom_corner_counts_once() {
        assert_eq!(throw((500.0, 400.0), (0.0, 799.0), &one()), [Corner::BottomLeft]);
        assert_eq!(throw((500.0, 400.0), (999.0, 799.0), &one()), [Corner::BottomRight]);
        for elsewhere in [(0.0, 0.0), (999.0, 0.0), (0.0, 400.0), (500.0, 799.0), (12.0, 799.0)] {
            assert_eq!(throw((500.0, 300.0), elsewhere, &one()), [], "{elsewhere:?}");
        }
    }

    #[test]
    fn whoever_strolls_there_wants_something_else() {
        let mut corners = Corners::default();
        assert_eq!(go(&mut corners, (300.0, 600.0), (0.0, 799.0), 0.0, 1.0, false, &one()), []);
        assert_eq!(go(&mut corners, (0.0, 799.0), (0.0, 799.0), 1.0, 5.0, false, &one()), [], "nor by staying");
    }

    #[test]
    fn dragging_into_a_corner_does_nothing() {
        let mut corners = Corners::default();
        assert_eq!(go(&mut corners, (500.0, 400.0), (0.0, 799.0), 0.0, 0.2, true, &one()), []);
        assert_eq!(go(&mut corners, (0.0, 799.0), (0.0, 799.0), 0.21, 0.02, false, &one()), [], "nor by letting go there");
    }

    /// The mouse bounces and trembles in the corner. One throw must not open and close the bar.
    #[test]
    fn has_to_leave_before_it_counts_again() {
        let mut corners = Corners::default();
        let mut throws = |from, start| go(&mut corners, from, (0.0, 799.0), start, 0.05, false, &one()).len();
        assert_eq!(throws((500.0, 400.0), 0.0), 1);
        assert_eq!(throws((40.0, 780.0), 0.2), 0);
        assert_eq!(throws((300.0, 500.0), 1.0), 1);
    }

    /// Between two displays there is no corner to be stopped by, so the mouse only passes through.
    #[test]
    fn only_corners_at_the_outside_count() {
        let side_by_side = displays(&[(0.0, 0.0, 1000.0, 800.0), (1000.0, 0.0, 1000.0, 800.0)]);
        assert_eq!(throw((500.0, 400.0), (999.0, 799.0), &side_by_side), []);
        assert_eq!(throw((1500.0, 400.0), (1999.0, 799.0), &side_by_side), [Corner::BottomRight]);
        let stacked = displays(&[(0.0, 0.0, 1000.0, 800.0), (0.0, 800.0, 1000.0, 800.0)]);
        assert_eq!(throw((500.0, 400.0), (0.0, 799.0), &stacked), []);
        assert_eq!(throw((500.0, 1000.0), (0.0, 1599.0), &stacked), [Corner::BottomLeft]);
    }

    /// After a pause the first movement must not look like a throw from where the mouse was long ago.
    #[test]
    fn old_places_do_not_count() {
        let mut corners = Corners::default();
        assert_eq!(corners.moved(Point::new(900.0, 100.0), 0.0, false, &one()), None);
        assert_eq!(corners.moved(Point::new(0.0, 799.0), 60.0, false, &one()), None);
    }
}
