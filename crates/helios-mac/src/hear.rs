//! The sound one app plays, from ScreenCaptureKit. It stays in memory, at most the last minute of it (see `Heard`). Nothing here
//! writes it to disk or into a log. macOS shows its own sign that the screen and its sound are taken.
use crate::{
    capture::{Content, private_windows, unsupported},
    feed::{end, why},
    ffi::*,
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{
    App, Clip, Hearing, Hears,
    hear::{Heard, RATE, mono},
};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSError, NSObject};
use objc2_screen_capture_kit::{SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

/// How long macOS may take to begin. Usually it is a tenth of a second.
const PATIENCE: Duration = Duration::from_secs(3);
/// Bytes. macOS sends some hundredths of a second at a time, so a piece this large is no sound of its.
const LARGEST_PIECE: usize = 4 << 20;

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "HeliosSound"]
    #[ivars = Heard]
    struct Ear;

    // SAFETY: nothing is asked.
    unsafe impl NSObjectProtocol for Ear {}
    // SAFETY: its only method stands below, because its form in these bindings needs one crate more.
    unsafe impl SCStreamOutput for Ear {}

    // SAFETY: the form the header names.
    unsafe impl SCStreamDelegate for Ear {
        #[unsafe(method(stream:didStopWithError:))]
        fn has_ended(&self, _stream: &SCStream, error: &NSError) {
            self.ivars().end(why(error.code()));
        }
    }

    impl Ear {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn has_come(&self, _stream: *const SCStream, sample: Ref, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Audio && !sample.is_null() {
                // SAFETY: macOS gives a valid sample for the time of this call.
                unsafe { self.take(sample) };
            }
        }
    }
);

impl Ear {
    fn new(heard: Heard) -> Retained<Self> {
        let this = Self::alloc().set_ivars(heard);
        // SAFETY: the beginning of every NSObject.
        unsafe { msg_send![super(this), init] }
    }

    /// # Safety
    /// `sample` is a valid sample buffer.
    unsafe fn take(&self, sample: Ref) {
        // SAFETY: as promised above. What these give belongs to the sample and lives as long as it.
        let (format, data) = unsafe {
            let description = CMSampleBufferGetFormatDescription(sample);
            let format = (!description.is_null()).then(|| CMAudioFormatDescriptionGetStreamBasicDescription(description));
            (format.and_then(|format| format.as_ref().copied()), CMSampleBufferGetDataBuffer(sample))
        };
        let Some(format) = format else { return };
        // Only the one kind macOS sends. Anything else read as this would be noise.
        let is_float = format.id == kAudioFormatLinearPCM && format.bits == 32 && format.flags & kAudioFormatFlagIsFloat != 0;
        if !is_float || format.flags & kAudioFormatFlagIsBigEndian != 0 || data.is_null() {
            return;
        }
        // SAFETY: a valid block, as it belongs to the sample.
        let length = unsafe { CMBlockBufferGetDataLength(data) };
        if length == 0 || length > LARGEST_PIECE {
            return;
        }
        let mut bytes = vec![0u8; length];
        // SAFETY: there is room for exactly as many bytes as are copied.
        if unsafe { CMBlockBufferCopyDataBytes(data, 0, length, bytes.as_mut_ptr().cast()) } != 0 {
            return;
        }
        let samples = mono(&bytes, format.channels as usize, format.flags & kAudioFormatFlagIsNonInterleaved != 0);
        self.ivars().push(format.rate as u32, &samples);
    }
}

/// Sound and as good as no picture: a stream makes pictures whether somebody takes them or not.
fn how() -> Retained<SCStreamConfiguration> {
    let pause = CMTime { value: 1, timescale: 1, flags: 1, epoch: 0 };
    // SAFETY: a plain object, and plain numbers as the header wants them.
    unsafe {
        let how = SCStreamConfiguration::new();
        how.setCapturesAudio(true);
        how.setExcludesCurrentProcessAudio(true);
        how.setSampleRate(RATE as isize);
        how.setChannelCount(1);
        how.setWidth(2);
        how.setHeight(2);
        how.setShowsCursor(false);
        let () = msg_send![&how, setMinimumFrameInterval: pause];
        how
    }
}

/// A stream that listens. Dropping it ends it.
struct Listens {
    stream: Retained<SCStream>,
    _ear: Retained<Ear>,
    heard: Heard,
    pid: i32,
}
// SAFETY: a stream belongs to no thread; macOS itself calls it from its own. It is only started and stopped here.
unsafe impl Send for Listens {}

impl Hearing for Listens {
    fn heard(&self) -> Result<Clip> {
        // A window that asks not to be captured may have come up since.
        if private_windows(Some(self.pid)).is_none_or(|windows| !windows.is_empty()) {
            self.heard.end(Problem::about(ErrorCode::BlockedByRule, "a window that asks not to be captured"));
        }
        self.heard.clip()
    }
}

impl Drop for Listens {
    fn drop(&mut self) {
        self.heard.stop();
        end(&self.stream);
    }
}

/// See `Hears`. Starts nothing until somebody wants to listen.
#[derive(Default)]
pub struct MacHears;

impl Hears for MacHears {
    fn listen(&self, app: &App) -> Result<Box<dyn Hearing>> {
        // SAFETY: only looks, shows nothing.
        listen_if(unsafe { CGPreflightScreenCaptureAccess() }, app)
    }
}

/// Without the permission nothing of macOS is touched that takes pictures or sound: it would ask the user.
fn listen_if(is_allowed: bool, app: &App) -> Result<Box<dyn Hearing>> {
    if !is_allowed {
        return Err(Problem::new(ErrorCode::ScreenNotAllowed));
    }
    let pid = i32::try_from(app.pid).map_err(|_| Problem::about(ErrorCode::AppNotFound, &app.name))?;
    autoreleasepool(|_| {
        // SAFETY: connects to the window server, see `capture`.
        unsafe { CGMainDisplayID() };
        let filter = Content::now()?.sound_of(app)?;
        let heard = Heard::default();
        let ear = Ear::new(heard.clone());
        let queue = DispatchQueue::new("helios.sound", None);
        // SAFETY: valid objects of the kinds the header names. The stream holds neither of the two, so `Listens` does.
        let stream = unsafe {
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &how(), Some(ProtocolObject::from_ref(&*ear)));
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*ear), SCStreamOutputType::Audio, Some(&queue))
                .map_err(|error| unsupported(error.code()))?;
            stream
        };
        start(&stream, &ear, &heard)?;
        Ok(Box::new(Listens { stream, _ear: ear, heard, pid }) as Box<dyn Hearing>)
    })
}

fn start(stream: &Retained<SCStream>, ear: &Retained<Ear>, heard: &Heard) -> Result<()> {
    let (tell, told) = mpsc::channel();
    let (wanted, held) = (heard.clone(), (stream.clone(), ear.clone()));
    let begun = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: null or valid during this call.
        let code = unsafe { error.as_ref() }.map(NSError::code);
        // Told first and looked at afterwards: so either it is ended here, or whoever has given up finds the message.
        let _ = tell.send(code);
        if code.is_none() && !wanted.is_on() {
            end(&held.0);
        }
    });
    // SAFETY: the block holds everything it needs.
    unsafe { stream.startCaptureWithCompletionHandler(Some(&begun)) };
    let begin = Instant::now();
    loop {
        match told.recv_timeout(Duration::from_millis(20)) {
            Ok(None) => return Ok(()),
            Ok(Some(code)) => return Err(why(code)),
            Err(_) if begin.elapsed() > PATIENCE => {
                heard.stop();
                if let Ok(None) = told.try_recv() {
                    end(stream);
                }
                return Err(unsupported("no answer"));
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::AppId;
    use objc2_core_foundation::{CFRetained, CFType};
    use std::{ffi::c_void, ptr::NonNull};

    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        fn CMBlockBufferCreateWithMemoryBlock(
            allocator: Ref,
            memory: *mut c_void,
            length: usize,
            block_allocator: Ref,
            source: Ref,
            offset: usize,
            data_length: usize,
            flags: u32,
            block: *mut Ref,
        ) -> i32;
        fn CMBlockBufferReplaceDataBytes(source: *const c_void, block: Ref, offset: usize, length: usize) -> i32;
        fn CMAudioFormatDescriptionCreate(
            allocator: Ref,
            format: *const AudioFormat,
            layout_size: usize,
            layout: Ref,
            cookie_size: usize,
            cookie: Ref,
            extensions: Ref,
            description: *mut Ref,
        ) -> i32;
        fn CMSampleBufferCreateReady(
            allocator: Ref,
            data: Ref,
            description: Ref,
            samples: isize,
            timings: isize,
            timing: *const [CMTime; 3],
            sizes: isize,
            size: *const usize,
            sample: *mut Ref,
        ) -> i32;
    }

    fn own(value: Ref) -> CFRetained<CFType> {
        // SAFETY: in these tests always something that was just made and belongs to us.
        unsafe { CFRetained::from_raw(NonNull::new(value.cast_mut().cast()).unwrap()) }
    }
    fn raw(value: &CFRetained<CFType>) -> Ref {
        CFRetained::as_ptr(value).as_ptr().cast()
    }

    /// Invented sound, packed the way macOS sends it.
    fn sample(values: &[f32], channels: u32, flags: u32, bits: u32) -> CFRetained<CFType> {
        let bytes: Vec<u8> = values.iter().flat_map(|one| one.to_le_bytes()).collect();
        let per_frame = if flags & kAudioFormatFlagIsNonInterleaved != 0 { 4 } else { 4 * channels };
        let format = AudioFormat {
            rate: 16_000.0,
            id: kAudioFormatLinearPCM,
            flags,
            bytes_per_packet: per_frame,
            frames_per_packet: 1,
            bytes_per_frame: per_frame,
            channels,
            bits,
            reserved: 0,
        };
        let now = CMTime { value: 0, timescale: 16_000, flags: 1, epoch: 0 };
        let (mut block, mut description, mut made) = (std::ptr::null(), std::ptr::null(), std::ptr::null());
        let null = std::ptr::null();
        // SAFETY: a new block with its own memory of this length, then filled, then described as the headers say.
        unsafe {
            let flag_memory_now = 1;
            assert_eq!(
                CMBlockBufferCreateWithMemoryBlock(null, std::ptr::null_mut(), bytes.len(), null, null, 0, bytes.len(), flag_memory_now, &raw mut block),
                0
            );
            let block = own(block);
            assert_eq!(CMBlockBufferReplaceDataBytes(bytes.as_ptr().cast(), raw(&block), 0, bytes.len()), 0);
            assert_eq!(CMAudioFormatDescriptionCreate(null, &format, 0, null, 0, null, null, &raw mut description), 0);
            let description = own(description);
            let frames = (values.len() / channels as usize) as isize;
            let timing = [CMTime { value: 1, ..now }, now, now];
            let status = CMSampleBufferCreateReady(null, raw(&block), raw(&description), frames, 1, &timing, 0, std::ptr::null(), &raw mut made);
            assert_eq!(status, 0);
        }
        own(made)
    }

    #[test]
    fn takes_what_macos_sends_and_nothing_else() {
        let heard = Heard::default();
        let ear = Ear::new(heard.clone());
        let send = |sample: &CFRetained<CFType>, kind: SCStreamOutputType| {
            // SAFETY: the method above, which does not look at the stream.
            let () = unsafe { msg_send![&*ear, stream: std::ptr::null::<SCStream>(), didOutputSampleBuffer: raw(sample), ofType: kind] };
        };
        let float = kAudioFormatFlagIsFloat;
        send(&sample(&[0.5, -0.5], 1, float, 32), SCStreamOutputType::Audio);
        send(&sample(&[1.0, 0.5, 0.0, 0.5], 2, float | kAudioFormatFlagIsNonInterleaved, 32), SCStreamOutputType::Audio);
        send(&sample(&[0.9, 0.9], 1, float, 32), SCStreamOutputType::Screen);
        send(&sample(&[0.9, 0.9], 1, 0, 32), SCStreamOutputType::Audio);
        let clip = heard.clip().unwrap();
        assert_eq!((clip.rate, clip.samples), (16_000, vec![0.5, -0.5, 0.5, 0.5]));
        heard.stop();
        send(&sample(&[0.5, -0.5], 1, float, 32), SCStreamOutputType::Audio);
        assert!(heard.clip().is_err(), "nothing after a stop");
    }

    #[test]
    fn asks_macos_for_sound_that_is_not_its_own() {
        let how = how();
        // SAFETY: a plain object, and it is only read.
        unsafe {
            assert_eq!((how.capturesAudio(), how.excludesCurrentProcessAudio(), how.sampleRate(), how.channelCount()), (true, true, 16_000, 1));
        }
    }

    #[test]
    fn begins_nothing_without_the_permission() {
        let app = App { pid: 1, id: AppId("a".into()), name: "A".into() };
        assert_eq!(listen_if(false, &app).err().map(|problem| problem.code), Some(ErrorCode::ScreenNotAllowed));
    }

    /// Not part of the usual run: it makes a sound and needs the permission for the program it runs in (a terminal). macOS lists
    /// only apps with a window, so it listens to that app, to which the sound of `afplay` belongs.
    /// `cargo test -p helios-mac --lib -- --ignored --nocapture hears_a_sound`
    #[test]
    #[ignore = "makes a sound"]
    fn hears_a_sound_that_is_played() {
        use std::process::Command;
        let file = std::env::temp_dir().join(format!("helios-hear-{}.aiff", std::process::id()));
        assert!(Command::new("say").arg("-o").arg(&file).arg("One two three four five six seven.").status().unwrap().success());
        let parent = |pid: u32| {
            let told = Command::new("ps").args(["-o", "ppid=", "-p", &pid.to_string()]).output().unwrap();
            String::from_utf8_lossy(&told.stdout).trim().parse::<u32>().ok().filter(|parent| *parent > 1)
        };
        let heard = std::iter::successors(parent(std::process::id()), |pid| parent(*pid))
            .find_map(|pid| MacHears.listen(&App { pid, id: AppId(String::new()), name: "the terminal".into() }).ok());
        let played = heard.as_ref().map(|_| Command::new("afplay").arg(&file).status());
        std::thread::sleep(Duration::from_millis(300));
        let clip = heard.map(|hearing| hearing.heard());
        std::fs::remove_file(&file).unwrap();
        let clip = clip.expect("an app above this test that may be listened to").unwrap();
        assert!(played.unwrap().unwrap().success());
        let loudest = clip.samples.iter().fold(0.0f32, |most, sample| most.max(sample.abs()));
        println!("{} Hz, {:?}, loudest {loudest}", clip.rate, clip.lasts());
        assert!(clip.lasts() > Duration::from_secs(1) && loudest > 0.01);
    }
}
