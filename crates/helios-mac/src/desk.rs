//! Windows, displays, mouse and questions on macOS.
use crate::{MacApps, displays, ffi::SMAppServiceStatusEnabled, text};
use block2::RcBlock;
use helios_core::{ErrorCode, Problem, Result, tunables::EVENT_TAG};
use helios_platform::{App, AppId, Apps, Choice, Desk, DeskNews, Displays, Keys, Point, Rect, SystemPage, from_bottom_left};
use objc2::{
    MainThreadMarker, class,
    ffi::class_addMethod,
    msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, Imp, NSObjectProtocol, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventType, NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime, NSHapticFeedbackPerformer,
    NSModalResponseOK, NSNormalWindowLevel, NSOpenPanel, NSPasteboard, NSPasteboardTypeString, NSRunningApplication, NSSavePanel, NSScreen, NSSound,
    NSStatusWindowLevel, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowLevel, NSWorkspace,
};
use objc2_core_graphics::{CGEvent, CGEventField};
use objc2_foundation::{NSAppleEventManager, NSBundle, NSError, NSNotification, NSNotificationCenter, NSNumber, NSOperationQueue, NSURL};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Stdio,
    ptr::NonNull,
    rc::Rc,
};

type Tell = Rc<dyn Fn(DeskNews) -> bool>;

// Methods that macOS calls have no place for a closure, so they find it here. All of this runs on the main thread.
thread_local!(static TELL: RefCell<Option<Tell>> = const { RefCell::new(None) });

fn tell(news: DeskNews) -> Option<bool> {
    let tell = TELL.with(|tell| tell.borrow().clone())?;
    Some(tell(news))
}

pub struct MacDesk {
    main: MainThreadMarker,
    mouse: RefCell<Vec<Retained<AnyObject>>>,
    watching: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    events: RefCell<Option<Retained<AnyObject>>>,
    /// Belongs to the center of the workspace, not to the usual one.
    apps: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
}

impl MacDesk {
    pub fn new(main: MainThreadMarker) -> Self {
        Self { main, mouse: RefCell::default(), watching: RefCell::default(), events: RefCell::default(), apps: RefCell::default() }
    }

    fn app(&self) -> Retained<NSApplication> {
        NSApplication::sharedApplication(self.main)
    }

    /// The way every "Quit" of the system takes: Cmd+Q, the Dock, logging out. macOS asks Helios first. For the tour.
    pub fn quit_like_the_system(&self) {
        // In a moment, because the system never asks from inside an event of a window, and winit could not bear it.
        // SAFETY: the app has this method, and it takes any sender, also none.
        unsafe { msg_send![&*self.app(), performSelector: sel!(terminate:), withObject: None::<&AnyObject>, afterDelay: 0.1f64] }
    }

    fn come_to_front(&self) {
        #[allow(deprecated)] // the new way waits for the app in front to give way, and most never do
        self.app().activateIgnoringOtherApps(true);
    }
}

fn window(handle: &dyn HasWindowHandle) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(handle) = handle.window_handle().ok()?.as_raw() else { return None };
    // SAFETY: the handle borrows a living window, so its view lives as well.
    unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }?.window()
}

/// The height of a card or bar that was lifted, and of one that was put back so that a dialog is not covered by it.
const LIFTED: NSWindowLevel = NSStatusWindowLevel;
const SUNK: NSWindowLevel = NSNormalWindowLevel;

/// Over other apps, on every desktop and next to full-screen apps.
fn lift(window: &NSWindow) {
    window.setLevel(LIFTED);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
}

/// Made by Helios itself.
fn is_ours(event: &NSEvent) -> bool {
    event.CGEvent().is_some_and(|event| CGEvent::integer_value_field(Some(&event), CGEventField::EventSourceUserData) == EVENT_TAG)
}

fn keys(event: &NSEvent) -> Keys {
    let flags = event.modifierFlags();
    let pairs = [(NSEventModifierFlags::Command, 1), (NSEventModifierFlags::Shift, 2), (NSEventModifierFlags::Option, 4), (NSEventModifierFlags::Control, 8)];
    Keys { code: event.keyCode(), modifiers: pairs.iter().filter(|(flag, _)| flags.contains(*flag)).map(|(_, bit)| bit).sum() }
}

/// What happens to an event for one of Helios' windows. False means nobody gets it: Helios must never press its own Allow
/// button, and a key that was just recorded as a shortcut must do nothing else.
fn lets_through(event: &NSEvent) -> bool {
    if is_ours(event) {
        return false;
    }
    !(event.r#type() == NSEventType::KeyDown && tell(DeskNews::Key(keys(event))) == Some(true))
}

fn mouse_moved(main: MainThreadMarker, event: &NSEvent) {
    if !is_ours(event) {
        tell(DeskNews::Mouse { at: mouse(main), dragging: NSEvent::pressedMouseButtons() != 0 });
    }
}

fn mouse(main: MainThreadMarker) -> Point {
    let at = NSEvent::mouseLocation();
    from_bottom_left(Point::new(at.x, at.y), main_height(main), &displays(main))
}

fn main_height(main: MainThreadMarker) -> f64 {
    NSScreen::screens(main).firstObject().map_or(0.0, |screen| screen.frame().size.height)
}

type Quits = extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> usize;
type Reopens = extern "C-unwind" fn(&AnyObject, Sel, &NSApplication, Bool) -> Bool;

extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &NSApplication) -> usize {
    usize::from(tell(DeskNews::Quit) != Some(false)) // NSTerminateNow is 1, NSTerminateCancel 0
}

extern "C-unwind" fn should_reopen(_: &AnyObject, _: Sel, _: &NSApplication, _: Bool) -> Bool {
    Bool::new(tell(DeskNews::Reopened) != Some(true))
}

/// winit's delegate does not answer these two questions of macOS, so Helios adds the answers.
fn answer_for_the_app(app: &NSApplication) {
    let Some(delegate) = app.delegate() else { return };
    let object: &AnyObject = (*delegate).as_ref();
    let class = std::ptr::from_ref(object.class()).cast_mut();
    // SAFETY: both functions have the signature of the method they stand for, as the type strings say. Adding a method that is
    // there already changes nothing.
    unsafe {
        class_addMethod(class, sel!(applicationShouldTerminate:), std::mem::transmute::<Quits, Imp>(should_terminate), c"Q@:@".as_ptr());
        class_addMethod(class, sel!(applicationShouldHandleReopen:hasVisibleWindows:), std::mem::transmute::<Reopens, Imp>(should_reopen), c"B@:@B".as_ptr());
    }
    app.setDelegate(Some(&delegate)); // macOS looks only now which questions it can ask
}

const NEWS: [(&str, DeskNews); 4] = [
    ("NSWindowDidResignKeyNotification", DeskNews::KeyboardMoved),
    ("NSWindowDidBecomeKeyNotification", DeskNews::KeyboardMoved),
    ("NSApplicationDidBecomeActiveNotification", DeskNews::CameToFront),
    ("NSApplicationDidChangeScreenParametersNotification", DeskNews::DisplaysChanged),
];

impl Desk for MacDesk {
    fn listen(&self, news: Tell) {
        TELL.with(|tell| *tell.borrow_mut() = Some(news));
        answer_for_the_app(&self.app());
        let center = NSNotificationCenter::defaultCenter();
        for (name, news) in NEWS {
            let block = RcBlock::new(move |_: NonNull<NSNotification>| _ = tell(news));
            // SAFETY: without a queue the block runs where the news is sent, and these four are sent on the main thread.
            let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&text(name)), None, None, &block) };
            self.watching.borrow_mut().push(token);
        }
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        let block = RcBlock::new(|_: NonNull<NSNotification>| _ = tell(DeskNews::AppChanged));
        // SAFETY: as above. The workspace sends its news on the main thread.
        let token =
            unsafe { workspace.addObserverForName_object_queue_usingBlock(Some(&text("NSWorkspaceDidActivateApplicationNotification")), None, None, &block) };
        *self.apps.borrow_mut() = Some(token);
        let mask = NSEventMask::KeyDown | NSEventMask::LeftMouseDown | NSEventMask::LeftMouseUp | NSEventMask::RightMouseDown;
        let block = RcBlock::new(|event: NonNull<NSEvent>| {
            // SAFETY: macOS hands over a living event and takes back the same one, or nothing.
            if lets_through(unsafe { event.as_ref() }) { event.as_ptr() } else { std::ptr::null_mut() }
        });
        // SAFETY: the block returns the event it was given, or nothing.
        *self.events.borrow_mut() = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
    }

    fn watch_mouse(&self, on: bool) {
        for monitor in self.mouse.borrow_mut().drain(..) {
            // SAFETY: it came from one of the two calls below and is removed only once.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        if !on {
            return;
        }
        let main = self.main;
        let (mask, dragged) = (NSEventMask::MouseMoved, NSEventMask::LeftMouseDragged);
        // SAFETY: the events live as long as the blocks run, and the second block returns the one it was given.
        let monitors = unsafe {
            [
                NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                    mask | dragged,
                    &RcBlock::new(move |event: NonNull<NSEvent>| mouse_moved(main, event.as_ref())),
                ),
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    mask | dragged,
                    &RcBlock::new(move |event: NonNull<NSEvent>| {
                        mouse_moved(main, event.as_ref());
                        event.as_ptr()
                    }),
                ),
            ]
        };
        self.mouse.borrow_mut().extend(monitors.into_iter().flatten());
    }

    fn mouse(&self) -> Point {
        mouse(self.main)
    }

    fn displays(&self) -> Displays {
        displays(self.main)
    }

    fn work_area(&self, display: u32) -> Option<Rect> {
        work_area(self.main, display)
    }

    fn reduces_motion(&self) -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    fn user_presses(&self) -> u32 {
        let all = crate::input::user_events();
        all.keys.wrapping_add(all.buttons)
    }

    fn is_ready(&self, handle: &dyn HasWindowHandle) -> bool {
        window(handle).is_some()
    }

    fn sink(&self, handle: &dyn HasWindowHandle) {
        if let Some(window) = window(handle) {
            window.setLevel(SUNK);
        }
    }

    fn float(&self, handle: &dyn HasWindowHandle) {
        if let Some(window) = window(handle) {
            lift(&window);
            window.setHasShadow(true);
            window.invalidateShadow();
        }
    }

    fn hover(&self, handle: &dyn HasWindowHandle) {
        if let Some(window) = window(handle) {
            lift(&window);
            window.setHasShadow(false);
            window.setIgnoresMouseEvents(true);
        }
    }

    fn touchable(&self, handle: &dyn HasWindowHandle, on: bool) {
        if let Some(window) = window(handle) {
            window.setIgnoresMouseEvents(!on);
        }
    }

    fn dock(&self) -> Option<Rect> {
        crate::reader::dock()
    }

    fn come_forward(&self, handle: &dyn HasWindowHandle) {
        if let Some(window) = window(handle) {
            self.come_to_front();
            window.makeKeyAndOrderFront(None);
            // macOS may refuse an app that pushes itself forward. The permission to use apps includes this way. On another
            // thread, because Helios would ask itself and has to be able to answer.
            if !self.app().isActive() {
                std::thread::spawn(|| crate::reader::bring_forward(std::process::id()));
            }
        }
    }

    fn has_keyboard(&self, handle: &dyn HasWindowHandle) -> bool {
        window(handle).is_some_and(|window| window.isKeyWindow())
    }

    fn step_back(&self, to: &App) {
        let pid = to.pid.try_into().unwrap_or(-1);
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            #[allow(deprecated)]
            app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
        }
    }

    fn show_in_dock(&self, shown: bool) {
        self.app().setActivationPolicy(if shown { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory });
    }

    fn choose(&self, what: Choice) -> Vec<PathBuf> {
        let panel = NSOpenPanel::openPanel(self.main);
        panel.setAllowsMultipleSelection(what == Choice::Files);
        panel.setCanChooseDirectories(what == Choice::Files);
        if what == Choice::App {
            panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&text("/Applications"))));
        }
        self.come_to_front();
        if panel.runModal() != NSModalResponseOK {
            return vec![];
        }
        panel.URLs().iter().filter_map(|url| url.path()).map(|path| PathBuf::from(path.to_string())).collect()
    }

    fn save_as(&self, name: &str) -> Option<PathBuf> {
        let panel = NSSavePanel::savePanel(self.main);
        panel.setNameFieldStringValue(&text(name));
        panel.setCanCreateDirectories(true);
        self.come_to_front();
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        Some(PathBuf::from(panel.URL()?.path()?.to_string()))
    }

    fn confirm(&self, question: &str, detail: &str, yes: &str) -> bool {
        let alert = NSAlert::new(self.main);
        alert.setMessageText(&text(question));
        alert.setInformativeText(&text(detail));
        alert.addButtonWithTitle(&text(yes));
        alert.addButtonWithTitle(&text("Cancel"));
        self.come_to_front();
        alert.runModal() == NSAlertFirstButtonReturn
    }

    fn describe_app(&self, path: &Path) -> Option<(AppId, String)> {
        let id = NSBundle::bundleWithPath(&text(&path.to_string_lossy()))?.bundleIdentifier()?;
        Some((AppId(id.to_string()), path.file_stem()?.to_string_lossy().into_owned()))
    }

    fn copy(&self, words: &str) {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: a constant of the system.
        board.setString_forType(&text(words), unsafe { NSPasteboardTypeString });
    }

    fn browse(&self, address: &str) {
        if let Some(url) = NSURL::URLWithString(&text(address)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }

    /// Something has to outlive Helios to open it again: a shell that waits for this process to be gone, a minute at most.
    fn restart(&self) -> bool {
        let path = NSBundle::mainBundle().bundlePath().to_string();
        if !path.ends_with(".app") {
            return false;
        }
        const WAIT: &str = "n=0; while kill -0 \"$0\" 2>/dev/null && [ $n -lt 300 ]; do sleep 0.2; n=$((n+1)); done; exec /usr/bin/open \"$1\"";
        let mut shell = std::process::Command::new("/bin/sh");
        // The path is an argument of its own and no part of the command.
        shell.args(["-c", WAIT, &std::process::id().to_string(), &path]).process_group(0);
        shell.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
    }

    fn open_page(&self, page: SystemPage) {
        let place = match page {
            SystemPage::Dictation => "Keyboard-Settings.extension?Dictation",
            SystemPage::Sound => "Sound-Settings.extension?input",
            SystemPage::Voice => "Accessibility-Settings.extension?AX_FEATURE_SPOKENCONTENT",
        };
        self.browse(&format!("x-apple.systempreferences:com.apple.{place}"));
    }

    fn tap(&self, how: helios_platform::Tap) {
        // The public interface knows these three and no others: the strength is theirs, and only how fast they follow each other is ours.
        let pattern = match how {
            helios_platform::Tap::Light => NSHapticFeedbackPattern::Alignment,
            helios_platform::Tap::Middle => NSHapticFeedbackPattern::Generic,
            helios_platform::Tap::Strong => NSHapticFeedbackPattern::LevelChange,
        };
        NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(pattern, NSHapticFeedbackPerformanceTime::Now);
    }
    fn chime(&self) {
        if let Some(sound) = NSSound::soundNamed(&text("Glass")) {
            sound.play();
        }
    }

    fn show_about(&self) {
        self.app().orderFrontStandardAboutPanel(None);
        self.come_to_front();
    }

    fn show_licences(&self) {
        if let Some(folder) = NSBundle::mainBundle().resourcePath() {
            let _ = MacApps.open_file(&Path::new(&folder.to_string()).join("ThirdParty"));
        }
    }

    /// macOS says it in the event with which it launches the app, and that event is at hand only while the launch is finished.
    fn when_launched(&self, then: Box<dyn FnOnce(bool)>) {
        if NSRunningApplication::currentApplication().isFinishedLaunching() {
            return then(false);
        }
        let then = RefCell::new(Some(then));
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            let (Some(then), at_login) = (then.take(), launched_at_login()) else { return };
            // A moment later, because no window may be made while the system still tells of the launch.
            let then = RefCell::new(Some(then));
            let later = RcBlock::new(move || {
                if let Some(then) = then.take() {
                    then(at_login)
                }
            });
            // SAFETY: the main queue runs it on the thread that made it.
            unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&later) };
        });
        let name = text("NSApplicationDidFinishLaunchingNotification");
        // SAFETY: without a queue the block runs where the news is sent, which is the main thread.
        let token = unsafe { NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block) };
        self.watching.borrow_mut().push(token);
    }

    fn opens_at_login(&self) -> bool {
        // SAFETY: a property of the system's own object, a number.
        let status: isize = unsafe { msg_send![&*login_item(), status] };
        status == SMAppServiceStatusEnabled
    }

    fn open_at_login(&self, on: bool) -> Result<()> {
        let item = login_item();
        // SAFETY: both methods take a place for an error and say whether they worked.
        let done: std::result::Result<(), Retained<NSError>> =
            unsafe { if on { msg_send![&*item, registerAndReturnError: _] } else { msg_send![&*item, unregisterAndReturnError: _] } };
        done.map_err(|error| Problem::new(ErrorCode::Unsupported).because(error.code()))
    }
}

/// What the menu bar and the Dock leave free on this display.
fn work_area(main: MainThreadMarker, display: u32) -> Option<Rect> {
    let screen = NSScreen::screens(main).iter().find(|screen| {
        let number = screen.deviceDescription().objectForKey(&text("NSScreenNumber"));
        number.and_then(|n| n.downcast::<NSNumber>().ok()).is_some_and(|n| n.as_u32() == display)
    })?;
    let area = screen.visibleFrame();
    Some(Rect::new(area.origin.x, main_height(main) - area.origin.y - area.size.height, area.size.width, area.size.height))
}
/// The same for the display that holds most of this window, from any thread. Asked on the main one, which has to be running.
pub(crate) fn free_around(window: Rect) -> Option<Rect> {
    let look = move |main: MainThreadMarker| {
        let all = displays(main);
        let display = all.mostly_containing(&window).or_else(|| all.0.iter().find(|display| display.is_main))?.id;
        work_area(main, display)
    };
    if let Some(main) = MainThreadMarker::new() {
        return look(main);
    }
    let (tell, told) = std::sync::mpsc::channel();
    dispatch2::DispatchQueue::main().exec_async(move || {
        let _ = tell.send(MainThreadMarker::new().and_then(look));
    });
    told.recv_timeout(std::time::Duration::from_secs(2)).ok().flatten()
}

const fn code(letters: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*letters)
}

/// Whether the event that launched the app says that it did so at login. `property` is what the event says about itself.
fn is_login_launch(event: u32, property: u32) -> bool {
    event == code(b"oapp") && property == code(b"lgit")
}

fn launched_at_login() -> bool {
    let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else { return false };
    // SAFETY: both only read the event. Its numbers are four letters each, and `prdt` names what it says about itself.
    let (id, property): (u32, u32) = unsafe {
        let property: Option<Retained<AnyObject>> = msg_send![&*event, paramDescriptorForKeyword: code(b"prdt")];
        (msg_send![&*event, eventID], property.map_or(0, |property| msg_send![&*property, enumCodeValue]))
    };
    is_login_launch(id, property)
}

/// Takes Helios off the list of what opens at login, for uninstall.sh. If it is not on it, nothing happens.
pub fn leave_login() {
    let item = login_item();
    // SAFETY: the method takes a place for an error and says whether it worked.
    let _: std::result::Result<(), Retained<NSError>> = unsafe { msg_send![&*item, unregisterAndReturnError: _] };
}

/// This app in the system's list of things that open at login.
fn login_item() -> Retained<AnyObject> {
    // SAFETY: the framework is linked in ffi.rs, and the class method gives an object that is always there.
    unsafe { msg_send![class!(SMAppService), mainAppService] }
}

impl Drop for MacDesk {
    fn drop(&mut self) {
        self.watch_mouse(false);
        TELL.with(|tell| tell.borrow_mut().take());
        for token in self.watching.borrow_mut().drain(..) {
            // SAFETY: the token came from this center.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(token.as_ref()) };
        }
        if let Some(token) = self.apps.borrow_mut().take() {
            // SAFETY: the token came from the center of the workspace.
            unsafe { NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(token.as_ref()) };
        }
        if let Some(monitor) = self.events.borrow_mut().take() {
            // SAFETY: made in `listen` and removed only once.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEventType, CGMouseButton};

    /// Only the event that opens the app, and only with the mark of a start at login.
    /// Words of a model must not lie over a question. Whoever changes one of these heights has to look at the marks again.
    #[test]
    fn marks_lie_under_every_window_that_asks() {
        use objc2_app_kit::{NSFloatingWindowLevel, NSModalPanelWindowLevel};
        let marks = crate::marks::LEVEL;
        // A lifted card or bar, and the alerts and file panels, which macOS puts at this height while they are asked.
        for asks in [LIFTED, NSModalPanelWindowLevel] {
            assert!(marks < asks, "{marks} {asks}");
        }
        // Helios' own windows before they are lifted: `always-on-top` in `app.slint` is this height. The same height, so the
        // marks are not surely under them.
        assert!(marks <= NSFloatingWindowLevel);
        // Not under: a sunk card, like every window of the usual height. Only `hold_back` keeps the marks off it.
        assert!(SUNK < marks, "over the windows of other apps");
    }

    #[test]
    fn a_start_at_login_is_told_from_one_by_hand() {
        assert!(is_login_launch(code(b"oapp"), code(b"lgit")));
        assert!(!is_login_launch(code(b"oapp"), 0), "somebody opened it");
        assert!(!is_login_launch(code(b"rapp"), code(b"lgit")), "opened again while it runs");
        assert!(!launched_at_login(), "a test was not launched by anything");
    }

    /// A press by Helios never arrives in one of its own windows, so it cannot allow itself anything. Nothing is posted here.
    #[test]
    fn a_click_by_helios_presses_none_of_its_buttons() {
        for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp, CGEventType::RightMouseDown] {
            let click = |tag: i64| {
                let event = CGEvent::new_mouse_event(None, kind, CGPoint { x: 5.0, y: 5.0 }, CGMouseButton::Left).expect("an event");
                CGEvent::set_integer_value_field(Some(&event), CGEventField::EventSourceUserData, tag);
                NSEvent::eventWithCGEvent(&event).expect("the same for windows")
            };
            assert!(!lets_through(&click(EVENT_TAG)), "{kind:?} by Helios");
            assert!(lets_through(&click(0)), "{kind:?} by the user");
        }
    }
}
