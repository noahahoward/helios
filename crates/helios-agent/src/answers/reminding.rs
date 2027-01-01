//! Reminders for a time of day, and what is asked about them. All of it is done without a model.
use super::{Answers, Coming, Record, lock, step_card};
use crate::{
    Approvals, NewTask, Phase,
    times::{self, Asked, Sort, Which},
    tools::{Call, Claim},
    trace,
};
use helios_core::{Problem, StopToken};
use helios_engine::{Message, Speaker};
use helios_platform::Moment;
use std::time::{Duration, SystemTime};

/// With one of these in front, "my reminders" are most likely theirs.
const OWN_REMINDERS: [&str; 3] = ["Reminders", "Calendar", "Clock"];
/// What an alarm is kept as, so that "cancel my alarm" takes no reminder with it.
const ALARM: &str = "Your alarm";
const WAKE: &str = "Time to wake up";
const ALARM_FOR: &str = "Alarm: ";
const WAKE_FOR: &str = "Wake up: ";
const REMINDER: &str = "Your reminder";

/// A time of day as it was read once for an order. A yes to a card may take long, and it is still this instant that is set.
#[derive(Debug, Clone, Copy)]
pub(super) struct Due {
    /// What the clock showed then.
    read: Moment,
    at: Moment,
    pub(super) instant: SystemTime,
    pub(super) minutes: u32,
}

impl Due {
    fn new((read, start): (Moment, SystemTime), at: times::At) -> Self {
        Self { read, at: at.moment, instant: start + Duration::from_secs(u64::from(at.minutes) * 60), minutes: at.minutes }
    }
    pub(super) fn words(&self) -> String {
        when_words(self.read, self.at)
    }
}

/// What a server outside gets to hear of an answer that names reminders. What stands in them was not said to it.
const NOT_FOR_OUTSIDE: &str = "Helios told the user their reminders.";

impl Answers {
    /// None if this is no order about reminders, or no time can be read from it. Then it goes on as any other request.
    pub(super) fn reminding(&self, task: &NewTask, record: &mut Record, is_outside: bool, stop: StopToken) -> Result<Option<Phase>, Problem> {
        let Some((now, start)) = self.hands.moment() else { return Ok(None) };
        let theirs = task.starting_app.as_ref().is_some_and(|app| OWN_REMINDERS.contains(&app.name.as_str()));
        let approvals = self.screen.as_ref().map(|screen| &screen.hand.approvals).filter(|approvals| approvals.asks_always());
        // Whether the answer says what stands in reminders that were set before.
        let mut names_reminders = true;
        let (text, claims) = match times::asked(&task.request, now) {
            None => return Ok(None),
            // Whoever wants to be asked before every step is asked on the way through the model, which has the card for it.
            Some(Asked::Set { .. }) if approvals.is_some() => return Ok(None),
            Some(Asked::Set { sort, at, about }) => {
                names_reminders = false;
                let kept_as = match (sort, about.is_empty()) {
                    (Sort::Reminder, true) => REMINDER.into(),
                    (Sort::Reminder, false) => about.clone(),
                    (Sort::Alarm, true) => ALARM.into(),
                    (Sort::Alarm, false) => format!("{ALARM_FOR}{about}"),
                    (Sort::Wake, true) => WAKE.into(),
                    (Sort::Wake, false) => format!("{WAKE_FOR}{about}"),
                };
                let due = Due::new((now, start), at);
                let call = Call::Timer { minutes: due.minutes, about: kept_as.clone() };
                let is_kept = self.hands.remind_at(due.instant, &kept_as)?;
                record.deeds.used(&call, true, false);
                record.used(&call, None, trace::End::Worked);
                (set_words(sort, &about, &due.words(), is_kept), Claim::Done)
            }
            Some(_) if theirs => return Ok(None),
            Some(asked) => {
                // What is about to be named stays private after it has rung or was cancelled.
                let words = self.reminder_words();
                lock(&self.talk).private.note(&words);
                match asked {
                    Asked::Cancel { which, alarms } => match self.cancel((&which, alarms), now, approvals, stop) {
                        Some(came) => came,
                        None => return Ok(None),
                    },
                    _ => (listed(&self.hands.reminders(), now), Claim::Nothing),
                }
            }
        };
        self.signal.check(stop)?;
        self.journal.note("helios", || format!("(without the model) {text}"));
        let kept = if is_outside && names_reminders { NOT_FOR_OUTSIDE.into() } else { text.clone() };
        record.note(&kept);
        lock(&self.talk).by_user += &format!("{}\n", task.request);
        self.keep(Message::new(Speaker::User, task.request.clone()), record, (kept, claims), None);
        Ok(Some(Phase::Done(text)))
    }

    /// What the user has written into their reminders. It is private, like their notes: no search and no address gets it.
    /// The words Helios puts there itself are not, or "alarm clock" could not be looked up.
    pub(super) fn reminder_words(&self) -> String {
        let own = |one: Coming| {
            if [ALARM, WAKE, REMINDER].contains(&one.about.as_str()) {
                return String::new();
            }
            let about = [ALARM_FOR, WAKE_FOR].iter().find_map(|label| one.about.strip_prefix(label)).unwrap_or(&one.about);
            about.to_string()
        };
        self.hands.reminders().into_iter().map(own).collect::<Vec<_>>().join("\n")
    }

    /// What a step is called on a card. A reminder for a time of day is shown with that time, which is the one that is set.
    pub(super) fn step_words(&self, call: &Call, clock: Option<Due>) -> String {
        match (call, clock) {
            (Call::Timer { about, .. }, Some(due)) => format!("remind you {} of \"{about}\"", due.words()),
            _ => call.plain(),
        }
    }

    /// The time of day these words of the user name, if they name one.
    pub(super) fn due(&self, words: &str) -> Option<Due> {
        let clock = self.hands.moment()?;
        times::time_of_day(words, clock.0).map(|at| Due::new(clock, at))
    }

    /// What is said about it, and what that claims. None if a reminder is named and there is none at all: then something else may
    /// be meant.
    fn cancel(&self, (which, alarms): (&Which, bool), now: Moment, approvals: Option<&Approvals>, stop: StopToken) -> Option<(String, Claim)> {
        let all = self.hands.reminders();
        if all.is_empty() {
            return (!matches!(which, Which::Named(_))).then(|| (listed(&all, now), Claim::Nothing));
        }
        let (noun, nouns) = if alarms { ("alarm", "alarms") } else { ("reminder", "reminders") };
        let of_that_sort: Vec<&Coming> = all.iter().filter(|one| !alarms || is_alarm(&one.about)).collect();
        if of_that_sort.is_empty() {
            return Some((format!("You have no alarm set. {}", listed(&all, now)), Claim::NotDone));
        }
        let picked: Vec<&Coming> = match which {
            Which::All => of_that_sort,
            Which::One if of_that_sort.len() == 1 => of_that_sort,
            Which::One => {
                let how = format!("Say which one to cancel by its time or what it is about, or say \"cancel all my {nouns}\".");
                return Some((format!("{} {how}", listed(&all, now)), Claim::Nothing));
            }
            Which::Named(named) => of_that_sort.into_iter().filter(|one| is_meant(one, named, now)).collect(),
        };
        if picked.is_empty() {
            return Some((format!("None of your {nouns} fits that. {}", listed(&all, now)), Claim::NotDone));
        }
        if picked.len() > 1 && *which != Which::All {
            return Some((format!("More than one fits that. {} Say its time, or say \"cancel all my {nouns}\".", listed(&all, now)), Claim::Nothing));
        }
        if let Some(approvals) = approvals {
            let what = match picked[..] {
                [one] => format!("cancel the {noun} {}", one_words(one, now)),
                _ => format!("cancel {} {nouns}", picked.len()),
            };
            if !approvals.ask(step_card(what), stop).is_yes() {
                return Some(("I did not cancel anything.".into(), Claim::NotDone));
            }
        }
        // One may have rung in this very moment.
        let gone: Vec<_> = picked.into_iter().filter(|one| self.hands.cancel_reminder(one.number)).collect();
        Some(match gone[..] {
            [] => ("That one is already over.".into(), Claim::NotDone),
            [one] => (format!("I cancelled it: {}.", one_words(one, now)), Claim::Done),
            _ => (format!("I cancelled your {} {nouns}.", gone.len()), Claim::Done),
        })
    }
}

fn is_alarm(about: &str) -> bool {
    about == ALARM || about == WAKE || about.starts_with(ALARM_FOR) || about.starts_with(WAKE_FOR)
}

/// By its day and time, or by every word being one of those it is about.
fn is_meant(one: &Coming, named: &[String], now: Moment) -> bool {
    let due = times::later(now, one.minutes);
    let day = named.iter().find_map(|word| match word.as_str() {
        "today" => Some(0),
        "tomorrow" => Some(1),
        _ => None,
    });
    if day.is_some_and(|days| {
        let meant = times::later(now, days * 1440);
        (due.year, due.month, due.day) != (meant.year, meant.month, meant.day)
    }) {
        return false;
    }
    let rest: Vec<&str> = named.iter().map(String::as_str).filter(|word| !matches!(*word, "today" | "tomorrow" | "for" | "at")).collect();
    if rest.is_empty() {
        return day.is_some();
    }
    if let Some(at) = times::time_of_day(&format!("at {}", rest.join(" ")), now) {
        // "6" is six in the morning as well as in the evening. "6 pm", "18:00" and "noon" are not.
        let is_exact = rest.iter().any(|word| word.ends_with("am") || word.ends_with("pm") || matches!(*word, "noon" | "midday" | "midnight"))
            || rest[0].starts_with('0')
            || rest[0].split(':').next().and_then(|hour| hour.parse::<u8>().ok()).is_some_and(|hour| hour > 12);
        let hours = if is_exact { at.moment.hour == due.hour } else { at.moment.hour % 12 == due.hour % 12 };
        if hours && at.moment.minute == due.minute {
            return true;
        }
    }
    let about = one.about.to_lowercase();
    let about: Vec<_> = about.split(|sign: char| !sign.is_alphanumeric()).collect();
    rest.iter().all(|word| about.contains(word))
}

/// "today at 17:00".
pub(super) fn when_words(now: Moment, due: Moment) -> String {
    let day = |moment: Moment| (moment.year, moment.month, moment.day);
    let day = match day(due) {
        today if today == day(now) => "today".into(),
        next if next == day(times::later(now, 1440)) => "tomorrow".into(),
        _ => {
            let words = due.to_string();
            format!("on {}", words.split(',').next().unwrap_or_default())
        }
    };
    format!("{day} at {:02}:{:02}", due.hour, due.minute)
}

fn set_words(sort: Sort, about: &str, when: &str, is_kept: bool) -> String {
    let more = if about.is_empty() { String::new() } else { format!(": {}", about.trim_end_matches('.')) };
    let mut words = match sort {
        Sort::Reminder => format!("I will remind you {when}{more}."),
        Sort::Alarm => format!("Your alarm is set for {when}{more}."),
        Sort::Wake => format!("I will wake you {when}{more}."),
    };
    if !is_kept {
        words += " I could not save it, so keep Helios open until then.";
    }
    // A sleeping Mac rings for nobody.
    if sort != Sort::Reminder {
        words += " Leave the Mac awake and Helios open.";
    }
    words
}

fn one_words(one: &Coming, now: Moment) -> String {
    let when = when_words(now, times::later(now, one.minutes));
    if one.about.is_empty() { when } else { format!("{when}, {}", one.about.trim_end_matches('.')) }
}

fn listed(all: &[Coming], now: Moment) -> String {
    let each: Vec<_> = all.iter().map(|one| one_words(one, now)).collect();
    match each.len() {
        0 => "You have no reminders in Helios.".into(),
        1 => format!("You have one reminder: {}.", each[0]),
        many => format!("You have {many} reminders: {}.", each.join("; ")),
    }
}
