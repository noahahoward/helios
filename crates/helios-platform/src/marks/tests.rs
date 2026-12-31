use super::{place, *};
use crate::Display;

fn measure() -> Measure {
    Arc::new(|words: &str, size: f64| words.chars().count() as f64 * size * 0.6)
}

fn display(id: u32, x: f64, y: f64) -> Display {
    Display { id, bounds: Rect::new(x, y, 1440.0, 900.0), scale: 2.0, name: String::new(), is_main: id == 1 }
}

fn board() -> Marks {
    Marks::new(Displays(vec![display(1, 0.0, 0.0), display(2, -1440.0, -120.0)]), measure())
}

fn on(shape: Shape, r: Rect) -> Mark {
    Mark::new(shape, Target::Area(r)).saying("Press this one to go on")
}

fn placed(marks: &Marks) -> Vec<place::Placed> {
    marks.entries.iter().filter_map(|e| place::of(e, &marks.displays.0.iter().find(|d| d.id == e.spot.as_ref().unwrap().display)?.bounds)).collect()
}

/// Words and arrows cover no target and no other words, and stay on the display.
fn check(marks: &mut Marks) {
    marks.sheets(1.0);
    let all = placed(marks);
    assert_eq!(all.len(), marks.len());
    for (i, one) in all.iter().enumerate() {
        let bounds = marks.displays.0.iter().find(|d| d.id == marks.entries[i].spot.as_ref().unwrap().display).unwrap().bounds;
        for (j, other) in all.iter().enumerate().filter(|(j, _)| *j != i) {
            let Some((tail, tip)) = one.arrow else { continue };
            let target = marks.entries[j].target();
            assert!(!place::crosses(tail, tip, &target) && !target.contains(tip), "arrow of {i} and target {j}");
            assert!(other.plate.is_none_or(|p| !place::crosses(tail, tip, &p) && !p.contains(tip)), "arrow of {i} and words of {j}");
        }
        let Some(plate) = one.plate else { continue };
        let room = place::grown(bounds, 0.001);
        let is_on = room.contains(Point::new(plate.x, plate.y)) && room.contains(Point::new(plate.x + plate.width, plate.y + plate.height));
        assert!(is_on, "{i} leaves the display: {plate:?}");
        for (j, other) in all.iter().enumerate() {
            assert_eq!(plate.overlap(&marks.entries[j].target()), None, "words of {i} cover target {j}: {plate:?}");
            assert!(i == j || other.plate.is_none_or(|p| plate.overlap(&p).is_none()), "words of {i} and {j}");
        }
    }
}

#[test]
fn words_cover_nothing_and_stay_on_the_display() {
    let buttons = [
        Rect::new(0.0, 0.0, 60.0, 24.0),
        Rect::new(1380.0, 0.0, 60.0, 24.0),
        Rect::new(0.0, 876.0, 60.0, 24.0),
        Rect::new(1380.0, 876.0, 60.0, 24.0),
        Rect::new(700.0, 430.0, 90.0, 28.0),
        Rect::new(795.0, 430.0, 90.0, 28.0),
        Rect::new(700.0, 395.0, 90.0, 28.0),
        Rect::new(700.0, 465.0, 90.0, 28.0),
    ];
    let shapes = [Shape::Label, Shape::Arrow, Shape::Step(2), Shape::Ring, Shape::Box, Shape::Underline];
    for first in 0..shapes.len() {
        let mut marks = board();
        for (i, r) in buttons.iter().enumerate() {
            marks.add(on(shapes[(first + i) % shapes.len()], *r), 0.0);
        }
        check(&mut marks);
    }
    let mut left = board();
    left.add(on(Shape::Label, Rect::new(-1440.0, -120.0, 40.0, 20.0)), 0.0);
    left.add(on(Shape::Arrow, Rect::new(-700.0, 300.0, 40.0, 20.0)), 0.0);
    check(&mut left);
    assert!(left.sheets(1.0).iter().all(|sheet| sheet.display == 2 && sheet.frame.x >= -1440.0 && sheet.frame.x < 0.0));
}

#[test]
fn sixteen_crowded_marks_still_find_room() {
    let mut marks = board();
    for i in 0..16u8 {
        let r = Rect::new(500.0 + f64::from(i % 4) * 110.0, 300.0 + f64::from(i / 4) * 44.0, 96.0, 28.0);
        marks.add(on(Shape::Step(i + 1), r), 0.0);
    }
    check(&mut marks);
}

#[test]
fn the_first_free_side_is_taken() {
    let mut marks = board();
    marks.add(on(Shape::Label, Rect::new(700.0, 400.0, 80.0, 30.0)), 0.0);
    marks.add(on(Shape::Label, Rect::new(700.0, 4.0, 80.0, 30.0)), 0.0);
    marks.sheets(1.0);
    let all = placed(&marks);
    assert!(all[0].plate.unwrap().y < 400.0, "above");
    assert!(all[1].plate.unwrap().y > 34.0, "below, because there is no room above");
}

#[test]
fn a_large_target_does_not_push_the_words_of_others_away() {
    let mut marks = board();
    marks.add(on(Shape::Ring, Rect::new(10.0, 10.0, 1420.0, 880.0)), 0.0);
    let small = Rect::new(700.0, 400.0, 36.0, 36.0);
    marks.add(on(Shape::Label, small), 0.0);
    marks.sheets(1.0);
    let plate = placed(&marks)[1].plate.unwrap();
    assert!(plate.y + plate.height < small.y && small.y - plate.y - plate.height < 30.0, "{plate:?}");
}

#[test]
fn a_target_as_large_as_the_display_is_no_problem() {
    let mut marks = board();
    let all = Rect::new(0.0, 0.0, 1440.0, 900.0);
    for shape in [Shape::Ring, Shape::Box, Shape::Underline, Shape::Arrow, Shape::Label, Shape::Step(1)] {
        marks.add(on(shape, all), 0.0);
    }
    for sheet in marks.sheets(1.0) {
        assert_eq!(sheet.frame.overlap(&all), Some(sheet.frame));
    }
    assert!(placed(&marks).iter().filter_map(|p| p.plate).all(|p| p.overlap(&all) == Some(p)));
}

#[test]
fn words_are_short_and_on_one_line() {
    assert_eq!(tidy("  a  b\tc\u{7}d  "), "a b c d");
    assert!(may_say(&"é".repeat(MOST_WORDS)) && !may_say(&"é".repeat(MOST_WORDS + 1)), "never cut");
    assert!(place::lines(&"m".repeat(60), &*measure()).iter().all(|line| measure()(line, place::TEXT) <= 260.0));
    let mut marks = board();
    assert_eq!(marks.add(Mark::new(Shape::Label, Target::At(Point::new(1.0, 1.0))), 0.0), None, "nothing to say");
    assert_eq!(marks.add(Mark::new(Shape::Ring, Target::At(Point::new(f64::NAN, 1.0))), 0.0), None);
}

#[test]
fn nothing_that_sounds_like_a_question_of_the_system_is_said() {
    let mut marks = board();
    let refused = [
        "Click Allow",
        "ALLOWED",
        "Type your password",
        "Use Touch  ID",
        "TouchID",
        "Touch-ID",
        "OK",
        "Press (ok).",
        "Cancel",
        "Install now",
        "two\nlines",
        "two\u{2028}lines",
        "Al\u{200b}low",
    ];
    for words in refused {
        assert!(!may_say(words), "{words:?}");
        assert_eq!(marks.add(Mark::new(Shape::Ring, Target::At(Point::new(9.0, 9.0))).saying(words), 0.0), None, "{words:?}");
    }
    assert!(marks.is_empty());
    for words in ["", "Look at this book", "Open the File menu", "Then press Save"] {
        assert!(may_say(words), "{words:?}");
    }
}

#[test]
fn one_more_than_fits_takes_the_place_of_the_oldest() {
    let mut marks = board();
    let ids: Vec<_> = (0..17).map(|i| marks.add(on(Shape::Ring, Rect::new(f64::from(i) * 50.0, 100.0, 20.0, 20.0)), 0.0).unwrap()).collect();
    assert_eq!((marks.len(), marks.entries[0].id), (MOST_MARKS, ids[1]));
    marks.remove(ids[5]);
    assert_eq!(marks.len(), 15);
}

/// Length of all strokes, and how much the most seen of them is seen.
fn strokes(sheets: &[Sheet]) -> (f64, f64) {
    fn add(item: &Item, seen: f64, sum: &mut (f64, f64)) {
        match item {
            Item::Stroke { points, .. } => {
                sum.0 += points.windows(2).map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y)).sum::<f64>();
                sum.1 = sum.1.max(seen);
            }
            Item::Group { seen, items } => items.iter().for_each(|item| add(item, *seen, sum)),
            _ => {}
        }
    }
    let mut sum = (0.0, 0.0);
    sheets.iter().flat_map(|sheet| &sheet.items).for_each(|item| add(item, 1.0, &mut sum));
    sum
}

#[test]
fn draws_itself_stays_and_fades() {
    let mut marks = board();
    marks.add(Mark::new(Shape::Box, Target::Area(Rect::new(100.0, 100.0, 200.0, 50.0))).lasting(1.0), 10.0);
    let [start, half, whole, late, fading] = [10.0, 10.1, 10.35, 11.9, 12.2].map(|now| strokes(&marks.sheets(now)));
    assert!(start.0 == 0.0 && half.0 > 0.0 && half.0 < whole.0 && whole == late, "{start:?} {half:?} {whole:?} {late:?}");
    assert!(fading.0 == whole.0 && fading.1 > 0.0 && fading.1 < whole.1, "the shortest life is two seconds");
    assert!(marks.sheets(12.41).is_empty() && marks.is_empty());
    assert_eq!(marks.next_call(12.41), None);
}

#[test]
fn nothing_moves_with_reduced_motion() {
    let mut marks = board();
    marks.set_reduce_motion(true);
    marks.add(on(Shape::Ring, Rect::new(100.0, 100.0, 40.0, 40.0)).lasting(99.0), 0.0);
    let first = marks.sheets(0.0);
    assert_eq!((first.clone(), marks.next_call(0.0)), (marks.sheets(29.9), Some(LONGEST)));
    assert!(!first.is_empty() && marks.sheets(30.0).is_empty());
}

#[derive(Default)]
struct Paper(Vec<usize>);
impl Slate for Paper {
    fn draw(&mut self, sheets: &[Sheet]) {
        self.0.push(sheets.len());
    }
    fn hold_back(&mut self, _: bool) {}
}

#[test]
fn does_no_work_while_nothing_moves() {
    let (mut marks, mut paper) = (board(), Paper::default());
    assert_eq!(marks.tick(0.0, &mut paper), None);
    marks.add(on(Shape::Ring, Rect::new(100.0, 100.0, 40.0, 40.0)), 0.0);
    assert!(marks.tick(0.0, &mut paper).unwrap() < 0.05);
    assert_eq!(marks.tick(1.0, &mut paper), Some(LIFE), "still: nothing until it fades");
    let drawn = paper.0.len();
    marks.tick(3.0, &mut paper);
    assert_eq!(paper.0.len(), drawn, "the same picture is not drawn again");
    assert_eq!(marks.tick(7.0, &mut paper), None);
    assert_eq!(paper.0.last(), Some(&0), "the window is put away");
}

fn hanging(marks: &mut Marks, at: Rect) {
    marks.add(Mark::new(Shape::Label, Target::Control { key: 7, now: at }).saying("Here").lasting(30.0), 0.0);
}

#[test]
fn follows_its_control() {
    let mut marks = board();
    let at = Rect::new(600.0, 400.0, 80.0, 30.0);
    hanging(&mut marks, at);
    marks.sheets(1.0);
    let before = placed(&marks)[0].plate.unwrap();
    let moved = Rect::new(640.0, 300.0, 80.0, 30.0);
    marks.follow(1.0, |key| {
        assert_eq!(key, 7);
        Some(Place { rect: moved, is_seen: true })
    });
    marks.follow(1.05, |_| panic!("too soon"));
    marks.sheets(1.1);
    let after = placed(&marks)[0].plate.unwrap();
    assert_eq!((after.x - before.x, after.y - before.y), (40.0, -100.0), "the words go along");
    marks.follow(1.2, |_| Some(Place { rect: moved, is_seen: false }));
    assert!(marks.sheets(1.2).is_empty() && marks.len() == 1, "covered: hidden but kept");
    marks.follow(1.4, |_| Some(Place { rect: moved, is_seen: true }));
    assert!(!marks.sheets(1.4).is_empty());
    marks.follow(1.6, |_| None);
    assert!(!marks.sheets(1.8).is_empty(), "fading");
    assert!(marks.sheets(2.1).is_empty() && marks.is_empty());
}

#[test]
fn asks_at_most_eight_times_a_second_and_never_for_fixed_places() {
    let mut marks = board();
    marks.add(on(Shape::Ring, Rect::new(100.0, 100.0, 40.0, 40.0)), 0.0);
    marks.follow(0.0, |_| panic!("nothing hangs"));
    hanging(&mut marks, Rect::new(600.0, 400.0, 80.0, 30.0));
    let mut looks = 0;
    for frame in 0..120 {
        marks.follow(f64::from(frame) / 60.0, |_| {
            looks += 1;
            Some(Place { rect: Rect::new(600.0, 400.0, 80.0, 30.0), is_seen: true })
        });
    }
    assert!((14..=16).contains(&looks), "{looks}");
    assert_eq!(marks.next_call(2.0).map(|next| next < 2.2), Some(true));
}

#[test]
fn a_display_that_is_gone_takes_nothing_with_it() {
    let mut marks = board();
    marks.add(on(Shape::Ring, Rect::new(-700.0, 300.0, 40.0, 40.0)), 0.0);
    assert_eq!(marks.sheets(1.0).len(), 1);
    marks.set_displays(Displays(vec![display(1, 0.0, 0.0)]));
    assert!(marks.sheets(1.0).is_empty());
}

#[test]
fn a_lone_arrow_comes_from_below_left() {
    let mut marks = board();
    let target = Rect::new(700.0, 400.0, 80.0, 30.0);
    marks.add(Mark::new(Shape::Arrow, Target::Area(target)), 0.0);
    marks.sheets(1.0);
    let (tail, tip) = placed(&marks)[0].arrow.unwrap();
    assert!(tip.x < target.x && tip.y > target.y + target.height && tail.x < tip.x && tail.y > tip.y);
    assert!(((tail.x - tip.x).hypot(tail.y - tip.y) - 64.0).abs() < 0.001);
}

#[test]
fn an_arrow_keeps_to_a_control_that_changes_its_size() {
    let mut marks = board();
    let at = Rect::new(600.0, 400.0, 80.0, 30.0);
    marks.add(Mark::new(Shape::Arrow, Target::Control { key: 1, now: at }), 0.0);
    marks.sheets(1.0);
    for (now, rect) in [(1.0, Rect::new(500.0, 350.0, 280.0, 130.0)), (1.2, Rect::new(630.0, 410.0, 20.0, 10.0))] {
        marks.follow(now, |_| Some(Place { rect, is_seen: true }));
        marks.sheets(now);
        let tip = placed(&marks)[0].arrow.unwrap().1;
        let away = (rect.x - tip.x).max(tip.x - rect.x - rect.width).max(rect.y - tip.y).max(tip.y - rect.y - rect.height);
        assert!(away > 0.0 && away < 14.0, "{away} from {rect:?}");
    }
}

#[test]
fn a_control_that_leaves_all_displays_leaves_nothing_behind() {
    let mut marks = board();
    let at = Rect::new(600.0, 400.0, 80.0, 30.0);
    hanging(&mut marks, at);
    marks.sheets(1.0);
    marks.follow(1.0, |_| Some(Place { rect: Rect::new(5000.0, 5000.0, 80.0, 30.0), is_seen: true }));
    assert!(marks.sheets(1.0).is_empty() && marks.len() == 1);
    marks.follow(1.2, |_| Some(Place { rect: at, is_seen: true }));
    assert!(!marks.sheets(1.2).is_empty());
}

#[test]
fn an_outline_at_the_edge_does_not_run_through_its_target() {
    let bounds = Rect::new(0.0, 0.0, 1440.0, 900.0);
    let outline = place::outline(Shape::Box, Rect::new(40.0, 4.0, 60.0, 22.0), &bounds);
    assert_eq!(outline.y, 3.5);
}
