//! Games Helios plays by itself, too fast for a model: it only says which. Each is played on a page Helios knows, in a browser
//! window of its own with an empty profile. So nothing of the user is in it, and their browser and keyboard stay free.
use crate::{
    Controller, Gate, Grant, Job, Leave, OwnWindow, Part, Shown,
    blocks::{self, Eyes, Rules, Tally},
    find_browser,
    window::{End, No, WindowTarget, site},
};
use helios_core::{Arbiter, ErrorCode, Json, Problem, StopSignal, StopToken};
use helios_platform::{App, Apps, Browsers, Cages, Feed, Input, Limits, Picture, ScreenReader};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

pub struct Game {
    pub name: &'static str,
    how: How,
}
enum How {
    /// Numbers that are pushed together. The board is read from what the page keeps.
    Merge {
        /// Pages it can be played on, the best first, and how each is read.
        pages: &'static [(&'static str, &'static str)],
        /// Helios' own page for it, for when there is no internet or the others have changed: its file, and how it is read.
        own: (&'static str, &'static str),
    },
    /// Falling blocks. Nothing is read: it is played by looking at it.
    Blocks {
        page: &'static str,
        /// The part of the page the game is in, and where in it lies what begins it.
        start: (&'static str, f64, f64),
        rules: Rules,
    },
}

/// A game may be lost by bad luck. Then another one begins.
const TRIES: usize = 6;
const LONGEST: Duration = Duration::from_secs(120);
/// Falling blocks go on until the user has seen enough.
const LONGEST_BLOCKS: Duration = Duration::from_secs(60 * 60);
const MERGE_SIZE: Shown = Shown::Window { width: 760, height: 900 };
const BLOCKS_SIZE: Shown = Shown::Window { width: 1240, height: 960 };
const FRAMES: u32 = 60;

const GAMES: [Game; 2] = [
    // This page runs the code of the one who made the game: it keeps the board in the storage of the browser with every move, and
    // forgets it when the game is lost.
    Game {
        name: "2048",
        how: How::Merge {
            pages: &[(
                "https://2048game.com/",
                r#"{"merge_grid":{"read":{"stored":"gameState","path":"grid.cells.*.*.value"},"keys":["left","right","up","down"],"goal":2048}}"#,
            )],
            own: (
                "2048.html",
                r#"{"merge_grid":{"read":{"stored":"practice-2048","path":"columns.*.*.value"},"keys":["left","right","up","down"],"goal":2048}}"#,
            ),
        },
    },
    Game {
        name: "Tetris",
        how: How::Blocks {
            page: "https://play.tetris.com/",
            start: ("#tetris-game-iframe", 0.5, 0.39),
            rules: Rules { turn: "up", left: "left", right: "right", drop: "space", down: "down", next: Some((13.2, 2.4, 16.8, 4.9)) },
        },
    },
];

/// A game somebody wants to be played.
#[derive(Clone, Copy)]
pub struct Wish {
    pub game: &'static Game,
    /// Rows to clear, if that was said. Otherwise falling blocks go on until they are stopped.
    pub rows: Option<u32>,
}

/// "Beat 2048", "can you win 2048 for me?". A question about it is none of that.
pub fn meant(request: &str) -> Option<Wish> {
    let request = request.to_lowercase();
    let words: Vec<_> = request.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let game = GAMES.iter().find(|game| words.contains(&game.name.to_lowercase().as_str()))?;
    let plays = words.iter().any(|word| matches!(*word, "beat" | "play" | "win" | "solve" | "finish" | "complete" | "master"));
    let asks = words.first().is_some_and(|word| matches!(*word, "what" | "how" | "why" | "who" | "when" | "where" | "is" | "did" | "does" | "should"));
    let is_long = words.len() > 14;
    let is_not = words.iter().any(|word| matches!(*word, "not" | "don" | "dont" | "stop" | "pause"));
    let rows = words.windows(2).find(|pair| matches!(pair[1], "rows" | "row" | "lines" | "line")).and_then(|pair| pair[0].parse().ok());
    (plays && !asks && !is_long && !is_not).then_some(Wish { game, rows })
}

/// How it went.
#[derive(Debug, Clone, PartialEq)]
pub enum Played {
    /// `took` is from the moment the page was opened for the game that was won.
    Merged {
        highest: i64,
        moves: i64,
        took: Duration,
        games: usize,
    },
    Stacked {
        tally: Tally,
        took: Duration,
    },
}
impl Played {
    /// For the user.
    pub fn words(&self) -> String {
        match self {
            Played::Merged { highest, moves, took, games } => {
                let again = if *games > 1 { format!(" It took {games} games.") } else { String::new() };
                format!("I reached {highest} in {:.1} seconds, with {moves} moves.{again}", took.as_secs_f64())
            }
            Played::Stacked { tally, took } => {
                let end = if tally.is_lost { " Then the game was over." } else { "" };
                format!("I cleared {} rows with {} pieces in {:.0} seconds.{end}", tally.rows, tally.pieces, took.as_secs_f64())
            }
        }
    }
}

/// What it takes to play, and the window of the last game, which stays until the next one or until Helios ends.
pub struct Arcade {
    cages: Arc<dyn Cages>,
    apps: Arc<dyn Apps>,
    browsers: Arc<dyn Browsers>,
    input: Arc<dyn Input>,
    run: PathBuf,
    /// Where Helios' own pages lie.
    pages: Option<PathBuf>,
    is_offline: bool,
    /// For games that can only be looked at.
    eyes: Option<(Arc<dyn ScreenReader>, Arc<dyn Feed>)>,
    window: Mutex<Option<OwnWindow>>,
}

struct Watching<'a>(&'a dyn Feed);
impl Eyes for Watching<'_> {
    fn newest(&self, since: Instant) -> Result<Picture, Problem> {
        self.0.newest(since)
    }
}
impl Drop for Watching<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

impl Arcade {
    pub fn new(cages: Arc<dyn Cages>, apps: Arc<dyn Apps>, browsers: Arc<dyn Browsers>, input: Arc<dyn Input>, run: PathBuf) -> Self {
        Self { cages, apps, browsers, input, run, pages: None, is_offline: false, eyes: None, window: Mutex::default() }
    }

    /// With them it can also play without the internet.
    pub fn with_pages(mut self, folder: PathBuf) -> Self {
        self.pages = Some(folder);
        self
    }

    /// With them it plays what can only be seen. The feed is its own: it ends with the game.
    pub fn with_eyes(mut self, reader: Arc<dyn ScreenReader>, feed: Arc<dyn Feed>) -> Self {
        self.eyes = Some((reader, feed));
        self
    }

    /// Plays only on Helios' own pages.
    pub fn offline(mut self) -> Self {
        self.is_offline = true;
        self
    }

    fn window(&self) -> MutexGuard<'_, Option<OwnWindow>> {
        self.window.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn close(&self) {
        self.window().take();
    }

    /// Plays until it is won, or for as long as was wished. `tell` hears now and then how it goes.
    pub fn play(&self, wish: Wish, (signal, stop): (&StopSignal, StopToken), arbiter: &Arbiter, tell: &dyn Fn(String)) -> Result<Played, Problem> {
        let mut kept = self.window();
        kept.take(); // two of them would use the same folder
        let size = if let How::Merge { .. } = wish.game.how { MERGE_SIZE } else { BLOCKS_SIZE };
        let browser = find_browser(&*self.apps, &*self.browsers)?;
        if let How::Merge { pages, .. } = wish.game.how {
            // Everything that can be ready before the page opens.
            pages.iter().filter_map(|(_, part)| part_of(part)).for_each(|part| part.prepare());
        }
        let window = kept.insert(OwnWindow::open(&*self.cages, &browser, &self.run, size)?);
        // The user has asked for it, so it comes to the front.
        let app = App { pid: window.process(), id: browser.id.clone(), name: browser.id.0.clone() };
        let _ = self.apps.activate(&app);
        let leave = Leave::new(signal, stop, arbiter, arbiter.epoch());
        match &wish.game.how {
            How::Merge { pages, own } => self.merge(wish.game.name, window, pages, own, &leave),
            How::Blocks { page, start, rules } => self.stack(wish, window, &app, (page, *start, rules), &leave, tell),
        }
    }

    fn merge(&self, name: &str, window: &mut OwnWindow, pages: &[(&'static str, &str)], own: &(&str, &str), leave: &Leave) -> Result<Played, Problem> {
        let own = self.pages.iter().map(|folder| folder.join(own.0)).filter(|file| file.exists()).map(|file| (Page::Own(file), own.1));
        let pages = pages.iter().filter(|_| !self.is_offline).map(|(address, part)| (Page::Web(address), *part)).chain(own);
        let jobs: Vec<_> = pages.filter_map(|(page, part)| Some((page, part_of(part)?))).collect();
        let stuck = |why: String| Problem::about(ErrorCode::ControllerStuck, name).because(why);
        let mut last = stuck("no page".into());
        for games in 1..=TRIES {
            for (page, part) in &jobs {
                let Part::MergeGrid { keys, .. } = part else { continue };
                let mut grant = Grant::new(WindowTarget::Own { site: page.site() }).keys(keys);
                grant.time = LONGEST;
                let controller = Controller::prepare(&*self.cages, &self.run, &Job::Part(part.clone())).map_err(stuck)?;
                let opens = Instant::now();
                if let Err(problem) = page.open(window, leave) {
                    if problem.code == ErrorCode::Stopped {
                        return Err(problem);
                    }
                    last = problem;
                    continue;
                }
                let outcome = controller.run(&mut *window, &grant, leave, Some(self.input.clone()));
                let number = |answer: &Json, name: &str| answer.get(name).and_then(Json::as_int).unwrap_or_default();
                match &outcome.end {
                    End::Done(answer) if answer.get("result") == Some(&Json::text("reached")) => {
                        return Ok(Played::Merged { highest: number(answer, "highest"), moves: number(answer, "moves"), took: opens.elapsed(), games });
                    }
                    End::Stopped | End::Held(_) => return Err(Problem::new(ErrorCode::Stopped)),
                    End::Gone => return Err(Problem::new(ErrorCode::TargetGone)),
                    End::Done(_) => break, // lost: the first page again, with a new game
                    end => last = stuck(format!("{end:?}")),
                }
            }
        }
        Err(last)
    }

    fn stack(
        &self,
        wish: Wish,
        window: &mut OwnWindow,
        app: &App,
        (page, start, rules): (&'static str, (&str, f64, f64), &Rules),
        leave: &Leave,
        tell: &dyn Fn(String),
    ) -> Result<Played, Problem> {
        let stuck = |why: String| Problem::about(ErrorCode::ControllerStuck, wish.game.name).because(why);
        let (reader, feed) = self.eyes.as_ref().ok_or_else(|| stuck("no eyes".into()))?;
        window.go(page, leave)?;
        // Only the frame of the window is asked for.
        let limits = Limits { visited: 30, listed: 5, depth: 3, children: 20, total: Duration::from_millis(500) };
        let appears = Instant::now();
        loop {
            leave.check().map_err(|_| Problem::new(ErrorCode::Stopped))?;
            // Its title changes while the page comes, and then it is another window for a moment.
            let watched = match reader.read(app, limits).map(|tree| tree.window) {
                Ok(Some(frame)) => feed.watch_fast(app, &frame, FRAMES),
                Ok(None) => Err(Problem::new(ErrorCode::TargetGone).because("no window")),
                Err(problem) => Err(problem),
            };
            match watched {
                Ok(()) => break,
                Err(problem) if problem.code != ErrorCode::TargetGone || appears.elapsed() > Duration::from_secs(8) => return Err(problem),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        let eyes = Watching(&**feed);
        let ended = |no: No| match no {
            No::End(End::Stopped | End::Held(_)) => Problem::new(ErrorCode::Stopped),
            No::End(End::Gone) => Problem::new(ErrorCode::TargetGone),
            no => stuck(format!("{no:?}")),
        };
        let mut grant = Grant::new(WindowTarget::Own { site: site(page) }).keys(&rules.keys());
        (grant.time, grant.actions, grant.is_known_game) = (LONGEST_BLOCKS, u32::MAX, true);
        let (begins, mut told, mut before) = (Instant::now(), 0, Tally::default());
        for number in 1..=TRIES {
            let well = blocks::begin(&eyes, window, start, leave, Duration::from_secs(40)).map_err(ended)?;
            let mut goes_on = |tally: &Tally| {
                let rows = before.rows + tally.rows;
                if rows >= told + 10 {
                    told = rows;
                    tell(format!("{rows} rows so far."));
                }
                wish.rows.is_none_or(|wanted| rows < wanted)
            };
            let mut gate = Gate::new(&mut *window, &grant, leave, Some(self.input.clone()));
            let tally = blocks::play(&eyes, &well, &mut gate, rules, &mut goes_on).map_err(ended)?;
            before = before.and(tally);
            #[cfg(debug_assertions)]
            if tally.is_lost {
                keep_picture(&eyes, number);
            }
            // One that ended before it had really begun was no game. One that was lost on the way to so many rows begins anew.
            let is_enough = !tally.is_lost || wish.rows.is_none() && tally.pieces > 20;
            if is_enough || number == TRIES {
                break;
            }
        }
        let tally = before;
        Ok(Played::Stacked { tally, took: begins.elapsed() })
    }
}

/// What was on the screen when a game was lost, for tests.
#[cfg(debug_assertions)]
fn keep_picture(eyes: &dyn Eyes, number: usize) {
    let Some(folder) = std::env::var_os("HELIOS_KEEP_TURNS").map(PathBuf::from) else { return };
    let Ok(picture) = eyes.newest(Instant::now()) else { return };
    let mut file = format!("P6\n{} {}\n255\n", picture.width, picture.height).into_bytes();
    file.extend(picture.rgba.chunks_exact(4).flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]));
    let _ = std::fs::write(folder.join(format!("lost-{number}.ppm")), file);
}

fn part_of(text: &str) -> Option<Part> {
    Part::from_json(&Json::parse(text.as_bytes()).ok()?)
}

enum Page {
    Web(&'static str),
    Own(PathBuf),
}
impl Page {
    fn site(&self) -> String {
        match self {
            Page::Web(address) => site(address),
            Page::Own(file) => OwnWindow::site_of_file(file),
        }
    }
    fn open(&self, window: &mut OwnWindow, leave: &Leave) -> Result<(), Problem> {
        match self {
            Page::Web(address) => window.go(address, leave),
            Page::Own(file) => window.go_to_file(file, leave),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_it_is_to_play() {
        for (wish, name, rows) in [
            ("beat 2048", "2048", None),
            ("can you win 2048 for me?", "2048", None),
            ("open a new tab and beat 2048", "2048", None),
            ("Open a new tab and play Tetris.", "Tetris", None),
            ("play tetris and clear 40 lines", "Tetris", Some(40)),
        ] {
            assert_eq!(meant(wish).map(|wish| (wish.game.name, wish.rows)), Some((name, rows)), "{wish}");
        }
        for wish in ["what is 2048?", "how do I beat 2048?", "is 2048 a power of two?", "2048 times 3", "don't play 2048", "stop playing tetris", "beat 20480"]
        {
            assert!(meant(wish).is_none(), "{wish}");
        }
    }

    #[test]
    fn every_game_can_be_played() {
        for game in &GAMES {
            match &game.how {
                How::Merge { pages, own } => assert!(pages.iter().chain([own]).all(|(_, part)| part_of(part).is_some())),
                How::Blocks { page, rules, .. } => assert!(page.starts_with("https://") && rules.keys().len() == 5),
            }
        }
    }
}
