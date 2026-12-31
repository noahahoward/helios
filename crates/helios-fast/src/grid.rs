//! Plays games of the 2048 kind: four keys push all numbers to one side, equal neighbours become one. Looks a few moves ahead
//! and weighs what the page may add. A board is one number of 64 bits, four for each cell from the top left: 0 is empty, n is 2^n.
use std::{collections::HashMap, sync::LazyLock};

/// Left, right, up, down.
pub const WAYS: usize = 4;
const LOOK_AHEAD: u32 = 4;
/// What is less likely than this is not looked at.
const UNLIKELY: f32 = 0.0015;

struct Tables {
    left: Vec<u16>,
    right: Vec<u16>,
    worth: Vec<f32>,
}
static TABLES: LazyLock<Tables> = LazyLock::new(Tables::new);

/// Takes a moment, so it is done before the page opens.
pub fn prepare() {
    LazyLock::force(&TABLES);
}

fn turned_row(row: u16) -> u16 {
    row >> 12 | row >> 4 & 0xF0 | row << 4 & 0xF00 | row << 12
}

/// Rows become columns.
pub fn turned(board: u64) -> u64 {
    let a = board & 0xF0F0_0F0F_F0F0_0F0F | (board & 0x0000_F0F0_0000_F0F0) << 12 | (board & 0x0F0F_0000_0F0F_0000) >> 12;
    a & 0xFF00_FF00_00FF_00FF | (a & 0x00FF_00FF_0000_0000) >> 24 | (a & 0x0000_0000_FF00_FF00) << 24
}

impl Tables {
    fn new() -> Self {
        let cells = |row: u16| [0, 4, 8, 12].map(|at| row >> at & 15);
        let pushed = |row: u16| {
            let (mut out, mut at, mut last) = ([0u16; 4], 0, 0);
            for cell in cells(row).into_iter().filter(|cell| *cell > 0) {
                if cell == last && cell < 15 {
                    out[at - 1] += 1;
                    last = 0;
                } else {
                    out[at] = cell;
                    at += 1;
                    last = cell;
                }
            }
            out[0] | out[1] << 4 | out[2] << 8 | out[3] << 12
        };
        // Good are empty cells and equal neighbours, bad are large numbers spread out and out of order.
        let worth = |row: u16| {
            let cells = cells(row);
            let (mut empty, mut pairs, mut same, mut last, mut sum) = (0.0, 0.0, 0.0, 0, 0f32);
            for cell in cells {
                sum += f32::from(cell).powf(3.5);
                if cell == 0 {
                    empty += 1.0;
                    continue;
                }
                if cell == last {
                    same += 1.0;
                } else {
                    pairs += if same > 0.0 { 1.0 + same } else { 0.0 };
                    same = 0.0;
                }
                last = cell;
            }
            pairs += if same > 0.0 { 1.0 + same } else { 0.0 };
            let steps = cells.windows(2).map(|two| f32::from(two[0]).powi(4) - f32::from(two[1]).powi(4));
            let (falls, rises) = steps.fold((0f32, 0f32), |(falls, rises), step| (falls + step.max(0.0), rises + (-step).max(0.0)));
            200_000.0 + 270.0 * empty + 700.0 * pairs - 47.0 * falls.min(rises) - 11.0 * sum
        };
        let left: Vec<_> = (0..=u16::MAX).map(pushed).collect();
        let right = (0..=u16::MAX).map(|row| turned_row(left[usize::from(turned_row(row))])).collect();
        Self { left, right, worth: (0..=u16::MAX).map(worth).collect() }
    }
}

fn rows(board: u64) -> [usize; 4] {
    [0, 16, 32, 48].map(|at| usize::from((board >> at) as u16))
}

/// The board after this key, before the page adds a number.
pub fn after(board: u64, way: usize) -> u64 {
    let push = |board: u64, table: &[u16]| rows(board).iter().enumerate().fold(0, |out, (at, row)| out | u64::from(table[*row]) << (16 * at));
    match way {
        0 => push(board, &TABLES.left),
        1 => push(board, &TABLES.right),
        2 => turned(push(turned(board), &TABLES.left)),
        _ => turned(push(turned(board), &TABLES.right)),
    }
}

pub fn highest(board: u64) -> u32 {
    (0..16).map(|at| (board >> (4 * at) & 15) as u32).max().unwrap_or(0)
}

/// From numbers row by row. None if it is no such board.
pub fn board(numbers: &[u64]) -> Option<u64> {
    let is_fine = numbers.len() == 16 && numbers.iter().all(|number| *number == 0 || number.is_power_of_two() && (2..=32768).contains(number));
    is_fine
        .then(|| numbers.iter().enumerate().fold(0, |board, (at, number)| board | if *number > 0 { u64::from(number.trailing_zeros()) << (4 * at) } else { 0 }))
}

fn worth(board: u64) -> f32 {
    rows(board).into_iter().chain(rows(turned(board))).map(|row| TABLES.worth[row]).sum()
}

type Seen = HashMap<(u64, u32), f32, std::hash::BuildHasherDefault<Quick>>;
/// Boards are random enough already. The usual way to spread keys costs more than the search saves.
#[derive(Default)]
struct Quick(u64);
impl std::hash::Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
    fn write(&mut self, _: &[u8]) {}
    fn write_u64(&mut self, number: u64) {
        self.0 = (self.0 ^ number).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    fn write_u32(&mut self, number: u32) {
        self.write_u64(number.into());
    }
}

/// The page puts a 2 (nine times of ten) or a 4 into any empty cell.
fn chance(board: u64, depth: u32, likely: f32, seen: &mut Seen) -> f32 {
    if depth == 0 || likely < UNLIKELY {
        return worth(board);
    }
    if let Some(known) = seen.get(&(board, depth)) {
        return *known;
    }
    let empty = (0..16).filter(|at| board >> (4 * at) & 15 == 0);
    let count = empty.clone().count() as f32;
    let likely = likely / count;
    let sum: f32 =
        empty.map(|at| 0.9 * best(board | 1 << (4 * at), depth, likely * 0.9, seen).1 + 0.1 * best(board | 2 << (4 * at), depth, likely * 0.1, seen).1).sum();
    seen.insert((board, depth), sum / count);
    sum / count
}

fn best(board: u64, depth: u32, likely: f32, seen: &mut Seen) -> (Option<usize>, f32) {
    let mut best = (None, 0.0);
    for way in 0..WAYS {
        let next = after(board, way);
        if next != board {
            let value = chance(next, depth - 1, likely, seen);
            if best.0.is_none() || value > best.1 {
                best = (Some(way), value);
            }
        }
    }
    best
}

/// None if no key moves anything.
pub fn choose(board: u64) -> Option<usize> {
    // With many different numbers on the board every mistake costs the game, so then it looks one move further.
    let kinds = (0..16).fold(0u16, |kinds, at| kinds | 1 << (board >> (4 * at) & 15)).count_ones();
    best(board, LOOK_AHEAD + u32::from(kinds > 7), 1.0, &mut Seen::default()).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(rows: [[u64; 4]; 4]) -> u64 {
        board(&rows.concat()).unwrap()
    }
    fn next(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }
    fn add(board: u64, seed: &mut u64) -> u64 {
        let empty: Vec<_> = (0..16).filter(|at| board >> (4 * at) & 15 == 0).collect();
        board | (if next(seed).is_multiple_of(10) { 2 } else { 1 }) << (4 * empty[next(seed) as usize % empty.len()])
    }
    /// The highest number, the moves and the longest thought.
    fn play(mut seed: u64) -> (u32, u32, std::time::Duration) {
        let first = add(0, &mut seed);
        let (mut board, mut moves, mut longest) = (add(first, &mut seed), 0, std::time::Duration::ZERO);
        while highest(board) < 11 {
            let start = std::time::Instant::now();
            let Some(way) = choose(board) else { break };
            longest = longest.max(start.elapsed());
            board = add(after(board, way), &mut seed);
            moves += 1;
        }
        (highest(board), moves, longest)
    }

    #[test]
    fn pushes_as_the_game_does() {
        let start = read([[2, 2, 2, 2], [4, 0, 4, 8], [2, 4, 8, 16], [0, 0, 0, 2]]);
        assert_eq!(after(start, 0), read([[4, 4, 0, 0], [8, 8, 0, 0], [2, 4, 8, 16], [2, 0, 0, 0]]));
        assert_eq!(after(start, 1), read([[0, 0, 4, 4], [0, 0, 8, 8], [2, 4, 8, 16], [0, 0, 0, 2]]));
        assert_eq!(after(start, 2), read([[2, 2, 2, 2], [4, 4, 4, 8], [2, 0, 8, 16], [0, 0, 0, 2]]));
        assert_eq!(after(start, 3), read([[0, 0, 0, 2], [2, 0, 2, 8], [4, 2, 4, 16], [2, 4, 8, 2]]));
        assert_eq!(turned(turned(start)), start);
    }

    #[test]
    fn knows_what_is_no_board() {
        assert!(board(&[0; 16]).is_some() && board(&[0; 15]).is_none() && board(&[3; 16]).is_none() && board(&[1; 16]).is_none());
        assert_eq!(choose(read([[2, 4, 2, 4], [4, 2, 4, 2], [2, 4, 2, 4], [4, 2, 4, 2]])), None);
    }

    /// Two short games of a debug build. The real measure is below.
    #[test]
    fn makes_large_numbers() {
        let start = read([[1024, 512, 256, 128], [4, 8, 32, 64], [2, 0, 0, 0], [0, 0, 0, 0]]);
        let (mut seed, mut now) = (7, start);
        while highest(now) < 11 {
            now = add(after(now, choose(now).expect("not lost")), &mut seed);
        }
    }

    /// cargo test --release -p helios-fast -- --ignored --nocapture wins_nearly_always
    #[test]
    #[ignore = "only fast enough in a release build"]
    fn wins_nearly_always() {
        prepare();
        let start = std::time::Instant::now();
        let games: Vec<_> = (1..=400u64).map(|seed| play(seed * 0x9E37_79B9)).collect();
        let won = games.iter().filter(|(highest, ..)| *highest >= 11).count();
        let longest = games.iter().map(|(.., longest)| *longest).max().unwrap();
        let moves = games.iter().map(|(_, moves, _)| moves).sum::<u32>();
        println!("{won} of 400 won, {:.2} s a game, {} moves, longest thought {longest:?}", start.elapsed().as_secs_f64() / 400.0, moves / 400);
        assert!(won >= 392);
    }
}
