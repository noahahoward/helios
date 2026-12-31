//! What of the placed marks is seen at one moment: the strokes drawn so far, plates and words.
use super::{Entry, Ink, Item, Rgba, Shape, Sheet, place};
use crate::Displays;
use helios_core::{Point, Rect};
use std::f64::consts::{FRAC_PI_2, TAU};

/// Width of the bright line and of the dark edge under it.
const WIDE: f64 = 3.5;
const EDGE: f64 = 7.0;
const DARK: Rgba = [0, 0, 0, 195];
const PLATE: Rgba = [26, 26, 30, 242];
const WHITE: Rgba = [255, 255, 255, 255];
const BLACK: Rgba = [20, 20, 22, 255];
/// Length of the two sides of the head of an arrow.
const HEAD: f64 = 14.0;

impl Ink {
    pub fn rgba(self) -> Rgba {
        let [r, g, b] = match self {
            Self::Red => [255, 69, 58],
            Self::Orange => [255, 159, 10],
            Self::Yellow => [255, 214, 10],
            Self::Green => [48, 209, 88],
            Self::Blue => [30, 144, 255],
            Self::Purple => [191, 90, 242],
            Self::White => [255, 255, 255],
        };
        [r, g, b, 255]
    }
}

/// Dark or white, whichever is read better on this colour.
fn written_on([r, g, b, _]: Rgba) -> Rgba {
    let light = 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
    if light > 140.0 { BLACK } else { WHITE }
}

/// Points along a quarter or more of an ellipse, from the angle `from` to `to`, y downwards.
fn bend(center: Point, rx: f64, ry: f64, from: f64, to: f64) -> impl Iterator<Item = Point> {
    let steps = (((to - from).abs() / TAU * 72.0).ceil() as usize).max(2);
    (0..=steps).map(move |i| {
        let angle = from + (to - from) * i as f64 / steps as f64;
        Point::new(center.x + rx * angle.cos(), center.y + ry * angle.sin())
    })
}

/// The way around a rectangle with round corners, from the middle of its top.
fn around(r: Rect, corner: f64) -> Vec<Point> {
    let c = corner.min(r.width / 2.0).min(r.height / 2.0).max(0.0);
    let (left, top, right, bottom) = (r.x, r.y, r.x + r.width, r.y + r.height);
    let start = Point::new(r.center().x, top);
    let mut points = vec![start];
    for (x, y, from) in
        [(right - c, top + c, -FRAC_PI_2), (right - c, bottom - c, 0.0), (left + c, bottom - c, FRAC_PI_2), (left + c, top + c, 2.0 * FRAC_PI_2)]
    {
        points.extend(bend(Point::new(x, y), c, c, from, from + FRAC_PI_2));
    }
    points.push(start);
    points
}

/// The strokes of the shape itself, one after the other as a hand would draw them.
fn strokes(shape: Shape, target: Rect, placed: &place::Placed) -> Vec<Vec<Point>> {
    let o = placed.outline;
    let mut all = match shape {
        Shape::Ring if target.width < 1.0 && target.height < 1.0 || place::is_round(&target) => {
            vec![bend(o.center(), o.width / 2.0, o.height / 2.0, -FRAC_PI_2, -FRAC_PI_2 + TAU).collect()]
        }
        Shape::Ring => vec![around(o, (o.height / 2.0).min(26.0))],
        Shape::Box | Shape::Step(_) => vec![around(o, 7.0)],
        Shape::Underline => {
            let y = o.y + o.height - 1.0;
            vec![vec![Point::new(o.x, y), Point::new(o.x + o.width, y)]]
        }
        Shape::Arrow | Shape::Label => vec![],
    };
    if let Some((tail, tip)) = placed.arrow {
        let back = (tail.y - tip.y).atan2(tail.x - tip.x);
        let wing = |turn: f64| Point::new(tip.x + HEAD * (back + turn).cos(), tip.y + HEAD * (back + turn).sin());
        all.push(vec![tail, tip, wing(0.55), tip, wing(-0.55)]);
    }
    all
}

fn length(a: Point, b: Point) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

/// The first `share` of the way through all strokes.
pub(super) fn so_far(strokes: Vec<Vec<Point>>, share: f64) -> Vec<Vec<Point>> {
    if share >= 1.0 {
        return strokes;
    }
    let total: f64 = strokes.iter().flat_map(|s| s.windows(2)).map(|p| length(p[0], p[1])).sum();
    let mut left = total * share.max(0.0);
    let mut drawn = vec![];
    for stroke in strokes {
        if left <= 0.0 {
            break;
        }
        let mut part = vec![stroke[0]];
        for pair in stroke.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let long = length(a, b);
            if long <= left {
                part.push(b);
                left -= long;
                continue;
            }
            if long > 0.0 {
                part.push(Point::new(a.x + (b.x - a.x) * left / long, a.y + (b.y - a.y) * left / long));
            }
            left = 0.0;
            break;
        }
        drawn.push(part);
    }
    drawn
}

/// The dark edges of all strokes first, so that no edge lies over a line it joins.
fn lines(items: &mut Vec<Item>, strokes: &[Vec<Point>], ink: Rgba, wide: f64) {
    for (width, color) in [(wide + EDGE - WIDE, DARK), (wide, ink)] {
        items.extend(strokes.iter().map(|points| Item::Stroke { points: points.clone(), width, color }));
    }
}

fn plate(items: &mut Vec<Item>, at: Rect, entry: &Entry, measure: &dyn Fn(&str, f64) -> f64) {
    let ink = entry.mark.ink.rgba();
    let words = place::lines(&entry.mark.words, measure);
    let step = match entry.mark.shape {
        Shape::Step(number) => Some(number),
        _ => None,
    };
    let is_badge_alone = step.is_some() && words.is_empty();
    let corner = if is_badge_alone { at.height / 2.0 } else { 10.0 };
    // Around the plate, not under it, so that the whole line is seen.
    lines(items, &[around(place::grown(at, 1.0), corner + 1.0)], ink, 2.0);
    items.push(Item::Fill { rect: at, corner, color: if is_badge_alone { ink } else { PLATE } });
    let mut text = Rect::new(at.x, at.center().y - words.len() as f64 * place::LINE / 2.0, at.width, place::LINE);
    if let Some(number) = step {
        let badge = Rect::new(at.x + 4.0, at.center().y - place::BADGE / 2.0, place::BADGE, place::BADGE);
        // A badge alone is its own plate.
        if !is_badge_alone {
            items.push(Item::Fill { rect: badge, corner: place::BADGE / 2.0, color: ink });
        }
        items.push(Item::Text { at: badge, words: number.to_string(), size: 14.0, color: written_on(ink) });
        text.x += 4.0 + place::BADGE + 8.0;
        text.width -= 4.0 + place::BADGE + 8.0 + place::PAD;
    }
    for words in words {
        items.push(Item::Text { at: text, words, size: place::TEXT, color: WHITE });
        text.y += place::LINE;
    }
}

fn bounds_of(item: &Item) -> Rect {
    match item {
        // Never empty, see `group`.
        Item::Group { items, .. } => items.iter().map(bounds_of).reduce(joined).expect("something in it"),
        Item::Fill { rect, .. } => *rect,
        Item::Text { at, .. } => *at,
        Item::Stroke { points, width, .. } => {
            let (mut low, mut high) = (Point::new(f64::MAX, f64::MAX), Point::new(f64::MIN, f64::MIN));
            for p in points {
                (low, high) = (Point::new(low.x.min(p.x), low.y.min(p.y)), Point::new(high.x.max(p.x), high.y.max(p.y)));
            }
            place::grown(Rect::new(low.x, low.y, high.x - low.x, high.y - low.y), width / 2.0)
        }
    }
}

fn joined(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(x, y, (a.x + a.width).max(b.x + b.width) - x, (a.y + a.height).max(b.y + b.height) - y)
}

fn group(all: &mut Vec<Item>, seen: f64, items: Vec<Item>) {
    if seen > 0.0 && !items.is_empty() {
        all.push(Item::Group { seen, items });
    }
}

/// One sheet for each display with something on it. Each mark comes with how far it is drawn and how much it is seen.
pub(super) fn sheets(shown: Vec<(&Entry, &place::Spot, f64, f64)>, displays: &Displays, measure: &dyn Fn(&str, f64) -> f64) -> Vec<Sheet> {
    let mut sheets = vec![];
    for display in &displays.0 {
        let (mut shapes, mut plates) = (vec![], vec![]);
        for &(entry, _, drawn, seen) in shown.iter().filter(|(_, spot, ..)| spot.display == display.id) {
            let Some(placed) = place::of(entry, &display.bounds) else { continue };
            let ink = entry.mark.ink.rgba();
            let mut all = strokes(entry.mark.shape, entry.target(), &placed);
            all.extend(placed.leader.map(|(a, b)| vec![a, b]));
            let mut items = vec![];
            lines(&mut items, &so_far(all, drawn), ink, WIDE);
            group(&mut shapes, seen, items);
            if let Some(at) = placed.plate {
                let mut items = vec![];
                plate(&mut items, at, entry, measure);
                group(&mut plates, seen * drawn, items);
            }
        }
        // Words lie over all strokes.
        shapes.append(&mut plates);
        if let Some(frame) = shapes.iter().map(bounds_of).reduce(joined) {
            let frame = place::grown(frame, 4.0).overlap(&display.bounds);
            if let Some(frame) = frame {
                // Whole points, as windows are placed.
                let (x, y) = (frame.x.floor(), frame.y.floor());
                let frame = Rect::new(x, y, (frame.x + frame.width).ceil() - x, (frame.y + frame.height).ceil() - y);
                sheets.push(Sheet { display: display.id, frame, items: shapes });
            }
        }
    }
    sheets
}
