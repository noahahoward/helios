//! Points from the top left of the main display, y down, on every system.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 0…1000 across and down the picture a model was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NormalizedPoint {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The right and bottom edges belong to what comes next to it.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.x + self.width && p.y >= self.y && p.y < self.y + self.height
    }

    /// None if they do not overlap. Touching is not overlapping.
    pub fn overlap(&self, other: &Rect) -> Option<Rect> {
        let (left, top) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = ((self.x + self.width).min(other.x + other.width), (self.y + self.height).min(other.y + other.height));
        (right > left && bottom > top).then(|| Rect::new(left, top, right - left, bottom - top))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_knows_its_center_and_what_is_inside() {
        let rect = Rect::new(-10.0, 20.0, 40.0, 10.0);
        assert_eq!(rect.center(), Point::new(10.0, 25.0));
        assert!(rect.contains(Point::new(-10.0, 20.0)) && rect.contains(Point::new(29.9, 29.9)));
        assert!(!rect.contains(Point::new(30.0, 25.0)) && !rect.contains(Point::new(0.0, 30.0)), "the far edges belong to the neighbour");
    }

    #[test]
    fn overlap_of_two_rectangles() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(a.overlap(&Rect::new(5.0, 6.0, 10.0, 10.0)), Some(Rect::new(5.0, 6.0, 5.0, 4.0)));
        assert_eq!(a.overlap(&Rect::new(10.0, 0.0, 5.0, 5.0)), None, "touching is not overlapping");
    }
}
