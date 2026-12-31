//! Words on a page and the tables they make, and a table as text that a spreadsheet takes.
use crate::files::File;
use helios_core::Result;

/// A word and where it stands. `y` grows downwards.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    /// All rows are as long. An empty cell is an empty text.
    pub rows: Vec<Vec<String>>,
}

/// A spreadsheet works out what begins like this as a sum, and the text of a file may be anybody's. A plain number stays.
fn is_sum(cell: &str) -> bool {
    // Whoever parts the cells elsewhere takes a quote at the beginning for one of its own.
    let cell = cell.trim_start_matches([' ', '"']);
    let number = |rest: &str| rest.chars().any(|sign| sign.is_ascii_digit()) && rest.chars().all(|sign| sign.is_ascii_digit() || " .,%€$£".contains(sign));
    match cell.chars().next() {
        Some('=' | '@' | '\t' | '\r') => true,
        Some('+' | '-') => !number(&cell[1..]),
        _ => false,
    }
}

/// With an apostrophe in front a spreadsheet takes it for text.
fn harmless(cell: &str) -> String {
    if is_sum(cell) { format!("'{cell}") } else { cell.to_string() }
}

/// Every piece of a cell that another program may take for a cell of its own, made harmless.
fn parted(cell: &str) -> String {
    cell.split_inclusive([';', '\t', '\n', '\r']).map(harmless).collect()
}

impl Table {
    /// To type or to paste into a spreadsheet: a tab between cells, a line break between rows, none at the end. What would be
    /// a formula there is made a plain text, unless formulas are wanted.
    pub fn as_tabs(&self, formulas: bool) -> String {
        let cell = |cell: &String| {
            let cell = if formulas { cell.clone() } else { harmless(cell) };
            if cell.contains(['\t', '"', '\n', '\r']) { format!("\"{}\"", cell.replace('"', "\"\"")) } else { cell }
        };
        self.rows.iter().map(|row| row.iter().map(cell).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
    }
    /// Every cell in quotes, and never a formula. Programs in many countries part the cells at ";" and not at ",", so what
    /// follows a ";", a tab or a line break inside of a cell is looked at like the beginning of one.
    pub fn as_csv(&self) -> String {
        let cell = |cell: &String| format!("\"{}\"", parted(cell).replace('"', "\"\""));
        self.rows.iter().map(|row| row.iter().map(cell).collect::<Vec<_>>().join(",") + "\r\n").collect()
    }
}

/// From left to right and as wide as that.
#[derive(Debug, Clone)]
struct Cell {
    text: String,
    left: f64,
    right: f64,
}
struct Line {
    top: f64,
    bottom: f64,
    cells: Vec<Cell>,
}

/// Words at the same height are a line, and words with little room between them are a cell.
fn lines(words: &[Word]) -> Vec<Line> {
    let mut words: Vec<&Word> = words.iter().filter(|word| !word.text.trim().is_empty()).collect();
    words.sort_by(|one, two| (one.y + one.height / 2.0).total_cmp(&(two.y + two.height / 2.0)));
    let mut rows: Vec<Vec<&Word>> = vec![];
    for word in words {
        let middle = word.y + word.height / 2.0;
        match rows.last_mut() {
            Some(row) if (middle - (row[0].y + row[0].height / 2.0)).abs() < row[0].height.min(word.height) / 2.0 => row.push(word),
            _ => rows.push(vec![word]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|one, two| one.x.total_cmp(&two.x));
            let mut cells: Vec<Cell> = vec![];
            for word in &row {
                match cells.last_mut() {
                    // A space is about a quarter of the height of the letters.
                    Some(cell) if word.x - cell.right < word.height * 0.8 => {
                        cell.text = format!("{} {}", cell.text, word.text);
                        cell.right = cell.right.max(word.x + word.width);
                    }
                    _ => cells.push(Cell { text: word.text.clone(), left: word.x, right: word.x + word.width }),
                }
            }
            let top = row.iter().map(|word| word.y).fold(f64::MAX, f64::min);
            let bottom = row.iter().map(|word| word.y + word.height).fold(f64::MIN, f64::max);
            Line { top, bottom, cells }
        })
        .collect()
}

/// The columns: what the cells of all lines cover, with the gaps between.
fn columns(lines: &[Line]) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = lines.iter().flat_map(|line| line.cells.iter().map(|cell| (cell.left, cell.right))).collect();
    all.sort_by(|one, two| one.0.total_cmp(&two.0));
    let mut columns: Vec<(f64, f64)> = vec![];
    for (left, right) in all {
        match columns.last_mut() {
            Some(column) if left <= column.1 => column.1 = column.1.max(right),
            _ => columns.push((left, right)),
        }
    }
    columns
}

fn table(lines: &[Line]) -> Option<Table> {
    // Lines with one cell at the end belong to the text after the table.
    let last = lines.iter().rposition(|line| line.cells.len() > 1)?;
    let lines = &lines[..=last];
    let columns = columns(lines);
    let rows: Vec<Vec<String>> = lines
        .iter()
        .map(|line| {
            let mut row = vec![String::new(); columns.len()];
            for cell in &line.cells {
                if let Some(place) = columns.iter().position(|column| cell.left >= column.0 && cell.right <= column.1) {
                    row[place] = cell.text.clone();
                }
            }
            row
        })
        .collect();
    (rows.len() > 1 && columns.len() > 1).then_some(Table { rows })
}

/// The tables among these words of one page, from the top. A table is two or more lines below each other with two or more
/// cells. A line with one cell stays in it if that cell stands in one of its columns.
pub fn tables(words: &[Word]) -> Vec<Table> {
    let mut found = vec![];
    let mut run: Vec<Line> = vec![];
    for line in lines(words) {
        let near = run.last().is_some_and(|last| line.top - last.bottom < (line.bottom - line.top) * 2.5);
        let fits = |cell: &Cell| columns(&run).iter().filter(|column| cell.left < column.1 && cell.right > column.0).count() == 1;
        if !run.is_empty() && !(near && (line.cells.len() > 1 || fits(&line.cells[0]))) {
            found.extend(table(&run));
            run.clear();
        }
        if !run.is_empty() || line.cells.len() > 1 {
            run.push(line);
        }
    }
    found.extend(table(&run));
    found
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PdfPage {
    /// Empty if the page is only a picture, as scanned ones are.
    pub text: String,
    pub words: Vec<Word>,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pdf {
    pub pages: Vec<PdfPage>,
    /// Pages after the first ones that were not read.
    pub left_out: usize,
}

pub trait Pdfs: Send + Sync {
    /// `FileNotReadable` if it is locked with a password or no PDF.
    fn read(&self, file: &File) -> Result<Pdf>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f64, y: f64) -> Word {
        Word { text: text.into(), x, y, width: text.len() as f64 * 6.0, height: 12.0 }
    }

    #[test]
    fn finds_a_table_between_text() {
        let words = vec![
            word("The", 50.0, 20.0),
            word("sales", 71.0, 20.0),
            word("Unit", 50.0, 100.0),
            word("price", 77.0, 100.0),
            word("Count", 200.0, 100.0),
            // Numbers stand to the right.
            word("5", 224.0, 118.0),
            word("Tea", 50.0, 118.0),
            word("Coffee", 50.0, 136.0),
            word("Juice", 50.0, 154.0),
            word("120", 212.0, 155.0),
            word("Thanks.", 50.0, 250.0),
        ];
        let found = tables(&words);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rows, [["Unit price", "Count"], ["Tea", "5"], ["Coffee", ""], ["Juice", "120"]]);
        assert!(tables(&words[..2]).is_empty() && tables(&[]).is_empty());
    }

    fn one_row(cells: &[&str]) -> Table {
        Table { rows: vec![cells.iter().map(|cell| cell.to_string()).collect()] }
    }

    #[test]
    fn text_for_a_spreadsheet() {
        let table = one_row(&["a,b", "say \"x\"", "two\nlines", ""]);
        assert_eq!(table.as_tabs(false), "a,b\t\"say \"\"x\"\"\"\t\"two\nlines\"\t");
        assert_eq!(table.as_csv(), "\"a,b\",\"say \"\"x\"\"\",\"two\nlines\",\"\"\r\n");
    }

    #[test]
    fn a_cell_of_a_file_is_no_formula() {
        let table = one_row(&["x;=1+1", "-5", "-5+1", "=HYPERLINK(\"a\")", "@a", "+4,50 €", " =1", "-"]);
        assert_eq!(table.as_csv(), "\"x;'=1+1\",\"-5\",\"'-5+1\",\"'=HYPERLINK(\"\"a\"\")\",\"'@a\",\"+4,50 €\",\"' =1\",\"'-\"\r\n");
        let hidden = one_row(&["a", "x;\"=1+1;y", "one\n=2+2", " \"=3"]).as_csv();
        assert!(!hidden.contains(";\"\"=") && hidden.contains(";'\"\"=1+1") && hidden.contains("\n'=2+2") && hidden.contains("' \"\"=3"), "{hidden}");
        assert_eq!(table.as_tabs(false), "x;=1+1\t-5\t'-5+1\t\"'=HYPERLINK(\"\"a\"\")\"\t'@a\t+4,50 €\t' =1\t'-");
        assert_eq!(one_row(&["=A1+1", "-5"]).as_tabs(true), "=A1+1\t-5");
    }
}
