//! Games Helios plays by itself, too fast for a model: it only says which. Each is played on a page Helios knows, in a browser
//! window of its own with an empty profile. So nothing of the user is in it, and their browser and keyboard stay free.
use crate::{
    Controller, Grant, Job, Leave, OwnWindow, Part, Shown, find_browser,
    window::{End, WindowTarget, site},
};
use helios_core::{Arbiter, ErrorCode, Json, Problem, StopSignal, StopToken};
use helios_platform::{App, Apps, Browsers, Cages, Input};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

pub struct Game {
    pub name: &'static str,
    /// Pages it can be played on, the best first, and how each is read.
    pages: &'static [(&'static str, &'static str)],
    /// Helios' own page for it, for when there is no internet or the others have changed: its file, and how it is read.
    own: (&'static str, &'static str),
}
/// A game may be lost by bad luck. Then another one begins.
const TRIES: usize = 6;
const LONGEST: Duration = Duration::from_secs(120);
const SIZE: Shown = Shown::Window { width: 760, height: 900 };

/// This page runs the code of the one who made the game: it keeps the board in the storage of the browser with every move, and
/// forgets it when the game is lost.
const GAMES: [Game; 1] = [Game {
    name: "2048",
    pages: &[(
        "https://2048game.com/",
        r#"{"merge_grid":{"read":{"stored":"gameState","path":"grid.cells.*.*.value"},"keys":["left","right","up","down"],"goal":2048}}"#,
    )],
    own: ("2048.html", r#"{"merge_grid":{"read":{"stored":"practice-2048","path":"columns.*.*.value"},"keys":["left","right","up","down"],"goal":2048}}"#),
}];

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

/// "Beat 2048", "can you win 2048 for me?". A question about it is none of that.
pub fn meant(request: &str) -> Option<&'static Game> {
    let request = request.to_lowercase();
    let words: Vec<_> = request.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let game = GAMES.iter().find(|game| words.contains(&game.name))?;
    let plays = words.iter().any(|word| matches!(*word, "beat" | "play" | "win" | "solve" | "finish" | "complete" | "master"));
    let asks = words.first().is_some_and(|word| matches!(*word, "what" | "how" | "why" | "who" | "when" | "where" | "is" | "did" | "does" | "should"));
    let is_long = words.len() > 12;
    let is_not = words.iter().any(|word| matches!(*word, "not" | "don" | "dont" | "stop"));
    (plays && !asks && !is_long && !is_not).then_some(game)
}

/// How it went.
#[derive(Debug, Clone, PartialEq)]
pub struct Played {
    pub highest: i64,
    pub moves: i64,
    /// From the moment the page was opened for the game that was won.
    pub took: Duration,
    pub games: usize,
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
    window: Mutex<Option<OwnWindow>>,
}

impl Arcade {
    pub fn new(cages: Arc<dyn Cages>, apps: Arc<dyn Apps>, browsers: Arc<dyn Browsers>, input: Arc<dyn Input>, run: PathBuf) -> Self {
        Self { cages, apps, browsers, input, run, pages: None, is_offline: false, window: Mutex::default() }
    }

    /// With them it can also play without the internet.
    pub fn with_pages(mut self, folder: PathBuf) -> Self {
        self.pages = Some(folder);
        self
    }

    /// Plays only on Helios' own pages.
    pub fn offline(mut self) -> Self {
        self.is_offline = true;
        self
    }

    pub fn close(&self) {
        self.window.lock().unwrap_or_else(PoisonError::into_inner).take();
    }

    pub fn play(&self, game: &Game, (signal, stop): (&StopSignal, StopToken), arbiter: &Arbiter) -> Result<Played, Problem> {
        let mut kept = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        kept.take(); // two of them would use the same folder
        let browser = find_browser(&*self.apps, &*self.browsers)?;
        let own = self.pages.iter().map(|folder| folder.join(game.own.0)).filter(|file| file.exists()).map(|file| (Page::Own(file), game.own.1));
        let pages = game.pages.iter().filter(|_| !self.is_offline).map(|(address, part)| (Page::Web(address), *part)).chain(own);
        let jobs: Vec<_> = pages.filter_map(|(page, part)| Some((page, Job::Part(Part::from_json(&Json::parse(part.as_bytes()).ok()?)?)))).collect();
        // Everything that can be ready before the page opens.
        if let Some((_, Job::Part(part))) = jobs.first() {
            part.prepare();
        }
        let window = kept.insert(OwnWindow::open(&*self.cages, &browser, &self.run, SIZE)?);
        // The user has asked for it, so it comes to the front.
        let _ = self.apps.activate(&App { pid: window.process(), id: browser.id.clone(), name: browser.id.0.clone() });
        let leave = Leave::new(signal, stop, arbiter, arbiter.epoch());
        let mut last = Problem::about(ErrorCode::ControllerStuck, game.name);
        for games in 1..=TRIES {
            for (page, job) in &jobs {
                let Job::Part(Part::MergeGrid { keys, .. }) = job else { continue };
                let mut grant = Grant::new(WindowTarget::Own { site: page.site() }).keys(keys);
                grant.time = LONGEST;
                let controller =
                    Controller::prepare(&*self.cages, &self.run, job).map_err(|why| Problem::about(ErrorCode::ControllerStuck, game.name).because(why))?;
                let opens = Instant::now();
                if let Err(problem) = page.open(window, &leave) {
                    if problem.code == ErrorCode::Stopped {
                        return Err(problem);
                    }
                    last = problem;
                    continue;
                }
                let outcome = controller.run(&mut *window, &grant, &leave, Some(self.input.clone()));
                let number = |answer: &Json, name: &str| answer.get(name).and_then(Json::as_int).unwrap_or_default();
                match &outcome.end {
                    End::Done(answer) if answer.get("result") == Some(&Json::text("reached")) => {
                        return Ok(Played { highest: number(answer, "highest"), moves: number(answer, "moves"), took: opens.elapsed(), games });
                    }
                    End::Stopped | End::Held(_) => return Err(Problem::new(ErrorCode::Stopped)),
                    End::Gone => return Err(Problem::new(ErrorCode::TargetGone)),
                    End::Done(_) => break, // lost: the first page again, with a new game
                    end => last = Problem::about(ErrorCode::ControllerStuck, game.name).because(format!("{end:?}")),
                }
            }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_it_is_to_play() {
        for wish in ["beat 2048", "Beat 2048!", "can you win 2048 for me?", "open a new tab and beat 2048", "play 2048"] {
            assert_eq!(meant(wish).map(|game| game.name), Some("2048"), "{wish}");
        }
        for wish in ["what is 2048?", "how do I beat 2048?", "is 2048 a power of two?", "2048 times 3", "don't play 2048", "play tetris", "beat 20480"] {
            assert!(meant(wish).is_none(), "{wish}");
        }
    }

    #[test]
    fn every_game_can_be_read() {
        for (page, part) in GAMES.iter().flat_map(|game| game.pages.iter().copied().chain([("https://own.page", game.own.1)])) {
            assert!(page.starts_with("https://") && Part::from_json(&Json::parse(part.as_bytes()).unwrap()).is_some(), "{page}");
        }
    }
}
