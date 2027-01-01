//! Two things an answer is looked at for before the user sees it. A number, price, date, rating or time in an answer about a
//! page has to stand somewhere in what was read, or it may be invented. And whoever was asked for two things should not have
//! done one. Each only gets the answer back to the model once, so it may be wrong now and then.
use crate::{deeds::Deeds, tools::Tool};
use std::collections::HashSet;

/// Bare whole numbers up to this are counted by the model itself: "3 mails", "the 2 tabs".
const SMALL: f64 = 12.0;
const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const MONATE: [&str; 12] = ["januar", "februar", "märz", "april", "mai", "juni", "juli", "august", "september", "oktober", "november", "dezember"];

/// One number, date or time as it stands in a text.
#[derive(Debug, Default, PartialEq)]
struct Figure {
    written: String,
    /// What it may mean. "1.000" is a thousand in one country and one in another.
    readings: Vec<String>,
    /// Its value and the places behind the point, if it is a plain number.
    value: Option<(f64, usize)>,
    /// A whole number so small that nothing is checked, with no money or percent beside it.
    is_small: bool,
    is_time: bool,
}

fn month(word: &str) -> Option<usize> {
    let word = word.trim_matches(|sign: char| !sign.is_alphabetic()).to_lowercase();
    let is_it = |name: &&str| *name == word || word.len() == 3 && name.starts_with(&word);
    MONTHS.iter().position(is_it).or_else(|| MONATE.iter().position(|name| *name == word)).map(|at| at + 1)
}

fn digits(signs: &[char], from: usize) -> usize {
    signs.get(from..).map_or(0, |rest| rest.iter().take_while(|sign| sign.is_ascii_digit()).count())
}

fn number(text: &str) -> u64 {
    text.parse().unwrap_or(u64::MAX)
}

/// How long a date is, every month and day it may mean, and its year.
struct Date {
    length: usize,
    days: Vec<(u64, u64)>,
    year: u64,
}

/// "31.12.2026", "2026-12-31" or "12/31/26".
fn date(signs: &[char], at: usize) -> Option<Date> {
    let mut parts = [0u64; 3];
    let (mut end, mut between, mut first) = (at, None, 0);
    for (place, part) in parts.iter_mut().enumerate() {
        let length = digits(signs, end);
        if length == 0 || length > 4 {
            return None;
        }
        *part = number(&signs[end..end + length].iter().collect::<String>());
        first = if place == 0 { length } else { first };
        end += length;
        if place < 2 {
            let sign = *signs.get(end).filter(|sign| matches!(sign, '.' | '-' | '/'))?;
            if between.is_some_and(|between| between != sign) {
                return None;
            }
            (between, end) = (Some(sign), end + 1);
        }
    }
    let [one, two, three] = parts;
    let (year, pairs) = if first == 4 { (one, vec![(two, three)]) } else { (three, vec![(two, one), (one, two)]) };
    let year = if year < 100 { year + 2000 } else { year };
    let pairs: Vec<_> = pairs.into_iter().filter(|(month, day)| (1..=12).contains(month) && (1..=31).contains(day)).collect();
    (!pairs.is_empty()).then_some(Date { length: end - at, days: pairs, year })
}

/// Every figure of a text, in its order.
fn figures(text: &str) -> Vec<Figure> {
    let signs: Vec<char> = text.chars().collect();
    let mut all = vec![];
    let mut at = 0;
    while at < signs.len() {
        // "e12" is a number of the list, "MP3" a name.
        if !signs[at].is_ascii_digit() || at > 0 && signs[at - 1].is_alphabetic() {
            at += 1 + if signs[at].is_ascii_digit() { digits(&signs, at) - 1 } else { 0 };
            continue;
        }
        let written = |end: usize| signs[at..end].iter().collect::<String>();
        if let Some(Date { length, days, year }) = date(&signs, at) {
            let readings = days.iter().map(|(month, day)| format!("date {month} {day}")).collect();
            all.push(Figure { written: written(at + length), readings, ..Figure::default() });
            all.push(Figure { written: year.to_string(), readings: vec![year.to_string()], ..Figure::default() });
            at += length;
            continue;
        }
        let first = digits(&signs, at);
        let mut end = at + first;
        if let (Some(':'), 2) = (signs.get(end), digits(&signs, end + 1)) {
            let (hour, minute) = (number(&written(end)), signs[end + 1..end + 3].iter().collect::<String>());
            let readings = vec![format!("time {} {minute}", hour % 12)];
            all.push(Figure { written: written(end + 3), readings, is_time: true, ..Figure::default() });
            at = end + 3;
            continue;
        }
        // Thousands: "1,000", "1.000", "1 000".
        let (mut whole, mut groups, mut between) = (written(end), vec![written(end)], None);
        while first <= 3
            && let Some(&sign) = signs.get(end).filter(|sign| matches!(sign, ',' | '.' | ' ' | '\'' | '’' | '\u{a0}' | '\u{2009}' | '\u{202f}'))
            && between.is_none_or(|between| between == sign)
            && digits(&signs, end + 1) == 3
        {
            let group: String = signs[end + 1..end + 4].iter().collect();
            whole += &group;
            groups.push(group);
            (between, end) = (Some(sign), end + 4);
        }
        let mut fraction = String::new();
        if let Some(&sign) = signs.get(end).filter(|sign| matches!(sign, '.' | ','))
            && between != Some(sign)
            && digits(&signs, end + 1) > 0
        {
            let length = digits(&signs, end + 1);
            fraction = signs[end + 1..end + 1 + length].iter().collect();
            end += 1 + length;
        }
        let tidy = |whole: &str, fraction: &str| {
            let (whole, fraction) = (whole.trim_start_matches('0'), fraction.trim_end_matches('0'));
            let whole = if whole.is_empty() { "0" } else { whole };
            if fraction.is_empty() { whole.to_string() } else { format!("{whole}.{fraction}") }
        };
        let value = format!("{whole}.{fraction}").parse().ok().map(|value| (value, fraction.len()));
        let mut readings = vec![tidy(&whole, &fraction)];
        if groups.len() == 2 && fraction.is_empty() && matches!(between, Some(',' | '.')) {
            readings.push(tidy(&groups[0], &groups[1]));
        }
        let before: String = signs[..at].iter().rev().take(5).collect::<Vec<_>>().into_iter().rev().collect();
        let after: String = signs[end..].iter().take(14).collect();
        let is_unit = |text: &str| {
            let text = text.trim().to_lowercase();
            ['$', '€', '£', '¥', '%'].iter().any(|sign| text.starts_with(*sign) || text.ends_with(*sign))
                || ["eur", "usd", "gbp", "chf", "dollar", "euro", "percent", "star", "stern"].iter().any(|unit| text.starts_with(unit) || text.ends_with(unit))
        };
        // "31 December", "December 31st".
        let next = after.trim_start_matches(|sign: char| !sign.is_whitespace()).split_whitespace().next();
        let previous: String = signs[..at].iter().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect();
        let previous = previous.split_whitespace().next_back();
        let day = number(&whole);
        let named = next.and_then(month).or_else(|| previous.and_then(month)).filter(|_| fraction.is_empty() && (1..=31).contains(&day));
        if let Some(named) = named {
            let written = format!("{day} {}", MONTHS[named - 1]);
            all.push(Figure { written, readings: vec![format!("date {named} {day}")], ..Figure::default() });
        } else {
            let is_small = fraction.is_empty() && value.is_some_and(|(value, _)| value <= SMALL) && !is_unit(&before) && !is_unit(&after);
            all.push(Figure { written: written(end), readings, value, is_small, ..Figure::default() });
        }
        // The parts of "1 000" may also be two numbers that only stand beside each other.
        if groups.len() > 1 && !matches!(between, Some(',' | '.')) {
            all.extend(groups.iter().map(|group| Figure { readings: vec![tidy(group, "")], is_small: true, ..Figure::default() }));
        }
        at = end;
    }
    all
}

/// Everything that was read in one task.
#[derive(Debug, Default)]
pub(crate) struct Read {
    known: HashSet<String>,
    /// What the calculator has found. An answer may round it.
    sums: Vec<f64>,
    /// A window or a page was among it. Only then an answer is looked at.
    has_page: bool,
    /// All words of it, in small letters.
    words: String,
}

impl Read {
    /// What a tool, the user or an earlier turn has said.
    pub fn note(&mut self, text: &str) {
        // The lines that mark where a text begins and ends hold letters and digits by chance.
        let is_mark = |line: &&str| line.starts_with('[') && (line.contains(" begins: ") || line.ends_with(" ends]"));
        let text = text.lines().filter(|line| !is_mark(line)).collect::<Vec<_>>().join("\n");
        self.known.extend(figures(&text).into_iter().flat_map(|figure| figure.readings));
    }
    /// A window, or what a search has found.
    pub fn page(&mut self, text: &str) {
        self.has_page = true;
        self.words += &(crate::looks::words(&text.to_lowercase()).collect::<Vec<_>>().join(" ") + " ");
        self.note(text);
    }
    pub fn sum(&mut self, result: &str) {
        self.note(result);
        self.sums.extend(result.rsplit_once('=').and_then(|(_, value)| value.trim().parse::<f64>().ok()));
    }

    /// The first figure of the answer that stands nowhere. `has_timer`: a reminder was set, so it may name the time.
    /// The first thing the answer quotes that nobody has said and that stood nowhere: "The translation is 'buenos días'", while the page shows
    /// something else.
    fn made_up(&self, answer: &str, said: &str) -> Option<String> {
        let plain = |text: &str| crate::looks::words(&text.to_lowercase()).collect::<Vec<_>>().join(" ");
        let known = format!(" {} {} ", self.words, plain(said));
        let quoted = answer.split(['"', '“', '”', '«', '»']).skip(1).step_by(2).map(String::from).chain(in_single(answer));
        quoted
            .filter(|quote| (4..=80).contains(&quote.chars().count()))
            .find(|quote| !plain(quote).is_empty() && !known.contains(&format!(" {} ", plain(quote))))
            .filter(|_| self.has_page)
    }

    /// The first number of a text for a form that has no source: it was neither read nor said, and is not the sum, the difference or a small multiple of what was.
    pub fn unseen(&self, text: &str, said: &str) -> Option<String> {
        /// With more numbers than this nearly everything is the sum of two of them.
        const MANY: usize = 40;
        const CALCULATES: [&str; 14] =
            ["twice", "double", "triple", "half", "times", "each", "per", "plus", "minus", "percent", "add", "subtract", "multiply", "divide"];
        let mut known: HashSet<String> = figures(said).into_iter().flat_map(|figure| figure.readings).collect();
        known.extend(self.known.iter().cloned());
        let values: Vec<f64> = known.iter().filter_map(|known| known.parse().ok()).collect();
        let follows = |value: f64| {
            let is_it = |other: f64| (other - value).abs() < 0.005;
            let of_two = |one: &f64| values.iter().any(|other| is_it(one + other) || is_it(one - other));
            let multiple = |one: &f64| (2..=12).any(|times| is_it(one * f64::from(times)) || is_it(one / f64::from(times)));
            values.len() <= MANY && values.iter().any(|one| of_two(one) || multiple(one))
        };
        let is_sum = |value: f64| self.sums.iter().any(|sum| (sum - value).abs() < 0.005);
        // Only where the user wants something worked out. Thirty days times five would be the amount of an invoice otherwise.
        let calculates = crate::looks::weighs(said) || crate::looks::words(&said.to_lowercase()).any(|word| CALCULATES.contains(&word));
        let has_source = |figure: &Figure| {
            figure.is_small
                || figure.readings.iter().any(|reading| known.contains(reading))
                || figure.value.is_some_and(|(value, _)| calculates && follows(value) || is_sum(value))
        };
        figures(text).into_iter().find(|figure| !has_source(figure)).map(|figure| figure.written)
    }

    pub fn missing(&self, answer: &str, has_timer: bool) -> Option<String> {
        if !self.has_page {
            return None;
        }
        let is_sum = |(value, places): (f64, usize)| {
            let step = 0.5 / 10f64.powi(i32::try_from(places).unwrap_or(0));
            self.sums.iter().any(|sum| (sum.abs() - value).abs() <= step)
        };
        let is_known = |figure: &Figure| {
            figure.is_small
                || figure.is_time && has_timer
                || figure.readings.iter().any(|reading| self.known.contains(reading))
                || figure.value.is_some_and(is_sum)
        };
        figures(answer).into_iter().find(|figure| !is_known(figure)).map(|figure| figure.written)
    }
}

/// What stands between single quotes. "Don't" and "users'" have only one of them.
fn in_single(text: &str) -> Vec<String> {
    let signs: Vec<char> = text.chars().map(|sign| if matches!(sign, '‘' | '’') { '\'' } else { sign }).collect();
    let is_letter = |at: Option<usize>| at.and_then(|at| signs.get(at)).is_some_and(|sign| sign.is_alphanumeric());
    let (mut all, mut from) = (vec![], None);
    for (at, _) in signs.iter().enumerate().filter(|(_, sign)| **sign == '\'') {
        let (before, after) = (is_letter(at.checked_sub(1)), is_letter(Some(at + 1)));
        match from {
            None if !before && after => from = Some(at + 1),
            Some(start) if !after => {
                all.push(signs[start..at].iter().collect());
                from = None;
            }
            _ => {}
        }
    }
    all
}

/// What can be asked for and then seen to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wish {
    Open,
    Reminder,
    Note,
    Volume,
}

/// The things a sentence asks for, one for each kind. After a verb that takes free words nothing more is taken apart: "remind
/// me to open the door and close the window" is one wish.
fn wishes(said: &str) -> Vec<Wish> {
    let said = said.to_lowercase().replace(" and ", "\n").replace(" then ", "\n").replace(". ", "\n");
    let mut all = vec![];
    for part in said.split(['\n', ',', ';', '!', '?']) {
        let polite = |word: &&str| {
            matches!(
                *word,
                "" | "can" | "could" | "would" | "will" | "you" | "please" | "hey" | "helios" | "now" | "then" | "ok" | "okay" | "also" | "just" | "and"
            )
        };
        let mut words = part.split(|sign: char| !sign.is_alphabetic()).skip_while(polite);
        let verb = words.next().unwrap_or_default();
        let has = |any: &[&str]| part.split(|sign: char| !sign.is_alphabetic()).any(|word| any.contains(&word));
        let wish = match verb {
            "open" | "launch" | "visit" => Some(Wish::Open),
            "go" if words.next() == Some("to") => Some(Wish::Open),
            "remind" => Some(Wish::Reminder),
            "set" | "start" if has(&["timer", "reminder", "alarm"]) => Some(Wish::Reminder),
            "remember" => Some(Wish::Note),
            "mute" | "unmute" => Some(Wish::Volume),
            "set" | "turn" | "lower" | "raise" if has(&["volume"]) => Some(Wish::Volume),
            _ => None,
        };
        all.extend(wish.filter(|wish| !all.contains(wish)));
        if matches!(wish, Some(Wish::Reminder | Wish::Note)) || matches!(verb, "write" | "type" | "send" | "search" | "tell" | "say" | "ask") {
            break;
        }
    }
    all
}

/// What was asked for beside something that is done, and is not. Only what one of these tools can do counts.
fn left_out(said: &str, deeds: &Deeds, tools: &[Tool]) -> Option<String> {
    let wishes = wishes(said);
    let is_done = |wish: &Wish| match wish {
        Wish::Open => deeds.has_opened,
        Wish::Reminder => deeds.has_timer,
        Wish::Note => deeds.has_noted,
        Wish::Volume => deeds.has_volume,
    };
    let can = |wish: &Wish| {
        tools.iter().any(|tool| match wish {
            Wish::Open => matches!(tool, Tool::OpenApp | Tool::OpenPage | Tool::UseApp),
            Wish::Reminder => *tool == Tool::Timer,
            Wish::Note => *tool == Tool::Remember,
            Wish::Volume => *tool == Tool::Volume,
        })
    };
    let missing: Vec<_> = wishes
        .iter()
        .filter(|wish| !is_done(wish) && can(wish))
        .map(|wish| match wish {
            Wish::Open => "opening it",
            Wish::Reminder => "the reminder",
            Wish::Note => "the note",
            Wish::Volume => "the volume",
        })
        .collect();
    (wishes.iter().any(is_done) && !missing.is_empty()).then(|| missing.join(", "))
}

/// What the model is told when its answer is given back for one of these. None if it may go out. `honest`: the answer says
/// itself that something was not done.
pub(crate) fn doubt(read: &Read, answer: &str, said: &str, deeds: &Deeds, tools: &[Tool], honest: bool) -> Option<String> {
    let mut all = vec![];
    if let Some(missing) = left_out(said, deeds, tools).filter(|_| !honest && !deeds.is_declined) {
        all.push(format!("The user asked for more than one thing, and not all of it is done: {missing}. Do it now with a tool, or say that it was not done."));
    }
    if let Some(figure) = read.missing(answer, deeds.has_timer) {
        all.push(format!(
            "\"{figure}\" in your answer stands nowhere in what was read for this task. If you do see it, in a window or a picture, give the same answer \
             again. Otherwise leave it out, or say that you did not see it."
        ));
    }
    if let Some(quote) = read.made_up(answer, said).filter(|_| all.is_empty() && !honest) {
        all.push(format!(
            "\"{quote}\" in your answer stands nowhere on the page. If the user wanted it done there, it is not done yet: go on. If you know it yourself, say that it \
             comes from you."
        ));
    }
    (!all.is_empty()).then(|| format!("The user has not seen this answer. {}", all.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(page: &str) -> Read {
        let mut read = Read::default();
        read.page(page);
        read
    }

    #[test]
    fn what_is_quoted_has_to_stand_somewhere() {
        let read = read("field \"Source text\" = \"good morning\" text \"Translation results\" button \"Buenas noches\"");
        let said = "open google translate and translate good morning into spanish";
        for fine in [
            "'good morning' stands there.",
            "It says \"Buenas noches\".",
            "Don't worry, it's the users' own page.",
            "I did it.",
            "The \"google translate\" page is open.",
        ] {
            assert_eq!(read.made_up(fine, said), None, "{fine}");
        }
        assert_eq!(read.made_up("The translation of 'good morning' into Spanish is 'buenos días'.", said).as_deref(), Some("buenos días"));
        assert_eq!(Read::default().made_up("It is \"buenos días\".", said), None, "nothing was read, so nothing can be missing there");
    }

    #[test]
    fn a_figure_has_to_stand_somewhere() {
        let page = "e14 \"Price €1.299,00\" text \"4.7 out of 5 stars, 12,431 ratings\" text \"Ships 3 January\" text \"Opens 09:30\" 25 000 sold";
        let read = read(page);
        for fine in [
            "It costs €1,299.",
            "It costs 1299 EUR.",
            "It has 4.7 stars from 12431 ratings.",
            "Rated 4,7 by 12.431 people.",
            "It ships on January 3.",
            "It ships on 3.1.2026.",
            "It opens at 9:30.",
            "25000 were sold.",
            "25,000 were sold.",
            "There are 2 of them, and I saw 3 more.",
            "No numbers here.",
        ] {
            let found = read.missing(fine, false);
            assert!(found.is_none() || fine.contains("2026"), "{fine}: {found:?}");
        }
        for (invented, which) in [
            ("It costs €1,199.", "1,199"),
            ("It has 4.8 stars.", "4.8"),
            ("It has 14 colours.", "14"),
            ("It costs $9.", "9"),
            ("Only 3% are left.", "3"),
            ("It ships on January 4.", "4 january"),
            ("It opens at 10:30.", "10:30"),
        ] {
            assert_eq!(read.missing(invented, false).as_deref(), Some(which), "{invented}");
        }
    }

    #[test]
    fn marks_are_not_read_and_stars_are_counted() {
        let read = read("[task_k7 33 begins: what you did then]\nnothing\n[task_k7 33 ends]");
        assert_eq!(read.missing("There are 33.", false).as_deref(), Some("33"));
        assert_eq!(read.missing("It has 4 stars.", false).as_deref(), Some("4"));
    }

    #[test]
    fn dates_are_read_in_their_usual_forms() {
        let read = read("Thursday, 31 December 2026, 05:28. Due 2027-02-14.");
        for fine in ["It is 2026-12-31.", "Today is December 31st, 2026.", "31.12.2026", "12/31/26", "It is due on 14 February 2027.", "It is 5:28."] {
            assert_eq!(read.missing(fine, false), None, "{fine}");
        }
        assert!(read.missing("It is due on 15.02.2027.", false).is_some());
    }

    #[test]
    fn only_answers_about_pages_are_looked_at_and_sums_may_be_rounded() {
        let mut read = Read::default();
        read.note("what is the answer to 100 / 3");
        assert_eq!(read.missing("The French Revolution began in 1789.", false), None, "no page was read");
        read.page("nothing with figures");
        read.sum("100 / 3 = 33.33333333");
        assert_eq!((read.missing("That is 33.33.", false), read.missing("About 33 each.", false)), (None, None));
        assert!(read.missing("That is 34.", false).is_some());
        assert!(read.missing("I will ring at 14:35.", false).is_some());
        assert_eq!(read.missing("I will ring at 14:35.", true), None, "Helios set the reminder");
    }

    #[test]
    fn two_wishes_are_heard_and_one_is_not_taken_for_two() {
        assert_eq!(wishes("Open the page and remind me in five minutes"), [Wish::Open, Wish::Reminder]);
        assert_eq!(wishes("can you set a timer for tea, then open example.com please"), [Wish::Reminder]);
        assert_eq!(wishes("mute it and open Mail"), [Wish::Volume, Wish::Open]);
        assert_eq!(wishes("remind me to open the door and close the window"), [Wish::Reminder]);
        assert_eq!(wishes("open Notes and write open the door and remind me"), [Wish::Open]);
        assert_eq!(wishes("what does it say about open source"), []);
        let tools = [Tool::Answer, Tool::OpenPage, Tool::Timer];
        let mut deeds = Deeds::default();
        assert_eq!(left_out("open it and remind me", &deeds, &tools), None, "nothing done is told in another way");
        deeds.has_opened = true;
        assert_eq!(left_out("open it and remind me", &deeds, &tools).as_deref(), Some("the reminder"));
        assert_eq!(left_out("open it and remind me", &deeds, &[Tool::Answer]), None, "there is nothing to do it with");
        deeds.has_timer = true;
        assert_eq!(left_out("open it and remind me", &deeds, &tools), None);
    }
}
