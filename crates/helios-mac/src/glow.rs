//! The light along the edges of the display while Helios works: a soft band on each edge, and patches of light on it that swell and wander. The system moves
//! them by itself, so it costs Helios nothing, and only four strips are drawn, never the whole display.
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::NSColor;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSNumber, NSObjectProtocol};
use objc2_quartz_core::{
    CABasicAnimation, CAFrameRateRange, CAGradientLayer, CALayer, CAMediaTiming, CAMediaTimingFunction, kCAGradientLayerRadial,
    kCAMediaTimingFunctionEaseInEaseOut,
};

/// Points of an edge for each patch of light.
const PATCH: f64 = 300.0;
/// How strong the light is, from the edge inwards, and where.
const BAND: [(f64, f64); 5] = [(0.0, 0.85), (0.06, 0.5), (0.22, 0.24), (0.5, 0.07), (1.0, 0.0)];
const LIGHT: [(f64, f64); 4] = [(0.0, 0.62), (0.3, 0.34), (0.65, 0.09), (1.0, 0.0)];
/// Seconds of one swing. None is a multiple of another, so the light never repeats itself visibly.
const SWINGS: [f64; 5] = [3.7, 5.3, 4.3, 6.1, 4.9];
/// The light is slow, so a few pictures a second are enough.
const PICTURES: CAFrameRateRange = CAFrameRateRange { minimum: 12.0, maximum: 30.0, preferred: 24.0 };

/// The edge on which a strip lies. y points up here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}
impl Edge {
    /// In the order of `edge_strips`.
    pub(crate) const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];
    fn lies(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// What lies in one strip.
pub(crate) struct Glow {
    edge: Edge,
    pub(crate) all: Retained<CALayer>,
    band: Retained<CAGradientLayer>,
    patches: Vec<Retained<CAGradientLayer>>,
    size: (f64, f64),
    color: Option<Retained<NSColor>>,
    moves: bool,
}

fn number(value: f64) -> Retained<NSNumber> {
    NSNumber::new_f64(value)
}

fn paint(layer: &CAGradientLayer, color: &NSColor, stops: &[(f64, f64)]) {
    let colors: Vec<_> = stops.iter().map(|(_, alpha)| color.colorWithAlphaComponent(*alpha).CGColor()).collect();
    let colors: Vec<&AnyObject> = colors.iter().map(|color| (**color).as_ref()).collect();
    layer.setLocations(Some(&NSArray::from_retained_slice(&stops.iter().map(|(at, _)| number(*at)).collect::<Vec<_>>())));
    // SAFETY: an array of colours of Core Graphics is what it takes.
    unsafe { layer.setColors(Some(&NSArray::from_slice(&colors))) };
}

impl Glow {
    pub(crate) fn new(edge: Edge) -> Self {
        let (all, band) = (CALayer::new(), CAGradientLayer::new());
        let (from, to) = match edge {
            Edge::Top => ((0.5, 1.0), (0.5, 0.0)),
            Edge::Bottom => ((0.5, 0.0), (0.5, 1.0)),
            Edge::Left => ((0.0, 0.5), (1.0, 0.5)),
            Edge::Right => ((1.0, 0.5), (0.0, 0.5)),
        };
        band.setStartPoint(CGPoint::new(from.0, from.1));
        band.setEndPoint(CGPoint::new(to.0, to.1));
        all.addSublayer(&band);
        Self { edge, all, band, patches: vec![], size: (0.0, 0.0), color: None, moves: false }
    }

    /// For a strip of this size. Nothing is done if it has it already.
    pub(crate) fn fit(&mut self, width: f64, height: f64) {
        if self.size == (width, height) {
            return;
        }
        self.size = (width, height);
        let whole = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width, height));
        self.all.setFrame(whole);
        self.band.setFrame(whole);
        for patch in self.patches.drain(..) {
            patch.removeFromSuperlayer();
        }
        let (long, deep) = if self.edge.lies() { (width, height) } else { (height, width) };
        let count = (long / PATCH).round().max(3.0);
        let step = long / count;
        for at in 0..count as usize {
            let patch = CAGradientLayer::new();
            // SAFETY: a constant of the system.
            patch.setType(unsafe { kCAGradientLayerRadial });
            patch.setStartPoint(CGPoint::new(0.5, 0.5));
            patch.setEndPoint(CGPoint::new(1.0, 1.0));
            // Its middle lies on the edge, so only half of it is seen, and it never reaches the end of the strip.
            let (along, across) = (step * 2.0, deep * 1.9);
            let middle = (at as f64 + 0.5) * step;
            let (size, place) = match self.edge {
                Edge::Top => ((along, across), (middle, height)),
                Edge::Bottom => ((along, across), (middle, 0.0)),
                Edge::Left => ((across, along), (0.0, middle)),
                Edge::Right => ((across, along), (width, middle)),
            };
            patch.setFrame(CGRect::new(CGPoint::new(place.0 - size.0 / 2.0, place.1 - size.1 / 2.0), CGSize::new(size.0, size.1)));
            self.all.addSublayer(&patch);
            self.patches.push(patch);
        }
        if let Some(color) = self.color.take() {
            self.paint(&color);
        }
        let moves = std::mem::take(&mut self.moves);
        self.moves(moves);
    }

    pub(crate) fn paint(&mut self, color: &Retained<NSColor>) {
        if self.color.as_ref().is_some_and(|old| old.isEqual(Some(color))) {
            return;
        }
        paint(&self.band, color, &BAND);
        for patch in &self.patches {
            paint(patch, color, &LIGHT);
        }
        self.color = Some(color.clone());
    }

    /// Whether the light wanders. Not for somebody who wants less motion, and not while Helios does nothing.
    pub(crate) fn moves(&mut self, on: bool) {
        if self.moves == on {
            return;
        }
        self.moves = on;
        let (along, across) = if self.edge.lies() { ("translation.x", "scale.y") } else { ("translation.y", "scale.x") };
        let count = self.patches.len().max(1) as f64;
        let step = if self.edge.lies() { self.size.0 } else { self.size.1 } / count;
        for (at, patch) in self.patches.iter().enumerate() {
            patch.removeAllAnimations();
            if !on {
                continue;
            }
            let swing = |shift: usize| SWINGS[(at + shift + self.edge as usize) % SWINGS.len()];
            sway(patch, &format!("transform.{along}"), (-0.45 * step, 0.45 * step), swing(0), at);
            sway(patch, &format!("transform.{across}"), (0.45, 1.0), swing(2), at + 1);
            sway(patch, "opacity", (0.55, 1.0), swing(3), at + 2);
        }
    }
}

fn sway(layer: &CALayer, what: &str, (from, to): (f64, f64), seconds: f64, at: usize) {
    let animation = CABasicAnimation::animationWithKeyPath(Some(&crate::text(what)));
    let value = |value: f64| Retained::<AnyObject>::from(number(value));
    // SAFETY: shift, scale and opacity take numbers. The name is a constant of the system.
    unsafe {
        animation.setFromValue(Some(&value(from)));
        animation.setToValue(Some(&value(to)));
        animation.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(kCAMediaTimingFunctionEaseInEaseOut)));
    }
    animation.setDuration(seconds);
    animation.setAutoreverses(true);
    animation.setRepeatCount(f32::INFINITY);
    animation.setTimeOffset(at as f64 * 1.7); // each begins somewhere else in its swing
    animation.setPreferredFrameRateRange(PICTURES);
    layer.addAnimation_forKey(&animation, Some(&crate::text(what)));
}
