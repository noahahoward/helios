//! Music as notes: what a model has thought up, checked, and the two ways it gets into an app. Either it is played on the keys of the computer, as on a
//! piano, or it is written as a MIDI file. The model only says which notes there are. It never says a key or a time in seconds.
use helios_core::Json;
use std::time::Duration;

/// So many sixteenth notes are one bar.
pub const BAR: u32 = 16;
/// A part is this many bars long, and repeats within them.
pub const BARS: u32 = 8;

/// One note. Times are in sixteenths from the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Note {
    pub at: u32,
    pub long: u32,
    /// As MIDI counts them: 60 is the C in the middle.
    pub pitch: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Drums,
    Bass,
    Chords,
    Lead,
}
const VOICES: [(&str, Voice); 4] = [("drums", Voice::Drums), ("bass", Voice::Bass), ("chords", Voice::Chords), ("lead", Voice::Lead)];
impl Voice {
    pub fn word(self) -> &'static str {
        VOICES.iter().find(|(_, voice)| *voice == self).map_or("", |(word, _)| word)
    }
    /// What sort of instrument it is for.
    pub fn sound(self) -> &'static str {
        match self {
            Self::Drums => "a drum kit",
            Self::Bass => "a bass",
            Self::Chords => "a piano or an organ",
            Self::Lead => "a guitar or a synthesizer",
        }
    }
}

/// Which parts a kind of piece has. Asked for the parts themselves, a model leaves the drums out of a trap beat.
const KINDS: [(&str, &[Voice]); 7] = [
    ("beat", &[Voice::Drums, Voice::Bass, Voice::Chords]),
    ("song", &[Voice::Drums, Voice::Bass, Voice::Chords, Voice::Lead]),
    ("melody", &[Voice::Lead]),
    ("bass", &[Voice::Bass]),
    ("drums", &[Voice::Drums]),
    ("chords", &[Voice::Chords]),
    ("chords and melody", &[Voice::Chords, Voice::Lead]),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub name: String,
    pub bpm: u32,
    /// Only those that were wanted, each with its notes in order.
    pub parts: Vec<(Voice, Vec<Note>)>,
}

const ROOTS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const MODES: [(&str, [i32; 7]); 4] =
    [("minor", [0, 2, 3, 5, 7, 8, 10]), ("major", [0, 2, 4, 5, 7, 9, 11]), ("dorian", [0, 2, 3, 5, 7, 9, 10]), ("phrygian", [0, 1, 3, 5, 7, 8, 10])];
/// The kick, the snare and the closed hat, where every drum kit has them.
const DRUMS: [(&str, u8); 3] = [("kick", 36), ("snare", 38), ("hat", 42)];

impl Piece {
    /// From the form that a model has filled in. None if anything in it makes no sense.
    pub fn read(json: &Json) -> Option<Self> {
        let number = |json: &Json, key: &str, from: i64, to: i64| json.get(key)?.as_int().filter(|number| (from..=to).contains(number));
        let name = json.get("name")?.as_str().filter(|name| name.chars().count() <= 40 && !name.chars().any(char::is_control))?;
        let bpm = u32::try_from(number(json, "bpm", 50, 200)?).ok()?;
        let root = ROOTS.iter().position(|root| Some(*root) == json.get("root").and_then(Json::as_str))? as i32;
        let (_, scale) = MODES.iter().find(|(mode, _)| Some(*mode) == json.get("mode").and_then(Json::as_str))?;
        let pitch = |base: i32, step: i32| u8::try_from(base + root + 12 * step.div_euclid(7) + scale[step.rem_euclid(7) as usize]).ok();
        let (_, voices) = KINDS.iter().find(|(kind, _)| Some(*kind) == json.get("what").and_then(Json::as_str))?;
        // Two bars that repeat. A number is a step of the scale, a dash holds the note before it, a dot is silence. Models write such rows with a rhythm.
        // As lists of times and lengths the same tunes were slow and stiff.
        let line = |key: &str, base: i32| -> Option<Vec<Note>> {
            let rows = json.get(key)?.as_list().filter(|rows| rows.len() == 2)?;
            let signs = rows.iter().map(|row| row.as_str().filter(|row| row.len() == BAR as usize)).collect::<Option<Vec<_>>>()?.concat();
            let mut notes: Vec<Note> = vec![];
            let mut sounds = false;
            for (at, sign) in (0u32..).zip(signs.chars()) {
                match sign {
                    '1'..='9' => {
                        notes.push(Note { at, long: 1, pitch: pitch(base, sign.to_digit(10)? as i32 - 1)? });
                        sounds = true;
                    }
                    '-' if sounds => notes.last_mut()?.long += 1,
                    '-' | '.' => sounds = false,
                    _ => return None,
                }
            }
            Some((0..BARS / 2).flat_map(|time| notes.iter().map(move |note| Note { at: note.at + time * 2 * BAR, ..*note })).collect())
        };
        let mut parts: Vec<(Voice, Vec<Note>)> = vec![];
        for (_, voice) in VOICES.iter().filter(|(_, voice)| voices.contains(voice)) {
            let mut notes = match voice {
                Voice::Drums => {
                    let mut all = vec![];
                    for (key, pitch) in DRUMS {
                        let hits = json.get(key)?.as_str().filter(|hits| hits.len() == BAR as usize && hits.bytes().all(|sign| matches!(sign, b'x' | b'.')))?;
                        let places = || hits.bytes().enumerate().filter(|(_, sign)| *sign == b'x').map(|(at, _)| at as u32);
                        all.extend((0..BARS).flat_map(|bar| places().map(move |at| Note { at: bar * BAR + at, long: 1, pitch })));
                    }
                    all
                }
                Voice::Bass => line("bass", 36)?,
                Voice::Lead => line("lead", 60)?,
                Voice::Chords => {
                    let steps = json.get("chords")?.as_list().filter(|steps| steps.len() == 4)?;
                    let steps = steps.iter().map(|step| step.as_int().filter(|step| (1..=7).contains(step))).collect::<Option<Vec<_>>>()?;
                    let chord = |bar: u32| {
                        let first = steps[bar as usize % 4] as i32 - 1;
                        [0, 2, 4].map(|up| pitch(48, first + up).map(|pitch| Note { at: bar * BAR, long: BAR, pitch }))
                    };
                    (0..BARS).flat_map(chord).collect::<Option<Vec<_>>>()?
                }
            };
            tidy(&mut notes);
            parts.push((*voice, notes));
        }
        (!parts.is_empty() && parts.iter().all(|(_, notes)| !notes.is_empty())).then(|| Self { name: name.trim().into(), bpm, parts })
    }

    /// How long a sixteenth note is.
    pub fn unit(&self) -> Duration {
        unit(self.bpm)
    }

    /// The same as a MIDI file, with a track for each part. Any music app can open it.
    pub fn midi(&self) -> Vec<u8> {
        const TICKS: u32 = 480;
        let chunk = |kind: &[u8; 4], body: &[u8]| [kind, &(body.len() as u32).to_be_bytes()[..], body].concat();
        let tempo = 60_000_000 / self.bpm;
        let mut file = chunk(b"MThd", &[&1u16.to_be_bytes()[..], &(self.parts.len() as u16 + 1).to_be_bytes(), &(TICKS as u16).to_be_bytes()].concat());
        file.extend(chunk(b"MTrk", &[&[0, 0xff, 0x51, 3][..], &tempo.to_be_bytes()[1..], &[0, 0xff, 0x2f, 0]].concat()));
        for (voice, notes) in &self.parts {
            // Drums have a channel of their own. The others get a bass, strings and a lead sound.
            let (channel, sound) = match voice {
                Voice::Drums => (9u8, None),
                Voice::Bass => (0, Some(38u8)),
                Voice::Chords => (1, Some(89)),
                Voice::Lead => (2, Some(81)),
            };
            let name = voice.word().as_bytes();
            let mut body = [&[0, 0xff, 3, name.len() as u8][..], name].concat();
            body.extend(sound.into_iter().flat_map(|sound| [0, 0xc0 | channel, sound]));
            let (start, end) = (|note: &Note| note.at * TICKS / 4, |note: &Note| (note.at + note.long) * TICKS / 4 - 5);
            let mut events: Vec<(u32, bool, u8)> = notes.iter().flat_map(|note| [(start(note), true, note.pitch), (end(note), false, note.pitch)]).collect();
            events.sort();
            let mut now = 0;
            for (at, is_on, pitch) in events {
                body.extend(as_length(at - now));
                body.extend(if is_on { [0x90 | channel, pitch, 100] } else { [0x80 | channel, pitch, 0] });
                now = at;
            }
            body.extend([0, 0xff, 0x2f, 0]);
            file.extend(chunk(b"MTrk", &body));
        }
        file
    }
}

fn unit(bpm: u32) -> Duration {
    Duration::from_secs(15) / bpm
}

/// As MIDI writes a time: seven bits in each byte, and a one before them if more follow.
fn as_length(mut ticks: u32) -> Vec<u8> {
    let mut bytes = vec![(ticks & 127) as u8];
    while ticks > 127 {
        ticks >>= 7;
        bytes.insert(0, (ticks & 127) as u8 | 128);
    }
    bytes
}

/// In order, no note twice, and none that still sounds when the same one begins again: a key cannot go down twice.
fn tidy(notes: &mut Vec<Note>) {
    notes.sort();
    notes.dedup_by_key(|note| (note.at, note.pitch));
    for place in 0..notes.len() {
        let Note { at, pitch, .. } = notes[place];
        if let Some(next) = notes[place + 1..].iter().find(|next| next.pitch == pitch && next.at > at).map(|next| next.at) {
            notes[place].long = notes[place].long.min(next - at);
        }
    }
}

/// The keys of a computer as the keys of a piano, from a C upwards, as music apps have them: the middle row is white, the one above black.
const PIANO: [&str; 16] = ["a", "w", "s", "e", "d", "f", "t", "g", "y", "h", "u", "j", "k", "o", "l", "p"];
/// Nothing is held shorter than this, and a key is up for so long before it goes down again.
const SHORTEST: Duration = Duration::from_millis(40);
const APART: Duration = Duration::from_millis(30);

/// One key going down or up, so long after the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stroke {
    pub at: Duration,
    pub is_down: bool,
    pub key: &'static str,
}

/// The notes as keys, and the C that the "a" has to be for it. What lies outside the keys is played an octave higher or lower.
pub fn on_keys(notes: &[Note], bpm: u32) -> (u8, Vec<Stroke>) {
    let reaches = |low: u8, pitch: u8| (low..low + PIANO.len() as u8).contains(&pitch);
    // The lowest of the best ones. An app has so many octaves.
    let low = (1..=8).map(|octave| octave * 12).max_by_key(|low| (notes.iter().filter(|note| reaches(*low, note.pitch)).count(), 255 - low)).unwrap_or(48);
    let mut moved: Vec<Note> = notes
        .iter()
        .map(|note| {
            let mut pitch = note.pitch;
            while pitch < low {
                pitch += 12;
            }
            while !reaches(low, pitch) {
                pitch -= 12;
            }
            Note { pitch, ..*note }
        })
        .collect();
    tidy(&mut moved);
    let unit = unit(bpm);
    let mut strokes: Vec<Stroke> = moved
        .iter()
        .flat_map(|note| {
            let (key, from) = (PIANO[usize::from(note.pitch - low)], unit * note.at);
            let long = (unit * note.long).saturating_sub(APART).max(SHORTEST);
            [Stroke { at: from, is_down: true, key }, Stroke { at: from + long, is_down: false, key }]
        })
        .collect();
    strokes.sort();
    (low, strokes)
}

/// A beat that was seen on the screen: not yet there at the first time, there at the second. Beats are counted from the beginning of the song.
#[derive(Debug, Clone, Copy)]
pub struct Seen {
    pub before: Duration,
    pub there: Duration,
    pub beat: u32,
}

/// When beat 0 was, or would have been, and how wrong that can be. Each look only says between which two looks a beat has come. All of them together
/// say it much better than one. None if they do not fit together: then the song runs at another speed.
pub fn first_beat(seen: &[Seen], bpm: u32) -> Option<(f64, Duration)> {
    let beat = 60.0 / f64::from(bpm);
    let of = |time: Duration, seen: &Seen| time.as_secs_f64() - beat * f64::from(seen.beat);
    let from = seen.iter().map(|one| of(one.before, one)).reduce(f64::max)?;
    let to = seen.iter().map(|one| of(one.there, one)).reduce(f64::min)?;
    // The screen is drawn sixty times in a second, and not always in time.
    const DRAWN: f64 = 0.02;
    (to - from > -DRAWN).then(|| (f64::midpoint(from, to), Duration::from_secs_f64(((to - from) / 2.0).abs())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> String {
        r#"{"name":"Night drive","what":"song","bpm":120,"root":"A","mode":"minor","kick":"x...x...x...x...","snare":"....x.......x...",
        "hat":"..x...x...x...x.","chords":[1,6,3,7],"bass":["1---..5-........","................"],"lead":["8---............","..............7-"]}"#
            .into()
    }
    fn read(form: &str) -> Option<Piece> {
        Piece::read(&Json::parse(form.as_bytes()).ok()?)
    }
    fn ms(number: u64) -> Duration {
        Duration::from_millis(number)
    }

    #[test]
    fn a_form_becomes_notes() {
        let piece = read(&form()).unwrap();
        let of = |voice: Voice| &piece.parts.iter().find(|(one, _)| *one == voice).unwrap().1;
        assert_eq!((piece.bpm, piece.unit(), piece.parts.len()), (120, ms(125), 4));
        assert_eq!(of(Voice::Drums).len(), 8 * (4 + 2 + 4));
        // A, and the fifth above it. The second time two bars later.
        assert_eq!(of(Voice::Bass)[..3], [Note { at: 0, long: 4, pitch: 45 }, Note { at: 6, long: 2, pitch: 52 }, Note { at: 32, long: 4, pitch: 45 }]);
        // A minor, then F major.
        let chords: Vec<u8> = of(Voice::Chords)[..6].iter().map(|note| note.pitch).collect();
        assert_eq!(chords, [57, 60, 64, 65, 69, 72]);
        assert_eq!(of(Voice::Lead)[..2], [Note { at: 0, long: 4, pitch: 81 }, Note { at: 30, long: 2, pitch: 79 }]);
    }

    #[test]
    fn only_what_was_wanted_is_in_it() {
        let only = read(&form().replace(r#""what":"song""#, r#""what":"melody""#)).unwrap();
        assert_eq!(only.parts.iter().map(|(voice, _)| *voice).collect::<Vec<_>>(), [Voice::Lead]);
    }

    #[test]
    fn a_form_that_makes_no_sense_is_none() {
        for (right, wrong) in [
            (r#""bpm":120"#, r#""bpm":900"#),
            (r#""root":"A""#, r#""root":"H""#),
            (r#""mode":"minor""#, r#""mode":"sad""#),
            ("x...x...x...x...", "x...x..."),
            ("x...x...x...x...", "x...x...x...x..!"),
            ("[1,6,3,7]", "[1,6,3]"),
            ("[1,6,3,7]", "[1,6,3,9]"),
            ("1---..5-........", "1---..5-......."),
            ("1---..5-........", "1---..0-........"),
            ("1---..5-........", "1---..é-......."),
            (r#"["8---............","..............7-"]"#, r#"["8---............"]"#),
            (r#""what":"song""#, r#""what":"choir""#),
        ] {
            assert!(form().contains(right), "{right}");
            assert_eq!(read(&form().replace(right, wrong)), None, "{wrong}");
        }
    }

    /// Byte for byte as the standard says: two beats of a bass note.
    #[test]
    fn writes_a_midi_file() {
        let piece = Piece { name: "x".into(), bpm: 120, parts: vec![(Voice::Bass, vec![Note { at: 4, long: 4, pitch: 45 }])] };
        #[rustfmt::skip]
        let wanted = [
            b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 1, 0, 2, 1, 0xe0,
            b'M', b'T', b'r', b'k', 0, 0, 0, 11, 0, 0xff, 0x51, 3, 0x07, 0xa1, 0x20, 0, 0xff, 0x2f, 0,
            b'M', b'T', b'r', b'k', 0, 0, 0, 25, 0, 0xff, 3, 4, b'b', b'a', b's', b's', 0, 0xc0, 38,
            0x83, 0x60, 0x90, 45, 100, 0x83, 0x5b, 0x80, 45, 0, 0, 0xff, 0x2f, 0,
        ];
        assert_eq!(piece.midi(), wanted);
    }

    #[test]
    fn notes_become_keys_in_reach() {
        // The drums fit as they are: the kick is the "a".
        let drum = |at, pitch| Note { at, long: 1, pitch };
        let (low, strokes) = on_keys(&[drum(0, 36), drum(0, 42), drum(4, 38)], 120);
        let down: Vec<_> = strokes.iter().filter(|stroke| stroke.is_down).map(|stroke| (stroke.at.as_millis(), stroke.key)).collect();
        assert_eq!((low, down), (36, vec![(0, "a"), (0, "t"), (500, "s")]));
        // Two octaves do not fit, so the single high note comes down.
        let (low, strokes) = on_keys(&[Note { at: 0, long: 4, pitch: 60 }, Note { at: 4, long: 4, pitch: 64 }, Note { at: 8, long: 4, pitch: 79 }], 120);
        let down: Vec<_> = strokes.iter().filter(|stroke| stroke.is_down).map(|stroke| stroke.key).collect();
        assert_eq!((low, down), (60, vec!["a", "d", "g"]));
    }

    /// The same key twice in a row, two notes that fall onto one key, and every pitch there is: each key goes up before it goes down again.
    #[test]
    fn no_key_goes_down_twice() {
        let mut notes: Vec<Note> = (0..40).map(|at| Note { at, long: 9, pitch: 60 + (at % 3) as u8 * 12 }).collect();
        notes.extend((0..128u8).map(|pitch| Note { at: 50 + u32::from(pitch), long: 16, pitch }));
        for bpm in [50, 120, 200] {
            let (_, strokes) = on_keys(&notes, bpm);
            let mut held: Vec<(&str, Duration)> = vec![];
            for stroke in &strokes {
                let place = held.iter().position(|(key, _)| *key == stroke.key);
                assert_eq!(place.is_some(), !stroke.is_down, "{stroke:?}");
                match place {
                    Some(place) => assert!(stroke.at - held.remove(place).1 >= SHORTEST),
                    None => held.push((stroke.key, stroke.at)),
                }
            }
            assert!(held.is_empty());
        }
    }

    /// Looks every 30 ms at a song with 120 beats in a minute that has begun at 1.234 s.
    #[test]
    fn many_looks_find_the_beat_better_than_one() {
        let seen = |beats: std::ops::Range<u32>, every: f64, length: f64| -> Vec<Seen> {
            let look = |beat: u32| {
                let there = ((1.234 + f64::from(beat) * length) / every).ceil() * every;
                Seen { before: Duration::from_secs_f64(there - every), there: Duration::from_secs_f64(there), beat }
            };
            beats.map(look).collect()
        };
        let (at, wrong) = first_beat(&seen(1..9, 0.037, 0.5), 120).unwrap();
        assert!((at - 1.234).abs() <= 0.01 && wrong <= ms(10), "{at} {wrong:?}");
        assert!(first_beat(&seen(1..2, 0.037, 0.5), 120).unwrap().1 > ms(15), "one look alone is not sure");
        assert!(first_beat(&seen(1..9, 0.037, 0.55), 120).is_none(), "it runs at another speed");
        assert!(first_beat(&[], 120).is_none());
    }
}
