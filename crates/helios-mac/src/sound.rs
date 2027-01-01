//! Microphone and loudspeaker in one engine, because macOS takes Helios' own voice out of what it hears only if both run there.
//! Sound is handed on in memory. It is never written to a file or a log.
use crate::volume;
use block2::RcBlock;
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{Clip, Device, Mic, Sound};
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
    runtime::{NSObjectProtocol, ProtocolObject},
};
use objc2_avf_audio::*;
use objc2_foundation::{NSNotification, NSNotificationCenter};
use std::{
    panic::AssertUnwindSafe,
    ptr::NonNull,
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

type Tell = Arc<dyn Fn(Mic) + Send + Sync>;
type Done = Box<dyn FnOnce(Result<()>) + Send>;

/// Only looks, never asks.
pub(crate) fn microphone() -> AVAudioApplicationRecordPermission {
    // SAFETY: reads what macOS knows about this program.
    unsafe { AVAudioApplication::sharedInstance().recordPermission() }
}

fn may_listen() -> Result<()> {
    if microphone() == AVAudioApplicationRecordPermission::Granted { Ok(()) } else { Err(Problem::new(ErrorCode::MicrophoneNotAllowed)) }
}

/// AVFAudio throws where other parts of macOS return an error, and a throw would end Helios.
pub(crate) fn guarded<R>(work: impl FnOnce() -> Result<R>) -> Result<R> {
    objc2::exception::catch(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(Problem::new(ErrorCode::AudioFailed)))
}

fn failed(error: Retained<objc2_foundation::NSError>) -> Problem {
    Problem::new(ErrorCode::AudioFailed).because(error.code())
}

/// A Mac without a microphone has one with zero channels. Listening to that one would throw.
fn usable(channels: u32, rate: f64) -> Result<()> {
    if channels == 0 || rate.is_nan() || rate <= 0.0 { Err(Problem::new(ErrorCode::NoMicrophone)) } else { Ok(()) }
}

/// The kind of thing an audio unit is, so that objc2 can check the message.
#[repr(C)]
struct Unit([u8; 0]);
// SAFETY: this is how the headers of macOS call it.
unsafe impl objc2::RefEncode for Unit {
    const ENCODING_REF: objc2::Encoding = objc2::Encoding::Pointer(&objc2::Encoding::Struct("OpaqueAudioComponentInstance", &[]));
}
#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioUnitSetProperty(unit: *mut Unit, property: u32, scope: u32, element: u32, data: *const std::ffi::c_void, size: u32) -> i32;
}

/// `kAudioOutputUnitProperty_CurrentDevice`, before the engine starts.
fn choose(input: &AVAudioInputNode, microphone: u32) -> Result<()> {
    const CURRENT_DEVICE: u32 = 2000;
    // SAFETY: the unit belongs to the node and lives as long as it, and a device is a number of four bytes.
    let status = unsafe {
        let unit: *mut Unit = objc2::msg_send![input, audioUnit];
        if unit.is_null() { -1 } else { AudioUnitSetProperty(unit, CURRENT_DEVICE, 0, 0, (&raw const microphone).cast(), 4) }
    };
    if status == 0 { Ok(()) } else { Err(Problem::new(ErrorCode::NoMicrophone).because(status)) }
}

/// None if there is nothing in it.
pub(crate) fn buffer(clip: &Clip) -> Option<Retained<AVAudioPCMBuffer>> {
    let length = u32::try_from(clip.samples.len()).ok().filter(|length| *length > 0 && clip.rate > 0)?;
    // SAFETY: the buffer has one channel of floats with room for `length` of them, as asked for in these lines.
    unsafe {
        let format = AVAudioFormat::initStandardFormatWithSampleRate_channels(AVAudioFormat::alloc(), clip.rate.into(), 1)?;
        let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &format, length)?;
        buffer.setFrameLength(length);
        let channel = NonNull::new(buffer.floatChannelData())?.read();
        channel.copy_from_nonoverlapping(NonNull::from(clip.samples.as_slice()).cast(), length as usize);
        Some(buffer)
    }
}

/// The first channel. With echo removal the others hold what the microphones heard before it.
pub(crate) fn clip(buffer: &AVAudioPCMBuffer) -> Clip {
    // SAFETY: macOS gives a pointer only for the kind of number that is in the buffer. Each channel has `length` samples that
    // lie `stride` apart.
    unsafe {
        let (length, stride) = (buffer.frameLength() as usize, buffer.stride());
        let places = (0..length).map(|i| i * stride);
        let samples = if let Some(channels) = NonNull::new(buffer.floatChannelData()) {
            let channel = channels.read();
            places.map(|at| channel.add(at).read()).collect()
        } else if let Some(channels) = NonNull::new(buffer.int16ChannelData()) {
            let channel = channels.read();
            places.map(|at| f32::from(channel.add(at).read()) / 32768.0).collect()
        } else {
            vec![]
        };
        Clip { rate: buffer.format().sampleRate() as u32, samples }
    }
}

/// The number given last, and what is still to be played, each with its number and whom to tell.
type Waiting = (u64, Vec<(u64, Done)>);

/// A clip is taken out before it is told, so nobody is told twice.
#[derive(Clone, Default)]
struct Queue(Arc<Mutex<Waiting>>);
impl Queue {
    fn list(&self) -> MutexGuard<'_, Waiting> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    fn add(&self, done: Done) -> u64 {
        let mut list = self.list();
        list.0 += 1;
        let number = list.0;
        list.1.push((number, done));
        number
    }
    fn finish(&self, number: u64, end: Result<()>) {
        let found = {
            let mut list = self.list();
            list.1.iter().position(|(one, _)| *one == number).map(|at| list.1.remove(at))
        };
        if let Some((_, done)) = found {
            done(end);
        }
    }
    fn finish_all(&self) {
        let all = std::mem::take(&mut self.list().1);
        all.into_iter().for_each(|(_, done)| done(Ok(())));
    }
}

/// Lives on one thread.
struct Machine {
    engine: Retained<AVAudioEngine>,
    player: Retained<AVAudioPlayerNode>,
    rate: u32,
    queue: Queue,
    watch: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Machine {
    /// Ready to play, not started.
    fn new(engine: Retained<AVAudioEngine>) -> Self {
        // SAFETY: a fresh node, put into the engine before it is used.
        let player = unsafe {
            let player = AVAudioPlayerNode::new();
            engine.attachNode(&player);
            player
        };
        Self { engine, player, rate: 0, queue: Queue::default(), watch: None }
    }

    fn start(&self) -> Result<()> {
        // SAFETY: without an output there would be nothing to start, so the mixer is made first.
        unsafe {
            self.engine.mainMixerNode();
            self.engine.startAndReturnError().map_err(failed)
        }
    }

    /// `changed` is called when a device appears, goes away or changes. It must not touch the engine.
    fn watch(&mut self, changed: impl Fn() + 'static) {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| changed());
        // SAFETY: the block may run on any thread; it only sends a message. It is taken away in `drop`.
        let watch = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(AVAudioEngineConfigurationChangeNotification),
                Some(&self.engine),
                None,
                &block,
            )
        };
        self.watch = Some(watch);
    }

    /// Opens the microphone. Only after the permission was looked at, because this would make macOS ask.
    /// With `microphone`, that one hears and not the one macOS uses. It is chosen for this engine alone.
    fn listen((removes_echo, keeps_levels): (bool, bool), microphone: Option<u32>, tell: Tell) -> Result<Self> {
        // SAFETY: the order Apple's headers ask for: echo removal, then the format, then the tap, then the start.
        unsafe {
            let engine = AVAudioEngine::new();
            let input = engine.inputNode();
            if let Some(microphone) = microphone {
                choose(&input, microphone)?;
            }
            if removes_echo {
                input.setVoiceProcessingEnabled_error(true).map_err(failed)?;
                // It makes faint voices as loud as the user: people in the next room, a television. Only who wants to tell them apart does without.
                input.setVoiceProcessingAGCEnabled(!keeps_levels);
            }
            let format = input.outputFormatForBus(0);
            usable(format.channelCount(), format.sampleRate())?;
            let block = RcBlock::new(move |buffer: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| tell(Mic::Clip(clip(buffer.as_ref()))));
            // macOS makes the pieces as short as it can, which is up to a tenth of a second.
            input.installTapOnBus_bufferSize_format_block(0, (format.sampleRate() / 50.0) as u32, Some(&format), RcBlock::as_ptr(&block));
            let machine = Self::new(engine);
            machine.start()?;
            Ok(machine)
        }
    }

    fn play(&mut self, clip: &Clip, done: Done) {
        let Some(buffer) = buffer(clip) else { return done(Ok(())) };
        let number = self.queue.add(done);
        let queue = self.queue.clone();
        let block = RcBlock::new(move |_| queue.finish(number, Ok(())));
        let started = guarded(|| {
            // SAFETY: the player belongs to this engine, and the buffer has the format of the connection.
            unsafe {
                if self.rate != clip.rate {
                    self.player.stop();
                    self.engine.connect_to_format(&self.player, &self.engine.mainMixerNode(), Some(&buffer.format()));
                    self.rate = clip.rate;
                }
                // Without a device, as in the tests, nothing is ever heard.
                let when = if self.engine.isInManualRenderingMode() {
                    AVAudioPlayerNodeCompletionCallbackType::DataRendered
                } else {
                    AVAudioPlayerNodeCompletionCallbackType::DataPlayedBack
                };
                self.player.scheduleBuffer_completionCallbackType_completionHandler(&buffer, when, RcBlock::as_ptr(&block));
                self.player.play();
            }
            Ok(())
        });
        if started.is_err() {
            self.queue.finish(number, started);
        }
    }

    fn silence(&self) {
        // SAFETY: allowed at any time.
        let _ = guarded(|| {
            unsafe { self.player.stop() };
            Ok(())
        });
        self.queue.finish_all();
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if let Some(watch) = self.watch.take() {
            // SAFETY: what `addObserver` returned.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(watch.as_ref()) };
        }
        self.silence();
        // SAFETY: allowed at any time. It also closes the microphone.
        let _ = guarded(|| {
            unsafe { self.engine.stop() };
            Ok(())
        });
    }
}

/// `Sender` is the way back for news about the devices. It lives as long as they are open, so the thread ends with the last
/// `MacSound`.
enum Job {
    Open(Tell, Sender<Job>),
    Close,
    Play(Clip, Done, Sender<Job>),
    Silence,
    UseBuiltIn(bool),
    KeepsLevels(bool),
    /// The devices of the machine with this number are not what they were.
    Changed(u32),
}

/// Works on a thread of its own, because opening a device can take half a second.
#[derive(Clone)]
pub struct MacSound(Sender<Job>);

impl Default for MacSound {
    fn default() -> Self {
        let (send, jobs) = channel();
        // If the thread cannot start, every job says so.
        let _ = thread::Builder::new().name("sound".into()).spawn(move || Worker::default().run(jobs));
        Self(send)
    }
}

impl Sound for MacSound {
    fn open(&self, tell: Tell) -> Result<()> {
        may_listen()?;
        self.0.send(Job::Open(tell, self.0.clone())).map_err(|_| Problem::new(ErrorCode::AudioFailed))
    }
    fn close(&self) {
        let _ = self.0.send(Job::Close);
    }
    fn play(&self, clip: Clip, done: Done) {
        if let Err(lost) = self.0.send(Job::Play(clip, done, self.0.clone()))
            && let Job::Play(_, done, _) = lost.0
        {
            done(Err(Problem::new(ErrorCode::AudioFailed)));
        }
    }
    fn silence(&self) {
        let _ = self.0.send(Job::Silence);
    }
    fn use_built_in(&self, on: bool) {
        let _ = self.0.send(Job::UseBuiltIn(on));
    }
    fn keeps_levels(&self, on: bool) {
        let _ = self.0.send(Job::KeepsLevels(on));
    }
}

/// Which microphone to name to the engine, if not the one macOS uses. `wanted` if the user wants the Mac's own.
fn to_choose(wanted: bool, built_in: Option<u32>, usual: Option<u32>, better: Option<u32>) -> Option<u32> {
    if wanted && built_in.is_some() { built_in.filter(|device| Some(*device) != usual) } else { better }
}

/// A device that comes and goes all the time is given up.
const REPAIRS: usize = 3;
const REPAIRS_WITHIN: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Worker {
    machine: Option<Machine>,
    /// While the microphone is wanted: whom to tell, and the way back.
    listens: Option<(Tell, Sender<Job>)>,
    number: u32,
    repairs: Vec<Instant>,
    /// The user wants the Mac's own microphone.
    built_in: bool,
    keeps_levels: bool,
}

impl Worker {
    fn run(mut self, jobs: Receiver<Job>) {
        for job in jobs {
            autoreleasepool(|_| self.work(job));
        }
    }

    fn work(&mut self, job: Job) {
        match job {
            Job::Open(tell, back) => {
                self.listens = Some((tell, back));
                self.repairs.clear();
                self.listen();
            }
            Job::Close => {
                self.listens = None;
                self.machine = None;
            }
            Job::Play(clip, done, back) => {
                if self.machine.is_none() {
                    // SAFETY: a fresh engine.
                    let made = guarded(|| Ok(Machine::new(unsafe { AVAudioEngine::new() }))).and_then(|machine| guarded(|| machine.start()).map(|()| machine));
                    match made {
                        Ok(machine) => self.keep(machine, back),
                        Err(problem) => return done(Err(problem)),
                    }
                }
                if let Some(machine) = &mut self.machine {
                    machine.play(&clip, done);
                }
            }
            // Without the microphone nothing needs the devices any more.
            Job::Silence if self.listens.is_none() => self.machine = None,
            Job::Silence => self.machine.iter().for_each(Machine::silence),
            Job::UseBuiltIn(on) => {
                if std::mem::replace(&mut self.built_in, on) != on && self.listens.is_some() {
                    self.listen();
                }
            }
            Job::KeepsLevels(on) => self.keeps_levels = on,
            Job::Changed(number) => {
                // SAFETY: only asks.
                let is_broken = number == self.number && self.machine.as_ref().is_some_and(|machine| !unsafe { machine.engine.isRunning() });
                if is_broken {
                    self.machine = None;
                    self.repair();
                }
            }
        }
    }

    fn keep(&mut self, mut machine: Machine, back: Sender<Job>) {
        self.number += 1;
        let number = self.number;
        machine.watch(move || _ = back.send(Job::Changed(number)));
        self.machine = Some(machine);
    }

    /// Some devices refuse echo removal. Then without, and whoever listens is told.
    fn listen(&mut self) {
        self.machine = None;
        let Some((tell, back)) = self.listens.clone() else { return };
        let (is_open, keeps) = (crate::displays::is_lid_open(), self.keeps_levels);
        let (usual, built_in) = (volume::usual_microphone(), volume::built_in_microphone().filter(|_| is_open));
        let open = |removes_echo| guarded(|| Machine::listen((removes_echo, keeps), None, tell.clone())).map(|machine| (machine, removes_echo, usual));
        // The headphones keep their good sound. Echo removal would couple both devices again.
        let spares = |microphone| guarded(|| Machine::listen((false, keeps), Some(microphone), tell.clone())).map(|machine| (machine, false, Some(microphone)));
        let chosen = to_choose(self.built_in, built_in, usual, if is_open { volume::better_microphone() } else { None });
        // Looked at again, because this also runs when a device has changed.
        match may_listen().and_then(|()| chosen.map_or_else(|| open(true), spares).or_else(|_| open(true)).or_else(|_| open(false))) {
            Ok((machine, echo_is_removed, used)) => {
                self.keep(machine, back);
                let offers_built_in = built_in.is_some() && built_in != used;
                let id = used.map(volume::lasting_id).unwrap_or_default();
                tell(Mic::Open { echo_is_removed, device: Device { id, offers_built_in } });
            }
            Err(problem) => {
                self.listens = None;
                tell(Mic::Failed(problem));
            }
        }
    }

    /// With the devices that are there now.
    fn repair(&mut self) {
        let now = Instant::now();
        self.repairs.retain(|then| now.duration_since(*then) < REPAIRS_WITHIN);
        self.repairs.push(now);
        if self.repairs.len() <= REPAIRS {
            self.listen();
        } else if let Some((tell, _)) = self.listens.take() {
            tell(Mic::Failed(Problem::new(ErrorCode::AudioFailed)));
        }
    }
}

/// The sound in a file, for measuring with recordings of others. Helios itself never keeps sound.
#[cfg(debug_assertions)]
pub fn read_sound(file: &std::path::Path) -> Result<Clip> {
    let path = objc2_foundation::NSString::from_str(file.to_str().ok_or_else(|| Problem::new(ErrorCode::AudioFailed))?);
    guarded(|| {
        // SAFETY: the buffer has the format that the file hands its sound over in, and room for all of it.
        unsafe {
            let url = objc2_foundation::NSURL::fileURLWithPath(&path);
            let file = AVAudioFile::initForReading_error(AVAudioFile::alloc(), &url).map_err(failed)?;
            let length = u32::try_from(file.length()).map_err(|_| Problem::new(ErrorCode::AudioFailed))?;
            let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &file.processingFormat(), length)
                .ok_or_else(|| Problem::new(ErrorCode::AudioFailed))?;
            file.readIntoBuffer_error(&buffer).map_err(failed)?;
            Ok(clip(&buffer))
        }
    })
}

/// The same moment twice: as the microphone gives it, and after the echo removal of macOS. For comparing the two.
#[cfg(debug_assertions)]
pub fn heard_twice(lasts: std::time::Duration) -> Result<[Clip; 2]> {
    may_listen()?;
    let open = |removes_echo| -> Result<(Machine, Arc<Mutex<Clip>>)> {
        let all = Arc::new(Mutex::new(Clip { rate: 0, samples: vec![] }));
        let into = all.clone();
        let tell: Tell = Arc::new(move |mic| {
            if let Mic::Clip(clip) = mic {
                let mut all = into.lock().unwrap_or_else(|broken| broken.into_inner());
                all.rate = clip.rate;
                all.samples.extend(clip.samples);
            }
        });
        Ok((guarded(|| Machine::listen((removes_echo, false), None, tell))?, all))
    };
    let (plain, without) = open(false)?;
    let (removed, with) = open(true)?;
    std::thread::sleep(lasts);
    drop((plain, removed));
    let take = |clip: Arc<Mutex<Clip>>| clip.lock().unwrap_or_else(|broken| broken.into_inner()).clone();
    Ok([take(without), take(with)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{msg_send, runtime::AnyObject};

    /// An engine that calculates sound into memory. It knows no loudspeaker.
    fn offline() -> Machine {
        unsafe {
            let engine = AVAudioEngine::new();
            let format = AVAudioFormat::initStandardFormatWithSampleRate_channels(AVAudioFormat::alloc(), 48_000.0, 1).unwrap();
            engine.enableManualRenderingMode_format_maximumFrameCount_error(AVAudioEngineManualRenderingMode::Offline, &format, 4_800).unwrap();
            let machine = Machine::new(engine);
            machine.start().unwrap();
            machine
        }
    }

    /// The next tenth of a second.
    fn next(machine: &Machine) -> Vec<f32> {
        let out = buffer(&Clip { rate: 48_000, samples: vec![0.0; 4_800] }).unwrap();
        let state: isize = unsafe { msg_send![&machine.engine, renderOffline: 4_800u32, toBuffer: &*out, error: std::ptr::null_mut::<*mut AnyObject>()] };
        assert_eq!(state, 0, "calculated");
        clip(&out).samples
    }

    fn loudest(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |most, sample| most.max(sample.abs()))
    }

    fn tone(seconds: usize) -> Clip {
        Clip { rate: 24_000, samples: (0..24_000 * seconds).map(|i| (i as f32 / 10.0).sin() * 0.5).collect() }
    }

    fn counted() -> (Done, Arc<Mutex<Vec<bool>>>) {
        let ends = Arc::new(Mutex::new(vec![]));
        let list = ends.clone();
        (Box::new(move |end: Result<()>| list.lock().unwrap().push(end.is_ok())), ends)
    }

    #[test]
    fn the_macs_own_microphone_is_taken_if_the_user_wants_it() {
        // 1 is the Mac's own, 2 the one macOS uses.
        assert_eq!(to_choose(true, Some(1), Some(2), None), Some(1));
        assert_eq!(to_choose(true, Some(1), Some(1), None), None, "it is the usual one, so the echo removal stays");
        assert_eq!(to_choose(true, None, Some(2), Some(3)), Some(3), "closed, or a Mac without one");
        assert_eq!(to_choose(false, Some(1), Some(2), None), None);
        assert_eq!(to_choose(false, Some(1), Some(2), Some(1)), Some(1), "spares headphones");
    }

    #[test]
    fn a_microphone_without_channels_is_none() {
        for (channels, rate) in [(0, 48_000.0), (1, 0.0), (0, 0.0), (1, f64::NAN)] {
            assert_eq!(usable(channels, rate).unwrap_err().code, ErrorCode::NoMicrophone);
        }
        assert_eq!(usable(3, 44_100.0), Ok(()));
    }

    /// A file with a few samples of 16 bits, written here byte by byte.
    #[cfg(debug_assertions)]
    #[test]
    fn reads_a_recording() {
        let samples: Vec<u8> = [0i16, 16_384, -32_768, 8_192].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let mut wave = b"RIFF".to_vec();
        wave.extend((36 + samples.len() as u32).to_le_bytes());
        wave.extend(b"WAVEfmt ");
        for (value, bytes) in [(16u32, 4), (1, 2), (1, 2), (16_000, 4), (32_000, 4), (2, 2), (16, 2)] {
            wave.extend(&value.to_le_bytes()[..bytes]);
        }
        wave.extend(b"data");
        wave.extend((samples.len() as u32).to_le_bytes());
        wave.extend(samples);
        let file = std::env::temp_dir().join(format!("helios-sound-{}.wav", std::process::id()));
        std::fs::write(&file, wave).unwrap();
        let read = read_sound(&file);
        std::fs::remove_file(&file).unwrap();
        assert!(read.unwrap() == Clip { rate: 16_000, samples: vec![0.0, 0.5, -1.0, 0.25] });
        assert!(read_sound(&file).is_err());
    }

    #[test]
    fn clips_survive_the_way_through_macos() {
        let sent = Clip { rate: 22_050, samples: vec![0.0, 0.5, -1.0, 0.25] };
        assert!(clip(&buffer(&sent).unwrap()) == sent);
        assert!(buffer(&Clip { rate: 22_050, samples: vec![] }).is_none() && buffer(&Clip { rate: 0, samples: vec![1.0] }).is_none());
    }

    /// Some voices speak in whole numbers, and a device may put its channels one sample beside the other.
    #[test]
    fn reads_other_kinds_of_sound() {
        let whole = unsafe {
            let kind = AVAudioCommonFormat::PCMFormatInt16;
            let format = AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(AVAudioFormat::alloc(), kind, 16_000.0, 2, true).unwrap();
            let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &format, 2).unwrap();
            buffer.setFrameLength(2);
            let samples = NonNull::new(buffer.int16ChannelData()).unwrap().read();
            samples.copy_from_nonoverlapping(NonNull::from(&[16_384i16, 1, -32_768, 2]).cast(), 4);
            clip(&buffer)
        };
        assert!(whole == Clip { rate: 16_000, samples: vec![0.5, -1.0] });
    }

    #[test]
    fn plays_and_falls_silent() {
        let mut machine = offline();
        assert_eq!(loudest(&next(&machine)), 0.0);
        let ((first, first_ends), (second, second_ends)) = (counted(), counted());
        machine.play(&tone(1), first);
        machine.play(&tone(1), second);
        assert!(loudest(&next(&machine)) > 0.3);
        assert_eq!((first_ends.lock().unwrap().len(), second_ends.lock().unwrap().len()), (0, 0));
        machine.silence();
        assert_eq!((first_ends.lock().unwrap().clone(), second_ends.lock().unwrap().clone()), (vec![true], vec![true]), "each is told once");
        // macOS fades out over a millisecond, so that it does not click.
        assert_eq!(loudest(&next(&machine)[240..]), 0.0, "within 5 ms, and the second does not follow");
        assert_eq!(loudest(&next(&machine)), 0.0);
        let (third, third_ends) = counted();
        machine.play(&Clip { rate: 16_000, ..tone(1) }, third);
        assert!(loudest(&next(&machine)) > 0.3, "it can go on, also at another speed");
        drop(machine);
        thread::sleep(Duration::from_millis(50));
        assert_eq!((third_ends.lock().unwrap().len(), first_ends.lock().unwrap().len()), (1, 1));
    }

    #[test]
    fn says_when_a_clip_is_over() {
        let mut machine = offline();
        let ((done, ends), (nothing, nothing_ends)) = (counted(), counted());
        machine.play(&Clip::default(), nothing);
        assert_eq!(nothing_ends.lock().unwrap().len(), 1);
        machine.play(&Clip { samples: tone(1).samples[..2_400].to_vec(), ..tone(1) }, done);
        let start = Instant::now();
        while ends.lock().unwrap().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(5));
            next(&machine);
        }
        assert_eq!(*ends.lock().unwrap(), [true]);
    }

    /// Apple's sound part throws at mistakes. That must not end Helios.
    #[test]
    fn a_throw_becomes_a_problem() {
        let thrown = guarded(|| {
            // SAFETY: a player that is in no engine may not play, so this throws.
            unsafe { AVAudioPlayerNode::new().play() };
            Ok(())
        });
        assert_eq!(thrown.unwrap_err().code, ErrorCode::AudioFailed);
    }
}
