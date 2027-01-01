//! The marks on the screen. A task says what to point at; here it is put up, kept on its controls, hidden while Helios asks
//! something and taken down. Where a control is now is asked on a thread of its own, because an app can be slow to answer.
//! Nothing runs while nothing is up.
use super::*;
use helios_platform::marks::{BETWEEN_LOOKS, DRAWS, Look, Mark, Marks, Place, Pointed, Target};
use std::{
    sync::{Condvar, Mutex, MutexGuard},
    thread,
};

/// Seconds a mark stays. Longer than usual: the user has to read the answer, find the place and go there.
const SHOWN_FOR: f64 = 15.0;
/// How often the system is asked whether it has a question on the screen, and how old the last answer may be before the
/// marks are hidden until there is a new one.
const ASKS_EVERY: Duration = Duration::from_millis(125);
const OLD_AFTER: Duration = Duration::from_millis(500);

/// What the follower has seen so far.
struct Seen {
    /// Where each control is. Until it answers, where it was. None: it is gone.
    places: Vec<Option<Place>>,
    /// Rounds of looks begun and ended, and whether another is wanted at once.
    begun: u64,
    ended: u64,
    is_wanted: bool,
    is_over: bool,
}

#[derive(Clone)]
struct Follower(Arc<(Mutex<Seen>, Condvar)>);

impl Follower {
    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.0.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Looks again and again until it is dropped. A look that hangs keeps only this thread, which nobody waits for.
    fn new(places: Vec<Option<Place>>, mut looks: Vec<Look>) -> Self {
        let seen = Seen { places, begun: 0, ended: 0, is_wanted: false, is_over: false };
        let follower = Self(Arc::new((Mutex::new(seen), Condvar::new())));
        let me = follower.clone();
        thread::spawn(move || {
            let mut seen = me.seen();
            while !seen.is_over {
                seen.begun += 1;
                seen.is_wanted = false;
                for (number, look) in looks.iter_mut().enumerate() {
                    if seen.is_over || seen.places[number].is_none() {
                        continue;
                    }
                    drop(seen);
                    let found = look();
                    seen = me.seen();
                    seen.places[number] = found;
                }
                seen.ended = seen.begun;
                if !seen.is_wanted && !seen.is_over {
                    let pause = Duration::from_secs_f64(BETWEEN_LOOKS);
                    seen = me.0.1.wait_timeout(seen, pause).unwrap_or_else(|broken| broken.into_inner()).0;
                }
            }
        });
        follower
    }

    /// Asks for a round that begins from now on, and says which number it will have.
    fn again(&self) -> u64 {
        let mut seen = self.seen();
        seen.is_wanted = true;
        self.0.1.notify_all();
        seen.begun + 1
    }

    fn has_ended(&self, round: u64) -> bool {
        self.seen().ended >= round
    }

    fn place(&self, number: u64) -> Option<Place> {
        self.seen().places.get(number as usize).copied().flatten()
    }

    fn end(&self) {
        self.seen().is_over = true;
        self.0.1.notify_all();
    }
}

/// What the system has answered so far.
struct Answered {
    /// When the last asking ended.
    at: Instant,
    /// The system has a question on the screen. Then these marks are done with.
    is_asked: bool,
    is_over: bool,
}

/// Asks the system on a thread of its own, so that no app that is slow to answer about its controls delays it. Nothing of
/// Helios may lie beside a question of the system, whoever caused it.
#[derive(Clone)]
struct Watch(Arc<(Mutex<Answered>, Condvar)>);

impl Watch {
    fn answered(&self) -> MutexGuard<'_, Answered> {
        self.0.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// The system has just been asked before anything was handed over.
    fn new(around: Arc<dyn Surroundings>) -> Self {
        let watch = Self(Arc::new((Mutex::new(Answered { at: Instant::now(), is_asked: false, is_over: false }), Condvar::new())));
        let me = watch.clone();
        thread::spawn(move || {
            loop {
                let is_asked = around.system_asks();
                let mut answered = me.answered();
                (answered.at, answered.is_asked) = (Instant::now(), is_asked);
                if is_asked || answered.is_over {
                    return;
                }
                answered = me.0.1.wait_timeout(answered, ASKS_EVERY).unwrap_or_else(|broken| broken.into_inner()).0;
                if answered.is_over {
                    return;
                }
            }
        });
        watch
    }

    fn is_asked(&self) -> bool {
        self.answered().is_asked
    }

    /// Nobody can say whether the system asks something by now.
    fn is_old(&self) -> bool {
        self.answered().at.elapsed() > OLD_AFTER
    }

    fn end(&self) {
        self.answered().is_over = true;
        self.0.1.notify_all();
    }
}

/// One set of marks, from when a task shows them until the last is gone.
struct Up {
    /// By which the board knows them.
    number: u64,
    marks: Marks,
    follower: Follower,
    watch: Watch,
    /// When the marks were last moved to what the follower has seen.
    followed: f64,
    /// After they were held back: the round of looks that has to have ended before they are shown again.
    awaits: Option<u64>,
}

impl Drop for Up {
    fn drop(&mut self) {
        self.follower.end();
        self.watch.end();
    }
}

impl Up {
    fn follow(&mut self, now: f64) {
        if now - self.followed >= BETWEEN_LOOKS {
            self.followed = now;
            let follower = &self.follower;
            self.marks.follow(now, |number| follower.place(number));
        }
    }
}

pub(super) struct Pointers {
    slate: RefCell<Box<dyn Slate>>,
    measure: Measure,
    around: Arc<dyn Surroundings>,
    up: RefCell<Option<Up>>,
    is_held_back: Cell<bool>,
    timer: Timer,
}

impl Pointers {
    pub(super) fn new(slate: Box<dyn Slate>, measure: Measure, around: Arc<dyn Surroundings>) -> Self {
        Self { slate: RefCell::new(slate), measure, around, up: RefCell::default(), is_held_back: Cell::new(false), timer: Timer::default() }
    }

    fn take_down(&self, now: f64) -> Option<u64> {
        let mut up = self.up.borrow_mut().take()?;
        up.marks.clear();
        up.marks.tick(now, &mut **self.slate.borrow_mut());
        Some(up.number)
    }
}

impl App {
    /// A card, a dialog or the system's question for the camera: no words of a model may lie over or beside any of them.
    /// Also while the last look for other questions of the system is too old.
    fn must_hide_marks(&self) -> bool {
        let is_old = |pointers: &Pointers| pointers.up.try_borrow().is_ok_and(|up| up.as_ref().is_some_and(|up| up.watch.is_old()));
        let is_unsure = self.pointers.as_ref().is_some_and(is_old);
        let has_card = self.model.try_borrow().is_ok_and(|model| model.card().is_some());
        is_unsure || has_card || self.approvals.is_open() || self.card_shown.get().is_some() || self.asks.get() || self.camera_asks()
    }

    /// Hides the marks at once if a question is about to be there. Only `update_marks` shows them again.
    pub(super) fn hold_marks(&self) {
        let Some(pointers) = &self.pointers else { return };
        if !self.must_hide_marks() {
            return;
        }
        pointers.is_held_back.set(true);
        pointers.slate.borrow_mut().hold_back(true);
        if let Some(up) = &mut *pointers.up.borrow_mut() {
            up.awaits = None;
        }
        if let Ok(mut model) = self.model.try_borrow_mut() {
            model.set_marks_take_stop_key(false); // Escape belongs to the question
        }
    }

    /// Brings the marks on the screen in line with what the task wants, where its controls are and what else is open.
    pub(super) fn update_marks(&self) {
        let Some(pointers) = &self.pointers else { return };
        let now = self.now();
        self.hold_marks();
        let is_asked = pointers.up.borrow().as_ref().is_some_and(|up| up.watch.is_asked());
        if (is_asked || self.permissions.has_just_asked())
            && let Some(number) = pointers.take_down(now)
            && let Ok(mut model) = self.model.try_borrow_mut()
        {
            model.marks_over(number);
        }
        let wanted = self.model.try_borrow_mut().ok().and_then(|mut model| model.take_marks());
        let mut answer = None;
        if let Some((number, marks, tell)) = wanted {
            let shown = self.put_up_marks(pointers, marks, number, now);
            if shown.is_err()
                && let Ok(mut model) = self.model.try_borrow_mut()
            {
                model.marks_over(number);
            }
            answer = tell.map(|tell| (tell, shown));
        }
        let must_hide = self.must_hide_marks();
        let mut up = pointers.up.borrow_mut();
        let (mut next, mut is_seen, mut over) = (None, false, None);
        if let Some(up) = &mut *up {
            let mut slate = pointers.slate.borrow_mut();
            if !must_hide && pointers.is_held_back.get() {
                // A question may have stood for long. Nothing is shown before it has been looked again where it all is.
                let round = *up.awaits.get_or_insert_with(|| up.follower.again());
                if up.follower.has_ended(round) && now - up.followed >= BETWEEN_LOOKS {
                    up.follow(now);
                    next = up.marks.tick(now, &mut **slate);
                    slate.hold_back(false);
                    pointers.is_held_back.set(false);
                } else {
                    next = up.marks.tick(now, &mut **slate);
                }
            } else {
                if !must_hide {
                    up.follow(now);
                }
                next = up.marks.tick(now, &mut **slate);
            }
            // While they are held back nothing moves that anybody sees.
            if pointers.is_held_back.get() {
                next = next.map(|at| at.max(now + BETWEEN_LOOKS));
            }
            is_seen = !pointers.is_held_back.get() && !up.marks.sheets(now).is_empty();
            if up.marks.is_empty() {
                over = Some(up.number);
            }
        }
        if over.is_some() {
            *up = None;
        }
        if up.is_none() && !must_hide && pointers.is_held_back.replace(false) {
            pointers.slate.borrow_mut().hold_back(false);
        }
        drop(up);
        // Only now that they are on the screen.
        if let Some((tell, shown)) = answer {
            let _ = tell.send(shown);
        }
        match next {
            Some(at) => {
                let me = self.me.clone();
                let wait = Duration::from_secs_f64((at - now).max(0.001));
                pointers.timer.start(TimerMode::SingleShot, wait, move || {
                    if let Some(app) = me.upgrade() {
                        app.update_marks();
                    }
                });
            }
            None => pointers.timer.stop(),
        }
        if let Ok(mut model) = self.model.try_borrow_mut() {
            if let Some(number) = over {
                model.marks_over(number);
            }
            // The open bar closes with Escape itself.
            model.set_marks_take_stop_key(is_seen && !self.bar_is_open.get());
        }
    }

    /// In place of those that are up. The other side is why they are not on the screen; then they are not kept either.
    fn put_up_marks(&self, pointers: &Pointers, wanted: Vec<Pointed>, number: u64, now: f64) -> Result<(), &'static str> {
        pointers.take_down(now);
        if wanted.is_empty() {
            if let Ok(mut model) = self.model.try_borrow_mut() {
                model.marks_over(number);
            }
            return Ok(());
        }
        if self.must_hide_marks() {
            return Err("Helios is asking the user something, and nothing is drawn beside that.");
        }
        if self.permissions.has_just_asked() {
            return Err("macOS is asking the user something. Nothing can be drawn until that is answered.");
        }
        // All of them or none, as the task is told of all: half of a way of numbered steps would lead somewhere else.
        if wanted.iter().any(|one| !one.at.is_seen) {
            return Err("what would be marked is covered or not in front.");
        }
        // Nothing of an earlier set is left that a question could have made old.
        if pointers.is_held_back.replace(false) {
            pointers.slate.borrow_mut().hold_back(false);
        }
        let mut marks = Marks::new(self.desk.displays(), pointers.measure.clone());
        marks.set_reduce_motion(self.desk.reduces_motion());
        let (mut places, mut looks) = (vec![], vec![]);
        for (key, one) in wanted.into_iter().enumerate() {
            let target = Target::Control { key: key as u64, now: one.at.rect };
            if marks.add(Mark::new(one.shape, target).saying(&one.words).lasting(SHOWN_FOR), now).is_none() {
                return Err("one of the marks cannot be drawn there.");
            }
            places.push(Some(one.at));
            looks.push(one.look);
        }
        // As it will be once the strokes are drawn.
        if marks.sheets(now + DRAWS).is_empty() {
            return Err("none of it is on a display.");
        }
        let (follower, watch) = (Follower::new(places, looks), Watch::new(pointers.around.clone()));
        *pointers.up.borrow_mut() = Some(Up { number, marks, follower, watch, followed: now, awaits: None });
        Ok(())
    }

    pub(super) fn move_marks_to(&self, displays: helios_platform::Displays) {
        if let Some(pointers) = &self.pointers {
            if let Some(up) = &mut *pointers.up.borrow_mut() {
                up.marks.set_displays(displays);
            }
            self.update_marks();
        }
    }

    /// Helios quits.
    pub(super) fn drop_marks(&self) {
        let Some(pointers) = &self.pointers else { return };
        if let Ok(mut model) = self.model.try_borrow_mut() {
            model.clear_marks();
        }
        pointers.timer.stop();
        pointers.take_down(self.now());
        if let Ok(mut model) = self.model.try_borrow_mut() {
            model.set_marks_take_stop_key(false);
        }
    }
}

#[cfg(test)]
impl App {
    pub(super) fn marks_are_timed(&self) -> bool {
        self.pointers.as_ref().is_some_and(|pointers| pointers.timer.running())
    }
}
