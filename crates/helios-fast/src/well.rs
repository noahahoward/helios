//! Finds the field of a falling-blocks game in a picture and reads its squares. It knows nothing of the page or the program: only
//! that the field is dark, twice as high as wide, and that ten squares lie side by side in it.
use crate::tetris::{Board, HEIGHT, Piece, WIDTH};
use helios_platform::Picture;

/// Brighter than this is no empty field any more. The lines between the squares are darker.
const DARK: u8 = 52;
/// A full square is at least this bright in its middle.
const FULL: u32 = 72;
/// Smaller fields cannot be read.
const LEAST: usize = 60;

/// Where the field lies, in pixels of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Well {
    pub left: f64,
    pub top: f64,
    /// Side of a square.
    pub square: f64,
}

/// What is seen in the field: every full square with its colour.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    pub squares: [[Option<[u8; 3]>; WIDTH]; HEIGHT],
}

fn brightness(picture: &Picture, x: usize, y: usize) -> u8 {
    let at = (y * picture.width as usize + x) * 4;
    picture.rgba[at..at + 3].iter().copied().max().unwrap_or(0)
}

/// The largest dark rectangle that is not much too flat or too high: left, top, width, height.
fn darkest(picture: &Picture, step: usize) -> Option<(usize, usize, usize, usize)> {
    let (wide, high) = (picture.width as usize / step, picture.height as usize / step);
    let mut up = vec![0usize; wide + 1];
    let mut best: Option<(usize, (usize, usize, usize, usize))> = None;
    for row in 0..high {
        for (column, up) in up.iter_mut().enumerate().take(wide) {
            let is_dark = brightness(picture, column * step, row * step) <= DARK;
            *up = if is_dark { *up + 1 } else { 0 };
        }
        // The largest rectangle that stands on this row, in one pass.
        let mut open: Vec<(usize, usize)> = vec![];
        // The last one is no column any more and always 0, which ends whatever is still open.
        for (column, now) in up.iter().copied().enumerate() {
            let mut from = column;
            while let Some(&(start, tall)) = open.last().filter(|(_, tall)| *tall > now) {
                open.pop();
                let (width, area) = (column - start, (column - start) * tall);
                // While a piece falls, only what lies below it is one dark rectangle. It is never flatter than half the field.
                let is_likely = tall * 10 >= width * 9 && tall * 10 <= width * 23;
                if is_likely && best.is_none_or(|(most, _)| area > most) {
                    best = Some((area, (start, row + 1 - tall, width, tall)));
                }
                from = start;
            }
            if open.last().is_none_or(|(_, tall)| *tall < now) {
                open.push((from, now));
            }
        }
    }
    let (_, (x, y, width, height)) = best?;
    Some((x * step, y * step, width * step, height * step))
}

/// Where lines stand that lie so far apart, as well as that can be said: the first one, how far apart, and how much brighter the
/// lines are than what lies between them. `profile` is the brightness along the side.
fn lines(profile: &[f64], count: usize, around: f64, last_near: Option<f64>) -> Option<(f64, f64, f64)> {
    let at = |place: f64| {
        let place = place.round();
        if place < 0.0 { 0.0 } else { profile.get(place as usize).copied().unwrap_or(0.0) }
    };
    let mut best: Option<(f64, f64, f64)> = None;
    let mut apart = around * 0.92;
    while apart <= around * 1.06 {
        let long = apart * count as f64;
        let mut first = 0.0;
        while first + long < profile.len() as f64 {
            if last_near.is_none_or(|last| (first + long - last).abs() < apart * 0.45) {
                let on: f64 = (0..=count).map(|line| at(first + line as f64 * apart)).sum::<f64>() / (count + 1) as f64;
                let off: f64 = (0..count).map(|line| at(first + (line as f64 + 0.5) * apart)).sum::<f64>() / count as f64;
                if best.is_none_or(|(.., most)| on - off > most) {
                    best = Some((first, apart, on - off));
                }
            }
            first += 0.5;
        }
        apart += around * 0.0025;
    }
    best
}

impl Well {
    /// At the beginning of a game, while nothing lies at the bottom yet. None if there is no such field in the picture.
    pub fn find(picture: &Picture) -> Option<Self> {
        if picture.rgba.len() < picture.width as usize * picture.height as usize * 4 {
            return None;
        }
        let (x, y, width, height) = darkest(picture, 2)?;
        if width < LEAST || height < LEAST {
            return None;
        }
        // A little more than was found, because the outermost lines may be too bright.
        let around = width as f64 / WIDTH as f64;
        let more = around.ceil() as usize;
        let (from, to) = (x.saturating_sub(more), (x + width + more).min(picture.width as usize));
        // Many games show where a piece will land, and that outline ends the dark rectangle. But a row of the field stays mostly dark.
        let is_field = |y: usize| {
            let dark = (x + 4..x + width - 4).step_by(3).filter(|x| brightness(picture, *x, y) <= DARK).count();
            dark * 3 * 5 >= (width - 8) * 2
        };
        let mut bottom = y + height;
        while bottom + 1 < picture.height as usize && is_field(bottom) {
            bottom += 1;
        }
        let below = (bottom + more).min(picture.height as usize);
        let above = bottom.saturating_sub((around * (HEIGHT as f64 + 1.5)) as usize);
        // Along the width only what is dark counts, so that nothing beside the field looks like a line of it.
        let clean = |value: u8| if value <= DARK { f64::from(value) } else { 0.0 };
        let across: Vec<f64> =
            (from..to).map(|x| (y..bottom).step_by(3).map(|y| clean(brightness(picture, x, y))).sum::<f64>() / (height / 3).max(1) as f64).collect();
        let (first, square, clear) = lines(&across, WIDTH, around, None)?;
        // Without lines between the squares the edges of the dark field have to do.
        let (left, square) = if clear > 4.0 { (from as f64 + first, square) } else { (x as f64, around) };
        let inside = (left + square * 0.2) as usize..(left + square * 9.8) as usize;
        let down: Vec<f64> = (above..below)
            .map(|y| inside.clone().step_by(3).map(|x| clean(brightness(picture, x, y))).sum::<f64>() / (inside.len() / 3).max(1) as f64)
            .collect();
        let top = match lines(&down, HEIGHT, square, Some((bottom - above) as f64)) {
            Some((first, high, clear)) if clear > 4.0 && (high - square).abs() < square * 0.04 => above as f64 + first,
            _ => bottom as f64 - square * HEIGHT as f64,
        };
        (top > -square * 0.5).then_some(Self { left, top: top.max(0.0), square })
    }

    pub fn look(&self, picture: &Picture) -> Look {
        let mut look = Look::default();
        for (row, squares) in look.squares.iter_mut().enumerate() {
            for (column, square) in squares.iter_mut().enumerate() {
                let start = |begin: f64, number: usize| begin + (number as f64 + 0.3) * self.square;
                let (x, y) = (start(self.left, column) as usize, start(self.top, row) as usize);
                let side = (self.square * 0.4).max(2.0) as usize;
                let (mut sum, mut count) = ([0u32; 3], 0);
                for y in (y..y + side).step_by(2).filter(|y| *y < picture.height as usize) {
                    for x in (x..x + side).step_by(2).filter(|x| *x < picture.width as usize) {
                        let at = (y * picture.width as usize + x) * 4;
                        sum.iter_mut().zip(&picture.rgba[at..at + 3]).for_each(|(sum, value)| *sum += u32::from(*value));
                        count += 1;
                    }
                }
                let mean = sum.map(|sum| sum / count.max(1));
                *square = (mean.iter().max() >= Some(&FULL)).then(|| mean.map(|value| value as u8));
            }
        }
        look
    }
}

/// How different two colours are.
fn apart(one: [u8; 3], other: [u8; 3]) -> u32 {
    one.iter().zip(other).map(|(one, other)| u32::from(one.abs_diff(other))).sum()
}

impl Look {
    pub fn board(&self) -> Board {
        Board(self.squares.map(|row| row.iter().enumerate().filter(|(_, square)| square.is_some()).map(|(column, _)| 1 << column).sum()))
    }

    /// The falling piece and the field without it. None while there is none that is whole: between two pieces, or while rows
    /// disappear. It hangs in the air, so nothing of another colour matters for it, and what lies on top is looked at first.
    pub fn falling(&self) -> Option<(Vec<(usize, usize)>, Board)> {
        let (row, column) =
            (0..HEIGHT).flat_map(|row| (0..WIDTH).map(move |column| (row, column))).find(|(row, column)| self.squares[*row][*column].is_some())?;
        let colour = self.squares[row][column]?;
        let (mut found, mut open) = (vec![(row, column)], vec![(row, column)]);
        while let Some((row, column)) = open.pop() {
            let beside = [(row.wrapping_sub(1), column), (row + 1, column), (row, column.wrapping_sub(1)), (row, column + 1)];
            for (row, column) in beside {
                let is_same = self.squares.get(row).and_then(|row| row.get(column)).is_some_and(|square| square.is_some_and(|other| apart(colour, other) < 60));
                if is_same && !found.contains(&(row, column)) {
                    found.push((row, column));
                    open.push((row, column));
                }
            }
        }
        if found.len() != 4 {
            return None;
        }
        let mut board = self.board();
        found.iter().for_each(|(row, column)| board.0[*row] &= !(1 << column));
        Some((found, board))
    }

    pub fn piece(&self) -> Option<(Piece, usize, usize, usize, Board)> {
        let (squares, board) = self.falling()?;
        let (piece, turns) = Piece::of(&squares)?;
        let top = squares.iter().map(|square| square.0).min()?;
        let left = squares.iter().map(|square| square.1).min()?;
        Some((piece, turns, top, left, board))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::Rect;

    /// A field as games draw it: dark, with faint lines, a bright frame and other things around it.
    fn drawn(square: usize, (left, top): (usize, usize), has_lines: bool, full: &[(usize, usize, [u8; 3])]) -> Picture {
        let (width, height) = (left + square * 10 + 160, top + square * 20 + 40);
        let mut rgba = vec![200u8; width * height * 4];
        let mut paint = |x: usize, y: usize, colour: [u8; 3]| rgba[(y * width + x) * 4..][..3].copy_from_slice(&colour);
        for y in 0..square * 20 + 1 {
            for x in 0..square * 10 + 1 {
                let is_line = has_lines && (x % square == 0 || y % square == 0);
                paint(left + x, top + y, if is_line { [36; 3] } else { [2; 3] });
            }
        }
        // A panel with the next piece, dark as well.
        for y in 0..square * 5 {
            for x in 0..100 {
                paint(left + square * 10 + 30 + x, top + y, [30; 3]);
            }
        }
        for (row, column, colour) in full {
            for y in 1..square {
                for x in 1..square {
                    paint(left + column * square + x, top + row * square + y, *colour);
                }
            }
        }
        Picture { rgba, width: width as u32, height: height as u32, captured: Rect::new(0.0, 0.0, width as f64, height as f64) }
    }
    const BLUE: [u8; 3] = [0, 126, 202];
    const RED: [u8; 3] = [199, 0, 0];

    #[test]
    fn finds_the_field_and_reads_it() {
        let full = [(4, 3, BLUE), (5, 3, BLUE), (5, 4, BLUE), (5, 5, BLUE), (19, 0, RED), (19, 1, RED), (18, 9, BLUE)];
        for (square, corner, has_lines) in [(26, (270, 40), true), (17, (33, 12), true), (31, (101, 57), true), (26, (270, 40), false)] {
            let well = Well::find(&drawn(square, corner, has_lines, &full[..4])).unwrap();
            let picture = drawn(square, corner, has_lines, &full);
            let off = (well.left - corner.0 as f64).abs().max((well.top - corner.1 as f64).abs());
            assert!(off <= 2.0 && (well.square - square as f64).abs() < 0.3, "{square} at {corner:?}, lines {has_lines}: {well:?}");
            let (piece, turns, top, left, board) = well.look(&picture).piece().unwrap();
            assert_eq!((piece, turns, top, left), (Piece::J, 0, 4, 3));
            assert_eq!((board.0[19], board.0[18], board.count()), (0b11, 1 << 9, 3));
        }
    }

    /// An outline shows where the piece will land.
    #[test]
    fn an_outline_at_the_bottom_is_no_end_of_the_field() {
        let mut picture = drawn(26, (270, 40), true, &[(4, 3, BLUE), (5, 3, BLUE), (5, 4, BLUE), (5, 5, BLUE)]);
        let width = picture.width as usize;
        for (row, column) in [(18, 3), (19, 3), (19, 4), (19, 5)] {
            for along in 0..26 {
                for (x, y) in [(along, 1), (along, 25), (1, along), (25, along)] {
                    picture.rgba[((40 + row * 26 + y) * width + 270 + column * 26 + x) * 4..][..3].copy_from_slice(&[90, 110, 130]);
                }
            }
        }
        let well = Well::find(&picture).unwrap();
        assert!((well.top - 40.0).abs() <= 2.0 && (well.left - 270.0).abs() <= 2.0, "{well:?}");
        assert_eq!(well.look(&picture).piece().map(|(piece, .., board)| (piece, board.count())), Some((Piece::J, 0)));
    }

    #[test]
    fn sees_when_there_is_no_field_or_no_piece() {
        let blank = Picture { rgba: vec![255; 300 * 300 * 4], width: 300, height: 300, captured: Rect::default() };
        assert!(Well::find(&blank).is_none());
        let picture = drawn(26, (50, 20), true, &[(3, 3, BLUE), (3, 4, BLUE), (3, 5, BLUE)]);
        assert!(Well::find(&picture).unwrap().look(&picture).piece().is_none(), "three squares are no piece");
        // It touches another one of another colour.
        let picture = drawn(26, (50, 20), true, &[(3, 3, BLUE), (3, 4, BLUE), (4, 3, BLUE), (4, 4, BLUE), (5, 4, RED), (6, 4, RED)]);
        let (piece, .., board) = Well::find(&picture).unwrap().look(&picture).piece().unwrap();
        assert_eq!((piece, board.count()), (Piece::O, 2));
    }
}
