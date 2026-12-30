//! Gets the files of a model. It can stop at any moment and go on later, and a file only gets its real name when its checksum
//! is right. Going online is the job of another program; here only bytes arrive.
use crate::{Entry, Library, ModelFile};
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::{Cage, Cages, Child};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// The checksum as Hugging Face writes it.
pub fn sum(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Always stays free on the disk.
const SPARE: u64 = 10_000_000_000;
const TRIES: u32 = 6;

/// Opens an address, beginning at this byte. Whoever drops the reader ends the connection.
pub trait Fetch: Send + Sync {
    fn open(&self, address: &str, from: u64) -> Result<Box<dyn Read + Send>>;
}

/// Through `helios-download`, which may go online and nothing else.
pub struct CagedFetch {
    pub cages: Arc<dyn Cages>,
    pub program: PathBuf,
}

struct Arriving {
    from: Box<dyn Read + Send>,
    /// Ends the program when nobody reads any more.
    _child: Box<dyn Child>,
}

impl Read for Arriving {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.from.read(buffer)
    }
}

impl Fetch for CagedFetch {
    fn open(&self, address: &str, from: u64) -> Result<Box<dyn Read + Send>> {
        let mut child = self.cages.start(Cage::Download, &self.program, &[address.into(), from.to_string()], &[], Path::new("/"))?;
        let mut arriving = child.output().ok_or(Problem::new(ErrorCode::EngineMissing))?;
        // The first line is one word. Byte by byte, because what follows it belongs to the file.
        let (mut word, mut byte) = (String::new(), [0]);
        while word.len() < 20 && arriving.read(&mut byte).is_ok_and(|read| read == 1) && byte != *b"\n" {
            word.push(byte[0].into());
        }
        match word.as_str() {
            "ok" => Ok(Box::new(Arriving { from: arriving, _child: child })),
            "login" => Err(Problem::new(ErrorCode::ModelNeedsLogin)),
            "missing" => Err(Problem::new(ErrorCode::RepoNotFound)),
            "blocked" => Err(Problem::new(ErrorCode::DownloadBlockedHost)),
            "offline" => Err(Problem::new(ErrorCode::NoInternet)),
            _ => Err(Problem::new(ErrorCode::DownloadFailed)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

pub struct Job<'a> {
    pub library: &'a Library,
    pub fetch: &'a dyn Fetch,
    /// Bytes free on the disk.
    pub free: u64,
    pub stop: &'a AtomicBool,
    pub tell: &'a dyn Fn(Progress),
    /// The first pause after a failure. Each one after it is twice as long.
    pub pause: Duration,
}

impl Job<'_> {
    /// `Stopped` if the user paused it. Everything that has arrived stays for the next time.
    pub fn get(&self, entry: &Entry) -> Result<()> {
        let missing = self.library.missing(entry);
        let total = entry.bytes();
        let mut done = total - missing.iter().map(|file| file.bytes).sum::<u64>();
        let here: u64 = missing.iter().map(|file| self.library.part(file).metadata().map_or(0, |facts| facts.len()).min(file.bytes)).sum();
        let wanted = total - done - here + SPARE;
        if wanted > self.free {
            return Err(Problem::about(ErrorCode::NotEnoughDisk, format!("{:.0} GB", ((wanted - self.free) as f64 / 1e9).ceil())));
        }
        for file in missing {
            self.file(file, done, total)?;
            done += file.bytes;
        }
        Ok(())
    }

    fn file(&self, file: &ModelFile, before: u64, total: u64) -> Result<()> {
        let name = file.path.rsplit('/').next().unwrap_or(&file.path);
        let (part, place) = (self.library.part(file), self.library.place(file));
        let failed = |problem: std::io::Error| Problem::new(ErrorCode::DownloadFailed).because(problem.kind());
        if let Some(folder) = part.parent() {
            fs::create_dir_all(folder).map_err(failed)?;
        }
        for _ in 0..2 {
            let mut tries = 0;
            loop {
                let before_this = part.metadata().map_or(0, |facts| facts.len());
                match self.piece(file, before, total) {
                    Ok(true) => {
                        fs::rename(&part, &place).map_err(failed)?;
                        return Ok(());
                    }
                    Ok(false) => break,
                    Err(problem) if !matches!(problem.code, ErrorCode::NoInternet | ErrorCode::DownloadFailed) => return Err(problem),
                    Err(problem) => {
                        // Whenever something arrived, the counting begins again: a long download may meet many short breaks.
                        tries = if part.metadata().map_or(0, |facts| facts.len()) > before_this { 1 } else { tries + 1 };
                        if tries >= TRIES {
                            return Err(problem);
                        }
                        self.wait(self.pause * 2u32.pow(tries - 1))?;
                    }
                }
            }
            fs::remove_file(&part).map_err(failed)?;
        }
        Err(Problem::about(ErrorCode::DownloadCorrupt, name))
    }

    /// Goes on where the file ends now. True if it is complete and right, false if it is complete and wrong.
    fn piece(&self, file: &ModelFile, before: u64, total: u64) -> Result<bool> {
        let failed = |problem: std::io::Error| Problem::new(ErrorCode::DownloadFailed).because(problem.kind());
        let path = self.library.part(file);
        let mut part = OpenOptions::new().read(true).append(true).create(true).open(&path).map_err(failed)?;
        let (mut hash, mut buffer, mut length) = (Sha256::new(), vec![0; 1 << 20], 0);
        loop {
            self.check()?;
            match part.read(&mut buffer).map_err(failed)? {
                0 => break,
                read => {
                    hash.update(&buffer[..read]);
                    length += read as u64;
                }
            }
        }
        (self.tell)(Progress { done: before + length.min(file.bytes), total });
        if length < file.bytes {
            let mut from = self.fetch.open(&file.address(), length)?;
            let mut told: Option<Instant> = None;
            while length < file.bytes {
                self.check()?;
                let room = buffer.len().min((file.bytes - length) as usize);
                let read = from.read(&mut buffer[..room]).map_err(failed)?;
                if read == 0 {
                    return Err(Problem::new(ErrorCode::DownloadFailed).because("ended too early"));
                }
                part.write_all(&buffer[..read]).map_err(failed)?;
                hash.update(&buffer[..read]);
                length += read as u64;
                if told.is_none_or(|time| time.elapsed() > Duration::from_millis(200)) || length == file.bytes {
                    told = Some(Instant::now());
                    (self.tell)(Progress { done: before + length, total });
                }
            }
            part.sync_all().map_err(failed)?;
        }
        let sum: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(length == file.bytes && sum == file.sha256)
    }

    fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::SeqCst) { Err(Problem::new(ErrorCode::Stopped)) } else { Ok(()) }
    }

    fn wait(&self, time: Duration) -> Result<()> {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.check()?;
            thread::sleep(Duration::from_millis(20).min(time));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Role,
        library::tests::{Place, entry, file, put},
    };
    use std::sync::Mutex;

    /// Hands out the content in the way the test wants, and remembers what was asked for.
    struct Net {
        content: Vec<u8>,
        /// After how many bytes each connection breaks. Afterwards all go through.
        breaks: Mutex<Vec<usize>>,
        asked: Mutex<Vec<u64>>,
        problem: Option<ErrorCode>,
    }
    impl Net {
        fn new(content: &[u8], breaks: &[usize]) -> Self {
            Self { content: content.into(), breaks: Mutex::new(breaks.iter().rev().copied().collect()), asked: Mutex::default(), problem: None }
        }
    }
    impl Fetch for Net {
        fn open(&self, _: &str, from: u64) -> Result<Box<dyn Read + Send>> {
            self.asked.lock().unwrap().push(from);
            if let Some(code) = self.problem {
                return Err(Problem::new(code));
            }
            let rest = self.content[from as usize..].to_vec();
            let most = self.breaks.lock().unwrap().pop().unwrap_or(rest.len());
            Ok(Box::new(std::io::Cursor::new(rest[..most.min(rest.len())].to_vec())))
        }
    }

    fn run(place: &Place, net: &Net, model: &Entry, free: u64, stop: &AtomicBool, tell: &dyn Fn(Progress)) -> Result<()> {
        Job { library: &place.library(), fetch: net, free, stop, tell, pause: Duration::from_millis(1) }.get(model)
    }
    fn get(place: &Place, net: &Net, model: &Entry) -> Result<()> {
        run(place, net, model, u64::MAX, &AtomicBool::new(false), &|_| {})
    }
    fn content() -> Vec<u8> {
        (0..100_000u32).flat_map(u32::to_le_bytes).collect()
    }

    #[test]
    fn goes_on_after_every_break() {
        let (place, content) = (Place::new(), content());
        let model = entry("m", vec![file(Role::Weights, "sub/w.gguf", &content)]);
        let net = Net::new(&content, &[1000, 0, 5000, 0, 0]);
        let seen = Mutex::new(vec![]);
        run(&place, &net, &model, u64::MAX, &AtomicBool::new(false), &|progress| seen.lock().unwrap().push(progress.done)).unwrap();
        assert_eq!(*net.asked.lock().unwrap(), [0, 1000, 1000, 6000, 6000, 6000]);
        assert_eq!(fs::read(place.library().place(&model.files[0])).unwrap(), content);
        assert!(!place.library().part(&model.files[0]).exists() && place.library().installed(&model).is_some());
        let seen = seen.into_inner().unwrap();
        assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]) && seen.last() == Some(&400_000), "{seen:?}");
    }

    #[test]
    fn a_pause_loses_nothing() {
        let (place, content) = (Place::new(), content());
        let model = entry("m", vec![file(Role::Weights, "w.gguf", &content)]);
        put(&place.library().part(&model.files[0]), &content[..300_000]);
        let stopped = run(&place, &Net::new(&content, &[]), &model, u64::MAX, &AtomicBool::new(true), &|_| {});
        assert_eq!(stopped.unwrap_err().code, ErrorCode::Stopped);
        assert_eq!(place.library().begun(&model), 300_000);
        let net = Net::new(&content, &[]);
        get(&place, &net, &model).unwrap();
        assert_eq!(*net.asked.lock().unwrap(), [300_000]);
        assert_eq!(place.library().begun(&model), 0);
    }

    #[test]
    fn a_damaged_file_never_gets_its_name() {
        let (place, content) = (Place::new(), content());
        let model = entry("m", vec![file(Role::Weights, "w.gguf", &content)]);
        put(&place.library().part(&model.files[0]), &[7; 1000]);
        let net = Net::new(&content, &[]);
        get(&place, &net, &model).unwrap();
        assert_eq!(*net.asked.lock().unwrap(), [1000, 0], "once more from the beginning");
        let (place, mut wrong) = (Place::new(), content.clone());
        wrong[5] ^= 1;
        let problem = get(&place, &Net::new(&wrong, &[]), &model).unwrap_err();
        assert_eq!((problem.code, problem.subject.as_deref()), (ErrorCode::DownloadCorrupt, Some("w.gguf")));
        assert!(!place.library().place(&model.files[0]).exists() && !place.library().part(&model.files[0]).exists());
    }

    #[test]
    fn says_what_is_wrong_and_does_not_hammer() {
        let content = content();
        let model = entry("m", vec![file(Role::Weights, "w.gguf", &content)]);
        for (code, times) in [(ErrorCode::NoInternet, 6), (ErrorCode::ModelNeedsLogin, 1), (ErrorCode::DownloadBlockedHost, 1)] {
            let place = Place::new();
            let net = Net { problem: Some(code), ..Net::new(&content, &[]) };
            assert_eq!(get(&place, &net, &model).unwrap_err().code, code);
            assert_eq!(net.asked.lock().unwrap().len(), times, "{code:?}");
        }
    }

    #[test]
    fn leaves_room_on_the_disk() {
        let (place, content) = (Place::new(), content());
        let model = entry("m", vec![file(Role::Weights, "w.gguf", &content)]);
        let net = Net::new(&content, &[]);
        let go = AtomicBool::new(false);
        let problem = run(&place, &net, &model, SPARE + 399_999, &go, &|_| {}).unwrap_err();
        assert_eq!((problem.code, problem.subject.as_deref(), net.asked.lock().unwrap().len()), (ErrorCode::NotEnoughDisk, Some("1 GB"), 0));
        put(&place.library().part(&model.files[0]), &content[..200_000]);
        run(&place, &net, &model, SPARE + 200_000, &go, &|_| {}).unwrap();
    }

    #[test]
    fn gets_only_what_is_missing() {
        let (place, content) = (Place::new(), content());
        let model = entry("m", vec![file(Role::Vision, "v.gguf", b"eyes"), file(Role::Weights, "w.gguf", &content)]);
        put(&place.library().place(&model.files[0]), b"eyes");
        let net = Net::new(&content, &[]);
        let last = Mutex::new(Progress::default());
        run(&place, &net, &model, u64::MAX, &AtomicBool::new(false), &|progress| *last.lock().unwrap() = progress).unwrap();
        assert_eq!((net.asked.lock().unwrap().len(), *last.lock().unwrap()), (1, Progress { done: 400_004, total: 400_004 }));
    }
}
