//! What Helios does with pictures, the same on every system: how large they are, whether something changed, which window is
//! meant, and how words read in a picture join the list of controls. Places in a picture become places on the screen in
//! `displays`.
use crate::{App, Element, NativeElement, Picture, Role, WindowRef};
use helios_core::Rect;
use std::sync::Arc;

/// Two frames closer than this, in points, are the same.
const SAME: f64 = 2.0;

/// Width and height in pixels for a part of the screen, in points. Never larger than the screen has it, and at most `most`
/// pixels in all. Both are even, and at least 2.
pub fn size(width: f64, height: f64, scale: f64, most: u32) -> (u32, u32) {
    let (width, height) = ((width * scale).round().max(1.0), (height * scale).round().max(1.0));
    let smaller = (f64::from(most) / (width * height)).sqrt().min(1.0);
    let even = |length: f64| ((length * smaller) as u32 / 2 * 2).max(2);
    (even(width), even(height))
}

/// The same picture with at most `most` pixels. Each new pixel is the middle of those it stands for.
pub fn shrunk(picture: Picture, most: u32) -> Picture {
    let (width, height) = (picture.width as usize, picture.height as usize);
    if width * height <= most as usize || picture.rgba.len() != width * height * 4 {
        return picture;
    }
    let (to_width, to_height) = size(f64::from(picture.width), f64::from(picture.height), 1.0, most);
    let (across, down) = (to_width as usize, to_height as usize);
    let part = |cell: usize, cells: usize, length: usize| cell * length / cells..((cell + 1) * length / cells).max(cell * length / cells + 1);
    let mut rgba = Vec::with_capacity(across * down * 4);
    for y in 0..down {
        for x in 0..across {
            let (rows, columns) = (part(y, down, height), part(x, across, width));
            let count = (rows.len() * columns.len()) as u32;
            let mut sum = [0u32; 4];
            for row in rows {
                for pixel in picture.rgba[(row * width + columns.start) * 4..(row * width + columns.end) * 4].as_chunks::<4>().0 {
                    sum.iter_mut().zip(pixel).for_each(|(sum, value)| *sum += u32::from(*value));
                }
            }
            rgba.extend(sum.map(|sum| (sum / count) as u8));
        }
    }
    Picture { rgba, width: to_width, height: to_height, captured: picture.captured }
}

/// A picture in 64 × 40 grey cells with 16 levels, to tell whether something changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint(Vec<u8>);

const ACROSS: usize = 64;
const DOWN: usize = 40;
/// So many cells have to differ by so many levels. A blinking text cursor is less.
const CHANGED_CELLS: usize = 26;
const CHANGED_LEVELS: u8 = 2;

impl Fingerprint {
    /// None if the picture is empty or has not as many pixels as it says.
    pub fn of(picture: &Picture) -> Option<Self> {
        let (width, height) = (picture.width as usize, picture.height as usize);
        if width == 0 || height == 0 || picture.rgba.len() != width * height * 4 {
            return None;
        }
        // From where to where a cell goes. In a small picture several cells share a pixel.
        let part = |cell: usize, cells: usize, length: usize| {
            let start = cell * length / cells;
            start..((cell + 1) * length / cells).max(start + 1)
        };
        let mut cells = Vec::with_capacity(ACROSS * DOWN);
        for down in 0..DOWN {
            for across in 0..ACROSS {
                let (rows, columns) = (part(down, DOWN, height), part(across, ACROSS, width));
                let count = (rows.len() * columns.len()) as u64;
                let mut sum = 0;
                for row in rows {
                    let pixels = &picture.rgba[(row * width + columns.start) * 4..(row * width + columns.end) * 4];
                    // How bright each colour looks to people, in thousandths.
                    sum += pixels.as_chunks::<4>().0.iter().map(|p| u64::from(p[0]) * 299 + u64::from(p[1]) * 587 + u64::from(p[2]) * 114).sum::<u64>();
                }
                cells.push((sum / count / 1000 / 16) as u8);
            }
        }
        Some(Self(cells))
    }

    pub fn differs(&self, other: &Self) -> bool {
        self.0.iter().zip(&other.0).filter(|(one, other)| one.abs_diff(**other) >= CHANGED_LEVELS).count() >= CHANGED_CELLS
    }
}

/// A window as the part of the system that takes pictures lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub number: u64,
    pub pid: u32,
    pub title: String,
    pub frame: Rect,
}

/// Which of them is this window of the app. The accessibility interface of macOS gives no number, so there it is the title and
/// the frame, and of several the closest. Browsers put their own name behind the title of the page, but only in one of the two
/// places: if no title is the same, a single window at that place is enough whose title is a part of the other. None if it is
/// not there, or no longer where it was.
pub fn find(app: &App, window: &WindowRef, all: &[Candidate]) -> Option<usize> {
    let gap = |frame: &Rect| {
        let (one, other) = (frame, &window.frame);
        [one.x - other.x, one.y - other.y, one.width - other.width, one.height - other.height].map(f64::abs).into_iter().fold(0.0, f64::max)
    };
    let ours = || all.iter().enumerate().filter(|(_, one)| one.pid == app.pid);
    if window.number != 0 {
        return ours().find(|(_, one)| one.number == window.number).map(|(place, _)| place);
    }
    let here = || ours().filter(|(_, one)| gap(&one.frame) <= SAME);
    let same = here().filter(|(_, one)| one.title == window.title);
    if let Some((place, _)) = same.min_by(|(_, one), (_, other)| gap(&one.frame).total_cmp(&gap(&other.frame))) {
        return Some(place);
    }
    // macOS shortens a long title in the middle for the list, and a browser puts a loudspeaker behind it.
    let is_part = |one: &str, other: &str| match one.split_once('…') {
        Some((head, tail)) if head.chars().count() >= KNOWN_BY => {
            let tail = tail.trim_end_matches(|sign: char| !sign.is_alphanumeric());
            other.strip_prefix(head).is_some_and(|rest| rest.contains(tail))
        }
        _ => {
            let one = one.trim_end_matches(['🔊', '🔇', ' ']);
            !one.is_empty() && other.contains(one)
        }
    };
    let mut alike = here().filter(|(_, one)| is_part(&one.title, &window.title) || is_part(&window.title, &one.title));
    alike.next().filter(|_| alike.next().is_none()).map(|(place, _)| place)
}

/// So many letters before the gap tell a shortened title from others.
const KNOWN_BY: usize = 8;
/// Less sure than this is a guess.
const SURE: f32 = 0.4;
const MOST_LINES: usize = 120;

/// Words read in a picture have no control behind them. They can only be pointed at.
struct OnlySeen;
impl NativeElement for OnlySeen {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Puts words read in a picture behind the controls that are known already, in reading order. Left out is what an element at
/// that place says too. Frames are places on the screen. Nobody knows what is around such words, so the rules ask.
pub fn add_seen(elements: &mut Vec<Element>, lines: Vec<(String, f32, Rect)>) {
    let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let area = |rect: &Rect| rect.width * rect.height;
    let known: Vec<_> = elements.iter().map(|element| (plain(&element.label), element.value.as_deref().map(plain), element.frame)).collect();
    let is_new = |text: &str, frame: &Rect| {
        let (text, half) = (plain(text), area(frame) / 2.0);
        let says_it = |(label, value, place): &(String, Option<String>, Rect)| {
            (*label == text || value.as_ref() == Some(&text)) && place.overlap(frame).is_some_and(|both| area(&both) >= half)
        };
        !text.is_empty() && !known.iter().any(says_it)
    };
    let lines = lines.into_iter().filter(|(text, sure, frame)| *sure >= SURE && is_new(text, frame)).map(|(text, _, frame)| (text, frame));
    elements.extend(in_reading_order(lines.collect()).into_iter().take(MOST_LINES).map(|(label, frame)| Element {
        names: vec![],
        leads_to: String::new(),
        page: String::new(),
        role: Role::SeenText,
        label,
        value: None,
        frame,
        visible: Some(frame),
        states: vec![],
        actions: vec![],
        identifier: None,
        depth: 0,
        hidden_rows: 0,
        is_search: false,
        in_page: false,
        is_sure: false,
        around: String::new(),
        file: None,
        native: Arc::new(OnlySeen),
    }));
}

/// Row by row, each from left to right. Words of one row are rarely at exactly the same height.
fn in_reading_order(mut lines: Vec<(String, Rect)>) -> Vec<(String, Rect)> {
    lines.sort_by(|(_, one), (_, other)| one.center().y.total_cmp(&other.center().y));
    let mut rows: Vec<Vec<(String, Rect)>> = vec![];
    for line in lines {
        match rows.last_mut() {
            Some(row) if line.1.center().y - row[0].1.center().y < row[0].1.height / 2.0 => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    rows.iter_mut().for_each(|row| row.sort_by(|(_, one), (_, other)| one.x.total_cmp(&other.x)));
    rows.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppId;

    #[test]
    fn a_picture_is_never_larger_than_the_model_takes() {
        assert_eq!(size(1200.0, 800.0, 2.0, 1_806_336), (1646, 1096));
        assert_eq!(size(400.0, 300.0, 2.0, 1_806_336), (800, 600), "never larger than the screen has it");
        assert_eq!(size(401.0, 301.0, 1.0, 1_806_336), (400, 300), "even");
        for (width, height, most) in [(1.0, 1.0, 1_806_336), (0.0, 0.0, 100), (1200.0, 800.0, 0)] {
            assert_eq!(size(width, height, 1.0, most), (2, 2));
        }
        for (width, height) in [(1728.0, 1117.0), (3840.0, 2160.0), (333.3, 2000.7)] {
            let (across, down) = size(width, height, 2.0, 1_310_720);
            assert!(across * down <= 1_310_720 && across * down > 1_290_000, "{across} x {down}");
            assert!((f64::from(across) / f64::from(down) - width / height).abs() < 0.01, "the same shape");
        }
    }

    #[test]
    fn a_large_picture_is_shrunk_and_a_small_one_stays() {
        let small = shrunk(picture(1280, 720, 7), 1_024_000);
        assert_eq!((small.width, small.height, small.rgba.len()), (1280, 720, 1280 * 720 * 4));
        let large = shrunk(picture(3840, 2160, 7), 1_024_000);
        assert!(large.width * large.height <= 1_024_000 && large.width > 1300);
        assert!(large.rgba.len() == (large.width * large.height * 4) as usize && large.rgba.as_chunks::<4>().0.iter().all(|p| *p == [7, 7, 7, 255]));
    }

    fn picture(width: u32, height: u32, grey: u8) -> Picture {
        Picture { rgba: [grey, grey, grey, 255].repeat((width * height) as usize), width, height, captured: Rect::default() }
    }
    fn with(mut picture: Picture, at: (u32, u32), size: (u32, u32), color: [u8; 4]) -> Picture {
        for y in at.1..at.1 + size.1 {
            for x in at.0..at.0 + size.0 {
                let place = ((y * picture.width + x) * 4) as usize;
                picture.rgba[place..place + 4].copy_from_slice(&color);
            }
        }
        picture
    }
    const WHITE: [u8; 4] = [255; 4];

    #[test]
    fn sees_big_changes_and_no_tiny_ones() {
        let print = |picture: Picture| Fingerprint::of(&picture).unwrap();
        let before = print(picture(1600, 1000, 0));
        for at in [(0, 0), (25, 25), (707, 313), (1395, 893)] {
            assert!(!before.differs(&print(with(picture(1600, 1000, 0), at, (10, 10), WHITE))), "{at:?}");
            assert!(before.differs(&print(with(picture(1600, 1000, 0), at, (200, 100), WHITE))), "{at:?}");
        }
        assert!(!before.differs(&before.clone()));
        assert!(!print(picture(1600, 1000, 100)).differs(&print(picture(1600, 1000, 116))), "one level is nothing");
        assert!(print(picture(1600, 1000, 100)).differs(&print(picture(1600, 1000, 132))));
        // The same change in the size a model gets.
        assert!(print(picture(823, 549, 0)).differs(&print(with(picture(823, 549, 0), (300, 200), (103, 55), WHITE))));
    }

    /// Exactly 25 and 26 cells of 25 × 25 pixels.
    #[test]
    fn a_change_begins_with_26_cells() {
        let before = Fingerprint::of(&picture(1600, 1000, 0)).unwrap();
        let row = |cells: u32| Fingerprint::of(&with(picture(1600, 1000, 0), (50, 50), (cells * 25, 25), [32, 32, 32, 255])).unwrap();
        assert_eq!((before.differs(&row(25)), before.differs(&row(26))), (false, true));
    }

    #[test]
    fn small_and_broken_pictures_do_no_harm() {
        assert!(Fingerprint::of(&picture(2, 2, 0)).unwrap().differs(&Fingerprint::of(&picture(2, 2, 255)).unwrap()));
        assert!(Fingerprint::of(&picture(0, 0, 0)).is_none());
        assert!(Fingerprint::of(&Picture { height: 11, ..picture(10, 10, 0) }).is_none());
    }

    #[test]
    fn finds_the_window_that_is_meant() {
        let app = App { pid: 7, id: AppId("a".into()), name: "A".into() };
        let one = |number, pid, title: &str, x| Candidate { number, pid, title: title.into(), frame: Rect::new(x, 50.0, 800.0, 600.0) };
        let wanted = |number, title: &str| WindowRef { number, title: title.into(), frame: Rect::new(100.0, 50.0, 800.0, 600.0), is_dialog: false };
        let all = [one(1, 8, "Notes", 100.0), one(2, 7, "Other", 100.0), one(3, 7, "Notes", 101.5), one(4, 7, "Notes", 100.5), one(5, 7, "Far", 103.0)];
        let found = |window| find(&app, &window, &all).map(|place| all[place].number);
        assert_eq!(found(wanted(0, "Notes")), Some(4), "the closest of two with the same title, and not the one of another app");
        assert_eq!(found(wanted(0, "Other")), Some(2));
        assert_eq!((found(wanted(0, "Far")), found(wanted(0, "Gone"))), (None, None), "moved away, or never there");
        assert_eq!((found(wanted(5, "Renamed")), found(wanted(1, "Notes"))), (Some(5), None), "a number is enough, but only in the same app");
        let larger = WindowRef { frame: Rect::new(100.0, 50.0, 800.0, 603.0), ..wanted(0, "Other") };
        assert_eq!(found(larger), None, "another size");
    }

    #[test]
    fn a_browser_may_add_its_name() {
        let app = App { pid: 7, id: AppId("a".into()), name: "A".into() };
        let frame = Rect::new(0.0, 39.0, 800.0, 600.0);
        let find = |wanted: &str, titles: &[(&str, f64)]| {
            let all: Vec<_> =
                titles.iter().map(|(title, x)| Candidate { number: 1, pid: 7, title: title.to_string(), frame: Rect { x: *x, ..frame } }).collect();
            find(&app, &WindowRef { number: 0, title: wanted.into(), frame, is_dialog: false }, &all)
        };
        assert_eq!(find("New Tab - Browser", &[("Inbox", 0.0), ("New Tab", 0.0)]), Some(1));
        assert_eq!(find("New Tab", &[("New Tab - Browser", 0.0)]), Some(0));
        assert_eq!(find("Tab - Browser", &[("Tab", 0.0), ("Tab - Browser", 1.0)]), Some(1), "the same title is better");
        assert_eq!(find("New Tab - Browser", &[("New Tab", 0.0), ("Tab", 0.0)]), None, "nobody knows which");
        assert_eq!(find("New Tab - Browser", &[("New Tab", 3.0), ("", 0.0)]), None, "elsewhere, or without any title");
        assert_eq!(find("", &[("New Tab", 0.0)]), None);
        let film = "A long film about a rabbit and its friends - Films - Audio playing - Browser";
        assert_eq!(find(film, &[("A long film about…its friends - Films 🔊", 0.0)]), Some(0), "shortened by the system");
        assert_eq!(find("Song - Browser", &[("Song 🔊", 0.0)]), Some(0));
        assert_eq!(find(film, &[("A long film about…its enemies - Films 🔊", 0.0), ("…", 0.0), ("A…r", 0.0)]), None);
    }

    fn element(role: Role, label: &str, value: Option<&str>, frame: Rect) -> Element {
        let mut made = vec![];
        add_seen(&mut made, vec![(label.into(), 1.0, frame)]);
        Element { role, value: value.map(String::from), ..made.remove(0) }
    }
    fn labels(elements: &[Element]) -> Vec<&str> {
        elements.iter().map(|element| element.label.as_str()).collect()
    }

    #[test]
    fn words_in_a_picture_join_the_controls() {
        let save = Rect::new(100.0, 100.0, 80.0, 30.0);
        let mut elements =
            vec![element(Role::Button, "Save", None, save), element(Role::Field, "Name", Some("My  report"), Rect::new(300.0, 100.0, 200.0, 30.0))];
        let line = |text: &str, sure, x, y| (text.to_string(), sure, Rect::new(x, y, 40.0, 10.0));
        let lines = vec![
            line("right", 0.9, 400.0, 202.0),
            line("save", 0.9, 120.0, 110.0),      // the button
            line("Save", 0.9, 161.0, 110.0),      // less than half of it is on the button
            line("My report", 0.9, 310.0, 110.0), // what is written in the field
            line("Saved", 0.9, 120.0, 111.0),
            line("guess", 0.39, 0.0, 0.0),
            line("just enough", 0.4, 0.0, 300.0),
            line("left", 0.9, 20.0, 204.0),
            line("  ", 1.0, 20.0, 20.0),
        ];
        add_seen(&mut elements, lines);
        assert_eq!(labels(&elements), ["Save", "Name", "Saved", "Save", "left", "right", "just enough"]);
        let seen = &elements[2];
        assert_eq!((seen.role, seen.frame, seen.actions.len()), (Role::SeenText, Rect::new(120.0, 111.0, 40.0, 10.0), 0));
        assert!(!seen.is_sure, "nobody knows what is around it");
    }

    #[test]
    fn half_on_the_button_is_enough() {
        let button = element(Role::Button, "Save", None, Rect::new(0.0, 0.0, 100.0, 20.0));
        for (x, count) in [(80.0, 1), (81.0, 2)] {
            let mut elements = vec![button.clone()];
            add_seen(&mut elements, vec![("Save".into(), 1.0, Rect::new(x, 5.0, 40.0, 10.0))]);
            assert_eq!(elements.len(), count, "at {x}");
        }
    }

    #[test]
    fn at_most_120_lines_from_the_top() {
        let mut elements = vec![element(Role::Button, "first", None, Rect::default())];
        add_seen(&mut elements, (0..200).rev().map(|n| (format!("line {n}"), 1.0, Rect::new(0.0, f64::from(n) * 20.0, 50.0, 12.0))).collect());
        assert_eq!((elements.len(), elements[1].label.as_str(), elements[120].label.as_str()), (121, "line 0", "line 119"));
    }
}
