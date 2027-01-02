//! What the windows show and what their buttons do. Owns the parts that keep the user in control.
//!
//! Lives on the main thread. Other threads leave news in the mailbox and wake the main thread, which then calls `pump`.
use crate::ShortcutKeys;
use helios_agent::{
    Approvals, Card, NewTask, Phase, Runner, TaskOrigin,
    act::Leads,
    guests::{Shows, Visit},
    history::{Entry, Outcome, When},
    progress::Progress,
    trace::{Cause, Doing, Step},
};
use helios_core::{Arbiter, EmergencyStop, ErrorCode, Hold, Point, Problem, Rect, StopPart, StopReason, StopSignal, tunables};
use helios_platform::{
    Cursor, Shortcut,
    marks::{Pointed, Pointing},
};
use helios_voice::Reply;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// What is said about a task beside its answer.
#[derive(Debug, Clone, Default)]
pub struct About {
    pub steps: Vec<Step>,
    pub cause: Option<Cause>,
}

/// What is shown. While something holds Helios, the phase is "paused", whatever the task itself reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub phase: Phase,
    /// How the task before this one ended, if this one was waiting for it. Nobody has seen that answer yet.
    pub earlier: Option<Phase>,
    /// The last few steps, newest last, in the words Helios used for them.
    pub recent: Vec<String>,
    /// Something else that went wrong meanwhile. It must not take the place of the task or its answer.
    pub aside: Option<Problem>,
}

impl Default for Activity {
    fn default() -> Self {
        Self { phase: Phase::Idle, earlier: None, recent: vec![], aside: None }
    }
}

/// Something Helios could say aloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToSay {
    pub what: Reply,
    pub words: String,
    /// The same in simple words.
    pub simply: String,
    /// The user spoke to Helios about this task.
    pub was_spoken: bool,
}

enum News {
    /// The mouse, the screen lock or a sentence held Helios or let it go.
    Holds,
    /// A card for the user opened or closed.
    Card,
    Report(u64, Phase),
    /// The cursor of Helios goes somewhere, or shows something else.
    Lead(Lead),
    Ended(u64),
    Pressed(Shortcut),
    /// Everything has already been told to stop, by the shortcut or the watchdog.
    Stopped,
    PartsIdle(u64),
    TooLong(u64),
    /// The stop key was pressed while there was only voice to end.
    VoiceEnds,
    SummonReleased,
    /// There are marks to put up or to take down.
    Marks,
    /// What another program does with Helios right now, or that it has done it.
    Guest(u64, Option<String>),
    /// Nothing more has come from it for a while.
    GuestOver(u64, u64),
    /// No program is connected any more.
    GuestLeft(u64),
    /// Its connection is over.
    Visit(Box<Visit>),
}

/// So long after its last call another program counts as still at work. Its next one usually comes within that, and until then the
/// stop key stays with Helios.
const GUEST_LINGERS: Duration = Duration::from_secs(3);

/// Another program, as far as it is shown.
struct Guest {
    line: String,
    /// Of the last thing it was said to do, so that only the time that began then can end it.
    number: u64,
    /// No call of it runs any more.
    is_resting: bool,
}

/// Tells the main thread what another program does.
struct Visitor(Mailbox);
impl Shows for Visitor {
    fn acting(&self, connection: u64, line: Option<String>) {
        self.0.leave(News::Guest(connection, line));
    }
    fn left(&self, connection: u64) {
        self.0.leave(News::GuestLeft(connection));
    }
    fn visited(&self, visit: Visit) {
        self.0.leave(News::Visit(Box::new(visit)));
    }
}

/// Where the cursor of Helios goes, and what it shows.
pub enum Lead {
    /// Says at once how many seconds the way takes.
    To(Point, Rect, mpsc::SyncSender<f64>),
    Show(Cursor),
}

/// Tells the main thread where the task goes.
struct Leader(Mailbox);
impl Leads for Leader {
    fn lead(&self, to: Point, around: Rect) -> f64 {
        let (tell, seconds) = mpsc::sync_channel(1);
        self.0.leave(News::Lead(Lead::To(to, around, tell)));
        // If the main thread has other things to do, the task does not wait for something that is only to be looked at.
        seconds.recv_timeout(Duration::from_millis(50)).unwrap_or(tunables::GLIDE_SHORTEST)
    }
    fn show(&self, what: Cursor) {
        self.0.leave(News::Lead(Lead::Show(what)));
    }
}

/// So long a task waits to hear that its marks are on the screen.
const SHOWN_IN: Duration = Duration::from_millis(500);

/// Where the thread of the windows says whether marks are on the screen.
pub type Shown = mpsc::SyncSender<Result<(), &'static str>>;

/// Where a task leaves the marks it wants shown, for the thread of the windows. Only the latest word counts.
struct Board {
    slot: Mutex<Slot>,
    mailbox: Mailbox,
}

#[derive(Default)]
struct Slot {
    /// Not taken yet. Empty: take down what is up.
    next: Option<(Vec<Pointed>, Option<Shown>)>,
    /// Goes up with every word, so that marks that are over do not speak for newer ones.
    number: u64,
    is_up: bool,
}

impl Board {
    fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn put(&self, mut slot: std::sync::MutexGuard<'_, Slot>, marks: Vec<Pointed>, tell: Option<Shown>) -> u64 {
        slot.number += 1;
        slot.is_up = !marks.is_empty();
        slot.next = Some((marks, tell));
        let number = slot.number;
        drop(slot);
        self.mailbox.leave(News::Marks);
        number
    }

    fn take(&self) -> Option<(u64, Vec<Pointed>, Option<Shown>)> {
        let mut slot = self.slot();
        let (marks, tell) = slot.next.take()?;
        Some((slot.number, marks, tell))
    }

    /// The marks of this number are not on the screen any more.
    fn over(&self, number: u64) {
        let mut slot = self.slot();
        slot.is_up &= slot.number != number;
    }
}

impl Pointing for Board {
    fn show(&self, marks: Vec<Pointed>) -> Result<(), &'static str> {
        let (tell, answer) = mpsc::sync_channel(1);
        let number = self.put(self.slot(), marks, Some(tell));
        match answer.recv_timeout(SHOWN_IN) {
            Ok(shown) => shown,
            Err(mpsc::RecvTimeoutError::Disconnected) => Err("they were taken down again before they were up."),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Nor may they come up later, when nobody speaks of them.
                let slot = self.slot();
                if slot.number == number {
                    self.put(slot, vec![], None);
                }
                Err("the screen did not answer in time.")
            }
        }
    }
    fn clear(&self) {
        let slot = self.slot();
        if slot.is_up {
            self.put(slot, vec![], None);
        }
    }
    fn is_up(&self) -> bool {
        self.slot().is_up
    }
}

/// What whoever works on the tasks gets from the interface.
pub struct Given {
    /// Every stop.
    pub signal: StopSignal,
    /// Every pause.
    pub arbiter: Arbiter,
    /// The user's yes.
    pub approvals: Approvals,
    pub cursor: Arc<dyn Leads>,
    /// For showing the user where something is.
    pub marks: Arc<dyn Pointing>,
    /// For showing what another program does.
    pub guests: Arc<dyn Shows>,
}

/// For other threads: leaves news and wakes the main thread.
#[derive(Clone)]
pub struct Mailbox {
    news: mpsc::Sender<News>,
    wake: Arc<Mutex<Box<dyn Fn() + Send>>>,
    /// Nothing works, but voice is on or marks are up: the stop key ends only those. False in any doubt, because a stop has to
    /// be a stop.
    ends_only_voice: Arc<AtomicBool>,
}

impl Mailbox {
    fn leave(&self, news: News) {
        if self.news.send(news).is_ok() {
            (self.wake.lock().unwrap_or_else(|broken| broken.into_inner()))();
        }
    }

    /// The shortcut or the watchdog has already stopped everything.
    pub fn stopped(&self) {
        self.leave(News::Stopped);
    }

    /// Only for the key that opens Helios does it matter when it comes up again.
    pub fn released(&self, which: Shortcut) {
        if which == Shortcut::Summon {
            self.leave(News::SummonReleased);
        }
    }

    /// Runs on whatever thread the system uses. Stop works right here, the windows follow when they can.
    pub fn pressed(&self, which: Shortcut, stop: &EmergencyStop) {
        if which == Shortcut::Stop && self.ends_only_voice.load(SeqCst) {
            self.leave(News::VoiceEnds);
        } else if which == Shortcut::Stop {
            stop.trigger(StopReason::Hotkey);
            self.stopped();
        } else {
            self.leave(News::Pressed(which));
        }
    }
}

pub struct Model {
    activity: Activity,
    /// Earlier requests, newest first.
    requests: Vec<String>,
    pub arbiter: Arbiter,
    pub signal: StopSignal,
    pub emergency: EmergencyStop,
    /// Where a task waits for the user's yes.
    pub approvals: Approvals,
    /// The card the windows show.
    card: Option<Arc<Card>>,
    pub keys: Option<ShortcutKeys>,
    /// Called when the summon shortcut goes down, with true, and when it comes up again.
    pub on_summon: Option<Box<dyn Fn(bool)>>,
    runner: Option<Arc<dyn Runner>>,
    mailbox: Mailbox,
    news: mpsc::Receiver<News>,
    marks: Arc<Board>,
    /// Marks are to be seen and nothing of Helios needs the stop key, so it takes them down.
    marks_take_stop_key: bool,
    /// What another program does with Helios, as it was last said. Only while no task of Helios runs.
    /// The other programs that are at work or have just been, by connection.
    guests: BTreeMap<u64, Guest>,
    /// Goes up with everything it does, so that an old rest does not end a newer one.
    guest_number: u64,
    guest_lingers: Duration,
    leads: Vec<Lead>,
    waiting: VecDeque<(NewTask, Entry)>,
    /// What the history will say about the task that runs, and since when it runs.
    current: Option<(Entry, Instant)>,
    /// Tasks that are over, for the history.
    finished: Vec<Entry>,
    /// Goes up whenever the tasks that are not over yet change.
    tasks_version: u64,
    /// Where the task that runs writes down its steps.
    progress: Progress,
    /// Numbers the tasks that are not over, downwards, so they are never mistaken for those of the history.
    opened: i32,
    /// How the last task ended, and what is said about it.
    last: Option<(Phase, About)>,
    clock: Box<dyn Fn() -> When>,
    reminders: VecDeque<String>,
    /// The number of the task that runs. News from an earlier one do not count.
    running: Option<u64>,
    started: u64,
    /// From a stop until everything has really ended.
    stopping: Option<Stopping>,
    stops: u64,
    /// How many stops of the arbiter this model has dealt with. If there are more, news of one are still on the way.
    seen_stops: u64,
    stop_limit: Duration,
    /// What the task last said about itself.
    reported: Phase,
    /// What the user has said about the task that runs.
    wish: String,
    /// Set while the bar or a question holds the task: what held it before.
    talk: Option<Option<Hold>>,
    ignores_input: bool,
    voice_is_on: bool,
    voice_ends: bool,
    /// The user spoke to Helios about the task that runs.
    was_spoken: bool,
    /// The task itself was given by voice, not only something added to it.
    began_aloud: bool,
    to_say: Vec<ToSay>,
    /// The last thing Helios told the user and whether that was aloud, for "say that again". Only in memory.
    said: Option<(Phase, bool)>,
}

struct Stopping {
    number: u64,
    parts_are_idle: bool,
    /// What to show at the end.
    last: Phase,
}

impl Model {
    pub fn new(runner: Option<Arc<dyn Runner>>) -> Self {
        Self::with_limit(runner, tunables::STOP_LIMIT)
    }

    fn with_limit(runner: Option<Arc<dyn Runner>>, stop_limit: Duration) -> Self {
        let (sender, news) = mpsc::channel();
        let mailbox = Mailbox { news: sender, wake: Arc::new(Mutex::new(Box::new(|| {}))), ends_only_voice: Arc::default() };
        let (arbiter, signal) = (Arbiter::default(), StopSignal::default());
        let tell = mailbox.clone();
        let approvals = Approvals::new(signal.clone());
        let marks = Arc::new(Board { slot: Mutex::default(), mailbox: mailbox.clone() });
        let (locked, unmarked) = (approvals.clone(), marks.clone());
        arbiter.on_change(move |hold| {
            if hold == Some(Hold::Locked) {
                locked.close(); // nobody sits in front of it any more
                unmarked.clear();
            }
            tell.leave(News::Holds)
        });
        let (tell, prompts) = (mailbox.clone(), approvals.clone());
        approvals.on_change(move || tell.leave(News::Card));
        let emergency = EmergencyStop::new(signal.clone(), arbiter.clone());
        let unmarked = marks.clone();
        emergency.register(StopPart::Prompts, move || {
            prompts.close();
            unmarked.clear();
        });
        Self {
            activity: Activity::default(),
            requests: vec![],
            emergency,
            approvals,
            card: None,
            arbiter,
            signal,
            keys: None,
            on_summon: None,
            runner,
            mailbox,
            news,
            marks,
            marks_take_stop_key: false,
            guests: BTreeMap::new(),
            guest_number: 0,
            guest_lingers: GUEST_LINGERS,
            leads: vec![],
            waiting: VecDeque::new(),
            current: None,
            finished: vec![],
            tasks_version: 0,
            progress: Progress::default(),
            opened: 0,
            last: None,
            clock: Box::new(When::default),
            reminders: VecDeque::new(),
            running: None,
            started: 0,
            stopping: None,
            stops: 0,
            seen_stops: 0,
            stop_limit,
            reported: Phase::Idle,
            wish: String::new(),
            talk: None,
            ignores_input: false,
            voice_is_on: false,
            voice_ends: false,
            was_spoken: false,
            began_aloud: false,
            to_say: vec![],
            said: None,
        }
    }

    pub fn given(&self) -> Given {
        let (signal, arbiter, approvals) = (self.signal.clone(), self.arbiter.clone(), self.approvals.clone());
        Given {
            signal,
            arbiter,
            approvals,
            cursor: Arc::new(Leader(self.mailbox.clone())),
            marks: self.marks.clone(),
            guests: Arc::new(Visitor(self.mailbox.clone())),
        }
    }

    /// The marks a task wants now, if it has said something new. None of them on a screen that is locked, or after a stop.
    pub fn take_marks(&mut self) -> Option<(u64, Vec<Pointed>, Option<Shown>)> {
        let (number, mut marks, mut tell) = self.marks.take()?;
        let held = match self.arbiter.current() {
            Some(Hold::Locked) => Some("the screen is locked."),
            Some(Hold::Stopped) => Some("it was stopped."),
            _ => None,
        };
        if let Some(why) = held {
            marks.clear();
            if let Some(tell) = tell.take() {
                let _ = tell.send(Err(why));
            }
        }
        Some((number, marks, tell))
    }

    /// Those of this number are gone from the screen.
    pub fn marks_over(&mut self, number: u64) {
        self.marks.over(number);
    }

    pub fn clear_marks(&mut self) {
        self.marks.clear();
    }

    /// While marks are to be seen and no task works, the stop key takes them down.
    pub fn set_marks_take_stop_key(&mut self, on: bool) {
        if std::mem::replace(&mut self.marks_take_stop_key, on) != on && !self.works() && self.stopping.is_none() {
            self.free_stop_key();
        }
    }

    pub fn take_leads(&mut self) -> Vec<Lead> {
        std::mem::take(&mut self.leads)
    }

    pub fn mailbox(&self) -> Mailbox {
        self.mailbox.clone()
    }

    /// `wake` runs on any thread and has to make the main thread call `pump` soon.
    pub fn on_news(&self, wake: impl Fn() + Send + 'static) {
        *self.mailbox.wake.lock().unwrap_or_else(|broken| broken.into_inner()) = Box::new(wake);
    }

    pub fn activity(&self) -> &Activity {
        &self.activity
    }
    pub fn requests(&self) -> &[String] {
        &self.requests
    }
    pub fn has_runner(&self) -> bool {
        self.runner.is_some()
    }
    /// Whoever works on the tasks. It needs the signal of this model, so it comes afterwards.
    /// Whoever can read the screen ahead for an order that is being spoken or typed. Nobody while something runs already.
    pub(crate) fn reader(&self) -> Option<Arc<dyn Runner>> {
        self.runner.clone().filter(|_| !self.is_running())
    }

    pub fn set_runner(&mut self, runner: Option<Arc<dyn Runner>>) {
        self.runner = runner;
    }
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
    /// What another program is doing with Helios, as it is shown.
    pub fn guest(&self) -> Option<&str> {
        self.guest_line()
    }
    /// The user is typing to Helios or answers a card, so mouse and keys are not a sign that they took over.
    pub fn ignores_input(&self) -> bool {
        self.ignores_input || self.approvals.is_in_use()
    }
    /// The bar or a dialog holds the task already. A card holds nothing.
    pub fn is_talking(&self) -> bool {
        self.ignores_input
    }
    /// What the user has to decide right now.
    pub fn card(&self) -> Option<&Arc<Card>> {
        self.card.as_ref()
    }
    /// Whether there is a task that can still take something in.
    pub fn takes_additions(&self) -> bool {
        self.is_running() && self.activity.phase.is_running() && self.stopping.is_none() && !self.was_stopped()
    }

    /// What the user wants from the running task, in their own words.
    pub fn wish(&self) -> Option<&str> {
        self.takes_additions().then_some(&self.wish)
    }

    /// Works through the news of the other threads. True if there were any, so the windows have to look again.
    pub fn pump(&mut self) -> bool {
        let mut any = false;
        while let Ok(news) = self.news.try_recv() {
            any = true;
            if let (News::Pressed(_), Some(runner)) = (&news, &self.runner) {
                runner.shortcut();
            }
            match news {
                News::Holds => self.holds_changed(),
                News::Card => self.card_changed(),
                News::Lead(lead) => self.leads.push(lead),
                News::Report(task, phase) if self.running == Some(task) => self.report(phase),
                News::Ended(task) if self.running == Some(task) => self.ended(),
                News::Pressed(Shortcut::Summon) => {
                    if let Some(summon) = &self.on_summon {
                        summon(true);
                    }
                }
                News::SummonReleased => {
                    if let Some(summon) = &self.on_summon {
                        summon(false);
                    }
                }
                News::Pressed(Shortcut::Pause) => self.toggle_pause(),
                News::Pressed(Shortcut::Stop) | News::Stopped => {
                    if self.was_stopped() {
                        self.stopped(Phase::Stopped);
                    }
                }
                News::PartsIdle(stop) => {
                    if let Some(stopping) = self.stopping.as_mut().filter(|s| s.number == stop) {
                        stopping.parts_are_idle = true;
                        self.finish_stop();
                    }
                }
                News::TooLong(stop) => {
                    if self.stopping.as_ref().is_some_and(|s| s.number == stop) && self.activity.phase == Phase::Stopping {
                        self.show(Phase::Failed(Problem::new(ErrorCode::StopIncomplete)));
                    }
                }
                News::VoiceEnds => {
                    self.marks.clear();
                    self.voice_ends |= self.voice_is_on;
                }
                News::Marks => {}
                News::Guest(connection, Some(line)) => self.guest_acts(connection, line),
                News::Guest(connection, None) => self.guest_rests(connection),
                News::GuestOver(connection, number) => self.guest_over(connection, number),
                News::GuestLeft(connection) => self.drop_guest(connection),
                News::Visit(visit) => self.visited(*visit),
                News::Report(..) | News::Ended(_) => {}
            }
        }
        any
    }

    // For the lines beside the answer and at the bottom

    /// The same one as whoever works on the tasks writes into.
    pub fn set_progress(&mut self, progress: Progress) {
        self.progress = progress;
    }

    /// What belongs to what is shown now: the task that runs, or the one whose end is on the screen.
    pub fn about(&self) -> About {
        match &self.current {
            Some((entry, _)) => About { steps: self.progress.trace(), cause: entry.cause() },
            None => self.last.as_ref().filter(|(phase, _)| *phase == self.activity.phase).map(|(_, about)| about.clone()).unwrap_or_default(),
        }
    }

    /// The task that runs, since when, and what it is at.
    pub fn current_task(&self) -> Option<(&Entry, Instant, Doing)> {
        self.current.as_ref().map(|(entry, began)| (entry, *began, self.progress.doing()))
    }

    pub fn waiting_tasks(&self) -> impl Iterator<Item = &Entry> {
        self.waiting.iter().map(|(_, entry)| entry)
    }

    /// One that waits for its turn will not get it.
    pub fn drop_waiting_task(&mut self, id: i32) {
        if let Some(at) = self.waiting.iter().position(|(_, entry)| entry.id == id)
            && let Some((_, entry)) = self.waiting.remove(at)
        {
            self.close(entry, None, &Phase::Stopped);
        }
    }

    // For the history

    /// Says what time it is, for the history.
    pub fn set_clock(&mut self, clock: impl Fn() -> When + 'static) {
        self.clock = Box::new(clock);
    }

    /// What is over since the last time, the oldest first.
    pub fn take_finished(&mut self) -> Vec<Entry> {
        std::mem::take(&mut self.finished)
    }

    /// The tasks that are not over, the one that runs first.
    pub fn open_tasks(&self) -> impl Iterator<Item = &Entry> {
        self.current.iter().map(|(entry, _)| entry).chain(self.waiting.iter().map(|(_, entry)| entry))
    }

    pub fn tasks_version(&self) -> u64 {
        self.tasks_version
    }

    /// Takes it out of what the arrow keys of the bar bring back.
    pub fn forget_request(&mut self, is_it: impl Fn(&str) -> bool) {
        self.requests.retain(|old| !is_it(old));
        // Nobody knows whether the last answer was that task's, and what was deleted must not come back.
        self.forget_said();
        self.forget_typed();
    }

    pub fn forget_requests(&mut self) {
        self.requests.clear();
        self.forget_said();
        self.forget_typed();
    }

    /// "Say that again" has nothing to repeat any more, because what the user has said or heard was deleted.
    pub fn forget_said(&mut self) {
        self.said = None;
    }

    /// Nor does whoever works on tasks keep what stood in a field before it was typed over.
    fn forget_typed(&self) {
        if let Some(runner) = &self.runner {
            runner.forget();
        }
    }

    /// Helios quits. What is not over now never will be.
    pub fn end_tasks(&mut self) {
        if let Some((entry, began)) = self.current.take() {
            self.close(entry, Some(began), &Phase::Stopped);
        }
        self.drop_waiting();
    }

    fn entry(&mut self, request: &NewTask) -> Entry {
        self.opened -= 1;
        Entry {
            id: self.opened,
            when: (self.clock)(),
            spoken: request.origin == TaskOrigin::Spoken,
            request: request.request.clone(),
            app: request.starting_app.as_ref().map(|app| app.name.clone()).unwrap_or_default(),
            ..Entry::default()
        }
    }

    /// A task is over, and `phase` says how.
    fn close(&mut self, mut entry: Entry, began: Option<Instant>, phase: &Phase) {
        let (outcome, answer, code) = match phase {
            Phase::Done(answer) => (Outcome::Done, answer.clone(), ""),
            Phase::NotDone(answer) => (Outcome::NotDone, answer.clone(), ""),
            Phase::Unconfirmed(answer) => (Outcome::NotSure, answer.clone(), ""),
            Phase::Stopped => (Outcome::Stopped, String::new(), ""),
            Phase::Failed(problem) => (Outcome::Failed, problem.message(), problem.code.word()),
            _ => (Outcome::NotSure, String::new(), ""),
        };
        (entry.outcome, entry.answer, entry.code) = (outcome, answer, code.into());
        entry.took_ms = began.map_or(0, |began| began.elapsed().as_millis().try_into().unwrap_or(u64::MAX));
        if began.is_some() {
            entry.steps = self.progress.take_trace();
        }
        self.last = Some((phase.clone(), About { steps: entry.steps.clone(), cause: entry.cause() }));
        self.finished.push(entry);
        self.tasks_version += 1;
    }

    /// Those that waited for their turn will not get one.
    fn drop_waiting(&mut self) {
        for (_, entry) in std::mem::take(&mut self.waiting) {
            self.close(entry, None, &Phase::Stopped);
        }
    }

    // Tasks

    /// A task of its own. It waits if there is one already.
    pub fn send(&mut self, request: NewTask) {
        self.requests.retain(|old| *old != request.request);
        self.requests.insert(0, request.request.clone());
        if self.was_stopped() {
            self.stopped(Phase::Stopped); // the news of it are still on the way
        }
        let entry = self.entry(&request);
        self.tasks_version += 1;
        if self.runner.is_none() {
            let problem = Phase::Failed(Problem::new(ErrorCode::NoModel));
            self.could_say(Reply::Result, &problem, request.origin == TaskOrigin::Spoken);
            self.close(entry, None, &problem);
            self.show(problem);
        } else if self.is_running() || self.stopping.is_some() {
            self.waiting.push_back((request, entry));
            if self.stopping.is_some() {
                self.arbiter.release(Hold::Locked); // ends the pauses from before, not one that comes later, and not the stop
            }
            if self.stopping.is_some() && self.activity.phase != Phase::Stopping {
                self.show(Phase::Failed(Problem::new(ErrorCode::StopIncomplete)));
            }
        } else {
            self.arbiter.release(Hold::Locked); // whoever asks for something wants Helios to go on
            self.start(request, None, entry);
        }
    }

    /// Goes to the running task. If that has ended meanwhile or is being stopped, it is a task of its own.
    pub fn add(&mut self, addition: NewTask) {
        match &self.runner {
            Some(runner) if self.takes_additions() => {
                let is_spoken = addition.origin == TaskOrigin::Spoken;
                let words = addition.request.clone();
                match runner.add(addition) {
                    None => {
                        if let Some((entry, _)) = &mut self.current {
                            entry.request = format!("{}\n{words}", entry.request);
                            self.tasks_version += 1;
                        }
                        self.was_spoken |= is_spoken;
                        self.wish = format!("{}\n{words}", self.wish);
                    }
                    Some(too_late) => self.send(too_late),
                }
            }
            _ => self.send(addition),
        }
    }

    fn start(&mut self, request: NewTask, earlier: Option<Phase>, entry: Entry) {
        let Some(runner) = self.runner.clone() else { return };
        // First the token, then the look: a stop either trips the token or is seen here.
        let token = self.signal.token();
        if self.was_stopped() {
            self.close(entry, None, &Phase::Stopped);
            self.stopped(Phase::Stopped);
            return;
        }
        let aside = self.activity.aside.take().filter(|_| earlier.is_some());
        self.guests.clear(); // the user's own request wins
        self.activity = Activity { earlier, aside, ..Activity::default() };
        self.was_spoken = request.origin == TaskOrigin::Spoken;
        self.began_aloud = self.was_spoken;
        self.wish.clone_from(&request.request);
        self.reported = Phase::Thinking;
        self.show(if self.is_held() { Phase::Paused } else { Phase::Thinking });
        if !self.activity.phase.is_running() {
            let phase = self.activity.phase.clone();
            self.close(entry, None, &phase);
            return; // there is no stop key
        }
        self.progress.start_trace();
        self.current = Some((entry, Instant::now()));
        self.tasks_version += 1;
        self.started += 1;
        let (task, mailbox) = (self.started, self.mailbox.clone());
        self.running = Some(task);
        thread::spawn(move || {
            let tell = mailbox.clone();
            let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runner.run(request, token, &|phase| tell.leave(News::Report(task, phase)))));
            if worked.is_err() {
                mailbox.leave(News::Report(task, Phase::Failed(Problem::new(ErrorCode::Stuck))));
            }
            mailbox.leave(News::Ended(task));
        });
    }

    fn ended(&mut self) {
        self.running = None;
        if self.stopping.is_some() || self.was_stopped() {
            self.marks.clear(); // what it still wanted shown while it was being stopped
        }
        self.approvals.close_own(); // nobody waits for the answer any more. A card of another program is its own.
        self.card = None;
        let ending = match &self.stopping {
            Some(stopping) => stopping.last.clone(),
            None if self.was_stopped() => Phase::Stopped,
            None if self.reported.is_over() => self.reported.clone(),
            None => Phase::Unconfirmed(String::new()),
        };
        if let Some((entry, began)) = self.current.take() {
            self.close(entry, Some(began), &ending);
        }
        if self.stopping.is_some() {
            self.finish_stop();
        } else if self.was_stopped() {
            self.stopped(Phase::Stopped);
        } else {
            let last = if self.reported.is_over() { self.reported.clone() } else { Phase::Unconfirmed(String::new()) };
            self.could_say(Reply::Result, &last, self.was_spoken);
            self.show(last);
            if let Some((next, entry)) = self.waiting.pop_front() {
                self.start(next, Some(self.activity.phase.clone()), entry);
            }
            self.show_reminder();
        }
    }

    pub fn pause(&mut self) {
        if self.is_running() || !self.guests.is_empty() {
            self.arbiter.hold(Hold::Button);
            self.holds_changed();
        }
    }

    /// Also ends the pause after the user took the mouse, and after unlocking the screen.
    pub fn resume(&mut self) {
        // "Go on" is also what is said to a task that waits for the user to sign in.
        // Not while something holds: then the words only end that.
        if let Some(runner) = self.runner.as_ref().filter(|_| !self.is_held() && self.takes_additions()) {
            runner.go_on();
        }
        self.let_go(Hold::Locked);
    }

    /// First the stop key, then the task: whoever waits for the end of the pause acts in the same moment.
    fn let_go(&mut self, hold: Hold) {
        if (self.is_running() || !self.guests.is_empty()) && self.stopping.is_none() && !self.was_stopped() {
            self.mailbox.ends_only_voice.store(false, SeqCst);
            if let Some(Err(problem)) = self.keys.as_mut().map(ShortcutKeys::arm_stop) {
                self.emergency.trigger(StopReason::Button);
                self.stopped(Phase::Failed(problem));
                return;
            }
            self.arbiter.release(hold);
            if self.is_held() {
                self.free_stop_key(); // still paused, so the user needs the key
            }
        } else {
            self.arbiter.release(hold);
        }
        self.holds_changed();
        // Their time to be gone begins again now that nothing holds.
        let resting: Vec<u64> = self.guests.iter().filter(|(_, guest)| guest.is_resting).map(|(connection, _)| *connection).collect();
        resting.into_iter().for_each(|connection| self.guest_rests(connection));
    }

    pub fn toggle_pause(&mut self) {
        if self.activity.phase == Phase::Paused { self.resume() } else { self.pause() }
    }

    pub fn stop(&mut self) {
        self.stop_because(StopReason::Button);
    }

    /// Also while a stop has not ended yet: something may be waiting for that.
    pub fn can_stop(&self) -> bool {
        self.is_running() || self.stopping.is_some() || !self.guests.is_empty()
    }

    pub fn stop_because(&mut self, reason: StopReason) {
        if self.can_stop() {
            self.emergency.trigger(reason);
            self.stopped(Phase::Stopped);
        }
    }

    /// As if a task had just ended and its stop had not.
    #[cfg(test)]
    pub fn stopping_for_tests(&mut self) {
        self.emergency.trigger(StopReason::Button);
        self.stopped(Phase::Stopped);
    }

    /// A stop has come that this model has not dealt with.
    fn was_stopped(&self) -> bool {
        self.arbiter.stops() != self.seen_stops
    }

    /// Everything has been told to stop. Waits until it really has, then shows `last`. A stop during a stop begins the
    /// waiting again.
    fn stopped(&mut self, last: Phase) {
        self.drop_waiting();
        self.guests.clear();
        self.to_say.clear();
        self.seen_stops = self.arbiter.stops();
        let last = self.stopping.take().map_or(last, |stopping| stopping.last);
        self.stops += 1;
        let (number, limit) = (self.stops, self.stop_limit);
        self.stopping = Some(Stopping { number, parts_are_idle: false, last });
        self.show(Phase::Stopping);
        let (emergency, mailbox) = (self.emergency.clone(), self.mailbox.clone());
        thread::spawn(move || {
            if !emergency.confirmed(limit) {
                mailbox.leave(News::TooLong(number));
                while !emergency.confirmed(Duration::from_secs(60)) {}
            }
            mailbox.leave(News::PartsIdle(number));
        });
        let mailbox = self.mailbox.clone();
        thread::spawn(move || {
            thread::sleep(limit);
            mailbox.leave(News::TooLong(number));
        });
    }

    fn finish_stop(&mut self) {
        if self.is_running() || !self.stopping.as_ref().is_some_and(|s| s.parts_are_idle) {
            return;
        }
        if !self.arbiter.end_stop(self.seen_stops) {
            self.stopped(Phase::Stopped); // another one came in this moment
            return;
        }
        let Some(stopping) = self.stopping.take() else { return };
        if let Some((next, entry)) = self.waiting.pop_front() {
            self.start(next, None, entry);
        } else if self.activity.phase != Phase::Idle {
            self.show(stopping.last);
        }
    }

    /// Takes the last message away, unless something is still going on.
    pub fn clear(&mut self) {
        if self.activity.phase.is_over() && self.stopping.is_none() && !self.is_running() {
            (self.activity.earlier, self.activity.aside) = (None, None);
            self.show(Phase::Idle);
            self.show_reminder();
        }
    }

    /// A timer is over. It is shown at once, or right after the task that runs.
    pub fn remind(&mut self, about: String) {
        self.reminders.push_back(about);
        self.show_reminder();
    }

    fn show_reminder(&mut self) {
        let is_free = !self.is_running() && self.guests.is_empty() && self.stopping.is_none() && !matches!(self.activity.phase, Phase::Reminder(_));
        if is_free && let Some(about) = self.reminders.pop_front() {
            let earlier = Some(self.activity.phase.clone())
                .filter(|phase| matches!(phase, Phase::Done(_) | Phase::Unconfirmed(_) | Phase::NotDone(_) | Phase::Failed(_)));
            let aside = self.activity.aside.take();
            self.activity = Activity { earlier, aside, ..Activity::default() };
            let reminder = Phase::Reminder(about);
            self.could_say(Reply::Result, &reminder, false);
            self.show(reminder);
        }
    }

    /// Something the user should know although there is no task.
    pub fn tell(&mut self, problem: Problem) {
        if !self.guests.is_empty() {
            self.activity.aside = Some(problem); // the stop key stays with Helios
        } else if !self.is_running() {
            self.last = None;
            self.show(Phase::Failed(problem));
        }
    }

    /// The same if there may be a task or an answer. That stays where it is.
    pub fn tell_aside(&mut self, problem: Problem) {
        if self.activity.phase == Phase::Idle {
            self.show(Phase::Failed(problem));
        } else if self.activity.phase != Phase::Failed(problem.clone()) {
            self.activity.aside = Some(problem);
        }
    }

    /// It works again.
    pub fn forget_aside(&mut self) {
        self.activity.aside = None;
    }

    // Voice

    /// The user spoke to Helios about the task that runs.
    pub fn was_spoken(&self) -> bool {
        self.was_spoken
    }

    /// Only then may a spoken yes allow something, and only as long as that very task runs.
    pub fn began_aloud(&self) -> bool {
        self.began_aloud && self.is_running()
    }

    fn could_say(&mut self, what: Reply, phase: &Phase, was_spoken: bool) {
        let simply = match phase {
            Phase::Failed(problem) => problem.aloud(),
            Phase::Unconfirmed(text) if text.trim().is_empty() => "I think it worked, but I am not sure.".into(),
            _ => phase.text(),
        };
        // What it is doing is old news a moment later.
        if what != Reply::Progress {
            self.said = Some((phase.clone(), was_spoken));
        }
        self.to_say.push(ToSay { what, words: phase.text(), simply, was_spoken });
    }

    /// An answer that no task has given, so that it can be heard again like any other.
    pub fn has_answered_beside(&mut self, answer: &str) {
        self.said = Some((Phase::Done(answer.into()), true));
    }

    /// "Say that again": the last thing Helios told the user, on the screen and aloud. No task, and nothing of it is kept.
    /// It is said aloud if it was then, or if the user asks by voice now.
    pub fn say_again(&mut self, asked_aloud: bool) {
        let said = self.said.clone();
        let (phase, was_spoken) = said.clone().unwrap_or_else(|| (Phase::Done(crate::words::NOTHING_SAID.into()), false));
        self.could_say(Reply::Result, &phase, was_spoken || asked_aloud);
        self.said = said;
        // What runs keeps its place, and this stands above it.
        if self.is_running() || self.stopping.is_some() || !self.guests.is_empty() {
            self.activity.earlier = Some(phase);
        } else {
            self.show(phase);
        }
    }

    /// What came since the last time, also if something newer is on the screen already.
    pub fn take_to_say(&mut self) -> Vec<ToSay> {
        std::mem::take(&mut self.to_say)
    }

    /// While voice is on, the stop key belongs to Helios. It stops the task that works. If none does, it ends only voice.
    pub fn set_voice(&mut self, on: bool) {
        if std::mem::replace(&mut self.voice_is_on, on) != on && !self.works() && self.stopping.is_none() {
            self.free_stop_key();
        }
    }

    /// The user pressed the stop key to end voice.
    pub fn take_voice_end(&mut self) -> bool {
        std::mem::take(&mut self.voice_ends)
    }

    /// Nothing works, so the key is not needed for a stop.
    fn free_stop_key(&mut self) {
        let Some(keys) = &mut self.keys else { return };
        // A task that is paused is still there to be stopped, so for it the marks do not count.
        let is_for_marks = self.marks_take_stop_key && self.running.is_none() && self.guests.is_empty();
        // If another app has the key, voice still ends with the corner and the menu, and marks by themselves.
        let is_for_less = (self.voice_is_on || is_for_marks) && keys.arm_stop().is_ok();
        self.mailbox.ends_only_voice.store(is_for_less, SeqCst);
        if !is_for_less {
            keys.disarm_stop();
        }
    }

    fn works(&self) -> bool {
        works(&self.activity.phase)
    }

    /// For the settings. A task that is left without a stop key ends.
    pub fn change_key(&mut self, which: Shortcut, new: helios_core::settings::Keys) -> helios_core::Result<()> {
        let Some(keys) = &mut self.keys else { return Err(Problem::new(ErrorCode::Unsupported)) };
        let changed = keys.change(which, new);
        let (holds, problem) = (keys.holds_stop(), keys.problem(Shortcut::Stop).cloned());
        let works = (self.is_running() || !self.guests.is_empty()) && self.works() && self.stopping.is_none();
        if works && !holds {
            self.emergency.trigger(StopReason::Button);
            self.stopped(Phase::Failed(problem.unwrap_or(Problem::new(ErrorCode::ShortcutTaken))));
        }
        changed
    }

    // While the user is busy with Helios

    pub fn bar_opened(&mut self) {
        self.ignores_input = true;
        self.waits_for_the_bar();
    }

    /// Whatever acts would type into the bar or take the keyboard from it.
    fn waits_for_the_bar(&mut self) {
        if (self.is_running() || !self.guests.is_empty()) && self.talk.is_none() {
            self.talk = Some(self.arbiter.current());
            self.arbiter.hold(Hold::Button);
            self.holds_changed();
        }
    }

    /// Sending is a wish to go on. Closing ends only the pause the bar made itself.
    pub fn bar_closed(&mut self, sent: bool) {
        self.ignores_input = false;
        let Some(before) = self.talk.take() else { return };
        if sent {
            self.resume();
        } else if before.is_none() {
            self.let_go(Hold::Button);
        } else {
            self.holds_changed();
        }
    }

    /// Quitting in the middle of a task asks first. True if there is something to ask. Then the task waits, so that Escape
    /// answers the question and stops nothing. If the user stays, call `bar_closed(false)`.
    pub fn asks_before_quitting(&mut self) -> bool {
        if self.is_running() {
            self.bar_opened();
        }
        self.is_running()
    }

    // Another program

    /// Shown like work of Helios, with the stop key. While a task of Helios runs or a stop is under way it says nothing.
    fn guest_acts(&mut self, connection: u64, line: String) {
        if self.running.is_some() || self.stopping.is_some() || self.was_stopped() {
            return;
        }
        // The user has unlocked the screen and nothing of Helios waits behind that hold. Left there it would close every card of the
        // program at once, with no button to end it. A lock during its work is the user's to end, with Continue.
        if self.guests.is_empty() && self.arbiter.current() == Some(Hold::Locked) && !self.arbiter.is_locked() {
            self.arbiter.release(Hold::Locked);
        }
        // So that the next stop is told again to whoever listens for it.
        let _ = self.signal.token();
        self.guest_number += 1;
        self.guests.insert(connection, Guest { line, number: self.guest_number, is_resting: false });
        // It has come while the user was writing to Helios.
        if self.ignores_input {
            self.waits_for_the_bar();
        }
        self.holds_changed();
    }

    /// No call of this connection runs any more.
    fn guest_rests(&mut self, connection: u64) {
        let Some(guest) = self.guests.get_mut(&connection) else { return };
        guest.is_resting = true;
        let number = guest.number;
        self.holds_changed();
        if self.guest_lingers.is_zero() {
            return self.guest_over(connection, number);
        }
        let (mailbox, lingers) = (self.mailbox.clone(), self.guest_lingers);
        thread::spawn(move || {
            thread::sleep(lingers);
            mailbox.leave(News::GuestOver(connection, number));
        });
    }

    fn guest_over(&mut self, connection: u64, number: u64) {
        // A pause of the user stays until they go on, or until the program has left: its next call waits for that too.
        let is_over = self.guests.get(&connection).is_some_and(|guest| guest.number == number && guest.is_resting);
        if is_over && !self.is_held() {
            self.drop_guest(connection);
        }
    }

    fn drop_guest(&mut self, connection: u64) {
        if self.guests.remove(&connection).is_none() {
            return;
        }
        if !self.guests.is_empty() {
            return self.holds_changed();
        }
        if self.running.is_none() && self.stopping.is_none() && !self.was_stopped() {
            // Nothing is left to go on, so no pause of it stays behind.
            self.arbiter.release(Hold::User);
            self.show(Phase::Idle);
        }
    }

    /// What is shown of them: the newest that is at work, else the newest.
    fn guest_line(&self) -> Option<&str> {
        self.guests.values().max_by_key(|guest| (!guest.is_resting, guest.number)).map(|guest| guest.line.as_str())
    }

    /// One entry in the history for one connection. Nothing the program has chosen stands where a wish of the user stands, from where
    /// it could be asked again.
    fn visited(&mut self, visit: Visit) {
        self.opened -= 1;
        self.finished.push(Entry {
            id: self.opened,
            when: (self.clock)(),
            request: "Another program used Helios".into(),
            outcome: Outcome::Done,
            took_ms: visit.took.as_millis().try_into().unwrap_or(u64::MAX),
            steps: visit.steps,
            started_by: Some(Cause::Program(visit.name)),
            ..Entry::default()
        });
        self.tasks_version += 1;
    }

    // Showing

    /// A sentence of the user lets the action in progress finish, so it does not show as a pause.
    fn is_held(&self) -> bool {
        self.arbiter.current().is_some_and(|hold| hold != Hold::Voice)
    }

    fn holds_changed(&mut self) {
        if let Some(line) = self.guest_line().map(String::from) {
            if self.stopping.is_none() && self.arbiter.current() != Some(Hold::Stopped) {
                self.show(self.present(Phase::Helper(line)));
            }
            return;
        }
        if self.is_running() && self.activity.phase.is_running() && self.stopping.is_none() && self.arbiter.current() != Some(Hold::Stopped) {
            self.show(self.present(self.reported.clone()));
        }
    }

    fn card_changed(&mut self) {
        if self.arbiter.current() == Some(Hold::Locked) {
            self.approvals.close(); // it opened in the moment in which the screen was locked
        }
        self.card = self.approvals.card();
        self.holds_changed();
    }

    /// What the user has to know is more important than what the task says about itself.
    fn present(&self, reported: Phase) -> Phase {
        if self.is_held() {
            Phase::Paused
        } else if self.card.is_some() {
            Phase::WaitingForUser
        } else {
            reported
        }
    }

    fn report(&mut self, phase: Phase) {
        // After a stop only `stopped` says how it went on.
        if self.stopping.is_none() && self.arbiter.current() != Some(Hold::Stopped) {
            self.reported = phase.clone();
            if let (Phase::Reading(app), Some((entry, _))) = (&phase, &mut self.current) {
                entry.app.clone_from(app);
            }
            // How it ended is shown when it really has. Until then it can be stopped.
            if !phase.is_over() {
                if let Phase::Saying(_) = &phase {
                    self.could_say(Reply::Progress, &phase, self.was_spoken);
                }
                self.show(self.present(phase));
            }
        }
    }

    fn show(&mut self, phase: Phase) {
        if phase == self.activity.phase {
            return;
        }
        // The stop key belongs to Helios only while it works. When it is paused, the user is in control and needs the key.
        let works = works(&phase);
        if works {
            self.mailbox.ends_only_voice.store(false, SeqCst);
        }
        if let Some(keys) = &mut self.keys {
            if works {
                if let Err(problem) = keys.arm_stop() {
                    let reason = Phase::Failed(problem);
                    // Nobody may act without a stop key, whether a task or another program.
                    if self.is_running() || !self.guests.is_empty() {
                        self.emergency.trigger(StopReason::Button);
                        self.stopped(reason);
                    } else {
                        self.drop_waiting();
                        self.show(reason);
                    }
                    return;
                }
            } else if phase != Phase::Stopping {
                self.free_stop_key();
            }
        }
        if let Phase::Saying(words) = &phase {
            self.activity.recent.push(words.clone());
        }
        self.activity.phase = phase;
    }
}

/// Helios does something by itself, which the stop key has to end.
fn works(phase: &Phase) -> bool {
    phase.is_running() && *phase != Phase::Paused && *phase != Phase::Stopping
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use helios_actions::{Assessment, Category, Level};
    use helios_agent::{Attachment, AttachmentKind, Brain, Request};
    use helios_core::{Settings, StopToken, id::TaskId};
    use helios_platform::AppId;
    use helios_test::FakeShortcuts;
    use std::{sync::Condvar, time::Instant};

    /// Works on a task until the test lets it end, whatever Helios says.
    #[derive(Default)]
    struct Script {
        started: Mutex<Vec<NewTask>>,
        added: Mutex<Vec<NewTask>>,
        words: Mutex<VecDeque<Option<Phase>>>,
        changed: Condvar,
        tokens: Mutex<Vec<StopToken>>,
        /// It has said its last word, and the news of that is still on the way.
        is_over: std::sync::atomic::AtomicBool,
        /// How often it was told to go on.
        went_on: std::sync::atomic::AtomicUsize,
        /// How often it was told to forget what it holds of the user's texts.
        forgot: std::sync::atomic::AtomicUsize,
    }
    impl Script {
        fn say(&self, phase: Phase) {
            self.words.lock().unwrap().push_back(Some(phase));
            self.changed.notify_all();
        }
        fn finish(&self, phase: Option<Phase>) {
            let mut words = self.words.lock().unwrap();
            words.extend(phase.map(Some));
            words.push_back(None);
            self.changed.notify_all();
        }
        fn requests(&self) -> Vec<String> {
            self.started.lock().unwrap().iter().map(|task| task.request.clone()).collect()
        }
    }
    impl Runner for Script {
        fn shortcut(&self) {}
        fn hears(&self, _: &str) {}
        fn read_ahead(&self, _: Option<&helios_platform::App>, _: &dyn Fn() -> bool) {}
        fn run(&self, task: NewTask, stop: StopToken, report: &dyn Fn(Phase)) {
            self.tokens.lock().unwrap().push(stop);
            self.started.lock().unwrap().push(task);
            let mut words = self.words.lock().unwrap();
            loop {
                match words.pop_front() {
                    Some(Some(phase)) => report(phase),
                    Some(None) => return,
                    None => words = self.changed.wait(words).unwrap(),
                }
            }
        }
        fn add(&self, addition: NewTask) -> Option<NewTask> {
            if self.is_over.load(std::sync::atomic::Ordering::SeqCst) {
                return Some(addition);
            }
            self.added.lock().unwrap().push(addition);
            None
        }
        fn go_on(&self) {
            self.went_on.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        fn forget(&self) {
            self.forgot.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[test]
    fn go_on_reaches_the_running_task() {
        let mut b = Bench::working();
        b.model.resume();
        assert_eq!(b.script.went_on.load(std::sync::atomic::Ordering::SeqCst), 1);
        b.model.pause();
        b.model.resume();
        assert_eq!(b.script.went_on.load(std::sync::atomic::Ordering::SeqCst), 1, "that only ended the pause");
        b.script.finish(None);
    }

    #[test]
    fn deleted_history_is_forgotten_by_whoever_works_on_tasks_too() {
        let mut b = Bench::working();
        b.model.forget_request(|_| true);
        b.model.forget_requests();
        assert_eq!(b.script.forgot.load(std::sync::atomic::Ordering::SeqCst), 2);
        b.script.finish(None);
    }

    struct Bench {
        model: Model,
        script: Arc<Script>,
        system: FakeShortcuts,
    }
    fn stop_key() -> helios_core::settings::Keys {
        (keys::STOP.fallback)()
    }

    impl Bench {
        fn with_limit(limit: Duration) -> Self {
            let (script, system) = (Arc::new(Script::default()), FakeShortcuts::default());
            let mut model = Model::with_limit(Some(script.clone()), limit);
            let (mailbox, emergency) = (model.mailbox(), model.emergency.clone());
            let settings = Settings::open(&std::env::temp_dir().join(helios_core::id::TaskId::new().0));
            let mut keys =
                ShortcutKeys::new(
                    Box::new(system.clone()),
                    settings,
                    move |which, down| {
                        if down { mailbox.pressed(which, &emergency) } else { mailbox.released(which) }
                    },
                );
            keys.start();
            model.keys = Some(keys);
            Self { model, script, system }
        }
        fn new() -> Self {
            Self::with_limit(Duration::from_secs(3))
        }
        /// With a task that is being worked on.
        fn working() -> Self {
            let mut bench = Self::new();
            bench.begin();
            bench
        }
        fn begin(&mut self) {
            self.model.send(NewTask::new("first"));
            self.until(|b| b.script.requests().len() == 1);
        }
        #[track_caller]
        fn until(&mut self, wanted: impl Fn(&Self) -> bool) {
            let end = Instant::now() + Duration::from_secs(3);
            while !wanted(self) {
                assert!(Instant::now() < end, "still {:?}", self.model.activity);
                thread::sleep(Duration::from_millis(1));
                self.model.pump();
            }
        }
        #[track_caller]
        fn until_phase(&mut self, phase: Phase) {
            self.until(|b| b.model.activity.phase == phase);
        }
        fn settle(&mut self) {
            thread::sleep(Duration::from_millis(40));
            self.model.pump();
        }
        fn hold(&self) -> Option<Hold> {
            self.model.arbiter.current()
        }
        fn phase(&self) -> &Phase {
            &self.model.activity.phase
        }
        fn armed(&self) -> bool {
            self.system.has(stop_key())
        }
    }
    fn done(text: &str) -> Phase {
        Phase::Done(text.into())
    }

    /// Another program, as the seats tell of it.
    impl Bench {
        fn guest() -> (Self, Arc<dyn Shows>) {
            let mut bench = Self::new();
            bench.model.guest_lingers = Duration::ZERO;
            let shows = bench.model.given().guests;
            (bench, shows)
        }
        fn acts(&mut self, shows: &Arc<dyn Shows>) {
            shows.acting(1, Some("tool is using Helios: looking at Notes".into()));
            self.model.pump();
        }
    }

    #[test]
    fn while_another_program_acts_it_is_shown_and_the_stop_key_ends_it() {
        let (mut bench, shows) = Bench::guest();
        assert!(!bench.armed());
        bench.acts(&shows);
        assert_eq!(*bench.phase(), Phase::Helper("tool is using Helios: looking at Notes".into()));
        assert!(bench.armed() && bench.model.can_stop());
        let (signal, ended) = (bench.model.given().signal, Arc::new(AtomicBool::new(false)));
        let told = ended.clone();
        let _hears = signal.on_trip(move |_| told.store(true, SeqCst));
        bench.system.press(stop_key());
        bench.until_phase(Phase::Stopped);
        assert!(ended.load(SeqCst), "whoever listens for a stop hears of it");
        assert!(!bench.model.can_stop());
    }

    #[test]
    fn it_does_nothing_while_the_user_writes_to_helios() {
        let (mut bench, shows) = Bench::guest();
        bench.model.bar_opened();
        assert!(bench.hold().is_none(), "nothing acts yet");
        bench.acts(&shows);
        assert_eq!(bench.hold(), Some(Hold::Button));
        bench.model.bar_closed(false);
        assert!(bench.hold().is_none(), "and then it goes on");
    }

    #[test]
    fn a_second_stop_is_heard_as_well() {
        let (mut bench, shows) = Bench::guest();
        let (signal, ends) = (bench.model.given().signal, Arc::new(Mutex::new(0)));
        let told = ends.clone();
        let _hears = signal.on_trip(move |_| *told.lock().unwrap() += 1);
        for _ in 0..2 {
            bench.until(|b| !b.model.can_stop());
            bench.acts(&shows);
            bench.model.stop();
        }
        assert_eq!(*ends.lock().unwrap(), 2);
    }

    #[test]
    fn when_it_is_done_nothing_is_left_of_it() {
        let (mut bench, shows) = Bench::guest();
        bench.acts(&shows);
        bench.model.pause();
        assert_eq!(*bench.phase(), Phase::Paused);
        bench.model.resume();
        assert!(matches!(bench.phase(), Phase::Helper(_)) && bench.armed());
        shows.acting(1, None);
        bench.until_phase(Phase::Idle);
        assert!(!bench.armed() && !bench.model.can_stop() && bench.hold().is_none());
    }

    /// As with a task: the one who took the mouse says when it goes on.
    #[test]
    fn a_pause_of_the_user_does_not_end_by_itself() {
        let (mut bench, shows) = Bench::guest();
        bench.acts(&shows);
        bench.model.arbiter.hold(Hold::User);
        shows.acting(1, None);
        bench.settle();
        assert_eq!((bench.phase(), bench.hold()), (&Phase::Paused, Some(Hold::User)));
        assert!(bench.model.can_stop());
        bench.model.resume();
        bench.until_phase(Phase::Idle);
        assert!(bench.hold().is_none() && !bench.model.can_stop());
    }

    #[test]
    fn a_pause_ends_when_the_program_has_left() {
        let (mut bench, shows) = Bench::guest();
        bench.acts(&shows);
        bench.model.arbiter.hold(Hold::User);
        shows.acting(1, None);
        shows.left(1);
        bench.until_phase(Phase::Idle);
        assert!(bench.hold().is_none() && !bench.model.can_stop());
    }

    /// A lock that is over would else close every card of the program at once.
    #[test]
    fn what_a_lock_left_behind_does_not_hold_the_next_program() {
        let (mut bench, shows) = Bench::guest();
        bench.model.arbiter.session(true);
        bench.model.arbiter.session(false);
        bench.acts(&shows);
        assert!(matches!(bench.phase(), Phase::Helper(_)) && bench.hold().is_none(), "{:?}", bench.phase());
    }

    fn two_act(bench: &mut Bench, shows: &Arc<dyn Shows>) {
        bench.acts(shows);
        shows.acting(2, Some("other is using Helios: waiting".into()));
        bench.model.pump();
    }

    #[test]
    fn one_program_that_rests_or_leaves_does_not_take_the_stop_key_from_another() {
        let ways: [fn(&Arc<dyn Shows>); 2] = [
            |shows| shows.acting(1, None),
            |shows| {
                shows.acting(1, None);
                shows.left(1);
            },
        ];
        for ends in ways {
            let (mut bench, shows) = Bench::guest();
            two_act(&mut bench, &shows);
            ends(&shows);
            bench.settle();
            assert_eq!(*bench.phase(), Phase::Helper("other is using Helios: waiting".into()));
            assert!(bench.armed() && bench.model.can_stop());
            bench.system.press(stop_key());
            bench.until_phase(Phase::Stopped);
        }
    }

    #[test]
    fn a_pause_still_holds_for_the_program_that_goes_on() {
        let (mut bench, shows) = Bench::guest();
        two_act(&mut bench, &shows);
        bench.model.arbiter.hold(Hold::User);
        shows.acting(1, None);
        shows.left(1);
        bench.settle();
        assert_eq!((bench.phase(), bench.hold()), (&Phase::Paused, Some(Hold::User)));
        assert!(bench.model.can_stop());
    }

    #[test]
    fn no_other_program_acts_without_a_stop_key() {
        let (mut bench, shows) = Bench::guest();
        let (signal, ended) = (bench.model.given().signal, Arc::new(AtomicBool::new(false)));
        let told = ended.clone();
        let _hears = signal.on_trip(move |_| told.store(true, SeqCst));
        bench.system.taken.borrow_mut().insert(stop_key());
        bench.acts(&shows);
        assert!(ended.load(SeqCst) && bench.model.guest().is_none(), "nothing of it may go on");
        bench.until_phase(taken());
    }

    #[test]
    fn a_message_does_not_give_the_stop_key_back_while_a_program_acts() {
        let (mut bench, shows) = Bench::guest();
        bench.acts(&shows);
        bench.model.tell(Problem::new(ErrorCode::Stuck));
        assert!(matches!(bench.phase(), Phase::Helper(_)) && bench.armed(), "{:?}", bench.phase());
    }

    /// Marks alone may take the key. A program that is paused is still there to be stopped, so for it they do not count.
    #[test]
    fn marks_do_not_take_the_stop_key_from_a_paused_program() {
        let (mut bench, shows) = Bench::guest();
        bench.acts(&shows);
        bench.model.pause();
        bench.model.set_marks_take_stop_key(true);
        assert!(!bench.armed(), "as with a paused task, the key is the user's and no mark's");
        assert!(bench.model.can_stop());
    }

    #[test]
    fn the_users_own_task_takes_the_place_of_another_program() {
        let (mut bench, shows) = Bench::guest();
        bench.acts(&shows);
        bench.begin();
        bench.acts(&shows);
        shows.acting(1, None);
        bench.settle();
        assert_eq!(*bench.phase(), Phase::Thinking);
        assert!(bench.model.guest().is_none() && bench.armed());
    }

    #[test]
    fn a_connection_is_one_line_of_the_history_and_nothing_of_the_program_is_a_wish_there() {
        let (mut bench, shows) = Bench::guest();
        shows.visited(Visit { name: "delete my files".into(), began: std::time::SystemTime::now(), took: Duration::from_secs(2), steps: vec![] });
        bench.model.pump();
        let lines = bench.model.take_finished();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].request, "Another program used Helios");
        assert_eq!(lines[0].cause(), Some(Cause::Program("delete my files".into())));
    }

    fn told(model: &mut Model) -> Vec<(String, Outcome, String)> {
        model.take_finished().into_iter().map(|one| (one.request, one.outcome, one.answer)).collect()
    }

    /// Every way a task can end leaves exactly one line for the history.
    #[test]
    fn every_task_is_told_to_the_history_once() {
        let mut bench = Bench::working();
        let entry = |request: &str, outcome, answer: &str| (request.to_string(), outcome, answer.to_string());
        assert_eq!(bench.model.open_tasks().map(|one| one.request.as_str()).collect::<Vec<_>>(), ["first"]);
        bench.model.send(NewTask::new("second"));
        bench.script.finish(Some(Phase::Unconfirmed("maybe".into())));
        bench.until(|b| b.script.requests().len() == 2);
        assert_eq!(told(&mut bench.model), [entry("first", Outcome::NotSure, "maybe")]);
        bench.model.add(NewTask { origin: TaskOrigin::Spoken, ..NewTask::new("and more") });
        bench.script.say(Phase::Reading("TextEdit".into()));
        bench.until_phase(Phase::Reading("TextEdit".into()));
        bench.model.send(NewTask::new("third"));
        bench.model.stop();
        assert_eq!(told(&mut bench.model), [entry("third", Outcome::Stopped, "")], "it never began");
        bench.script.finish(Some(done("too late")));
        bench.until_phase(Phase::Stopped);
        let finished = bench.model.take_finished();
        assert_eq!(finished.len(), 1);
        assert_eq!(
            (finished[0].request.as_str(), finished[0].outcome, finished[0].answer.as_str(), finished[0].app.as_str(), finished[0].spoken),
            ("second\nand more", Outcome::Stopped, "", "TextEdit", false)
        );
        bench.model.send(NewTask::new("fourth"));
        bench.until(|b| b.script.requests().len() == 3);
        bench.script.finish(Some(Phase::Failed(Problem::new(ErrorCode::Stuck))));
        bench.until(|b| !b.model.is_running());
        let failed = bench.model.take_finished().remove(0);
        assert_eq!((failed.outcome, failed.code.as_str(), failed.answer.as_str()), (Outcome::Failed, "stuck", "Helios is stuck."));
        // Quitting in the middle of one.
        bench.model.send(NewTask::new("fifth"));
        bench.model.send(NewTask::new("sixth"));
        bench.model.end_tasks();
        assert_eq!(told(&mut bench.model), [entry("fifth", Outcome::Stopped, ""), entry("sixth", Outcome::Stopped, "")]);
        bench.script.finish(Some(done("after all")));
        bench.until(|b| !b.model.is_running());
        assert!(bench.model.take_finished().is_empty() && bench.model.open_tasks().next().is_none());

        let mut alone = Model::new(None);
        alone.send(NewTask::new("no model"));
        assert_eq!(alone.take_finished()[0].code, "no_model");
    }

    #[test]
    fn without_a_model_it_says_so() {
        let mut model = Model::new(None);
        model.send(NewTask::new("x"));
        assert_eq!(model.activity.phase, Phase::Failed(Problem::new(ErrorCode::NoModel)));
    }

    /// Something has to happen on the screen when Return is pressed, not only when the model answers.
    #[test]
    fn shows_at_once_that_it_works() {
        let mut b = Bench::new();
        b.model.send(NewTask::new("x"));
        assert_eq!(*b.phase(), Phase::Thinking);
        b.script.finish(None);
    }

    #[test]
    fn pause_and_continue() {
        let mut b = Bench::working();
        b.model.pause();
        assert!(*b.phase() == Phase::Paused && b.hold() == Some(Hold::Button));
        b.script.say(Phase::Saying("clicking".into()));
        b.settle();
        assert_eq!(*b.phase(), Phase::Paused, "news from the task do not hide the pause");
        b.model.resume();
        assert!(b.hold().is_none() && *b.phase() == Phase::Saying("clicking".into()));
        b.script.finish(Some(done("ok")));
    }

    /// Grabbing the mouse and locking the screen pause without anybody pressing a button of Helios.
    #[test]
    fn a_hold_from_elsewhere_shows_as_paused() {
        for reason in [Hold::User, Hold::Locked] {
            let mut b = Bench::working();
            let arbiter = b.model.arbiter.clone();
            thread::spawn(move || arbiter.hold(reason));
            b.until_phase(Phase::Paused);
            b.model.resume();
            assert_eq!(*b.phase(), Phase::Thinking);
            b.script.finish(None);
        }
    }

    /// Nobody asked this task to go on, so it waits. But it has to say so.
    #[test]
    fn a_waiting_task_keeps_the_pause_and_shows_it() {
        let mut b = Bench::working();
        b.model.send(NewTask::new("second"));
        b.model.arbiter.session(true);
        b.script.finish(Some(done("1")));
        b.until(|b| b.script.requests().len() == 2);
        assert!(*b.phase() == Phase::Paused && b.hold() == Some(Hold::Locked));
        b.model.arbiter.session(false);
        b.model.resume();
        assert!(*b.phase() == Phase::Thinking && b.hold().is_none());
        b.script.finish(None);
    }

    /// Whoever sends a request wants it done, whatever was paused before.
    #[test]
    fn pause_then_stop_then_a_new_request() {
        let mut b = Bench::working();
        b.model.pause();
        b.model.stop();
        b.script.finish(None);
        b.until_phase(Phase::Stopped);
        assert_eq!(b.hold(), Some(Hold::Button), "the stop is over, the pause is not");
        b.model.send(NewTask::new("second"));
        assert!(b.hold().is_none() && *b.phase() == Phase::Thinking);
        b.until(|b| b.script.requests().len() == 2);
        b.script.finish(None);
    }

    #[test]
    fn stop_says_stopped_only_when_all_is_idle() {
        let mut b = Bench::working();
        b.model.stop();
        assert!(b.hold() == Some(Hold::Stopped) && *b.phase() == Phase::Stopping);
        b.settle();
        assert_eq!(*b.phase(), Phase::Stopping, "the task has not ended yet");
        assert!(b.model.signal.is_tripped(b.script.tokens.lock().unwrap()[0]), "but it has been told to");
        b.script.finish(Some(done("too late")));
        b.until_phase(Phase::Stopped);
        assert_eq!(b.hold(), None);
    }

    /// The task has ended, but the sound still plays or an engine still works.
    #[test]
    fn stop_waits_for_every_part() {
        let mut b = Bench::working();
        let busy = Arc::new(Mutex::new(()));
        let (hold, wait) = (busy.lock().unwrap(), busy.clone());
        b.model.emergency.register(helios_core::StopPart::Audio, move || drop(wait.lock()));
        b.model.stop();
        b.script.finish(None);
        b.until(|b| !b.model.is_running());
        b.settle();
        assert!(*b.phase() == Phase::Stopping && b.hold() == Some(Hold::Stopped));
        drop(hold);
        b.until_phase(Phase::Stopped);
    }

    /// Stop means everything, also what was only waiting.
    #[test]
    fn stop_forgets_what_was_waiting() {
        let mut b = Bench::working();
        b.model.send(NewTask::new("second"));
        b.system.press(stop_key());
        assert_eq!(b.hold(), Some(Hold::Stopped), "at once, without waiting for the main thread");
        b.script.finish(Some(done("too late")));
        b.until_phase(Phase::Stopped);
        b.model.send(NewTask::new("third"));
        b.until(|b| b.script.requests().len() == 2);
        b.script.finish(None);
        b.settle();
        assert_eq!(b.script.requests(), ["first", "third"]);
    }

    /// The user stops a task because they want something else, and does not wait until it has ended.
    #[test]
    fn a_request_during_a_stop_comes_next() {
        let mut b = Bench::working();
        b.model.pause();
        b.model.stop();
        b.model.add(NewTask::new("second"));
        assert!(b.script.added.lock().unwrap().is_empty(), "not to the task that is ending");
        b.script.finish(None);
        b.until(|b| b.script.requests().len() == 2);
        assert!(*b.phase() == Phase::Thinking && b.hold().is_none());
        b.script.finish(None);
    }

    /// Somebody presses stop again in the very moment in which the first stop is over. Nothing may start.
    #[test]
    fn a_second_stop_at_the_end_of_the_first_counts() {
        let mut b = Bench::working();
        b.model.stop();
        b.model.send(NewTask::new("second"));
        b.script.finish(None);
        assert!(b.model.emergency.confirmed(Duration::from_secs(2)));
        thread::sleep(Duration::from_millis(40)); // the news of the first stop lie in the mailbox, nobody has read them
        b.system.press(stop_key());
        b.settle();
        b.until_phase(Phase::Stopped);
        b.settle();
        assert_eq!(b.script.requests(), ["first"]);
        assert_eq!(b.hold(), None);
    }

    /// The key was pressed, but the main thread has not heard of it yet when the user already sends the next request.
    #[test]
    fn a_request_right_after_the_stop_key_is_not_lost() {
        let mut b = Bench::working();
        b.system.press(stop_key());
        b.model.send(NewTask::new("second"));
        b.settle();
        assert_eq!(b.script.requests(), ["first"], "the first one has not ended");
        b.script.finish(None);
        b.until(|b| b.script.requests().len() == 2);
        assert!(*b.phase() == Phase::Thinking && b.hold().is_none());
        assert!(!b.model.signal.is_tripped(b.script.tokens.lock().unwrap()[1]));
        b.script.finish(None);
    }

    /// The user asks for something new during a stop and then takes the mouse. The new task has to wait.
    #[test]
    fn a_pause_after_the_request_counts() {
        let mut b = Bench::working();
        b.model.pause();
        b.model.stop();
        b.model.send(NewTask::new("second"));
        b.model.arbiter.hold(Hold::User);
        b.script.finish(None);
        b.until(|b| b.script.requests().len() == 2);
        assert!(*b.phase() == Phase::Paused && b.hold() == Some(Hold::User));
        b.script.finish(None);
    }

    /// If something does not let go, the user has to hear it and get the Escape key back.
    #[test]
    fn a_stop_that_hangs_says_so() {
        let hangs = Phase::Failed(Problem::new(ErrorCode::StopIncomplete));
        let mut b = Bench::with_limit(Duration::from_millis(50));
        b.begin();
        b.model.stop();
        b.until_phase(hangs.clone());
        assert!(!b.armed() && b.hold() == Some(Hold::Stopped), "nothing may act meanwhile");
        b.model.clear();
        b.model.send(NewTask::new("second"));
        assert!(*b.phase() == hangs && b.script.requests().len() == 1, "it says so again");
        b.script.finish(None);
        b.until(|b| b.script.requests().len() == 2);
        assert!(*b.phase() == Phase::Thinking && b.armed());
        b.script.finish(None);
    }

    fn taken() -> Phase {
        Phase::Failed(Problem::about(ErrorCode::ShortcutTaken, format!("key {}", stop_key().code)))
    }

    #[test]
    fn starts_only_with_a_stop_key() {
        let mut b = Bench::new();
        b.system.taken.borrow_mut().insert(stop_key());
        b.model.send(NewTask::new("x"));
        assert_eq!(*b.phase(), taken());
        b.settle();
        assert!(b.script.requests().is_empty() && !b.model.is_running());
    }

    #[test]
    fn goes_on_only_with_a_stop_key() {
        let mut b = Bench::working();
        b.model.pause();
        b.system.taken.borrow_mut().insert(stop_key());
        b.model.resume();
        assert!(b.model.signal.is_tripped(b.script.tokens.lock().unwrap()[0]) && b.hold() == Some(Hold::Stopped), "nothing may act");
        b.script.finish(None);
        b.until_phase(taken());
        b.settle();
        assert_eq!(*b.phase(), taken(), "and the reason stays on the screen");
    }

    /// Whoever waits for the end of the pause acts in the same moment. So the key has to be there before.
    #[test]
    fn nothing_is_let_go_without_a_stop_key() {
        for by_closing_the_bar in [false, true] {
            let mut b = Bench::working();
            if by_closing_the_bar {
                b.model.bar_opened()
            } else {
                b.model.pause()
            }
            b.system.taken.borrow_mut().insert(stop_key());
            let was_free = Arc::new(Mutex::new(false));
            let seen = was_free.clone();
            b.model.arbiter.on_change(move |hold| *seen.lock().unwrap() |= hold.is_none());
            if by_closing_the_bar {
                b.model.bar_closed(false)
            } else {
                b.model.resume()
            }
            assert!(!*was_free.lock().unwrap() && b.hold() == Some(Hold::Stopped), "not even for a moment");
            b.script.finish(None);
            b.until_phase(taken());
        }
    }

    /// Continue while the screen is locked changes nothing, so the key stays with the user.
    #[test]
    fn a_locked_screen_keeps_the_pause() {
        let mut b = Bench::working();
        b.model.arbiter.session(true);
        b.until_phase(Phase::Paused);
        b.model.resume();
        assert!(!b.armed() && *b.phase() == Phase::Paused);
        b.script.finish(None);
    }

    /// A task that says it is done may still be busy. Until it has really ended it can be stopped.
    #[test]
    fn done_is_shown_when_the_task_has_really_ended() {
        let mut b = Bench::working();
        b.script.say(done("441"));
        b.settle();
        assert!(b.armed() && b.model.activity.phase.is_running());
        b.script.finish(None);
        b.until_phase(done("441"));
        assert!(!b.armed());
    }

    /// Something may still be going on, so the warning stays until it is over.
    #[test]
    fn an_incomplete_stop_stays_on_the_screen() {
        let mut b = Bench::with_limit(Duration::from_millis(30));
        b.begin();
        b.model.stop();
        let warning = Phase::Failed(Problem::new(ErrorCode::StopIncomplete));
        b.until_phase(warning.clone());
        b.model.clear();
        assert_eq!(*b.phase(), warning);
        b.script.finish(None);
        b.until_phase(Phase::Stopped);
        b.model.clear();
        assert_eq!(*b.phase(), Phase::Idle);
    }

    /// A reminder must not get lost behind a task, and not push away an answer nobody has read.
    #[test]
    fn reminders_wait_for_their_turn() {
        let mut b = Bench::working();
        b.model.remind("pizza".into());
        b.model.remind("tea".into());
        assert_eq!(*b.phase(), Phase::Thinking);
        b.script.finish(Some(done("441")));
        b.until_phase(Phase::Reminder("pizza".into()));
        assert_eq!(b.model.activity.earlier, Some(done("441")));
        b.model.clear();
        assert_eq!((b.phase(), b.model.activity.earlier.clone()), (&Phase::Reminder("tea".into()), None));
        b.model.clear();
        assert_eq!(*b.phase(), Phase::Idle);
    }

    /// A failure nobody has read yet stays below the reminder.
    #[test]
    fn a_reminder_keeps_a_failure() {
        let mut b = Bench::working();
        b.model.remind("tea".into());
        let failed = Phase::Failed(Problem::new(ErrorCode::NoModel));
        b.script.finish(Some(failed.clone()));
        b.until_phase(Phase::Reminder("tea".into()));
        assert_eq!(b.model.activity.earlier, Some(failed));
    }

    /// The bar may be open when a question comes up. Closing the question must lead back to where the task was before both.
    #[test]
    fn a_question_over_the_bar_is_one_pause() {
        let mut b = Bench::working();
        b.model.bar_opened();
        assert!(b.model.asks_before_quitting());
        b.model.bar_closed(false);
        assert!(b.hold().is_none() && b.armed());
        b.script.finish(None);
    }

    /// Somebody changes the stop key in the settings while a task runs, and in the end Helios has none.
    #[test]
    fn a_task_ends_when_the_stop_key_is_lost() {
        let mut b = Bench::working();
        let other = helios_core::settings::Keys { code: 2, modifiers: 4 };
        b.system.taken.borrow_mut().insert(other);
        assert!(b.model.change_key(Shortcut::Stop, other).is_err());
        assert!(b.armed() && *b.phase() == Phase::Thinking, "the old one still works");
        *b.system.grabs.borrow_mut() = true;
        assert!(b.model.change_key(Shortcut::Stop, other).is_err());
        assert!(!b.armed() && b.hold() == Some(Hold::Stopped) && *b.phase() == Phase::Stopping);
        b.script.finish(None);
        b.until_phase(taken());
    }

    /// The task acts again in the very moment in which the pause ends. From then on the key has to be a stop, although voice
    /// is on.
    #[test]
    fn the_stop_key_is_a_stop_before_the_task_goes_on() {
        let mut b = Bench::working();
        b.model.set_voice(true);
        b.model.pause();
        assert!(b.system.has(stop_key()));
        let (mailbox, emergency, arbiter) = (b.model.mailbox(), b.model.emergency.clone(), b.model.arbiter.clone());
        mailbox.pressed(Shortcut::Stop, &emergency);
        b.model.pump();
        assert!(b.model.take_voice_end() && arbiter.stops() == 0, "while it is paused");
        arbiter.on_change(move |hold| {
            if hold.is_none() {
                mailbox.pressed(Shortcut::Stop, &emergency);
            }
        });
        b.model.resume();
        assert_eq!(b.model.arbiter.stops(), 1);
        b.script.finish(None);
    }

    #[test]
    fn the_stop_key_is_taken_only_while_working() {
        let mut b = Bench::working();
        assert!(b.armed());
        b.model.pause();
        assert!(!b.armed(), "the user is in control and needs the key");
        b.model.resume();
        assert!(b.armed());
        b.script.finish(Some(done("")));
        b.until(|b| !b.model.is_running());
        assert!(!b.armed());
    }

    /// The question "Quit anyway?" is answered with Escape too. That must not stop the task behind it.
    #[test]
    fn asking_whether_to_quit_holds_the_task() {
        let mut b = Bench::new();
        assert!(!b.model.asks_before_quitting(), "there is nothing to ask");
        b.model.bar_closed(false);
        b.begin();
        assert!(b.model.asks_before_quitting());
        assert!(b.hold() == Some(Hold::Button) && !b.system.has(stop_key()));
        b.model.bar_closed(false);
        assert!(b.hold().is_none() && b.armed() && *b.phase() == Phase::Thinking, "it goes on as if nothing had happened");
        b.script.finish(None);
    }

    #[test]
    fn one_after_the_other() {
        let mut b = Bench::working();
        let file = Attachment { path: "/tmp/a".into(), kind: AttachmentKind::File, bytes: 1 };
        let hurry = NewTask { attachments: vec![file], brain: Brain::Helper, ..NewTask::new("and hurry") };
        b.model.send(NewTask::new("second"));
        b.model.add(hurry.clone());
        assert_eq!(*b.script.added.lock().unwrap(), [hurry], "with its files and with the model it was meant for");
        b.script.finish(Some(done("1")));
        b.until(|b| b.script.requests().len() == 2);
        assert_eq!(b.model.requests(), ["second", "first"], "newest first, for the up arrow");
        assert_eq!(b.model.activity.earlier, Some(done("1")), "otherwise nobody would ever see that answer");
        b.script.finish(Some(done("2")));
        b.until(|b| !b.model.is_running());
        b.model.send(NewTask::new("third"));
        assert_eq!(b.model.activity.earlier, None, "whoever asks for the next thing has seen the answer");
        b.script.finish(None);
    }

    /// The task may end while the user is still typing.
    #[test]
    fn an_addition_that_comes_too_late_is_a_task_of_its_own() {
        let mut b = Bench::working();
        b.script.finish(Some(done("1")));
        b.until(|b| !b.model.is_running());
        b.model.add(NewTask::new("use the blue one"));
        b.until(|b| b.script.requests().len() == 2);
        assert!(b.script.added.lock().unwrap().is_empty());
        b.script.finish(None);
    }

    #[test]
    fn an_addition_at_the_very_end_is_not_lost() {
        let mut b = Bench::working();
        b.script.is_over.store(true, std::sync::atomic::Ordering::SeqCst);
        b.model.add(NewTask::new("use the blue one"));
        b.script.finish(Some(done("1")));
        b.until(|b| b.script.requests().len() == 2);
        assert_eq!(b.script.requests(), ["first", "use the blue one"]);
        b.script.finish(None);
    }

    /// The stop was pressed, and the news of it is still on the way.
    #[test]
    fn nothing_is_added_to_a_task_that_was_stopped() {
        let mut b = Bench::working();
        b.system.press(stop_key());
        assert!(!b.model.takes_additions());
        b.model.add(NewTask::new("second"));
        assert!(b.script.added.lock().unwrap().is_empty());
        b.script.finish(None);
        b.until(|b| b.script.requests().len() == 2);
        b.script.finish(None);
    }

    #[test]
    fn a_task_that_ends_without_a_word_is_not_forgotten() {
        let mut b = Bench::working();
        b.script.finish(None);
        b.until_phase(Phase::Unconfirmed(String::new()));
    }

    /// Typing into Helios is not grabbing the computer, and what was paused before stays paused.
    #[test]
    fn bar_holds_task() {
        let mut b = Bench::working();
        b.model.bar_opened();
        assert!(b.hold() == Some(Hold::Button) && b.model.ignores_input());
        b.model.bar_closed(false);
        assert!(b.hold().is_none() && !b.model.ignores_input());
        b.model.pause();
        b.model.bar_opened();
        b.model.bar_closed(false);
        assert_eq!(b.hold(), Some(Hold::Button), "it was paused before");
        b.model.resume();
        b.model.bar_opened();
        b.model.arbiter.hold(Hold::User); // meanwhile the user grabbed the mouse
        b.model.bar_closed(false);
        assert_eq!(b.hold(), Some(Hold::User), "the bar ends only its own pause");
        b.model.bar_opened();
        b.model.bar_closed(true);
        assert_eq!(b.hold(), None, "sending goes on");
        b.model.bar_opened();
        b.script.finish(Some(done("")));
        b.until(|b| !b.model.is_running());
        b.model.bar_closed(false);
        assert_eq!(b.hold(), None, "also if the task has ended meanwhile");
    }

    #[test]
    fn the_shortcuts_do_what_they_say() {
        let mut b = Bench::new();
        let summoned = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = summoned.clone();
        b.model.on_summon = Some(Box::new(move |down| count.set(count.get() + if down { 1 } else { 10 })));
        b.system.press((keys::SUMMON.fallback)());
        b.model.pump();
        assert_eq!(summoned.get(), 11, "down and up again");
        b.begin();
        for phase in [Phase::Paused, Phase::Thinking] {
            b.system.press((keys::PAUSE.fallback)());
            b.model.pump();
            assert_eq!(*b.phase(), phase);
        }
        b.system.press(stop_key());
        b.script.finish(None);
        b.until_phase(Phase::Stopped);
    }

    impl Bench {
        /// The task asks for a yes. True at the end if it got one.
        fn ask(&mut self) -> thread::JoinHandle<bool> {
            let request = Request {
                task: TaskId::new(),
                assessment: Assessment { level: Level::Ask, category: Category::Submit, rule: "R16", always_asks: false, takes_a_hand: false },
                app: AppId("safari".into()),
                app_name: "Safari".into(),
                in_web_page: false,
                host: None,
                facts: vec![],
                typed: None,
            };
            let (approvals, token) = (self.model.approvals.clone(), self.model.signal.token());
            let asked = thread::spawn(move || approvals.ask(request, token).is_yes());
            self.until(|b| b.model.card().is_some());
            asked
        }
    }

    /// The status display says that it is the user's turn, whatever the task goes on telling. Nothing is paused by it.
    #[test]
    fn an_open_card_waits_for_the_user() {
        let mut b = Bench::working();
        assert!(!b.model.ignores_input());
        let asked = b.ask();
        assert!(*b.phase() == Phase::WaitingForUser && b.hold().is_none() && b.armed(), "Escape stops the task");
        b.script.say(Phase::Saying("clicking".into()));
        b.settle();
        assert_eq!(*b.phase(), Phase::WaitingForUser);
        b.model.pause();
        assert_eq!(*b.phase(), Phase::Paused);
        b.model.resume();
        assert_eq!(*b.phase(), Phase::WaitingForUser);
        b.model.approvals.close();
        assert!(!asked.join().unwrap());
        b.until(|b| b.model.card().is_none());
        assert_eq!(*b.phase(), Phase::Saying("clicking".into()));
        b.script.finish(None);
    }

    /// Using the card is not grabbing the computer, whatever else opens and closes meanwhile.
    #[test]
    fn using_a_card_is_not_taking_over() {
        let mut b = Bench::working();
        let asked = b.ask();
        assert!(b.model.ignores_input() && !b.model.is_talking());
        b.model.bar_opened();
        b.model.bar_closed(false);
        assert!(b.model.ignores_input() && b.hold().is_none(), "the bar has gone, the card has not");
        b.model.approvals.close();
        asked.join().unwrap();
        assert!(b.model.ignores_input(), "the hand that pressed Allow is still on the mouse");
        b.until(|b| !b.model.ignores_input());
        b.script.finish(None);
    }

    #[test]
    fn stopping_and_locking_close_the_card_with_no() {
        for way in ["key", "button", "lock", "lock before"] {
            let mut b = Bench::working();
            if way == "lock before" {
                b.model.arbiter.session(true);
            }
            let asked = if way == "lock before" {
                let (approvals, token) = (b.model.approvals.clone(), b.model.signal.token());
                let question = helios_agent::Question { text: "?".into(), options: vec![] };
                thread::spawn(move || approvals.question(question, token) != helios_agent::Reply::Nothing)
            } else {
                b.ask()
            };
            match way {
                "key" => b.system.press(stop_key()),
                "button" => b.model.stop(),
                "lock" => b.model.arbiter.session(true),
                _ => {}
            }
            b.until(|_| asked.is_finished());
            assert!(!asked.join().unwrap(), "{way}");
            b.until(|b| b.model.card().is_none());
            assert!(!b.model.approvals.is_open());
            b.script.finish(None);
        }
    }

    /// A card that is left over from a task would be a question about nothing.
    #[test]
    fn a_card_ends_with_its_task() {
        let mut b = Bench::working();
        let asked = b.ask();
        b.script.finish(Some(done("ok")));
        b.until(|b| !b.model.is_running());
        assert!(!asked.join().unwrap() && b.model.card().is_none());
        b.settle();
        assert_eq!(*b.phase(), done("ok"));
    }

    /// The main thread sleeps until somebody has news for it.
    #[test]
    fn news_wake_the_main_thread() {
        let b = Bench::new();
        let (tell, told) = mpsc::channel();
        b.model.on_news(move || tell.send(()).unwrap());
        b.model.arbiter.hold(Hold::User);
        assert!(told.recv_timeout(Duration::from_secs(1)).is_ok());
    }
}
