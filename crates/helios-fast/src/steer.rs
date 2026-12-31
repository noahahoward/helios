//! The body in a game that is seen through somebody's eyes: it walks, looks around, hits and places, sixty times a second, for as
//! long as its last order lasts. Whoever gives the orders may think meanwhile. When there is no new one in time, it stands still.
use crate::window::{End, Leave, No};
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// What a game is played with.
#[derive(Debug, Clone, Copy)]
pub struct Controls {
    pub forward: &'static str,
    pub back: &'static str,
    pub left: &'static str,
    pub right: &'static str,
    pub jump: &'static str,
    /// The keys of the things in the hand, the first one first.
    pub things: &'static [&'static str],
    /// About how many pixels of the mouse turn the view once around. It is measured again in every game.
    pub around: f64,
    /// Every press hits once. Otherwise the button is held.
    pub hits_once: bool,
    /// The right button only switches between breaking and building, and the left one does both. It begins with breaking.
    pub right_switches: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Walk {
    #[default]
    Stay,
    Forward,
    Back,
    Left,
    Right,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hands {
    #[default]
    Rest,
    /// The left button is held, and in most games it takes a while.
    Hit,
    /// The right button, again and again.
    Place,
}

/// What to do from now on.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Order {
    pub walk: Walk,
    pub jumps: bool,
    /// Degrees, to the right and downwards.
    pub turn: f64,
    pub tilt: f64,
    pub hands: Hands,
    /// Which thing to take into the hand, counted from 1.
    pub thing: Option<usize>,
    pub lasts: Duration,
}

/// One step of a longer plan. The body does one after the other, each to its end, and nobody has to think in between.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke {
    /// One press with the head turned there.
    Hit(Facing),
    Place(Facing),
    /// What is under the feet goes.
    HitBelow,
    /// Up by one block, which is put under the feet at the top of a jump.
    Rise,
    /// Looks there, and then walks for so long.
    Walk(Facing, Walk, Duration),
    /// Ahead, and up every step on the way.
    Hop(Facing, Duration),
    Rest(Duration),
    /// The preview of the next block goes away, and nothing else happens.
    EmptyHands,
}
impl Stroke {
    pub fn facing(&self) -> Option<Facing> {
        match self {
            Self::Hit(facing) | Self::Place(facing) | Self::Walk(facing, ..) | Self::Hop(facing, _) => Some(*facing),
            Self::HitBelow | Self::Rise | Self::Rest(_) | Self::EmptyHands => None,
        }
    }
}
/// After a turn the game draws the new view before it knows what is under the cross-hairs.
const DRAWN: Duration = Duration::from_millis(70);
/// Further than the head goes, so that it points straight down whatever was missed before.
const OVER: f64 = 12.0;

/// Keys and mouse of the window the game is in.
pub trait Body {
    fn key(&mut self, name: &str, is_down: bool, leave: &Leave) -> Result<(), No>;
    /// Moves the view by so many pixels of the mouse.
    fn look(&mut self, right: f64, down: f64, leave: &Leave) -> Result<(), No>;
    fn button(&mut self, is_right: bool, is_down: bool, leave: &Leave) -> Result<(), No>;
}

const TICK: Duration = Duration::from_millis(16);
/// The view turns so many degrees in a second at most, so that whoever watches can follow, and so can the pictures.
const TURNS: f64 = 240.0;
/// Between two presses of a button.
const PRESSES: Duration = Duration::from_millis(260);
/// From one jump to the next, and how long the key is held. A jump that is pressed before the feet are down again is lost. In
/// water only a long press rises: with a short one nobody gets to the shore (measured in Minecraft Classic).
const JUMPS: (Duration, Duration) = (Duration::from_millis(1000), Duration::from_millis(900));
/// The same for building under oneself, which needs its beat.
const BUILDS: (Duration, Duration) = (Duration::from_millis(660), Duration::from_millis(330));
/// Who puts a block under themselves has only a moment for it, at the top of the jump.
const AT_THE_TOP: Duration = Duration::from_millis(230);
pub const STRAIGHT: f64 = 89.4;
const HOLDS: Duration = Duration::from_millis(35);
/// Longer than this nothing goes on without a new order.
pub const LONGEST: Duration = Duration::from_secs(4);

/// Where the head points, in degrees to the right and downwards from where it was in the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Facing {
    pub right: f64,
    pub down: f64,
}

struct Given {
    order: Order,
    /// Where the head has to go. The order was thought out in front of a picture, and the head has turned since.
    towards: Facing,
    facing: Facing,
    /// Rises with every order.
    number: u64,
    /// What comes before every order, and how many of them have been done since the beginning.
    strokes: VecDeque<Stroke>,
    done: usize,
    is_over: bool,
}

/// Between the one who thinks and the body.
pub struct Reins(Mutex<Given>);
impl Default for Reins {
    fn default() -> Self {
        Self(Mutex::new(Given {
            order: Order::default(),
            towards: Facing::default(),
            facing: Facing::default(),
            number: 0,
            strokes: VecDeque::new(),
            done: 0,
            is_over: false,
        }))
    }
}
impl Reins {
    fn given(&self) -> MutexGuard<'_, Given> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// From now on this, whatever was before. Its turns count from `seen`, which is where the head was in the picture.
    pub fn give(&self, order: Order, seen: Facing) {
        let mut given = self.given();
        given.towards = Facing { right: seen.right + order.turn, down: seen.down + order.tilt };
        (given.order, given.number) = (order, given.number + 1);
        given.strokes.clear();
    }
    /// From now on these, one after the other.
    pub fn give_strokes(&self, strokes: Vec<Stroke>) {
        let mut given = self.given();
        (given.order, given.towards, given.number) = (Order::default(), given.facing, given.number + 1);
        given.strokes = strokes.into();
    }
    /// How many strokes are done since the beginning, and how many are still to come.
    pub fn strokes(&self) -> (usize, usize) {
        let given = self.given();
        (given.done, given.strokes.len())
    }
    pub fn facing(&self) -> Facing {
        self.given().facing
    }
    /// After a break: nothing is to be done yet, and the head is where it was.
    pub fn begin(&self) {
        let mut given = self.given();
        (given.order, given.towards, given.number, given.is_over) = (Order::default(), given.facing, given.number + 1, false);
        given.strokes.clear();
    }
    pub fn end(&self) {
        let mut given = self.given();
        given.is_over = true;
        given.strokes.clear();
    }
    pub fn is_over(&self) -> bool {
        self.given().is_over
    }
}

/// Everything that is held down now.
#[derive(Default)]
struct Held {
    keys: Vec<&'static str>,
    left: bool,
    /// See `Controls::right_switches`.
    builds: bool,
}
impl Held {
    fn want(&mut self, body: &mut dyn Body, keys: &[&'static str], hits: bool, leave: &Leave) -> Result<(), No> {
        // Letting go is always right and always tried, for every one of them, whatever became of the others.
        let lets_go = leave.for_letting_go();
        let mut result = Ok(());
        self.keys.retain(|key| {
            let let_go = if keys.contains(key) { return true } else { body.key(key, false, &lets_go) };
            let is_held = let_go.is_err();
            result = std::mem::replace(&mut result, Ok(())).and(let_go);
            is_held
        });
        if self.left && !hits {
            let let_go = body.button(false, false, &lets_go);
            self.left = let_go.is_err();
            result = result.and(let_go);
        }
        result?;
        // What goes down counts as held before anybody knows whether it has arrived: a stop may come in between.
        for key in keys {
            if !self.keys.contains(key) {
                self.keys.push(key);
                body.key(key, true, leave)?;
            }
        }
        if hits && !self.left {
            self.left = true;
            body.button(false, true, leave)?;
        }
        Ok(())
    }
}

/// Does what it is told until it is over. `pixels` is how far the mouse goes for one degree. Whatever happens, nothing stays held.
pub fn drive(body: &mut dyn Body, reins: &Reins, controls: &Controls, pixels: f64, leave: &Leave, goes_on: &dyn Fn() -> bool) -> Result<(), No> {
    let mut held = Held::default();
    let result = follow(body, reins, controls, pixels, leave, goes_on, &mut held);
    // Also after a stop, and then `leave` says no to everything. So this does not ask it.
    let last = leave.for_letting_go();
    let _ = held.want(body, &[], false, &last);
    if held.builds {
        let _ = press(body, true, &last); // the next one begins with breaking
    }
    reins.end();
    result
}

/// The game looks at the button once in every picture it draws.
fn press(body: &mut dyn Body, is_right: bool, leave: &Leave) -> Result<(), No> {
    let down = body.button(is_right, true, leave);
    std::thread::sleep(HOLDS);
    // Letting go is always allowed, and needed also if nobody knows whether the press has arrived.
    down.and(body.button(is_right, false, &leave.for_letting_go()))
}

fn follow(body: &mut dyn Body, reins: &Reins, controls: &Controls, pixels: f64, leave: &Leave, goes_on: &dyn Fn() -> bool, held: &mut Held) -> Result<(), No> {
    let (mut number, mut order, mut since) = (0, Order::default(), Instant::now());
    let jumping = Instant::now();
    let mut in_hand = None;
    let (mut turn, mut tilt, mut pressed) = (0.0f64, 0.0f64, None::<Instant>);
    loop {
        leave.check()?;
        if !goes_on() {
            return Err(No::End(End::Held(helios_core::Hold::User)));
        }
        if reins.is_over() {
            return Ok(());
        }
        let next = reins.given().strokes.front().copied();
        if let Some(stroke) = next {
            held.want(body, &[], false, leave)?;
            let mut arm = Arm { body: &mut *body, reins, controls, pixels, leave, goes_on, held: &mut *held };
            arm.does(stroke)?;
            (turn, tilt) = (0.0, 0.0);
            continue;
        }
        let begins = Instant::now();
        {
            let given = reins.given();
            if given.is_over {
                return Ok(());
            }
            if given.number != number {
                (number, order, since) = (given.number, given.order, begins);
                (turn, tilt) = (given.towards.right - given.facing.right, given.towards.down - given.facing.down);
            }
        }
        if let Some(key) =
            order.thing.take().filter(|thing| in_hand.replace(*thing) != Some(*thing)).and_then(|thing| controls.things.get(thing.checked_sub(1)?))
        {
            let down = body.key(key, true, leave);
            down.and(body.key(key, false, &leave.for_letting_go()))?;
        }
        let is_on = since.elapsed() < order.lasts.min(LONGEST);
        let walk = match order.walk {
            _ if !is_on => None,
            Walk::Stay => None,
            Walk::Forward => Some(controls.forward),
            Walk::Back => Some(controls.back),
            Walk::Left => Some(controls.left),
            Walk::Right => Some(controls.right),
        };
        // One press is one jump, and in water a longer one rises. So it is pressed again and again.
        let (every, rises) = if order.hands == Hands::Place { BUILDS } else { JUMPS };
        let in_jump = Duration::from_millis((jumping.elapsed().as_millis() % every.as_millis()) as u64);
        let jump = (is_on && order.jumps && in_jump < rises).then_some(controls.jump);
        // Turning comes first: hitting while the view still moves hits something else.
        let is_turning = turn.abs() > 0.2 || tilt.abs() > 0.2;
        let keys: Vec<_> = walk.into_iter().chain(jump).collect();
        held.want(body, &keys, is_on && !is_turning && order.hands == Hands::Hit && !controls.hits_once, leave)?;
        if is_turning {
            let step = |left: f64| left.clamp(-TURNS * TICK.as_secs_f64(), TURNS * TICK.as_secs_f64());
            let (right, down) = (step(turn), step(tilt));
            body.look(right * pixels, down * pixels, leave)?;
            (turn, tilt) = (turn - right, tilt - down);
            let facing = &mut reins.given().facing;
            // No head goes further than straight down or up, and there it is known for sure where it points.
            (facing.right, facing.down) = (facing.right + right, (facing.down + down).clamp(-STRAIGHT, STRAIGHT));
        } else if is_on
            && (order.hands == Hands::Place || order.hands == Hands::Hit && controls.hits_once)
            && pressed.is_none_or(|pressed| pressed.elapsed() > PRESSES)
            && !(order.jumps && order.hands == Hands::Place && !(AT_THE_TOP..rises).contains(&in_jump))
        {
            let places = order.hands == Hands::Place;
            if controls.right_switches && held.builds != places {
                press(body, true, leave)?;
                held.builds = places;
                std::thread::sleep(HOLDS);
            }
            press(body, places && !controls.right_switches, leave)?;
            pressed = Some(Instant::now());
        }
        std::thread::sleep(TICK.saturating_sub(begins.elapsed()));
    }
}

/// Does single strokes.
struct Arm<'a> {
    body: &'a mut dyn Body,
    reins: &'a Reins,
    controls: &'a Controls,
    pixels: f64,
    leave: &'a Leave,
    goes_on: &'a dyn Fn() -> bool,
    held: &'a mut Held,
}
impl Arm<'_> {
    /// Waits, and asks all the time whether it may go on. False if it is over.
    fn wait(&self, long: Duration) -> Result<bool, No> {
        let end = Instant::now() + long;
        loop {
            self.leave.check()?;
            if !(self.goes_on)() {
                return Err(No::End(End::Held(helios_core::Hold::User)));
            }
            if self.reins.is_over() {
                return Ok(false);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(true);
            }
            std::thread::sleep(left.min(TICK));
        }
    }

    fn turn(&mut self, to: Facing) -> Result<bool, No> {
        let from = self.reins.facing();
        let (mut turn, mut tilt) = (to.right - from.right, to.down - from.down);
        while turn.abs() > 0.05 || tilt.abs() > 0.05 {
            let most = 2.0 * TURNS * TICK.as_secs_f64();
            let (right, down) = (turn.clamp(-most, most), tilt.clamp(-most, most));
            self.body.look(right * self.pixels, down * self.pixels, self.leave)?;
            (turn, tilt) = (turn - right, tilt - down);
            {
                let facing = &mut self.reins.given().facing;
                (facing.right, facing.down) = (facing.right + right, (facing.down + down).clamp(-STRAIGHT, STRAIGHT));
            }
            if !self.wait(TICK)? {
                return Ok(false);
            }
        }
        self.wait(DRAWN)
    }

    fn press(&mut self, places: bool) -> Result<(), No> {
        if self.controls.right_switches && self.held.builds != places {
            press(self.body, true, self.leave)?;
            self.held.builds = places;
            std::thread::sleep(HOLDS);
        }
        press(self.body, places && !self.controls.right_switches, self.leave)
    }

    fn below(&mut self) -> Result<bool, No> {
        let facing = self.reins.facing();
        self.turn(Facing { right: facing.right, down: STRAIGHT + OVER })
    }

    /// What the stroke is for has happened. It counts from now on, though the body may still have to come to rest: after a pause it
    /// must not happen a second time, or everything that comes later is one block beside its place.
    fn has_done(&self, stroke: Stroke) {
        let mut given = self.reins.given();
        // Somebody may have thought of something else meanwhile.
        if given.strokes.front() == Some(&stroke) {
            given.strokes.pop_front();
            given.done += 1;
        }
        given.towards = given.facing; // or it would turn back afterwards
    }

    fn does(&mut self, stroke: Stroke) -> Result<(), No> {
        if self.acts(stroke)? {
            self.has_done(stroke);
        }
        Ok(())
    }

    /// Whether it is to be counted now. False if it was broken off, or if it has been counted on the way.
    fn acts(&mut self, stroke: Stroke) -> Result<bool, No> {
        match stroke {
            Stroke::Rest(long) => self.wait(long),
            Stroke::EmptyHands => {
                if self.controls.right_switches && self.held.builds {
                    press(self.body, true, self.leave)?;
                    self.held.builds = false;
                }
                self.wait(DRAWN)
            }
            Stroke::Hit(to) | Stroke::Place(to) => {
                if !self.turn(to)? {
                    return Ok(false);
                }
                self.press(matches!(stroke, Stroke::Place(_)))?;
                self.has_done(stroke);
                self.wait(DRAWN)?;
                Ok(false)
            }
            Stroke::HitBelow => {
                if !self.below()? {
                    return Ok(false);
                }
                self.press(false)?;
                self.has_done(stroke);
                self.wait(DRAWN)?;
                Ok(false)
            }
            Stroke::Rise => {
                if !self.below()? {
                    return Ok(false);
                }
                let start = Instant::now();
                self.held.want(self.body, &[self.controls.jump], false, self.leave)?;
                let at_the_top = self.wait(AT_THE_TOP)?;
                if at_the_top {
                    self.press(true)?;
                    self.has_done(stroke);
                }
                self.held.want(self.body, &[], false, self.leave)?;
                // Down on the new block before anything else.
                self.wait((BUILDS.0 + DRAWN).saturating_sub(start.elapsed()))?;
                Ok(false)
            }
            Stroke::Hop(to, long) => {
                if !self.turn(to)? {
                    return Ok(false);
                }
                let end = Instant::now() + long;
                while Instant::now() < end {
                    for (keys, lasts) in [(&[self.controls.forward, self.controls.jump][..], JUMPS.1), (&[self.controls.forward][..], JUMPS.0 - JUMPS.1)] {
                        self.held.want(self.body, keys, false, self.leave)?;
                        if !self.wait(lasts.min(end.saturating_duration_since(Instant::now())))? {
                            self.held.want(self.body, &[], false, self.leave)?;
                            return Ok(false);
                        }
                    }
                }
                self.held.want(self.body, &[], false, self.leave)?;
                // Until the feet are down again.
                self.wait(BUILDS.0)
            }
            Stroke::Walk(to, walk, long) => {
                if !self.turn(to)? {
                    return Ok(false);
                }
                let key = match walk {
                    Walk::Stay => None,
                    Walk::Forward => Some(self.controls.forward),
                    Walk::Back => Some(self.controls.back),
                    Walk::Left => Some(self.controls.left),
                    Walk::Right => Some(self.controls.right),
                };
                self.held.want(self.body, &key.into_iter().collect::<Vec<_>>(), false, self.leave)?;
                let was_long = self.wait(long)?;
                self.held.want(self.body, &[], false, self.leave)?;
                Ok(was_long)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::{Arbiter, StopReason, StopSignal};

    #[derive(Default)]
    struct Puppet {
        log: Vec<String>,
        right: f64,
    }
    impl Body for Puppet {
        fn key(&mut self, name: &str, is_down: bool, _: &Leave) -> Result<(), No> {
            self.log.push(format!("{}{name}", if is_down { '+' } else { '-' }));
            Ok(())
        }
        fn look(&mut self, right: f64, _: f64, _: &Leave) -> Result<(), No> {
            self.right += right;
            Ok(())
        }
        fn button(&mut self, is_right: bool, is_down: bool, _: &Leave) -> Result<(), No> {
            self.log.push(format!("{}{}", if is_down { '+' } else { '-' }, if is_right { "RIGHT" } else { "LEFT" }));
            Ok(())
        }
    }
    const CONTROLS: Controls = Controls {
        forward: "w",
        back: "s",
        left: "a",
        right: "d",
        jump: "space",
        things: &["1", "2"],
        around: 1800.0,
        hits_once: false,
        right_switches: false,
    };

    fn run(orders: &[(u64, Order)], ends: u64, stops: bool) -> (Puppet, Result<(), No>) {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                let start = Instant::now();
                let wait = |until: u64| std::thread::sleep(Duration::from_millis(until).saturating_sub(start.elapsed()));
                for (at, order) in orders {
                    wait(*at);
                    reins.give(*order, reins.facing());
                }
                wait(ends);
                if stops { stop.trip(StopReason::Hotkey) } else { reins.end() }
            });
            drive(&mut puppet, &reins, &CONTROLS, 5.0, &leave, &|| true)
        });
        (puppet, result)
    }
    fn walks(walk: Walk, lasts: u64) -> Order {
        Order { walk, lasts: Duration::from_millis(lasts), ..Order::default() }
    }

    #[test]
    fn goes_on_until_the_next_order_and_lets_go() {
        let (puppet, result) = run(&[(0, walks(Walk::Forward, 2000)), (100, walks(Walk::Left, 2000))], 200, false);
        assert!(result.is_ok());
        assert_eq!(puppet.log, ["+w", "-w", "+a", "-a"]);
        let (puppet, _) = run(&[(0, walks(Walk::Forward, 60))], 200, false);
        assert_eq!(puppet.log, ["+w", "-w"], "nobody has said anything for a while");
    }

    /// The stop comes while the browser is still at the press.
    struct Late(Puppet, StopSignal);
    impl Body for Late {
        fn key(&mut self, name: &str, is_down: bool, leave: &Leave) -> Result<(), No> {
            self.0.key(name, is_down, leave)?;
            if is_down {
                self.1.trip(StopReason::Hotkey);
            }
            Ok(leave.check()?)
        }
        fn look(&mut self, _: f64, _: f64, _: &Leave) -> Result<(), No> {
            Ok(())
        }
        fn button(&mut self, is_right: bool, is_down: bool, leave: &Leave) -> Result<(), No> {
            self.0.button(is_right, is_down, leave)?;
            if is_down {
                self.1.trip(StopReason::Hotkey);
            }
            Ok(leave.check()?)
        }
    }

    #[test]
    fn a_stop_in_the_middle_of_a_press_lets_it_go_as_well() {
        for (order, wanted) in [
            (walks(Walk::Forward, 1000), ["+w", "-w"]),
            (Order { hands: Hands::Hit, ..walks(Walk::Stay, 1000) }, ["+LEFT", "-LEFT"]),
            (Order { hands: Hands::Place, ..walks(Walk::Stay, 1000) }, ["+RIGHT", "-RIGHT"]),
            (Order { thing: Some(1), ..walks(Walk::Stay, 1000) }, ["+1", "-1"]),
        ] {
            let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
            let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
            let mut late = Late(Puppet::default(), stop.clone());
            reins.give(order, Facing::default());
            assert!(drive(&mut late, &reins, &CONTROLS, 1.0, &leave, &|| true).is_err());
            assert_eq!(late.0.log, wanted);
        }
    }

    #[test]
    fn a_stop_lets_everything_go() {
        let order = Order { hands: Hands::Hit, jumps: true, ..walks(Walk::Forward, 3000) };
        let (puppet, result) = run(&[(0, order)], 100, true);
        assert!(matches!(result, Err(No::End(End::Stopped))));
        let down = puppet.log.iter().filter(|one| one.starts_with('+')).count();
        assert_eq!((down, puppet.log.len()), (3, 6), "{:?}", puppet.log);
    }

    #[test]
    fn hits_again_and_again_where_one_press_is_one_hit() {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        reins.give(Order { hands: Hands::Hit, ..walks(Walk::Forward, 450) }, Facing::default());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(600));
                reins.end();
            });
            drive(&mut puppet, &reins, &Controls { hits_once: true, ..CONTROLS }, 1.0, &leave, &|| true).unwrap();
        });
        assert_eq!(puppet.log, ["+w", "+LEFT", "-LEFT", "+LEFT", "-LEFT", "-w"]);
    }

    #[test]
    fn switches_to_building_and_back() {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        reins.give(Order { hands: Hands::Place, ..walks(Walk::Stay, 300) }, Facing::default());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                reins.end();
            });
            drive(&mut puppet, &reins, &Controls { hits_once: true, right_switches: true, ..CONTROLS }, 1.0, &leave, &|| true).unwrap();
        });
        assert_eq!(puppet.log, ["+RIGHT", "-RIGHT", "+LEFT", "-LEFT", "+RIGHT", "-RIGHT"]);
    }

    #[test]
    fn puts_blocks_under_itself_at_the_top_of_the_jump() {
        let order = Order { jumps: true, hands: Hands::Place, thing: Some(2), ..walks(Walk::Stay, 3000) };
        let (puppet, _) = run(&[(0, order), (300, order), (600, order)], 1250, false);
        assert_eq!(puppet.log, ["+2", "-2", "+space", "+RIGHT", "-RIGHT", "-space", "+space", "+RIGHT", "-RIGHT", "-space"]);
    }

    #[test]
    fn jumps_again_and_again() {
        let (puppet, _) = run(&[(0, Order { jumps: true, ..walks(Walk::Forward, 2000) })], 1150, false);
        assert_eq!(puppet.log, ["+w", "+space", "-space", "+space", "-w", "-space"]);
    }

    #[test]
    fn does_not_turn_too_far_because_of_an_old_picture() {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        // Both orders were thought out in front of the first picture, which showed the same thing at 40 degrees.
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..2 {
                    reins.give(Order { turn: 40.0, ..walks(Walk::Stay, 1000) }, Facing::default());
                    std::thread::sleep(Duration::from_millis(300));
                }
                reins.end();
            });
            drive(&mut puppet, &reins, &CONTROLS, 1.0, &leave, &|| true).unwrap();
        });
        assert!((puppet.right - 40.0).abs() < 0.5, "{}", puppet.right);
    }

    #[test]
    fn turns_as_far_as_told_and_hits_only_then() {
        let order = Order { turn: 30.0, hands: Hands::Hit, thing: Some(2), ..walks(Walk::Stay, 1000) };
        let (puppet, _) = run(&[(0, order)], 400, false);
        assert!((puppet.right - 150.0).abs() < 2.0, "{}", puppet.right);
        assert_eq!(puppet.log, ["+2", "-2", "+LEFT", "-LEFT"]);
    }

    #[test]
    fn does_strokes_one_after_the_other_and_counts_them() {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        let there = Facing { right: 30.0, down: 10.0 };
        reins.give_strokes(vec![Stroke::Place(there), Stroke::Hit(there), Stroke::Rise, Stroke::Walk(there, Walk::Back, Duration::from_millis(50))]);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while reins.strokes().1 > 0 {
                    std::thread::sleep(Duration::from_millis(5));
                }
                reins.end();
            });
            drive(&mut puppet, &reins, &Controls { hits_once: true, right_switches: true, ..CONTROLS }, 5.0, &leave, &|| true).unwrap();
        });
        // The right button switches to building and back to breaking.
        let (place, hit) = (["+RIGHT", "-RIGHT", "+LEFT", "-LEFT"], ["+RIGHT", "-RIGHT", "+LEFT", "-LEFT"]);
        let rise = ["+space", "+RIGHT", "-RIGHT", "+LEFT", "-LEFT", "-space"];
        assert_eq!(puppet.log, [&place[..], &hit, &rise, &["+s", "-s"], &["+RIGHT", "-RIGHT"]].concat());
        assert!((puppet.right - 150.0).abs() < 1.0 && reins.strokes() == (4, 0), "{} {:?}", puppet.right, reins.strokes());
    }

    #[test]
    fn the_end_comes_before_strokes_that_are_left() {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        reins.give_strokes(vec![Stroke::Walk(Facing::default(), Walk::Forward, Duration::from_secs(1)); 20]);
        let start = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                reins.end();
                // If it goes on, this test must end all the same.
                std::thread::sleep(Duration::from_secs(1));
                stop.trip(StopReason::Hotkey);
            });
            assert!(drive(&mut puppet, &reins, &CONTROLS, 5.0, &leave, &|| true).is_ok());
            assert!(start.elapsed() < Duration::from_millis(400), "{:?}", start.elapsed());
        });
        assert_eq!((puppet.log, reins.strokes().1), (vec!["+w".to_string(), "-w".into()], 0));
    }

    /// The block is there already, and only the feet are not down yet.
    #[test]
    fn what_has_happened_before_a_pause_does_not_happen_again() {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        reins.give_strokes(vec![Stroke::Rise, Stroke::Rise]);
        let lands = std::cell::Cell::new(None::<Instant>);
        let goes_on = || {
            // A pause in the middle of the way down of the first one.
            if reins.strokes().0 == 1 && lands.get().is_none() {
                lands.set(Some(Instant::now()));
            }
            lands.get().is_none_or(|since| since.elapsed() < Duration::from_millis(100))
        };
        assert!(drive(&mut puppet, &reins, &CONTROLS, 5.0, &leave, &goes_on).is_err());
        assert_eq!(reins.strokes().0, 1, "{:?}", puppet.log);
        assert_eq!(puppet.log.iter().filter(|key| *key == "+RIGHT").count(), 1);
    }

    #[test]
    fn a_stop_ends_strokes_and_lets_go() {
        let (reins, stop, arbiter) = (Reins::default(), StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let mut puppet = Puppet::default();
        reins.give_strokes(vec![Stroke::Walk(Facing::default(), Walk::Forward, Duration::from_secs(3)), Stroke::Rise]);
        let start = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                stop.trip(StopReason::Hotkey);
            });
            assert!(drive(&mut puppet, &reins, &CONTROLS, 5.0, &leave, &|| true).is_err());
        });
        assert!(start.elapsed() < Duration::from_millis(400), "{:?}", start.elapsed());
        assert_eq!(puppet.log, ["+w", "-w"]);
    }
}
