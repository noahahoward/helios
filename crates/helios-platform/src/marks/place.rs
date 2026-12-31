//! Where each mark goes: the outline around its target, and the free place for its words and its arrow, so that they cover
//! neither a target nor each other and stay on the display. Sides are tried in a fixed order, then the freest place is taken.
use super::{Entry, Shape};
use crate::Displays;
use helios_core::{Point, Rect};

/// Size of the words, height of a line, room around them and the longest line.
pub(super) const TEXT: f64 = 15.0;
pub(super) const LINE: f64 = 19.0;
pub(super) const PAD: f64 = 10.0;
const WIDEST: f64 = 260.0;
/// Width of the badge of a step, and what stands between it and the words.
pub(super) const BADGE: f64 = 24.0;
/// Everything stays this far inside the display.
const MARGIN: f64 = 6.0;
/// Between the outline and words beside it.
const NEAR: f64 = 8.0;
/// Words farther from their target than this get a line to it.
const FAR: f64 = 20.0;
/// Half the width of a line with its dark edge: outlines may come this near to the edge of the display.
const RIM: f64 = 3.5;
/// From the tip of an arrow to the outline.
const SHORT: f64 = 5.0;
/// The line of an outline reaches this far beyond it.
const LINE_ROOM: f64 = 4.0;

/// What was chosen for a mark, from the middle of its target, so that it goes along when the target moves.
pub(super) struct Spot {
    pub display: u32,
    /// Of the target when it was chosen. An arrow that was chosen for another size misses it.
    size: (f64, f64),
    plate: Option<(Point, f64, f64)>,
    arrow: Option<(Point, Point)>,
    /// How much it covers. 0 is free.
    covers: f64,
}

/// A spot turned into places on the screen.
#[derive(Debug, Clone, Copy)]
pub(super) struct Placed {
    pub outline: Rect,
    pub plate: Option<Rect>,
    /// Tail and tip.
    pub arrow: Option<(Point, Point)>,
    /// From the words to the target, if they had to go far.
    pub leader: Option<(Point, Point)>,
}

pub(super) fn grown(r: Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.width + 2.0 * by, r.height + 2.0 * by)
}

/// The part of `r` on the display, a little away from its edges.
fn inside(r: Rect, display: &Rect) -> Rect {
    let room = grown(*display, -RIM);
    let (left, top) = (r.x.clamp(room.x, room.x + room.width), r.y.clamp(room.y, room.y + room.height));
    let right = (r.x + r.width).clamp(left, room.x + room.width);
    let bottom = (r.y + r.height).clamp(top, room.y + room.height);
    Rect::new(left, top, right - left, bottom - top)
}

/// Moved, not cut, until it is on the display.
fn pushed_in(r: Rect, display: &Rect) -> Rect {
    let room = grown(*display, -MARGIN);
    let x = r.x.min(room.x + room.width - r.width).max(room.x);
    let y = r.y.min(room.y + room.height - r.height).max(room.y);
    Rect::new(x, y, r.width, r.height)
}

fn area(a: &Rect, b: &Rect) -> f64 {
    a.overlap(b).map_or(0.0, |o| o.width * o.height)
}

/// What is drawn around the target itself, and what others must not cover.
pub(super) fn outline(shape: Shape, target: Rect, display: &Rect) -> Rect {
    let at = target.center();
    let around = |width: f64, height: f64| Rect::new(at.x - width / 2.0, at.y - height / 2.0, width, height);
    let is_point = target.width < 1.0 && target.height < 1.0;
    let wanted = match shape {
        Shape::Ring if is_point => around(44.0, 44.0),
        Shape::Box if is_point => around(56.0, 40.0),
        Shape::Underline if is_point => Rect::new(at.x - 32.0, at.y, 64.0, 8.0),
        _ if is_point => around(8.0, 8.0),
        Shape::Ring if is_round(&target) => {
            // An ellipse through the corners, so that it crosses nothing of the target.
            around(target.width * std::f64::consts::SQRT_2 + 4.0, target.height * std::f64::consts::SQRT_2 + 4.0)
        }
        Shape::Ring => {
            let side = (target.height * 0.35).clamp(8.0, 18.0);
            around(target.width + 2.0 * side, target.height + 12.0)
        }
        Shape::Box | Shape::Step(_) => grown(target, 5.0),
        Shape::Underline => Rect::new(target.x, target.y, target.width, target.height + 7.0),
        Shape::Arrow | Shape::Label => grown(target, 3.0),
    };
    inside(wanted, display)
}

/// Near enough to a square that a ring around it looks like a ring and not like a long egg.
pub(super) fn is_round(target: &Rect) -> bool {
    let (w, h) = (target.width, target.height);
    w < h * 1.7 && h < w * 1.7 && w.max(h) <= 160.0
}

/// The words cut into at most three lines.
pub(super) fn lines(words: &str, measure: &dyn Fn(&str, f64) -> f64) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for word in words.split(' ').filter(|word| !word.is_empty()) {
        match lines.last_mut() {
            Some(line) if measure(&format!("{line} {word}"), TEXT) <= WIDEST => *line = format!("{line} {word}"),
            _ => {
                // A word longer than a line is cut where the line ends.
                let mut part = String::new();
                for sign in word.chars() {
                    part.push(sign);
                    if measure(&part, TEXT) > WIDEST && part.chars().count() > 1 {
                        part.pop();
                        lines.push(std::mem::replace(&mut part, sign.to_string()));
                    }
                }
                lines.push(part);
            }
        }
    }
    lines
}

/// Width and height of the plate with the words, and for a step with its badge. None if there is nothing to write.
fn plate_size(shape: Shape, words: &str, measure: &dyn Fn(&str, f64) -> f64) -> Option<(f64, f64)> {
    let lines = lines(words, measure);
    let widest = lines.iter().map(|line| measure(line, TEXT)).fold(0.0, f64::max).ceil();
    let height = lines.len() as f64 * LINE + 12.0;
    match shape {
        Shape::Step(_) if lines.is_empty() => Some((BADGE + 8.0, BADGE + 8.0)),
        Shape::Step(_) => Some((4.0 + BADGE + 8.0 + widest + PAD + 2.0, height.max(BADGE + 8.0))),
        _ if lines.is_empty() => None,
        _ => Some((widest + 2.0 * PAD + 2.0, height)),
    }
}

/// Whether the straight line runs through the rectangle.
pub(super) fn crosses(from: Point, to: Point, r: &Rect) -> bool {
    let (mut start, mut end) = (0.0f64, 1.0f64);
    for (at, step, low, size) in [(from.x, to.x - from.x, r.x, r.width), (from.y, to.y - from.y, r.y, r.height)] {
        if step.abs() < 1e-9 {
            if at <= low || at >= low + size {
                return false;
            }
            continue;
        }
        let (a, b) = ((low - at) / step, (low + size - at) / step);
        (start, end) = (start.max(a.min(b)), end.min(a.max(b)));
    }
    start < end
}

/// The point of the rectangle nearest to `p`.
fn nearest(r: &Rect, p: Point) -> Point {
    Point::new(p.x.clamp(r.x, r.x + r.width), p.y.clamp(r.y, r.y + r.height))
}

/// Points between two rectangles, 0 if they touch or overlap.
fn gap(a: &Rect, b: &Rect) -> f64 {
    let x = (b.x - a.x - a.width).max(a.x - b.x - b.width).max(0.0);
    let y = (b.y - a.y - a.height).max(a.y - b.y - b.height).max(0.0);
    x.hypot(y)
}

pub(super) fn leader(plate: &Rect, outline: &Rect) -> Option<(Point, Point)> {
    (gap(plate, outline) > FAR).then(|| {
        let from = nearest(plate, outline.center());
        (from, nearest(outline, from))
    })
}

/// What the head of an arrow needs around its tip.
fn head(tip: Point) -> Rect {
    Rect::new(tip.x - 9.0, tip.y - 9.0, 18.0, 18.0)
}

/// What is taken on one display.
struct Taken {
    rects: Vec<Rect>,
    lines: Vec<(Point, Point)>,
}

impl Taken {
    fn under(&self, r: &Rect) -> f64 {
        let rects: f64 = self.rects.iter().map(|taken| area(r, taken)).sum();
        let lines = self.lines.iter().filter(|(a, b)| crosses(*a, *b, &grown(*r, LINE_ROOM))).count();
        rects + lines as f64 * 200.0
    }

    /// Like `under`, without the target that `own` is the outline of.
    fn under_others(&self, r: &Rect, own: &Rect) -> f64 {
        let own = grown(*own, LINE_ROOM);
        let mine: f64 = self.rects.iter().filter(|taken| **taken == own).map(|taken| area(r, taken)).sum();
        self.under(r) - mine
    }

    /// What a line from `from` to `to` runs through, apart from its own target.
    fn across(&self, from: Point, to: Point, own: &Rect) -> f64 {
        let is_own = |r: &Rect| *r == grown(*own, LINE_ROOM);
        self.rects.iter().filter(|r| !is_own(r) && crosses(from, to, r)).count() as f64 * 200.0
    }

    fn add(&mut self, placed: &Placed) {
        self.rects.extend(placed.plate.map(|plate| grown(plate, 3.0)));
        self.rects.extend(placed.arrow.map(|(_, tip)| head(tip)));
        self.lines.extend(placed.arrow.into_iter().chain(placed.leader));
    }
}

#[derive(Clone, Copy)]
enum Side {
    Above,
    Below,
    Right,
    Left,
}

fn beside(o: &Rect, (w, h): (f64, f64), side: Side, along: f64, away: f64) -> Rect {
    let x = o.x + (o.width - w) * along;
    let y = o.y + (o.height - h) * along;
    match side {
        Side::Above => Rect::new(x, o.y - away - h, w, h),
        Side::Below => Rect::new(x, o.y + o.height + away, w, h),
        Side::Right => Rect::new(o.x + o.width + away, y, w, h),
        Side::Left => Rect::new(o.x - away - w, y, w, h),
    }
}

/// What a plate here would cover: taken places, and the way its line to the target would take.
fn cost(plate: &Rect, outline: &Rect, taken: &Taken) -> f64 {
    taken.under(plate) + leader(plate, outline).map_or(0.0, |(a, b)| taken.across(a, b, outline))
}

/// The place for words beside their target, and what it covers.
fn place_plate(shape: Shape, outline: &Rect, size: (f64, f64), display: &Rect, taken: &Taken) -> (Rect, f64) {
    use Side::{Above, Below, Left, Right};
    let sides = if matches!(shape, Shape::Step(_)) { [Left, Above, Right, Below] } else { [Above, Below, Right, Left] };
    // Words go along the start of a wide target, and in the middle of a narrow one.
    let alongs = if outline.width > size.0 * 1.5 { [0.0, 0.5, 1.0] } else { [0.5, 0.0, 1.0] };
    for away in [NEAR, 18.0] {
        for side in sides {
            for along in alongs {
                let along = if matches!(side, Left | Right) && along == 0.0 { 0.5 } else { along };
                let there = pushed_in(beside(outline, size, side, along, away), display);
                if cost(&there, outline, taken) == 0.0 {
                    return (there, 0.0);
                }
            }
        }
    }
    // The freest place, the nearer the better.
    let room = grown(*display, -MARGIN);
    let steps = |length: f64| (length.max(0.0) / 12.0).ceil() as usize;
    let (across, down) = (steps(room.width - size.0), steps(room.height - size.1));
    let mut best = (pushed_in(beside(outline, size, sides[0], 0.5, NEAR), display), f64::INFINITY, f64::INFINITY);
    for row in 0..=down {
        for column in 0..=across {
            let there = pushed_in(Rect::new(room.x + column as f64 * 12.0, room.y + row as f64 * 12.0, size.0, size.1), display);
            let covers = cost(&there, outline, taken);
            // Inside a target that fills the display, the edge is the better place than the middle.
            let to_edge = (there.x - outline.x).min(there.y - outline.y).min(outline.x + outline.width - there.x - there.width);
            let far = gap(&there, outline) + to_edge.min(outline.y + outline.height - there.y - there.height).max(0.0);
            let score = covers * 100.0 + far;
            if score < best.1 {
                best = (there, score, covers);
            }
        }
    }
    (best.0, best.2)
}

/// Where an arrow comes from, the first one first.
const COMING: [(f64, f64); 8] = [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];

/// Tail, tip and words of an arrow, and what they cover.
fn place_arrow(outline: &Rect, size: Option<(f64, f64)>, display: &Rect, taken: &Taken) -> ((Point, Point), Option<Rect>, f64) {
    let mut best = None;
    let room = grown(*display, -MARGIN);
    for length in [64.0, 44.0, 100.0, 150.0] {
        for (dx, dy) in COMING {
            let far = f64::hypot(dx, dy);
            let (ux, uy) = (dx / far, dy / far);
            let at = outline.center();
            let edge = Point::new(at.x + dx * outline.width / 2.0, at.y + dy * outline.height / 2.0);
            let tip = Point::new(edge.x + ux * SHORT, edge.y + uy * SHORT);
            let tail = Point::new(tip.x + ux * length, tip.y + uy * length);
            // The words hang on the tail, with the side or corner that faces it.
            let plate = size.map(|(w, h)| pushed_in(Rect::new(tail.x + (dx - 1.0) * w / 2.0, tail.y + (dy - 1.0) * h / 2.0, w, h), display));
            let mut covers = taken.across(tail, tip, outline);
            covers += taken.under_others(&head(tip), outline);
            if !room.contains(tail) || !room.contains(tip) {
                covers += 1e9;
            }
            if let Some(plate) = plate {
                // Pushed back onto the display, it may have left its tail or covered the arrow.
                covers += taken.under(&plate);
                if gap(&plate, &Rect::new(tail.x, tail.y, 0.0, 0.0)) > 1.0 || crosses(tail, tip, &grown(plate, -2.0)) {
                    covers += 1e6;
                }
            }
            if covers == 0.0 {
                return ((tail, tip), plate, 0.0);
            }
            if best.as_ref().is_none_or(|(_, _, least)| covers < *least) {
                best = Some(((tail, tip), plate, covers));
            }
        }
    }
    best.expect("there are directions")
}

fn placed(spot: &Spot, shape: Shape, target: Rect, display: &Rect) -> Placed {
    let at = target.center();
    let back = |p: Point| Point::new(at.x + p.x, at.y + p.y);
    let outline = outline(shape, target, display);
    let plate = spot.plate.map(|(corner, w, h)| Rect::new(at.x + corner.x, at.y + corner.y, w, h));
    let arrow = spot.arrow.map(|(tail, tip)| (back(tail), back(tip)));
    let leader = plate.filter(|_| arrow.is_none()).and_then(|plate| leader(&plate, &outline));
    Placed { outline, plate, arrow, leader }
}

/// Where this mark is drawn now, if it has a spot.
pub(super) fn of(entry: &Entry, display: &Rect) -> Option<Placed> {
    entry.spot.as_ref().map(|spot| placed(spot, entry.mark.shape, entry.target(), display))
}

/// Chooses the places of all marks that are seen, the oldest first. One that still fits keeps its place, so that words do not
/// jump about while their target moves.
pub(super) fn lay_out(entries: &mut [Entry], displays: &Displays, measure: &dyn Fn(&str, f64) -> f64) {
    // What has left every display is drawn nowhere, also not at the edge it left by.
    for entry in entries.iter_mut() {
        let at = entry.target().center();
        if displays.containing(at).is_none() && displays.mostly_containing(&entry.target()).is_none() {
            entry.spot = None;
        }
    }
    for display in &displays.0 {
        let bounds = display.bounds;
        let is_here = |entry: &Entry| {
            let at = entry.target().center();
            let on = displays.containing(at).or_else(|| displays.mostly_containing(&entry.target()));
            !entry.is_hidden && on.is_some_and(|d| d.id == display.id)
        };
        // All targets first: the words of an early mark must not cover the target of a later one.
        let kept_free = |e: &Entry| grown(outline(e.mark.shape, e.target(), &bounds), LINE_ROOM);
        // A target that takes much of the display cannot be kept free of the words for the others.
        let is_small = |r: &Rect| r.width * r.height < bounds.width * bounds.height / 4.0;
        let rects: Vec<Rect> = entries.iter().filter(|e| is_here(e)).map(kept_free).filter(is_small).collect();
        let mut taken = Taken { rects, lines: vec![] };
        for entry in entries.iter_mut() {
            if !is_here(entry) {
                continue;
            }
            // Its own target is kept free in any case.
            let own = kept_free(entry);
            if !is_small(&own) {
                taken.rects.push(own);
            }
            let shape = entry.mark.shape;
            let target = entry.target();
            let around = outline(shape, target, &bounds);
            let size = plate_size(shape, &entry.mark.words, measure);
            if let Some(spot) =
                entry.spot.as_ref().filter(|spot| spot.display == display.id && (spot.arrow.is_none() || spot.size == (target.width, target.height)))
            {
                let old = placed(spot, shape, target, &bounds);
                let is_on = |r: Rect| pushed_in(r, &bounds) == r;
                let is_in = |p: Point| grown(bounds, -MARGIN).contains(p);
                let covers = old.plate.map_or(0.0, |plate| if old.arrow.is_some() { taken.under(&plate) } else { cost(&plate, &around, &taken) })
                    + old.arrow.map_or(0.0, |(a, b)| taken.across(a, b, &around));
                if old.plate.is_none_or(is_on) && old.arrow.is_none_or(|(a, b)| is_in(a) && is_in(b)) && covers <= spot.covers {
                    taken.rects.retain(|r| is_small(r) || *r != own);
                    taken.add(&old);
                    continue;
                }
            }
            let (arrow, plate, covers) = match shape {
                Shape::Arrow => {
                    let (arrow, plate, covers) = place_arrow(&around, size, &bounds, &taken);
                    (Some(arrow), plate, covers)
                }
                _ => size.map_or((None, None, 0.0), |size| {
                    let (plate, covers) = place_plate(shape, &around, size, &bounds, &taken);
                    (None, Some(plate), covers)
                }),
            };
            let at = target.center();
            let from = |p: Point| Point::new(p.x - at.x, p.y - at.y);
            let plate = plate.map(|r| (from(Point::new(r.x, r.y)), r.width, r.height));
            entry.spot = Some(Spot { display: display.id, size: (target.width, target.height), plate, arrow: arrow.map(|(a, b)| (from(a), from(b))), covers });
            taken.rects.retain(|r| is_small(r) || *r != own);
            taken.add(&placed(entry.spot.as_ref().expect("just set"), shape, target, &bounds));
        }
    }
}
