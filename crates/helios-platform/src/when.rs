//! A day and a time from plain English, such as "tomorrow at 9 AM". Only if every word is understood and only one time can be
//! meant. A wrong reminder is worse than a question.
use crate::Moment;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct When {
    /// Without a time its hour and minute are 0.
    pub moment: Moment,
    pub has_time: bool,
}

const WEEKDAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// So many days later, at the same time.
fn later(mut day: Moment, days: u32) -> Moment {
    for _ in 0..days {
        day.weekday = (day.weekday + 1) % 7;
        if day.day < days_in(day.year, day.month) {
            day.day += 1;
        } else {
            day.day = 1;
            day.month = day.month % 12 + 1;
            day.year += i32::from(day.month == 1);
        }
    }
    day
}

/// Days from `from` to a day that is not before it, within so many.
fn until(from: Moment, is_it: impl Fn(Moment) -> bool, most: u32) -> Option<Moment> {
    let mut day = from;
    for _ in 0..=most {
        if is_it(day) {
            return Some(day);
        }
        day = later(day, 1);
    }
    None
}

fn number(word: &str) -> Option<u32> {
    const SMALL: [&str; 12] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    match word {
        "a" | "an" => Some(1),
        "fifteen" => Some(15),
        "twenty" => Some(20),
        "thirty" => Some(30),
        _ => SMALL
            .iter()
            .position(|small| *small == word)
            .map(|place| place as u32 + 1)
            .or_else(|| (!word.is_empty() && word.len() <= 4 && word.bytes().all(|digit| digit.is_ascii_digit())).then(|| word.parse().ok()).flatten()),
    }
}

/// "5th" as 5.
fn ordinal(word: &str) -> Option<u8> {
    let digits = word.trim_end_matches(char::is_alphabetic);
    let day: u8 = digits.parse().ok()?;
    let ending = match (day % 10, day % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    (&word[digits.len()..] == ending && (1..=31).contains(&day)).then_some(day)
}

/// A time at the start of these words and how many of them it takes. Without "am" or "pm" only what cannot be both, and an hour
/// alone only after "at", because "friday 17" may mean the 17th.
fn clock(words: &[&str], after_at: bool) -> Option<(u8, u8, usize)> {
    let first = *words.first()?;
    match first {
        "noon" | "midday" => return Some((12, 0, 1)),
        _ => {}
    }
    let (first, mut half, mut taken) = match (first.strip_suffix("am"), first.strip_suffix("pm")) {
        (Some(rest), _) => (rest, Some(false), 1),
        (_, Some(rest)) => (rest, Some(true), 1),
        _ => (first, None, 1),
    };
    if half.is_none() {
        half = match words.get(1) {
            Some(&"am") => Some(false),
            Some(&"pm") => Some(true),
            _ => None,
        };
        taken += usize::from(half.is_some());
    }
    let (hour, minute) = match first.split_once(':') {
        Some((hour, minute)) if minute.len() == 2 => (hour, Some(minute)),
        Some(_) => return None,
        None => (first, None),
    };
    let digits = |text: &str| (matches!(text.len(), 1 | 2) && text.bytes().all(|digit| digit.is_ascii_digit())).then(|| text.parse::<u8>().ok()).flatten();
    let has_minutes = minute.is_some();
    let (hour, minute) = (digits(hour)?, minute.map_or(Some(0), digits)?);
    let hour = match half {
        Some(pm) if (1..=12).contains(&hour) => hour % 12 + if pm { 12 } else { 0 },
        // "14:30" says it all, and so does "at 17". "9:30" may be in the evening.
        None if (hour >= 13 && (has_minutes || after_at)) || (has_minutes && (hour == 0 || first.starts_with('0'))) => hour,
        _ => return None,
    };
    (hour < 24 && minute < 60).then_some((hour, minute, taken))
}

#[derive(Default)]
struct Said {
    day: Option<Moment>,
    time: Option<(u8, u8)>,
}

/// The day and time these words mean, seen from `now`. None if that is not certain, or if it is over already.
pub fn when(text: &str, now: Moment) -> Option<When> {
    let text = text.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace("o'clock", " ").replace(',', " ");
    let words: Vec<&str> = text.split_whitespace().map(|word| word.trim_end_matches(['.', '!', '?'])).filter(|word| !word.is_empty()).collect();
    if let ["in", how_many, unit] | ["in", how_many, unit, "from", "now"] = words[..] {
        return from_now(number(how_many)?, unit, now);
    }
    if let ["in", "half", "an", "hour"] = words[..] {
        return from_now(30, "minutes", now);
    }
    let today = Moment { hour: 0, minute: 0, ..now };
    let mut said = Said::default();
    let mut at = 0;
    while at < words.len() {
        let rest = &words[at..];
        let weekday = |word: &str| WEEKDAYS.iter().position(|day| *day == word).map(|day| day as u8);
        let month = |word: &str| MONTHS.iter().position(|month| *month == word).map(|month| month as u8 + 1);
        let of_month =
            |word: &str| ordinal(word).or_else(|| number(word).filter(|_| word.bytes().all(|d| d.is_ascii_digit())).and_then(|n| u8::try_from(n).ok()));
        let date = |month: u8, day: u8| until(today, |found| found.month == month && found.day == day, 365);
        let (day, taken) = match rest {
            ["today", ..] => (Some(today), 1),
            ["tomorrow", ..] => (Some(later(today, 1)), 1),
            ["the", "day", "after", "tomorrow", ..] => (Some(later(today, 2)), 4),
            ["day", "after", "tomorrow", ..] => (Some(later(today, 2)), 3),
            // "this" means the coming one. Said on that very day nobody knows which week is meant.
            ["this", name, ..] if weekday(name).is_some() => {
                let name = weekday(name)?;
                (Some(until(later(today, 1), |day| day.weekday == name, 6).filter(|_| name != today.weekday)?), 2)
            }
            // "next" is only clear if the coming one is in the week after this one, and is not tomorrow. Some mean the one
            // after the coming one.
            ["next", name, ..] if weekday(name).is_some() => {
                let name = weekday(name)?;
                let ahead = (name + 7 - today.weekday) % 7;
                let monday = (7 - today.weekday) % 7 + 1;
                if ahead < 2 || ahead < monday {
                    return None;
                }
                (Some(later(today, ahead.into())), 2)
            }
            [name, ..] if weekday(name).is_some() => {
                let name = weekday(name)?;
                (Some(until(today, |day| day.weekday == name, 6).filter(|_| name != today.weekday)?), 1)
            }
            [name, day, ..] if month(name).is_some() && of_month(day).is_some() => (Some(date(month(name)?, of_month(day)?)?), 2),
            [day, "of", name, ..] if of_month(day).is_some() && month(name).is_some() => (Some(date(month(name)?, of_month(day)?)?), 3),
            [day, name, ..] if of_month(day).is_some() && month(name).is_some() => (Some(date(month(name)?, of_month(day)?)?), 2),
            // The next one. Not if this month has no such day, and not if that day is today.
            ["the", day, ..] if ordinal(day).is_some() => {
                let day = ordinal(day)?;
                let (year, next) = if day > today.day { (today.year, today.month) } else { (today.year + i32::from(today.month == 12), today.month % 12 + 1) };
                if day == today.day || day > days_in(year, next) {
                    return None;
                }
                (Some(until(today, |found| found.month == next && found.day == day, 62)?), 2)
            }
            _ => (None, 0),
        };
        if let Some(day) = day {
            if said.day.replace(day).is_some() {
                return None;
            }
            at += taken;
        } else if matches!(rest[0], "at" | "on") && rest.len() > 1 {
            at += 1;
        } else {
            let (hour, minute, taken) = clock(rest, at > 0 && words[at - 1] == "at")?;
            if said.time.replace((hour, minute)).is_some() {
                return None;
            }
            at += taken;
        }
    }
    if said.day.is_none() && said.time.is_none() {
        return None;
    }
    let day = said.day.unwrap_or(today);
    let (hour, minute) = said.time.unwrap_or((0, 0));
    let is_today = (day.year, day.month, day.day) == (now.year, now.month, now.day);
    if is_today && said.time.is_some() && (hour, minute) <= (now.hour, now.minute) {
        return None;
    }
    Some(When { moment: Moment { hour, minute, ..day }, has_time: said.time.is_some() })
}

fn from_now(how_many: u32, unit: &str, now: Moment) -> Option<When> {
    let how_many = Some(how_many).filter(|how_many| (1..=1000).contains(how_many))?;
    let minutes = match unit {
        "minute" | "minutes" => how_many,
        "hour" | "hours" => how_many * 60,
        "day" | "days" => return Some(When { moment: Moment { hour: 0, minute: 0, ..later(now, how_many) }, has_time: false }),
        "week" | "weeks" => return Some(When { moment: Moment { hour: 0, minute: 0, ..later(now, how_many * 7) }, has_time: false }),
        _ => return None,
    };
    let all = u32::from(now.hour) * 60 + u32::from(now.minute) + minutes;
    let day = later(now, all / 1440);
    Some(When { moment: Moment { hour: (all / 60 % 24) as u8, minute: (all % 60) as u8, ..day }, has_time: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Thursday, the last day of a year.
    const NOW: Moment = Moment { year: 2026, month: 12, day: 31, weekday: 4, hour: 11, minute: 43 };

    fn said(text: &str, now: Moment) -> Option<String> {
        when(text, now).map(|when| {
            let Moment { year, month, day, hour, minute, .. } = when.moment;
            let time = if when.has_time { format!(" {hour:02}:{minute:02}") } else { String::new() };
            format!("{year}-{month:02}-{day:02}{time}")
        })
    }

    #[test]
    fn understands_the_usual_ways() {
        for (text, means) in [
            ("tomorrow at 9 AM", "2027-01-01 09:00"),
            ("Tomorrow, 9 a.m.", "2027-01-01 09:00"),
            ("Friday 3 pm", "2027-01-01 15:00"),
            ("3pm on friday", "2027-01-01 15:00"),
            ("next Monday", "2027-01-04"),
            ("on the 5th", "2027-01-05"),
            ("in two hours", "2026-12-31 13:43"),
            ("in 13 hours", "2027-01-01 00:43"),
            ("in an hour", "2026-12-31 12:43"),
            ("in half an hour", "2026-12-31 12:13"),
            ("in 3 days", "2027-01-03"),
            ("in a week", "2027-01-07"),
            ("today at noon", "2026-12-31 12:00"),
            ("at 14:30", "2026-12-31 14:30"),
            ("friday at 17", "2027-01-01 17:00"),
            ("tomorrow at 12 am", "2027-01-01 00:00"),
            ("tomorrow 12:15 pm", "2027-01-01 12:15"),
            ("tomorrow at 09:30", "2027-01-01 09:30"),
            ("the day after tomorrow", "2027-01-02"),
            ("january 5th at 8pm", "2027-01-05 20:00"),
            ("5th of march", "2027-03-05"),
            ("24 December", "2027-12-24"),
        ] {
            assert_eq!(said(text, NOW).as_deref(), Some(means), "{text}");
        }
        assert_eq!(when("next Monday", NOW).unwrap().moment.weekday, 1);
    }

    #[test]
    fn says_nothing_when_in_doubt() {
        for text in [
            "",
            "soon",
            "at 3",
            "tomorrow at 9",
            "9:30",
            "tomorrow morning",
            "today at 9 am",
            "at 9 am",
            "13 pm",
            "tomorrow at 25:00",
            "next thursday",
            "next friday",
            "next sunday",
            "friday 17",
            "on 17",
            "thursday",
            "on the 31st",
            "on the 32nd",
            "on the 5st",
            "february 30",
            "tomorrow or friday",
            "3pm 4pm",
            "in a while",
            "in 0 minutes",
            "next week",
            "call mum tomorrow",
        ] {
            assert_eq!(said(text, NOW), None, "{text}");
        }
    }

    #[test]
    fn knows_the_calendar() {
        let january = Moment { year: 2027, month: 1, day: 31, weekday: 0, hour: 8, minute: 0 };
        assert_eq!(said("next monday", january), None, "that is tomorrow");
        assert_eq!(said("next tuesday", january).as_deref(), Some("2027-02-02"));
        assert_eq!(said("on the 30th", january), None, "February has none");
        assert_eq!(said("on the 3rd", january).as_deref(), Some("2027-02-03"));
        assert_eq!(said("29 february", Moment { year: 2028, ..january }).as_deref(), Some("2028-02-29"));
        assert_eq!(said("29 february", january), None, "more than a year away");
        assert_eq!(said("tomorrow", Moment { year: 2028, month: 2, day: 28, ..january }).as_deref(), Some("2028-02-29"));
    }
}
