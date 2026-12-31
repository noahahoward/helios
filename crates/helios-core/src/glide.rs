//! The way of the pointer from one place to another. It is here and not with the windows, because the task moves the
//! real pointer along it while the interface moves its mark: both must mean the same way at the same moment. Knows no clock and no operating system.
use crate::{Point, settings::CursorMovement, tunables::*};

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
