//! Research over several sources, as far as it needs no model and no search: which wishes are meant, the questions a model has
//! written, the numbered list of sources and what an answer has to hold. Whoever runs it is in `answers`.
use crate::{checks, looks};
use helios_actions::text::{clean, words};
use helios_core::Json;
use std::collections::HashSet;

/// One page a search has found, as it came: every word of it was written by others.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub address: String,
    pub snippet: String,
    /// The lines of the page that fit the question. Not for every page.
    pub text: String,
}

/// So many sources go to the model, so many of one site, and so many letters of each. More would not fit into what it reads at once.
const MOST_SOURCES: usize = 8;
const MOST_OF_A_SITE: usize = 3;
const MOST_OF_ONE: usize = 1200;
/// So long a wish is about something else, such as a text that was pasted.
const LONGEST_WISH: usize = 300;
const POLITE: [&str; 11] = ["hey", "hi", "helios", "ok", "okay", "please", "now", "so", "then", "also", "just"];
/// What begins a second order, beside what only hands can do. Research would leave it undone, so such a wish goes the ordinary way, where all of it
/// is seen.
const SECOND: [&str; 32] = [
    "write", "email", "mail", "put", "add", "make", "create", "set", "remind", "post", "buy", "order", "book", "download", "install", "remember", "note",
    "print", "message", "text", "schedule", "draft", "call", "share", "start", "go", "snap", "maximize", "rename", "forward", "hide", "show",
];
/// Things of the user's own, on this computer.
const OWN: [&str; 30] = [
    "file",
    "files",
    "folder",
    "folders",
    "document",
    "documents",
    "tab",
    "tabs",
    "window",
    "windows",
    "picture",
    "pictures",
    "photo",
    "photos",
    "image",
    "images",
    "screenshot",
    "screenshots",
    "spreadsheet",
    "attachment",
    "clipboard",
    "screen",
    "desktop",
    "downloads",
    "email",
    "emails",
    "messages",
    "notes",
    "paragraph",
    "selection",
];
/// A thing of the user's own is meant if one of these stands before it. "The best email providers" is about the world.
const THAT_ONE: [&str; 17] =
    ["the", "a", "an", "two", "both", "these", "those", "my", "our", "open", "other", "first", "second", "last", "which", "research", "compare"];
/// Who names one of these wants something done in it.
const BROWSERS: [&str; 7] = ["browser", "safari", "chrome", "brave", "firefox", "edge", "arc"];
const DOMAINS: [&str; 7] = ["com", "org", "net", "io", "de", "uk", "app"];
/// Before the two letters of a country, these belong to no one site.
const SHARED: [&str; 7] = ["co", "com", "org", "net", "gov", "ac", "edu"];
const ENDINGS: [&str; 10] = ["txt", "pdf", "docx", "xlsx", "pptx", "csv", "png", "jpg", "md", "zip"];
/// "Research folder", "research paper": a thing and no order.
const THINGS: [&str; 16] = [
    "folder",
    "file",
    "files",
    "paper",
    "papers",
    "note",
    "document",
    "documents",
    "department",
    "project",
    "assistant",
    "mode",
    "report",
    "group",
    "and",
    "is",
];
const BEST: [&str; 22] = [
    "best",
    "better",
    "most",
    "least",
    "cheapest",
    "cheaper",
    "fastest",
    "safest",
    "quietest",
    "lightest",
    "strongest",
    "healthiest",
    "easiest",
    "longest",
    "largest",
    "biggest",
    "smallest",
    "newest",
    "highest",
    "lowest",
    "worst",
    "top",
];
const MANY: [&str; 11] = ["several", "multiple", "different", "various", "many", "some", "few", "two", "three", "four", "couple"];
const PLACES: [&str; 5] = ["sources", "sites", "websites", "reviews", "pages"];
const ASKS: [&str; 22] = [
    "what", "find", "check", "look", "search", "see", "ask", "tell", "compare", "research", "read", "get", "which", "how", "is", "are", "do", "does", "who",
    "when", "where", "figure",
];
const CITE: [&str; 7] =
    ["with sources", "with your sources", "cite your sources", "cite sources", "name your sources", "where you got it", "where you found it"];

/// Whether the user asks for something to be researched over several sources. Only the words decide. A wish that points at
/// something, such as "compare these", is not meant: nothing but these words goes to whoever writes the questions.
pub(crate) fn wanted(request: &str) -> bool {
    if request.chars().count() > LONGEST_WISH {
        return false;
    }
    let small = request.to_lowercase().replace('’', "'");
    let bare = |part: &str| -> Vec<String> {
        part.split(|sign: char| !sign.is_alphanumeric() && sign != '\'').filter(|word| !word.is_empty()).map(String::from).collect()
    };
    let all = bare(&small);
    let mut words: &[String] = &all;
    loop {
        let begins = |lead: &[&str]| words.len() > lead.len() && words.iter().zip(lead).all(|(word, lead)| word == lead);
        let leads: [&[&str]; 7] = [
            &["can", "you"],
            &["could", "you"],
            &["would", "you"],
            &["will", "you"],
            &["i", "want", "you", "to"],
            &["i", "need", "you", "to"],
            &["i'd", "like", "you", "to"],
        ];
        let skip = match leads.iter().find(|lead| begins(lead)) {
            Some(lead) => lead.len(),
            None => usize::from(words.first().is_some_and(|word| POLITE.contains(&word.as_str()))),
        };
        if skip == 0 {
            break;
        }
        words = &words[skip..];
    }
    let has = |any: &[&str]| words.iter().any(|word| any.contains(&word.as_str()));
    let at = |place: usize| words.get(place).map_or("", String::as_str);
    let is_second = |clause: &[String]| {
        let clause: Vec<_> = clause.iter().map(String::as_str).skip_while(|word| matches!(*word, "and" | "then" | "please" | "also")).collect();
        // "And show me where you got it" is about the answer.
        let is_about_the_answer = matches!(clause[..], ["show", "me" | "where", ..]);
        clause.first().is_some_and(|word| (SECOND.contains(word) || looks::HANDS.contains(word)) && !is_about_the_answer)
    };
    let after_and = words.iter().enumerate().any(|(place, word)| matches!(word.as_str(), "and" | "then") && is_second(&words[place + 1..]));
    let after_comma = small.split([',', ';', '.', '!', '?']).skip(1).any(|clause| is_second(&bare(clause)));
    let own = words.iter().enumerate().any(|(place, word)| OWN.contains(&word.as_str()) && place > 0 && THAT_ONE.contains(&at(place - 1)));
    // A file or an address that is written out is meant itself.
    let named = small.split_whitespace().any(|word| {
        let word = word.trim_end_matches(['.', ',', '?', '!']);
        word.rsplit_once('.').is_some_and(|(name, ending)| !name.is_empty() && (ENDINGS.contains(&ending) || DOMAINS.contains(&ending)))
    });
    let in_browser =
        words.iter().enumerate().any(|(place, word)| BROWSERS.contains(&word.as_str()) && (1..=2).any(|back| place >= back && at(place - back) == "in"));
    let points = words.iter().enumerate().any(|(place, word)| {
        let is_time = matches!(at(place + 1), "year" | "year's" | "month" | "week" | "winter" | "summer" | "season" | "spring" | "autumn");
        matches!(word.as_str(), "these" | "those" | "this") && !is_time || word == "here"
    });
    // "My daughter" is only a word about the user. What is compared with something of theirs has to be read first.
    let theirs = matches!(at(1), "my" | "our") || at(0) == "compare" && has(&["my", "our"]);
    if after_and || after_comma || own || named || in_browser || points || theirs || matches!(at(1), "it" | "them" | "that" | "him" | "her") {
        return false;
    }
    let research = at(0) == "research" && words.len() > 1 && !THINGS.contains(&at(1));
    let does_research = at(0) == "do" && words.iter().take(5).any(|word| word == "research") && has(&["on", "into", "about"]);
    // "Compare the two contracts and tell me" points at two things, and that "and" joins no second one.
    let has_both = at(1) == "both" || at(1) == "the" && at(2) == "two";
    let compares = at(0) == "compare"
        && !has_both
        && (2..words.len().saturating_sub(1)).any(|place| {
            let joins = matches!(at(place), "and" | "vs" | "versus" | "with" | "to" | "against");
            joins && !(at(place) == "and" && matches!(at(place + 1), "tell" | "say" | "show" | "give"))
        });
    let finds = matches!((at(0), at(1)), ("find" | "figure" | "work", "out"))
        && (at(2) == "which" && has(&BEST) || at(2) == "what" && has(&["best", "safest", "cheapest"]))
        && !has(&OWN)
        && !has(&["running", "installed", "using", "memory", "battery", "cpu"]);
    let asks = ASKS.contains(&at(0));
    // "How many pages" counts something, and "two pages" are pages of a document unless they are on the web.
    let is_place = |place: usize| PLACES.contains(&at(place)) && (at(place) != "pages" || at(place.wrapping_sub(1)) == "web");
    let many = (0..words.len()).any(|place| MANY.contains(&at(place)) && at(place.wrapping_sub(1)) != "how" && (is_place(place + 1) || is_place(place + 2)));
    let spoken = words.join(" ");
    let cites = CITE.iter().any(|phrase| spoken.find(phrase).is_some_and(|found| spoken[..found].split_whitespace().count() >= 4));
    research || does_research || compares || finds || asks && (many || cites)
}

/// One entry of the numbered list. Its number is its place, from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source {
    pub title: String,
    pub site: String,
    pub text: String,
}

/// Something an answer does not hold up to, for the model and for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fault {
    pub to_model: String,
    pub to_user: String,
}

/// So long a question for the search is at most, and so many are taken.
const LONGEST_QUESTION: usize = 120;
const MOST_QUESTIONS: usize = 4;
const LONGEST_TITLE: usize = 100;
const LONGEST_SNIPPET: usize = 300;
/// A shorter sentence without a number or a figure is a headline or a turn of speech.
const STATES: usize = 6;

/// One line, without what a page could use to look like part of a form or like the number of a source.
fn plain(text: &str) -> String {
    clean(text).replace('[', "(").replace(']', ")").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect::<String>().trim_end().into()
}

/// The questions in a reply of the form, each once. "Bike range" and "Range bike?" are the same question.
pub(crate) fn questions(reply: &str) -> Vec<String> {
    let json = Json::parse(reply.trim().as_bytes()).ok();
    let list = json.as_ref().and_then(|json| json.get("questions")).and_then(Json::as_list).unwrap_or_default();
    let mut seen = HashSet::new();
    list.iter()
        .filter_map(|question| Some(plain(question.as_str()?)))
        .filter(|question| (3..=LONGEST_QUESTION).contains(&question.chars().count()))
        .filter(|question| {
            let mut words: Vec<_> = words(question).collect();
            words.sort();
            !words.is_empty() && seen.insert(words)
        })
        .take(MOST_QUESTIONS)
        .collect()
}

/// The answer in a reply of the form, and where the model says that the sources do not agree. None if there is no answer.
pub(crate) fn written(reply: &str) -> Option<(String, String)> {
    let json = Json::parse(reply.trim().as_bytes()).ok()?;
    let text = |name: &str| json.get(name).and_then(Json::as_str).map(|text| clean_lines(text).trim().to_string());
    let answer = text("answer").filter(|answer| !answer.is_empty())?;
    Some((answer, text("disagree").unwrap_or_default()))
}

/// `clean`, but the lines stay.
fn clean_lines(text: &str) -> String {
    text.lines().map(clean).collect::<Vec<_>>().join("\n")
}

/// The same page is the same however its address is written, and the site is the name somebody pays for. None if this is no address on the web.
fn address(address: &str) -> Option<(String, String)> {
    let rest = address.trim().strip_prefix("https://").or_else(|| address.trim().strip_prefix("http://"))?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = path.split_once('/').unwrap_or((path, ""));
    let mut host = host.rsplit('@').next().unwrap_or_default().split(':').next().unwrap_or_default().to_lowercase();
    while let Some(short) = ["www.", "m.", "amp.", "mobile."].iter().find_map(|lead| host.strip_prefix(lead)).filter(|short| short.contains('.')) {
        host = short.into();
    }
    if !host.contains('.') || !host.chars().all(|sign| sign.is_alphanumeric() || matches!(sign, '.' | '-')) {
        return None;
    }
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix("/amp").unwrap_or(path);
    let tracks = |part: &&str| ["utm_", "fbclid", "gclid", "ref="].iter().any(|lead| part.starts_with(lead));
    let query: Vec<_> = query.split('&').filter(|part| !part.is_empty() && !tracks(part)).collect();
    let labels: Vec<_> = host.split('.').collect();
    let is_number = labels.iter().all(|label| label.parse::<u8>().is_ok());
    // "shop.co.uk" is one name, not a shop at "co.uk". "sport.ard.de" is a part of "ard.de".
    let is_country = labels.len() > 2 && labels[labels.len() - 1].len() == 2 && SHARED.contains(&labels[labels.len() - 2]);
    let many = if is_number { labels.len() } else { 2 + usize::from(is_country) };
    let site = labels[labels.len().saturating_sub(many)..].join(".");
    Some((format!("{host}/{path}?{}", query.join("&")), site))
}

/// The numbered list: what every question has found, the best of each first. The same page stands once, with the lines for each question, and so
/// does what a site has more than once.
pub(crate) fn sources(found: &[Vec<Page>]) -> Vec<Source> {
    struct Taken {
        key: String,
        /// All of its text, for knowing a copy.
        whole: String,
        source: Source,
    }
    let mut all: Vec<Taken> = vec![];
    let longest = found.iter().map(Vec::len).max().unwrap_or(0);
    for page in (0..longest).flat_map(|rank| found.iter().filter_map(move |pages| pages.get(rank))) {
        let Some((key, site)) = address(&page.address) else { continue };
        let title = cut(&plain(&page.title), LONGEST_TITLE);
        let whole = plain(&format!("{} {}", cut(&page.snippet, LONGEST_SNIPPET), page.text));
        if let Some(taken) = all.iter_mut().find(|taken| taken.key == key) {
            if !taken.whole.contains(&whole) {
                let keep = cut(&taken.source.text, MOST_OF_ONE.saturating_sub(whole.chars().count() + 1).max(MOST_OF_ONE / 2));
                taken.source.text = cut(&format!("{keep} {whole}"), MOST_OF_ONE);
                taken.whole = format!("{} {whole}", taken.whole);
            }
            continue;
        }
        let is_copy = |taken: &Taken| {
            !whole.is_empty() && taken.whole == whole || !title.is_empty() && taken.source.site == site && taken.source.title.eq_ignore_ascii_case(&title)
        };
        let of_its_site = all.iter().filter(|taken| taken.source.site == site).count();
        if all.len() == MOST_SOURCES || of_its_site == MOST_OF_A_SITE || all.iter().any(is_copy) {
            continue;
        }
        let title = if title.is_empty() { site.clone() } else { title };
        let text = cut(&whole, MOST_OF_ONE);
        all.push(Taken { key, whole, source: Source { title, site, text } });
    }
    all.into_iter().map(|taken| taken.source).collect()
}

/// A stretch of an answer: words, or the numbers in one pair of brackets. A number that cannot be read is 0, which no source has.
enum Piece<'a> {
    Words(&'a str),
    Numbers(Vec<usize>),
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let (mut all, mut from, mut at) = (vec![], 0, 0);
    while let Some(open) = text[at..].find('[').map(|open| at + open) {
        at = open + 1;
        let Some(close) = text[at..].find(']').map(|close| at + close) else { break };
        let inside = &text[at..close];
        let is_numbers =
            inside.contains(|sign: char| sign.is_ascii_digit()) && inside.chars().all(|sign| sign.is_ascii_digit() || matches!(sign, ' ' | ',' | '-' | '–'));
        if !is_numbers {
            continue;
        }
        let number = |text: &str| text.trim().parse::<usize>().unwrap_or(0);
        let numbers = inside.split(',').flat_map(|part| match part.split_once(['-', '–']) {
            Some((first, last)) if number(first) <= number(last) && number(last) - number(first) <= MOST_SOURCES => (number(first)..=number(last)).collect(),
            _ => vec![number(part)],
        });
        all.push(Piece::Words(&text[from..open]));
        all.push(Piece::Numbers(numbers.collect()));
        (from, at) = (close + 1, close + 1);
    }
    all.push(Piece::Words(&text[from..]));
    all
}

/// The numbers a text names, each once, and the text without them.
fn named(text: &str) -> (Vec<usize>, String) {
    let (mut numbers, mut words) = (vec![], String::new());
    for piece in pieces(text) {
        match piece {
            Piece::Words(more) => words += more,
            Piece::Numbers(more) => more.into_iter().for_each(|number| {
                if !numbers.contains(&number) {
                    numbers.push(number);
                }
            }),
        }
    }
    (numbers, words.split_whitespace().collect::<Vec<_>>().join(" ").replace(" .", ".").replace(" ,", ","))
}

/// The sentences of an answer, each with the numbers behind it, also if they stand after its full stop.
fn sentences(answer: &str) -> Vec<&str> {
    const SHORTENED: [&str; 8] = ["e.g", "i.e", "vs", "approx", "etc", "ca", "dr", "st"];
    let mut all = vec![];
    for line in answer.lines() {
        let mut line = line.trim().trim_start_matches(['-', '*', '•', '#', ' ']);
        // "2. " before a point of a list is no sentence.
        if let Some((number, rest)) = line.split_once(['.', ')'])
            && (1..=2).contains(&number.len())
            && number.chars().all(|sign| sign.is_ascii_digit())
            && rest.starts_with(' ')
        {
            line = rest.trim_start();
        }
        let (mut from, mut at) = (0, 0);
        while let Some(end) = line[at..].find(['.', '!', '?']).map(|end| at + end + 1) {
            at = end;
            let mut rest = &line[end..];
            if !rest.starts_with([' ', '[']) {
                continue;
            }
            let before = line[from..end - 1].rsplit([' ', '(']).next().unwrap_or_default().to_lowercase();
            if SHORTENED.contains(&before.as_str()) {
                continue;
            }
            while rest.trim_start().starts_with('[')
                && let Some(close) = rest.find(']')
            {
                rest = &rest[close + 1..];
            }
            let next = rest.trim_start().chars().next();
            if next.is_some_and(char::is_lowercase) {
                continue;
            }
            let end = line.len() - rest.len();
            all.push(&line[from..end]);
            (from, at) = (end, end);
        }
        all.push(&line[from..]);
    }
    all.into_iter().map(str::trim).filter(|sentence| !sentence.is_empty()).collect()
}

/// What an answer does not hold up to: every number has to exist, every statement needs one, a figure has to stand in a source that is named for
/// it, and one site alone is not enough if there is another. `said` is what the user has said, and the date: figures of theirs need no source.
///
/// Nothing for the model repeats words of the answer: they may come from a page, and this is said in the place of the user.
pub(crate) fn faults(answer: &str, sources: &[Source], said: &str) -> Vec<Fault> {
    let mut all: Vec<Fault> = vec![];
    let mut add = |to_model: String, to_user: String| {
        let fault = Fault { to_model, to_user };
        if !all.contains(&fault) {
            all.push(fault);
        }
    };
    let mut sites: Vec<&str> = vec![];
    let mut has_any = false;
    for (place, sentence) in sentences(answer).into_iter().enumerate() {
        let (numbers, words_of_it) = named(sentence);
        let mut read = checks::Read::default();
        read.page("");
        read.note(said);
        for number in numbers {
            let Some(source) = number.checked_sub(1).and_then(|at| sources.get(at)) else {
                let line = format!("There is no source {number}.");
                add(line.clone(), line);
                continue;
            };
            has_any = true;
            read.note(&format!("{}\n{}", source.title, source.text));
            if !sites.contains(&source.site.as_str()) {
                sites.push(&source.site);
            }
        }
        let has_source =
            pieces(sentence).iter().any(|piece| matches!(piece, Piece::Numbers(numbers) if numbers.iter().any(|n| (1..=sources.len()).contains(n))));
        let figure = read.missing(&words_of_it, false);
        let place = place + 1;
        match figure {
            Some(figure) if has_source => add(
                format!("\"{figure}\" in sentence {place} does not stand in the sources named there."),
                format!("The figure {figure} is not in the sources named for it."),
            ),
            figure if !has_source && (figure.is_some() || words(&words_of_it).count() >= STATES && !words_of_it.ends_with(':')) => {
                add(format!("Sentence {place} states something and has no number of a source behind it."), format!("No source is named for: \"{words_of_it}\""))
            }
            _ => {}
        }
    }
    let has_two = sources.iter().any(|source| source.site != sources[0].site);
    if !has_any {
        add("No sentence has the number of a source behind it.".into(), "No source is named in this answer.".into());
    } else if has_two && sites.len() < 2 {
        add("Only one site is named. Use sources of at least two sites.".into(), "Only one site backs this answer, though others were found.".into());
    }
    all
}

/// An answer without the list of sources a model has written under it.
pub(crate) fn without_list(answer: &str) -> String {
    let is_list = |line: &&str| {
        let line = line.trim().trim_start_matches(['*', '#', ' ']).to_lowercase();
        line.starts_with("sources:") || line == "sources"
    };
    answer.lines().take_while(|line| !is_list(line)).collect::<Vec<_>>().join("\n")
}

/// The answer as the user gets it: numbers of no source are gone, and so is a list of sources the model wrote itself.
pub(crate) fn tidy(answer: &str, many: usize) -> String {
    let answer = without_list(answer);
    let mut clean = String::new();
    for piece in pieces(&answer) {
        match piece {
            Piece::Words(words) => clean += words,
            Piece::Numbers(numbers) => {
                let known: String = numbers.iter().filter(|number| (1..=many).contains(*number)).map(|number| format!("[{number}]")).collect();
                if known.is_empty() {
                    clean.truncate(clean.trim_end_matches(' ').len());
                }
                clean += &known;
            }
        }
    }
    clean.trim().into()
}

/// Under the answer: the sources it names, or all of them if it names none.
pub(crate) fn footer(answer: &str, sources: &[Source]) -> String {
    let (numbers, _) = named(answer);
    let is_any = numbers.iter().any(|number| (1..=sources.len()).contains(number));
    let lines = (1..).zip(sources).filter(|(number, _)| !is_any || numbers.contains(number));
    lines.fold("Sources:".into(), |all: String, (number, source)| format!("{all}\n[{number}] {} ({})", source.title, source.site))
}

/// The same list with what the pages say, for the model.
pub(crate) fn listed(sources: &[Source]) -> String {
    let entry = |(number, source): (usize, &Source)| format!("[{}] {} ({})\n{}", number + 1, source.title, source.site, source.text);
    sources.iter().enumerate().map(entry).collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests;
