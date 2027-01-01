//! `helios --hear-both REPORT [SECONDS]`: writes down what somebody says, once as the microphone gives it and once after the echo
//! removal of macOS, from the same moment. The sound itself is never saved. Debug builds only; start it with `open`.
use helios_core::{Settings, StopSignal};
use helios_engine::written_down;
use helios_platform::Clip;
use helios_voice::Ear;
use std::{error::Error, fs, time::Duration};

/// Its loudest and its usual level, in decibels.
fn levels(clip: &Clip) -> (f32, f32) {
    let loudest = clip.samples.iter().fold(0f32, |most, sample| most.max(sample.abs()));
    let power = clip.samples.iter().map(|sample| sample * sample).sum::<f32>() / clip.samples.len().max(1) as f32;
    (20.0 * loudest.max(1e-6).log10(), 10.0 * power.max(1e-12).log10())
}

/// How loud the quiet moments are, and how loud the ear of Helios finds the speech.
fn as_helios_hears(clip: &Clip) -> (f32, f32) {
    let pieces: Vec<Clip> = clip.samples.chunks((clip.rate as usize / 50).max(1)).map(|piece| Clip { rate: clip.rate, samples: piece.to_vec() }).collect();
    let mut quiet: Vec<f32> = pieces.iter().map(|piece| levels(piece).1).collect();
    quiet.sort_by(f32::total_cmp);
    let mut ear = Ear::default();
    pieces.iter().for_each(|piece| ear.hear(piece));
    (quiet.get(quiet.len() / 10).copied().unwrap_or(-120.0), ear.take_level().unwrap_or(-120.0))
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let report = arguments.next().ok_or("helios --hear-both REPORT [SECONDS]")?;
    let seconds = arguments.next().and_then(|word| word.parse().ok()).unwrap_or(25);
    let settings = Settings::open(&std::env::temp_dir().join(format!("helios-heard-{}/settings.json", std::process::id())));
    let shelf = crate::parts::voice(&settings).dictation.ok_or("no dictation")?;
    shelf.choose("Qwen3-ASR 1.7B");
    let keeper = shelf.keeper().clone();
    let clips = helios_mac::heard_twice(Duration::from_secs(seconds))?;
    let signal = StopSignal::default();
    let mut lines = String::new();
    for (name, clip) in ["as the microphone gives it", "after the echo removal, as Helios hears it"].iter().zip(&clips) {
        let (loudest, usual) = levels(clip);
        let text = written_down(&keeper, clip, (&signal, signal.token())).unwrap_or_else(|problem| problem.message());
        let (room, speech) = as_helios_hears(clip);
        lines += &format!("{name}: {} Hz, loudest {loudest:.0} dB, usual {usual:.0} dB, the room {room:.0} dB, speech {speech:.0} dB\n    {text}\n", clip.rate);
    }
    fs::write(report, lines)?;
    keeper.end();
    Ok(())
}
