//! Films through AVFoundation. Every call opens the file anew, so that a reel holds nothing of the system and can be used from
//! any thread. A broken or cut off file gives what can be read, or an error.
use crate::capture::pixels;
use block2::RcBlock;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{
    Films, Picture, Rect, Reel,
    film::{Facts, SOUND_RATE, Sample, Scanned, Small, Stop},
};
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool},
};
use objc2_av_foundation::*;
use objc2_avf_audio::{
    AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey, AVLinearPCMIsFloatKey, AVLinearPCMIsNonInterleaved, AVNumberOfChannelsKey,
    AVSampleRateKey,
};
use objc2_core_foundation::{CFRetained, CFString, CGSize};
use objc2_core_graphics::CGImage;
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeRange};
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};
use std::{
    ops::Range,
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// How long macOS may take to say what is in a file.
const PATIENCE: Duration = Duration::from_secs(20);
/// Ticks a second of the times handed to macOS. The usual frame rates fit into it without a rest.
const TICKS: i32 = 600_000;
/// The long side of the small frames of a scan.
const SMALL: f64 = 128.0;
/// Each part is read from this much earlier to this much later. A reader may move the time of a frame that lies across the
/// edge of what it reads.
const LEAD: f64 = 0.5;
/// A part shorter than this is not worth a reader of its own.
const SHORTEST_PART: f64 = 2.0;
/// So far before the end of a part the last frame may be. More than that is missing.
const SLACK: f64 = 0.25;
/// Frames on their way from the readers to the caller.
const WAITING: usize = 64;

// What a file says about its sizes is not believed without end.
/// Frames of one film: almost 14 hours at 60 a second.
const MOST_FRAMES: usize = 3_000_000;
/// Samples of sound one call hands out: ten minutes.
const MOST_SOUND: usize = 600 * SOUND_RATE as usize;
/// Silence that is filled in where the file has a hole in its sound. A larger one is refused.
const MOST_GAP: usize = 5 * SOUND_RATE as usize;
/// Bytes of sound that come in one piece.
const MOST_PIECE: usize = 16 << 20;
/// Pixels along one side of a film, and of a picture of it.
const MOST_SIDE: u32 = 16_384;
const MOST_PICTURE_SIDE: u32 = 4096;

#[derive(Clone, Copy, Default)]
pub struct MacFilms;

fn unreadable(why: impl std::fmt::Display) -> Problem {
    Problem::new(ErrorCode::FileNotReadable).because(why)
}

/// AVFoundation throws at what it takes for a mistake of the caller, and a throw would end Helios.
fn guarded<R>(work: impl FnOnce() -> Result<R>) -> Result<R> {
    autoreleasepool(|_| objc2::exception::catch(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(unreadable("an exception"))))
}

fn check((signal, token): Stop) -> Result<()> {
    signal.check(token)
}

fn time(seconds: f64) -> CMTime {
    // SAFETY: only makes a number.
    unsafe { CMTime::with_seconds(seconds, TICKS) }
}

/// Zero for a time that is none.
fn seconds(time: CMTime) -> f64 {
    // SAFETY: only reads a number.
    let seconds = unsafe { time.seconds() };
    if seconds.is_finite() { seconds } else { 0.0 }
}

struct Handed(Retained<NSArray<AVAssetTrack>>);
// SAFETY: a list that nobody changes, of tracks that may be asked from any thread.
unsafe impl Send for Handed {}

/// One opening of the file.
struct Open {
    asset: Retained<AVURLAsset>,
    video: Retained<AVAssetTrack>,
    sound: Option<Retained<AVAssetTrack>>,
}

fn tracks(asset: &AVURLAsset, kind: Option<&'static AVMediaType>, stop: Stop) -> Result<Retained<NSArray<AVAssetTrack>>> {
    let kind = kind.ok_or_else(|| unreadable("no such kind"))?;
    let (send, receive) = mpsc::channel();
    let done = RcBlock::new(move |tracks: *mut NSArray<AVAssetTrack>, error: *mut NSError| {
        // SAFETY: macOS hands over a list or nothing, valid for the length of this call, and it is retained here.
        let tracks = unsafe { Retained::retain(tracks) };
        // SAFETY: the same for the error.
        let code = unsafe { error.as_ref() }.map(NSError::code);
        let _ = send.send(tracks.map(Handed).ok_or(code));
    });
    // SAFETY: the block takes what the header says and may run on any thread.
    unsafe { asset.loadTracksWithMediaType_completionHandler(kind, &done) };
    let start = Instant::now();
    loop {
        check(stop)?;
        match receive.recv_timeout(Duration::from_millis(20)) {
            Ok(Ok(tracks)) => return Ok(tracks.0),
            Ok(Err(code)) => return Err(unreadable(code.unwrap_or_default())),
            Err(mpsc::RecvTimeoutError::Timeout) if start.elapsed() < PATIENCE => {}
            Err(_) => return Err(unreadable("no answer")),
        }
    }
}

impl Open {
    fn new(path: &Path, stop: Stop) -> Result<Self> {
        if !path.is_file() {
            return Err(Problem::new(ErrorCode::FileNotFound));
        }
        let path = path.to_str().ok_or_else(|| unreadable("its name"))?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        // A film may name other files and addresses to take its frames from. None of them is followed.
        let none = NSNumber::new_usize(0xFFFF); // AVAssetReferenceRestrictionForbidAll
        // SAFETY: a constant of macOS.
        let options = settings(&[(unsafe { AVURLAssetReferenceRestrictionsKey }, &none)]);
        // SAFETY: a file address, and the option takes a number.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, Some(&options)) };
        // SAFETY: constants of macOS.
        let (video, sound) = unsafe { (AVMediaTypeVideo, AVMediaTypeAudio) };
        let video = tracks(&asset, video, stop)?.firstObject().ok_or_else(|| unreadable("no film in it"))?;
        let sound = tracks(&asset, sound, stop)?.firstObject();
        // The restriction above stops the pictures and not the readers, so such a track is not read at all.
        // SAFETY: only reads.
        if [Some(&video), sound.as_ref()].into_iter().flatten().any(|track| unsafe { !track.isSelfContained() }) {
            return Err(unreadable("it takes its frames or its sound from another file"));
        }
        Ok(Self { asset, video, sound })
    }

    fn facts(&self) -> Result<Facts> {
        // SAFETY: only reads, after the tracks have been loaded.
        let (range, size, turned, fps) =
            unsafe { (self.video.timeRange(), self.video.naturalSize(), self.video.preferredTransform(), self.video.nominalFrameRate()) };
        let length = seconds(range.start) + seconds(range.duration);
        let (mut width, mut height) = (size.width.abs().round() as u32, size.height.abs().round() as u32);
        if turned.b.abs() > 0.5 {
            std::mem::swap(&mut width, &mut height);
        }
        if length <= 0.0 || width == 0 || height == 0 {
            return Err(unreadable("an empty film"));
        }
        if width > MOST_SIDE || height > MOST_SIDE {
            return Err(unreadable("its size"));
        }
        Ok(Facts { seconds: length, fps: f64::from(fps), width, height, has_sound: self.sound.is_some() })
    }

    /// What has to be added to a time in the track to get the time in the film.
    fn shift(&self) -> f64 {
        // SAFETY: only reads.
        let segments = unsafe { self.video.segments() };
        let first = segments.iter().find(|segment| unsafe { !segment.isEmpty() });
        // SAFETY: only reads.
        first.map_or(0.0, |segment| unsafe {
            let mapping = segment.timeMapping();
            seconds(mapping.target.start) - seconds(mapping.source.start)
        })
    }

    /// A reader of one track from `range.start` to `range.end`, already running.
    fn reader(
        &self,
        track: &AVAssetTrack,
        how: &NSDictionary<NSString, AnyObject>,
        range: &Range<f64>,
    ) -> Result<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)> {
        // SAFETY: the output is of this asset's track, added once before reading starts, and the range is made of numbers.
        unsafe {
            let reader = AVAssetReader::initWithAsset_error(AVAssetReader::alloc(), &self.asset).map_err(|error| unreadable(error.code()))?;
            let output = AVAssetReaderTrackOutput::initWithTrack_outputSettings(AVAssetReaderTrackOutput::alloc(), track, Some(how));
            output.setAlwaysCopiesSampleData(false);
            if !reader.canAddOutput(&output) {
                return Err(unreadable("it cannot be read so"));
            }
            reader.addOutput(&output);
            reader.setTimeRange(CMTimeRange { start: time(range.start), duration: time(range.end - range.start) });
            if !reader.startReading() {
                return Err(unreadable(reader.error().map_or(0, |error| error.code())));
            }
            Ok((reader, output))
        }
    }
}

fn settings(pairs: &[(&NSString, &NSNumber)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<&NSString> = pairs.iter().map(|(key, _)| *key).collect();
    let values: Vec<&AnyObject> = pairs.iter().map(|(_, value)| -> &AnyObject { value }).collect();
    NSDictionary::from_slices(&keys, &values)
}

fn key(name: &CFString) -> &NSString {
    // SAFETY: the two are the same thing to macOS.
    unsafe { &*std::ptr::from_ref(name).cast::<NSString>() }
}

/// Frames as two planes, brightness and colour, from 0 to 255, of this size.
fn small_frames((width, height): (usize, usize)) -> Retained<NSDictionary<NSString, AnyObject>> {
    let kind = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
    let (width, height) = (NSNumber::new_usize(width), NSNumber::new_usize(height));
    // SAFETY: constants of macOS.
    let (format, across, down) = unsafe { (key(kCVPixelBufferPixelFormatTypeKey), key(kCVPixelBufferWidthKey), key(kCVPixelBufferHeightKey)) };
    settings(&[(format, &kind), (across, &width), (down, &height)])
}

/// Of the frames as they are stored: a film that its file turns lies on its side here.
fn small_size(stored: CGSize) -> (usize, usize) {
    let (width, height) = (stored.width.abs().max(1.0), stored.height.abs().max(1.0));
    let scale = SMALL / width.max(height);
    let even = |length: f64| ((length * scale / 2.0).round() as usize * 2).max(2);
    (even(width), even(height))
}

/// The rows of one plane without what macOS puts after them.
fn plane(buffer: &CVPixelBuffer, which: usize, bytes: usize, rows: usize) -> Option<Vec<u8>> {
    let start = CVPixelBufferGetBaseAddressOfPlane(buffer, which).cast::<u8>().cast_const();
    let row = CVPixelBufferGetBytesPerRowOfPlane(buffer, which);
    if start.is_null() || row < bytes || CVPixelBufferGetHeightOfPlane(buffer, which) < rows {
        return None;
    }
    let mut all = Vec::with_capacity(bytes * rows);
    for y in 0..rows {
        // SAFETY: the plane has so many rows of `row` bytes, and it is locked while this runs.
        all.extend_from_slice(unsafe { std::slice::from_raw_parts(start.add(y * row), bytes) });
    }
    Some(all)
}

fn small(sample: &CMSampleBuffer, at: f64, (width, height): (usize, usize)) -> Option<Small> {
    // SAFETY: only reads the sample.
    let buffer: CFRetained<CVPixelBuffer> = unsafe { sample.image_buffer() }?;
    // SAFETY: unlocked again below, and nothing of its memory is kept.
    if unsafe { CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let planes = plane(&buffer, 0, width, height).zip(plane(&buffer, 1, width, height / 2));
    // SAFETY: locked above.
    unsafe { CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags::ReadOnly) };
    planes.map(|(luma, colour)| Small { at, width, height, luma, colour })
}

/// What came of reading one part.
struct Read {
    range: Range<f64>,
    frames: usize,
    failed: bool,
    /// The frames end before the part does. A frame that is shown for long does that, and so does a file that is cut off.
    ends_early: bool,
}

/// Reads one part and sends its frames.
fn read_part(path: &Path, part: (usize, Range<f64>), facts: Facts, stop: Stop, send: &mpsc::SyncSender<(usize, Small)>) -> Result<Read> {
    let (number, range) = part;
    guarded(|| {
        let open = Open::new(path, stop)?;
        // SAFETY: only reads.
        let size = small_size(unsafe { open.video.naturalSize() });
        let wide = (range.start - LEAD).max(0.0)..(range.end + LEAD).min(facts.seconds);
        let (reader, output) = open.reader(&open.video, &small_frames(size), &wide)?;
        // The time of the newest sample, also of one outside the part.
        let (mut last, mut frames) = (f64::NEG_INFINITY, 0);
        loop {
            check(stop)?;
            let more = autoreleasepool(|_| {
                // SAFETY: the reader runs, and only this thread takes from it.
                let Some(sample) = (unsafe { output.copyNextSampleBuffer() }) else { return false };
                // SAFETY: only reads.
                let at = seconds(unsafe { sample.presentation_time_stamp() });
                last = last.max(at);
                if at >= range.end {
                    return false;
                }
                // A sample without a picture only marks a place.
                match (at >= range.start).then(|| small(&sample, at, size)).flatten() {
                    Some(frame) => {
                        frames += 1;
                        frames <= MOST_FRAMES && send.send((number, frame)).is_ok()
                    }
                    None => true,
                }
            });
            if !more {
                break;
            }
        }
        // SAFETY: only reads, then nothing else takes from it.
        let failed = unsafe { reader.status() } == AVAssetReaderStatus::Failed;
        unsafe { reader.cancelReading() };
        let ends_early = last < range.end - SLACK.max(2.0 / facts.fps.max(1.0));
        Ok(Read { range: range.clone(), frames, failed, ends_early })
    })
}

/// Puts a piece of sound, four bytes a sample, at its place, which is before the start for one that began earlier. What
/// lies past `most` is left out.
fn put(sound: &mut Vec<f32>, place: i64, bytes: &[u8], most: usize) -> std::result::Result<(), &'static str> {
    let values = bytes.as_chunks::<4>().0;
    let skip = usize::try_from(place.saturating_neg()).unwrap_or(0).min(values.len());
    let place = usize::try_from(place).unwrap_or(0).min(most);
    let values = &values[skip..];
    let end = most.min(place.saturating_add(values.len()));
    if end <= place {
        return Ok(());
    }
    if place > sound.len() + MOST_GAP {
        return Err("a hole in its sound");
    }
    if end > sound.len() {
        sound.try_reserve(end - sound.len()).map_err(|_| "no room for its sound")?;
        sound.resize(end, 0.0);
    }
    for (into, four) in sound[place..end].iter_mut().zip(values) {
        *into = f32::from_le_bytes(*four);
    }
    Ok(())
}

struct MacReel {
    path: PathBuf,
    facts: Facts,
}

impl Films for MacFilms {
    fn open(&self, path: &Path, stop: Stop) -> Result<Box<dyn Reel>> {
        check(stop)?;
        let facts = guarded(|| Open::new(path, stop)?.facts())?;
        Ok(Box::new(MacReel { path: path.to_owned(), facts }))
    }
}

impl MacReel {
    /// Whether every part has all the frames the file lists for it.
    fn is_complete(&self, parts: &[Read], stop: Stop) -> Result<bool> {
        if parts.iter().any(|part| part.failed) {
            return Ok(false);
        }
        if parts.iter().all(|part| !part.ends_early) {
            return Ok(true);
        }
        let index = self.index(stop)?;
        let listed = |part: &Read| index.iter().filter(|sample| part.range.contains(&sample.at)).count();
        Ok(parts.iter().all(|part| !part.ends_early || part.frames >= listed(part)))
    }
}

/// The part of `range` that lies in the film.
fn within(range: Range<f64>, facts: Facts) -> Range<f64> {
    range.start.max(0.0)..range.end.min(facts.seconds)
}

impl Reel for MacReel {
    fn facts(&self) -> Facts {
        self.facts
    }

    fn index(&self, stop: Stop) -> Result<Vec<Sample>> {
        guarded(|| {
            let open = Open::new(&self.path, stop)?;
            // SAFETY: only reads.
            let cursor = unsafe { open.video.canProvideSampleCursors().then(|| open.video.makeSampleCursorAtFirstSampleInDecodeOrder()) };
            let cursor = cursor.flatten().ok_or_else(|| unreadable("no list of frames"))?;
            let shift = open.shift();
            let mut all = vec![];
            loop {
                if all.len() % 1024 == 0 {
                    check(stop)?;
                }
                // SAFETY: the cursor stands on a sample, and only this thread moves it.
                let (at, place, sync, stepped) = autoreleasepool(|_| unsafe {
                    let now = (cursor.presentationTimeStamp(), cursor.currentSampleStorageRange(), cursor.currentSampleSyncInfo());
                    (now.0, now.1, now.2, cursor.stepInDecodeOrderByCount(1) == 1)
                });
                if all.len() >= MOST_FRAMES || all.try_reserve(1).is_err() {
                    return Err(unreadable("too many frames"));
                }
                all.push(Sample { at: seconds(at) + shift, bytes: place.length.max(0) as u64, is_whole: sync.sampleIsFullSync != Bool::NO });
                if !stepped {
                    return Ok(all);
                }
            }
        })
    }

    fn scan(&self, range: Range<f64>, most_threads: usize, stop: Stop, each: &mut dyn FnMut(usize, Small)) -> Result<Scanned> {
        check(stop)?;
        let range = within(range, self.facts);
        let length = range.end - range.start;
        if length.is_nan() || length <= 0.0 {
            return Ok(Scanned { frames: 0, is_whole: true });
        }
        let parts = ((length / SHORTEST_PART) as usize).clamp(1, most_threads.max(1));
        let edge = |part: usize| if part == parts { range.end } else { range.start + length * part as f64 / parts as f64 };
        let (mut frames, mut outcomes) = (0, vec![]);
        thread::scope(|scope| {
            let (send, receive) = mpsc::sync_channel(WAITING);
            let readers: Vec<_> = (0..parts)
                .map(|part| {
                    let (send, range) = (send.clone(), edge(part)..edge(part + 1));
                    scope.spawn(move || read_part(&self.path, (part, range), self.facts, stop, &send))
                })
                .collect();
            drop(send);
            for (part, frame) in receive {
                // After a stop the readers end by themselves, and what is under way is let go.
                if check(stop).is_ok() && frames < MOST_FRAMES as u64 {
                    frames += 1;
                    each(part, frame);
                }
            }
            outcomes = readers.into_iter().map(|reader| reader.join().unwrap_or_else(|_| Err(unreadable("a reader broke")))).collect();
        });
        check(stop)?;
        if frames >= MOST_FRAMES as u64 {
            return Err(unreadable("too many frames"));
        }
        let mut read = vec![];
        let mut problem = None;
        for outcome in outcomes {
            match outcome {
                Ok(part) => read.push(part),
                Err(why) => problem = Some(why),
            }
        }
        let is_whole = problem.is_none() && self.is_complete(&read, stop)?;
        match problem {
            Some(problem) if frames == 0 => Err(problem),
            _ if frames == 0 && !is_whole => Err(unreadable("nothing in it can be read")),
            _ => Ok(Scanned { frames, is_whole }),
        }
    }

    fn picture_at(&self, at: f64, width: u32, stop: Stop) -> Result<Picture> {
        check(stop)?;
        let facts = self.facts;
        guarded(|| {
            let open = Open::new(&self.path, stop)?;
            let last = facts.seconds - 0.5 / facts.fps.max(1.0);
            // A hair later, so that a rounded time does not show the frame before.
            let at = (at.max(0.0) + 1e-5).min(last.max(0.0));
            // Neither side larger than a picture may be.
            let shape = f64::from(facts.width) / f64::from(facts.height);
            let widest = (f64::from(MOST_PICTURE_SIDE) * shape).min(f64::from(MOST_PICTURE_SIDE)) as u32;
            let width = width.min(facts.width).min(widest).max(2);
            let height = (f64::from(width) / shape).ceil() + 1.0;
            // SAFETY: the generator is used by this thread alone.
            let (image, shown) = unsafe {
                let generator = AVAssetImageGenerator::initWithAsset(AVAssetImageGenerator::alloc(), &open.asset);
                generator.setAppliesPreferredTrackTransform(true);
                generator.setRequestedTimeToleranceBefore(objc2_core_media::kCMTimeZero);
                generator.setRequestedTimeToleranceAfter(objc2_core_media::kCMTimeZero);
                generator.setMaximumSize(CGSize::new(f64::from(width), height));
                let mut shown = objc2_core_media::kCMTimeZero;
                #[allow(deprecated)] // The other way hands the picture to a block on another thread.
                let image = generator.copyCGImageAtTime_actualTime_error(time(at), &raw mut shown);
                (image.map_err(|error| unreadable(error.code()))?, seconds(shown))
            };
            // Where a file is cut off, an older frame may come instead. A frame that is shown for long is old too.
            if at - shown > 1.0 && self.index(stop)?.iter().any(|sample| sample.at > shown + 1e-3 && sample.at <= at) {
                return Err(unreadable("that part is missing"));
            }
            let side = MOST_PICTURE_SIDE as usize + 2;
            if CGImage::width(Some(&image)) > side || CGImage::height(Some(&image)) > side {
                return Err(unreadable("its size"));
            }
            let mut picture = pixels(&image, Rect::default()).map_err(|problem| unreadable(problem.detail))?;
            picture.captured = Rect::new(0.0, 0.0, f64::from(picture.width), f64::from(picture.height));
            Ok(picture)
        })
    }

    fn sound(&self, range: Range<f64>, stop: Stop) -> Result<Option<Vec<f32>>> {
        check(stop)?;
        let mut range = within(range, self.facts);
        range.end = range.end.min(range.start + MOST_SOUND as f64 / f64::from(SOUND_RATE));
        guarded(|| {
            let open = Open::new(&self.path, stop)?;
            let Some(track) = &open.sound else { return Ok(None) };
            if (range.end - range.start).is_nan() || range.end <= range.start {
                return Ok(Some(vec![]));
            }
            // SAFETY: constants of macOS.
            let keys = unsafe {
                [
                    AVFormatIDKey,
                    AVSampleRateKey,
                    AVNumberOfChannelsKey,
                    AVLinearPCMBitDepthKey,
                    AVLinearPCMIsFloatKey,
                    AVLinearPCMIsBigEndianKey,
                    AVLinearPCMIsNonInterleaved,
                ]
            };
            let values = [u32::from_be_bytes(*b"lpcm"), SOUND_RATE, 1, 32, 1, 0, 0].map(NSNumber::new_u32);
            let pairs: Vec<_> = keys.iter().zip(&values).filter_map(|(key, value)| Some(((*key)?, &**value))).collect();
            let (reader, output) = open.reader(track, &settings(&pairs), &range)?;
            let most = (((range.end - range.start) * f64::from(SOUND_RATE)).round() as usize).min(MOST_SOUND);
            let mut sound: Vec<f32> = vec![];
            let mut refused = None;
            loop {
                check(stop)?;
                let more = autoreleasepool(|_| {
                    // SAFETY: the reader runs, and only this thread takes from it.
                    let Some(sample) = (unsafe { output.copyNextSampleBuffer() }) else { return false };
                    // SAFETY: only reads.
                    let (at, data) = unsafe { (seconds(sample.presentation_time_stamp()), sample.data_buffer()) };
                    let Some(data) = data else { return true };
                    // SAFETY: only reads.
                    let length = unsafe { data.data_length() };
                    let mut bytes: Vec<u8> = vec![];
                    if length > MOST_PIECE || bytes.try_reserve_exact(length).is_err() {
                        refused = Some("a piece of its sound is too large");
                        return false;
                    }
                    bytes.resize(length, 0);
                    let Some(into) = std::ptr::NonNull::new(bytes.as_mut_ptr().cast()) else { return false };
                    // SAFETY: there is room for all of it.
                    if bytes.is_empty() || unsafe { data.copy_data_bytes(0, bytes.len(), into) } != 0 {
                        return true;
                    }
                    let place = ((at - range.start) * f64::from(SOUND_RATE)).round() as i64;
                    refused = put(&mut sound, place, &bytes, most).err();
                    refused.is_none() && sound.len() < most
                });
                if !more {
                    break;
                }
            }
            // SAFETY: only reads, then nothing else takes from it.
            let failed = unsafe { reader.status() } == AVAssetReaderStatus::Failed;
            unsafe { reader.cancelReading() };
            match refused {
                Some(why) => Err(unreadable(why)),
                None if failed && sound.is_empty() => Err(unreadable("the sound cannot be read")),
                None => Ok(Some(sound)),
            }
        })
    }
}

/// Three moments of a film side by side: one alone may be a title or the dark between two shots.
pub(crate) fn moments(file: &std::path::Path) -> Option<Picture> {
    const WIDE: u32 = 480;
    let signal = helios_core::StopSignal::default();
    let stop = (&signal, signal.token());
    let reel = MacFilms.open(file, stop).ok()?;
    let seconds = reel.facts().seconds;
    let all: Vec<Picture> = [0.2, 0.5, 0.8].iter().filter_map(|part| reel.picture_at(seconds * part, WIDE, stop).ok()).collect();
    let (width, height) = (all.first()?.width, all.first()?.height);
    let all: Vec<_> = all.into_iter().filter(|one| one.width == width && one.height == height).collect();
    let row = width as usize * 4;
    let rgba = (0..height as usize).flat_map(|line| all.iter().flat_map(move |one| one.rgba[line * row..(line + 1) * row].iter().copied())).collect();
    let wide = width * u32::try_from(all.len()).ok()?;
    Some(Picture { rgba, width: wide, height, captured: Rect::new(0.0, 0.0, f64::from(wide), f64::from(height)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ones(count: usize) -> Vec<u8> {
        1.0f32.to_le_bytes().repeat(count)
    }

    #[test]
    fn sound_is_put_at_its_place() {
        let mut sound = vec![];
        put(&mut sound, -2, &ones(3), 10).unwrap();
        assert_eq!(sound, [1.0], "what came before the start is left out");
        put(&mut sound, 3, &ones(2), 10).unwrap();
        assert_eq!(sound, [1.0, 0.0, 0.0, 1.0, 1.0]);
        put(&mut sound, 8, &ones(9), 10).unwrap();
        assert_eq!(sound.len(), 10, "never more than asked for");
        put(&mut sound, i64::MAX, &ones(1), 10).unwrap();
        put(&mut sound, i64::MIN, &ones(1), 10).unwrap();
        assert_eq!(sound.len(), 10);
    }

    #[test]
    fn a_large_hole_is_refused_and_not_filled() {
        let mut sound = vec![];
        assert!(put(&mut sound, MOST_GAP as i64 + 1, &ones(1), MOST_SOUND).is_err());
        assert!(sound.is_empty());
        assert!(put(&mut sound, MOST_GAP as i64, &ones(1), MOST_SOUND).is_ok());
    }
}
