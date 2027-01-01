//! Carries out the short orders of `short` in the app in front: by the same hand, rules and cards as every other action, with no model. What is answered
//! is only what was seen afterwards.
use super::*;
use crate::short::{self, Deed, Done};
use helios_actions::{Action, Combo, Role, Step};
use helios_core::Rect;
use helios_platform::{Element, State, Tree};
use std::thread;

/// For so long "again" and "the other way" are about the order before.
const STILL_MEANT: Duration = Duration::from_secs(30);
/// So long it scrolls on at the most.
const KEEPS_ON: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });
/// Between two steps of that, so that one can read along and say stop.
const BETWEEN_STEPS: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 700 });

/// The short order before this sentence.
pub(super) struct Last {
    pub(super) done: Done,
    pub(super) pid: u32,
    pub(super) when: Instant,
}

/// What came of one action.
enum Came {
    Moved,
    Still,
    /// The user has said no, and maybe what they want instead.
    Declined(Option<String>),
    Refused,
    /// Something held Helios before it was done: the hand of the user, or their voice.
    Held,
    /// There is no way to do this here that needs no model.
    NoWay,
}

/// One try: what came of it, and the action with its verdict, if one was carried out.
struct Tried {
    came: Came,
    action: Option<(Action, Option<Verdict>)>,
    /// Nothing was sent, because the screen was another one by then.
    may_retry: bool,
}
impl Tried {
    fn note(&self, seat: &Seat, record: &mut Record) {
        if let Some((action, verdict)) = &self.action {
            record.acted(action, seat.pressed_role(), verdict.as_ref());
        }
    }
}

impl Answers {
    /// None: this is no short order, or not one that can be done without a model here. Then the sentence goes the way of every other.
    pub(super) fn short_order(&self, task: &NewTask, screen: Option<&Screen>, record: &mut Record, stop: StopToken) -> Result<Option<Phase>, Problem> {
        // Whatever is said next is about this sentence and no longer about an order before it.
        let last = lock(&self.short).take();
        let Some(screen) = screen else { return Ok(None) };
        let is_theirs = |app: &&App| app.pid != screen.hand.own_pid && !is_own(app.pid);
        let (Some(app), Some(order)) = (task.starting_app.as_ref().filter(is_theirs), short::order(&task.request)) else { return Ok(None) };
        let before = last.filter(|last| last.pid == app.pid && last.when.elapsed() < STILL_MEANT).map(|last| last.done);
        let Some(done @ (deed, _)) = short::resolved(order, before) else { return Ok(None) };
        if deed.needs_browser() && Group::of(&app.id.0) != Some(Group::Browser) {
            return Ok(None);
        }
        let find = |name: &str| self.hands.find_app(name);
        let Some(mut seat) = screen.sit(&app.name, &find, task, &task.request, false, stop)?.seat else { return Ok(None) };
        seat.look_briefly(true);
        let end = match deed {
            Deed::Top | Deed::Bottom | Deed::KeepDown | Deed::KeepUp => self.scroll_on(&mut seat, deed, record, stop)?,
            _ => self.once(&mut seat, task, done, record, stop)?,
        };
        let Some(end) = end else { return Ok(None) };
        *lock(&self.short) = Some(Last { done, pid: app.pid, when: Instant::now() });
        lock(&self.talk).by_user += &format!("{}\n", task.request);
        let text = end.text();
        self.journal.note("helios", || format!("(without the model) {text}"));
        record.note(&text);
        let claim = if matches!(end, Phase::Done(_)) { Claim::Done } else { Claim::NotDone };
        self.keep(Message::new(Speaker::User, task.request.clone()), record, (text, claim), None);
        Ok(Some(end))
    }

    /// An order that is one action.
    fn once(&self, seat: &mut Seat, task: &NewTask, done: Done, record: &mut Record, stop: StopToken) -> Result<Option<Phase>, Problem> {
        let mut step = self.short_step(seat, done, None, stop)?;
        // A page that was still loading has changed between the look and the turn. Only a scroll is tried again: a key for a tab or a size that went
        // out twice would do twice what was asked for once.
        if step.may_retry && matches!(done.0, Deed::ScrollDown | Deed::ScrollUp) {
            step = self.short_step(seat, done, None, stop)?;
        }
        step.note(seat, record);
        Ok(match step.came {
            Came::NoWay => None,
            Came::Moved => Some(Phase::Done(done_words(done.0).into())),
            // Nothing was seen to change, and that is said as what it is.
            Came::Still => Some(Phase::Unconfirmed(still_words(done.0).into())),
            Came::Declined(instead) => {
                // What the user has written on the card instead is what they want next. A task runs, so it is taken.
                if let Some(words) = instead {
                    let _ = self.add(NewTask { request: words, ..task.clone() });
                }
                Some(Phase::NotDone("All right, I did not do it.".into()))
            }
            // Also where the window could not be read afterwards, so nobody knows whether it was pressed.
            Came::Refused => Some(Phase::NotDone("That did not work, as far as I can see.".into())),
            Came::Held => Some(Phase::NotDone("You took over, so I stopped.".into())),
        })
    }

    /// Step after step, until nothing moves any more: to the top or the bottom in long steps, and slowly while the user reads along.
    fn scroll_on(&self, seat: &mut Seat, deed: Deed, record: &mut Record, stop: StopToken) -> Result<Option<Phase>, Problem> {
        let is_slow = matches!(deed, Deed::KeepDown | Deed::KeepUp);
        let arbiter = seat.hand().arbiter.clone();
        let (since, epoch, mut has_moved, mut refused) = (Instant::now(), arbiter.epoch(), false, 0);
        let done = |text: &str| Ok(Some(Phase::Done(text.into())));
        loop {
            self.signal.check(stop)?;
            if arbiter.epoch() != epoch {
                return done("You took over, so I stopped.");
            }
            // Whatever the user has written meanwhile comes now. A mere "stop" is done with that.
            if self.has_more() {
                self.said_meanwhile(&approval::is_a_no);
                return done("I stopped scrolling.");
            }
            if since.elapsed() >= KEEPS_ON {
                return done("I stopped scrolling after a while.");
            }
            // While the user speaks nothing moves, and maybe they say stop.
            if arbiter.current().is_none() {
                let step = self.short_step(seat, (deed, is_slow), Some(epoch), stop)?;
                // Of a long way one line is kept, and not one for every step.
                if !has_moved {
                    step.note(seat, record);
                }
                // A page that loads more while it is turned has changed between the look and the turn. Then it is looked at again.
                refused = if step.may_retry { refused + 1 } else { 0 };
                match step.came {
                    Came::Moved => has_moved = true,
                    // It may have been turned already.
                    Came::Held => return done("You took over, so I stopped."),
                    Came::Refused if step.may_retry && refused < 3 => {}
                    Came::Still if !has_moved => return Ok(Some(Phase::Unconfirmed(still_words(deed).into()))),
                    Came::Still if is_slow => {
                        let way = if deed == Deed::KeepDown { "down" } else { "up" };
                        return done(&format!("Scrolled {way} until nothing moved any more."));
                    }
                    Came::Still => return done(done_words(deed)),
                    Came::NoWay if !has_moved => return Ok(None),
                    _ if has_moved => return done("I stopped scrolling."),
                    _ => return Ok(Some(Phase::NotDone("That did not work, as far as I can see.".into()))),
                }
            }
            let next = Instant::now() + if is_slow { BETWEEN_STEPS } else { Duration::ZERO };
            loop {
                self.signal.check(stop)?;
                if Instant::now() >= next {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    /// One look, one action, and one look at what came of it. `since`: nothing is done if the user has taken over since then.
    fn short_step(&self, seat: &mut Seat, done: Done, since: Option<helios_core::Epoch>, stop: StopToken) -> Result<Tried, Problem> {
        let arbiter = seat.hand().arbiter.clone();
        seat.look(&|_| (), stop)?;
        let epoch = arbiter.epoch();
        if since.is_some_and(|since| since != epoch) {
            return Ok(Tried { came: Came::Held, action: None, may_retry: false });
        }
        let Some(action) = action_for(seat, done) else { return Ok(Tried { came: Came::NoWay, action: None, may_retry: false }) };
        // What a scroll turns. What lies around it stays where it is, and says nothing about whether it has moved.
        let turned = if let Action::Scroll { on, .. } = &action { seat.scene().and_then(|scene| scene.element(on).cloned()) } else { None };
        let before = seat.tree().map(|tree| places(tree, turned.as_ref())).unwrap_or_default();
        let by_user = seat.work.by_user.clone();
        seat.forget_tries();
        let line = seat.act(&Step { action: action.clone(), expect: String::new() }, stop, &|_, _, _| false)?;
        let verdict = seat.verdict().cloned();
        let came = match verdict {
            _ if seat.was_broken_off => Came::Held,
            Some(Verdict::Declined) => Came::Declined(seat.instead(&by_user)),
            Some(Verdict::Refused) => Came::Refused,
            _ => {
                let is_scroll = matches!(done.0, Deed::ScrollDown | Deed::ScrollUp | Deed::Top | Deed::Bottom | Deed::KeepDown | Deed::KeepUp);
                let is_zoom = matches!(done.0, Deed::ZoomIn | Deed::ZoomOut | Deed::NormalSize);
                let mut has_moved = !is_scroll && seat.went_well();
                // The rules of the hand do not see that something has only moved: it reads the same. Nobody looks while something holds Helios, which
                // would wait for that to end.
                if !has_moved && (is_scroll || is_zoom) {
                    if arbiter.epoch() == epoch {
                        seat.look(&|_| (), stop)?;
                        has_moved = seat.tree().is_some_and(|after| has_shifted(&before, &places(after, turned.as_ref())));
                    } else {
                        has_moved = seat.went_well();
                    }
                }
                if has_moved { Came::Moved } else { Came::Still }
            }
        };
        // What was only moved counts as done, although the hand has seen nothing.
        let seen = if matches!(came, Came::Moved) { Some(Verdict::Confirmed) } else { verdict };
        let action = (!matches!(came, Came::Held)).then_some((action, seen));
        // The hand looks at the screen once more before it does anything, and says so if that is why it did nothing.
        let may_retry = matches!(came, Came::Refused) && line.starts_with("not done: the screen changed");
        Ok(Tried { came, action, may_retry })
    }
}

/// What does it here, in the window that was just looked at. None: a model has to find the way.
fn action_for(seat: &mut Seat, (deed, is_bit): Done) -> Option<Action> {
    let is_browser = Group::of(&seat.work.app.id.0) == Some(Group::Browser);
    let press = |keys: &str| Some(Action::Press { keys: Combo::parse(keys)?, times: 1 });
    // A list or an area is turned. Where none is listed, a browser shows nothing that a key would surely move, and other apps turn their pages with keys.
    let scrollable = seat.scrollable();
    let scroll = |to: helios_actions::Side, pages: u8, keys: &str| match scrollable.clone() {
        Some(on) => Some(Action::Scroll { on, to, pages }),
        None if !is_browser => press(keys),
        None => None,
    };
    use helios_actions::Side::{Down, Up};
    match deed {
        // With keys there is no less than a page: an arrow would move a selection or a slider instead.
        Deed::ScrollDown | Deed::KeepDown if is_bit => scroll(Down, screen::A_BIT, "pagedown"),
        Deed::ScrollUp | Deed::KeepUp if is_bit => scroll(Up, screen::A_BIT, "pageup"),
        Deed::ScrollDown | Deed::KeepDown => scroll(Down, 1, "pagedown"),
        Deed::ScrollUp | Deed::KeepUp => scroll(Up, 1, "pageup"),
        // Not with a key in a browser: home winds a video back.
        Deed::Top => scroll(Up, 5, "home"),
        Deed::Bottom => scroll(Down, 5, "end"),
        Deed::NextTab => press("ctrl+tab"),
        Deed::PreviousTab => press("ctrl+shift+tab"),
        Deed::NewTab => press("cmd+t"),
        Deed::CloseTab => press("cmd+w"),
        Deed::ReopenTab => press("cmd+shift+t"),
        Deed::Back => way(seat, "cmd+left", ["back", "go back"]),
        Deed::Forward => way(seat, "cmd+right", ["forward", "go forward"]),
        Deed::Reload => press("cmd+r"),
        Deed::ZoomIn if is_browser => press("cmd+equal"),
        Deed::ZoomOut if is_browser => press("cmd+minus"),
        Deed::NormalSize if is_browser => press("cmd+0"),
        // Elsewhere these keys can do anything: in a spreadsheet they delete cells. There only what the app's own menus call so is chosen.
        Deed::ZoomIn => seat.command("View > Zoom In").map(Action::Menu),
        Deed::ZoomOut => seat.command("View > Zoom Out").map(Action::Menu),
        Deed::NormalSize => seat.command("View > Actual Size").map(Action::Menu),
    }
}

/// Back or forward. In a field of text the keys for it only move inside of the text, so then it is the button of the browser.
fn way(seat: &Seat, keys: &str, names: [&str; 2]) -> Option<Action> {
    let scene = seat.scene()?;
    let takes_text = |element: &Element| matches!(element.role, Role::Field | Role::TextArea | Role::SecureField);
    if !scene.tree.elements.iter().any(|element| takes_text(element) && element.states.contains(&State::Focused)) {
        return Some(Action::Press { keys: Combo::parse(keys)?, times: 1 });
    }
    let is_it = |id: &String| {
        scene.window_of(id).is_none()
            && scene
                .element(id)
                .is_some_and(|element| !element.in_page && element.role == Role::Button && names.contains(&element.label.to_lowercase().as_str()))
    };
    scene.choices().pressable.into_iter().find(is_it).map(Action::Click)
}

/// Where everything stands, by what it is.
type Places = Vec<(String, [i64; 4])>;

/// With `within`, only what lies inside of it.
fn places(tree: &Tree, within: Option<&Element>) -> Places {
    let whole = |rect: Rect| [rect.x, rect.y, rect.width, rect.height].map(|side| side.round() as i64);
    let frame = within.and_then(|element| element.visible);
    let is_inside = |element: &&Element| frame.is_none_or(|frame| element.visible.is_some_and(|part| part != frame && frame.contains(part.center())));
    tree.elements.iter().filter(is_inside).map(|element| (format!("{:?} {}", element.role, element.label), whole(element.frame))).collect()
}

/// Something stands somewhere else, or several things are gone and others have come: what is scrolled away is not listed at all. A single line that
/// reads otherwise, such as a clock, is no movement.
fn has_shifted(before: &Places, after: &Places) -> bool {
    let has_moved = before.iter().any(|(name, at)| {
        let mut there = after.iter().filter(|(other, _)| other == name).peekable();
        there.peek().is_some() && !there.any(|(_, now)| now == at)
    });
    let missing = |from: &Places, in_other: &Places| from.iter().filter(|(name, _)| !in_other.iter().any(|(other, _)| other == name)).count();
    has_moved || missing(before, after) >= 2 && missing(after, before) >= 2
}

fn done_words(deed: Deed) -> &'static str {
    match deed {
        Deed::ScrollDown | Deed::KeepDown => "Scrolled down.",
        Deed::ScrollUp | Deed::KeepUp => "Scrolled up.",
        Deed::Top => "Went to the top.",
        Deed::Bottom => "Went to the bottom.",
        Deed::NextTab => "Went to the next tab.",
        Deed::PreviousTab => "Went to the previous tab.",
        Deed::NewTab => "Opened a new tab.",
        Deed::CloseTab => "Closed the tab.",
        Deed::ReopenTab => "Opened the closed tab again.",
        Deed::Back => "Went back.",
        Deed::Forward => "Went forward.",
        Deed::Reload => "Reloaded the page.",
        Deed::ZoomIn => "Zoomed in.",
        Deed::ZoomOut => "Zoomed out.",
        Deed::NormalSize => "Back to normal size.",
    }
}

/// When the check after the action has seen no change.
fn still_words(deed: Deed) -> &'static str {
    match deed {
        Deed::ScrollDown | Deed::KeepDown | Deed::Bottom => "Nothing moved. This may be the end.",
        Deed::ScrollUp | Deed::KeepUp | Deed::Top => "Nothing moved. This may be the top.",
        Deed::Reload => "I reloaded, and the page looks the same.",
        _ => "Nothing changed.",
    }
}
