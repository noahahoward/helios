//! A mouse and a keyboard that only write down what happens.
use helios_core::{Point, Result};
use helios_platform::{Held, Input, UserEvents};
use std::sync::{Mutex, MutexGuard};

const KEYS: [&str; 38] = [
    "cmd", "shift", "opt", "ctrl", "return", "s", "down", "tab", "delete", "a", "t", "b", "w", "e", "d", "f", "g", "y", "h", "u", "j", "k", "o", "l", "p", "x",
    "z", "r", "left", "right", "up", "equal", "minus", "0", "home", "end", "pageup", "pagedown",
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
}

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

    fn note(&self, line: String, change: impl FnOnce(&mut State)) -> Result<()> {
        let mut state = self.state();
        change(&mut state);
        state.log.push(line);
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
        drop(state);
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
        self.note(format!("move {} {}", to.x, to.y), |state| state.pointer = to)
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
        let on_click = self.state().on_click.clone().filter(|_| down && what == Held::Left);
        if let Some(run) = on_click {
            run();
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
