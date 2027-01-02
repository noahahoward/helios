//! Waits for the user: for their yes to one action, or for the answer to a question of the model. Works from any thread.
//!
//! A task thread asks and waits. The interface shows the open card and passes on what the user did. Nothing but a yes counts as
//! a yes: not silence, not a stop, not a click that came too early, not an answer to a question.
use helios_actions::{Assessment, Category, Group, Level, text};
use helios_core::{StopSignal, StopToken, id::TaskId, tunables};
use helios_platform::AppId;
use std::{
    collections::HashSet,
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

/// Letters of an app's name in a title and of a site on a button. The whole name stands beside the other facts.
const LONGEST_NAME: usize = 40;
const MOST_OPTIONS: usize = 4;

/// Whether somebody who writes instead of pressing a button only means no: "stop", "no thanks", "leave it".
pub(crate) fn is_a_no(words: &str) -> bool {
    const EMPTY: [&str; 13] = ["please", "thanks", "thank", "you", "it", "that", "this", "now", "do", "helios", "just", "bitte", "danke"];
    const NO: [&str; 21] = [
        "no",
        "nope",
        "nah",
        "not",
        "don't",
        "dont",
        "never",
        "stop",
        "cancel",
        "leave",
        "end",
        "quit",
        "abort",
        "enough",
        "wait",
        "nevermind",
        "nein",
        "stopp",
        "nicht",
        "non",
        "mind",
    ];
    let words = words.to_lowercase().replace('’', "'");
    let mut told = words.split(|sign: char| !sign.is_alphanumeric() && sign != '\'').filter(|word| !word.is_empty() && !EMPTY.contains(word)).peekable();
    told.peek().is_none() || told.all(|word| NO.contains(&word))
}

/// Something about the action, as it stands on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    /// Always a word of ours, so that nothing on the screen can pass for a label of the card.
    pub name: &'static str,
    pub value: String,
}

/// The name of the fact that one yes is for many clicks.
pub(crate) const REPEATS: &str = "And then";

/// The name of the fact that this one is about a login, and who fills it in.
pub(crate) const FILLS: &str = "It comes from";

/// One action that needs the user's yes. There is no place in it for what the model says about the action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub task: TaskId,
    pub assessment: Assessment,
    pub app: AppId,
    pub app_name: String,
    pub in_web_page: bool,
    /// The site of that page, such as `example.com`, from the address and not from the page. None if nobody knows.
    pub host: Option<String>,
    pub facts: Vec<Fact>,
    /// All of what would be typed.
    pub typed: Option<String>,
}

impl Request {
    pub fn category(&self) -> Category {
        self.assessment.category
    }

    /// The password manager of the user is to fill in a login. Only Helios itself asks for that, in `logins`.
    pub fn is_login(&self) -> bool {
        self.category() == Category::Credential && self.facts.iter().any(|fact| fact.name == FILLS)
    }

    pub fn title(&self) -> String {
        match self.category() {
            Category::Credential if self.is_login() => "Fill in your login?",
            Category::Send => "Send this message?",
            Category::Submit => "Submit this form?",
            Category::Delete => "Delete this?",
            Category::Purchase => "Buy this?",
            Category::Security => "Change this setting?",
            Category::Install => "Install this?",
            Category::Terminal => "Run this in Terminal?",
            Category::Share => "Share this?",
            Category::NewApp => return format!("Use {}?", short(&self.app_name)),
            // What is to be done to the files stands in the rule.
            Category::Files => return format!("{}?", self.assessment.rule),
            Category::Unknown => "Allow this anyway?",
            Category::Nothing => "Do this?",
            Category::Credential | Category::OwnWindow => "Allow this?",
        }
        .into()
    }

    /// Only a hand may allow this, and no voice. The owner has said so for buying, deleting and passwords. What runs or installs something, or ends
    /// an account, is as hard to take back.
    pub fn takes_a_hand(&self) -> bool {
        self.assessment.takes_a_hand
            || matches!(self.category(), Category::Purchase | Category::Delete | Category::Credential | Category::Install | Category::Terminal)
    }

    /// One more sentence where the title does not say why Helios asks.
    pub fn reason(&self) -> &'static str {
        match self.category() {
            Category::NewApp => "You did not mention it.",
            Category::Nothing => "You want to be asked before every step.",
            Category::Unknown if self.assessment.rule == crate::screen::UNSEEN_NUMBER => "Helios has not seen this number anywhere. Is it right?",
            Category::Unknown if self.assessment.rule == crate::screen::WHOLE_FOLDER => {
                "No file is chosen. This opens a whole folder, and it may take the place of what you have open."
            }
            Category::Unknown if self.assessment.rule == crate::act::DOUBTS => "It may be hard to take back.",
            Category::Unknown => "Helios could not find out what this does.",
            _ => "",
        }
    }

    /// What a yes for the whole task covers. None if this can only be allowed once: because of its kind, or because it is in a
    /// web page or a browser and nobody knows for sure on which site.
    fn scope(&self) -> Option<Scope> {
        // A yes to single clicks says nothing about many of them, and a yes to many is for these.
        if self.facts.iter().any(|fact| fact.name == REPEATS) {
            return None;
        }
        let is_plain = |host: &str| !host.is_empty() && host.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"-.:[]".contains(&sign));
        let host = self.host.as_deref().map(|host| host.trim_end_matches('.').to_ascii_lowercase());
        let is_known = match &host {
            Some(host) => is_plain(host),
            None => !self.in_web_page && Group::of(&self.app.0) != Some(Group::Browser),
        };
        (self.category().can_be_allowed_for_task() && is_known).then(|| Scope { category: self.category(), app: self.app.clone(), host })
    }

    /// Whether a yes to this one for the whole task covers the other as well.
    pub(crate) fn covers(&self, other: &Self) -> bool {
        self.scope().is_some_and(|scope| other.scope() == Some(scope))
    }

    /// The button that allows it for the whole task, if there may be one.
    pub fn for_task(&self) -> Option<String> {
        Some(match self.scope()?.host {
            Some(host) => format!("Allow on {} for this task", short_host(&host)),
            None => format!("Allow in {} for this task", short(&self.app_name)),
        })
    }

    /// What would be typed, in the form in which the card draws it.
    pub fn typed_parts(&self) -> Vec<Typed> {
        self.typed.as_deref().map(|text| typed_parts(text, self.category() == Category::Terminal)).unwrap_or_default()
    }

    fn cleaned(self) -> Self {
        let facts = self.facts.into_iter().map(|fact| Fact { value: line(&fact.value), ..fact }).collect();
        Self { app_name: line(&self.app_name), host: self.host.map(|host| site(&host)), facts, ..self }
    }
}

/// Text from elsewhere as one line of text. Without long gaps, because words behind one would look like a line of their own.
fn line(text: &str) -> String {
    text::clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A host as it is. One with signs that do not belong there must not turn into a good one, so they leave a mark.
fn site(host: &str) -> String {
    host.chars().map(|sign| if sign.is_control() || text::is_invisible(sign) { '\u{FFFD}' } else { sign }).collect()
}

/// A key or sign in a text that nobody would see. The card draws it, so that no letters can pass for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Return,
    Tab,
    Space,
    /// It may turn the text around or hide something in it.
    Hidden,
}

/// A piece of the text and what comes right after it, this many times.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub text: String,
    pub then: Option<(Sign, usize)>,
}

/// Nothing is left out: whoever allows a text has to see what is really typed. A line break is a new line, but at the end it is
/// the return key, and in a command it always is.
fn typed_parts(text: &str, is_command: bool) -> Vec<Typed> {
    fn add(parts: &mut Vec<Typed>, text: &mut String, sign: Sign) {
        match parts.last_mut() {
            Some(Typed { then: Some((last, count)), .. }) if *last == sign && text.is_empty() => *count += 1,
            _ => parts.push(Typed { text: std::mem::take(text), then: Some((sign, 1)) }),
        }
    }
    let is_picture = |sign: char| !sign.is_ascii() && !sign.is_alphanumeric() && !sign.is_whitespace() && !text::is_invisible(sign);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut body = text.trim_end_matches([' ', '\n']);
    let returns = text[body.len()..].matches('\n').count();
    if returns == 0 {
        body = &text;
    }
    let (mut parts, mut now) = (vec![], String::new());
    if !body.is_empty() && body.chars().all(|sign| sign == ' ') {
        return vec![Typed { text: now, then: Some((Sign::Space, body.len())) }];
    }
    let signs: Vec<char> = body.chars().collect();
    for (at, &sign) in signs.iter().enumerate() {
        let before = at.checked_sub(1).map(|before| signs[before]);
        // Some pictures are made of several signs. These two hold them together.
        let is_part_of_a_picture = match sign {
            '\u{FE0F}' => before.is_some_and(is_picture),
            '\u{200D}' => before.is_some_and(|before| is_picture(before) || before == '\u{FE0F}') && signs.get(at + 1).is_some_and(|next| is_picture(*next)),
            _ => false,
        };
        match sign {
            '\n' if is_command => add(&mut parts, &mut now, Sign::Return),
            '\t' if is_command => add(&mut parts, &mut now, Sign::Tab),
            '\t' => now.push_str("    "),
            '\n' => now.push(sign),
            _ if !is_part_of_a_picture && (sign.is_control() || text::is_invisible(sign)) => add(&mut parts, &mut now, Sign::Hidden),
            _ => now.push(sign),
        }
    }
    for _ in 0..returns {
        add(&mut parts, &mut now, Sign::Return);
    }
    if !now.is_empty() {
        parts.push(Typed { text: now, then: None });
    }
    parts
}

fn short(name: &str) -> String {
    if name.chars().count() <= LONGEST_NAME { name.into() } else { name.chars().take(LONGEST_NAME).chain(['…']).collect() }
}

/// The end of it says whose site it is, so that part stays.
fn short_host(host: &str) -> String {
    let left = host.chars().count().saturating_sub(LONGEST_NAME);
    if left == 0 { host.into() } else { ['…'].into_iter().chain(host.chars().skip(left)).collect() }
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct Scope {
    category: Category,
    app: AppId,
    host: Option<String>,
}

/// A question of the model. The words are its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    /// Up to 4. The user can always write something else.
    pub options: Vec<String>,
}

/// What became of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Once,
    /// Yes, and the same kind of thing in this app, in a browser on this site, needs no question until the task ends.
    ForTask,
    /// Only on the door of a program that macOS can tell from others: it is let in now and every later time.
    UntilQuit,
    /// Also when everything was stopped.
    No,
    /// No, but do this, in the user's own words.
    Instead(String),
    /// Nobody answered in time.
    Expired,
}

impl Answer {
    pub fn is_yes(&self) -> bool {
        matches!(self, Self::Once | Self::ForTask | Self::UntilQuit)
    }
}

/// What became of a question. Another type than `Answer`, so that it can never be taken for a yes to an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// The number of the option, from 0.
    Option(usize),
    Words(String),
    /// Everything was stopped.
    Nothing,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    Approval(Request),
    Question(Question),
    /// Whether the program that `Card::from` names may use Helios. Answered like an approval, so that no key that is typed
    /// elsewhere lets a program in. Only with `always` there is a button that lets it in every later time.
    Door {
        can_last: bool,
    },
}

/// What the user says to a program that wants in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    No,
    Once,
    UntilQuit,
}

/// What is on the screen. Its texts are cleaned already, except what would be typed: see `Request::typed_parts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// Goes with every answer, so that a click on one card never answers the next.
    pub number: u64,
    /// Who wants it, if that is another program and not a task of Helios: what `Program::shown` says about it.
    pub from: Option<String>,
    pub asks: Asks,
}

enum Verdict {
    Answer(Answer),
    Reply(Reply),
    Closed,
    Expired,
}

struct Open {
    card: Arc<Card>,
    until: Instant,
    /// It was in front once. From then on its time runs, and covering it does not give it more.
    was_seen: bool,
    /// Since when it is in front and has the keyboard.
    shown: Option<Instant>,
    /// Since when it is on the screen at all.
    appeared: Option<Instant>,
    verdict: Option<Verdict>,
}

#[derive(Default)]
struct State {
    last: u64,
    open: Option<Open>,
    /// When the last one went.
    closed: Option<Instant>,
    /// What the user allowed for a whole task. Only for the latest one: the yes to an earlier task is gone.
    grants: Option<(TaskId, HashSet<Scope>)>,
}

impl State {
    fn is_granted(&self, asks: &Asks) -> bool {
        let (Asks::Approval(request), Some((task, grants))) = (asks, &self.grants) else { return false };
        *task == request.task && request.scope().is_some_and(|scope| grants.contains(&scope))
    }

    fn grant(&mut self, request: &Request) {
        let Some(scope) = request.scope() else { return };
        if self.grants.as_ref().is_none_or(|(task, _)| *task != request.task) {
            self.grants = Some((request.task.clone(), HashSet::new()));
        }
        if let Some((_, grants)) = &mut self.grants {
            grants.insert(scope);
        }
    }

    /// The card with this number, if it still waits.
    fn waiting(&mut self, number: u64) -> Option<&mut Open> {
        self.open.as_mut().filter(|open| open.card.number == number && open.verdict.is_none() && Instant::now() < open.until)
    }
}

type Tell = Arc<dyn Fn() + Send + Sync>;

struct Shared {
    signal: StopSignal,
    expires: Duration,
    allow_waits: Duration,
    state: Mutex<State>,
    changed: Condvar,
    tell: Mutex<Tell>,
    /// The user has switched on that Helios does everything by itself.
    is_free: OnceLock<Box<dyn Fn() -> bool + Send + Sync>>,
    /// The user wants to see every step before it is done.
    asks_always: OnceLock<Box<dyn Fn() -> bool + Send + Sync>>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

/// Another program that asks, through `helios_agent::guests`.
struct Guest {
    from: String,
    /// Ends its calls. It is not the one that ends tasks.
    signal: StopSignal,
}

#[derive(Clone)]
pub struct Approvals(Arc<Shared>, Option<Arc<Guest>>);

impl Approvals {
    pub fn new(signal: StopSignal) -> Self {
        Self::with_times(signal, tunables::CARD_EXPIRES, tunables::ALLOW_WAITS)
    }

    fn with_times(signal: StopSignal, expires: Duration, allow_waits: Duration) -> Self {
        let tell = Mutex::new(Arc::new(|| {}) as Tell);
        let shared = Shared {
            signal,
            expires,
            allow_waits,
            state: Mutex::default(),
            changed: Condvar::new(),
            tell,
            is_free: OnceLock::new(),
            asks_always: OnceLock::new(),
        };
        Self(Arc::new(shared), None)
    }

    /// The same cards for another program, with stricter rules, because nothing it sends is a word of the user: every card says
    /// who asks, doing everything by itself counts for nothing, a yes is for one action only, and words written on a card or no
    /// answer at all are a no. Its stop tokens are those of `signal`.
    pub fn for_guest(&self, from: String, signal: StopSignal) -> Self {
        Self(self.0.clone(), Some(Arc::new(Guest { from, signal })))
    }

    fn signal(&self) -> &StopSignal {
        self.1.as_ref().map_or(&self.0.signal, |guest| &guest.signal)
    }

    /// Asked before every card, so that a change in the settings counts at once.
    pub fn free_if(&self, is_free: impl Fn() -> bool + Send + Sync + 'static) {
        let _ = self.0.is_free.set(Box::new(is_free));
    }
    /// Whoever wants to be asked always is asked, whatever else is switched on.
    pub fn is_free(&self) -> bool {
        self.1.is_none() && !self.asks_always() && self.0.is_free.get().is_some_and(|is_free| is_free())
    }
    pub fn ask_always_if(&self, asks: impl Fn() -> bool + Send + Sync + 'static) {
        let _ = self.0.asks_always.set(Box::new(asks));
    }
    pub fn asks_always(&self) -> bool {
        self.0.asks_always.get().is_some_and(|asks| asks())
    }

    // For the task

    /// Returns when the user has answered, when nobody did in time, or at once after a stop. What Helios never does is a no
    /// without a card.
    pub fn ask(&self, request: Request, stop: StopToken) -> Answer {
        if request.assessment.level != Level::Ask {
            return Answer::No;
        }
        // Money and secrets never go without a yes: a page can make a model want something. Any rule that sees them counts, also if
        // another one has decided what the card is about.
        // What is deleted may be gone for good, so that is asked about too.
        if self.is_free() && !request.assessment.always_asks && request.category() != Category::Delete {
            return if self.0.signal.check(stop).is_ok() { Answer::Once } else { Answer::No };
        }
        let is_guest = self.1.is_some();
        match self.wait(Asks::Approval(request.cleaned()), stop) {
            Verdict::Answer(Answer::Instead(words)) if is_guest || is_a_no(&words) => Answer::No,
            Verdict::Expired if is_guest => Answer::No,
            Verdict::Answer(answer) => answer,
            Verdict::Expired => Answer::Expired,
            Verdict::Closed | Verdict::Reply(_) => Answer::No,
        }
    }

    /// Whether the program may use Helios. Only a yes on the card says so. No answer in time is a no.
    pub fn door(&self, can_last: bool, stop: StopToken) -> Entry {
        if self.1.is_none() {
            return Entry::No;
        }
        match self.wait(Asks::Door { can_last }, stop) {
            Verdict::Answer(Answer::Once) => Entry::Once,
            Verdict::Answer(Answer::UntilQuit) => Entry::UntilQuit,
            _ => Entry::No,
        }
    }

    pub fn question(&self, question: Question, stop: StopToken) -> Reply {
        let options = question.options.iter().take(MOST_OPTIONS).map(|option| line(option)).collect();
        match self.wait(Asks::Question(Question { text: line(&question.text), options }), stop) {
            Verdict::Reply(reply) => reply,
            Verdict::Expired => Reply::Expired,
            Verdict::Closed | Verdict::Answer(_) => Reply::Nothing,
        }
    }

    /// While this is true nothing may act.
    pub fn is_open(&self) -> bool {
        self.0.state().open.is_some()
    }

    /// The user is busy with a card, or was a moment ago. What their hands do now is no sign that they took over.
    pub fn is_in_use(&self) -> bool {
        let state = self.0.state();
        state.open.is_some() || state.closed.is_some_and(|closed| closed.elapsed() < tunables::AFTER_CARD)
    }

    fn wait(&self, asks: Asks, stop: StopToken) -> Verdict {
        let shared = &self.0;
        let woken = shared.clone();
        // The lock makes sure that the thread below either sees the stop or already sleeps and is woken.
        let _woken_by_a_stop = self.signal().on_trip(move |_| {
            drop(woken.state());
            woken.changed.notify_all();
        });
        let is_stopped = || self.signal().is_tripped(stop);
        let mut state = shared.state();
        while state.open.is_some() && !is_stopped() {
            state = shared.changed.wait(state).unwrap_or_else(|broken| broken.into_inner());
        }
        if is_stopped() {
            return Verdict::Closed;
        }
        if self.1.is_none() && state.is_granted(&asks) {
            return Verdict::Answer(Answer::ForTask);
        }
        state.last += 1;
        let from = self.1.as_ref().map(|guest| line(&guest.from));
        let card = Arc::new(Card { number: state.last, from, asks });
        let until = Instant::now() + shared.expires;
        state.open = Some(Open { card: card.clone(), until, was_seen: false, shown: None, appeared: None, verdict: None });
        drop(state);
        self.tell();

        let mut state = shared.state();
        let verdict = loop {
            let given = state.open.as_mut().and_then(|open| open.verdict.take());
            // Read anew every time: the first showing moves it.
            let until = state.open.as_ref().map_or(until, |open| open.until);
            let left = until.saturating_duration_since(Instant::now());
            // A stop is stronger than a yes that came just before it.
            if is_stopped() {
                break Verdict::Closed;
            } else if let Some(verdict) = given {
                break verdict;
            } else if left.is_zero() {
                break Verdict::Expired;
            }
            state = shared.changed.wait_timeout(state, left).unwrap_or_else(|broken| broken.into_inner()).0;
        };
        state.open = None;
        state.closed = Some(Instant::now());
        if let (Verdict::Answer(Answer::ForTask), Asks::Approval(request)) = (&verdict, &card.asks) {
            state.grant(request);
        }
        drop(state);
        shared.changed.notify_all();
        self.tell();
        verdict
    }

    // For the interface

    /// Runs on any thread whenever another card is open, or none.
    pub fn on_change(&self, tell: impl Fn() + Send + Sync + 'static) {
        *self.0.tell.lock().unwrap_or_else(|broken| broken.into_inner()) = Arc::new(tell);
    }

    fn tell(&self) {
        let tell = self.0.tell.lock().unwrap_or_else(|broken| broken.into_inner()).clone();
        tell();
    }

    pub fn card(&self) -> Option<Arc<Card>> {
        self.0.state().open.as_ref().map(|open| open.card.clone())
    }

    /// The card is in front now and has the keyboard. Before that, and a moment longer, it cannot be allowed. The moment begins
    /// again with every call.
    pub fn shown(&self, number: u64) {
        if let Some(open) = self.0.state().waiting(number) {
            // The bar or a dialog can hold a card back. That must not eat the time to answer it.
            if !open.was_seen {
                open.was_seen = true;
                open.until = Instant::now() + self.0.expires;
            }
            open.shown = Some(Instant::now());
        }
    }

    /// The card is on the screen, whoever has the keyboard.
    pub fn appeared(&self, number: u64) {
        if let Some(open) = self.0.state().waiting(number) {
            open.appeared.get_or_insert_with(Instant::now);
        }
    }

    /// Something else is in front or has the keyboard.
    pub fn covered(&self, number: u64) {
        if let Some(open) = self.0.state().waiting(number) {
            open.shown = None;
        }
    }

    /// False if this does not count: too early, for another card, or more than this card offers. The card then stays.
    pub fn answer(&self, number: u64, answer: Answer) -> bool {
        self.decide(number, |open, waits| {
            let request = match &open.card.asks {
                Asks::Approval(request) => Some(request),
                Asks::Door { .. } => None,
                Asks::Question(_) => return None,
            };
            let is_ready = open.shown.is_some_and(|shown| shown.elapsed() >= waits);
            let counts = match &answer {
                Answer::Once => is_ready,
                Answer::UntilQuit => is_ready && matches!(open.card.asks, Asks::Door { can_last: true }),
                Answer::ForTask => is_ready && open.card.from.is_none() && request.is_some_and(|request| request.scope().is_some()),
                Answer::Instead(words) => !words.trim().is_empty(),
                Answer::No => true,
                Answer::Expired => false,
            };
            counts.then_some(Verdict::Answer(answer))
        })
    }

    /// A yes that was said. Never for another program: nobody has asked for that by voice. It needs no keyboard, but a card that was there for a moment, and it never allows what takes a hand.
    pub fn allow_aloud(&self, number: u64) -> bool {
        self.decide(number, |open, waits| {
            let Asks::Approval(request) = &open.card.asks else { return None };
            let was_there = open.appeared.is_some_and(|appeared| appeared.elapsed() >= waits);
            (was_there && !request.takes_a_hand() && open.card.from.is_none()).then_some(Verdict::Answer(Answer::Once))
        })
    }

    /// A yes to a login, by a voice that was recognised as the user's beyond doubt. Whoever calls this has made sure of that, and that the user has
    /// let Helios learn their voice. Everything else that takes a hand still does.
    pub fn allow_by_own_voice(&self, number: u64) -> bool {
        self.decide(number, |open, waits| {
            let Asks::Approval(request) = &open.card.asks else { return None };
            let was_there = open.appeared.is_some_and(|appeared| appeared.elapsed() >= waits);
            (was_there && request.is_login() && open.card.from.is_none()).then_some(Verdict::Answer(Answer::Once))
        })
    }

    pub fn reply(&self, number: u64, reply: Reply) -> bool {
        self.decide(number, |open, _| {
            let Asks::Question(question) = &open.card.asks else { return None };
            let counts = match &reply {
                Reply::Option(index) => *index < question.options.len(),
                Reply::Words(words) => !words.trim().is_empty(),
                Reply::Nothing | Reply::Expired => false,
            };
            counts.then_some(Verdict::Reply(reply))
        })
    }

    fn decide(&self, number: u64, decide: impl FnOnce(&Open, Duration) -> Option<Verdict>) -> bool {
        let mut state = self.0.state();
        let Some(open) = state.waiting(number) else { return false };
        open.verdict = decide(open, self.0.allow_waits);
        let is_decided = open.verdict.is_some();
        drop(state);
        self.0.changed.notify_all();
        is_decided
    }

    /// The same for a card of a task of Helios that is over. The card of another program stays: it did not end, and a no that
    /// nobody has said would lock it out.
    pub fn close_own(&self) {
        if let Some(open) = self.0.state().open.as_mut().filter(|open| open.card.from.is_none()) {
            open.verdict = Some(Verdict::Closed);
        }
        self.0.changed.notify_all();
    }

    /// No to whatever is open, even if somebody has just allowed it.
    pub fn close(&self) {
        if let Some(open) = &mut self.0.state().open {
            open.verdict = Some(Verdict::Closed);
        }
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::StopReason;

    /// Answers the card after `last` once it is there.
    fn answer_card(approvals: &Approvals, answer: Answer) -> (Card, bool) {
        let end = Instant::now() + Duration::from_secs(5);
        let card = loop {
            if let Some(card) = approvals.card() {
                break card;
            }
            assert!(Instant::now() < end, "no card");
            thread::sleep(Duration::from_millis(1));
        };
        approvals.shown(card.number);
        let counted = approvals.answer(card.number, answer);
        (Card::clone(&card), counted)
    }

    #[test]
    fn another_program_is_asked_each_time_also_with_full_autonomy_and_says_who_it_is() {
        let bench = Bench::new();
        bench.approvals.free_if(|| true);
        let signal = StopSignal::default();
        let guest = bench.approvals.for_guest("says it is \"x\"".into(), signal.clone());
        assert!(!guest.is_free() && bench.approvals.is_free());
        let request = bench.request(Category::Submit, "Mail");
        for _ in 0..2 {
            let (asks, request, stop) = (guest.clone(), request.clone(), signal.token());
            let asked = thread::spawn(move || asks.ask(request, stop));
            while bench.approvals.card().is_none() {
                thread::sleep(Duration::from_millis(1));
            }
            let number = bench.approvals.card().unwrap().number;
            bench.approvals.shown(number);
            assert!(!bench.approvals.answer(number, Answer::ForTask), "never for the whole task");
            let (card, counted) = answer_card(&bench.approvals, Answer::Once);
            assert!(counted);
            assert_eq!(card.from.as_deref(), Some("says it is \"x\""));
            assert_eq!(asked.join().unwrap(), Answer::Once);
        }
    }

    /// The user talks to Helios while another program asks for something.
    #[test]
    fn a_spoken_yes_never_answers_another_program() {
        let bench = Bench::new();
        let signal = StopSignal::default();
        let guest = bench.approvals.for_guest("x".into(), signal.clone());
        let (request, stop) = (bench.request(Category::Send, "Mail"), signal.token());
        let asked = thread::spawn(move || guest.ask(request, stop));
        let card = bench.card_after(0);
        bench.approvals.appeared(card);
        thread::sleep(bench.approvals.0.allow_waits);
        assert!(!bench.approvals.allow_aloud(card));
        assert!(bench.approvals.answer(card, Answer::No));
        assert_eq!(asked.join().unwrap(), Answer::No);
    }

    #[test]
    fn words_on_the_card_of_another_program_and_no_answer_are_a_no() {
        let signal = StopSignal::default();
        let bench = Bench::with_times(Duration::from_millis(60), Duration::ZERO);
        let guest = bench.approvals.for_guest("x".into(), signal.clone());
        let (asks, request, stop) = (guest.clone(), bench.request(Category::Send, "Mail"), signal.token());
        let asked = thread::spawn(move || asks.ask(request, stop));
        let (_, counted) = answer_card(&bench.approvals, Answer::Instead("send it to Bob instead".into()));
        assert!(counted);
        assert_eq!(asked.join().unwrap(), Answer::No);
        assert_eq!(guest.ask(bench.request(Category::Send, "Mail"), signal.token()), Answer::No, "nobody answered");
    }

    #[test]
    fn only_a_yes_on_its_own_card_lets_a_program_in_and_its_stop_takes_the_card_away() {
        let bench = Bench::new();
        let signal = StopSignal::default();
        let guest = bench.approvals.for_guest("x".into(), signal.clone());
        assert_eq!(bench.approvals.door(true, signal.token()), Entry::No, "a task of Helios has no door");
        for (answer, entry) in [(Answer::Once, Entry::Once), (Answer::UntilQuit, Entry::UntilQuit), (Answer::No, Entry::No)] {
            let (asks, stop) = (guest.clone(), signal.token());
            let asked = thread::spawn(move || asks.door(true, stop));
            let (card, _) = answer_card(&bench.approvals, answer);
            assert_eq!((card.asks, asked.join().unwrap()), (Asks::Door { can_last: true }, entry));
        }
        // Without "always" that answer counts for nothing, and the card stays.
        let (asks, stop) = (guest.clone(), signal.token());
        let asked = thread::spawn(move || asks.door(false, stop));
        let (card, counted) = answer_card(&bench.approvals, Answer::UntilQuit);
        assert!(!counted);
        assert!(!bench.approvals.answer(card.number, Answer::ForTask));
        assert!(!bench.approvals.allow_aloud(card.number), "never by voice");
        assert!(!bench.approvals.allow_by_own_voice(card.number));
        assert!(bench.approvals.answer(card.number, Answer::Once));
        assert_eq!(asked.join().unwrap(), Entry::Once);
        let (asks, stop) = (guest.clone(), signal.token());
        let asked = thread::spawn(move || asks.door(true, stop));
        while bench.approvals.card().is_none() {
            thread::sleep(Duration::from_millis(1));
        }
        bench.approvals.close_own();
        thread::sleep(Duration::from_millis(20));
        assert!(bench.approvals.is_open(), "the end of a task of Helios leaves it there");
        signal.trip(StopReason::Button);
        assert_eq!(asked.join().unwrap(), Entry::No);
        assert!(!bench.approvals.is_open());
    }
    use std::thread::{self, JoinHandle};

    const EARLY: Duration = Duration::from_millis(30);

    struct Bench {
        signal: StopSignal,
        approvals: Approvals,
        task: TaskId,
    }

    impl Bench {
        fn new() -> Self {
            Self::with_times(Duration::from_secs(10), Duration::ZERO)
        }
        fn with_times(expires: Duration, waits: Duration) -> Self {
            let signal = StopSignal::default();
            Self { approvals: Approvals::with_times(signal.clone(), expires, waits), signal, task: TaskId::new() }
        }
        fn request(&self, category: Category, app: &str) -> Request {
            Request {
                task: self.task.clone(),
                assessment: Assessment { level: Level::Ask, category, rule: "R00", always_asks: false, takes_a_hand: false },
                app: AppId(app.into()),
                app_name: app.into(),
                in_web_page: false,
                host: None,
                facts: vec![],
                typed: None,
            }
        }
        /// Asks on a thread of its own, like a task does.
        fn ask(&self, request: Request) -> JoinHandle<Answer> {
            let (approvals, token) = (self.approvals.clone(), self.signal.token());
            thread::spawn(move || approvals.ask(request, token))
        }
        fn question(&self, options: &[&str]) -> JoinHandle<Reply> {
            let question = Question { text: "Which one?".into(), options: options.iter().map(|option| option.to_string()).collect() };
            let (approvals, token) = (self.approvals.clone(), self.signal.token());
            thread::spawn(move || approvals.question(question, token))
        }
        /// The number of the card after `last`, once it is there and the user sees it.
        #[track_caller]
        fn card_after(&self, last: u64) -> u64 {
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(card) = self.approvals.card().filter(|card| card.number > last) {
                    self.approvals.shown(card.number);
                    return card.number;
                }
                assert!(Instant::now() < end, "no card");
                thread::sleep(Duration::from_millis(1));
            }
        }
        /// Asks for this and answers it.
        #[track_caller]
        fn decide(&self, request: Request, answer: Answer) -> Answer {
            let last = self.approvals.0.state().last;
            let asked = self.ask(request);
            assert!(self.approvals.answer(self.card_after(last), answer));
            asked.join().unwrap()
        }
        /// Whether this is allowed without a card.
        fn is_free(&self, request: Request) -> bool {
            let last = self.approvals.0.state().last;
            let asked = self.ask(request);
            while !asked.is_finished() {
                self.approvals.close();
                thread::sleep(Duration::from_millis(1));
            }
            asked.join().unwrap().is_yes() && self.approvals.0.state().last == last
        }
    }

    /// Money, deleting and secrets take a hand, and so does whatever runs or installs something or ends an account.
    #[test]
    fn what_cannot_be_taken_back_takes_a_hand() {
        let b = Bench::new();
        for category in [Category::Purchase, Category::Delete, Category::Credential, Category::Install, Category::Terminal] {
            assert!(b.request(category, "Mail").takes_a_hand(), "{category:?}");
        }
        for category in [Category::Send, Category::Submit, Category::NewApp, Category::Share, Category::Security, Category::Files, Category::Unknown] {
            let request = b.request(category, "Mail");
            assert!(!request.takes_a_hand(), "{category:?}");
            let assessment = Assessment { takes_a_hand: true, ..request.assessment };
            assert!(Request { assessment, ..request }.takes_a_hand(), "another rule says so");
        }
    }

    #[test]
    fn a_spoken_yes_allows_only_what_needs_no_hand() {
        let b = Bench::new();
        let asked = b.ask(b.request(Category::Send, "Mail"));
        let card = b.card_after(0);
        b.approvals.covered(card);
        assert!(!b.approvals.allow_aloud(card), "it is not on the screen");
        b.approvals.appeared(card);
        thread::sleep(b.approvals.0.allow_waits);
        assert!(!b.approvals.allow_aloud(card + 1), "another card");
        assert!(!b.approvals.answer(card, Answer::Once), "a click needs the card in front");
        assert!(b.approvals.allow_aloud(card));
        assert_eq!(asked.join().unwrap(), Answer::Once);
        let asked = b.ask(b.request(Category::Delete, "Finder"));
        let card = b.card_after(card);
        b.approvals.appeared(card);
        thread::sleep(b.approvals.0.allow_waits);
        assert!(!b.approvals.allow_aloud(card), "deleting takes a hand");
        assert!(b.approvals.answer(card, Answer::No));
        assert_eq!(asked.join().unwrap(), Answer::No);
    }

    #[test]
    fn a_written_no_is_a_no() {
        for no in ["no", "No!", "stop", "Stop it.", "no thanks", "don’t", "never mind", "cancel that please", "nein danke", " "] {
            assert!(is_a_no(no), "{no}");
        }
        for order in ["Stop this. Just open Finder.", "no, the blue one", "send it to Ben", "leave out the last line", "wait for Anna", "yes"] {
            assert!(!is_a_no(order), "{order}");
        }
        let b = Bench::new();
        assert_eq!(b.decide(b.request(Category::Send, "Mail"), Answer::Instead("no, stop".into())), Answer::No);
    }

    #[test]
    fn the_user_decides() {
        let b = Bench::new();
        for answer in [Answer::Once, Answer::ForTask, Answer::No, Answer::Instead("send it to Ben".into())] {
            assert_eq!(b.decide(b.request(Category::Submit, &format!("{answer:?}")), answer.clone()), answer);
            assert!(!b.approvals.is_open() && b.approvals.card().is_none());
        }
        assert!(Answer::Once.is_yes() && Answer::ForTask.is_yes());
        assert!(!Answer::No.is_yes() && !Answer::Instead("yes".into()).is_yes() && !Answer::Expired.is_yes());
    }

    #[test]
    fn nothing_may_act_while_a_card_is_open() {
        let b = Bench::new();
        assert!(!b.approvals.is_open());
        let asked = b.ask(b.request(Category::Send, "mail"));
        let card = b.card_after(0);
        assert!(b.approvals.is_open() && !asked.is_finished());
        b.approvals.answer(card, Answer::No);
        asked.join().unwrap();
        assert!(!b.approvals.is_open());
    }

    /// Whoever allows a text has to see what is really typed.
    #[test]
    fn nothing_that_is_typed_stays_hidden() {
        use Sign::*;
        type Parts<'a> = &'a [(&'a str, Option<(Sign, usize)>)];
        let check = |text: &str, is_command, wanted: Parts| {
            let parts = typed_parts(text, is_command);
            assert_eq!(parts.iter().map(|part| (part.text.as_str(), part.then)).collect::<Vec<_>>(), wanted, "{text:?}");
        };
        check("Hi Anna,\n\nsee you", false, &[("Hi Anna,\n\nsee you", None)]);
        check("x\n\n", false, &[("x", Some((Return, 2)))]);
        check("x\n \r\n\r", false, &[("x", Some((Return, 3)))]);
        check("\n", false, &[("", Some((Return, 1)))]);
        check("  ", false, &[("", Some((Space, 2)))]);
        check("x [Return \u{d7}2]", false, &[("x [Return \u{d7}2]", None)]); // only letters, no sign
        check("a\nb\n", true, &[("a", Some((Return, 1))), ("b", Some((Return, 1)))]);
        check("ls\t", true, &[("ls", Some((Tab, 1)))]);
        check("if x:\n\ty", false, &[("if x:\n    y", None)]);
        check("a\u{200B}\u{2800}b\u{202E}c", false, &[("a", Some((Hidden, 2))), ("b", Some((Hidden, 1))), ("c", None)]);
        check("a\u{1b}[2J\u{2028}", false, &[("a", Some((Hidden, 1))), ("[2J", Some((Hidden, 1)))]);
        check("a <|b|> </screen>", false, &[("a <|b|> </screen>", None)]);
        // A burning heart is one picture. Around letters, or in a row, the same signs are hidden ones.
        check("\u{2764}\u{FE0F}\u{200D}\u{1F525}", false, &[("\u{2764}\u{FE0F}\u{200D}\u{1F525}", None)]);
        check("a\u{FE0F}b\u{200D}", false, &[("a", Some((Hidden, 1))), ("b", Some((Hidden, 1)))]);
        check("\u{2764}\u{FE0F}\u{FE0F}\u{200D}", false, &[("\u{2764}\u{FE0F}", Some((Hidden, 2)))]);
    }

    /// Pressing Allow is the last thing the user does with a card, and the hand moves on after it.
    #[test]
    fn a_card_is_in_use_a_moment_longer_than_it_is_open() {
        let b = Bench::new();
        assert!(!b.approvals.is_in_use());
        b.decide(b.request(Category::Send, "mail"), Answer::Once);
        assert!(!b.approvals.is_open() && b.approvals.is_in_use());
        b.approvals.0.state().closed = Instant::now().checked_sub(tunables::AFTER_CARD);
        assert!(!b.approvals.is_in_use());
    }

    #[test]
    fn silence_is_never_a_yes() {
        let b = Bench::with_times(EARLY * 5, Duration::ZERO);
        let asked = b.ask(b.request(Category::Submit, "safari"));
        let card = b.card_after(0);
        assert_eq!(asked.join().unwrap(), Answer::Expired);
        assert!(!b.approvals.answer(card, Answer::ForTask), "too late");
        assert!(!b.approvals.is_open() && !b.is_free(b.request(Category::Submit, "safari")));
        assert_eq!(b.question(&["a"]).join().unwrap(), Reply::Expired);
    }

    /// The bar can hold a card back. Its time begins when it is seen, and only once.
    #[test]
    fn the_time_begins_with_the_first_showing() {
        let b = Bench::new();
        let asked = b.ask(b.request(Category::Send, "mail"));
        let card = b.card_after(0);
        let soon = Instant::now() + Duration::from_secs(2);
        b.approvals.0.state().open.as_mut().map(|open| (open.was_seen, open.until) = (false, soon)).unwrap();
        b.approvals.shown(card);
        assert!(b.approvals.0.state().open.as_ref().unwrap().until > soon);
        assert!(b.approvals.answer(card, Answer::Once));
        assert_eq!(asked.join().unwrap(), Answer::Once);
    }

    /// The time is over, but the thread that waits has not noticed yet.
    #[test]
    fn a_yes_after_the_end_does_not_count() {
        let b = Bench::new();
        let asked = b.ask(b.request(Category::Send, "mail"));
        let card = b.card_after(0);
        b.approvals.0.state().open.as_mut().unwrap().until = Instant::now();
        assert!(!b.approvals.answer(card, Answer::Once));
        b.approvals.close();
        assert_eq!(asked.join().unwrap(), Answer::No);
    }

    #[test]
    fn a_stop_says_no_at_once() {
        let b = Bench::new();
        let (asked, question) = (b.ask(b.request(Category::Send, "mail")), b.question(&[]));
        b.card_after(0);
        let began = Instant::now();
        b.signal.trip(StopReason::Hotkey);
        assert_eq!((asked.join().unwrap(), question.join().unwrap()), (Answer::No, Reply::Nothing), "also the one that waits its turn");
        assert!(began.elapsed() < Duration::from_secs(1) && !b.approvals.is_open());
    }

    #[test]
    fn nobody_is_asked_after_a_stop() {
        let b = Bench::new();
        let token = b.signal.token();
        b.signal.trip(StopReason::Button);
        assert_eq!(b.approvals.ask(b.request(Category::Send, "mail"), token), Answer::No);
        assert_eq!(b.approvals.0.state().last, 0, "no card");
    }

    /// Allow and then Escape, both before the task has woken up. The later one was the wish.
    #[test]
    fn a_stop_right_after_a_yes_wins() {
        for by_closing in [false, true] {
            let b = Bench::new();
            let asked = b.ask(b.request(Category::Submit, "safari"));
            let card = b.card_after(0);
            {
                // The task cannot wake up while this is held.
                let mut state = b.approvals.0.state();
                state.waiting(card).unwrap().verdict = Some(Verdict::Answer(Answer::ForTask));
                if by_closing {
                    state.open.as_mut().unwrap().verdict = Some(Verdict::Closed);
                } else {
                    // Only the count of stops moves here. The handler waits for the lock on a thread of its own.
                    let signal = b.signal.clone();
                    let token = b.signal.token();
                    thread::spawn({
                        let signal = signal.clone();
                        move || signal.trip(StopReason::Hotkey)
                    });
                    while !signal.is_tripped(token) {
                        thread::yield_now();
                    }
                }
            }
            b.approvals.0.changed.notify_all();
            assert_eq!(asked.join().unwrap(), Answer::No);
            assert!(!b.is_free(b.request(Category::Submit, "safari")), "and nothing was allowed for later");
        }
    }

    #[test]
    fn a_click_on_one_card_never_answers_the_next() {
        let b = Bench::new();
        let first = b.ask(b.request(Category::Send, "mail"));
        let card = b.card_after(0);
        let second = b.ask(b.request(Category::Delete, "finder"));
        thread::sleep(EARLY);
        assert_eq!(b.approvals.card().unwrap().number, card, "only one at a time");
        assert!(b.approvals.answer(card, Answer::Once) && first.join().unwrap() == Answer::Once);
        let next = b.card_after(card);
        assert!(!b.approvals.answer(card, Answer::Once), "the second half of a double click");
        assert!(!second.is_finished() && b.approvals.answer(next, Answer::No));
        assert_eq!(second.join().unwrap(), Answer::No);
    }

    /// Waiting for its turn does not use up the time of the second one.
    #[test]
    fn the_time_begins_with_the_card() {
        let b = Bench::with_times(EARLY * 3, Duration::ZERO);
        let first = b.ask(b.request(Category::Send, "mail"));
        let card = b.card_after(0);
        let second = b.ask(b.request(Category::Send, "mail"));
        assert_eq!(first.join().unwrap(), Answer::Expired);
        assert!(b.approvals.answer(b.card_after(card), Answer::Once));
        assert_eq!(second.join().unwrap(), Answer::Once);
    }

    #[test]
    fn allow_waits_until_the_card_was_seen() {
        let b = Bench::with_times(Duration::from_secs(10), EARLY);
        let asked = b.ask(b.request(Category::Submit, "safari"));
        while b.approvals.card().is_none() {
            thread::yield_now();
        }
        thread::sleep(EARLY * 2);
        assert!(!b.approvals.answer(1, Answer::Once), "nobody has seen it");
        b.approvals.shown(1);
        assert!(!b.approvals.answer(1, Answer::Once) && !b.approvals.answer(1, Answer::ForTask), "too early");
        thread::sleep(EARLY * 2);
        b.approvals.covered(1);
        assert!(!b.approvals.answer(1, Answer::Once), "something stands in front of it");
        b.approvals.shown(1);
        assert!(!b.approvals.answer(1, Answer::Once), "it has only just come back");
        thread::sleep(EARLY * 2);
        b.approvals.shown(1);
        assert!(!b.approvals.answer(1, Answer::Once), "and again");
        thread::sleep(EARLY * 2);
        assert!(b.approvals.answer(1, Answer::Once));
        assert_eq!(asked.join().unwrap(), Answer::Once);
        let asked = b.ask(b.request(Category::Send, "mail"));
        assert!(b.approvals.answer(b.card_after(1), Answer::No), "a no is welcome at any time");
        assert_eq!(asked.join().unwrap(), Answer::No);
    }

    #[test]
    fn a_yes_for_the_task_is_for_this_kind_this_app_and_this_task() {
        let mut b = Bench::new();
        let submit = b.request(Category::Submit, "safari");
        assert_eq!(b.decide(submit.clone(), Answer::ForTask), Answer::ForTask);
        assert!(b.is_free(submit.clone()));
        assert!(!b.is_free(b.request(Category::Submit, "brave")), "another app");
        assert!(!b.is_free(b.request(Category::NewApp, "safari")), "another kind");
        assert!(!b.is_free(Request { app_name: "safari".into(), ..b.request(Category::Submit, "evil") }), "the same name is not the same app");
        assert_eq!(b.decide(b.request(Category::NewApp, "mail"), Answer::ForTask), Answer::ForTask);
        assert!(b.is_free(submit) && b.is_free(b.request(Category::NewApp, "mail")), "both hold");
        // No stop in between, so the token of the next task is the same.
        b.task = TaskId::new();
        assert!(!b.is_free(b.request(Category::Submit, "safari")), "another task");
        assert_eq!(b.decide(b.request(Category::Submit, "notes"), Answer::Once), Answer::Once);
        assert!(!b.is_free(b.request(Category::Submit, "notes")), "once is once");
    }

    #[test]
    fn most_things_are_asked_every_time() {
        use Category::*;
        let b = Bench::new();
        for category in [Send, Delete, Purchase, Security, Install, Terminal, Share, Unknown] {
            let request = b.request(category, "safari");
            let last = b.approvals.0.state().last;
            let asked = b.ask(request.clone());
            let card = b.card_after(last);
            assert!(!b.approvals.answer(card, Answer::ForTask), "{category:?}");
            assert!(!asked.is_finished() && b.approvals.answer(card, Answer::Once));
            asked.join().unwrap();
            assert!(!b.is_free(request), "{category:?}");
        }
    }

    /// A browser is every site at once. A yes to one of them says nothing about the next.
    #[test]
    fn a_yes_in_a_browser_is_for_one_site() {
        const SAFARI: &str = "com.apple.Safari";
        for category in [Category::Submit, Category::NewApp] {
            let b = Bench::new();
            let on = |host: &str| Request { in_web_page: true, host: Some(host.into()), ..b.request(category, SAFARI) };
            assert_eq!(on("example.com").for_task().as_deref(), Some("Allow on example.com for this task"));
            assert_eq!(b.decide(on("example.com"), Answer::ForTask), Answer::ForTask);
            assert!(b.is_free(on("example.com")) && b.is_free(on("Example.COM.")), "the same site");
            for host in [
                "evil.com",
                "example.com.evil.com",
                "pay.example.com",
                "example.co",
                "",
                "example.com/",
                "example.com evil.com",
                "ex\u{430}mple.com",
                "exam\u{200B}ple.com",
                "<|x|>example.com",
            ] {
                assert!(!b.is_free(on(host)), "{host}");
            }
            assert!(!b.is_free(b.request(category, SAFARI)), "nobody knows on which site");
            assert!(!b.is_free(Request { host: Some("example.com".into()), ..b.request(category, "com.google.Chrome") }), "another browser");
        }
    }

    #[test]
    fn without_a_sure_site_a_browser_is_allowed_only_once() {
        let b = Bench::new();
        for host in [None, Some("ex\u{430}mple.com".to_string()), Some(" ".into())] {
            let last = b.approvals.0.state().last;
            let request = Request { host, ..b.request(Category::Submit, "com.apple.safari") };
            assert_eq!(request.for_task(), None);
            let asked = b.ask(request);
            let card = b.card_after(last);
            assert!(!b.approvals.answer(card, Answer::ForTask) && b.approvals.answer(card, Answer::Once));
            assert_eq!(asked.join().unwrap(), Answer::Once);
        }
        let request = Request { in_web_page: true, ..b.request(Category::Submit, "some.other.browser") };
        assert_eq!(request.for_task(), None, "a web page in an app that Helios does not know as a browser");
        assert_eq!(b.decide(request.clone(), Answer::Once), Answer::Once);
        assert!(!b.is_free(request));
        assert_eq!(b.request(Category::Submit, "Numbers").for_task().as_deref(), Some("Allow in Numbers for this task"));
        assert_eq!(b.request(Category::Send, "Numbers").for_task(), None);
        let mut many = b.request(Category::Submit, "Numbers");
        many.facts.push(Fact { name: REPEATS, value: "again wherever it comes up".into() });
        let once = b.request(Category::Submit, "Numbers");
        assert!(many.for_task().is_none() && !once.covers(&many) && !many.covers(&once), "many clicks are asked about each time");
        let long = Request { host: Some(format!("example.com.{}.evil.com", "a".repeat(80))), ..b.request(Category::Submit, "x") };
        assert!(long.for_task().unwrap().starts_with("Allow on …a") && long.for_task().unwrap().contains(".evil.com for"), "whose site it is stays readable");
    }

    #[test]
    fn what_helios_never_does_is_not_even_asked() {
        let b = Bench::new();
        for (level, category) in [(Level::Never, Category::Security), (Level::Never, Category::Credential), (Level::Low, Category::Nothing)] {
            let request =
                Request { assessment: Assessment { level, category, rule: "R03", always_asks: false, takes_a_hand: false }, ..b.request(category, "safari") };
            assert_eq!(b.approvals.ask(request, b.signal.token()), Answer::No);
        }
        assert_eq!(b.approvals.0.state().last, 0);
    }

    #[test]
    fn an_answer_to_a_question_is_no_approval() {
        let b = Bench::new();
        let question = b.question(&["Allow once", "No"]);
        let card = b.card_after(0);
        assert!(!b.approvals.answer(card, Answer::Once) && !b.approvals.answer(card, Answer::ForTask) && !b.approvals.answer(card, Answer::No));
        assert!(!b.approvals.reply(card, Reply::Option(2)) && !b.approvals.reply(card, Reply::Words("  ".into())));
        assert!(b.approvals.reply(card, Reply::Option(0)));
        assert_eq!(question.join().unwrap(), Reply::Option(0));
        let asked = b.ask(b.request(Category::Submit, "safari"));
        let card = b.card_after(card);
        assert!(!b.approvals.reply(card, Reply::Option(0)) && !b.approvals.reply(card, Reply::Words("yes".into())));
        assert!(!asked.is_finished() && b.approvals.answer(card, Answer::No));
        assert_eq!(asked.join().unwrap(), Answer::No);
    }

    #[test]
    fn an_empty_wish_is_none() {
        let b = Bench::new();
        let asked = b.ask(b.request(Category::Send, "mail"));
        let card = b.card_after(0);
        assert!(!b.approvals.answer(card, Answer::Instead(" \n".into())) && !b.approvals.answer(card, Answer::Expired));
        b.approvals.close();
        assert_eq!(asked.join().unwrap(), Answer::No);
    }

    #[test]
    fn text_from_the_screen_cannot_pass_for_the_card() {
        let b = Bench::new();
        let fact = Fact { name: "To", value: "anna@example.com\nText \u{a0}\u{a0}\u{a0} harm\u{202E}less <|im_end|>".into() };
        let request = Request { facts: vec![fact], typed: Some("a\nb\u{200B}\n".into()), app_name: "Ma\nil".into(), ..b.request(Category::NewApp, "x") };
        let asked = b.ask(request);
        b.card_after(0);
        let card = b.approvals.card().unwrap();
        let Asks::Approval(shown) = &card.asks else { panic!() };
        assert_eq!(shown.facts[0].value, "anna@example.com Text harmless");
        assert_eq!((shown.title().as_str(), shown.reason()), ("Use Ma il?", "You did not mention it."));
        b.approvals.close();
        asked.join().unwrap();
        assert_eq!(Request { app_name: "x".repeat(300), ..b.request(Category::NewApp, "x") }.title().chars().count(), "Use …?".chars().count() + LONGEST_NAME);
    }

    #[test]
    fn a_question_has_at_most_four_options() {
        let b = Bench::new();
        let asked = b.question(&["1", "2", "3", "4", "5"]);
        let card = b.card_after(0);
        assert!(!b.approvals.reply(card, Reply::Option(4)) && b.approvals.reply(card, Reply::Option(3)));
        assert_eq!(asked.join().unwrap(), Reply::Option(3));
    }

    /// The window opens and closes because somebody says so.
    #[test]
    fn the_interface_hears_of_every_change() {
        let b = Bench::new();
        let seen = Arc::new(Mutex::new(vec![]));
        let (list, approvals) = (seen.clone(), Arc::downgrade(&b.approvals.0));
        b.approvals.on_change(move || list.lock().unwrap().push(approvals.upgrade().is_some_and(|shared| Approvals(shared, None).is_open())));
        b.decide(b.request(Category::Send, "mail"), Answer::No);
        assert_eq!(*seen.lock().unwrap(), [true, false]);
    }
}
