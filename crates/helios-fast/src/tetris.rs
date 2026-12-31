//! Plays Tetris: where a piece goes, and which keys bring it there. It knows a board only as squares that are full or empty, so
//! it does not matter how a game draws them.

pub const WIDTH: usize = 10;
pub const HEIGHT: usize = 20;
const FULL: u16 = (1 << WIDTH) - 1;

/// From the top row to the bottom row. Bit 0 is the square at the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Board(pub [u16; HEIGHT]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Piece {
    I,
    O,
    T,
    S,
    Z,
    J,
    L,
}

/// How a piece lies after so many turns to the right: its rows from the top, the lowest bit at the left, and how far its left
/// edge stands from where the box of the piece begins.
type Lying = (&'static [u16], usize);

impl Piece {
    pub const ALL: [Piece; 7] = [Piece::I, Piece::O, Piece::T, Piece::S, Piece::Z, Piece::J, Piece::L];

    /// The four ways it can lie, in the order in which turning to the right brings them.
    pub fn ways(self) -> &'static [Lying] {
        match self {
            Piece::I => &[(&[0b1111], 0), (&[1, 1, 1, 1], 2), (&[0b1111], 0), (&[1, 1, 1, 1], 1)],
            Piece::O => &[(&[0b11, 0b11], 0)],
            Piece::T => &[(&[0b010, 0b111], 0), (&[0b01, 0b11, 0b01], 1), (&[0b111, 0b010], 0), (&[0b10, 0b11, 0b10], 0)],
            Piece::S => &[(&[0b110, 0b011], 0), (&[0b01, 0b11, 0b10], 1), (&[0b110, 0b011], 0), (&[0b01, 0b11, 0b10], 0)],
            Piece::Z => &[(&[0b011, 0b110], 0), (&[0b10, 0b11, 0b01], 1), (&[0b011, 0b110], 0), (&[0b10, 0b11, 0b01], 0)],
            Piece::J => &[(&[0b001, 0b111], 0), (&[0b11, 0b01, 0b01], 1), (&[0b111, 0b100], 0), (&[0b10, 0b10, 0b11], 0)],
            Piece::L => &[(&[0b100, 0b111], 0), (&[0b01, 0b01, 0b11], 1), (&[0b111, 0b001], 0), (&[0b11, 0b10, 0b10], 0)],
        }
    }

    /// Which piece these squares are, and after how many turns. The squares are (row, column).
    pub fn of(squares: &[(usize, usize)]) -> Option<(Piece, usize)> {
        let (top, left) = (squares.iter().map(|one| one.0).min()?, squares.iter().map(|one| one.1).min()?);
        let mut rows = [0u16; 4];
        for (row, column) in squares {
            *rows.get_mut(row - top)? |= 1 << (column - left);
        }
        let high = rows.iter().rposition(|row| *row != 0)? + 1;
        if squares.len() != 4 {
            return None;
        }
        Piece::ALL.into_iter().find_map(|piece| Some((piece, piece.ways().iter().position(|(shape, _)| **shape == rows[..high])?)))
    }
}

/// Where a piece is to go: so many turns to the right, and the column of its left edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Goal {
    pub turns: usize,
    pub left: usize,
}

impl Board {
    pub fn is_full(&self, row: usize, column: usize) -> bool {
        self.0[row] >> column & 1 == 1
    }
    pub fn count(&self) -> u32 {
        self.0.iter().map(|row| row.count_ones()).sum()
    }

    fn fits(&self, shape: &[u16], top: usize, left: usize) -> bool {
        top + shape.len() <= HEIGHT && shape.iter().enumerate().all(|(row, bits)| self.0[top + row] & bits << left == 0)
    }

    /// Lets the piece fall there. The board afterwards, how many rows went, how many squares of the piece went with them, and the
    /// row its top came to lie in. None if it does not fit at all.
    fn after(&self, shape: &[u16], left: usize) -> Option<(Self, u32, u32, usize)> {
        let mut top = 0;
        if !self.fits(shape, 0, left) {
            return None;
        }
        while self.fits(shape, top + 1, left) {
            top += 1;
        }
        let mut board = *self;
        let (mut gone, mut own) = (0, 0);
        for (row, bits) in shape.iter().enumerate() {
            board.0[top + row] |= bits << left;
            if board.0[top + row] == FULL {
                (gone, own) = (gone + 1, own + bits.count_ones());
            }
        }
        if gone > 0 {
            let mut kept = [0; HEIGHT];
            let mut to = HEIGHT;
            for row in board.0.iter().rev().filter(|row| **row != FULL) {
                to -= 1;
                kept[to] = *row;
            }
            board.0 = kept;
        }
        Some((board, gone, own, top))
    }

    /// The well-known weights of Pierre Dellacherie, tuned by others afterwards. They keep a board low, even and without holes.
    fn worth(&self, shape: &[u16], (gone, own, top): (u32, u32, usize)) -> f32 {
        let landing = (HEIGHT - top) as f32 - shape.len() as f32 / 2.0;
        // Beside the board everything is full, above it everything is empty.
        let walls = |row: &u16| u32::from(*row) << 1 | 1 | 1 << (WIDTH + 1);
        let across: u32 = self.0.iter().map(|row| (walls(row) ^ walls(row) >> 1).count_ones() - 1).sum();
        let (mut down, mut holes, mut wells) = (0, 0, 0);
        let mut roof = 0u16;
        let mut before = 0u16;
        let mut deep = [0u32; WIDTH];
        for row in self.0 {
            down += (row ^ before).count_ones();
            holes += (roof & !row).count_ones();
            roof |= row;
            before = row;
            for (column, deep) in deep.iter_mut().enumerate() {
                let is_empty = row >> column & 1 == 0;
                let left = column == 0 || row >> (column - 1) & 1 == 1;
                let right = column + 1 == WIDTH || row >> (column + 1) & 1 == 1;
                if is_empty && left && right {
                    *deep += 1;
                    wells += *deep;
                } else if !is_empty {
                    *deep = 0;
                }
            }
        }
        down += (before ^ FULL).count_ones();
        -4.500_159 * landing + 3.418_127 * (gone * own) as f32
            - 3.217_888 * across as f32
            - 9.348_695 * down as f32
            - 7.899_265 * holes as f32
            - 3.385_597 * wells as f32
    }

    /// Every place the piece can fall to, with what the board is worth then.
    fn places(&self, piece: Piece) -> Vec<(Goal, Board, f32)> {
        let mut found: Vec<(Goal, Board, f32)> = vec![];
        for (turns, (shape, _)) in piece.ways().iter().enumerate() {
            let wide = shape.iter().map(|row| 16 - row.leading_zeros() as usize).max().unwrap_or(1);
            for left in 0..=WIDTH - wide {
                let Some((board, gone, own, top)) = self.after(shape, left) else { continue };
                // The same place by fewer turns is there already.
                if !found.iter().any(|(_, other, _)| *other == board) {
                    found.push((Goal { turns, left }, board, board.worth(shape, (gone, own, top))));
                }
            }
        }
        found
    }

    /// The best place for a piece if this one comes after it, if that is known. None if nothing fits any more.
    pub fn choose(&self, piece: Piece, next: Option<Piece>) -> Option<Goal> {
        let mut places = self.places(piece);
        places.sort_by(|one, other| other.2.total_cmp(&one.2));
        let Some(next) = next else { return places.first().map(|place| place.0) };
        let best = places.iter().take(12).map(|(goal, board, worth)| {
            let then = board.places(next).into_iter().map(|place| place.2).fold(f32::NEG_INFINITY, f32::max);
            (*goal, if then.is_finite() { worth + then } else { worth - 1e6 })
        });
        best.max_by(|one, other| one.1.total_cmp(&other.1)).map(|(goal, _)| goal)
    }

    pub fn drop(&self, piece: Piece, goal: Goal) -> Option<(Self, u32)> {
        self.after(piece.ways()[goal.turns].0, goal.left).map(|(board, gone, ..)| (board, gone))
    }
}

/// How the keys bring a piece from where it lies to its goal: so many turns to the right, and steps, to the right if positive.
pub fn way(piece: Piece, turns: usize, left: usize, goal: Goal) -> (usize, i32) {
    let ways = piece.ways();
    let begins = left as i32 - ways[turns].1 as i32;
    ((goal.turns + ways.len() - turns) % ways.len(), goal.left as i32 - (begins + ways[goal.turns].1 as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seven different ones in a bag, as today's games deal them. The numbers come from a small generator, so every run is the same.
    fn deal(seed: &mut u64) -> Vec<Piece> {
        let mut bag = Piece::ALL.to_vec();
        for at in (1..bag.len()).rev() {
            *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            bag.swap(at, (*seed >> 33) as usize % (at + 1));
        }
        bag
    }

    #[test]
    fn plays_for_as_long_as_one_likes() {
        for start in 1..=4 {
            let (mut seed, mut board, mut rows, mut highest) = (start, Board::default(), 0, 0);
            let mut coming = deal(&mut seed);
            for number in 0..5_000 {
                if coming.len() < 3 {
                    coming.extend(deal(&mut seed));
                }
                let piece = coming.remove(0);
                let goal = board.choose(piece, Some(coming[0])).unwrap_or_else(|| panic!("lost after {number} pieces"));
                let (after, gone) = board.drop(piece, goal).unwrap();
                (board, rows) = (after, rows + gone);
                highest = highest.max(HEIGHT - board.0.iter().position(|row| *row != 0).unwrap_or(HEIGHT));
            }
            assert!(rows > 1_980 && highest < 12, "{rows} rows, {highest} high");
        }
    }

    #[test]
    fn knows_a_piece_however_it_lies() {
        for piece in Piece::ALL {
            for (turns, (shape, _)) in piece.ways().iter().enumerate() {
                let squares: Vec<_> = (0..shape.len())
                    .flat_map(|row| (0..4).filter(move |column| shape[row] >> column & 1 == 1).map(move |column| (row + 5, column + 3)))
                    .collect();
                let (found, found_turns) = Piece::of(&squares).unwrap();
                assert_eq!((found, piece.ways()[found_turns].0), (piece, *shape), "{turns}");
            }
        }
        assert!(Piece::of(&[(0, 0), (0, 1), (0, 2)]).is_none() && Piece::of(&[(0, 0), (0, 1), (0, 2), (2, 2)]).is_none());
    }

    #[test]
    fn the_keys_lead_to_the_goal() {
        // It comes in the middle, as in today's games: the box of three begins at the fourth column.
        assert_eq!(way(Piece::T, 0, 3, Goal { turns: 0, left: 0 }), (0, -3));
        assert_eq!(way(Piece::T, 0, 3, Goal { turns: 1, left: 4 }), (1, 0), "turned, it stands one further right");
        assert_eq!(way(Piece::I, 0, 3, Goal { turns: 1, left: 9 }), (1, 4));
        assert_eq!(way(Piece::I, 1, 5, Goal { turns: 0, left: 3 }), (3, 0), "and back");
        assert_eq!(way(Piece::O, 0, 4, Goal { turns: 0, left: 8 }), (0, 4));
    }
}
