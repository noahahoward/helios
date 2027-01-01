use super::*;
use helios_core::{Arbiter, Hold, Point, StopSignal};
use helios_fast::Fingers;
use helios_platform::{MenuCommand, Role};
use helios_test::{FakeInput, FakeScreen, World, control};
use std::sync::Arc;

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
            allowance: crate::Allowance::new(Arc::new(permissions)),
        };
        Self { screen, input, hand }
    }
    fn play(&self, notes: &[Note]) -> Result<Played> {
        let app = self.screen.world().tree.app.clone();
        Musician { hand: &self.hand, app: &app, stop: self.hand.signal.token() }.play(notes, self.hand.arbiter.epoch())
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
