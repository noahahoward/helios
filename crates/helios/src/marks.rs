//! `helios --marks FOLDER` draws a few scenes with marks over a light, a dark and a colourful page into pictures, off the
//! screen, so that somebody can look whether they are read well and cover nothing. No window is shown.
use helios_core::{Point, Rect};
use helios_mac::{marks_picture, marks_width, png};
use helios_platform::{
    Display, Displays,
    marks::{Ink, Item, Mark, Marks, Rgba, Shape, Target},
};
use std::{error::Error, fs, path::Path, path::PathBuf, sync::Arc};

const PAGE: Rect = Rect::new(0.0, 0.0, 920.0, 600.0);

pub fn asked_for() -> Option<PathBuf> {
    let mut words = std::env::args().skip(1);
    (words.next()? == "--marks").then(|| words.next().map(PathBuf::from))?
}

/// The controls of the made-up page.
const CONTROLS: [(&str, Rect); 8] = [
    ("File", Rect::new(16.0, 12.0, 52.0, 24.0)),
    ("Share", Rect::new(832.0, 12.0, 72.0, 26.0)),
    ("Search the page", Rect::new(300.0, 80.0, 320.0, 34.0)),
    ("Inbox", Rect::new(30.0, 190.0, 130.0, 30.0)),
    ("Attach a file", Rect::new(330.0, 300.0, 120.0, 32.0)),
    ("Save", Rect::new(462.0, 300.0, 76.0, 32.0)),
    ("Total: 42.50", Rect::new(640.0, 420.0, 100.0, 20.0)),
    ("Send", Rect::new(826.0, 552.0, 78.0, 32.0)),
];

fn page(back: &[(Rect, Rgba)], control: Rgba, ink: Rgba) -> Vec<Item> {
    let mut items: Vec<Item> = back.iter().map(|&(rect, color)| Item::Fill { rect, corner: 0.0, color }).collect();
    for (name, rect) in CONTROLS {
        items.push(Item::Fill { rect, corner: 6.0, color: control });
        items.push(Item::Text { at: rect, words: name.into(), size: 13.0, color: ink });
    }
    for (row, width) in [420.0, 380.0, 440.0, 300.0].into_iter().enumerate() {
        items.push(Item::Fill { rect: Rect::new(200.0, 156.0 + row as f64 * 26.0, width, 9.0), corner: 4.0, color: control });
    }
    items
}

fn light() -> Vec<Item> {
    page(&[(PAGE, [250, 250, 252, 255])], [228, 228, 234, 255], [30, 30, 34, 255])
}

fn dark() -> Vec<Item> {
    page(&[(PAGE, [24, 24, 27, 255])], [52, 52, 58, 255], [232, 232, 236, 255])
}

/// Patches of the very colours the marks have, which is as hard as it gets.
fn colourful() -> Vec<Item> {
    let colours = [[255, 69, 58], [255, 214, 10], [48, 209, 88], [30, 144, 255], [191, 90, 242], [255, 159, 10], [240, 240, 240]];
    let patches: Vec<(Rect, Rgba)> = (0..48)
        .map(|i| {
            let [r, g, b] = colours[(i * 3 + i / 8) % colours.len()];
            (Rect::new(f64::from(i as u8 % 8) * 115.0, f64::from(i as u8 / 8) * 100.0, 115.0, 100.0), [r, g, b, 255])
        })
        .collect();
    page(&patches, [255, 255, 255, 230], [20, 20, 22, 255])
}

fn control(name: &str) -> Target {
    Target::Area(CONTROLS.iter().find(|(known, _)| *known == name).expect("a control of the page").1)
}

fn several() -> Vec<Mark> {
    vec![
        Mark::new(Shape::Step(1), control("File")).saying("Open the File menu"),
        Mark::new(Shape::Ring, control("Share")).inked(Ink::Orange),
        Mark::new(Shape::Underline, control("Total: 42.50")).inked(Ink::Green).saying("This sum is wrong"),
        Mark::new(Shape::Box, control("Search the page")).inked(Ink::Blue).saying("Type the name here"),
        Mark::new(Shape::Arrow, control("Attach a file")).inked(Ink::Yellow).saying("Then attach the photo"),
        Mark::new(Shape::Step(2), control("Save")).inked(Ink::Purple),
        Mark::new(Shape::Arrow, control("Send")).saying("Last of all, send it"),
        Mark::new(Shape::Label, control("Inbox")).inked(Ink::White).saying("New mail arrives here, and the old mail stays below it"),
    ]
}

/// As many as there can be, close together.
fn crowd() -> Vec<Mark> {
    let shapes = [Shape::Ring, Shape::Box, Shape::Arrow, Shape::Underline, Shape::Label];
    let inks = [Ink::Red, Ink::Orange, Ink::Yellow, Ink::Green, Ink::Blue, Ink::Purple, Ink::White];
    let mut marks: Vec<Mark> = several();
    for i in 0..8u8 {
        let at = Rect::new(330.0 + f64::from(i % 4) * 66.0, 356.0 + f64::from(i / 4) * 40.0, 56.0, 24.0);
        let shape = if i % 2 == 0 { Shape::Step(i + 3) } else { shapes[usize::from(i / 2)] };
        marks.push(Mark::new(shape, Target::Area(at)).inked(inks[usize::from(i) % inks.len()]).saying(if i % 3 == 0 { "This one" } else { "" }));
    }
    marks
}

fn points() -> Vec<Mark> {
    let at = |x, y| Target::At(Point::new(x, y));
    vec![
        Mark::new(Shape::Ring, at(150.0, 420.0)),
        Mark::new(Shape::Box, at(300.0, 420.0)).inked(Ink::Blue),
        Mark::new(Shape::Underline, at(450.0, 420.0)).inked(Ink::Green),
        Mark::new(Shape::Arrow, at(600.0, 420.0)).inked(Ink::Yellow),
        Mark::new(Shape::Step(12), at(750.0, 420.0)).inked(Ink::White),
        Mark::new(Shape::Ring, Target::Area(Rect::new(2.0, 2.0, 916.0, 596.0))).inked(Ink::Purple).saying("The whole page"),
        Mark::new(Shape::Ring, Target::Area(Rect::new(420.0, 500.0, 36.0, 36.0))).inked(Ink::Orange).saying("A round one"),
    ]
}

fn draw(file: &Path, mut items: Vec<Item>, marks: Vec<Mark>, at: f64) -> Result<(), Box<dyn Error>> {
    let display = Display { id: 1, bounds: PAGE, scale: 2.0, name: String::new(), is_main: true };
    let mut board = Marks::new(Displays(vec![display]), Arc::new(marks_width));
    for mark in marks {
        board.add(mark, 0.0);
    }
    items.extend(board.sheets(at).into_iter().flat_map(|sheet| sheet.items));
    fs::write(file, png(&marks_picture(&items, PAGE))?)?;
    println!("{}", file.display());
    Ok(())
}

pub fn run(folder: &Path) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    for (name, page) in [("light", light()), ("dark", dark()), ("colourful", colourful())] {
        draw(&folder.join(format!("marks-{name}.png")), page, several(), 1.0)?;
    }
    draw(&folder.join("marks-crowded.png"), light(), crowd(), 1.0)?;
    draw(&folder.join("marks-points.png"), dark(), points(), 1.0)?;
    draw(&folder.join("marks-drawing.png"), light(), several(), 0.08)?;
    draw(&folder.join("marks-fading.png"), light(), several(), 6.2)
}
