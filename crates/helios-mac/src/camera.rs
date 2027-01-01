//! The camera, from AVFoundation. Nothing of it is touched until the user switches it on. Only the newest frame is kept, in the
//! memory macOS has put it in, and it is copied only when somebody wants to look at it. Nothing here writes a picture to disk or
//! into a log.
use crate::{capture::jpeg, feed::Frame, ffi::*};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use helios_core::{ErrorCode, Problem, Rect, Result};
use helios_platform::{Answer, CAMERA_PIXELS, Camera, CameraDevice, Picture, camera::pick, feed::Newest, picture::shrunk};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject},
};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureSession, AVCaptureSessionPreset640x480, AVCaptureSessionPreset1280x720,
    AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaType, AVMediaTypeVideo,
};
use objc2_core_foundation::{CFRetained, CFType};
use objc2_foundation::{NSDictionary, NSNumber, NSObject, NSString};
use std::{
    panic::AssertUnwindSafe,
    ptr::NonNull,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// A camera sends many frames a second. One that is older than this shows nothing of the present.
const FRESH: Duration = Duration::from_secs(1);

#[derive(Clone)]
struct Kept {
    frame: Frame,
    at: Instant,
}

/// Where the frames of one session go.
struct Told {
    newest: Newest<Kept>,
    run: u64,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "HeliosCameraFrames"]
    #[ivars = Told]
    struct Frames;

    // SAFETY: nothing is asked.
    unsafe impl NSObjectProtocol for Frames {}
    // SAFETY: its only method stands below, because its form in these bindings needs one crate more.
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Frames {}

    impl Frames {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn has_come(&self, _output: *const AnyObject, sample: Ref, _connection: *const AnyObject) {
            if !sample.is_null() {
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
        let Told { newest, run } = self.ivars();
        let at = Instant::now();
        // SAFETY: as promised above.
        let Some(image) = NonNull::new(unsafe { CMSampleBufferGetImageBuffer(sample) }.cast_mut()) else { return };
        // SAFETY: a valid image. It belongs to the sample, so it is held here for longer.
        let (width, height, buffer) =
            unsafe { (CVPixelBufferGetWidth(image.as_ptr()), CVPixelBufferGetHeight(image.as_ptr()), CFRetained::retain(image.cast::<CFType>())) };
        // Not a part of the screen: only its own size.
        let seen = Rect::new(0.0, 0.0, width as f64, height as f64);
        newest.frame(*run, Kept { frame: Frame { buffer, seen }, at }, at);
    }
}

/// A session that runs.
struct Running {
    run: u64,
    session: Retained<AVCaptureSession>,
    device: Retained<AVCaptureDevice>,
    /// The output does not own it.
    _frames: Retained<Frames>,
}
// SAFETY: a session and a device belong to no thread. The session is made, started and stopped on one queue, one after the
// other; from elsewhere only the device is asked whether it is still connected.
unsafe impl Send for Running {}

type Slot = Arc<Mutex<Option<Running>>>;

fn locked(slot: &Slot) -> MutexGuard<'_, Option<Running>> {
    slot.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Takes the one that runs out of the slot and ends it. Nothing is locked while macOS stops it.
fn end(slot: &Slot) {
    let old = locked(slot).take();
    if let Some(old) = old {
        // SAFETY: a session that was started on this queue.
        let _ = objc2::exception::catch(AssertUnwindSafe(|| unsafe { old.session.stopRunning() }));
    }
}

fn video() -> Option<&'static AVMediaType> {
    // SAFETY: a name that lives as long as the program.
    unsafe { AVMediaTypeVideo }
}

/// Whether the user has allowed the camera. Only looks.
pub(crate) fn may_see() -> bool {
    // SAFETY: a question about one of the two kinds it takes.
    video().is_some_and(|kind| unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) } == AVAuthorizationStatus::Authorized)
}

/// What the user has answered. Only looks.
pub(crate) fn answer() -> Answer {
    // SAFETY: a question about one of the two kinds it takes.
    match video().map(|kind| unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) }) {
        Some(AVAuthorizationStatus::Authorized) => Answer::Yes,
        Some(AVAuthorizationStatus::NotDetermined) => Answer::NotAsked,
        _ => Answer::No,
    }
}

/// macOS shows its question only if it has not been answered yet.
pub(crate) fn ask(then: Box<dyn FnOnce(bool) + Send>) {
    let Some(kind) = video() else { return then(false) };
    let then = Mutex::new(Some(then));
    let answer = RcBlock::new(move |yes: Bool| {
        let then = then.lock().unwrap_or_else(|broken| broken.into_inner()).take();
        if let Some(then) = then {
            then(yes.as_bool());
        }
    });
    // SAFETY: the block holds everything it needs and may run on any thread.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(kind, &answer) };
}

/// The system's default first. Looking at them switches none on.
fn cameras() -> Vec<(CameraDevice, Retained<AVCaptureDevice>)> {
    let Some(kind) = video() else { return vec![] };
    // SAFETY: only looks.
    let (first, all) = unsafe {
        #[allow(deprecated)] // the newer way names kinds of cameras, and one that is not named would be missing
        (AVCaptureDevice::defaultDeviceWithMediaType(kind), AVCaptureDevice::devicesWithMediaType(kind))
    };
    let mut found: Vec<(CameraDevice, Retained<AVCaptureDevice>)> = vec![];
    for device in first.into_iter().chain(all.to_vec()) {
        // SAFETY: valid devices, only read.
        let (id, name) = unsafe { (device.uniqueID().to_string(), device.localizedName().to_string()) };
        if !found.iter().any(|(known, _)| known.id == id) {
            found.push((CameraDevice { id, name }, device));
        }
    }
    found
}

/// The format of the frames, as `Frame` reads them.
fn settings() -> Retained<NSDictionary<NSString, AnyObject>> {
    // SAFETY: a name that lives as long as the program, and the same thing as an NSString.
    let key = unsafe { &*kCVPixelBufferPixelFormatTypeKey.cast::<NSString>() };
    let format: Retained<AnyObject> = NSNumber::new_u32(kCVPixelFormatType_32BGRA).into();
    NSDictionary::from_retained_objects(&[key], &[format])
}

/// Everything a session is made of. It does not run yet.
fn build(newest: &Newest<Kept>, run: u64, wanted: Option<&str>) -> Option<Running> {
    let found = cameras();
    let listed: Vec<CameraDevice> = found.iter().map(|(listed, _)| listed.clone()).collect();
    let id = &pick(&listed, wanted)?.id;
    let device = found.into_iter().find(|(listed, _)| &listed.id == id)?.1;
    let frames = Frames::new(Told { newest: newest.clone(), run });
    let queue = DispatchQueue::new("helios.camera.frames", None);
    // SAFETY: valid objects of the kinds the headers name, each added only if the session says it takes it. The permission has
    // been looked at, so macOS asks nothing here.
    unsafe {
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).ok()?;
        let session = AVCaptureSession::new();
        let output = AVCaptureVideoDataOutput::new();
        output.setVideoSettings(Some(&settings()));
        output.setAlwaysDiscardsLateVideoFrames(true);
        output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*frames)), Some(&queue));
        session.beginConfiguration();
        let fits = session.canAddInput(&input) && {
            session.addInput(&input);
            session.canAddOutput(&output)
        };
        if fits {
            session.addOutput(&output);
            // A larger picture would be copied many times a second for nothing.
            if let Some(preset) = [AVCaptureSessionPreset1280x720, AVCaptureSessionPreset640x480].into_iter().find(|one| session.canSetSessionPreset(one)) {
                session.setSessionPreset(preset);
            }
        }
        session.commitConfiguration();
        fits.then_some(Running { run, session, device, _frames: frames })
    }
}

/// On the queue of the camera. A stop that has come meanwhile wins.
fn begin(newest: &Newest<Kept>, slot: &Slot, run: u64, wanted: Option<&str>) {
    end(slot);
    if !newest.is_on(run) {
        return;
    }
    let started = autoreleasepool(|_| {
        objc2::exception::catch(AssertUnwindSafe(|| {
            let new = build(newest, run, wanted).filter(|_| newest.is_on(run))?;
            // SAFETY: a configured session. This returns when it runs.
            unsafe { new.session.startRunning() };
            Some(new)
        }))
    });
    match started {
        Ok(Some(new)) => {
            *locked(slot) = Some(new);
            if !newest.is_on(run) {
                end(slot);
            }
        }
        _ => newest.ended(run, Problem::new(ErrorCode::NoCamera)),
    }
}

/// See `Camera`. Making it switches nothing on.
pub struct MacCamera {
    newest: Newest<Kept>,
    running: Slot,
    /// Starting and stopping take their time, so they happen here, one after the other.
    queue: DispatchRetained<DispatchQueue>,
}

impl Default for MacCamera {
    fn default() -> Self {
        Self { newest: Newest::default(), running: Slot::default(), queue: DispatchQueue::new("helios.camera", None) }
    }
}

impl MacCamera {
    /// Without the permission nothing of macOS is touched that takes pictures: it would ask the user.
    fn start_if(&self, is_allowed: bool, wanted: Option<&str>) -> Result<()> {
        if !is_allowed {
            return Err(Problem::new(ErrorCode::CameraNotAllowed));
        }
        let run = self.newest.begin();
        let (newest, slot, wanted) = (self.newest.clone(), self.running.clone(), wanted.map(str::to_owned));
        self.queue.exec_async(move || begin(&newest, &slot, run, wanted.as_deref()));
        Ok(())
    }
}

impl Camera for MacCamera {
    fn devices(&self) -> Vec<CameraDevice> {
        autoreleasepool(|_| cameras().into_iter().map(|(listed, _)| listed).collect())
    }
    fn ask(&self, then: Box<dyn FnOnce(bool) + Send>) {
        ask(then);
    }
    fn start(&self, device: Option<&str>) -> Result<()> {
        self.start_if(may_see(), device)
    }
    fn newest(&self) -> Option<Picture> {
        let now = Instant::now();
        // Without waiting: this is called while the window is drawn.
        let kept = self.newest.newest(now.checked_sub(FRESH).unwrap_or(now), Duration::ZERO, Kept::clone).ok()?;
        if kept.at.elapsed() > FRESH {
            return None;
        }
        kept.frame.picture().ok().map(|picture| shrunk(picture, CAMERA_PIXELS))
    }
    fn jpeg(&self, picture: &Picture) -> Result<Vec<u8>> {
        autoreleasepool(|_| jpeg(picture))
    }
    fn stop(&self) {
        self.newest.stop();
        let slot = self.running.clone();
        self.queue.exec_async(move || end(&slot));
    }
    fn is_on(&self) -> bool {
        // SAFETY: a valid device, only asked.
        let gone = locked(&self.running).as_ref().filter(|running| !unsafe { running.device.isConnected() }).map(|running| running.run);
        if let Some(run) = gone {
            self.newest.ended(run, Problem::new(ErrorCode::NoCamera));
        }
        self.newest.is_running()
    }
    fn wait_until_off(&self) {
        self.queue.exec_sync(|| {});
    }
}

impl Drop for MacCamera {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    //! None of these switches a camera on or asks for it. The frames are invented.
    use super::*;
    use crate::feed::tests::{buffer, raw, sample};

    fn send(frames: &Frames, blue: u8) {
        let made = sample(&buffer(blue, kCVPixelFormatType_32BGRA), None);
        let none = std::ptr::null::<AnyObject>();
        // SAFETY: the method above, which looks at neither of the two others.
        let () = unsafe { msg_send![frames, captureOutput: none, didOutputSampleBuffer: raw(&made), fromConnection: none] };
    }
    fn blue(camera: &MacCamera) -> Option<u8> {
        camera.newest().map(|picture| picture.rgba[2])
    }

    #[test]
    fn a_frame_becomes_a_picture_and_nothing_is_kept_after_a_stop() {
        let camera = MacCamera::default();
        let run = camera.newest.begin();
        let frames = Frames::new(Told { newest: camera.newest.clone(), run });
        assert_eq!(blue(&camera), None, "none has come yet");
        send(&frames, 1);
        send(&frames, 2);
        let picture = camera.newest().unwrap();
        assert_eq!((picture.width, picture.height, picture.rgba[2]), (5, 3, 2), "the newest");
        assert!(camera.is_on());
        camera.stop();
        assert_eq!((blue(&camera), camera.is_on()), (None, false));
        send(&frames, 3);
        assert_eq!(blue(&camera), None, "what comes too late is not kept");
        let next = camera.newest.begin();
        send(&frames, 4);
        assert_eq!(blue(&camera), None, "nor does it count for the next time");
        assert!(camera.newest.is_on(next));
        camera.wait_until_off();
    }

    #[test]
    fn a_frame_from_long_ago_shows_nothing() {
        let camera = MacCamera::default();
        let run = camera.newest.begin();
        let then = Instant::now().checked_sub(FRESH * 2).unwrap();
        let frame = Frame { buffer: buffer(1, kCVPixelFormatType_32BGRA), seen: Rect::new(0.0, 0.0, 5.0, 3.0) };
        camera.newest.frame(run, Kept { frame, at: then }, then);
        assert_eq!(blue(&camera), None);
    }

    /// Without a session macOS says nothing back, so what it is told is looked at, and that it takes it without a throw.
    #[test]
    fn asks_for_frames_that_can_be_read() {
        // SAFETY: a name that lives as long as the program, and the same thing as an NSString.
        let key = unsafe { &*kCVPixelBufferPixelFormatTypeKey.cast::<NSString>() };
        let format = settings().objectForKey(key).and_then(|value| value.downcast::<NSNumber>().ok()).map(|number| number.unsignedIntValue());
        assert_eq!(format, Some(kCVPixelFormatType_32BGRA));
        // SAFETY: an output on its own, with no session and no device.
        unsafe { AVCaptureVideoDataOutput::new().setVideoSettings(Some(&settings())) };
    }

    #[test]
    fn starts_nothing_without_the_permission() {
        let camera = MacCamera::default();
        assert_eq!(camera.start_if(false, None).unwrap_err().code, ErrorCode::CameraNotAllowed);
        camera.wait_until_off();
        assert!(locked(&camera.running).is_none() && !camera.is_on() && camera.newest().is_none());
    }

    /// Switches the real camera on for a moment, so it is only run by hand, by the owner of the computer.
    #[test]
    #[ignore = "switches on the real camera"]
    fn the_real_camera_sends_frames_and_stops() {
        let camera = MacCamera::default();
        camera.start(None).unwrap();
        let start = Instant::now();
        while camera.newest().is_none() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(camera.newest().is_some(), "no frame");
        let stopped = Instant::now();
        camera.stop();
        camera.wait_until_off();
        assert!(!camera.is_on() && camera.newest().is_none());
        println!("off after {} ms", stopped.elapsed().as_millis());
    }
}
