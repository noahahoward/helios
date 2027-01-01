use super::*;
use helios_core::{Arbiter, Hold, Point, StopSignal};
use helios_fast::Fingers;
use helios_platform::{MenuCommand, Role};
use helios_test::{FakeInput, FakeScreen, World, control};
use std::sync::{Arc, Mutex};

const BPM: u32 = 240;

/// A music app that is pretended: its numbers run as soon as it records, and when that ends the notes that were played are in its editor.
struct Studio {
    screen: Arc<FakeScreen>,
    input: Arc<FakeInput>,
    hand: Hand,
}
/// Makes this pretended app one that records what is played.
pub(crate) fn can_record(screen: &Arc<FakeScreen>, input: &Arc<FakeInput>, bpm: u32) {
    let value = |name: &str, value: &str, at| Element { value: Some(value.into()), ..control(Role::Other, name, at) };
    let button = |name: &str, at| Element { actions: vec![Action::Press], ..control(Role::Checkbox, name, at) };
    let all = vec![value("bar", "9", 0), value("beat", "3", 1), value("Tempo", &bpm.to_string(), 2), button("Record", 3), button("Play", 4)];
    screen.world().tree.elements.extend(all);
    let command = |path: [&str; 2]| MenuCommand { path: path.map(String::from).to_vec(), keys: String::new(), is_enabled: true, is_on: false };
    screen.world().commands = vec![command(["GarageBand", "About"]), command(["Window", PIANO]), command(["View", EDITOR])];
    screen.on_press(PIANO, |world| world.beside = Some((PIANO.into(), vec![])));
    let is_on = |world: &mut World, name: &str, on: bool| world.find(name).unwrap().states = if on { vec![State::On] } else { vec![] };
    screen.on_press("Record", move |world| {
        is_on(world, "Record", true);
        is_on(world, "Play", true);
        // A short count-in, and then the first bar.
        world.song = Some((Instant::now() + Duration::from_millis(300), bpm));
    });
    let played = input.clone();
    screen.on_press("Play", move |world| {
        is_on(world, "Record", false);
        is_on(world, "Play", false);
        world.song = None;
        let many = played.peek().iter().filter(|line| line.ends_with(" down") && !line.starts_with(['x', 'z']) && !line.starts_with("left")).count();
        world.tree.elements.extend((0..many).map(|note| control(Role::Other, &format!("{A_NOTE}{note}"), 10)));
    });
}

/// A new track asks what it shall be, and its sounds stand in two lists. Only this kind of track can be made.
pub(crate) fn has_sounds(screen: &Arc<FakeScreen>, kind: &'static str) {
    let mut world = screen.world();
    world.commands.push(MenuCommand { path: vec!["Track".into(), NEW_TRACK.into()], keys: String::new(), is_enabled: true, is_on: false });
    let inside = |role: Role, label: &str, depth: u16, at: u16| Element { depth, ..control(role, label, at) };
    world.tree.elements.extend([
        inside(Role::List, LIBRARY, 1, 12),
        inside(Role::List, "", 2, 13),
        inside(Role::Text, "Bass", 3, 14),
        inside(Role::Text, "Drum Kit", 3, 15),
        inside(Role::Text, "downloadable Synthesizer", 3, 16),
        inside(Role::List, "", 2, 17),
        inside(Role::Text, "SoCal", 3, 18),
    ]);
    drop(world);
    screen.on_press(NEW_TRACK, move |world| {
        world.tree.elements.push(control(Role::Radio, kind, 20));
        world.tree.elements.push(Element { actions: vec![Action::Press], ..control(Role::Button, CREATE, 21) });
    });
    screen.on_press("MIDI, Software Instrument", |world| world.find("MIDI, Software Instrument").unwrap().states = vec![State::On]);
    screen.on_press(CREATE, |world| world.tree.elements.retain(|element| !matches!(element.role, Role::Radio) && element.label != CREATE));
}

impl Studio {
    fn new() -> Self {
        let screen = FakeScreen::new("com.apple.garageband10", "GarageBand", vec![]);
        let input = Arc::new(FakeInput::at(Point { x: 5.0, y: 5.0 }));
        can_record(&screen, &input, BPM);
        let (arbiter, signal) = (Arbiter::default(), StopSignal::default());
        let permissions = helios_test::FakePermissions::default();
        permissions.set(|granted| granted.all = true);
        let hand = Hand {
            cursor: None,
            reader: screen.clone(),
            apps: screen.clone(),
            around: screen.clone(),
            fingers: Arc::new(Fingers::new(input.clone(), arbiter.clone())),
            approvals: crate::Approvals::new(signal.clone()),
            arbiter,
            signal,
            goes_along: Arc::new(|| true),
            own_pid: 1,
            typed_over: Default::default(),
            signed_in: Default::default(),
            logins: Default::default(),
            allowance: crate::Allowance::new(Arc::new(permissions)),
        };
        Self { screen, input, hand }
    }
    fn play(&self, notes: &[Note]) -> Result<Played> {
        let app = self.screen.world().tree.app.clone();
        Musician { hand: &self.hand, app: &app, epoch: self.hand.arbiter.epoch(), stop: self.hand.signal.token() }.play(notes, BPM)
    }
}
fn beat() -> Vec<Note> {
    [(0, 36), (4, 38), (8, 36), (12, 42)].map(|(at, pitch)| Note { at, long: 1, pitch }).to_vec()
}

#[test]
fn plays_in_time_with_the_song_and_sees_its_notes() {
    let studio = Studio::new();
    let begin = Instant::now();
    assert!(matches!(studio.play(&beat()), Ok(Played::Recorded(4))));
    // The count-in, two bars, and then this one.
    assert!(begin.elapsed() >= Duration::from_millis(300 + 2000 + 700), "{:?}", begin.elapsed());
    let keys = studio.input.log();
    let (octave, music) = keys.split_at(keys.iter().position(|line| line == "a down").unwrap());
    assert_eq!(
        (octave.iter().filter(|line| *line == "z down").count(), octave.iter().filter(|line| *line == "x down").count()),
        (10, 3),
        "36 is three octaves up"
    );
    assert_eq!(music, ["a down", "a up", "s down", "s up", "a down", "a up", "t down", "t up"]);
    assert!(studio.screen.world().song.is_none(), "nothing goes on recording");
}

/// Seen with the owner's project: it went round and round in four bars.
#[test]
fn a_part_that_goes_round_is_switched_off_for_it_and_on_again() {
    let studio = Studio::new();
    studio.screen.world().tree.elements.push(Element { states: vec![State::On], ..control(Role::Checkbox, CYCLE, 11) });
    let order = Arc::new(Mutex::new(vec![]));
    let seen = order.clone();
    studio.screen.on_press(CYCLE, move |world| {
        let states = &mut world.find(CYCLE).unwrap().states;
        *states = if states.contains(&State::On) { vec![] } else { vec![State::On] };
        seen.lock().unwrap().push(states.contains(&State::On));
    });
    assert!(matches!(studio.play(&beat()), Ok(Played::Recorded(4))));
    assert_eq!(*order.lock().unwrap(), [false, true]);
}

/// The app takes the tempo of the piece, or keeps its own. Then it is played at that one.
#[test]
fn the_song_gets_the_tempo_of_the_piece_if_it_takes_it() {
    let studio = Studio::new();
    let app = studio.screen.world().tree.app.clone();
    let musician = Musician { hand: &studio.hand, app: &app, epoch: studio.hand.arbiter.epoch(), stop: studio.hand.signal.token() };
    assert_eq!(musician.tempo(140).unwrap(), Some(140));
    studio.screen.world().only_keys = true;
    assert_eq!(musician.tempo(90).unwrap(), Some(140), "it does not take it");
    studio.screen.world().tree.elements.retain(|element| element.label != TEMPO);
    assert_eq!(musician.tempo(90).unwrap(), None);
}

/// Without the piano the same letters are shortcuts.
#[test]
fn presses_nothing_without_the_piano() {
    let studio = Studio::new();
    studio.screen.world().commands.clear();
    assert!(matches!(studio.play(&beat()), Ok(Played::Not(why)) if why.contains("piano")));
    assert!(studio.input.log().is_empty());
    let elsewhere = Studio::new();
    elsewhere.screen.world().front.pid = 99;
    assert!(matches!(elsewhere.play(&beat()), Ok(Played::Not(_))));
    assert!(elsewhere.input.log().is_empty());
}

#[test]
fn stops_playing_when_the_piano_goes_and_ends_the_recording() {
    let studio = Studio::new();
    let screen = studio.screen.clone();
    // After the octaves, with the first key of the music.
    studio.input.then_after(27, move || screen.world().beside = None);
    let long: Vec<Note> = (0..16).map(|at| Note { at, long: 1, pitch: 36 + (at % 2) as u8 * 2 }).collect();
    assert!(studio.play(&long).is_err());
    assert!(studio.input.held().is_empty() && studio.screen.world().song.is_none());
    let keys = studio.input.log().iter().filter(|line| line.ends_with(" down")).count();
    assert!(keys < 13 + 16, "{keys}");
}

#[test]
fn a_stop_ends_it_and_says_nothing_else() {
    let studio = Studio::new();
    let (arbiter, fingers) = (studio.hand.arbiter.clone(), studio.hand.fingers.clone());
    studio.input.then_after(28, move || {
        arbiter.hold(Hold::Stopped);
        _ = &fingers;
    });
    assert_eq!(studio.play(&beat()).err().map(|problem| problem.code), Some(ErrorCode::Stopped));
    assert!(studio.input.held().is_empty() && studio.screen.world().song.is_none());
}

/// The button does not show that it records, and the stop comes while it waits for that. It is ended all the same.
#[test]
fn a_recording_never_goes_on_by_itself() {
    let studio = Studio::new();
    let signal = studio.hand.signal.clone();
    studio.screen.on_press("Record", move |_| signal.trip(helios_core::StopReason::Button));
    assert!(studio.play(&beat()).is_err());
    assert!(studio.screen.world().song.is_none(), "it was stopped");
    // One that the user has begun is theirs.
    let theirs = Studio::new();
    theirs.screen.world().find("Record").unwrap().states = vec![State::On];
    assert!(matches!(theirs.play(&beat()), Ok(Played::Not(why)) if why.contains("already")));
    assert!(theirs.input.log().is_empty() && theirs.screen.world().find("Record").unwrap().states.contains(&State::On));
}

/// "I cannot see it" is no "it has ended".
#[test]
fn what_cannot_be_seen_is_not_said_to_have_ended() {
    let gone = Studio::new();
    gone.screen.on_press("Play", |world| world.tree.elements.retain(|element| element.label != "Record"));
    assert!(matches!(gone.play(&beat()), Ok(Played::Not(why)) if why.contains("nobody can see")));
}

/// The user has used the Mac since the piece was wanted.
#[test]
fn nothing_is_pressed_after_the_user_had_the_mac() {
    let studio = Studio::new();
    has_sounds(&studio.screen, "MIDI, Software Instrument");
    let app = studio.screen.world().tree.app.clone();
    let musician = Musician { hand: &studio.hand, app: &app, epoch: studio.hand.arbiter.epoch(), stop: studio.hand.signal.token() };
    studio.hand.arbiter.hold(Hold::User);
    studio.hand.arbiter.release(Hold::User);
    for end in [musician.new_track().err(), musician.tempo(99).err(), musician.sound(&|_| Ok(Some(0))).err(), musician.play(&beat(), BPM).err()] {
        assert_eq!(end.map(|problem| problem.code), Some(ErrorCode::Stopped));
    }
    assert!(studio.screen.log().iter().all(|line| !line.starts_with("press")) && studio.input.log().is_empty());
}

/// While the model chooses, the list moves or something comes over it.
#[test]
fn a_sound_is_only_clicked_where_it_lies() {
    for is_covered in [false, true] {
        let studio = Studio::new();
        has_sounds(&studio.screen, "MIDI, Software Instrument");
        let app = studio.screen.world().tree.app.clone();
        let musician = Musician { hand: &studio.hand, app: &app, epoch: studio.hand.arbiter.epoch(), stop: studio.hand.signal.token() };
        let pick = |names: &[String]| {
            let mut world = studio.screen.world();
            let drum = world.find("Drum Kit").unwrap();
            (drum.frame.y, drum.visible) = (900.0, Some(helios_core::Rect::new(20.0, 900.0, 100.0, 20.0)));
            world.lies_there = is_covered.then(|| control(Role::Button, "Delete", 3));
            Ok(names.iter().position(|name| name == "Drum Kit" || name == "SoCal"))
        };
        let sound = musician.sound(&pick).unwrap();
        assert_eq!(sound.as_deref(), if is_covered { None } else { Some("SoCal") });
        assert_eq!(studio.input.log().contains(&"move 70 910".to_string()), !is_covered);
    }
}

/// It says what it can see and no more.
#[test]
fn says_only_what_stands_there() {
    let missing = Studio::new();
    missing.screen.before_read(1, |_| ());
    missing.screen.world().commands.retain(|one| one.path[1] != EDITOR);
    // The editor is not there, so nothing tells of the notes.
    missing.screen.on_press("Play", |world| world.tree.elements.retain(|element| !element.label.starts_with(A_NOTE)));
    assert!(matches!(missing.play(&beat()), Ok(Played::Unseen)));
    let fewer = Studio::new();
    fewer.screen.on_press("Play", |world| {
        let last = world.tree.elements.iter().rposition(|element| element.label.starts_with(A_NOTE)).unwrap();
        world.tree.elements.remove(last);
    });
    assert!(matches!(fewer.play(&beat()), Ok(Played::Not(why)) if why.contains("not all notes")));
}
