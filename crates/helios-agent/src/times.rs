//! A time of day from a sentence, such as "at 7" or "tomorrow at quarter to eight", and what is asked of reminders. The program
//! reads this and not a model, which counts minutes badly. Where in doubt there is no time: a wrong alarm is worse than a question.
//! `helios_platform::when` is stricter, for entries in the user's calendar, where nobody hears the time said back at once.
use helios_platform::Moment;

/// A time that comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    pub moment: Moment,
    /// From the start of the present minute to then.
    pub minutes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    Reminder,
    Alarm,
    Wake,
}

/// An order about reminders that needs no model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    Set {
        sort: Sort,
        at: At,
        about: String,
    },
    List,
    /// `alarms`: only what was set as an alarm or to wake somebody is meant.
    Cancel {
        which: Which,
        alarms: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Which {
    All,
    /// "My reminder": clear only if there is one.
    One,
    /// By what it is about or when it comes, in small letters.
    Named(Vec<String>),
}

struct Word<'a> {
    raw: &'a str,
    /// In small letters, without the signs around it.
    low: String,
    /// A sentence ends with it.
    ends: bool,
}

fn split(text: &str) -> Vec<Word<'_>> {
    let word = |raw: &str| {
        let small = raw.to_lowercase().replace('’', "'").replace("a.m", "am").replace("p.m", "pm").replace("o'clock", "oclock");
        let low = small.trim_matches(|sign: char| !sign.is_alphanumeric()).to_string();
        // The dot of "p.m." ends nothing.
        let ends = raw.ends_with(['?', '!', ';']) || raw.ends_with('.') && !(low.ends_with("am") || low.ends_with("pm"));
        (low, ends)
    };
    text.split_whitespace()
        .filter_map(|raw| {
            let (low, ends) = word(raw);
            (!low.is_empty()).then_some(Word { raw, low, ends })
        })
        .collect()
}

fn hour_word(word: &str) -> Option<u8> {
    const HOURS: [&str; 12] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    HOURS.iter().position(|hour| *hour == word).map(|at| at as u8 + 1)
}

fn digits(text: &str) -> Option<u8> {
    (matches!(text.len(), 1 | 2) && text.bytes().all(|digit| digit.is_ascii_digit())).then(|| text.parse().ok()).flatten()
}

/// A time as it was said, before it is known which half of the day is meant.
#[derive(Clone, Copy)]
struct Clock {
    hour: u8,
    minute: u8,
    /// "am" or "pm" was said: true for "pm".
    pm: Option<bool>,
    /// It can only be meant in one way on a clock of 24 hours.
    is_whole: bool,
    /// It is a time by its form, and no other kind of number.
    is_clear: bool,
}

fn half_of_day(word: Option<&&str>) -> Option<bool> {
    match word {
        Some(&"am") => Some(false),
        Some(&"pm") => Some(true),
        _ => None,
    }
}

/// A time at the start of these words, and how many of them it takes.
fn clock(words: &[&str]) -> Option<(Clock, usize)> {
    let first = *words.first()?;
    let whole = |hour| Clock { hour, minute: 0, pm: None, is_whole: true, is_clear: true };
    match first {
        "noon" | "midday" => return Some((whole(12), 1)),
        "midnight" => return Some((whole(0), 1)),
        _ => {}
    }
    // "Half past six", "a quarter to eight".
    let skip = usize::from(first == "a" && words.get(1) == Some(&"quarter"));
    if let [part @ ("half" | "quarter"), way @ ("past" | "to"), hour, ..] = words[skip..] {
        let hour = hour_word(hour).or_else(|| digits(hour)).filter(|hour| (1..=12).contains(hour))?;
        let (hour, minute) = match (part, way) {
            ("half", "past") => (hour, 30),
            ("quarter", "past") => (hour, 15),
            ("quarter", "to") => ((hour + 10) % 12 + 1, 45),
            _ => return None,
        };
        let pm = half_of_day(words.get(skip + 3));
        return Some((Clock { hour, minute, pm, is_whole: false, is_clear: true }, skip + 3 + usize::from(pm.is_some())));
    }
    let (first, mut pm) = match (first.strip_suffix("am"), first.strip_suffix("pm")) {
        (Some(rest), _) => (rest, Some(false)),
        (_, Some(rest)) => (rest, Some(true)),
        _ => (first, None),
    };
    let mut taken = 1;
    let (hour, minute, has_colon) = if let Some((hour, minute)) = first.split_once(':') {
        (digits(hour)?, digits(minute).filter(|_| minute.len() == 2)?, true)
    } else if let Some(hour) = hour_word(first) {
        let (minute, more) = match words[1..] {
            ["fifteen", ..] => (15, 1),
            ["thirty", ..] => (30, 1),
            ["forty-five", ..] => (45, 1),
            ["forty", "five", ..] => (45, 2),
            _ => (0, 0),
        };
        taken += more;
        (hour, minute, false)
    } else {
        (digits(first)?, 0, false)
    };
    let is_oclock = words.get(taken) == Some(&"oclock");
    taken += usize::from(is_oclock);
    if pm.is_none() {
        pm = half_of_day(words.get(taken));
        taken += usize::from(pm.is_some());
    }
    if hour > 23 || minute > 59 || pm.is_some() && !(1..=12).contains(&hour) {
        return None;
    }
    let is_whole = pm.is_none() && (hour == 0 || hour > 12 || has_colon && first.starts_with('0'));
    Some((Clock { hour, minute, pm, is_whole, is_clear: pm.is_some() || has_colon || is_oclock }, taken))
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Morning,
    /// The afternoon or the evening.
    Later,
    Night,
    Tonight,
}

/// What the words say about when, and which of them say it.
struct Read {
    clock: Clock,
    /// Days from today, if a day was said.
    day: Option<u32>,
    part: Option<Part>,
    is_taken: Vec<bool>,
}

/// A word of which day is meant, and it is not one that is understood here.
fn is_another_day(words: &[&str], at: usize) -> bool {
    const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
    const MONTHS: [&str; 10] = ["january", "february", "april", "june", "july", "august", "september", "october", "november", "december"];
    const OTHER: [&str; 10] = ["next", "every", "each", "daily", "weekly", "monthly", "weekend", "weekends", "weekdays", "yesterday"];
    let word = words[at];
    let bare = |word: &str| ["st", "nd", "rd", "th"].iter().find_map(|end| word.strip_suffix(end)).unwrap_or(word).parse::<u8>().is_ok();
    let beside = || at.checked_sub(1).and_then(|before| words.get(before)).into_iter().chain(words.get(at + 1)).any(|word| bare(word));
    let is_ordinal = word.starts_with(|sign: char| sign.is_ascii_digit()) && ["st", "nd", "rd", "th"].iter().any(|end| word.ends_with(end));
    DAYS.contains(&word.trim_end_matches('s'))
        || MONTHS.contains(&word)
        || OTHER.contains(&word)
        || is_ordinal
        // "May" and "march" are words of their own too.
        || matches!(word, "may" | "march") && beside()
}

/// "In 20 minutes", "two days from now": so long from now, and no time of day.
fn is_a_length(words: &[&str], at: usize) -> bool {
    const UNITS: [&str; 13] = ["second", "seconds", "minute", "minutes", "min", "mins", "hour", "hours", "day", "days", "week", "weeks", "month"];
    let Some(before) = at.checked_sub(1).map(|before| words[before]) else { return false };
    let is_many = matches!(before, "a" | "an" | "few" | "couple" | "half" | "fifteen" | "twenty" | "thirty" | "forty" | "fifty")
        || hour_word(before).is_some()
        || before.bytes().all(|digit| digit.is_ascii_digit());
    UNITS.contains(&words[at])
        && is_many
        && (words[at.saturating_sub(4)..at].contains(&"in") || matches!(words.get(at + 1), Some(&("from" | "later" | "before" | "after"))))
}

fn read(words: &[Word]) -> Option<Read> {
    let low: Vec<&str> = words.iter().map(|word| word.low.as_str()).collect();
    let mut is_taken = vec![false; words.len()];
    let (mut found, mut day, mut part): (Option<Clock>, Option<u32>, Option<Part>) = (None, None, None);
    let mut at = 0;
    while at < low.len() {
        if is_a_length(&low, at) {
            return None;
        }
        let part_of = |word: &str| match word {
            "morning" => Some(Part::Morning),
            "afternoon" | "evening" => Some(Part::Later),
            "night" => Some(Part::Night),
            _ => None,
        };
        let (new_day, new_part, taken) = match low[at..] {
            ["the", "day", "after", "tomorrow", ..] => (Some(2), None, 4),
            ["day", "after", "tomorrow", ..] => (Some(2), None, 3),
            ["tomorrow", next, ..] if part_of(next).is_some() => (Some(1), part_of(next), 2),
            ["tomorrow", ..] => (Some(1), None, 1),
            ["today", ..] => (Some(0), None, 1),
            ["tonight", ..] => (Some(0), Some(Part::Tonight), 1),
            ["this", next, ..] if part_of(next).is_some_and(|part| part != Part::Night) => (Some(0), part_of(next), 2),
            ["in", "the", next, ..] if part_of(next).is_some_and(|part| part != Part::Night) => (None, part_of(next), 3),
            ["at", "night", ..] => (None, Some(Part::Night), 2),
            _ => (None, None, 0),
        };
        if taken > 0 {
            if new_day.is_some_and(|new| day.replace(new).is_some_and(|old| old != new))
                || new_part.is_some_and(|new| part.replace(new).is_some_and(|old| old != new))
            {
                return None;
            }
            is_taken[at..at + taken].fill(true);
            at += taken;
            continue;
        }
        if is_another_day(&low, at) {
            return None;
        }
        let before = at.checked_sub(1).map(|before| low[before]);
        let Some((clock, taken)) = clock(&low[at..]) else {
            at += 1;
            continue;
        };
        // "For 7" only of what rings: a table for 2 is no time.
        let is_for = before == Some("for") && at >= 2 && matches!(low[at - 2], "alarm" | "reminder" | "me" | "up");
        let is_led = before == Some("at") || is_for || clock.is_clear && matches!(before, Some("for" | "by"));
        let end = at + taken;
        let is_alone = words[end - 1].ends
            || words[end - 1].raw.ends_with(',')
            || match low.get(end) {
                None => true,
                Some(&"to") => low.get(end + 1).is_none_or(|next| hour_word(next).is_none() && digits(next).is_none()),
                Some(&"in") => low.get(end + 1) == Some(&"the"),
                Some(next) => {
                    matches!(*next, "that" | "about" | "and" | "tomorrow" | "today" | "tonight" | "this" | "please" | "so" | "because" | "at" | "remind")
                }
            };
        // "At 4 or at 5" is not decided.
        if is_led && low.get(end) == Some(&"or") {
            return None;
        }
        let is_time = if clock.is_clear { is_led || !matches!(before, Some("the" | "a" | "an" | "my")) } else { is_led && is_alone };
        if !is_time {
            at += 1;
            continue;
        }
        if found.replace(clock).is_some() {
            return None;
        }
        is_taken[at - usize::from(is_led)..end].fill(true);
        at = end;
    }
    Some(Read { clock: found?, day, part, is_taken })
}

/// When that is, seen from `now`. `rings`: to get somebody up, so an hour of another day is one in the morning.
fn resolve(said: &Read, rings: bool, now: Moment) -> Option<At> {
    let Clock { hour, minute, pm, is_whole, .. } = said.clock;
    let twelve = hour % 12;
    let mut day = said.day;
    let hours = match (pm, said.part) {
        // "Midnight" is the end of today. Of another day nobody knows which end of it is meant.
        _ if is_whole && hour == 0 => {
            if day.is_some_and(|day| day > 0) {
                return None;
            }
            day = Some(1);
            vec![0]
        }
        _ if is_whole => vec![hour],
        (Some(pm), _) => vec![twelve + if pm { 12 } else { 0 }],
        (None, Some(Part::Morning)) => vec![twelve],
        (None, Some(Part::Later)) => vec![twelve + 12],
        (None, Some(Part::Night | Part::Tonight)) if (7..=11).contains(&hour) => vec![hour + 12],
        (None, Some(part @ (Part::Night | Part::Tonight))) => {
            // "Tonight at 2", said by day, is after midnight.
            if part == Part::Tonight {
                day = Some(u32::from(now.hour >= 7));
            }
            vec![twelve]
        }
        (None, None) if day.is_some_and(|day| day > 0) => vec![match hour {
            12 => 12,
            1..=6 if !rings => hour + 12,
            _ => hour,
        }],
        (None, None) => vec![twelve, twelve + 12],
    };
    let present = u32::from(now.hour) * 60 + u32::from(now.minute);
    let of_day = |hour: &u8| u32::from(*hour) * 60 + u32::from(minute);
    let all = match day {
        Some(days) if days > 0 => days * 1440 + of_day(&hours[0]),
        _ => match hours.iter().map(of_day).find(|time| *time > present) {
            Some(time) => time,
            // Over for today. If today was said, there is nothing to guess.
            None if day.is_some() => return None,
            None => 1440 + of_day(&hours[0]),
        },
    };
    let minutes = all.checked_sub(present).filter(|minutes| *minutes > 0)?;
    Some(At { moment: later(now, minutes), minutes })
}

fn rings(words: &[Word]) -> bool {
    words.iter().any(|word| matches!(word.low.as_str(), "wake" | "alarm"))
}

/// The time of day these words name, seen from `now`. None if there is none, more than one, or a day that is not understood.
pub fn time_of_day(text: &str, now: Moment) -> Option<At> {
    let words = split(text);
    resolve(&read(&words)?, rings(&words), now)
}

/// So many minutes later on the calendar.
pub(crate) fn later(now: Moment, minutes: u32) -> Moment {
    let all = u32::from(now.hour) * 60 + u32::from(now.minute) + minutes;
    let mut day = Moment { hour: (all / 60 % 24) as u8, minute: (all % 60) as u8, ..now };
    for _ in 0..all / 1440 {
        let leap = day.year % 4 == 0 && (day.year % 100 != 0 || day.year % 400 == 0);
        let last = match day.month {
            2 => 28 + u8::from(leap),
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        day.weekday = (day.weekday + 1) % 7;
        if day.day < last {
            day.day += 1;
        } else {
            (day.day, day.month) = (1, day.month % 12 + 1);
            day.year += i32::from(day.month == 1);
        }
    }
    day
}

const NOUNS: [&str; 4] = ["reminder", "reminders", "alarm", "alarms"];

fn asks_for_the_list(words: &[&str]) -> bool {
    const FIRST: [&str; 10] = ["what", "which", "show", "list", "read", "tell", "do", "are", "any", "my"];
    const ALSO: [&str; 15] = ["the", "all", "of", "i", "have", "a", "set", "me", "out", "now", "there", "currently", "still", "please", "got"];
    words.first().is_some_and(|first| FIRST.contains(first))
        && words.iter().any(|word| NOUNS.contains(word))
        && words.iter().all(|word| NOUNS.contains(word) || FIRST.contains(word) || ALSO.contains(word))
}

fn taken_back(words: &[&str]) -> Option<(Which, bool)> {
    let rest = match words {
        ["turn", "off", rest @ ..] => rest,
        ["cancel" | "delete" | "remove" | "stop" | "clear" | "forget", rest @ ..] => rest,
        _ => return None,
    };
    let mut nouns = rest.iter().enumerate().filter(|(_, word)| NOUNS.contains(word));
    let (noun_at, noun) = nouns.next()?;
    if nouns.next().is_some() {
        return None;
    }
    let (mut named, mut is_all) = (vec![], false);
    for (at, word) in rest.iter().enumerate().filter(|(at, _)| *at != noun_at) {
        match *word {
            "all" => is_all = true,
            "of" | "my" | "the" | "a" | "an" | "please" | "set" => {}
            "to" | "about" | "for" | "at" if at == noun_at + 1 => {}
            // About something else, or about what is in front of the user: "delete this reminder" in an app.
            "this" | "that" | "these" | "those" | "here" | "in" | "on" | "from" | "app" | "file" | "files" | "calendar" | "email" | "note" | "list" => {
                return None;
            }
            _ => named.push(word.to_string()),
        }
    }
    let which = match () {
        () if !named.is_empty() => Which::Named(named),
        () if is_all || noun.ends_with('s') => Which::All,
        () => Which::One,
    };
    Some((which, noun.starts_with("alarm")))
}

/// What these words order, and how many of them say so.
fn order(words: &[&str]) -> Option<(Sort, usize)> {
    match words {
        ["remind", "me", ..] => Some((Sort::Reminder, 2)),
        ["wake", "me", "up", ..] => Some((Sort::Wake, 3)),
        ["wake", "me", ..] => Some((Sort::Wake, 2)),
        ["set" | "make" | "create", rest @ ..] => {
            let small = rest.iter().take_while(|word| matches!(**word, "me" | "a" | "an" | "the" | "my" | "new")).count();
            let (sort, many) = match rest[small..] {
                ["alarm", ..] => (Sort::Alarm, 1),
                ["reminder", ..] => (Sort::Reminder, 1),
                _ => return None,
            };
            Some((sort, 1 + small + many))
        }
        _ => None,
    }
}

/// The order, if the whole of the request is one about reminders.
pub(crate) fn asked(request: &str, now: Moment) -> Option<Asked> {
    let mut words = split(request);
    const POLITE: [&str; 13] = ["please", "hey", "helios", "ok", "okay", "can", "could", "would", "will", "you", "and", "also", "so"];
    let polite = words.iter().take_while(|word| POLITE.contains(&word.low.as_str())).count();
    words.drain(..polite);
    while words.last().is_some_and(|word| word.low == "please") {
        words.pop();
    }
    // More than one sentence or more than one order is for the model.
    let more = ["open", "launch", "play", "start", "remind", "set", "wake", "cancel", "search", "send", "write"];
    let is_more = words.iter().rev().skip(1).any(|word| word.ends)
        || words.iter().any(|word| word.low == "then")
        || words.windows(2).any(|two| two[0].low == "and" && more.contains(&two[1].low.as_str()));
    if is_more {
        return None;
    }
    let low: Vec<&str> = words.iter().map(|word| word.low.as_str()).collect();
    if asks_for_the_list(&low) {
        return Some(Asked::List);
    }
    if let Some((which, alarms)) = taken_back(&low) {
        return Some(Asked::Cancel { which, alarms });
    }
    let said = read(&words)?;
    let rest: Vec<&Word> = words.iter().zip(&said.is_taken).filter(|(_, is_taken)| !**is_taken).map(|(word, _)| word).collect();
    let low: Vec<&str> = rest.iter().map(|word| word.low.as_str()).collect();
    let (sort, mut from) = order(&low)?;
    // "Remind me where I parked" asks for something that is known.
    if matches!(low.get(from), Some(&("where" | "what" | "when" | "who" | "how" | "which" | "why" | "if" | "whether"))) {
        return None;
    }
    from += usize::from(matches!(low.get(from), Some(&("to" | "that" | "about" | "of" | "for"))));
    let about = rest[from..].iter().map(|word| word.raw).collect::<Vec<_>>().join(" ");
    let about = about.trim_end_matches(['.', '!', '?', ',', ';']).to_string();
    let at = resolve(&said, rings(&words), now)?;
    Some(Asked::Set { sort, at, about })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Thursday, the last day of a year.
    const NOW: Moment = Moment { year: 2026, month: 12, day: 31, weekday: 4, hour: 11, minute: 43 };

    fn told(moment: Moment) -> String {
        let Moment { year, month, day, hour, minute, .. } = moment;
        format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}")
    }
    fn read(text: &str, now: Moment) -> Option<String> {
        time_of_day(text, now).map(|at| told(at.moment))
    }
    fn at_hour(hour: u8, minute: u8) -> Moment {
        Moment { hour, minute, ..NOW }
    }

    #[test]
    fn reads_the_usual_ways_to_say_a_time() {
        for (text, means) in [
            ("remind me at 5 pm to call Anna", "2026-12-31 17:00"),
            ("remind me at 5pm", "2026-12-31 17:00"),
            ("at 5:30pm", "2026-12-31 17:30"),
            ("at 5:30 p.m.", "2026-12-31 17:30"),
            ("at 5 P.M. please", "2026-12-31 17:00"),
            ("remind me 5pm to stretch", "2026-12-31 17:00"),
            ("at 17:30", "2026-12-31 17:30"),
            ("at 17", "2026-12-31 17:00"),
            ("set an alarm for noon", "2026-12-31 12:00"),
            ("at midday", "2026-12-31 12:00"),
            ("at midnight", "2027-01-01 00:00"),
            ("tonight at midnight", "2027-01-01 00:00"),
            ("at half past six", "2026-12-31 18:30"),
            ("at quarter to eight", "2026-12-31 19:45"),
            ("at a quarter past 12", "2026-12-31 12:15"),
            ("at seven", "2026-12-31 19:00"),
            ("at seven thirty", "2026-12-31 19:30"),
            ("at 12 o'clock", "2026-12-31 12:00"),
            // The next one that comes.
            ("at 7", "2026-12-31 19:00"),
            ("wake me at 7:30", "2026-12-31 19:30"),
            ("at 11:45", "2026-12-31 11:45"),
            ("at 11:43", "2026-12-31 23:43"),
            ("at 07:30", "2027-01-01 07:30"),
            ("set an alarm for 6", "2026-12-31 18:00"),
            // Over for today.
            ("at 9 am", "2027-01-01 09:00"),
            ("at 12 am", "2027-01-01 00:00"),
            ("at 12 pm", "2026-12-31 12:00"),
            // Days and parts of the day.
            ("remind me tomorrow at 9 to water the plants", "2027-01-01 09:00"),
            ("remind me at 9 tomorrow", "2027-01-01 09:00"),
            ("tomorrow at 3", "2027-01-01 15:00"),
            ("wake me tomorrow at 6", "2027-01-01 06:00"),
            ("tomorrow at 12", "2027-01-01 12:00"),
            ("tomorrow at 5 pm", "2027-01-01 17:00"),
            ("tomorrow morning at 8", "2027-01-01 08:00"),
            ("tomorrow evening at 8", "2027-01-01 20:00"),
            ("the day after tomorrow at noon", "2027-01-02 12:00"),
            ("today at 3", "2026-12-31 15:00"),
            ("tonight at 8", "2026-12-31 20:00"),
            ("tonight at 2", "2027-01-01 02:00"),
            ("at 7 in the evening", "2026-12-31 19:00"),
            ("at 7 in the morning", "2027-01-01 07:00"),
            ("at 3 in the afternoon", "2026-12-31 15:00"),
            ("at 11 at night", "2026-12-31 23:00"),
            ("this evening at 6", "2026-12-31 18:00"),
        ] {
            assert_eq!(read(text, NOW).as_deref(), Some(means), "{text}");
        }
    }

    #[test]
    fn counts_from_the_clock_on_the_wall() {
        assert_eq!(read("at 7", at_hour(6, 0)).as_deref(), Some("2026-12-31 07:00"));
        assert_eq!(read("at 7", at_hour(21, 0)).as_deref(), Some("2027-01-01 07:00"), "the next 7 that comes");
        assert_eq!(read("at noon", at_hour(12, 0)).as_deref(), Some("2027-01-01 12:00"));
        assert_eq!(read("at 5 pm", at_hour(18, 0)).as_deref(), Some("2027-01-01 17:00"));
        assert_eq!(time_of_day("at 5 pm", NOW).unwrap().minutes, 5 * 60 + 17);
        assert_eq!(time_of_day("tomorrow at 9", NOW).unwrap().minutes, 21 * 60 + 17);
        assert_eq!(time_of_day("tomorrow at 9", NOW).unwrap().moment.weekday, 5);
        let leap = Moment { year: 2028, month: 2, day: 28, weekday: 1, hour: 23, minute: 59 };
        assert_eq!(told(later(leap, 2)), "2028-02-29 00:01");
        assert_eq!(told(later(Moment { month: 4, day: 30, ..leap }, 1)), "2028-05-01 00:00");
    }

    #[test]
    fn reads_nothing_when_in_doubt() {
        for text in [
            "",
            "soon",
            "remind me in 20 minutes",
            "remind me in an hour",
            "in half an hour",
            "remind me in 20 minutes about the 5 pm call",
            "remind me at 5 pm in 2 days",
            "10 minutes before 5 pm",
            "at 4 or at 5",
            "at 5 pm to call about the meeting at 6 pm",
            "on friday at 9",
            "at 9 on Friday",
            "next week at 9",
            "every day at 7",
            "daily at 7",
            "on the 5th at 9",
            "may 5 at 9",
            "today at 9 am",
            "this morning at 9",
            "tomorrow",
            "tomorrow morning",
            "tomorrow at midnight",
            "at 25:00",
            "at 13 pm",
            "at 7:75",
            "call the shop at 12 Baker Street",
            "the 5 pm meeting",
            "at 5 to 7",
            "set a timer for 5",
            "book a table for 2",
            "open chapter 7",
        ] {
            assert_eq!(read(text, NOW), None, "{text}");
        }
    }

    fn set(request: &str) -> Option<(Sort, String, String)> {
        match asked(request, NOW)? {
            Asked::Set { sort, at, about } => Some((sort, told(at.moment), about)),
            other => panic!("{request}: {other:?}"),
        }
    }

    #[test]
    fn knows_an_order_for_a_reminder_and_what_it_is_about() {
        for (request, sort, means, about) in [
            ("remind me at 5 pm to call Anna", Sort::Reminder, "2026-12-31 17:00", "call Anna"),
            ("Can you remind me to call Anna at 5pm?", Sort::Reminder, "2026-12-31 17:00", "call Anna"),
            ("Please remind me tomorrow at 9 to water the plants.", Sort::Reminder, "2027-01-01 09:00", "water the plants"),
            ("tomorrow at 9 remind me that the bins go out", Sort::Reminder, "2027-01-01 09:00", "the bins go out"),
            ("remind me about the oven at 12", Sort::Reminder, "2026-12-31 12:00", "the oven"),
            ("set a reminder for 3 pm to stretch", Sort::Reminder, "2026-12-31 15:00", "stretch"),
            ("remind me at 5", Sort::Reminder, "2026-12-31 17:00", ""),
            ("wake me at 7:30", Sort::Wake, "2026-12-31 19:30", ""),
            ("Hey Helios, wake me up tomorrow at 7", Sort::Wake, "2027-01-01 07:00", ""),
            ("set an alarm for noon", Sort::Alarm, "2026-12-31 12:00", ""),
            ("set my alarm for half past six tomorrow morning", Sort::Alarm, "2027-01-01 06:30", ""),
        ] {
            assert_eq!(set(request), Some((sort, means.into(), about.into())), "{request}");
        }
        for other in [
            "remind me in 10 minutes to call Ben",
            "remind me to call Anna",
            "remind me where I parked at 5",
            "remind me what happens at noon",
            "when should I remind Anna at 5 pm?",
            "don't remind me at 5 pm",
            "write to Anna that I come at 5 pm",
            "remind me at 5 pm to call Anna and open Mail",
            "remind me at 5 pm to call Anna, then open Mail",
            "remind me at 5 pm. What is the weather?",
            "set a timer for 5 minutes",
            "what is on at 5 pm?",
        ] {
            assert_eq!(asked(other, NOW), None, "{other}");
        }
    }

    #[test]
    fn knows_when_reminders_are_asked_for_or_taken_back() {
        for request in [
            "what reminders do I have",
            "What reminders do I have?",
            "what are my reminders",
            "show me my reminders",
            "list my alarms",
            "do I have any reminders?",
            "can you tell me my reminders",
        ] {
            assert_eq!(asked(request, NOW), Some(Asked::List), "{request}");
        }
        let named = |words: &[&str]| Which::Named(words.iter().map(|word| word.to_string()).collect());
        for (request, which) in [
            ("cancel my reminder", Which::One),
            ("cancel my reminders", Which::All),
            ("delete all reminders", Which::All),
            ("please cancel all my alarms", Which::All),
            ("turn off the alarm", Which::One),
            ("cancel the pizza reminder", named(&["pizza"])),
            ("cancel the reminder to call Anna", named(&["call", "anna"])),
            ("cancel my 5 pm reminder", named(&["5", "pm"])),
            ("cancel the alarm for noon", named(&["noon"])),
        ] {
            let alarms = request.contains("alarm");
            assert_eq!(asked(request, NOW), Some(Asked::Cancel { which, alarms }), "{request}");
        }
        for other in [
            "what is a reminder?",
            "how do I cancel a reminder in the Reminders app?",
            "what reminders do I have in the Reminders app",
            "delete this reminder",
            "delete the reminders file",
            "cancel my subscription",
            "open my reminders",
        ] {
            assert_eq!(asked(other, NOW), None, "{other}");
        }
    }
}
