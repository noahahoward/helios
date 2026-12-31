//! The running picture of one window, from ScreenCaptureKit. macOS sends a frame when something in the window has changed. The
//! newest one stays in the memory macOS has put it in, and is copied only when somebody wants to look at it. Nothing here writes
//! a picture to disk or into a log.
//!
//! Every window, and every place of it, gets a stream of its own. So a frame always belongs to the part of the screen its stream
//! was made for, whatever moves meanwhile.
use crate::{
    capture::{Content, LeftOut, Sight, has_new, jpeg, private_windows, unsupported},
    ffi::*,
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use helios_core::{ErrorCode, Problem, Rect, Result};
use helios_platform::{
    App, Feed, Picture, Shot, WindowRef,
    feed::{FRAME_PIXELS, FRAMES_A_SECOND, Hides, Newest},
};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_core_foundation::{CFRetained, CFType};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSObject, NSString};
use objc2_screen_capture_kit::{
    SCFrameStatus, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamErrorCode, SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType,
};
use std::{
    ptr::NonNull,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How long macOS may take to begin, and how long the first frame may take. Usually both together take a tenth of a second. The
/// very first time macOS may ask the user, and nobody waits for that.
const PATIENCE: Duration = Duration::from_secs(3);
const FIRST_FRAME: Duration = Duration::from_secs(1);
/// Frames macOS may have in memory at the same time: the newest one, which stays here, one that is being read or handed over, and
/// one that is being drawn. With `FRAME_PIXELS` these are 12 MB.
const FRAMES: isize = 3;

/// The memory of one frame. macOS writes nothing more into it as long as somebody holds it.
#[derive(Clone)]
pub(crate) struct Frame {
    pub(crate) buffer: CFRetained<CFType>,
    pub(crate) seen: Rect,
}
// SAFETY: the counting of owners works from any thread, and the content is only read.
unsafe impl Send for Frame {}

impl Frame {
    /// Red, green, blue and 255, row by row. In memory macOS may put something behind every row.
    pub(crate) fn picture(&self) -> Result<Picture> {
        let buffer: Ref = CFRetained::as_ptr(&self.buffer).as_ptr().cast();
        // SAFETY: a valid buffer. Between locking and unlocking its memory has `row` bytes for each of its `height` rows.
        unsafe {
            let (width, height, row) = (CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer), CVPixelBufferGetBytesPerRow(buffer));
            if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_32BGRA || row < width * 4 || width * height == 0 {
                return Err(unsupported("another kind of frame"));
            }
            if CVPixelBufferLockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly) != 0 {
                return Err(unsupported("a frame that cannot be read"));
            }
            let start = CVPixelBufferGetBaseAddress(buffer);
            let mut rgba = Vec::with_capacity(if start.is_null() { 0 } else { width * height * 4 });
            if !start.is_null() {
                for line in std::slice::from_raw_parts(start, row * height).chunks_exact(row) {
                    rgba.extend(line[..width * 4].as_chunks::<4>().0.iter().flat_map(|[blue, green, red, _]| [*red, *green, *blue, 255]));
                }
            }
            CVPixelBufferUnlockBaseAddress(buffer, kCVPixelBufferLock_ReadOnly);
            if rgba.is_empty() {
                return Err(unsupported("an empty frame"));
            }
            Ok(Picture { rgba, width: width as u32, height: height as u32, captured: self.seen })
        }
    }
}

/// How often macOS has sent a frame, and how often it has said that nothing has changed.
#[derive(Default)]
struct Count {
    frames: AtomicU32,
    same: AtomicU32,
}

/// What a stream tells, and to whom.
struct Told {
    newest: Newest<Frame>,
    run: u64,
    seen: Rect,
    count: Arc<Count>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "HeliosFrames"]
    #[ivars = Told]
    struct Frames;

    // SAFETY: nothing is asked.
    unsafe impl NSObjectProtocol for Frames {}
    // SAFETY: its only method stands below, because its form in these bindings needs one crate more.
    unsafe impl SCStreamOutput for Frames {}

    // SAFETY: the form the header names.
    unsafe impl SCStreamDelegate for Frames {
        #[unsafe(method(stream:didStopWithError:))]
        fn has_ended(&self, _stream: &SCStream, error: &NSError) {
            self.ivars().newest.ended(self.ivars().run, why(error.code()));
        }
    }

    impl Frames {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn has_come(&self, _stream: *const SCStream, sample: Ref, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Screen && !sample.is_null() {
                // SAFETY: macOS gives a valid sample for the time of this call.
                unsafe { self.take(sample) };
            }
        }
    }
);

impl Frames {
    fn new(told: Told) -> Retained<Self> {
        let this = Self::alloc().set_ivars(told);
        // SAFETY: the beginning of every NSObject.
        unsafe { msg_send![super(this), init] }
    }

    /// # Safety
    /// `sample` is a valid sample buffer.
    unsafe fn take(&self, sample: Ref) {
        let Told { newest, run, seen, count } = self.ivars();
        let now = Instant::now();
        // SAFETY: as promised above. The image belongs to the sample, so it is held here for longer.
        let (status, buffer) = unsafe { (status(sample), NonNull::new(CMSampleBufferGetImageBuffer(sample).cast_mut().cast::<CFType>())) };
        match (status, buffer) {
            (Some(SCFrameStatus::Complete | SCFrameStatus::Started), Some(buffer)) => {
                count.frames.fetch_add(1, Relaxed);
                // SAFETY: a valid image, see above.
                newest.frame(*run, Frame { buffer: unsafe { CFRetained::retain(buffer) }, seen: *seen }, now);
            }
            (Some(SCFrameStatus::Idle), _) => {
                count.same.fetch_add(1, Relaxed);
                newest.same(*run, now);
            }
            (Some(SCFrameStatus::Blank | SCFrameStatus::Suspended), _) => newest.nothing(*run),
            (Some(SCFrameStatus::Stopped), _) => newest.ended(*run, unsupported("stopped")),
            _ => {}
        }
    }
}

/// # Safety
/// `sample` is a valid sample buffer.
unsafe fn status(sample: Ref) -> Option<SCFrameStatus> {
    // SAFETY: a list with one dictionary, whose keys are strings, as the headers name them. It lives as long as the sample.
    let list = unsafe { CMSampleBufferGetSampleAttachmentsArray(sample, 0).cast::<NSArray<NSDictionary<NSString, NSObject>>>().as_ref() }?;
    // SAFETY: a name that lives as long as the program.
    let status = list.firstObject()?.objectForKey(unsafe { SCStreamFrameInfoStatus })?;
    status.downcast::<NSNumber>().ok().map(|number| SCFrameStatus(number.integerValue()))
}

/// The user can end the pictures at any time, in the menu bar or in the settings. Then they do not come back by themselves.
pub(crate) fn why(code: isize) -> Problem {
    let by_user = [SCStreamErrorCode::UserDeclined, SCStreamErrorCode::UserStopped];
    if by_user.iter().any(|one| one.0 == code) { Problem::new(ErrorCode::ScreenNotAllowed).because(code) } else { unsupported(code) }
}

/// A stream that runs. Dropping it ends it.
struct Running {
    stream: Retained<SCStream>,
    _frames: Retained<Frames>,
}
// SAFETY: a stream belongs to no thread; macOS itself calls it from its own. It is only started and stopped here.
unsafe impl Send for Running {}

pub(crate) fn end(stream: &Retained<SCStream>) {
    let held = stream.clone();
    // It has to live until macOS has ended it. An error means that it has ended already.
    let ended = RcBlock::new(move |_: *mut NSError| _ = &held);
    // SAFETY: a valid stream, and a block that only holds it.
    unsafe { stream.stopCaptureWithCompletionHandler(Some(&ended)) };
}
impl Drop for Running {
    fn drop(&mut self) {
        end(&self.stream);
    }
}

/// A display that is shown, and what is left out of it.
#[derive(Clone)]
struct Screen {
    display: Rect,
    left_out: LeftOut,
    hides: Hides,
}

/// What a stream is made of.
type Make<'a> = dyn Fn(&Content) -> Result<Sight> + 'a;

/// See `Feed`. Starts nothing until somebody wants to watch.
#[derive(Default)]
pub struct MacFeed {
    newest: Newest<Frame>,
    running: Mutex<Option<Running>>,
    /// Set while the whole of a display is shown.
    screen: Mutex<Option<Screen>>,
    /// Set while one window is shown: its app, and which of the app's windows asked not to be captured when it began.
    private: Mutex<Option<(i32, Vec<u32>)>>,
    count: Arc<Count>,
}

impl MacFeed {
    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Frames that have come since the beginning, and how often macOS said that nothing has changed.
    pub fn counted(&self) -> (u32, u32) {
        (self.count.frames.load(Relaxed), self.count.same.load(Relaxed))
    }

    fn screen(&self) -> MutexGuard<'_, Option<Screen>> {
        self.screen.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn private(&self) -> MutexGuard<'_, Option<(i32, Vec<u32>)>> {
        self.private.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// An app that may not be seen has come up since the pictures began. Then they end at once.
    fn is_stale(&self) -> bool {
        let screen = self.screen().clone();
        let private = self.private().clone();
        // If nobody can say which windows there are, one of them may be new.
        let has_new_private = |(pid, known): (i32, Vec<u32>)| private_windows(Some(pid)).is_none_or(|now| now.iter().any(|window| !known.contains(window)));
        let is_stale = screen.is_some_and(|screen| has_new(&screen.left_out, &screen.hides)) || private.is_some_and(has_new_private);
        if is_stale {
            self.stop();
        }
        is_stale
    }

    /// Without the permission nothing of macOS is touched that takes pictures: it would ask the user.
    fn watch_if(&self, is_allowed: bool, make: &Make, pace: u32) -> Result<()> {
        self.stop();
        if !is_allowed {
            return Err(Problem::new(ErrorCode::ScreenNotAllowed));
        }
        let run = self.newest.begin_at(pace);
        let started = autoreleasepool(|_| self.start(run, make, pace));
        // Taken together with the look whether it is still wanted, so that a stop finds it here or it never gets here.
        let mut running = self.running();
        match started {
            Ok(new) if self.newest.is_on(run) => {
                *running = Some(new);
                Ok(())
            }
            Ok(new) => {
                drop(running);
                drop(new);
                Err(Problem::new(ErrorCode::TargetGone).because("stopped meanwhile"))
            }
            Err(problem) => {
                drop(running);
                if self.newest.is_on(run) {
                    self.newest.stop();
                }
                Err(problem)
            }
        }
    }

    fn start(&self, run: u64, make: &Make, pace: u32) -> Result<Running> {
        // SAFETY: connects to the window server, see `capture`.
        unsafe { CGMainDisplayID() };
        let Sight { filter, how, seen } = make(&Content::now()?)?;
        many(&how, pace);
        let frames = Frames::new(Told { newest: self.newest.clone(), run, seen, count: self.count.clone() });
        let queue = DispatchQueue::new("helios.frames", None);
        // SAFETY: valid objects of the kinds the header names. The stream holds neither of the two, so `Running` does.
        let stream = unsafe {
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &how, Some(ProtocolObject::from_ref(&*frames)));
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*frames), SCStreamOutputType::Screen, Some(&queue))
                .map_err(|error| unsupported(error.code()))?;
            stream
        };
        let (tell, told) = mpsc::channel();
        let (newest, held) = (self.newest.clone(), (stream.clone(), frames.clone()));
        let begun = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: null or valid during this call.
            let code = unsafe { error.as_ref() }.map(NSError::code);
            // Too late: the user has answered macOS' question long after the task, or has stopped it.
            // Told first and looked at afterwards: so either it is ended here, or whoever has given up finds the message.
            let _ = tell.send(code);
            if code.is_none() && !newest.is_on(run) {
                end(&held.0);
            }
        });
        // SAFETY: the block holds everything it needs.
        unsafe { stream.startCaptureWithCompletionHandler(Some(&begun)) };
        let start = Instant::now();
        loop {
            match told.recv_timeout(Duration::from_millis(20)) {
                Ok(None) => return Ok(Running { stream, _frames: frames }),
                Ok(Some(code)) => return Err(why(code)),
                Err(_) if !self.newest.is_on(run) => return Err(Problem::new(ErrorCode::TargetGone).because("stopped meanwhile")),
                Err(_) if start.elapsed() > PATIENCE => {
                    self.newest.stop();
                    if let Ok(None) = told.try_recv() {
                        end(&stream);
                    }
                    return Err(unsupported("no answer"));
                }
                Err(_) => {}
            }
        }
    }
}

/// What a stream needs beyond a single picture.
fn many(how: &SCStreamConfiguration, pace: u32) {
    let pause = CMTime { value: 1, timescale: pace as i32, flags: 1, epoch: 0 };
    // SAFETY: plain numbers as the header wants them.
    unsafe {
        let () = msg_send![how, setMinimumFrameInterval: pause];
        how.setPixelFormat(kCVPixelFormatType_32BGRA);
        how.setQueueDepth(FRAMES);
        how.setCapturesAudio(false);
    }
}

impl Feed for MacFeed {
    fn watch(&self, app: &App, window: &WindowRef) -> Result<()> {
        self.watch_fast(app, window, FRAMES_A_SECOND)
    }
    fn watch_fast(&self, app: &App, window: &WindowRef, pace: u32) -> Result<()> {
        // SAFETY: only looks, shows nothing.
        let make = |content: &Content| Sight::of(content, &Shot::Window(app.clone(), window.clone()), FRAME_PIXELS);
        let is_allowed = unsafe { CGPreflightScreenCaptureAccess() };
        // Before the pictures begin, so that whatever changes meanwhile counts as new.
        let pid = i32::try_from(app.pid).map_err(|_| Problem::about(ErrorCode::AppNotFound, &app.name))?;
        let known = private_windows(Some(pid)).ok_or_else(|| unsupported("nobody can say which windows there are"))?;
        self.watch_if(is_allowed, &make, pace)?;
        *self.private() = Some((pid, known));
        Ok(())
    }
    fn watch_screen(&self, display: Rect, hides: Hides) -> Result<()> {
        let is_shown = self.screen().as_ref().is_some_and(|screen| screen.display == display);
        // The system or the user may have ended it meanwhile.
        let is_running = self.running().is_some() && self.newest.is_running();
        if is_shown && is_running && !self.is_stale() {
            return Ok(());
        }
        let left_out = Mutex::new(LeftOut::default());
        let make = |content: &Content| {
            let (sight, out) = Sight::screen(content, display, &hides, FRAME_PIXELS)?;
            *left_out.lock().unwrap_or_else(|broken| broken.into_inner()) = out;
            Ok(sight)
        };
        // SAFETY: only looks, shows nothing.
        self.watch_if(unsafe { CGPreflightScreenCaptureAccess() }, &make, FRAMES_A_SECOND)?;
        let left_out = left_out.into_inner().unwrap_or_else(|broken| broken.into_inner());
        *self.screen() = Some(Screen { display, left_out, hides });
        Ok(())
    }
    fn newest(&self, since: Instant) -> Result<Picture> {
        // Looked at before and after: a window may come up while the frame is waited for.
        let stale = || Problem::new(ErrorCode::TargetGone).because("an app has come up that has to be left out");
        if self.is_stale() {
            return Err(stale());
        }
        let picture = self.newest.newest(since, FIRST_FRAME, Frame::picture)??;
        if self.is_stale() { Err(stale()) } else { Ok(picture) }
    }
    fn read_text(&self, picture: &Picture) -> Result<Vec<(String, f32, helios_core::Rect)>> {
        helios_platform::Capture::read_text(&crate::capture::MacCapture, picture)
    }
    fn jpeg(&self, picture: &Picture) -> Result<Vec<u8>> {
        autoreleasepool(|_| jpeg(picture))
    }
    fn stop(&self) {
        self.screen().take();
        self.private().take();
        self.newest.stop();
        let old = self.running().take();
        drop(old);
    }
}

impl Drop for MacFeed {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use helios_platform::AppId;
    use objc2_foundation::NSMutableDictionary;

    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        fn CMVideoFormatDescriptionCreateForImageBuffer(allocator: Ref, image: Ref, description: *mut Ref) -> i32;
        fn CMSampleBufferCreateReadyWithImageBuffer(allocator: Ref, image: Ref, description: Ref, timing: *const [CMTime; 3], sample: *mut Ref) -> i32;
    }
    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        fn CVPixelBufferCreate(allocator: Ref, width: usize, height: usize, format: u32, attributes: Ref, buffer: *mut Ref) -> i32;
    }

    const SEEN: Rect = Rect { x: -500.0, y: 20.0, width: 50.0, height: 30.0 };

    fn own(value: Ref) -> CFRetained<CFType> {
        // SAFETY: in these tests always something that was just made and belongs to us.
        unsafe { CFRetained::from_raw(NonNull::new(value.cast_mut().cast()).unwrap()) }
    }
    pub(crate) fn raw(value: &CFRetained<CFType>) -> Ref {
        CFRetained::as_ptr(value).as_ptr().cast()
    }

    /// Five pixels wide, so that every row has something behind it. Each pixel says where it is.
    pub(crate) fn buffer(blue: u8, format: u32) -> CFRetained<CFType> {
        let mut made = std::ptr::null();
        // SAFETY: writes only inside the memory of the new buffer, while it is locked.
        unsafe {
            assert_eq!(CVPixelBufferCreate(std::ptr::null(), 5, 3, format, std::ptr::null(), &raw mut made), 0);
            assert_eq!(CVPixelBufferLockBaseAddress(made, 0), 0);
            let (start, row) = (CVPixelBufferGetBaseAddress(made), CVPixelBufferGetBytesPerRow(made));
            assert!(row > 5 * 4, "macOS puts something behind every row: {row}");
            std::slice::from_raw_parts_mut(start, row * 3).fill(99);
            for (x, y) in (0..3).flat_map(|y| (0..5).map(move |x| (x, y))) {
                std::slice::from_raw_parts_mut(start.add(y * row + x * 4), 4).copy_from_slice(&[blue, y as u8, x as u8, 0]);
            }
            CVPixelBufferUnlockBaseAddress(made, 0);
        }
        own(made)
    }

    /// As macOS sends it.
    pub(crate) fn sample(image: &CFRetained<CFType>, status: Option<SCFrameStatus>) -> CFRetained<CFType> {
        let (mut description, mut made) = (std::ptr::null(), std::ptr::null());
        let now = CMTime { value: 0, timescale: 1, flags: 1, epoch: 0 };
        // SAFETY: valid objects, and lists that can be changed, as the header says.
        unsafe {
            assert_eq!(CMVideoFormatDescriptionCreateForImageBuffer(std::ptr::null(), raw(image), &raw mut description), 0);
            let description = own(description);
            assert_eq!(CMSampleBufferCreateReadyWithImageBuffer(std::ptr::null(), raw(image), raw(&description), &[now; 3], &raw mut made), 0);
            if let Some(status) = status {
                let list = &*CMSampleBufferGetSampleAttachmentsArray(made, 1).cast::<NSArray<NSMutableDictionary<NSString, NSObject>>>();
                let () = msg_send![&*list.firstObject().unwrap(), setObject: &*NSNumber::new_isize(status.0), forKey: SCStreamFrameInfoStatus];
            }
        }
        own(made)
    }

    struct Bench {
        feed: MacFeed,
        frames: Retained<Frames>,
    }
    impl Bench {
        fn new() -> Self {
            let feed = MacFeed::default();
            let run = feed.newest.begin();
            let frames = Frames::new(Told { newest: feed.newest.clone(), run, seen: SEEN, count: feed.count.clone() });
            Self { feed, frames }
        }
        /// The way macOS calls it.
        fn send(&self, sample: &CFRetained<CFType>, kind: SCStreamOutputType) {
            // SAFETY: the method above, which does not look at the stream.
            let () = unsafe { msg_send![&*self.frames, stream: std::ptr::null::<SCStream>(), didOutputSampleBuffer: raw(sample), ofType: kind] };
        }
        fn blue(&self) -> std::result::Result<u8, ErrorCode> {
            self.feed.newest.newest(Instant::now(), Duration::from_millis(300), |frame| frame.picture().unwrap().rgba[2]).map_err(|problem| problem.code)
        }
    }

    #[test]
    fn a_frame_becomes_a_picture() {
        let picture = Frame { buffer: buffer(7, kCVPixelFormatType_32BGRA), seen: SEEN }.picture().unwrap();
        assert_eq!((picture.width, picture.height, picture.captured), (5, 3, SEEN));
        let wanted: Vec<u8> = (0..3).flat_map(|y| (0..5).flat_map(move |x| [x, y, 7, 255])).collect();
        assert_eq!(picture.rgba, wanted, "red, green, blue, and nothing of what stands behind the rows");
        let other = Frame { buffer: buffer(7, 32), seen: SEEN };
        assert!(other.picture().is_err(), "alpha first: another order of colours would be a wrong picture");
    }

    #[test]
    fn takes_what_macos_sends() {
        let b = Bench::new();
        let send = |blue, status| b.send(&sample(&buffer(blue, kCVPixelFormatType_32BGRA), status), SCStreamOutputType::Screen);
        send(1, Some(SCFrameStatus::Started));
        assert_eq!(b.blue(), Ok(1));
        send(2, Some(SCFrameStatus::Complete));
        send(3, Some(SCFrameStatus::Idle));
        send(4, None);
        b.send(&sample(&buffer(5, kCVPixelFormatType_32BGRA), Some(SCFrameStatus::Complete)), SCStreamOutputType::Audio);
        assert_eq!((b.blue(), b.feed.counted()), (Ok(2), (2, 1)), "only a frame that is said to be one");
        send(6, Some(SCFrameStatus::Blank));
        assert_eq!(b.blue(), Err(ErrorCode::Unsupported), "the display is dark");
        send(7, Some(SCFrameStatus::Complete));
        assert_eq!(b.blue(), Ok(7));
        b.feed.stop();
        send(8, Some(SCFrameStatus::Complete));
        assert_eq!(b.blue(), Err(ErrorCode::TargetGone), "nothing after a stop");
    }

    #[test]
    fn knows_who_has_ended_it() {
        for (code, wanted) in [
            (SCStreamErrorCode::UserStopped, ErrorCode::ScreenNotAllowed),
            (SCStreamErrorCode::UserDeclined, ErrorCode::ScreenNotAllowed),
            (SCStreamErrorCode::SystemStoppedStream, ErrorCode::Unsupported),
        ] {
            let b = Bench::new();
            let error = NSError::new(code.0, &NSString::from_str("made up"));
            // SAFETY: as above.
            let () = unsafe { msg_send![&*b.frames, stream: std::ptr::null::<SCStream>(), didStopWithError: &*error] };
            assert_eq!(b.blue(), Err(wanted), "{code:?}");
        }
    }

    #[test]
    fn asks_macos_for_few_and_small_frames() {
        // SAFETY: a plain object, and it is only read.
        unsafe {
            let how = SCStreamConfiguration::new();
            many(&how, FRAMES_A_SECOND);
            let pause: CMTime = msg_send![&how, minimumFrameInterval];
            assert_eq!((pause.value, pause.timescale), (1, 10));
            assert_eq!((how.pixelFormat(), how.queueDepth(), how.capturesAudio()), (kCVPixelFormatType_32BGRA, 3, false));
        }
    }

    #[test]
    fn begins_nothing_without_the_permission() {
        let feed = MacFeed::default();
        let app = App { pid: 1, id: AppId("a".into()), name: "A".into() };
        let window = WindowRef { number: 0, title: "A".into(), frame: SEEN, is_dialog: false };
        let make = |content: &Content| Sight::of(content, &Shot::Window(app.clone(), window.clone()), FRAME_PIXELS);
        assert_eq!(feed.watch_if(false, &make, FRAMES_A_SECOND).unwrap_err().code, ErrorCode::ScreenNotAllowed);
        assert!(feed.running().is_none() && feed.newest(Instant::now()).is_err());
    }

    /// Not part of the usual run: how long the work on one frame takes, with an invented one. See the numbers in the report of the
    /// change. `cargo test --release -p helios-mac --lib -- --ignored --nocapture one_frame`
    #[test]
    #[ignore = "measures"]
    fn what_one_frame_costs() {
        let mut made = std::ptr::null();
        // SAFETY: as above.
        unsafe { assert_eq!(CVPixelBufferCreate(std::ptr::null(), 1280, 800, kCVPixelFormatType_32BGRA, std::ptr::null(), &raw mut made), 0) };
        let frame = Frame { buffer: own(made), seen: SEEN };
        let time = |work: &dyn Fn()| {
            let mut times: Vec<_> = (0..21).map(|_| (Instant::now(), work()).0.elapsed().as_micros()).collect();
            times.sort_unstable();
            times[10]
        };
        // Something that is hard to pack.
        let mut picture = frame.picture().unwrap();
        picture.rgba.iter_mut().enumerate().for_each(|(at, byte)| *byte = (at * at / 7 % 251) as u8);
        println!("copy {} us, JPEG {} us", time(&|| _ = frame.picture().unwrap()), time(&|| _ = jpeg(&picture).unwrap()));
    }
}
