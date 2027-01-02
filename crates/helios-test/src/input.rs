//! A mouse and a keyboard that only write down what happens.
use helios_core::{Point, Result};
use helios_platform::{Held, Input, UserEvents};
use std::sync::{Mutex, MutexGuard};

const KEYS: [&str; 39] = [
    "cmd",
    "shift",
    "opt",
    "ctrl",
    "return",
    "s",
    "down",
    "tab",
    "delete",
    "a",
    "t",
    "b",
    "w",
    "e",
    "d",
    "f",
    "g",
    "y",
    "h",
    "u",
    "j",
    "k",
    "o",
    "l",
    "p",
    "x",
    "z",
    "r",
    "left",
    "right",
    "up",
    "equal",
    "minus",
    "0",
    "home",
    "end",
    "pageup",
    "pagedown",
    "backslash",
];

#[derive(Default)]
struct State {
    pointer: Point,
    log: Vec<String>,
    held: Vec<Held>,
    count: usize,
    push_away: Option<usize>,
    user: UserEvents,
    /// From this event on the user pulls the pointer this far after every step, for so many steps.
    pull: Option<(usize, usize, f64)>,
    then: Option<(usize, Box<dyn FnOnce() + Send>)>,
    on_click: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    lands: Option<std::sync::Arc<dyn Fn(Point) + Send + Sync>>,
    on_drag: Option<std::sync::Arc<Drags>>,
    on_line: Option<std::sync::Arc<Lines>>,
    /// Where the left button went down, as long as it is.
    taken: Option<Point>,
}

/// Of a drag: where it began, where the pointer is, and whether it has just let go.
type Drags = dyn Fn(Point, Point, bool) + Send + Sync;
/// Each line of the log.
type Lines = dyn Fn(&str) + Send + Sync;

#[derive(Default)]
pub struct FakeInput(Mutex<State>);

impl FakeInput {
    pub fn at(pointer: Point) -> Self {
        Self(Mutex::new(State { pointer, ..State::default() }))
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    /// What has happened since the last look.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.state().log)
    }
    /// The same, and it stays.
    pub fn peek(&self) -> Vec<String> {
        self.state().log.clone()
    }
    pub fn held(&self) -> Vec<Held> {
        self.state().held.clone()
    }
    /// After this many events the user moves the mouse somewhere else.
    pub fn push_away_after(&self, events: usize) {
        self.state().push_away = Some(events);
    }
    /// From this event on, for so many events, the user's hand pulls the mouse down by so much after each of them.
    pub fn pulls(&self, from: usize, events: usize, by: f64) {
        self.state().pull = Some((from, events, by));
    }
    /// The user's own hand did this much more.
    pub fn user_does(&self, more: UserEvents) {
        let user = &mut self.state().user;
        *user =
            UserEvents { keys: user.keys + more.keys, buttons: user.buttons + more.buttons, wheel: user.wheel + more.wheel, moves: user.moves + more.moves };
    }
    /// Runs this right after so many events, still inside the last one.
    pub fn then_after(&self, events: usize, run: impl FnOnce() + Send + 'static) {
        self.state().then = Some((events, Box::new(run)));
    }

    /// Runs whenever the left button goes down.
    pub fn on_click(&self, run: impl Fn() + Send + Sync + 'static) {
        self.state().on_click = Some(std::sync::Arc::new(run));
    }

    /// What a click does to the screen: whatever lies there is pressed, as on a real one. `on_click` comes in its place.
    pub fn lands_on(&self, run: impl Fn(Point) + Send + Sync + 'static) {
        self.state().lands = Some(std::sync::Arc::new(run));
    }

    /// Runs with every movement while the left button is held, and once more when it is let go.
    pub fn on_drag(&self, run: impl Fn(Point, Point, bool) + Send + Sync + 'static) {
        self.state().on_drag = Some(std::sync::Arc::new(run));
    }

    /// Runs with every line of the log, right after it was written: `text a`, `cmd down`.
    pub fn on_line(&self, run: impl Fn(&str) + Send + Sync + 'static) {
        self.state().on_line = Some(std::sync::Arc::new(run));
    }

    fn dragged(&self, from: Option<Point>, is_released: bool) {
        let (run, now) = {
            let state = self.state();
            (state.on_drag.clone(), state.pointer)
        };
        if let Some((run, from)) = run.zip(from) {
            run(from, now, is_released);
        }
    }

    fn note(&self, line: String, change: impl FnOnce(&mut State)) -> Result<()> {
        let mut state = self.state();
        change(&mut state);
        state.log.push(line.clone());
        state.count += 1;
        if state.push_away == Some(state.count) {
            state.pointer = Point { x: 999.0, y: 999.0 };
        }
        let count = state.count;
        if let Some((_, _, by)) = state.pull.filter(|(from, events, _)| (*from..from + events).contains(&count)) {
            state.pointer.y += by;
            state.user.moves += 2;
        }
        let then = state.then.take_if(|(events, _)| *events == count);
        let on_line = state.on_line.clone();
        drop(state);
        if let Some(run) = on_line {
            run(&line);
        }
        if let Some((_, run)) = then {
            run();
        }
        Ok(())
    }
}

impl Input for FakeInput {
    fn pointer(&self) -> Point {
        self.state().pointer
    }
    fn move_to(&self, to: Point) -> Result<()> {
        self.note(format!("move {} {}", to.x, to.y), |state| state.pointer = to)?;
        let taken = self.state().taken;
        self.dragged(taken, false);
        Ok(())
    }
    fn press(&self, what: Held, down: bool) -> Result<()> {
        let name = match what {
            Held::Key(code) => KEYS.get(usize::from(code)).copied().unwrap_or("key").to_string(),
            Held::Left => "left".into(),
            Held::Right => "right".into(),
        };
        self.note(format!("{name} {}", if down { "down" } else { "up" }), |state| {
            state.held.retain(|other| *other != what);
            if down {
                state.held.push(what);
            }
        })?;
        if what == Held::Left {
            let taken = {
                let mut state = self.state();
                let pointer = state.pointer;
                std::mem::replace(&mut state.taken, down.then_some(pointer))
            };
            if !down {
                self.dragged(taken, true);
            }
        }
        let on_click = self.state().on_click.clone().filter(|_| down && what == Held::Left);
        if let Some(run) = on_click {
            run();
        } else if down && what == Held::Left {
            let (lands, pointer) = {
                let state = self.state();
                (state.lands.clone(), state.pointer)
            };
            if let Some(run) = lands {
                run(pointer);
            }
        }
        Ok(())
    }
    fn text(&self, unit: char) -> Result<()> {
        self.note(format!("text {unit}"), |_| ())
    }
    fn wheel(&self, x: i32, y: i32) -> Result<()> {
        self.note(format!("wheel {x} {y}"), |_| ())
    }
    fn key_code(&self, key: &str) -> Option<u16> {
        KEYS.iter().position(|known| *known == key).map(|place| place as u16)
    }
    fn user_events(&self) -> UserEvents {
        self.state().user
    }
}
