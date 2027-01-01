//! What Helios draws over other apps while it works: the cursor, the ring around the target and the strips along the edges.
//! Small clear windows that never take a click or the focus. Where they go is decided in `helios-ui`.
use crate::{
    displays,
    glow::{Edge, Glow},
};
use helios_core::{Point, Rect};
use helios_platform::{Cursor, Overlay, edge_strips};
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSPanel, NSPopUpMenuWindowLevel, NSScreen, NSStatusWindowLevel, NSView, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGMutablePath, CGPath};
use objc2_foundation::NSNumber;
use objc2_quartz_core::{
    CABasicAnimation, CACurrentMediaTime, CALayer, CAMediaTiming, CAMediaTimingFunction, CAShapeLayer, CATransaction, kCAFillModeBackwards, kCALineCapRound,
    kCALineJoinRound, kCAMediaTimingFunctionEaseInEaseOut,
};

const SIDE: f64 = 120.0;
const MIDDLE: f64 = SIDE / 2.0;
/// How much larger the arrow under the real pointer is than that one. macOS draws the real one above every window, and no app may hide it.
const UNDER_POINTER: f64 = 1.75;
/// The signs of the states stand beside the arrow. Under the real pointer it is larger, so they move out.
const SIGNS_OUT: f64 = 12.0;
/// Pixels per point on a good display. Without this, macOS would draw the layers coarse and enlarge them.
const SHARP: f64 = 2.0;
/// Points between the control and the ring around it.
const GAP: f64 = 4.0;

pub struct MacOverlay {
    main: MainThreadMarker,
    visible: bool,
    cursor: Retained<NSPanel>,
    ring: Retained<NSPanel>,
    edges: Vec<Retained<NSPanel>>,
    glow: Vec<Glow>,
    look: Look,
    line: Retained<CAShapeLayer>,
    state: Cursor,
    with_pointer: bool,
}

/// Where the windows are. For tests.
#[derive(Debug, PartialEq)]
pub struct Frames {
    pub cursor: Rect,
    pub ring: Rect,
    pub edges: [Rect; 4],
}

impl MacOverlay {
    pub fn new(main: MainThreadMarker) -> Self {
        Self::make(main, true)
    }
    /// Does everything as usual and shows nothing. For tests.
    pub fn hidden(main: MainThreadMarker) -> Self {
        Self::make(main, false)
    }

    fn make(main: MainThreadMarker, visible: bool) -> Self {
        let look = Look::new();
        let line = CAShapeLayer::new();
        line.setFillColor(None);
        line.setLineWidth(2.5);
        line.setContentsScale(SHARP);
        let cursor = panel(main, SIDE, SIDE, Some(&look.all));
        let ring = panel(main, 1.0, 1.0, Some(&line));
        let glow = Vec::from(Edge::ALL.map(Glow::new));
        let edges = glow.iter().map(|glow| panel(main, 1.0, 1.0, Some(&glow.all))).collect::<Vec<_>>();
        cursor.setLevel(NSPopUpMenuWindowLevel + 1); // it also has to be seen over an open menu
        Self { main, visible, cursor, ring, edges, glow, look, line, state: Cursor::Hidden, with_pointer: false }
    }

    fn front(&self, panel: &NSPanel) {
        if self.visible {
            panel.orderFrontRegardless();
        }
    }

    fn turned(&self, r: Rect) -> CGRect {
        turned(self.main, r)
    }

    pub fn frames(&self) -> Frames {
        let of = |panel: &NSPanel| {
            let f = panel.frame();
            let r = self.turned(Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height));
            Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
        };
        Frames { cursor: of(&self.cursor), ring: of(&self.ring), edges: std::array::from_fn(|i| of(&self.edges[i])) }
    }

    pub fn lets_everything_through(&self) -> bool {
        self.edges
            .iter()
            .chain([&self.cursor, &self.ring])
            .all(|panel| panel.ignoresMouseEvents() && !panel.canBecomeKeyWindow() && !panel.canBecomeMainWindow())
    }

    /// The light of one display as it looks without movement, for a display of this size: red, green, blue, alpha, one pixel for each point. For tests.
    pub fn light(state: Cursor, width: usize, height: usize) -> Vec<u8> {
        let mut pixels = vec![0u8; width * height * 4];
        let space = CGColorSpace::new_device_rgb();
        // SAFETY: the buffer has exactly this size and outlives the context, which ends with this function.
        let context =
            unsafe { CGBitmapContextCreate(pixels.as_mut_ptr().cast(), width, height, 8, width * 4, space.as_deref(), CGImageAlphaInfo::PremultipliedLast.0) };
        let context = context.expect("a picture to draw into");
        for (edge, strip) in Edge::ALL.into_iter().zip(edge_strips(&Rect::new(0.0, 0.0, width as f64, height as f64))) {
            let mut glow = Glow::new(edge);
            glow.fit(strip.width, strip.height);
            glow.paint(&color(state));
            CGContext::save_g_state(Some(&context));
            let place = CGRect::new(CGPoint::new(strip.x, height as f64 - strip.y - strip.height), CGSize::new(strip.width, strip.height));
            CGContext::clip_to_rect(Some(&context), place);
            CGContext::translate_ctm(Some(&context), place.origin.x, place.origin.y);
            glow.all.renderInContext(&context);
            CGContext::restore_g_state(Some(&context));
        }
        drop(context);
        pixels
    }

    /// The cursor as it looks without movement: side in pixels, then red, green, blue, alpha. For tests.
    pub fn picture(&self) -> (usize, Vec<u8>) {
        let side = SIDE as usize * 2;
        let mut pixels = vec![0u8; side * side * 4];
        let space = CGColorSpace::new_device_rgb();
        // SAFETY: the buffer has exactly this size and outlives the context, which ends with this function.
        let context =
            unsafe { CGBitmapContextCreate(pixels.as_mut_ptr().cast(), side, side, 8, side * 4, space.as_deref(), CGImageAlphaInfo::PremultipliedLast.0) };
        let context = context.expect("a picture to draw into");
        CGContext::scale_ctm(Some(&context), 2.0, 2.0);
        self.look.all.renderInContext(&context);
        drop(context);
        (side, pixels)
    }
}

impl Overlay for MacOverlay {
    fn show(&mut self, state: Cursor) {
        self.state = state;
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() || !self.visible;
        self.look.apply(state, still, self.with_pointer);
        if state == Cursor::Hidden {
            self.cursor.orderOut(None);
            return;
        }
        let color = color(state);
        // It wanders while Helios works and stands still while somebody else has the word.
        let moves = !still && !matches!(state, Cursor::Paused | Cursor::Approval | Cursor::Done | Cursor::Failed);
        for glow in &mut self.glow {
            glow.paint(&color);
            glow.moves(moves);
        }
        self.front(&self.cursor);
    }

    fn with_pointer(&mut self, on: bool) {
        self.with_pointer = on;
        self.show(self.state);
    }

    fn place(&mut self, at: Point) {
        self.cursor.setFrameOrigin(self.turned(Rect::new(at.x - MIDDLE, at.y - MIDDLE, SIDE, SIDE)).origin);
    }

    fn ring(&mut self, around: Option<Rect>) {
        let Some(r) = around else {
            self.ring.orderOut(None);
            return;
        };
        let (width, height) = (r.width + 2.0 * GAP, r.height + 2.0 * GAP);
        self.ring.setFrame_display(self.turned(Rect::new(r.x - GAP, r.y - GAP, width, height)), false);
        at_once(|| {
            let inside = CGRect::new(CGPoint::new(1.5, 1.5), CGSize::new((width - 3.0).max(0.0), (height - 3.0).max(0.0)));
            // Core Graphics refuses corners larger than half a side.
            let corner = 8f64.min(height / 3.0).min(inside.size.width / 2.0).min(inside.size.height / 2.0);
            self.line.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width, height)));
            // SAFETY: no transform is given, and the corner fits, see above.
            let path = unsafe { CGPath::with_rounded_rect(inside, corner, corner, std::ptr::null()) };
            self.line.setPath(Some(&path));
            self.line.setStrokeColor(Some(&color(self.state).CGColor()));
        });
        self.front(&self.ring);
    }

    fn edges(&mut self, display: Option<u32>) {
        let displays = displays(self.main);
        let Some(display) = display.and_then(|id| displays.0.iter().find(|d| d.id == id)) else {
            for edge in &self.edges {
                edge.orderOut(None);
            }
            return;
        };
        for (at, strip) in edge_strips(&display.bounds).into_iter().enumerate() {
            self.edges[at].setFrame_display(self.turned(strip), false);
            at_once(|| self.glow[at].fit(strip.width, strip.height));
            self.front(&self.edges[at]);
        }
    }
}

impl Drop for MacOverlay {
    fn drop(&mut self) {
        for panel in self.edges.iter().chain([&self.cursor, &self.ring]) {
            panel.orderOut(None);
        }
    }
}

/// macOS measures from the bottom left of the main display, Helios from its top left.
pub(crate) fn turned(main: MainThreadMarker, r: Rect) -> CGRect {
    let height = NSScreen::screens(main).firstObject().map_or(0.0, |main| main.frame().size.height);
    CGRect::new(CGPoint::new(r.x, height - r.y - r.height), CGSize::new(r.width, r.height))
}

/// A clear window on every Space and next to full-screen apps that takes no click and no focus.
pub(crate) fn panel(main: MainThreadMarker, width: f64, height: f64, layer: Option<&CALayer>) -> Retained<NSPanel> {
    let size = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width, height));
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(main), size, style, NSBackingStoreType::Buffered, true);
    // SAFETY: the window belongs to Rust. Without this, macOS would free it a second time when it is closed.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setLevel(NSStatusWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    panel.setIgnoresMouseEvents(true);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(false);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    if let Some(layer) = layer {
        let view = NSView::initWithFrame(NSView::alloc(main), size);
        view.setWantsLayer(true);
        if let Some(under) = view.layer() {
            under.addSublayer(layer);
        }
        panel.setContentView(Some(&view));
    }
    panel
}

fn color(state: Cursor) -> Retained<NSColor> {
    match state {
        Cursor::Delegating | Cursor::Receiving => NSColor::systemPurpleColor(),
        Cursor::Approval => blue(),
        Cursor::Paused => NSColor::systemGrayColor(),
        Cursor::Done => NSColor::systemGreenColor(),
        Cursor::Failed => NSColor::systemRedColor(),
        _ => sun(),
    }
}

/// The colour of Helios, whatever the accent colour of the system is: while it is on the screen, Helios has the pointer.
fn sun() -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(245.0 / 255.0, 154.0 / 255.0, 35.0 / 255.0, 1.0)
}

/// It is the turn of the user.
fn blue() -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(10.0 / 255.0, 132.0 / 255.0, 1.0, 1.0)
}

/// Changes layers without the fading macOS adds by itself.
pub(crate) fn at_once(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

/// The cursor with its tip in the middle of the window, and what the states add to it. Either an arrow of its own, or a larger
/// glowing one under the real pointer, with the same tip: macOS draws that one above every window.
struct Look {
    all: Retained<CALayer>,
    arrow: Retained<CAShapeLayer>,
    /// The larger one.
    rim: Retained<CAShapeLayer>,
    ring: Retained<CAShapeLayer>,
    dot: Retained<CAShapeLayer>,
    caret: Retained<CALayer>,
    sign: Retained<CAShapeLayer>,
}

fn lines(parts: &[&[(f64, f64)]], close: bool) -> CFRetained<CGMutablePath> {
    let path = CGMutablePath::new();
    for part in parts {
        for (i, (x, y)) in part.iter().enumerate() {
            // SAFETY: no transform is given, and every part begins with a move.
            unsafe {
                if i == 0 {
                    CGMutablePath::move_to_point(Some(&path), std::ptr::null(), MIDDLE + x, MIDDLE + y);
                } else {
                    CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), MIDDLE + x, MIDDLE + y);
                }
            }
        }
    }
    if close {
        CGMutablePath::close_subpath(Some(&path));
    }
    path
}

fn circle(x: f64, y: f64, size: f64) -> CFRetained<CGPath> {
    // SAFETY: no transform is given.
    unsafe { CGPath::with_ellipse_in_rect(CGRect::new(CGPoint::new(MIDDLE + x, MIDDLE + y), CGSize::new(size, size)), std::ptr::null()) }
}

impl Look {
    fn new() -> Self {
        let bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDE, SIDE));
        let [arrow, rim, ring, dot, sign] = std::array::from_fn(|_| {
            let layer = CAShapeLayer::new();
            layer.setFrame(bounds);
            layer.setContentsScale(SHARP);
            layer
        });
        let (all, caret) = (CALayer::new(), CALayer::new());
        all.setFrame(bounds);
        caret.setContentsScale(SHARP);
        for layer in [&ring as &CALayer, &rim, &arrow, &dot, &caret, &sign] {
            all.addSublayer(layer);
        }
        // y points up here.
        let outline = [(0.0, 0.0), (0.0, -21.0), (5.2, -16.4), (8.6, -24.0), (12.4, -22.3), (9.1, -14.9), (15.8, -14.6)];
        arrow.setPath(Some(&lines(&[&outline], true)));
        arrow.setStrokeColor(Some(&NSColor::whiteColor().CGColor()));
        arrow.setLineWidth(1.6);
        arrow.setShadowOpacity(0.35);
        arrow.setShadowRadius(2.5);
        arrow.setShadowOffset(CGSize::new(0.0, -1.0));
        // It begins at the tip, so that nothing above and beside what it points at is covered.
        rim.setPath(Some(&lines(&[&outline.map(|(x, y)| (x * UNDER_POINTER + 0.6, y * UNDER_POINTER - 0.6))], true)));
        rim.setStrokeColor(Some(&NSColor::whiteColor().CGColor()));
        rim.setLineWidth(1.8);
        // The glow is its shadow, in its own colour.
        rim.setShadowOpacity(1.0);
        rim.setShadowRadius(7.0);
        rim.setShadowOffset(CGSize::new(0.0, 0.0));
        ring.setFillColor(None);
        ring.setLineWidth(2.5);
        ring.setPath(Some(&circle(-22.0, -22.0, 44.0)));
        dot.setPath(Some(&circle(18.0, -14.0, 9.0)));
        caret.setCornerRadius(1.2);
        sign.setFillColor(None);
        sign.setLineWidth(4.0);
        // SAFETY: constants of the system.
        unsafe {
            arrow.setLineJoin(kCALineJoinRound);
            rim.setLineJoin(kCALineJoinRound);
            sign.setLineCap(kCALineCapRound);
            sign.setLineJoin(kCALineJoinRound);
        }
        let look = Self { all, arrow, rim, ring, dot, caret, sign };
        look.apply(Cursor::Hidden, true, false);
        look
    }

    fn apply(&self, state: Cursor, still: bool, with_pointer: bool) {
        let color = color(state).CGColor();
        let shown = |yes: bool| if yes { 1.0 } else { 0.0 };
        at_once(|| {
            for layer in [&self.arrow as &CALayer, &self.rim, &self.ring, &self.dot, &self.caret, &self.sign] {
                layer.removeAllAnimations();
            }
            let out = if with_pointer { SIGNS_OUT } else { 0.0 };
            for layer in [&self.dot, &self.sign] {
                layer.setFrame(CGRect::new(CGPoint::new(out, -out), CGSize::new(SIDE, SIDE)));
            }
            self.caret.setFrame(CGRect::new(CGPoint::new(MIDDLE + 21.0 + out, MIDDLE - 20.0 - out), CGSize::new(2.5, 17.0)));
            self.arrow.setFillColor(Some(&color));
            self.arrow.setOpacity(shown(state != Cursor::Hidden && !with_pointer));
            self.rim.setFillColor(Some(&color));
            self.rim.setShadowColor(Some(&color));
            self.rim.setOpacity(shown(state != Cursor::Hidden && with_pointer));
            self.ring.setStrokeColor(Some(&color));
            self.ring.setOpacity(0.0);
            self.dot.setFillColor(Some(&color));
            self.dot.setOpacity(shown(matches!(state, Cursor::Waiting | Cursor::Delegating | Cursor::Receiving)));
            self.caret.setBackgroundColor(Some(&color));
            self.caret.setOpacity(shown(state == Cursor::Typing));
            self.sign.setStrokeColor(Some(&color));
            self.sign.setOpacity(shown(matches!(state, Cursor::Done | Cursor::Failed)));
            let (cross, tick) = ([&[(20.0, -12.0), (31.0, -1.0)][..], &[(20.0, -1.0), (31.0, -12.0)]], [&[(20.0, -7.0), (25.0, -12.0), (34.0, 0.0)][..]]);
            self.sign.setPath(Some(&lines(if state == Cursor::Failed { &cross } else { &tick }, false)));
        });
        if still {
            return;
        }
        match state {
            Cursor::Thinking if with_pointer => change(&self.rim, "shadowOpacity", (1.0, 0.3), 0.9, Repeat::BackAndForth, 0.0),
            Cursor::Thinking => change(&self.arrow, "opacity", (1.0, 0.45), 0.8, Repeat::BackAndForth, 0.0),
            Cursor::Observing => {
                change(&self.ring, "transform.scale", (0.5, 1.15), 0.7, Repeat::Once, 0.0);
                change(&self.ring, "opacity", (0.9, 0.0), 0.7, Repeat::Once, 0.0);
            }
            // The ring closes on the point, then a wave goes out. It means "sent", not "worked".
            Cursor::Clicking => {
                change(&self.ring, "opacity", (0.9, 0.0), 0.38, Repeat::Once, 0.0);
                change(&self.ring, "transform.scale", (0.25, 1.2), 0.3, Repeat::Once, 0.08);
            }
            Cursor::Waiting => change(&self.dot, "opacity", (1.0, 0.25), 0.6, Repeat::BackAndForth, 0.0),
            Cursor::Typing => change(&self.caret, "opacity", (1.0, 0.0), 0.45, Repeat::BackAndForth, 0.0),
            Cursor::Delegating => change(&self.dot, "transform.translation.x", (-14.0, 18.0), 0.9, Repeat::Again, 0.0),
            Cursor::Receiving => change(&self.dot, "transform.translation.x", (18.0, -14.0), 0.9, Repeat::Again, 0.0),
            _ => {}
        }
    }
}

#[derive(PartialEq)]
enum Repeat {
    Once,
    Again,
    BackAndForth,
}

fn change(layer: &CALayer, what: &str, (from, to): (f64, f64), seconds: f64, repeat: Repeat, after: f64) {
    let animation = CABasicAnimation::animationWithKeyPath(Some(&crate::text(what)));
    let number = |value: f64| Retained::<AnyObject>::from(NSNumber::new_f64(value));
    // SAFETY: opacity, scale and shift take numbers. The names are constants of the system.
    unsafe {
        animation.setFromValue(Some(&number(from)));
        animation.setToValue(Some(&number(to)));
        animation.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(kCAMediaTimingFunctionEaseInEaseOut)));
        if after > 0.0 {
            animation.setFillMode(kCAFillModeBackwards);
        }
    }
    animation.setDuration(seconds);
    animation.setAutoreverses(repeat == Repeat::BackAndForth);
    animation.setRepeatCount(if repeat == Repeat::Once { 1.0 } else { f32::INFINITY });
    if after > 0.0 {
        animation.setBeginTime(CACurrentMediaTime() + after);
    }
    layer.addAnimation_forKey(&animation, Some(&crate::text(what)));
}
