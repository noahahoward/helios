//! Only in debug builds: `HELIOS_MICROPHONE=<file.wav>` lets Helios hear this file in place of the microphone, at the speed it was spoken. Everything behind the microphone
//! is the real thing, and the microphone itself is never opened. It says on the error output when it begins, so that a script can play the file aloud
//! at the same time.
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{Clip, Device, Mic, Sound};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};

/// As much as a microphone gives at once.
const AT_ONCE: Duration = Duration::from_millis(20);

pub struct FromFile {
    file: PathBuf,
    /// Rises with every opening and closing. A thread that finds another number ends.
    run: Arc<AtomicU32>,
}

impl FromFile {
    pub fn wanted() -> Option<Self> {
        Some(Self { file: std::env::var_os("HELIOS_MICROPHONE")?.into(), run: Arc::default() })
    }

    /// 16 bits, one channel, as `ffmpeg -ac 1 -c:a pcm_s16le` writes it.
    fn read(&self) -> Option<Clip> {
        let bytes = std::fs::read(&self.file).ok()?;
        let rate = u32::from_le_bytes(bytes.get(24..28)?.try_into().ok()?);
        let begins = bytes.windows(4).position(|word| word == b"data")? + 8;
        let samples = bytes[begins..].as_chunks::<2>().0.iter().map(|two| f32::from(i16::from_le_bytes(*two)) / 32_768.0).collect();
        Some(Clip { rate, samples })
    }
}

impl Sound for FromFile {
    fn open(&self, tell: Arc<dyn Fn(Mic) + Send + Sync>) -> Result<()> {
        let whole = self.read().ok_or_else(|| Problem::about(ErrorCode::FileNotFound, "The recording"))?;
        let number = self.run.fetch_add(1, SeqCst) + 1;
        let run = self.run.clone();
        thread::spawn(move || {
            tell(Mic::Open { echo_is_removed: true, device: Device { id: "a file".into(), offers_built_in: false } });
            eprintln!("the recording begins");
            let began = Instant::now();
            let many = (f64::from(whole.rate) * AT_ONCE.as_secs_f64()) as usize;
            // After its end there is silence, until the microphone is closed.
            let silence = std::iter::repeat_with(|| vec![0.0; many]);
            for (place, samples) in whole.samples.chunks(many.max(1)).map(<[f32]>::to_vec).chain(silence).enumerate() {
                thread::sleep((AT_ONCE * (place as u32 + 1)).saturating_sub(began.elapsed()));
                if run.load(SeqCst) != number {
                    break;
                }
                tell(Mic::Clip(Clip { rate: whole.rate, samples }));
            }
        });
        Ok(())
    }

    fn close(&self) {
        self.run.fetch_add(1, SeqCst);
    }

    /// Helios' own voice is not heard here, and takes as long as if it was.
    fn play(&self, clip: Clip, done: Box<dyn FnOnce(Result<()>) + Send>) {
        thread::spawn(move || {
            thread::sleep(clip.lasts());
            done(Ok(()));
        });
    }

    fn silence(&self) {}
}
