//! The marks on the screen. A task says what to point at; here it is put up, kept on its controls, hidden while Helios asks
//! something and taken down. Where a control is now is asked on a thread of its own, because an app can be slow to answer.
//! Nothing runs while nothing is up.
use super::*;
use helios_platform::marks::{BETWEEN_LOOKS, Look, Mark, Marks, Place, Pointed, Target};
use std::{
    sync::{Condvar, Mutex, MutexGuard},
    thread,
};

/// Seconds a mark stays. Longer than usual: the user has to read the answer, find the place and go there.
const SHOWN_FOR: f64 = 15.0;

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

/// One set of marks, from when a task shows them until the last is gone.
struct Up {
    /// By which the board knows them.
    number: u64,
    marks: Marks,
    follower: Follower,
    /// When the marks were last moved to what the follower has seen.
    followed: f64,
    /// After they were held back: the round of looks that has to have ended before they are shown again.
    awaits: Option<u64>,
}

impl Drop for Up {
    fn drop(&mut self) {
        self.follower.end();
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
    up: RefCell<Option<Up>>,
    is_held_back: Cell<bool>,
    timer: Timer,
}

impl Pointers {
    pub(super) fn new(slate: Box<dyn Slate>, measure: Measure) -> Self {
        Self { slate: RefCell::new(slate), measure, up: RefCell::default(), is_held_back: Cell::new(false), timer: Timer::default() }
    }

    fn take_down(&self, now: f64) -> Option<u64> {
        let mut up = self.up.borrow_mut().take()?;
        up.marks.clear();
        up.marks.tick(now, &mut **self.slate.borrow_mut());
        Some(up.number)
    }
}

impl App {
    /// Everything that can make macOS ask the user something goes through here, whether for a permission or for anything
    /// else: Helios cannot cover or even see such a question, so no words of a model may lie beside it. The marks are taken
    /// away for good, and `system_may_be_asking` keeps new ones away until it is over.
    pub(super) fn ask_the_system(&self, request: impl FnOnce()) {
        self.drop_marks();
        request();
        self.update_marks();
    }

    /// A request is still waited for, or the question for the camera has no answer yet.
    fn system_may_be_asking(&self) -> bool {
        let camera = self.camera.as_ref().is_some_and(|cameras| cameras.unanswered.get() > 0);
        camera || self.access.try_borrow().map_or(true, |access| access.may_be_asking())
    }

    /// A card, a dialog or the system's question for the camera: no words of a model may lie over or beside any of them.
    fn must_hide_marks(&self) -> bool {
        let has_card = self.model.try_borrow().is_ok_and(|model| model.card().is_some());
        has_card || self.approvals.is_open() || self.card_shown.get().is_some() || self.asks.get() || self.camera_asks()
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
        let wanted = self.model.try_borrow_mut().ok().and_then(|mut model| model.take_marks());
        if let Some((number, mut marks)) = wanted {
            if self.system_may_be_asking() {
                marks.clear();
            }
            self.put_up_marks(pointers, number, marks, now);
        }
        if self.system_may_be_asking()
            && let Some(number) = pointers.take_down(now)
            && let Ok(mut model) = self.model.try_borrow_mut()
        {
            model.marks_over(number);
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

    /// In place of those that are up.
    fn put_up_marks(&self, pointers: &Pointers, number: u64, wanted: Vec<Pointed>, now: f64) {
        pointers.take_down(now);
        if wanted.is_empty() {
            if let Ok(mut model) = self.model.try_borrow_mut() {
                model.marks_over(number);
            }
            return;
        }
        let mut marks = Marks::new(self.desk.displays(), pointers.measure.clone());
        marks.set_reduce_motion(self.desk.reduces_motion());
        let (mut places, mut looks) = (vec![], vec![]);
        for (key, one) in wanted.into_iter().enumerate() {
            let target = Target::Control { key: key as u64, now: one.at.rect };
            marks.add(Mark::new(one.shape, target).saying(&one.words).lasting(SHOWN_FOR), now);
            places.push(Some(one.at));
            looks.push(one.look);
        }
        // What is covered already is not shown for a moment first.
        marks.follow(now, |key| places.get(key as usize).copied().flatten());
        let follower = Follower::new(places, looks);
        *pointers.up.borrow_mut() = Some(Up { number, marks, follower, followed: now, awaits: None });
    }

    pub(super) fn move_marks_to(&self, displays: helios_platform::Displays) {
        if let Some(pointers) = &self.pointers {
            if let Some(up) = &mut *pointers.up.borrow_mut() {
                up.marks.set_displays(displays);
            }
            self.update_marks();
        }
    }

    /// Takes all of them away, and what is still on its way.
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

#[cfg(test)]
impl App {
    pub(super) fn camera_unanswered(&self) -> bool {
        self.camera.as_ref().is_some_and(|cameras| cameras.unanswered.get() > 0)
    }
}
