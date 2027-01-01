//! Where the displays are, and how a place in a picture becomes a place on the screen.
use helios_core::{NormalizedPoint, Point, Rect, tunables};

#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    pub id: u32,
    pub bounds: Rect,
    /// Pixels per point.
    pub scale: f64,
    pub name: String,
    pub is_main: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Displays(pub Vec<Display>);

impl Displays {
    pub fn containing(&self, p: Point) -> Option<&Display> {
        self.0.iter().find(|d| d.bounds.contains(p))
    }

    pub fn mostly_containing(&self, r: &Rect) -> Option<&Display> {
        let share = |d: &Display| d.bounds.overlap(r).map(|o| o.width * o.height);
        self.0.iter().filter_map(|d| Some((d, share(d)?))).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(d, _)| d)
    }
}

/// Where a point of 0…1000 in a picture lies on the screen. 1000 is the last point inside, not the first one outside. Numbers
/// beyond that end at the edge, so whatever a model writes, the point never leaves the picture.
pub fn point_in(n: NormalizedPoint, captured: &Rect) -> Point {
    let place = |value: i32, start: f64, length: f64| start + (length * f64::from(value.clamp(0, 1000)) / 1000.0).min((length - 1.0).max(0.0));
    Point::new(place(n.x, captured.x, captured.width), place(n.y, captured.y, captured.height))
}

/// None if the point is not in the picture.
pub fn normalized(p: Point, captured: &Rect) -> Option<NormalizedPoint> {
    let share = |at: f64, start: f64, length: f64| ((at - start) / length * 1000.0).round() as i32;
    captured.contains(p).then(|| NormalizedPoint { x: share(p.x, captured.x, captured.width), y: share(p.y, captured.y, captured.height) })
}

/// A place measured from the bottom left of the main display, as macOS gives it, turned around. At the very edge macOS names the
/// first point outside; that is moved in, but only if no display is there.
pub fn from_bottom_left(at: Point, main_height: f64, displays: &Displays) -> Point {
    let here = Point::new(at.x, main_height - at.y);
    let inside = [(0.0, 0.0), (0.0, -0.5), (-0.5, 0.0), (-0.5, -0.5)].map(|(x, y)| Point::new(here.x + x, here.y + y));
    inside.into_iter().find(|p| displays.containing(*p).is_some()).unwrap_or(here)
}

/// Four strips along the edges. Small windows on purpose: a clear window over the whole display is mixed into every
/// frame, which slows the model down.
pub fn edge_strips(display: &Rect) -> [Rect; 4] {
    let Rect { x, y, width, height } = *display;
    let thin = tunables::EDGE_STRIP;
    [Rect::new(x, y, width, thin), Rect::new(x, y + height - thin, width, thin), Rect::new(x, y, thin, height), Rect::new(x + width - thin, y, thin, height)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> Displays {
        let display = |id, bounds, scale, is_main| Display { id, bounds, scale, name: String::new(), is_main };
        Displays(vec![
            display(1, Rect::new(0.0, 0.0, 1728.0, 1117.0), 2.0, true),
            display(2, Rect::new(-1920.0, 37.0, 1920.0, 1080.0), 1.0, false),
            display(3, Rect::new(200.0, -900.0, 1440.0, 900.0), 2.0, false),
        ])
    }

    #[test]
    fn finds_the_display_of_a_point() {
        let id = |x, y| three().containing(Point::new(x, y)).map(|d| d.id);
        assert_eq!([id(-10.0, 500.0), id(300.0, -1.0), id(0.0, 0.0), id(-10.0, 10.0)], [Some(2), Some(3), Some(1), None]);
    }

    #[test]
    fn a_window_belongs_to_the_display_with_most_of_it() {
        let id = |x| three().mostly_containing(&Rect::new(x, 100.0, 500.0, 100.0)).map(|d| d.id);
        assert_eq!([id(-300.0), id(-200.0), id(9000.0)], [Some(2), Some(1), None]);
    }

    #[test]
    fn points_in_a_picture_run_from_0_to_1000() {
        let seen = Rect::new(-100.0, 50.0, 800.0, 400.0);
        let at = |x, y| point_in(NormalizedPoint { x, y }, &seen);
        assert_eq!((at(0, 0), at(500, 500)), (Point::new(-100.0, 50.0), Point::new(300.0, 250.0)));
        let corner = at(1000, 1000);
        assert!(seen.contains(corner) && corner.x > 698.0 && corner.y > 448.0, "one point further belongs to whatever is next to it");
        for (x, y) in [(-50, 500), (500, 99_999), (i32::MIN, i32::MAX)] {
            assert!(seen.contains(at(x, y)));
        }
        assert_eq!(normalized(Point::new(300.0, 250.0), &seen), Some(NormalizedPoint { x: 500, y: 500 }));
        assert_eq!(normalized(Point::new(701.0, 250.0), &seen), None);
    }

    /// A laptop below the main display: its places must not end at the edge of the display above.
    #[test]
    fn mouse_is_found_on_every_display() {
        let display = |id, bounds| Display { id, bounds, scale: 1.0, name: String::new(), is_main: id == 1 };
        let both = Displays(vec![display(1, Rect::new(0.0, 0.0, 1920.0, 1080.0)), display(2, Rect::new(200.0, 1080.0, 1500.0, 900.0))]);
        let at = |x, y| from_bottom_left(Point::new(x, y), 1080.0, &both);
        assert_eq!([at(5.0, 1080.0), at(300.0, -400.0)], [Point::new(5.0, 0.0), Point::new(300.0, 1480.0)]);
        assert_eq!(at(200.0, -900.0), Point::new(200.0, 1979.5), "the very bottom belongs to the display above it");
        assert_eq!(at(5.0, 0.0), Point::new(5.0, 1079.5));
        assert_eq!(both.containing(at(300.0, 0.0)).map(|d| d.id), Some(2), "the edge between two displays is no edge");
    }

    #[test]
    fn strips_touch_all_edges_and_stay_inside() {
        for display in three().0 {
            let (b, strips) = (display.bounds, edge_strips(&display.bounds));
            for strip in &strips {
                assert_eq!(strip.width.min(strip.height), tunables::EDGE_STRIP);
                assert_eq!(strip.overlap(&b).as_ref(), Some(strip), "nothing sticks out onto the neighbour");
            }
            let wide = |y: f64| strips.iter().any(|s| s.y == y && s.width == b.width);
            let tall = |x: f64| strips.iter().any(|s| s.x == x && s.height == b.height);
            assert!(wide(b.y) && wide(b.y + b.height - tunables::EDGE_STRIP) && tall(b.x) && tall(b.x + b.width - tunables::EDGE_STRIP));
        }
    }
}
