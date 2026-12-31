//! Many small pictures on one sheet, each with its second in the corner, so that a model can say when something happens.
//! Five by five pictures of 268 pixels, one for each second, is what the models read best.
use crate::Picture;
use helios_core::Rect;

pub const COLUMNS: usize = 5;
pub const ROWS: usize = 5;
pub const CELL_WIDTH: u32 = 268;

/// Pixels of black between pictures.
const GAP: usize = 2;
/// The digits and the point, 3 × 5 dots, a row in each number, the left dot the highest bit.
const DIGITS: [[u8; 5]; 11] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
    [0, 0, 0, 0, 2],
];
/// Pixels of a dot.
const DOT: usize = 4;
const AROUND: usize = 3;
const YELLOW: [u8; 4] = [255, 230, 0, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// The number on a picture: the second, with tenths only if it is between two.
fn label(at: f64) -> String {
    let tenths = (at.max(0.0) * 10.0).round() as u64;
    if tenths.is_multiple_of(10) { (tenths / 10).to_string() } else { format!("{}.{}", tenths / 10, tenths % 10) }
}

/// The pictures with their times, in this order, row by row. Each cell is as large as the first picture; others are scaled
/// to it. A picture that does not have as many pixels as it says stays black.
pub fn sheets(pictures: &[(f64, Picture)]) -> Vec<Picture> {
    let Some((_, first)) = pictures.first() else { return vec![] };
    let (wide, high) = (first.width as usize, first.height as usize);
    if wide == 0 || high == 0 {
        return vec![];
    }
    pictures.chunks(COLUMNS * ROWS).map(|some| sheet(some, wide, high)).collect()
}

fn sheet(pictures: &[(f64, Picture)], wide: usize, high: usize) -> Picture {
    let width = COLUMNS * wide + (COLUMNS - 1) * GAP;
    let rows = pictures.len().div_ceil(COLUMNS);
    let height = rows * high + (rows - 1) * GAP;
    let mut rgba = BLACK.repeat(width * height);
    for (place, (at, picture)) in pictures.iter().enumerate() {
        let (left, top) = (place % COLUMNS * (wide + GAP), place / COLUMNS * (high + GAP));
        let (from_wide, from_high) = (picture.width as usize, picture.height as usize);
        if from_wide > 0 && from_high > 0 && picture.rgba.len() == from_wide * from_high * 4 {
            for y in 0..high {
                for x in 0..wide {
                    let from = (y * from_high / high * from_wide + x * from_wide / wide) * 4;
                    let to = ((top + y) * width + left + x) * 4;
                    rgba[to..to + 4].copy_from_slice(&picture.rgba[from..from + 4]);
                }
            }
        }
        write(&mut rgba, width, (left, top), (wide, high), &label(*at));
    }
    Picture { rgba, width: width as u32, height: height as u32, captured: Rect::new(0.0, 0.0, width as f64, height as f64) }
}

/// Black digits on yellow in the upper left corner of a cell, cut off at its edges.
fn write(rgba: &mut [u8], width: usize, (left, top): (usize, usize), (wide, high): (usize, usize), text: &str) {
    let mut fill = |x: usize, y: usize, across: usize, down: usize, colour: [u8; 4]| {
        for y in y..(y + down).min(high) {
            for x in x..(x + across).min(wide) {
                let to = ((top + y) * width + left + x) * 4;
                rgba[to..to + 4].copy_from_slice(&colour);
            }
        }
    };
    let dots = |sign: char| sign.to_digit(10).map_or(&DIGITS[10], |digit| &DIGITS[digit as usize]);
    fill(0, 0, text.len() * 4 * DOT - DOT + 2 * AROUND, 5 * DOT + 2 * AROUND, YELLOW);
    for (place, sign) in text.chars().enumerate() {
        for (row, bits) in dots(sign).iter().enumerate() {
            for column in 0..3 {
                if bits & (4 >> column) != 0 {
                    fill(AROUND + (place * 4 + column) * DOT, AROUND + row * DOT, DOT, DOT, BLACK);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(width: u32, height: u32, value: u8) -> Picture {
        Picture { rgba: [value, value, value, 255].repeat((width * height) as usize), width, height, captured: Rect::default() }
    }
    fn at(picture: &Picture, x: usize, y: usize) -> [u8; 4] {
        let place = (y * picture.width as usize + x) * 4;
        picture.rgba[place..place + 4].try_into().unwrap()
    }

    #[test]
    fn whole_seconds_have_no_tenths() {
        assert_eq!([0.0, 83.0, 83.4, 83.96, 599.02].map(label), ["0", "83", "83.4", "84", "599"]);
    }

    #[test]
    fn five_by_five_row_by_row() {
        let pictures: Vec<_> = (0..27).map(|n| (f64::from(n), grey(100, 60, 50 + n as u8))).collect();
        let made = sheets(&pictures);
        assert_eq!(made.len(), 2);
        assert_eq!((made[0].width, made[0].height), (508, 308));
        assert_eq!((made[1].width, made[1].height), (508, 60), "only the rows that are needed");
        assert_eq!(at(&made[0], 50, 50), [50, 50, 50, 255]);
        assert_eq!(at(&made[0], 102 + 50, 62 + 50), [56, 56, 56, 255]);
        assert_eq!(at(&made[0], 100, 50), BLACK, "the gap");
        assert_eq!(at(&made[1], 2 * 102 + 50, 50), BLACK, "nothing there");
        assert!(sheets(&[]).is_empty());
    }

    #[test]
    fn the_number_is_in_the_corner() {
        let made = sheets(&[(1.0, grey(100, 60, 128))]);
        assert_eq!(at(&made[0], 0, 0), YELLOW);
        // The middle column of a 1 is black, its lower row is full.
        assert_eq!(at(&made[0], AROUND + DOT, AROUND), BLACK);
        assert_eq!(at(&made[0], AROUND, AROUND), YELLOW);
        assert_eq!(at(&made[0], AROUND, AROUND + 4 * DOT), BLACK);
        assert_eq!(at(&made[0], 40, 40), [128, 128, 128, 255]);
        assert_eq!(sheets(&[(123.4, grey(8, 8, 1))])[0].rgba.len(), (48 * 8) * 4, "cut off in a tiny cell");
    }
}
