//! Finding a moment in a film file. The system reads the file (`Films`); what is worked out from that is the same on every
//! system: where in a long film to look first (`candidates`), what happens in the frames (`detect`), and the sheets of small
//! numbered pictures a model reads (`sheets`). Times are seconds from the start of the film.
mod candidates;
mod detect;
mod sheets;

pub use candidates::{Candidate, candidates};
pub use detect::{Best, Colour, Impact, Look, Onset, Repeated, Span, Watch, best_frame, black, cuts, fills, impacts, odd_frames, onsets, repeated, stills};
pub use sheets::{CELL_WIDTH, COLUMNS, ROWS, sheets};

use crate::Picture;
use helios_core::{Result, StopSignal, StopToken};
use std::{ops::Range, path::Path};

/// Asked about between frames and while waiting. After a stop a call ends with `Stopped`.
pub type Stop<'a> = (&'a StopSignal, StopToken);

/// Samples of sound a second.
pub const SOUND_RATE: u32 = 16_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    pub seconds: f64,
    /// Frames a second, on average.
    pub fps: f64,
    /// As it is shown, so upright.
    pub width: u32,
    pub height: u32,
    pub has_sound: bool,
}

/// One frame as the file stores it, packed. Nothing has been unpacked to know this.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub at: f64,
    pub bytes: u64,
    /// It can be unpacked without any frame before it.
    pub is_whole: bool,
}

/// One frame, unpacked and made small: brightness for every pixel, colour for every 2 × 2 of them, both from 0 to 255. It
/// lies as it is stored: in a film that its file turns, on its side. `Facts` and `picture_at` are upright.
#[derive(Clone)]
pub struct Small {
    pub at: f64,
    /// Both even.
    pub width: usize,
    pub height: usize,
    /// `width` × `height`.
    pub luma: Vec<u8>,
    /// Blue and red difference by turns (Cb, Cr), `width` / 2 pairs in each of `height` / 2 rows.
    pub colour: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scanned {
    pub frames: u64,
    /// False if the file is broken or cut off: then only what could be read has been handed out.
    pub is_whole: bool,
}

pub trait Films: Send + Sync {
    /// `FileNotFound`, or `FileNotReadable` if there is no film in it that the system can read.
    fn open(&self, path: &Path, stop: Stop) -> Result<Box<dyn Reel>>;
}

/// One film.
pub trait Reel: Send + Sync {
    fn facts(&self) -> Facts;
    /// Every frame the file lists, in the order they are stored, which is not always the order they are shown.
    fn index(&self, stop: Stop) -> Result<Vec<Sample>>;
    /// Every frame shown from `range.start` to before `range.end`, small. The range is read in up to `most_threads` parts at
    /// the same time. `each` is called on the calling thread with the number of the part, in order of time within a part.
    fn scan(&self, range: Range<f64>, most_threads: usize, stop: Stop, each: &mut dyn FnMut(usize, Small)) -> Result<Scanned>;
    /// The very frame shown at this time, at most `width` pixels wide.
    fn picture_at(&self, at: f64, width: u32, stop: Stop) -> Result<Picture>;
    /// The sound in this range, one channel at `SOUND_RATE`, its first sample at `range.start`. None if there is none. One
    /// call hands out ten minutes at most. `FileNotReadable` for a hole of more than 5 s, also one at the start of the range.
    fn sound(&self, range: Range<f64>, stop: Stop) -> Result<Option<Vec<f32>>>;
}
