//! The windows that show marks: one for each display that has some, as large as what is drawn, and none when there is nothing.
//! They take no click and no focus. What is in them is decided in `helios-platform::marks`; here it is only drawn. Pictures
//! that Helios takes leave them out, because they leave out every window of Helios.
use crate::overlay::{at_once, panel, turned};
use helios_core::{Point, Rect};
use helios_platform::marks::{Item, Rgba, Sheet, Slate};
use objc2::{AnyThread, MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSColor, NSFloatingWindowLevel, NSFont, NSFontAttributeName, NSFontWeightSemibold, NSForegroundColorAttributeName,
    NSPanel, NSStringDrawing, NSWindowCollectionBehavior, NSWindowLevel,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGMutablePath};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};
use objc2_quartz_core::{CALayer, CAShapeLayer, CATextLayer, kCALineCapRound, kCALineJoinRound};

/// Pixels per point of the words and lines, as on a good display.
const SHARP: f64 = 2.0;

struct Window {
    display: u32,
    panel: Retained<NSPanel>,
    /// What it covers now.
    frame: Rect,
}

pub struct MacMarks {
    main: MainThreadMarker,
    visible: bool,
    windows: Vec<Window>,
    /// What was to be shown last, for when it is no longer held back.
    sheets: Vec<Sheet>,
    is_held_back: bool,
}

/// Over the usual windows of other apps, and under Helios' cards and bar once they are lifted and under the alerts and file
/// panels of macOS. Over full-screen apps it gets by the way `panel` lets it join them, not by this height. Open menus, the
/// menu bar and the Dock lie over it. Helios' windows of the usual height lie under it, also a card that was sunk, and one that
/// is kept on top but not yet lifted has the same height, so either may be in front. `hold_back` is for all of these.
pub(crate) const LEVEL: NSWindowLevel = NSFloatingWindowLevel;

impl MacMarks {
    pub fn new(main: MainThreadMarker) -> Self {
        Self { main, visible: true, windows: vec![], sheets: vec![], is_held_back: false }
    }

    /// Does everything as usual and shows nothing. For tests.
    pub fn hidden(main: MainThreadMarker) -> Self {
        Self { main, visible: false, windows: vec![], sheets: vec![], is_held_back: false }
    }

    /// Where the windows are, in points from the top left of the main display. For tests.
    pub fn frames(&self) -> Vec<(u32, Rect)> {
        self.windows.iter().map(|window| (window.display, window.frame)).collect()
    }

    /// Whether every window is at the height of marks and may join full-screen apps on every Space. For tests.
    pub fn stays_in_place(&self) -> bool {
        let joins = NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary;
        self.windows.iter().all(|w| w.panel.level() == LEVEL && w.panel.collectionBehavior().contains(joins))
    }

    pub fn lets_everything_through(&self) -> bool {
        self.windows.iter().all(|w| w.panel.ignoresMouseEvents() && !w.panel.canBecomeKeyWindow() && !w.panel.canBecomeMainWindow())
    }
}

impl Slate for MacMarks {
    fn draw(&mut self, sheets: &[Sheet]) {
        self.sheets = sheets.to_vec();
        if !self.is_held_back {
            self.put_up(sheets);
        }
    }

    fn hold_back(&mut self, on: bool) {
        if std::mem::replace(&mut self.is_held_back, on) == on {
            return;
        }
        let sheets = if on { vec![] } else { self.sheets.clone() };
        self.put_up(&sheets);
    }
}

impl MacMarks {
    /// Makes the windows show exactly this.
    fn put_up(&mut self, sheets: &[Sheet]) {
        self.windows.retain(|window| {
            let stays = sheets.iter().any(|sheet| sheet.display == window.display);
            if !stays {
                window.panel.orderOut(None);
            }
            stays
        });
        for sheet in sheets {
            let at = self.windows.iter().position(|window| window.display == sheet.display).unwrap_or_else(|| {
                let panel = panel(self.main, 1.0, 1.0, Some(&CALayer::new()));
                panel.setLevel(LEVEL);
                self.windows.push(Window { display: sheet.display, panel, frame: sheet.frame });
                self.windows.len() - 1
            });
            let window = &mut self.windows[at];
            // A window only grows while it is up, so that it does not change its size with every frame.
            window.frame = joined(window.frame, sheet.frame);
            let frame = window.frame;
            let drawn = layers(&sheet.items, frame);
            at_once(|| {
                window.panel.setFrame_display(turned(self.main, frame), false);
                if let Some(under) = window.panel.contentView().and_then(|view| view.layer()) {
                    // SAFETY: the list is replaced as a whole by one that holds only the new layer.
                    unsafe { under.setSublayers(None) };
                    under.addSublayer(&drawn);
                }
            });
            if self.visible {
                window.panel.orderFrontRegardless();
            }
        }
    }
}

impl Drop for MacMarks {
    fn drop(&mut self) {
        for window in &self.windows {
            window.panel.orderOut(None);
        }
    }
}

fn joined(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(x, y, (a.x + a.width).max(b.x + b.width) - x, (a.y + a.height).max(b.y + b.height) - y)
}

fn color([r, g, b, a]: Rgba) -> Retained<NSColor> {
    let part = |value: u8| f64::from(value) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(r), part(g), part(b), part(a))
}

/// The system's font as macOS wants to be told: under this name, semibold.
fn font(size: f64) -> (&'static NSString, Retained<AnyObject>) {
    // SAFETY: a name and a number that live as long as the program.
    let (name, weight) = unsafe { (NSFontAttributeName, NSFontWeightSemibold) };
    (name, NSFont::systemFontOfSize_weight(size, weight).into())
}

/// Words ready to be measured and drawn.
fn written(words: &str, size: f64, ink: Rgba) -> Retained<NSAttributedString> {
    let (name, font) = font(size);
    // SAFETY: a name that lives as long as the program.
    let color_name = unsafe { NSForegroundColorAttributeName };
    let attributes = NSDictionary::from_retained_objects(&[name, color_name], &[font, color(ink).into()]);
    // SAFETY: the values are of the kinds these two names take.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(words), Some(&attributes)) }
}

/// The width of a line of words as it will be drawn. For `helios_platform::marks::Marks`.
pub fn marks_width(words: &str, size: f64) -> f64 {
    let (name, font) = font(size);
    let attributes = NSDictionary::from_retained_objects(&[name], &[font]);
    // SAFETY: the value is a font, as the name wants it.
    unsafe { NSString::from_str(words).sizeWithAttributes(Some(&attributes)) }.width
}

/// One layer that holds the items, as large as `frame`. y points up in it.
fn layers(items: &[Item], frame: Rect) -> Retained<CALayer> {
    let whole = CALayer::new();
    whole.setFrame(CGRect::new(CGPoint::ZERO, CGSize::new(frame.width, frame.height)));
    for item in items {
        add(&whole, item, frame);
    }
    whole
}

/// Puts one item into the layer that covers `frame`.
fn add(whole: &CALayer, item: &Item, frame: Rect) {
    let up = |p: Point| CGPoint::new(p.x - frame.x, frame.y + frame.height - p.y);
    let place = |r: Rect| CGRect::new(up(Point::new(r.x, r.y + r.height)), CGSize::new(r.width, r.height));
    match item {
        Item::Group { seen, items } => {
            let group = CALayer::new();
            group.setFrame(whole.bounds());
            group.setAllowsGroupOpacity(true);
            group.setOpacity(*seen as f32);
            for item in items {
                add(&group, item, frame);
            }
            whole.addSublayer(&group);
        }
        Item::Stroke { points, width, color: ink } => {
            let path = CGMutablePath::new();
            for (i, p) in points.iter().map(|p| up(*p)).enumerate() {
                // SAFETY: no transform is given, and the first point is a move.
                unsafe {
                    if i == 0 {
                        CGMutablePath::move_to_point(Some(&path), std::ptr::null(), p.x, p.y);
                    } else {
                        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), p.x, p.y);
                    }
                }
            }
            let line = CAShapeLayer::new();
            line.setFrame(whole.bounds());
            line.setContentsScale(SHARP);
            line.setFillColor(None);
            line.setStrokeColor(Some(&cg(*ink)));
            line.setLineWidth(*width);
            // SAFETY: constants of the system.
            unsafe {
                line.setLineCap(kCALineCapRound);
                line.setLineJoin(kCALineJoinRound);
            }
            line.setPath(Some(&path));
            whole.addSublayer(&line);
        }
        Item::Fill { rect, corner, color: ink } => {
            let fill = CALayer::new();
            fill.setFrame(place(*rect));
            fill.setCornerRadius(*corner);
            fill.setBackgroundColor(Some(&cg(*ink)));
            whole.addSublayer(&fill);
        }
        Item::Text { at, words, size, color: ink } => {
            let line = written(words, *size, *ink);
            let height = line.size().height.ceil();
            let width = line.size().width.ceil() + 1.0;
            let middle = at.center();
            let text = CATextLayer::new();
            text.setFrame(place(Rect::new(middle.x - width / 2.0, middle.y - height / 2.0, width, height)));
            text.setContentsScale(SHARP);
            // SAFETY: an attributed string is one of the kinds this takes.
            unsafe { text.setString(Some(&line)) };
            whole.addSublayer(&text);
        }
    }
}

fn cg(ink: Rgba) -> objc2_core_foundation::CFRetained<CGColor> {
    let part = |value: u8| f64::from(value) / 255.0;
    CGColor::new_srgb(part(ink[0]), part(ink[1]), part(ink[2]), part(ink[3]))
}

/// The items drawn off the screen, two pixels to a point, as the windows would show them over black. For tests and pictures.
#[cfg(debug_assertions)]
pub fn marks_picture(items: &[Item], frame: Rect) -> helios_platform::Picture {
    use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo};

    let (width, height) = ((frame.width * SHARP) as usize, (frame.height * SHARP) as usize);
    let mut rgba = vec![0u8; width * height * 4];
    let space = CGColorSpace::new_device_rgb();
    // SAFETY: the buffer has exactly this size and outlives the context, which ends in here.
    let context =
        unsafe { CGBitmapContextCreate(rgba.as_mut_ptr().cast(), width, height, 8, width * 4, space.as_deref(), CGImageAlphaInfo::PremultipliedLast.0) };
    let context = context.expect("a picture to draw into");
    CGContext::scale_ctm(Some(&context), SHARP, SHARP);
    layers(items, frame).renderInContext(&context);
    drop(context);
    helios_platform::Picture { rgba, width: width as u32, height: height as u32, captured: frame }
}
