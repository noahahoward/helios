//! A film that is only pretended: grey, with one red frame and one movement that stops, and a model that answers from a list.
use super::*;
use helios_core::Rect;
use helios_platform::film::{Facts, Sample, Scanned, Small};
use std::{ops::Range, sync::Mutex};

const FPS: f64 = 20.0;
struct Pretended {
    seconds: f64,
    red: Option<usize>,
    /// Until this frame something moves, for a quarter of a second.
    stops: Option<usize>,
    asked: Mutex<Vec<f64>>,
}
fn reel() -> Pretended {
    Pretended { seconds: 60.0, red: None, stops: None, asked: Mutex::default() }
}
impl Reel for Pretended {
    fn facts(&self) -> Facts {
        Facts { seconds: self.seconds, fps: FPS, width: 320, height: 180, has_sound: false }
    }
    fn index(&self, _: Stop) -> Result<Vec<Sample>> {
        Ok((0..(self.seconds * FPS) as usize).map(|frame| Sample { at: frame as f64 / FPS, bytes: 1000, is_whole: frame % 40 == 0 }).collect())
    }
    fn scan(&self, range: Range<f64>, _: usize, _: Stop, each: &mut dyn FnMut(usize, Small)) -> Result<Scanned> {
        let frames = (range.start * FPS).ceil() as usize..((range.end * FPS).ceil() as usize).min((self.seconds * FPS) as usize);
        for frame in frames.clone() {
            let (luma, red) = if self.red == Some(frame) { (54, 255) } else { (128, 128) };
            let mut luma = vec![luma; 64 * 36];
            if let Some(stop) = self.stops.filter(|stop| frame <= *stop) {
                // A bright bar that goes on by some columns with every frame, and stands still from then on.
                let place = (frame + 5).saturating_sub(stop) * 8;
                luma.chunks_mut(64).for_each(|row| row[place..place + 10].fill(230));
            } else if self.stops.is_some() {
                luma.chunks_mut(64).for_each(|row| row[40..50].fill(230));
            }
            let blue = if red == 255 { 99 } else { 128 };
            each(0, Small { at: frame as f64 / FPS, width: 64, height: 36, luma, colour: [blue, red].repeat(32 * 18) });
        }
        Ok(Scanned { frames: frames.len() as u64, is_whole: true })
    }
    fn picture_at(&self, at: f64, _: u32, _: Stop) -> Result<Picture> {
        self.asked.lock().unwrap().push(at);
        Ok(Picture { rgba: vec![90; 16 * 9 * 4], width: 16, height: 9, captured: Rect::default() })
    }
    fn sound(&self, _: Range<f64>, _: Stop) -> Result<Option<Vec<f32>>> {
        Ok(None)
    }
}
struct NoFilms;
impl Films for NoFilms {
    fn open(&self, _: &Path, _: Stop) -> Result<Box<dyn Reel>> {
        Err(Problem::new(ErrorCode::FileNotFound))
    }
}
fn cinema() -> Cinema {
    Cinema { films: Arc::new(NoFilms), jpeg: Arc::new(|picture| Ok(vec![picture.width as u8])) }
}
/// Runs the search with these answers of a model, and says what was asked.
fn finds(reel: &Pretended, what: (&str, bool), answers: &[&str]) -> (Option<Found>, Vec<String>) {
    let signal = StopSignal::default();
    let (left, asked) = (Mutex::new(answers.iter()), Mutex::new(vec![]));
    let asks = |_: &str, messages: Vec<Message>, _: (&str, &str, &str)| {
        let words = messages.iter().flat_map(|message| &message.parts).filter_map(|part| if let Part::Text(text) = part { Some(text.clone()) } else { None });
        asked.lock().unwrap().push(words.collect::<Vec<_>>().join(" / "));
        Ok(Json::parse(left.lock().unwrap().next().expect("asked too often").as_bytes()).unwrap())
    };
    let cinema = cinema();
    let stop = (&signal, signal.token());
    let sheets = whole(&cinema, reel, stop).unwrap();
    let found = search((&cinema, reel, &sheets), what, &asks, stop).unwrap();
    (found, asked.into_inner().unwrap())
}

#[test]
fn understands_which_moment_is_meant() {
    let happens = |what: &str, is_sudden: bool| Some(Wanted::Happens { what: what.into(), is_sudden });
    for (wish, meant) in [
        ("find me the frame where he jumps on the trampoline", happens("he jumps on the trampoline", true)),
        ("Find the frame where he slams his fist on his desk repeatedly.", happens("he slams his fist on his desk repeatedly", true)),
        ("pause at the part where the dog looks into the camera", happens("the dog looks into the camera", false)),
        ("take me to the scene in which they sit around a fire, please", happens("they sit around a fire", false)),
        ("go to the moment she opens the door", happens("she opens the door", false)),
        ("find the part with the red car", happens("the red car", false)),
        ("In QuickTime, go to the frame where the screen turns red.", Some(Wanted::Colour(Colour::Red))),
        ("find the frame that is blue", happens("is blue", false)),
    ] {
        assert_eq!(wanted(wish, false), meant, "{wish}");
    }
    for wish in [
        "find a film about dogs",
        "pause the video",
        "what happens in this video?",
        "tell me when the game begins",
        "show me my downloads",
        "go to the kitchen",
    ] {
        assert_eq!(wanted(wish, false), None, "{wish}");
    }
    // In front of a player "where" is a place in the film.
    assert_eq!(wanted("show me where the old man sits up", true), happens("the old man sits up", false));
    assert_eq!(wanted("go to where he falls", true), happens("he falls", true));
    for (wish, in_player) in [("show me where the old man sits up", false), ("show me where I can find the settings", true), ("where is the file saved?", true)]
    {
        assert_eq!(wanted(wish, in_player), None, "{wish}");
    }
}

#[test]
fn finds_the_second_then_the_frame_and_looks_at_it() {
    let film = reel();
    let answers = [r#"{"seen":"a jump","numbers":[31,32]}"#, r#"{"seen":"in the air","numbers":[31.4]}"#, r#"{"seen":"a man in the air","fits":true}"#];
    let (found, asked) = finds(&film, ("he waves", false), &answers);
    assert_eq!(found, Some(Found { at: 31.4, seen: "a man in the air".into(), is_sure: true }));
    assert!(asked[0].contains("whole film") && asked[1].contains("a short part") && asked[2].contains("Does this frame show it"));
    let looked = film.asked.lock().unwrap();
    assert_eq!(looked.iter().filter(|at| at.fract() == 0.0).count().min(60), 60, "one picture for every second");
}

/// What was named first turns out to be something else, so the next place is looked at.
#[test]
fn goes_on_if_the_frame_does_not_show_it() {
    let answers = [
        r#"{"seen":"?","numbers":[10,11,40]}"#,
        r#"{"seen":"?","numbers":[10.2]}"#,
        r#"{"seen":"a chair","fits":false}"#,
        r#"{"seen":"?","numbers":[40.5]}"#,
        r#"{"seen":"he waves","fits":true}"#,
    ];
    assert_eq!(finds(&reel(), ("he waves", false), &answers).0.map(|found| (found.at, found.is_sure)), Some((40.5, true)));
    let none = [r#"{"seen":"?","numbers":[10]}"#, r#"{"seen":"?","numbers":[10.2]}"#, r#"{"seen":"a chair","fits":false}"#];
    assert_eq!(finds(&reel(), ("he waves", false), &none).0.map(|found| found.is_sure), Some(false), "then it says that it is not sure");
    assert_eq!(finds(&reel(), ("he waves", false), &[r#"{"seen":"nothing","numbers":[]}"#]).0, None);
    let mad = [r#"{"seen":"?","numbers":[900,-3,20]}"#, r#"{"seen":"?","numbers":[77]}"#, r#"{"seen":"a chair","fits":false}"#];
    assert_eq!(finds(&reel(), ("he waves", false), &mad).0.map(|found| found.at), Some(20.0), "a number that was on no picture counts for nothing");
}

/// The model says "about there", and the frame is the one in which the movement ends.
#[test]
fn a_hit_is_the_frame_in_which_the_movement_ends() {
    let film = Pretended { stops: Some(605), ..reel() };
    let answers = [r#"{"seen":"a fist","numbers":[30]}"#, r#"{"seen":"a fist","numbers":[30.1]}"#, r#"{"seen":"a fist on a desk","fits":true}"#];
    let (found, _) = finds(&film, ("he slams his fist on his desk", true), &answers);
    let at = found.unwrap().at;
    assert!((at - 605.0 / FPS).abs() <= 2.0 / FPS, "{at}");
}

#[test]
fn a_single_red_frame_is_found_without_a_model() {
    let signal = StopSignal::default();
    let film = Pretended { red: Some(777), ..reel() };
    let at = of_colour(&film, Colour::Red, (&signal, signal.token())).unwrap();
    assert!(at.is_some_and(|at| (at - 777.0 / FPS).abs() < 1e-6), "{at:?}");
    assert_eq!(of_colour(&film, Colour::Green, (&signal, signal.token())).unwrap(), None);
    assert_eq!((clock(214.64), clock(3.0), clock(59.96)), ("3:34.6".into(), "0:03.0".into(), "1:00.0".into()));
}

/// Seen in the first try with a real player: the right seconds were named, and close up the model saw it nowhere. All of it was thrown away.
#[test]
fn what_was_named_first_is_not_lost_in_the_second_look() {
    let answers = [r#"{"seen":"?","numbers":[20]}"#, r#"{"seen":"?","numbers":[]}"#, r#"{"seen":"he waves","fits":true}"#];
    let (found, asked) = finds(&reel(), ("he waves", false), &answers);
    assert_eq!(found.map(|found| (found.at, found.is_sure)), Some((20.0, true)));
    assert!(asked.iter().all(|asked| asked.contains(r#"{"seen":""#)), "each question shows what an answer looks like: {asked:?}");
}

#[test]
fn a_frame_is_counted_as_players_count() {
    let signal = StopSignal::default();
    let stop = (&signal, signal.token());
    for (at, frame) in [(0.0, 0), (1.0 / FPS, 1), (31.4, 628), (31.43, 628), (31.45 - 1e-9, 629), (59.99, 1199), (900.0, 1199)] {
        assert_eq!(frame_at(&reel(), at, stop), Some(frame), "{at}");
    }
    // Seen in the player: frames that are missing are not counted.
    let uneven = [0.0, 0.017, 0.05, 0.067, 0.333];
    for (at, frame) in [(0.02, 1), (0.05, 2), (0.3, 3), (0.332, 4), (9.0, 4)] {
        assert_eq!(frame_of(&uneven, at), Some(frame), "{at}");
    }
    assert_eq!(frame_of(&[], 1.0), None);
}

/// Seen in the first tries: eight seconds of one place were named, and it was taken for three places. The clear one came later in the film.
#[test]
fn of_several_places_the_clearest_is_taken() {
    let fits = |words: &str| format!(r#"{{"seen":"{words}","fits":true}}"#);
    let (one, other) = (fits("an arm"), fits("both arms wide"));
    let near = |at: f64| format!(r#"{{"seen":"?","numbers":[{at}]}}"#);
    let (first, second) = (near(20.2), near(50.4));
    let script = |choice: &'static str| vec![r#"{"seen":"?","numbers":[20,21,22,23,24,50]}"#, &first, &one, &second, &other, choice];
    let (found, asked) = finds(&reel(), ("he spreads his arms", false), &script(r#"{"seen":"?","numbers":[2]}"#));
    assert_eq!(found.map(|found| (found.at, found.seen)), Some((50.4, "both arms wide".into())));
    assert!(asked[5].contains("Picture 1:") && asked[5].contains("Picture 2:"), "{}", asked[5]);
    let (found, _) = finds(&reel(), ("he spreads his arms", false), &script(r#"{"seen":"?","numbers":[9]}"#));
    assert_eq!(found.map(|found| found.at), Some(20.2), "a picture that is not there chooses nothing");
}
