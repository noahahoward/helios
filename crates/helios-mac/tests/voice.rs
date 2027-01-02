//! The voice and the dictation of the real macOS, in memory only. Never opens the microphone, never plays anything, never asks for a
//! permission. On the main thread, because the system hands the voice over there.
#[cfg(target_os = "macos")]
fn main() {
    use helios_core::{ErrorCode, Problem};
    use helios_mac::{MacListener, MacSound, MacSpeaker, permissions, run_main_loop};
    use helios_platform::{Allowed, Clip, Listener, Permission, Sound, Speaker};
    use std::{
        sync::{
            Arc,
            mpsc::{TryRecvError, channel},
        },
        time::{Duration, Instant},
    };

    let speaker = MacSpeaker::default();
    let speak = |words: &str| -> Clip {
        let (tell, told) = channel();
        speaker.speak(words, Box::new(move |clip| _ = tell.send(clip)));
        let start = Instant::now();
        loop {
            run_main_loop(Duration::from_millis(2));
            match told.try_recv() {
                Ok(clip) => return clip.expect("a clip"),
                Err(TryRecvError::Disconnected) => panic!("nobody was told"),
                Err(TryRecvError::Empty) => assert!(start.elapsed() < Duration::from_secs(20), "the voice does not answer"),
            }
        }
    };
    let loudest = |clip: &Clip| clip.samples.iter().fold(0.0f32, |most, sample| most.max(sample.abs()));
    let (short, long) = (speak("Done."), speak(&"This is a rather long sentence, and it goes on. ".repeat(12)));
    assert!(short.rate >= 16_000 && loudest(&short) > 0.05 && loudest(&short) <= 1.0, "somebody speaks: {}", loudest(&short));
    assert!(short.lasts() < Duration::from_secs(2), "{:?}", short.lasts());
    // The system sends tiny pieces in the middle, which are not the end.
    assert!(long.lasts() > Duration::from_secs(20), "all of it: {:?}", long.lasts());
    assert!(loudest(&speak("")) < 0.01, "nothing to say");

    // Each part refuses by itself what is not allowed. A microphone that is allowed is left alone.
    let listener = MacListener::new("en-US");
    let (allowed, may_write) = (permissions().state(Permission::Microphone), listener.ready() != Err(Problem::new(ErrorCode::SpeechNotAllowed)));
    if !may_write {
        assert_ne!(allowed, Allowed::All);
        assert_eq!(listener.begin(1, Arc::new(|_, _| panic!("nothing was begun"))).unwrap_err().code, ErrorCode::SpeechNotAllowed);
    }
    if allowed == Allowed::No || allowed == Allowed::Some && may_write {
        assert_eq!(MacSound::default().open(Arc::new(|_| panic!("nothing was opened"))).unwrap_err().code, ErrorCode::MicrophoneNotAllowed);
    }
    listener.hear(&short);
    listener.finish(std::time::Duration::ZERO);
    listener.cancel();
    assert_eq!(MacListener::new("tlh").works_here(), None, "nobody dictates in Klingon");
    println!("voice: ok, microphone and dictation allowed: {allowed:?}, works without the internet: {:?}", listener.works_here());
}

#[cfg(not(target_os = "macos"))]
fn main() {}
