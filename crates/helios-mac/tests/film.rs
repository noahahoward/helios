//! The film tools against real films: one of three seconds that the test makes itself, and, on request, any film of this Mac.
#![cfg(target_os = "macos")]

use helios_core::StopSignal;
use helios_mac::{MacFilms, jpeg};
use helios_platform::{
    Films, Picture, Reel,
    film::{Colour, Look, Scanned, Stop, Watch, best_frame, candidates, fills, onsets, sheets},
};
use objc2::{AnyThread, runtime::AnyObject};
use objc2_av_foundation::*;
use objc2_core_media::CMTime;
use objc2_core_video::*;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    ptr::NonNull,
    thread,
    time::{Duration, Instant},
};

const WIDE: usize = 320;
const HIGH: usize = 180;
const FRAMES: usize = 90;
const RED: usize = 47;

/// H.264, 30 frames a second: grey with a square that moves, and one frame all red.
fn make(path: &Path) {
    // SAFETY: the writer and what belongs to it are used by this thread alone, and each buffer is written within its bounds
    // while it is locked.
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().unwrap()));
        let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&url, AVFileTypeMPEG4.unwrap()).unwrap();
        let (width, height) = (NSNumber::new_usize(WIDE), NSNumber::new_usize(HIGH));
        let keys = [AVVideoCodecKey.unwrap(), AVVideoWidthKey.unwrap(), AVVideoHeightKey.unwrap()];
        let values: [&AnyObject; 3] = [AVVideoCodecTypeH264.unwrap(), &width, &height];
        let how = NSDictionary::from_slices(&keys, &values);
        let input = AVAssetWriterInput::initWithMediaType_outputSettings(AVAssetWriterInput::alloc(), AVMediaTypeVideo.unwrap(), Some(&how));
        let adaptor = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(&input, None);
        writer.addInput(&input);
        assert!(writer.startWriting());
        writer.startSessionAtSourceTime(CMTime::new(0, 30));
        for frame in 0..FRAMES {
            let mut buffer = std::ptr::null_mut();
            assert_eq!(CVPixelBufferCreate(None, WIDE, HIGH, kCVPixelFormatType_32BGRA, None, NonNull::new(&mut buffer).unwrap()), 0);
            let buffer = objc2_core_foundation::CFRetained::from_raw(NonNull::new(buffer).unwrap());
            CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
            let start = CVPixelBufferGetBaseAddress(&buffer).cast::<u8>();
            let row = CVPixelBufferGetBytesPerRow(&buffer);
            for y in 0..HIGH {
                for x in 0..WIDE {
                    let square = (60..120).contains(&y) && (frame * 3..frame * 3 + 40).contains(&x);
                    let grey = if square { 220 } else { 90 };
                    let pixel = if frame == RED { [0, 0, 255, 255] } else { [grey, grey, grey, 255] };
                    start.add(y * row + x * 4).copy_from_nonoverlapping(pixel.as_ptr(), 4);
                }
            }
            CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
            while !input.isReadyForMoreMediaData() {
                thread::sleep(Duration::from_millis(5));
            }
            assert!(adaptor.appendPixelBuffer_withPresentationTime(&buffer, CMTime::new(frame as i64, 30)));
        }
        input.markAsFinished();
        #[allow(deprecated)]
        let done = writer.finishWriting();
        assert!(done);
    }
}

fn scanned(reel: &dyn Reel, range: Range<f64>, threads: usize, stop: Stop) -> (Vec<Look>, Scanned) {
    let mut watch = Watch::default();
    let done = reel.scan(range, threads, stop, &mut |part, frame| watch.add(part, frame)).unwrap();
    (watch.finish(), done)
}

fn is_red(picture: &Picture) -> bool {
    let red = picture.rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 180 && p[1] < 80 && p[2] < 80).count();
    red * 5 > (picture.width * picture.height) as usize * 4
}

fn frame_of(at: f64, fps: f64) -> u64 {
    (at * fps).round() as u64
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_one_red_frame_of_a_small_film() {
    let folder = Folder(std::env::temp_dir().join(format!("helios-film-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    let path = folder.0.join("small.mp4");
    make(&path);
    let signal = StopSignal::default();
    let stop = (&signal, signal.token());

    let reel = MacFilms.open(&path, stop).unwrap();
    let facts = reel.facts();
    assert_eq!((facts.width, facts.height, frame_of(facts.seconds, 30.0), facts.has_sound), (320, 180, 90, false));
    let index = reel.index(stop).unwrap();
    assert_eq!(index.len(), FRAMES);
    let mut times: Vec<_> = index.iter().map(|sample| sample.at).collect();
    times.sort_by(f64::total_cmp);
    assert!(times.iter().enumerate().all(|(place, at)| (at - place as f64 / 30.0).abs() < 1e-3), "the times of the film: {times:?}");
    assert!(candidates(&index, 5).iter().any(|one| frame_of(one.at, 30.0).abs_diff(RED as u64) <= 1));

    for threads in [1, 4] {
        let (looks, done) = scanned(reel.as_ref(), 0.0..facts.seconds, threads, stop);
        assert_eq!((done.frames, done.is_whole, looks.len()), (90, true, 90));
        let red: Vec<_> = fills(&looks, Colour::Red, 0.9).iter().map(|span| (frame_of(span.from, 30.0), frame_of(span.to, 30.0))).collect();
        assert_eq!(red, [(47, 47)]);
    }
    for (frame, red) in [(46, false), (47, true), (48, false)] {
        let picture = reel.picture_at(frame as f64 / 30.0, 160, stop).unwrap();
        assert_eq!((picture.width, picture.height, is_red(&picture)), (160, 90, red), "frame {frame}");
    }
    assert_eq!(reel.sound(0.0..1.0, stop).unwrap(), None);

    signal.trip(helios_core::StopReason::Button);
    assert!(reel.index(stop).is_err() && reel.picture_at(0.0, 160, stop).is_err());
    assert!(reel.scan(0.0..3.0, 4, stop, &mut |_, _| panic!("after a stop")).is_err());

    let stop = (&signal, signal.token());
    std::fs::write(folder.0.join("noise.mp4"), vec![7u8; 4096]).unwrap();
    assert!(MacFilms.open(&folder.0.join("noise.mp4"), stop).is_err());
    assert!(MacFilms.open(&folder.0.join("nothing.mp4"), stop).is_err());
    let whole = std::fs::read(&path).unwrap();
    std::fs::write(folder.0.join("cut.mp4"), &whole[..whole.len() / 2]).unwrap();
    if let Ok(cut) = MacFilms.open(&folder.0.join("cut.mp4"), stop) {
        let outcome = cut.scan(0.0..3.0, 2, stop, &mut |_, _| {});
        assert!(outcome.map_or(true, |done| !done.is_whole && done.frames < 90));
    }
}

fn since(start: Instant) -> String {
    format!("{:.3} s", start.elapsed().as_secs_f64())
}

/// HELIOS_FILM=a film, HELIOS_RED=the number of its red frame (optional), HELIOS_SHEETS=a folder for a sheet (optional),
/// HELIOS_FULL=0 to leave out the full scan. Prints what each step took.
#[test]
#[ignore = "needs a film"]
fn a_film_from_outside() {
    let path = PathBuf::from(std::env::var("HELIOS_FILM").expect("HELIOS_FILM"));
    let wanted: Option<u64> = std::env::var("HELIOS_RED").ok().and_then(|number| number.parse().ok());
    let signal = StopSignal::default();
    let stop = (&signal, signal.token());

    let start = Instant::now();
    let reel = MacFilms.open(&path, stop).unwrap();
    let facts = reel.facts();
    println!("open {}: {facts:?}", since(start));
    let fps = facts.fps;

    let quick = Instant::now();
    let index = reel.index(stop).unwrap();
    println!("index {}: {} frames, {} whole", since(quick), index.len(), index.iter().filter(|one| one.is_whole).count());
    let best = candidates(&index, 20);
    println!("candidates: {:?}", best.iter().take(6).map(|one| (frame_of(one.at, fps), one.score.round())).collect::<Vec<_>>());
    let mut found = None;
    for (rank, one) in best.iter().enumerate() {
        let mut watch = Watch::default();
        // Where a file is cut off there is nothing to look at.
        if reel.scan(one.around(), 1, stop, &mut |part, frame| watch.add(part, frame)).is_err() {
            continue;
        }
        let looks = watch.finish();
        if let Some(span) = fills(&looks, Colour::Red, 0.8).first() {
            found = Some((frame_of(span.from, fps), rank + 1));
            break;
        }
    }
    println!("quick way {}: red frame and places looked at {found:?}", since(quick));
    if let Some(wanted) = wanted {
        assert_eq!(found.map(|one| one.0), Some(wanted), "quick way");
        for frame in [wanted - 1, wanted, wanted + 1] {
            let start = Instant::now();
            let picture = reel.picture_at(frame as f64 / fps, 268, stop).unwrap();
            println!("picture_at frame {frame} {}: red {}", since(start), is_red(&picture));
            assert_eq!(is_red(&picture), frame == wanted);
        }
    }

    if std::env::var("HELIOS_FULL").as_deref() != Ok("0") {
        let start = Instant::now();
        let (looks, done) = scanned(reel.as_ref(), 0.0..facts.seconds, 4, stop);
        println!("full scan {}: {done:?}", since(start));
        let red: Vec<_> = fills(&looks, Colour::Red, 0.8).iter().map(|span| (frame_of(span.from, fps), frame_of(span.to, fps))).collect();
        println!("red stretches {}: {:?}", red.len(), &red[..red.len().min(6)]);
        if done.is_whole {
            assert_eq!(done.frames, index.len() as u64, "as many as the index lists");
        }
        if let Some(wanted) = wanted {
            assert_eq!(red, [(wanted, wanted)], "full scan");
        }
    }

    let late = facts.seconds * 0.9;
    let short = reel.scan(late..late + 0.5, 1, stop, &mut |_, _| {});
    println!("half a second at {late:.0} s: {short:?}");

    let start = Instant::now();
    let range = 0.0..facts.seconds.min(60.0);
    match reel.sound(range.clone(), stop) {
        Ok(Some(sound)) => {
            let heard = onsets(&sound, 0.0);
            println!("sound of {:.0} s {}: {} samples, {} onsets", range.end, since(start), sound.len(), heard.len());
            let (looks, _) = scanned(reel.as_ref(), 2.0..6.0, 1, stop);
            println!("best frame in 2..6: {:?}", best_frame(&looks, &heard, 2.0..6.0));
        }
        other => println!("sound: {:?}", other.map(|sound| sound.map(|sound| sound.len()))),
    }

    let start = Instant::now();
    let seconds = (facts.seconds as usize).min(25);
    let pictures: Vec<_> = (0..seconds).map(|second| (second as f64, reel.picture_at(second as f64, 268, stop).unwrap())).collect();
    println!("{seconds} pictures, one a second, {}", since(start));
    if let Ok(folder) = std::env::var("HELIOS_SHEETS") {
        for (number, sheet) in sheets(&pictures).iter().enumerate() {
            std::fs::write(Path::new(&folder).join(format!("sheet{number}.jpg")), jpeg(sheet).unwrap()).unwrap();
        }
    }
    // Past the end of what a cut off file holds: an error or an older part, never a crash.
    for place in [0.5, 0.9] {
        let at = facts.seconds * place;
        let start = Instant::now();
        let picture = reel.picture_at(at, 268, stop).map(|picture| (picture.width, picture.height));
        println!("picture at {at:.1} s {}: {picture:?}", since(start));
    }
}
