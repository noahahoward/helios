//! Pictures of windows and of displays, and the words in them. A picture lives only in memory: nothing here writes it to disk
//! or into a log.
use crate::ffi::{CGMainDisplayID, CGPreflightScreenCaptureAccess};
use block2::{DynBlock, RcBlock};
use helios_core::{ErrorCode, Problem, Rect, Result};
use helios_platform::{
    App, Capture, Display, Displays, Picture, Shot,
    feed::Hides,
    picture::{self, Candidate},
};
use objc2::{
    AnyThread, Message,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFMutableData, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGContext, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGColorSpaceSRGB, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID,
    kCGWindowSharingState,
};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSNumber, NSObject, NSString};
use objc2_image_io::{
    CGImageDestination, CGImageSource, kCGImageDestinationLossyCompressionQuality, kCGImageSourceCreateThumbnailFromImageAlways,
    kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize,
};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRunningApplication, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCStreamErrorCode, SCWindow,
};
use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};
use std::{sync::mpsc, time::Duration};

/// How long macOS may take for one answer. It usually needs some hundredths of a second.
const PATIENCE: Duration = Duration::from_secs(3);
const JPEG_QUALITY: f64 = 0.85;
/// Heights at which macOS puts windows: usual ones, the menu bar with its icons, open menus.
const USUAL: isize = 0;
const MENU_BAR: isize = 24;
const MENU: isize = 101;

#[derive(Clone, Copy, Default)]
pub struct MacCapture;

pub(crate) fn unsupported(why: impl std::fmt::Display) -> Problem {
    Problem::new(ErrorCode::Unsupported).because(why)
}
fn gone() -> Problem {
    Problem::new(ErrorCode::TargetGone)
}
fn rect(r: CGRect) -> Rect {
    Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

/// Starts something that macOS answers on a thread of its own, and waits for the answer.
fn wait<T: Message + 'static>(start: impl FnOnce(&DynBlock<dyn Fn(*mut T, *mut NSError)>)) -> Result<Retained<T>> {
    let (tell, told) = mpsc::channel();
    let answer = RcBlock::new(move |found: *mut T, error: *mut NSError| {
        // SAFETY: both are null or valid during this call. What was found never changes, and only the waiting thread uses it.
        let (found, error) = unsafe { (Retained::retain(found), error.as_ref()) };
        let code = error.map_or(0, NSError::code);
        // Nobody listens any more if it comes too late.
        let _ = tell.send(found.ok_or_else(|| match code {
            code if code == SCStreamErrorCode::UserDeclined.0 => Problem::new(ErrorCode::ScreenNotAllowed),
            code => unsupported(code),
        }));
    });
    start(&answer);
    told.recv_timeout(PATIENCE).unwrap_or_else(|_| Err(unsupported("no answer")))
}

/// What there is to see right now.
pub(crate) struct Content {
    windows: Vec<Retained<SCWindow>>,
    apps: Vec<Retained<SCRunningApplication>>,
    displays: Vec<Retained<SCDisplay>>,
}

impl Content {
    pub(crate) fn now() -> Result<Self> {
        // SAFETY: the block lives until macOS has answered.
        let all = wait(|answer| unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false, true, answer);
        })?;
        // SAFETY: only reads lists that never change.
        unsafe { Ok(Self { windows: all.windows().to_vec(), apps: all.applications().to_vec(), displays: all.displays().to_vec() }) }
    }

    /// The display with most of this, and the part of it that is on there.
    fn display(&self, wanted: Rect) -> Result<(&SCDisplay, Rect)> {
        // SAFETY: only reads.
        let one = |display: &Retained<SCDisplay>| unsafe {
            Display { id: display.displayID(), bounds: rect(display.frame()), scale: 1.0, name: String::new(), is_main: false }
        };
        let all = Displays(self.displays.iter().map(one).collect());
        let place = all.mostly_containing(&wanted).and_then(|best| all.0.iter().position(|display| display.id == best.id)).ok_or_else(gone)?;
        Ok((&self.displays[place], whole(wanted).overlap(&all.0[place].bounds).ok_or_else(gone)?))
    }

    fn app(&self, app: &App) -> Result<&SCRunningApplication> {
        // SAFETY: only reads.
        self.apps.iter().find(|one| unsafe { one.processID() } == app.pid as i32).map(|one| &**one).ok_or_else(gone)
    }

    /// What to listen to for the sound of this app alone. Sound cannot be had window by window, so an app with any window that
    /// asks not to be captured is not listened to at all.
    pub(crate) fn sound_of(&self, app: &App) -> Result<Retained<SCContentFilter>> {
        // SAFETY: only reads.
        if self.own().iter().any(|own| unsafe { own.processID() } == app.pid as i32) {
            return Err(Problem::about(ErrorCode::BlockedByRule, "it does not listen to itself"));
        }
        let apps = NSArray::from_slice(&[self.app(app)?]);
        may_be_heard(app.pid)?;
        let display = self.displays.first().ok_or_else(gone)?;
        // SAFETY: valid objects of the kinds the header names.
        Ok(unsafe { SCContentFilter::initWithDisplay_includingApplications_exceptingWindows(SCContentFilter::alloc(), display, &apps, &NSArray::new()) })
    }

    /// Helios itself. Also another Helios that runs at the same time.
    fn own(&self) -> Vec<&SCRunningApplication> {
        let name = NSBundle::mainBundle().bundleIdentifier();
        // SAFETY: only reads.
        let is_own = |one: &SCRunningApplication| unsafe {
            one.processID() == std::process::id() as i32 || name.as_ref().is_some_and(|name| one.bundleIdentifier() == *name)
        };
        self.apps.iter().map(|one| &**one).filter(|one| is_own(one)).collect()
    }
}

/// Whole points, so that the edges of the picture are where they are said to be.
fn whole(r: Rect) -> Rect {
    let (left, top) = (r.x.floor(), r.y.floor());
    Rect::new(left, top, (r.x + r.width).ceil() - left, (r.y + r.height).ceil() - top)
}

/// The window with what belongs to it: open menus of its app, and what hangs on it without a title of its own, such as sheets
/// and lists that fall open. The icons of the app in the menu bar do not. `others` are title, height and frame of the windows of
/// the same app.
fn with_menus(window: Rect, others: impl Iterator<Item = (String, isize, Rect)>) -> Rect {
    let belongs = |(title, height, frame): &(String, isize, Rect)| {
        *height == MENU || title.is_empty() && (USUAL..MENU_BAR).contains(height) && frame.overlap(&window).is_some()
    };
    others.filter(belongs).fold(window, |all, (_, _, one)| {
        let (left, top) = (all.x.min(one.x), all.y.min(one.y));
        Rect::new(left, top, (all.x + all.width).max(one.x + one.width) - left, (all.y + all.height).max(one.y + one.height) - top)
    })
}

impl Capture for MacCapture {
    /// A window comes with the menus and sheets of its app, and with nothing of any other app. A window that is not where it was
    /// said to be gives `TargetGone`: then the controls have to be read again, too.
    fn take(&self, shot: Shot, max_pixels: u32) -> Result<Picture> {
        // SAFETY: only looks, shows nothing.
        take_if(unsafe { CGPreflightScreenCaptureAccess() }, shot, max_pixels)
    }

    /// Places are places on the screen, sureness goes from 0 to 1. Everything stays on this computer. In a picture of a whole
    /// display a place can be 3 points off. The very first time macOS prepares itself for about 25 seconds, so call it once
    /// before a task needs it.
    fn read_text(&self, picture: &Picture) -> Result<Vec<(String, f32, Rect)>> {
        let image = image(picture)?;
        autoreleasepool(|_| {
            let request = VNRecognizeTextRequest::new();
            request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
            request.setAutomaticallyDetectsLanguage(true);
            // SAFETY: a valid image, and no options.
            let handler = unsafe { VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), &image, &NSDictionary::new()) };
            let requests: Retained<NSArray<VNRequest>> = NSArray::from_slice(&[&request]);
            handler.performRequests_error(&requests).map_err(|error| unsupported(error.code()))?;
            let lines = request.results().map(|lines| lines.to_vec()).unwrap_or_default();
            let read = |line: &Retained<objc2_vision::VNRecognizedTextObservation>| {
                let best = line.topCandidates(1).firstObject()?;
                // SAFETY: only reads.
                Some((best.string().to_string(), best.confidence(), on_screen(rect(unsafe { line.boundingBox() }), &picture.captured)))
            };
            Ok(lines.iter().filter_map(read).collect())
        })
    }
}

/// What macOS needs to know for pictures of one part of the screen, one or many.
pub(crate) struct Sight {
    pub filter: Retained<SCContentFilter>,
    pub how: Retained<SCStreamConfiguration>,
    /// The part of the screen that is in the picture.
    pub seen: Rect,
}

impl Sight {
    /// Helios' own windows are in none of them, and in the picture of a window neither is anything of other apps. A window that asks
    /// not to be captured is in none either.
    pub(crate) fn of(content: &Content, shot: &Shot, max_pixels: u32) -> Result<Self> {
        let own = content.own();
        let may_see = |app: &App| {
            // SAFETY: only reads.
            let is_own = own.iter().any(|own| unsafe { own.processID() } == app.pid as i32);
            if is_own { Err(Problem::about(ErrorCode::BlockedByRule, "its own windows stay out of pictures")) } else { content.app(app) }
        };
        let everybody = SCContentFilter::alloc();
        let private = private_windows(None).ok_or_else(|| unsupported("nobody can say which windows there are"))?;
        // SAFETY: only reads.
        let is_private = |one: &SCWindow| private.contains(&unsafe { one.windowID() });
        let (display, seen, filter);
        match shot {
            Shot::Window(app, window) => {
                let theirs = may_see(app)?;
                // SAFETY: only reads.
                let is_theirs = |one: &&Retained<SCWindow>| unsafe { one.owningApplication().is_some_and(|owner| owner.processID() == app.pid as i32) };
                let windows: Vec<_> = content.windows.iter().filter(is_theirs).map(|one| &**one).collect();
                // SAFETY: only reads.
                let title = |one: &SCWindow| unsafe { one.title() }.map(|title| title.to_string()).unwrap_or_default();
                // SAFETY: only reads.
                let place = |one: &SCWindow| unsafe { (one.windowID(), one.windowLayer(), rect(one.frame())) };
                let listed: Vec<_> =
                    windows.iter().map(|one| Candidate { number: place(one).0.into(), pid: app.pid, title: title(one), frame: place(one).2 }).collect();
                let found = picture::find(app, window, &listed).ok_or_else(gone)?;
                let others = windows.iter().map(|one| (title(one), place(one).1, place(one).2));
                if is_private(windows[found]) {
                    return Err(Problem::about(ErrorCode::BlockedByRule, "a window that asks not to be captured"));
                }
                (display, seen) = content.display(with_menus(listed[found].frame, others))?;
                // To macOS the desktop is a window of the Finder, as large as the display. Asked for alone it gives a black picture,
                // so whoever wants to see it takes the display.
                let behind: Vec<_> = windows.iter().copied().filter(|one| place(one).1 < USUAL || is_private(one)).collect();
                let (apps, behind) = (NSArray::from_slice(&[theirs]), NSArray::from_slice(&behind));
                // SAFETY: valid objects of the kinds the header names.
                filter = unsafe { SCContentFilter::initWithDisplay_includingApplications_exceptingWindows(everybody, display, &apps, &behind) };
            }
            Shot::Region(wanted, Some(app)) => {
                let apps = NSArray::from_slice(&[may_see(app)?]);
                let out: Vec<_> = content.windows.iter().map(|one| &**one).filter(|one| is_private(one)).collect();
                (display, seen) = content.display(*wanted)?;
                // SAFETY: as above.
                filter =
                    unsafe { SCContentFilter::initWithDisplay_includingApplications_exceptingWindows(everybody, display, &apps, &NSArray::from_slice(&out)) };
            }
            Shot::Region(_, None) | Shot::Display(_) => {
                // SAFETY: only reads.
                let bounds = |id| content.displays.iter().find(|one| unsafe { one.displayID() } == id).map(|one| rect(unsafe { one.frame() }));
                let wanted = match shot {
                    Shot::Region(wanted, _) => *wanted,
                    Shot::Display(id) => bounds(*id).ok_or_else(gone)?,
                    Shot::Window(..) => unreachable!("handled above"),
                };
                let hides: Hides = std::sync::Arc::new(|_, _| false);
                return Self::screen(content, wanted, &hides, max_pixels).map(|(sight, _)| sight);
            }
        }
        Ok(Self { how: how(display, &filter, seen, max_pixels), filter, seen })
    }
}

impl Sight {
    /// The whole of this display with the Dock and the menu bar, without the windows of the apps that `hides` names, and without
    /// those of Helios. Also says which apps were left out. An app that comes up later is in the pictures, so whoever uses them
    /// has to ask `has_new`. A window that asks not to be captured is left out as well, and the others of its app stay.
    pub(crate) fn screen(content: &Content, wanted: Rect, hides: &Hides, max_pixels: u32) -> Result<(Self, LeftOut)> {
        let own = content.own();
        // SAFETY: only reads.
        let facts = |one: &SCRunningApplication| unsafe { (one.processID(), one.bundleIdentifier().to_string()) };
        let is_own = |pid: i32| own.iter().any(|own| facts(own).0 == pid);
        let is_hidden = |one: &SCRunningApplication| {
            let (pid, id) = facts(one);
            is_own(pid) || u32::try_from(pid).is_ok_and(|pid| hides(pid, &id))
        };
        let there = windows_there().ok_or_else(|| unsupported("nobody can say which windows there are"))?;
        let has_private = |pid: i32| there.iter().any(|window| window.pid == pid && window.is_private);
        let out: Vec<&SCRunningApplication> = content.apps.iter().map(|one| &**one).filter(|one| is_hidden(one) || has_private(facts(one).0)).collect();
        // SAFETY: only reads.
        let stays = |window: &SCWindow| unsafe {
            let owner = window.owningApplication();
            let is_private = there.iter().any(|one| one.number == window.windowID() && one.is_private);
            owner.is_some_and(|owner| has_private(facts(&owner).0) && !is_hidden(&owner)) && !is_private
        };
        let stay: Vec<&SCWindow> = content.windows.iter().map(|one| &**one).filter(|one| stays(one)).collect();
        // SAFETY: only reads.
        let numbers = stay.iter().map(|window| unsafe { window.windowID() }).collect();
        let left_out = LeftOut { pids: out.iter().map(|one| facts(one).0).collect(), stay: numbers };
        let (display, seen) = content.display(wanted)?;
        // SAFETY: valid objects of the kinds the header names. Excluding apps keeps the desktop, the Dock and the menu bar.
        let filter = unsafe {
            SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                display,
                &NSArray::from_slice(&out),
                &NSArray::from_slice(&stay),
            )
        };
        Ok((Self { how: how(display, &filter, seen, max_pixels), filter, seen }, left_out))
    }
}

/// What the pictures of a display do not show.
#[derive(Debug, Clone, Default)]
pub(crate) struct LeftOut {
    /// Apps that are left out,
    pids: Vec<i32>,
    /// apart from these of their windows.
    stay: Vec<u32>,
}

struct OnScreen {
    pid: i32,
    number: u32,
    /// Its app has told macOS that nobody may take a picture of it.
    is_private: bool,
    frame: Rect,
    /// 0 is not to be seen.
    alpha: f64,
    /// Where it lies over or under others: the usual windows are at 0.
    level: i32,
}

/// Every window that is on screen now. None if macOS does not say, or leaves out whose it is.
fn windows_there() -> Option<Vec<OnScreen>> {
    listed(CGWindowListOption::OptionOnScreenOnly)
}

/// The processes with a window on screen that lies on this display. None if macOS does not say.
pub(crate) fn pids_on(display: Rect) -> Option<Vec<u32>> {
    autoreleasepool(|_| {
        let windows = windows_there()?;
        Some(windows.iter().filter(|window| window.frame.overlap(&display).is_some()).filter_map(|window| u32::try_from(window.pid).ok()).collect())
    })
}

/// The process, the place and the level of every window on the screen that is not see-through all over. None if macOS does not
/// say.
pub(crate) fn to_be_seen() -> Option<Vec<(i32, Rect, i32)>> {
    autoreleasepool(|_| Some(windows_there()?.into_iter().filter(|window| window.alpha > 0.0).map(|window| (window.pid, window.frame, window.level)).collect()))
}

fn listed(which: CGWindowListOption) -> Option<Vec<OnScreen>> {
    let windows = CGWindowListCopyWindowInfo(which, 0)?;
    // SAFETY: a list of dictionaries with names for keys, as the header says. It is read the way Foundation reads it.
    let windows: &NSArray<NSDictionary<NSString, NSObject>> = unsafe { &*CFRetained::as_ptr(&windows).as_ptr().cast() };
    // SAFETY: names that live as long as the program.
    let [pid, number, sharing, bounds, alpha, level]: [&NSString; 6] = unsafe {
        [kCGWindowOwnerPID, kCGWindowNumber, kCGWindowSharingState, kCGWindowBounds, kCGWindowAlpha, kCGWindowLayer].map(|key| &*std::ptr::from_ref(key).cast())
    };
    let read = |window: Retained<NSDictionary<NSString, NSObject>>| {
        let get = |key: &NSString| window.objectForKey(key)?.downcast::<NSNumber>().ok();
        let place = window.objectForKey(bounds).and_then(|place| place.downcast::<NSDictionary>().ok());
        let side = |name: &str| place.as_ref()?.objectForKey(&NSString::from_str(name))?.downcast::<NSNumber>().ok().map(|side| side.doubleValue());
        Some(OnScreen {
            pid: get(pid)?.intValue(),
            number: get(number)?.unsignedIntValue(),
            is_private: get(sharing).is_some_and(|state| state.intValue() == 0),
            frame: Rect::new(
                side("X").unwrap_or_default(),
                side("Y").unwrap_or_default(),
                side("Width").unwrap_or_default(),
                side("Height").unwrap_or_default(),
            ),
            alpha: get(alpha).map_or(1.0, |alpha| alpha.doubleValue()),
            level: get(level)?.intValue(),
        })
    };
    windows.iter().map(read).collect()
}

/// The windows that ask not to be captured, those of one app or all.
pub(crate) fn private_windows(pid: Option<i32>) -> Option<Vec<u32>> {
    let is_meant = |window: &OnScreen| window.is_private && pid.is_none_or(|pid| pid == window.pid);
    autoreleasepool(|_| Some(windows_there()?.into_iter().filter(is_meant).map(|window| window.number).collect()))
}

/// Sound comes from a whole process, so every window of it counts, also a hidden or minimised one. No if one asks not to be
/// captured, or if macOS does not say which windows there are.
pub(crate) fn may_be_heard(pid: u32) -> Result<()> {
    autoreleasepool(|_| is_quiet(pid, listed(CGWindowListOption::OptionAll).as_deref()))
}

fn is_quiet(pid: u32, windows: Option<&[OnScreen]>) -> Result<()> {
    let windows = windows.ok_or_else(|| Problem::about(ErrorCode::BlockedByRule, "nobody can say which windows there are"))?;
    if windows.iter().any(|window| window.is_private && u32::try_from(window.pid) == Ok(pid)) {
        return Err(Problem::about(ErrorCode::BlockedByRule, "a window that asks not to be captured"));
    }
    Ok(())
}

/// Whether the text of the window of this app at this place has to be left alone, because it or one that cannot be told apart
/// from it asks not to be captured. Windows that are not on screen count too: a window can be read while it is put away.
pub(crate) fn asks_to_be_left_alone(pid: u32, frame: Option<Rect>) -> bool {
    autoreleasepool(|_| {
        let Some(windows) = listed(CGWindowListOption::OptionAll) else { return true };
        let of_app: Vec<_> = windows.iter().filter(|window| u32::try_from(window.pid) == Ok(pid)).map(|window| (window.frame, window.is_private)).collect();
        is_kept_out(frame, &of_app)
    })
}

/// macOS does not say which window of the list is the one that is read, so it is found by its place. An app without any window
/// that asks to be left alone is read as ever. Otherwise the place has to be that of an ordinary window and of no other kind.
fn is_kept_out(frame: Option<Rect>, of_app: &[(Rect, bool)]) -> bool {
    if of_app.iter().all(|(_, is_private)| !is_private) {
        return false;
    }
    let Some(frame) = frame else { return true };
    let is_there = |one: Rect| [one.x - frame.x, one.y - frame.y, one.width - frame.width, one.height - frame.height].iter().all(|gap| gap.abs() <= 2.0);
    let there: Vec<_> = of_app.iter().filter(|(one, _)| is_there(*one)).collect();
    there.is_empty() || there.iter().any(|(_, is_private)| *is_private)
}

/// Whether an app that may not be seen has a window on screen which the pictures do not leave out. If nobody can say which
/// windows there are, then yes.
pub(crate) fn has_new(left_out: &LeftOut, hides: &Hides) -> bool {
    autoreleasepool(|_| {
        let Some(windows) = windows_there() else { return true };
        let is_shown = |window: &OnScreen| !left_out.pids.contains(&window.pid) || left_out.stay.contains(&window.number);
        windows.iter().any(|window| is_shown(window) && (window.is_private || is_hidden(window.pid, hides)))
    })
}

fn is_hidden(pid: i32, hides: &Hides) -> bool {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid);
    let id = app.and_then(|app| app.bundleIdentifier()).map(|id| id.to_string()).unwrap_or_default();
    u32::try_from(pid).is_ok_and(|pid| pid == std::process::id() || hides(pid, &id))
}

/// Without the permission nothing of macOS is touched that takes pictures: it would ask the user.
fn take_if(is_allowed: bool, shot: Shot, max_pixels: u32) -> Result<Picture> {
    if !is_allowed {
        return Err(Problem::new(ErrorCode::ScreenNotAllowed));
    }
    autoreleasepool(|_| {
        // SAFETY: connects to the window server, without which the rest ends a program that has no windows.
        unsafe { CGMainDisplayID() };
        let content = Content::now()?;
        let Sight { filter, how, seen } = Sight::of(&content, &shot, max_pixels)?;
        // SAFETY: valid objects.
        let taken = wait(|answer| unsafe { SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(&filter, &how, Some(answer)) })?;
        let picture = pixels(&taken, seen)?;
        // macOS lists only apps with a window. If Helios opened its first one just now, it could be in this picture.
        let shows_all = matches!(shot, Shot::Display(_) | Shot::Region(_, None));
        if shows_all && content.own().is_empty() && !Content::now()?.own().is_empty() {
            return take_if(true, shot, max_pixels);
        }
        Ok(picture)
    })
}

/// Vision counts from 0 to 1 and from the bottom left.
fn on_screen(part: Rect, captured: &Rect) -> Rect {
    let top = 1.0 - part.y - part.height;
    Rect::new(captured.x + part.x * captured.width, captured.y + top * captured.height, part.width * captured.width, part.height * captured.height)
}

/// Exactly the part `seen` of this display, which is given in places on the screen.
fn how(display: &SCDisplay, filter: &SCContentFilter, seen: Rect, max_pixels: u32) -> Retained<SCStreamConfiguration> {
    // SAFETY: valid objects, and plain numbers as the header wants them.
    unsafe {
        let corner = rect(display.frame());
        let (width, height) = picture::size(seen.width, seen.height, filter.pointPixelScale().into(), max_pixels);
        let how = SCStreamConfiguration::new();
        how.setSourceRect(CGRect::new(CGPoint::new(seen.x - corner.x, seen.y - corner.y), CGSize::new(seen.width, seen.height)));
        how.setWidth(width as usize);
        how.setHeight(height as usize);
        // Even sides are rarely exactly the same shape. Without this there would be a thin edge, and every place a little off.
        how.setScalesToFit(true);
        how.setPreservesAspectRatio(false);
        how.setShowsCursor(false);
        how.setIgnoreShadowsDisplay(true);
        how.setColorSpaceName(kCGColorSpaceSRGB);
        how
    }
}

fn colors() -> Option<CFRetained<CGColorSpace>> {
    // SAFETY: a name that lives as long as the program.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
}

/// Red, green, blue and 255, row by row from the top, whatever way macOS keeps the image.
pub(crate) fn pixels(image: &CGImage, captured: Rect) -> Result<Picture> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let mut rgba = vec![];
    rgba.try_reserve_exact(width * height * 4).map_err(|_| unsupported("no room for the picture"))?;
    rgba.resize(width * height * 4, 0u8);
    // SAFETY: the memory has exactly this size and outlives the context, which ends in here.
    unsafe {
        let context = CGBitmapContextCreate(rgba.as_mut_ptr().cast(), width, height, 8, width * 4, colors().as_deref(), CGImageAlphaInfo::NoneSkipLast.0)
            .ok_or_else(|| unsupported("no bitmap"))?;
        CGContext::draw_image(Some(&context), CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64)), Some(image));
    }
    rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
    Ok(Picture { rgba, width: width as u32, height: height as u32, captured })
}

fn image(picture: &Picture) -> Result<CFRetained<CGImage>> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    if width == 0 || height == 0 || picture.rgba.len() != width * height * 4 {
        return Err(unsupported("not a picture"));
    }
    let data = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(&picture.rgba)));
    let kind = CGBitmapInfo(CGImageAlphaInfo::NoneSkipLast.0);
    // SAFETY: there are as many bytes as the numbers say, and no table of colours.
    let image = unsafe {
        let intent = CGColorRenderingIntent::RenderingIntentDefault;
        CGImage::new(width, height, 8, 32, width * 4, colors().as_deref(), kind, data.as_deref(), std::ptr::null(), false, intent)
    };
    image.ok_or_else(|| unsupported("no image"))
}

/// The picture as a PNG, for those a person looks at.
#[cfg(debug_assertions)]
pub fn png(picture: &Picture) -> Result<Vec<u8>> {
    let image = image(picture)?;
    let failed = || unsupported("no PNG");
    let data = CFMutableData::new(None, 0).ok_or_else(failed)?;
    // SAFETY: a valid image and a file of the kind that is named.
    let is_done = unsafe {
        let file = CGImageDestination::with_data(&data, &CFString::from_str("public.png"), 1, None).ok_or_else(failed)?;
        file.add_image(&image, None);
        file.finalize()
    };
    if is_done { Ok(data.to_vec()) } else { Err(failed()) }
}

/// A picture of the user as a JPEG that is large enough to see what is in it, or three moments of a film side by side. None if it is neither, or cannot be opened.
pub fn preview(file: &std::path::Path) -> Option<Vec<u8>> {
    still(file).or_else(|| jpeg(&crate::film::moments(file)?).ok())
}
fn still(file: &std::path::Path) -> Option<Vec<u8>> {
    const LARGEST: i32 = 900;
    let address = CFURL::from_file_path(file)?;
    let data = CFMutableData::new(None, 0)?;
    // SAFETY: the keys are strings and their values what the header says they are, and everything lives longer than the calls.
    let is_done = unsafe {
        let source = CGImageSource::with_url(&address, None)?;
        let (yes, most) = (CFBoolean::new(true), CFNumber::new_i32(LARGEST));
        let keys = [kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize];
        let values: [&CFType; 3] = [yes, yes, &most];
        let how = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        let image = source.thumbnail_at_index(0, Some(how.as_opaque()))?;
        let jpeg = CGImageDestination::with_data(&data, &CFString::from_str("public.jpeg"), 1, None)?;
        jpeg.add_image(&image, None);
        jpeg.finalize()
    };
    is_done.then(|| data.to_vec())
}

/// The picture as a JPEG, the way models take it.
pub fn jpeg(picture: &Picture) -> Result<Vec<u8>> {
    let image = image(picture)?;
    let failed = || unsupported("no JPEG");
    let data = CFMutableData::new(None, 0).ok_or_else(failed)?;
    let quality = CFNumber::new_f64(JPEG_QUALITY);
    // SAFETY: the key is a string and its value a number, as the header names them.
    let is_done = unsafe {
        let how = CFDictionary::<CFString, CFType>::from_slices(&[kCGImageDestinationLossyCompressionQuality], &[&quality]);
        let file = CGImageDestination::with_data(&data, &CFString::from_str("public.jpeg"), 1, None).ok_or_else(failed)?;
        file.add_image(&image, Some(how.as_opaque()));
        file.finalize()
    };
    if is_done { Ok(data.to_vec()) } else { Err(failed()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_opened_small_and_everything_else_is_not() {
        let folder = std::env::temp_dir().join(format!("helios-preview-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (width, height) = (2400, 1200);
        let large = Picture { rgba: [90, 120, 30, 255].repeat(width * height), width: width as u32, height: height as u32, captured: Rect::default() };
        let (file, text) = (folder.join("a b.jpeg"), folder.join("text.jpeg"));
        std::fs::write(&file, jpeg(&large).unwrap()).unwrap();
        std::fs::write(&text, "no picture at all").unwrap();
        let small = preview(&file).unwrap();
        assert!(small.starts_with(b"\xff\xd8") && small.len() < std::fs::metadata(&file).unwrap().len() as usize, "smaller than it was");
        for none in [&text, &folder, &folder.join("gone.png")] {
            assert_eq!(preview(none), None, "{none:?}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_window_that_asks_to_be_left_out_keeps_the_whole_app_from_being_heard() {
        // Where it is does not count: a hidden or minimised window is listed like any other.
        let window = |pid, is_private| OnScreen { pid, number: 1, is_private, frame: Rect::new(-9000.0, 0.0, 0.0, 0.0), alpha: 1.0, level: 0 };
        assert!(is_quiet(7, Some(&[window(7, false), window(8, true)])).is_ok());
        for windows in [Some(&[window(7, false), window(7, true)][..]), None] {
            assert_eq!(is_quiet(7, windows).map_err(|problem| problem.code), Err(ErrorCode::BlockedByRule));
        }
    }
    use objc2_app_kit::{NSGraphicsContext, NSStringDrawing};
    use objc2_foundation::{NSPoint, NSString};

    /// Four areas of one colour each: red, green, blue, white.
    fn corners() -> Picture {
        let (width, height) = (64, 32);
        let color = |x, y| match (x < width / 2, y < height / 2) {
            (true, true) => [255, 0, 0, 255],
            (false, true) => [0, 255, 0, 255],
            (true, false) => [0, 0, 255, 255],
            (false, false) => [255; 4],
        };
        let rgba = (0..height).flat_map(|y| (0..width).flat_map(move |x| color(x, y))).collect();
        Picture { rgba, width, height, captured: Rect::new(-100.0, 50.0, 32.0, 16.0) }
    }

    #[test]
    fn colours_and_rows_stay_where_they_are() {
        let before = corners();
        let after = pixels(&image(&before).unwrap(), before.captured).unwrap();
        assert_eq!((after.width, after.height, after.captured), (64, 32, before.captured));
        assert!(after.rgba == before.rgba);
        for broken in [Picture { height: 33, ..corners() }, Picture { width: 0, height: 0, rgba: vec![], ..corners() }] {
            assert!(image(&broken).is_err() && jpeg(&broken).is_err() && MacCapture.read_text(&broken).is_err());
        }
    }

    #[test]
    fn a_jpeg_shows_the_same() {
        use objc2_app_kit::NSBitmapImageRep;
        let bytes = jpeg(&corners()).unwrap();
        assert!(bytes.starts_with(&[0xff, 0xd8, 0xff]), "a JPEG");
        let again = NSBitmapImageRep::imageRepWithData(&objc2_foundation::NSData::with_bytes(&bytes)).unwrap().CGImage().unwrap();
        let again = pixels(&again, Rect::default()).unwrap();
        assert_eq!((again.width, again.height), (64, 32));
        for (x, y) in [(10, 8), (50, 8), (10, 24), (50, 24)] {
            let at = (y * 64 + x) * 4;
            let is_near = again.rgba[at..at + 4].iter().zip(&corners().rgba[at..at + 4]).all(|(one, other)| one.abs_diff(*other) < 12);
            assert!(is_near, "{:?} at {x}, {y}", &again.rgba[at..at + 4]);
        }
    }

    /// Black words on white, drawn in memory. No window and no permission.
    fn page(words: &[(&str, f64, f64)]) -> Picture {
        let (width, height) = (800, 400);
        let mut rgba = vec![255; width * height * 4];
        // SAFETY: the memory has this size and outlives the context, and there are no attributes.
        unsafe {
            let context = CGBitmapContextCreate(rgba.as_mut_ptr().cast(), width, height, 8, width * 4, colors().as_deref(), CGImageAlphaInfo::NoneSkipLast.0);
            let context = context.unwrap();
            CGContext::scale_ctm(Some(&context), 2.0, 2.0);
            NSGraphicsContext::saveGraphicsState_class();
            NSGraphicsContext::setCurrentContext(Some(&NSGraphicsContext::graphicsContextWithCGContext_flipped(&context, false)));
            for (word, x, y) in words {
                NSString::from_str(word).drawAtPoint_withAttributes(NSPoint::new(*x, *y), None);
            }
            NSGraphicsContext::restoreGraphicsState_class();
        }
        // Shown at half its size, somewhere on a display to the left.
        Picture { rgba, width: width as u32, height: height as u32, captured: Rect::new(-1000.0, 300.0, 400.0, 200.0) }
    }

    #[test]
    fn reads_words_where_they_are() {
        // Drawn from the bottom left: one near the top on the left, one near the bottom on the right.
        let lines = MacCapture.read_text(&page(&[("Invoice 4711", 20.0, 170.0), ("Send message", 280.0, 20.0)])).unwrap();
        let find = |word: &str| lines.iter().find(|(text, ..)| text == word).unwrap_or_else(|| panic!("no {word} in {lines:?}"));
        for (word, x, y) in [("Invoice 4711", -980.0, 315.0), ("Send message", -720.0, 465.0)] {
            let (_, sure, frame) = find(word);
            assert!((frame.x - x).abs() < 4.0 && (frame.y - y).abs() < 6.0, "{word} at {frame:?}");
            assert!(frame.width > 50.0 && frame.width < 100.0 && frame.height > 6.0 && frame.height < 20.0, "{frame:?}");
            assert!(*sure >= 0.4 && *sure <= 1.0, "{sure}");
        }
        assert_eq!(MacCapture.read_text(&page(&[])).unwrap().len(), 0);
    }

    #[test]
    fn a_window_comes_with_its_menus_only() {
        let window = Rect::new(100.0, 100.0, 400.0, 300.0);
        let seen = |title: &str, height, frame| with_menus(window, [(title.to_string(), height, frame)].into_iter());
        let menu = Rect::new(60.0, 24.0, 200.0, 500.0);
        assert_eq!(seen("", MENU, menu), Rect::new(60.0, 24.0, 440.0, 500.0));
        assert_eq!(seen("", USUAL, Rect::new(450.0, 200.0, 100.0, 50.0)), Rect::new(100.0, 100.0, 450.0, 300.0), "a list that sticks out");
        for (title, height, frame) in [
            ("Other window", USUAL, Rect::new(450.0, 200.0, 900.0, 50.0)),
            ("", USUAL, Rect::new(900.0, 200.0, 100.0, 50.0)),
            ("", MENU_BAR + 1, Rect::new(1200.0, 0.0, 30.0, 24.0)),
            ("", -2_147_483_603, Rect::new(0.0, 0.0, 1728.0, 1117.0)),
        ] {
            assert_eq!(seen(title, height, frame), window, "{title} at {height}");
        }
    }

    /// Only looks at the list of windows. Somebody's window is on screen, so whoever hides everybody finds one.
    #[test]
    fn finds_windows_that_are_not_left_out() {
        let hides = |all: bool| -> Hides { std::sync::Arc::new(move |_, _| all) };
        assert!(!has_new(&LeftOut::default(), &hides(false)));
        assert!(has_new(&LeftOut::default(), &hides(true)));
    }

    #[test]
    fn takes_nothing_without_the_permission() {
        let shot = Shot::Region(Rect::new(0.0, 0.0, 10.0, 10.0), None);
        assert_eq!(take_if(false, shot, 100).err().map(|problem| problem.code), Some(ErrorCode::ScreenNotAllowed));
    }

    #[test]
    fn a_window_that_asks_not_to_be_captured_is_not_read_either() {
        let (one, other) = (Rect::new(0.0, 0.0, 800.0, 600.0), Rect::new(100.0, 50.0, 400.0, 300.0));
        assert!(!is_kept_out(Some(one), &[(one, false), (other, false)]));
        assert!(is_kept_out(Some(one), &[(one, true), (other, false)]));
        assert!(!is_kept_out(Some(other), &[(one, true), (other, false)]), "the other window of the same app");
        assert!(is_kept_out(Some(one), &[(one, false), (one, true)]), "nobody can tell them apart");
        assert!(is_kept_out(Some(Rect::new(5.0, 5.0, 10.0, 10.0)), &[(one, true)]), "nobody knows which it is");
        assert!(is_kept_out(None, &[(one, true)]) && !is_kept_out(None, &[(one, false)]));
    }

    #[test]
    fn edges_lie_on_whole_points() {
        assert_eq!(whole(Rect::new(-10.5, 20.25, 100.0, 50.0)), Rect::new(-11.0, 20.0, 101.0, 51.0));
        assert_eq!(whole(Rect::new(3.0, 4.0, 5.0, 6.0)), Rect::new(3.0, 4.0, 5.0, 6.0));
    }
}
