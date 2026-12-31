//! Games Helios plays by itself, too fast for a model: it only says which. Each is played on a page Helios knows, in a browser
//! window of its own with an empty profile. So nothing of the user is in it, and their browser and keyboard stay free.
use crate::{
    Controller, Gate, Grant, Job, Leave, OwnWindow, Part, Shown,
    blocks::{self, Eyes, Rules, Tally},
    find_browser,
    steer::{Body, Controls, Reins},
    window::{End, No, WindowTarget, site},
    world::{self, Coach, Stage},
};
use helios_core::{Arbiter, ErrorCode, Hold, Json, Problem, StopSignal, StopToken};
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
        /// What begins it once more after it was lost, in the same frame.
        again: (f64, f64),
        rules: Rules,
    },
    /// A world that is seen through somebody's eyes. A model says what to do there, and the body does it.
    World { page: &'static str, game: &'static str, controls: Controls, hint: &'static str },
}

/// A game may be lost by bad luck. Then another one begins.
const TRIES: usize = 6;
const LONGEST: Duration = Duration::from_secs(120);
/// Falling blocks go on until the user has seen enough.
const LONGEST_BLOCKS: Duration = Duration::from_secs(60 * 60);
const MERGE_SIZE: Shown = Shown::Large;
const BLOCKS_SIZE: Shown = Shown::Window { width: 1240, height: 960 };
const WORLD_SIZE: Shown = Shown::Window { width: 1100, height: 760 };
const FRAMES: u32 = 60;

const GAMES: [Game; 3] = [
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
            again: (0.478, 0.677),
            rules: Rules { turn: "up", left: "left", right: "right", drop: "space", down: "down", next: Some((13.2, 2.4, 16.8, 4.9)) },
        },
    },
    // The first Minecraft, free and without an account, from the people who make it.
    Game {
        name: "Minecraft",
        how: How::World {
            page: "https://classic.minecraft.net/",
            game: "#noa-canvas",
            controls: Controls {
                forward: "w",
                back: "s",
                left: "a",
                right: "d",
                jump: "space",
                things: &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
                around: 7854.0,
                hits_once: true,
                right_switches: true,
            },
            hint: "This is Minecraft Classic. The blocks in the bar at the lower edge are yours and never run out, so nothing has to be collected before you build: \
1 stone, 2 dirt, 3 wooden planks, 4 cobblestone, 5 sand, 6 gravel, 7 wood, 8 leaves, 9 a mushroom. Nothing can hurt you. \
Build on land and not in water: if you stand in water, go to land first.",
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
impl Wish {
    /// What the one who says what to do has to know.
    pub fn hint(&self) -> &'static str {
        if let How::World { hint, .. } = self.game.how { hint } else { "" }
    }
    /// Whether somebody has to say what to do in it.
    pub fn needs_coach(&self) -> bool {
        matches!(self.game.how, How::World { .. })
    }
}

/// "Beat 2048", "can you win 2048 for me?", "open a new tab and play Tetris". The game has to be what the user orders: a question about
/// it, or a letter in which it is mentioned, is none of that.
pub fn meant(request: &str) -> Option<Wish> {
    const POLITE: [&str; 22] = [
        "please", "can", "could", "would", "will", "you", "hey", "helios", "now", "then", "ok", "okay", "just", "so", "i", "want", "like", "to", "let", "s",
        "us", "me",
    ];
    let request = request.to_lowercase();
    let words = |text: &str| -> Vec<String> { text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect() };
    let all = words(&request);
    let game = GAMES.iter().find(|game| all.iter().any(|word| *word == game.name.to_lowercase()))?;
    let is_world = matches!(game.how, How::World { .. });
    let begins_it = |word: &str| {
        matches!(word, "beat" | "play" | "win" | "solve" | "finish" | "complete" | "master")
            || is_world && matches!(word, "build" | "dig" | "mine" | "walk" | "explore" | "go" | "find" | "break" | "climb" | "look")
    };
    // Every part of the sentence begins with an order, and all of them are about playing, or open the way to it.
    let parts = request.replace(" then ", ",").replace(" and ", ",");
    let orders: Vec<String> =
        parts.split([',', '.', '!', '?', ';', ':', '\n']).filter_map(|part| words(part).into_iter().find(|word| !POLITE.contains(&word.as_str()))).collect();
    let opens = |word: &str| matches!(word, "open" | "start" | "launch" | "make" | "new") || word == game.name.to_lowercase();
    let first = orders.iter().position(|word| begins_it(word))?;
    // What comes after the game has been named may be anything that is done in it: "and clear 40 lines".
    let is_plain = orders[..first].iter().all(|word| opens(word));
    let is_long = all.len() > if is_world { 40 } else { 14 };
    // "Build a Minecraft server" is no game, "play" always is.
    let is_in_it = !is_world || matches!(orders[first].as_str(), "play") || request.contains("in minecraft") || request.contains("open minecraft");
    let is_elsewhere = ["server", "video", "song", "music", "theme", "movie", "tutorial"].iter().any(|word| all.iter().any(|one| one == word));
    let rows = all.windows(2).find(|pair| matches!(pair[1].as_str(), "rows" | "row" | "lines" | "line")).and_then(|pair| pair[0].parse().ok());
    (is_plain && !is_long && is_in_it && !is_elsewhere).then_some(Wish { game, rows })
}

/// Whether it is a game in which rows are counted.
pub fn has_rows(wish: &Wish) -> bool {
    matches!(wish.game.how, How::Blocks { .. })
}

/// The games by their names, for whoever chooses one.
pub fn names() -> [&'static str; 3] {
    GAMES.each_ref().map(|game| game.name)
}
pub fn named(name: &str) -> Option<Wish> {
    GAMES.iter().find(|game| game.name.eq_ignore_ascii_case(name)).map(|game| Wish { game, rows: None })
}

/// Between the game and the user.
pub struct Talk<'a> {
    /// Hears now and then how it goes.
    pub tell: &'a dyn Fn(String),
    /// What the user has said about it since the last time.
    pub more: &'a dyn Fn() -> Vec<String>,
    /// The user wants something else as well, which has to wait for the end of this.
    pub waits: &'a dyn Fn() -> bool,
}

/// Whether these words are about how falling blocks are played.
pub fn is_about_blocks(words: &str) -> bool {
    let mut pace = Pace { rows: None, rest: Duration::from_secs(1), is_enough: false };
    let before = pace;
    pace.hear(words, 0);
    pace != before
}

/// How falling blocks are to be played, as the user has said it so far.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pace {
    rows: Option<u32>,
    /// Between two pieces.
    rest: Duration,
    is_enough: bool,
}
impl Pace {
    /// "Slower", "until 50 rows", "10 more rows", "that is enough". Anything else changes nothing. `cleared` rows are there already.
    fn hear(&mut self, words: &str, cleared: u32) {
        let words = words.to_lowercase();
        let all: Vec<_> = words.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        let has = |any: &[&str]| all.iter().any(|word| any.contains(word));
        if has(&["slower", "slow"]) {
            self.rest = (self.rest * 2).max(Duration::from_millis(400)).min(Duration::from_secs(3));
        } else if has(&["faster", "fast", "quicker", "quick", "speed"]) {
            self.rest = if self.rest > Duration::from_millis(400) { self.rest / 2 } else { Duration::ZERO };
        }
        let is_rows = |word: &str| matches!(word, "rows" | "row" | "lines" | "line");
        let number = all.iter().position(|word| word.parse::<u32>().is_ok()).filter(|at| all[*at + 1..].iter().take(2).any(|word| is_rows(word)));
        let is_more = number.is_some_and(|at| all[at + 1..].first() == Some(&"more") || at > 0 && matches!(all[at - 1], "another" | "more"));
        let rows = number.and_then(|at| all[at].parse::<u32>().ok()).map(|rows| if is_more { cleared.saturating_add(rows) } else { rows });
        self.rows = rows.or(self.rows);
        // "Stop after 50 rows" is no "stop".
        self.is_enough |= rows.is_none() && has(&["enough", "stop", "quit", "end"]);
    }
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
    /// What the one who gave the orders says about it.
    Explored {
        words: String,
        is_done: bool,
    },
}
impl Played {
    /// Whether what was wished has come out, as far as Helios can tell.
    pub fn is_done(&self) -> bool {
        !matches!(self, Played::Explored { is_done: false, .. })
    }
    /// For the user.
    pub fn words(&self) -> String {
        match self {
            Played::Merged { highest, moves, took, games } => {
                let again = if *games > 1 { format!(" It took {games} games.") } else { String::new() };
                format!("I reached {highest} in {:.1} seconds, with {moves} moves.{again}", took.as_secs_f64())
            }
            Played::Explored { words, .. } => words.clone(),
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

    /// What the game shows, the way models take it.
    pub fn jpeg(&self, picture: &Picture) -> Result<Vec<u8>, Problem> {
        let (_, feed) = self.eyes.as_ref().ok_or_else(|| Problem::new(ErrorCode::ControllerStuck).because("no eyes"))?;
        feed.jpeg(picture)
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

    /// Plays until it is won, or for as long as was wished. The coach is for games that
    /// need one.
    pub fn play(
        &self,
        wish: Wish,
        (signal, stop): (&StopSignal, StopToken),
        arbiter: &Arbiter,
        talk: &Talk,
        coach: Option<&mut dyn Coach>,
    ) -> Result<Played, Problem> {
        let mut kept = self.window();
        kept.take(); // two of them would use the same folder
        let size = match wish.game.how {
            How::Merge { .. } => MERGE_SIZE,
            How::Blocks { .. } => BLOCKS_SIZE,
            How::World { .. } => WORLD_SIZE,
        };
        let browser = find_browser(&*self.apps, &*self.browsers)?;
        if let How::Merge { pages, .. } = wish.game.how {
            // Everything that can be ready before the page opens.
            pages.iter().filter_map(|(_, part)| part_of(part)).for_each(|part| part.prepare());
        }
        let window = kept.insert(OwnWindow::open(&*self.cages, &browser, &self.run, size)?);
        // The user has asked for it, so it comes to the front.
        let app = App { pid: window.process(), id: browser.id.clone(), name: browser.id.0.clone() };
        if self.apps.activate(&app).is_err() {
            let _ = self.apps.activate(&app); // a program that has just begun is not always taken at the first time
        }
        match &wish.game.how {
            How::Merge { pages, own } => self.merge(wish.game.name, window, pages, own, (signal, stop, arbiter)),
            How::Blocks { page, start, again, rules } => self.stack(wish, window, &app, (page, *start, *again, rules), (signal, stop, arbiter), talk),
            How::World { page, game, controls, .. } => {
                let coach = coach.ok_or_else(|| Problem::about(ErrorCode::ControllerStuck, wish.game.name).because("nobody says what to do"))?;
                self.explore((window, &app), (page, game, controls), coach, (signal, stop, arbiter), talk.tell)
            }
        }
    }

    fn merge(&self, name: &str, window: &mut OwnWindow, pages: &[(&'static str, &str)], own: &(&str, &str), control: Control) -> Result<Played, Problem> {
        let own = self.pages.iter().map(|folder| folder.join(own.0)).filter(|file| file.exists()).map(|file| (Page::Own(file), own.1));
        let pages = pages.iter().filter(|_| !self.is_offline).map(|(address, part)| (Page::Web(address), *part)).chain(own);
        let jobs: Vec<_> = pages.filter_map(|(page, part)| Some((page, part_of(part)?))).collect();
        let stuck = |why: String| Problem::about(ErrorCode::ControllerStuck, name).because(why);
        let mut last = stuck("no page".into());
        let mut leave = now(control);
        for games in 1..=TRIES {
            let mut all = jobs.iter().peekable();
            while let Some((page, part)) = all.peek() {
                let Part::MergeGrid { keys, .. } = part else {
                    all.next();
                    continue;
                };
                let mut grant = Grant::new(WindowTarget::Own { site: page.site() }).keys(keys);
                grant.time = LONGEST;
                let controller = Controller::prepare(&*self.cages, &self.run, &Job::Part(part.clone())).map_err(stuck)?;
                let opens = Instant::now();
                if let Err(problem) = page.open(window, &leave) {
                    if problem.code == ErrorCode::Stopped {
                        leave = after_break(control)?;
                        continue; // the same page once more
                    }
                    last = problem;
                    all.next();
                    continue;
                }
                let outcome = controller.run(&mut *window, &grant, &leave, Some(self.input.clone()));
                let number = |answer: &Json, name: &str| answer.get(name).and_then(Json::as_int).unwrap_or_default();
                match &outcome.end {
                    End::Done(answer) if answer.get("result") == Some(&Json::text("reached")) => {
                        return Ok(Played::Merged { highest: number(answer, "highest"), moves: number(answer, "moves"), took: opens.elapsed(), games });
                    }
                    // It takes two seconds, so it begins anew.
                    End::Stopped | End::Held(_) => {
                        leave = after_break(control)?;
                        continue;
                    }
                    End::Gone => return Err(Problem::new(ErrorCode::TargetGone)),
                    End::Done(_) => break, // lost: the first page again, with a new game
                    end => last = stuck(format!("{end:?}")),
                }
                all.next();
            }
        }
        Err(last)
    }

    /// Begins to look at its window. Ends with what is returned.
    fn watch(&self, app: &App, leave: &Leave) -> Result<Watching<'_>, Problem> {
        let (reader, feed) = self.eyes.as_ref().ok_or_else(|| Problem::new(ErrorCode::ControllerStuck).because("no eyes"))?;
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
                Ok(()) => return Ok(Watching(&**feed)),
                Err(problem) if problem.code != ErrorCode::TargetGone || appears.elapsed() > Duration::from_secs(8) => return Err(problem),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// Every hold only interrupts it: the world waits, and so does Helios. Only a stop ends it.
    fn explore(
        &self,
        (window, app): (&mut OwnWindow, &App),
        (page, game, controls): (&'static str, &str, &Controls),
        coach: &mut dyn Coach,
        (signal, stop, arbiter): (&StopSignal, StopToken, &Arbiter),
        tell: &dyn Fn(String),
    ) -> Result<Played, Problem> {
        let stuck = |why: String| Problem::about(ErrorCode::ControllerStuck, "Minecraft").because(why);
        let home = WindowTarget::Own { site: site(page) };
        let mut leave = Leave::new(signal, stop, arbiter, arbiter.epoch());
        window.lend_pointer(&leave).map_err(|no| stuck(format!("{no:?}")))?;
        window.go(page, &leave)?;
        let (mut pixels, reins) = (None, Reins::default());
        loop {
            let hands = self.input.user_events();
            let goes_on = || {
                let now = self.input.user_events();
                let is_free = (now.keys, now.buttons, now.wheel) == (hands.keys, hands.buttons, hands.wheel);
                if !is_free {
                    arbiter.hold(Hold::User);
                }
                is_free
            };
            let played = (|| {
                let eyes = self.watch(app, &leave).map_err(|problem| match problem.code {
                    ErrorCode::Stopped => No::End(End::Stopped),
                    _ => No::Say(format!("{:?} {}", problem.code, problem.detail)),
                })?;
                let size = self.enter(window, &eyes, (game, controls.around), &mut pixels, &leave)?;
                #[cfg(debug_assertions)]
                window.truth(COUNTS, &leave);
                let stage = Stage { eyes: &eyes, controls, size, home: &home, pixels: pixels.unwrap_or(controls.around / 360.0), reins: &reins };
                world::explore(window, &stage, coach, &leave, &goes_on)
            })();
            #[cfg(debug_assertions)]
            eprintln!("WORLD {:?}", window.truth(COUNTED, &leave));
            // Without its pointer the game opens a menu. In a break it keeps it: it is only lent, and that of the user is free.
            if !matches!(played, Err(No::End(End::Held(_)))) {
                let _ = window.let_pointer_go(&leave);
            }
            match played {
                Ok((words, is_done)) => return Ok(Played::Explored { words, is_done }),
                Err(No::End(End::Stopped)) => return Err(Problem::new(ErrorCode::Stopped)),
                Err(No::End(End::Held(hold))) => {
                    if hold != Hold::Voice {
                        tell("I have stopped moving. Press Continue, and I go on.".into());
                    }
                    leave = after_break((signal, stop, arbiter))?;
                }
                Err(No::End(End::Gone)) => return Err(Problem::new(ErrorCode::TargetGone)),
                Err(no) => return Err(stuck(format!("{no:?}"))),
            }
        }
    }

    /// Goes into the world: presses on the game until the view follows the mouse. Returns the size of the game.
    fn enter(&self, window: &mut OwnWindow, eyes: &dyn Eyes, (game, around): (&str, f64), pixels: &mut Option<f64>, leave: &Leave) -> Result<(f64, f64), No> {
        let start = Instant::now();
        loop {
            leave.check()?;
            if start.elapsed() > Duration::from_secs(60) {
                return Err(No::Say("the game does not begin".into()));
            }
            let Some((left, top, width, height)) = window.place_of(game, leave) else {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            if pixels.is_some() {
                return Ok((width, height)); // it is in the world since before the break
            }
            window.tap(left + width / 2.0, top + height / 2.0, leave)?;
            std::thread::sleep(Duration::from_millis(700));
            #[cfg(debug_assertions)]
            keep_picture(eyes, start.elapsed().as_millis() as usize);
            if pixels.is_none() {
                *pixels = world::pixels_for_a_degree(window, eyes, around, leave)?;
            }
            if pixels.is_some() {
                return Ok((width, height));
            }
        }
    }

    fn stack(
        &self,
        wish: Wish,
        window: &mut OwnWindow,
        app: &App,
        (page, start, again, rules): (&'static str, (&str, f64, f64), (f64, f64), &Rules),
        (signal, stop, arbiter): (&StopSignal, StopToken, &Arbiter),
        talk: &Talk,
    ) -> Result<Played, Problem> {
        let stuck = |why: String| Problem::about(ErrorCode::ControllerStuck, wish.game.name).because(why);
        let ended = |no: No| match no {
            No::End(End::Stopped | End::Held(_)) => Problem::new(ErrorCode::Stopped),
            No::End(End::Gone) => Problem::new(ErrorCode::TargetGone),
            no => stuck(format!("{no:?}")),
        };
        let mut leave = Leave::new(signal, stop, arbiter, arbiter.epoch());
        window.go(page, &leave)?;
        let eyes = self.watch(app, &leave)?;
        let mut grant = Grant::new(WindowTarget::Own { site: site(page) }).keys(&rules.keys());
        (grant.time, grant.actions, grant.is_known_game) = (LONGEST_BLOCKS, u32::MAX, true);
        let (begins, mut told, mut before) = (Instant::now(), 0, Tally::default());
        let mut pace = Pace { rows: wish.rows, rest: Duration::ZERO, is_enough: false };
        'games: for number in 1..=TRIES {
            let well = loop {
                // A lost game has another button for the next one.
                let start = if number > 1 { (start.0, again.0, again.1) } else { start };
                match blocks::begin(&eyes, window, start, &leave, Duration::from_secs(40)) {
                    Err(No::End(End::Held(_))) => leave = after_break((signal, stop, arbiter))?,
                    begun => break begun.map_err(ended)?,
                }
            };
            // One game, with as many breaks as the user wants.
            let tally = loop {
                match window.keep_keyboard_in(start.0, &leave) {
                    // A pause that comes just now is found by the game itself, right below.
                    Ok(()) | Err(No::End(End::Held(_))) => {}
                    Err(no) => return Err(ended(no)),
                }
                let mut latest = Tally::default();
                let mut goes_on = |tally: &Tally| {
                    latest = *tally;
                    let rows = before.rows + tally.rows;
                    (talk.more)().iter().for_each(|words| pace.hear(words, rows));
                    // Without an end of its own it makes room for what the user wants next.
                    pace.is_enough |= pace.rows.is_none() && (talk.waits)();
                    if rows >= told + 10 {
                        told = rows;
                        (talk.tell)(format!("{rows} rows so far."));
                    }
                    (!pace.is_enough && pace.rows.is_none_or(|wanted| rows < wanted)).then_some(pace.rest)
                };
                let mut gate = Gate::new(&mut *window, &grant, &leave, Some(self.input.clone()));
                match blocks::play(&eyes, &well, &mut gate, rules, &mut goes_on) {
                    Ok(tally) => break tally,
                    Err(No::End(End::TimeUp)) => {
                        before = before.and(latest);
                        break 'games;
                    }
                    Err(No::End(End::Held(hold))) => {
                        before = before.and(latest);
                        // The game waits as well, or everything would fall while nobody plays.
                        press_escape(window, &leave.for_letting_go()).map_err(ended)?;
                        window.let_keyboard_go(&leave);
                        if hold != Hold::Voice {
                            (talk.tell)("The game is paused. Tell me something, or press Continue.".into());
                        }
                        leave = after_break((signal, stop, arbiter))?;
                        (talk.more)().iter().for_each(|words| pace.hear(words, before.rows));
                        if pace.is_enough || pace.rows.is_none() && (talk.waits)() {
                            break 'games;
                        }
                        press_escape(window, &leave.for_letting_go()).map_err(ended)?;
                        (talk.tell)("I go on playing.".into());
                        // It counts down first.
                        let since = Instant::now();
                        while since.elapsed() < Duration::from_secs(8)
                            && !eyes.newest(Instant::now()).is_ok_and(|picture| well.look(&picture).piece().is_some())
                        {
                            signal.check(stop)?; // a new break waits until there is something to pause
                            std::thread::sleep(Duration::from_millis(30));
                        }
                    }
                    Err(no) => return Err(ended(no)),
                }
            };
            window.let_keyboard_go(&leave);
            before = before.and(tally);
            #[cfg(debug_assertions)]
            if tally.is_lost {
                keep_picture(&eyes, number);
            }
            // One that ended before it had really begun was no game. One that was lost on the way to so many rows begins anew.
            let is_enough = !tally.is_lost || pace.rows.is_none() && tally.pieces > 20;
            if is_enough || number == TRIES {
                break;
            }
        }
        Ok(Played::Stacked { tally: before, took: begins.elapsed() })
    }
}

/// The stop, and who may hold.
type Control<'a> = (&'a StopSignal, StopToken, &'a Arbiter);
fn now((signal, stop, arbiter): Control) -> Leave {
    Leave::new(signal, stop, arbiter, arbiter.epoch())
}
/// Waits until nothing holds Helios any more. It holds nothing itself: whoever did may have let go long ago, and nobody would let go
/// of a second one. Only a stop ends it for good.
fn after_break(control: Control) -> Result<Leave, Problem> {
    let (signal, stop, arbiter) = control;
    signal.check(stop)?;
    arbiter.wait_until_clear()?;
    signal.check(stop)?;
    Ok(now(control))
}

/// Pauses the game, and lets it go on.
fn press_escape(window: &mut OwnWindow, leave: &Leave) -> Result<(), No> {
    Body::key(window, "esc", true, leave)?;
    Body::key(window, "esc", false, leave)
}

/// Counts the blocks that are broken and placed, for tests.
#[cfg(debug_assertions)]
const COUNTS: &str = "(() => { if (window.__was) return; const at = () => [...noa.entities.getPosition(noa.playerEntity)].map(Math.floor); const from = at(); \
const was = window.__was = { broken: [], placed: [], from, at }; const set = noa.setBlock.bind(noa); \
noa.setBlock = (id, x, y, z) => { const spot = y === undefined ? [...x] : [x, y, z]; (id ? was.placed : was.broken).push([id || noa.getBlock(...spot), ...spot]); return set(id, x, y, z) }; const add = noa.addBlock.bind(noa); \
noa.addBlock = (id, ...spot) => { const done = add(id, ...spot); const cell = spot[0].length ? [...spot[0]] : spot.slice(0, 3); if (noa.getBlock(...cell) === id) was.placed.push([id, ...cell]); return done } })()";
#[cfg(debug_assertions)]
const COUNTED: &str =
    "JSON.stringify([window.__was.from, window.__was.at(), 'broken', window.__was.broken.slice(-40), 'placed', window.__was.placed.slice(-120)])";

/// What was on the screen when a game was lost, for tests.
#[cfg(debug_assertions)]
fn keep_picture(eyes: &dyn Eyes, number: usize) {
    let Some(folder) = std::env::var_os("HELIOS_KEEP_TURNS").map(PathBuf::from) else { return };
    let Ok(picture) = eyes.newest(Instant::now()) else { return };
    let mut file = format!("P6\n{} {}\n255\n", picture.width, picture.height).into_bytes();
    file.extend(picture.rgba.as_chunks::<4>().0.iter().flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]));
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
    fn hears_how_it_is_to_be_played() {
        let mut pace = Pace { rows: None, rest: Duration::ZERO, is_enough: false };
        let mut after = |words: &str| {
            pace.hear(words, 30);
            (pace.rows, pace.rest.as_millis(), pace.is_enough)
        };
        assert_eq!(after("a bit slower please"), (None, 400, false));
        assert_eq!(after("slower"), (None, 800, false));
        assert_eq!(after("play faster and stop after 50 rows").0, Some(50));
        assert_eq!(after("nice").0, Some(50));
        assert_eq!(after("10 more rows").0, Some(40), "more than the 30 there are");
        assert_eq!(after("another 5 lines").0, Some(35));
        assert!(is_about_blocks("a bit slower") && is_about_blocks("enough") && !is_about_blocks("then open Mail") && !is_about_blocks("text Anna I'm late"));
        assert!(after("that's enough").2);
    }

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
        for wish in [
            "Write Anna that I will play Tetris later",
            "Email Bob I can't play Tetris tonight",
            "Find me a video about how to play Tetris",
            "find a video of somebody who plays minecraft and play it",
            "build a minecraft server",
            "remind me to play tetris",
            "open my notes and play tetris music",
        ] {
            assert!(meant(wish).is_none(), "{wish}");
        }
        for wish in [
            "play Minecraft: find a tree and break its trunk",
            "dig a hole in minecraft, 5 blocks deep",
            "open minecraft and build a tower",
            "I want you to play minecraft",
        ] {
            assert_eq!(meant(wish).map(|wish| wish.game.name), Some("Minecraft"), "{wish}");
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
                How::World { page, controls, .. } => assert!(page.starts_with("https://") && controls.things.len() == 9),
            }
        }
    }
}
