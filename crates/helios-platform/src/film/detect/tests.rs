use super::*;

const FPS: f64 = 30.0;

/// A grey picture of 32 × 16 with a white square of 8 × 8 at `x`.
fn frame(place: usize, x: usize) -> Small {
    let mut luma = vec![100; 32 * 16];
    for row in 4..12 {
        luma[row * 32 + x..row * 32 + x + 8].fill(230);
    }
    Small { at: place as f64 / FPS, width: 32, height: 16, luma, colour: vec![128; 32 * 8] }
}

fn plain(place: usize, luma: u8, blue: u8, red: u8) -> Small {
    Small { at: place as f64 / FPS, width: 32, height: 16, luma: vec![luma; 32 * 16], colour: [blue, red].repeat(16 * 8) }
}

fn watched(frames: impl IntoIterator<Item = Small>) -> Vec<Look> {
    let mut watch = Watch::default();
    frames.into_iter().for_each(|frame| watch.add(0, frame));
    watch.finish()
}

fn number(at: f64) -> usize {
    (at * FPS).round() as usize
}

#[test]
fn colours_have_names() {
    let of = |r: f32, g: f32, b: f32| {
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let [y, cb, cr] = [y, (b - y) / 1.8556 + 128.0, (r - y) / 1.5748 + 128.0].map(|value| value.round().clamp(0.0, 255.0) as u8);
        Colour::of(y, cb, cr)
    };
    let wanted = [
        ((255.0, 0.0, 0.0), Colour::Red),
        ((0.0, 200.0, 0.0), Colour::Green),
        ((0.0, 0.0, 255.0), Colour::Blue),
        ((255.0, 230.0, 0.0), Colour::Yellow),
        ((250.0, 250.0, 250.0), Colour::White),
        ((5.0, 5.0, 5.0), Colour::Black),
        ((255.0, 130.0, 0.0), Colour::Orange),
        ((130.0, 0.0, 200.0), Colour::Purple),
        ((255.0, 150.0, 190.0), Colour::Pink),
    ];
    for ((r, g, b), colour) in wanted {
        assert_eq!(of(r, g, b), Some(colour), "{}", colour.name());
        assert_eq!(Colour::named(colour.name()), Some(colour));
    }
    assert_eq!(of(128.0, 128.0, 128.0), None);
    assert_eq!(Colour::named("mauve"), None);
}

#[test]
fn a_single_red_frame_is_odd_and_fills() {
    let looks = watched((0..60).map(|place| if place == 41 { plain(place, 54, 99, 255) } else { plain(place, 120, 128, 128) }));
    let red: Vec<_> = fills(&looks, Colour::Red, 0.9).iter().map(|span| (number(span.from), number(span.to))).collect();
    assert_eq!(red, [(41, 41)]);
    assert_eq!(odd_frames(&looks).into_iter().map(number).collect::<Vec<_>>(), [41]);
    assert_eq!(cuts(&looks), [] as [f64; 0], "an odd frame is no cut");
}

#[test]
fn cuts_stills_and_black() {
    let looks = watched((0..90).map(|place| {
        plain(
            place,
            if place < 30 {
                120
            } else if place < 60 {
                0
            } else {
                200
            },
            128,
            128,
        )
    }));
    assert_eq!(cuts(&looks).into_iter().map(number).collect::<Vec<_>>(), [30, 60]);
    let dark: Vec<_> = black(&looks, 0.5).iter().map(|span| (number(span.from), number(span.to))).collect();
    assert_eq!(dark, [(30, 59)]);
    assert_eq!(stills(&looks, 0.5).len(), 3);
    assert_eq!(stills(&looks, 2.0), []);
}

/// The square moves for `goes` frames, then rests for `rests` frames, again and again.
fn striking(goes: usize, rests: usize, count: usize) -> Vec<Look> {
    let mut x = 0;
    watched((0..count).map(|place| {
        if place % (goes + rests) < goes {
            x = (x + 2) % 24;
        }
        frame(place, x)
    }))
}

#[test]
fn finds_where_movement_stops() {
    let looks = striking(10, 50, 60);
    let found = impacts(&looks);
    assert_eq!(found.iter().map(|impact| number(impact.at)).collect::<Vec<_>>(), [9]);
    assert_eq!(repeated(&found), []);
}

#[test]
fn several_impacts_are_a_repeated_movement() {
    let found = repeated(&impacts(&striking(8, 10, 72)));
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].times, number(found[0].span.from), number(found[0].span.to)), (4, 7, 61));
}

#[test]
fn parts_join_without_a_seam() {
    let film: Vec<_> = (0..40).map(|place| if place == 20 { plain(place, 250, 128, 128) } else { frame(place, place % 24) }).collect();
    let whole = watched(film.clone());
    for border in [19, 20, 21, 22] {
        let mut watch = Watch::default();
        // The parts of a scan arrive in any order.
        film[border..].iter().for_each(|frame| watch.add(1, frame.clone()));
        film[..border].iter().for_each(|frame| watch.add(0, frame.clone()));
        assert_eq!(watch.finish(), whole, "{border}");
    }
}

/// Quiet, then a knock at 0.5 s and a louder one at 1.5 s.
fn knocks() -> Vec<f32> {
    let knock = |place: usize, start: usize, loud: f32| (start..start + 800).contains(&place).then_some(loud);
    (0..32_000)
        .map(|place| {
            let loud = knock(place, 8000, 0.3).or(knock(place, 24_000, 0.8)).unwrap_or(0.001);
            if place % 2 == 0 { loud } else { -loud }
        })
        .collect()
}

#[test]
fn hears_where_sounds_begin() {
    let found = onsets(&knocks(), 10.0);
    assert_eq!(found.iter().map(|onset| onset.at).collect::<Vec<_>>(), [10.5, 11.5]);
    assert!(found[1].loudness > found[0].loudness);
    assert_eq!(onsets(&[], 0.0), []);
    assert_eq!(onsets(&vec![0.5; 16_000], 0.0), [], "what stays loud does not begin");
}

#[test]
fn the_best_frame_is_where_it_stops_and_sounds() {
    let looks = striking(10, 50, 120);
    let onset = |at| Onset { at, loudness: 0.5 };
    let at = |best: Option<Best>| best.map(|best| (number(best.at), best.sound));
    assert_eq!(at(best_frame(&looks, &[], 0.0..4.0)).map(|best| best.1), Some(None));
    let second = 69.0 / FPS;
    assert_eq!(at(best_frame(&looks, &[onset(second + 0.05)], 0.0..4.0)), Some((69, Some(second + 0.05))), "the one that is heard");
    let still = watched((0..60).map(|place| plain(place, 100, 128, 128)));
    assert_eq!(at(best_frame(&still, &[onset(1.01)], 0.5..2.0)), Some((30, Some(1.01))));
    assert_eq!(best_frame(&still, &[], 5.0..6.0), None);
}
