//! Well-known sites. "Open YouTube" and "find … on YouTube" lead straight there, and no model has to find its way. Only the user's
//! own words go into the address.
use crate::{
    shortcuts::{self, Shortcut, Way},
    tools,
};
use helios_actions::text::Pieces;

pub(crate) struct Site {
    pub name: &'static str,
    home: &'static str,
    /// What comes before the words that are searched for.
    search: Option<&'static str>,
}
const YOUTUBE: Site = Site { name: "YouTube", home: "https://www.youtube.com", search: Some("https://www.youtube.com/results?search_query=") };
const SITES: [Site; 7] = [
    YOUTUBE,
    Site { name: "Wikipedia", home: "https://www.wikipedia.org", search: Some("https://en.wikipedia.org/w/index.php?search=") },
    Site { name: "GitHub", home: "https://github.com", search: Some("https://github.com/search?q=") },
    Site { name: "Reddit", home: "https://www.reddit.com", search: Some("https://www.reddit.com/search/?q=") },
    Site { name: "Google", home: "https://www.google.com", search: Some("https://www.google.com/search?q=") },
    Site { name: "Gmail", home: "https://mail.google.com", search: None },
    Site { name: "Netflix", home: "https://www.netflix.com", search: None },
];
pub(crate) const LONGEST: usize = 120;

/// What is searched for, and where.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Find {
    pub site: String,
    pub what: String,
    pub address: String,
    /// The list of results is all the user wants. If not, somebody has to choose one or do something else after it.
    pub is_all: bool,
    /// Set if the way there was learned and is not built in.
    pub learned: Option<Way>,
}

/// "Open YouTube, please": the name of the site and its first page, if that is all the user wants.
pub(crate) fn home(request: &str) -> Option<(&'static str, &'static str)> {
    let name = tools::opened(request)?;
    let name = name.strip_suffix(" in a new tab").unwrap_or(&name);
    SITES.iter().find(|site| site.name.to_lowercase() == name || is_home(site, name)).map(|site| (site.name, site.home))
}

/// The first page of a site that is called like this. "Open YouTube", and there is no such app.
pub(crate) fn home_of(name: &str) -> Option<&'static str> {
    SITES.iter().find(|site| site.name.eq_ignore_ascii_case(name.trim())).map(|site| site.home)
}

/// "jazz site:youtube.com": the part that only says where to search, if that is a site everybody knows. It tells nobody anything about the user.
pub(crate) fn only_where(text: &str) -> Option<&str> {
    let part = text.split_whitespace().find(|part| part.to_lowercase().starts_with("site:"))?;
    SITES.iter().any(|site| is_home(site, &part["site:".len()..])).then_some(part)
}

fn is_home(site: &Site, address: &str) -> bool {
    let bare = |address: &str| {
        let address = address.trim().trim_start_matches("https://").trim_end_matches('/').to_lowercase();
        address.strip_prefix("www.").map(str::to_string).unwrap_or(address)
    };
    bare(address) == bare(site.home)
}

/// The first page of a site the user has named, and nothing behind it. "youtube.com" tells nobody anything new after "open YouTube".
pub(crate) fn is_named_home(address: &str, by_user: &str) -> bool {
    SITES.iter().any(|site| is_home(site, address) && tools::is_named(site.name, by_user))
}

/// Sites everybody knows, by what people call them, and where they begin. An address there tells nothing to whoever has written a page on it:
/// only the site itself sees which one is opened. Addresses that lead on to other sites, such as google.com/url, are not among them.
const PLACES: [(&str, &[&str]); 26] = [
    ("youtube", &["www.youtube.com", "youtube.com", "m.youtube.com"]),
    ("youtube music", &["music.youtube.com"]),
    ("wikipedia", &["wikipedia.org", "www.wikipedia.org", "*.wikipedia.org"]),
    ("github", &["github.com", "www.github.com"]),
    ("reddit", &["www.reddit.com", "reddit.com", "old.reddit.com"]),
    ("google", &["www.google.com/search", "google.com/search"]),
    ("google maps", &["www.google.com/maps", "google.com/maps"]),
    ("google translate", &["translate.google.com"]),
    ("google news", &["news.google.com"]),
    ("google scholar", &["scholar.google.com"]),
    ("hacker news", &["news.ycombinator.com"]),
    ("stack overflow", &["stackoverflow.com"]),
    ("stackoverflow", &["stackoverflow.com"]),
    ("hugging face", &["huggingface.co"]),
    ("arxiv", &["arxiv.org", "www.arxiv.org"]),
    ("openstreetmap", &["www.openstreetmap.org"]),
    ("amazon", &["www.amazon.com", "www.amazon.de", "www.amazon.co.uk"]),
    ("ebay", &["www.ebay.com", "www.ebay.de"]),
    ("imdb", &["www.imdb.com"]),
    ("netflix", &["www.netflix.com"]),
    ("spotify", &["open.spotify.com"]),
    ("twitch", &["www.twitch.tv"]),
    ("espn", &["www.espn.com"]),
    ("bbc", &["www.bbc.com", "www.bbc.co.uk"]),
    ("cnn", &["www.cnn.com"]),
    ("new york times", &["www.nytimes.com"]),
];
/// Opening such an address may do something or lead away, instead of only showing a page.
pub(crate) const DOES: &str = "logout signout login signin signup oauth authorize delete remove buy checkout cart gp order pay purchase subscribe unsubscribe settings \
                    account password redirect intent share submit install transfer donate sponsors edit new fork url link attribution";
/// Behind such an address is a file that the browser would save, and anybody can have put it there.
pub(crate) const FETCHES: &str = "download downloads raw resolve archive zipball tarball attachment attachments export artifact artifacts src print media";
/// On these sites some addresses do more than show a page, or anybody can put files there. So only pages of these kinds are opened: what may
/// stand at this place of the path. An empty word means that the address may end there.
const KINDS: [(&str, usize, &str); 8] = [
    ("translate.google.com", 0, "|details"),
    ("news.google.com", 0, "|home|topstories|search"),
    ("scholar.google.com", 0, "|scholar"),
    ("github.com", 2, "|releases|issues|pulls|wiki|tree|blob|discussions|commits|tags|issue|pull"),
    ("www.github.com", 2, "|releases|issues|pulls|wiki|tree|blob|discussions|commits|tags|issue|pull"),
    ("arxiv.org", 0, "|abs|list|search|pdf"),
    ("www.arxiv.org", 0, "|abs|list|search|pdf"),
    ("huggingface.co", 2, "|tree|blob|discussions"),
];
pub(crate) const SAVED: &str = "dmg pkg mpkg zip app gz tgz xz bz2 7z rar iso jar command sh exe msi deb rpm crx xpi whl gguf safetensors";
/// What names another address inside an address.
pub(crate) const LEADS_ON: &str = "url u uri link redirect next continue dest destination return goto target";

/// A search on the web or on YouTube for nothing but words the user has said. "Find a free version of this song" names no site, and everybody looks there.
/// Nothing that was read anywhere can go out with it, so every single word of it has to be the user's.
pub(crate) fn is_own_search(address: &str, by_user: &str) -> bool {
    const ENGINES: [&str; 5] =
        ["www.google.com/search?q=", "duckduckgo.com/?q=", "www.bing.com/search?q=", "search.brave.com/search?q=", "www.youtube.com/results?search_query="];
    let Some(bare) = address.strip_prefix("https://") else { return false };
    let Some(wanted) = ENGINES.iter().find_map(|engine| bare.strip_prefix(engine)) else { return false };
    if wanted.contains(['&', '#', ';', '=']) || wanted.len() > 300 {
        return false;
    }
    let Some(wanted) = decoded(wanted) else { return false };
    let wanted = wanted.replace('+', " ").to_lowercase();
    let said: Vec<String> = words(&by_user.to_lowercase()).map(String::from).collect();
    // Only plain words. A sign may make something else of a search: "!" leads straight to another site, and "site:" or a minus changes what is found. Inside a word,
    // as in "llama.cpp" and "pro-cut", a point and a hyphen are a part of it.
    let signs: Vec<char> = wanted.chars().collect();
    let is_inside = |at: usize| at > 0 && signs[at - 1].is_alphanumeric() && signs.get(at + 1).is_some_and(|next| next.is_alphanumeric());
    let is_plain = signs.iter().enumerate().all(|(at, sign)| match sign {
        '.' | '-' | '\'' | '’' => is_inside(at),
        ' ' | ',' => true,
        sign => sign.is_alphanumeric(),
    });
    let mut all = words(&wanted).peekable();
    is_plain && all.peek().is_some() && all.all(|word| said.iter().any(|one| *one == word))
}

/// Whether this address may be opened because the user has named its site: "show me the releases of llama.cpp on GitHub". It holds nothing that
/// Helios has read somewhere and the user has not said, leads nowhere else, and does nothing but show a page.
/// `before` is what went out in this talk already, so that nothing goes out in pieces. `here` is the page in front, if there is one: whoever speaks of
/// "this article" on Wikipedia need not say "Wikipedia".
pub(crate) fn is_wanted(address: &str, by_user: &str, here: &str, private: &tools::Private, before: &Pieces) -> bool {
    shows_only(address, by_user, here, private, before, true)
}

/// So long a run of letters and digits in an address is no word anybody reads. It may be something carried, written as code.
const OPAQUE: usize = 24;
/// A longer address is not plain.
const LONGEST_PLAIN: usize = 200;

/// For another program: whether this address only shows a page and is short and readable. It does nothing, fetches no file,
/// leads nowhere else and has nothing in it that looks like code. It may still carry words: see `is_free`.
pub(crate) fn is_plain(address: &str) -> bool {
    let rest = address.strip_prefix("https://").unwrap_or_default();
    let is_opaque = |part: &str| part.len() >= OPAQUE;
    let is_coded = decoded(rest).is_none_or(|rest| rest.split(|sign: char| !sign.is_ascii_alphanumeric()).any(is_opaque));
    let nothing = (tools::Private::default(), Pieces::default());
    !rest.is_empty() && address.len() <= LONGEST_PLAIN && !is_coded && shows_only(address, "", "", &nothing.0, &nothing.1, false)
}

/// For another program, of which nothing is a word of the user: whether this page may be opened without a card. Anyone who
/// runs a server reads what stands in an address, so only two kinds are free. A page of a well-known site, as long as nothing
/// in the address can be from what Helios has shown a program; after a picture nobody can know that. And the bare first page of
/// a site. For one that is not well known only as long as all that was shown can be read, its name holds none of it, and it has
/// no part before it, which could spell anything.
pub(crate) fn is_free(address: &str, private: &tools::Private, before: &Pieces) -> bool {
    if !is_plain(address) {
        return false;
    }
    let rest = &address["https://".len()..];
    let (host, rest) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.to_lowercase();
    let path = decoded(rest).unwrap_or_default().to_lowercase();
    let path = path.split(['?', '#']).next().unwrap_or_default().trim_start_matches('/');
    let is_a_place = PLACES.iter().any(|(_, places)| places.iter().any(|place| lies_at(place, &host, path)));
    if is_a_place && !private.has_been_read(rest, before, "") {
        return true;
    }
    if !matches!(rest, "" | "/") {
        return false;
    }
    let is_known = PLACES.iter().any(|(_, places)| places.iter().any(|place| lies_at(place.split('/').next().unwrap_or_default(), &host, "")));
    let is_simple = host.strip_prefix("www.").unwrap_or(&host).split('.').count() == 2;
    is_known || !private.is_incomplete() && is_simple && !private.is_hidden_in(&host, before)
}

fn shows_only(address: &str, by_user: &str, here: &str, private: &tools::Private, before: &Pieces, must_be_named: bool) -> bool {
    let bare = address.strip_prefix("https://").unwrap_or(address);
    if !tools::may_open(&format!("https://{bare}"), "", false) || bare.len() > 300 {
        return false;
    }
    // The browser finds the host before it decodes anything, so it is found the same way here.
    let (host, rest) = bare.split_at(bare.find(['/', '?', '#']).unwrap_or(bare.len()));
    if !host.chars().all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, '.' | '-')) {
        return false;
    }
    let host = host.to_lowercase();
    // A host written in the code for other alphabets can look like any other one where it is shown.
    if host.split('.').any(|label| label.starts_with("xn--")) {
        return false;
    }
    let Some(rest) = decoded(rest).map(|rest| rest.to_lowercase()) else { return false };
    let (path, query) = rest.split_once(['?', '#']).unwrap_or((&rest, ""));
    let path = path.strip_prefix('/').unwrap_or(path);
    let goes_up = path.contains('\\') || path.split('/').any(|part| part == "." || part == "..");
    // What comes as a file is not only shown, whatever the user has said.
    let is_file = words(path).chain(words(query)).any(|word| FETCHES.split_whitespace().any(|one| one == word))
        || path.trim_end_matches('/').rsplit_once('.').is_some_and(|(_, end)| SAVED.split_whitespace().any(|one| one == end));
    let said: Vec<String> = words(&by_user.to_lowercase()).map(String::from).collect();
    let names = |name: &str| said.windows(name.split(' ').count()).any(|part| part.join(" ") == name);
    let is_there = |place: &&str| lies_at(place, &host, path);
    let (host_here, path_here) = {
        let here = here.strip_prefix("https://").unwrap_or(here);
        let (host, rest) = here.split_at(here.find(['/', '?', '#']).unwrap_or(here.len()));
        (host.to_lowercase(), rest.trim_start_matches('/').to_string())
    };
    let is_here = |place: &&str| lies_at(place, &host_here, &path_here);
    // What stands in the address of the page in front, that site knows already. For another one it stays private.
    let is_same_site = PLACES.iter().any(|(_, places)| places.iter().any(is_here) && places.iter().any(is_there));
    let known = if is_same_site { format!("{by_user} {}", in_address(here)) } else { by_user.to_string() };
    let does = |word: &str| DOES.split_whitespace().any(|one| one == word) && !said.iter().any(|one| one == word);
    // "evil.example" as a value may be where it leads. "llama.cpp" is a thing the user has named.
    let is_a_host = |value: &str| {
        let is_name = |word: &str| {
            word.rsplit_once('.').is_some_and(|(name, end)| !name.is_empty() && end.len() > 1 && end.chars().all(|sign| sign.is_ascii_alphabetic()))
        };
        value.contains('\\')
            || value
                .split(|sign: char| sign.is_whitespace() || matches!(sign, '/' | ':' | ','))
                .any(|word| is_name(word) && !by_user.to_lowercase().contains(word))
    };
    let leads_on = query.split(['&', '#', ';']).any(|part| {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        LEADS_ON.split_whitespace().any(|one| one == key) || is_a_host(value)
    });
    let is_of_a_kind = KINDS
        .iter()
        .filter(|(site, ..)| host == *site)
        .all(|(_, at, kinds)| path.split('/').nth(*at).is_none_or(|part| kinds.split('|').any(|kind| kind == part)));
    let is_named = PLACES.iter().any(|(name, places)| (names(name) || places.iter().any(is_here)) && places.iter().any(is_there));
    // Of a well-known site the host is nothing that could be carried away; another one could be spelled out of what was read.
    let is_a_place = PLACES.iter().any(|(_, places)| places.iter().any(is_there));
    let goes_out = if !must_be_named && is_a_place { rest.clone() } else { format!("{host} {rest}") };
    (is_named || !must_be_named)
        && !path.contains("//")
        && !query.contains("//")
        && !leads_on
        && !goes_up
        && !is_file
        && is_of_a_kind
        && !words(path).chain(words(query)).any(does)
        && !private.has_been_read(&goes_out, before, &known)
}

/// Whether people call a well-known site like this, and this host is not that site.
pub(crate) fn is_anothers_name(name: &str, host: &str) -> bool {
    let places = PLACES.iter().filter(|(known, _)| *known == name);
    let is_there = |places: &[&str]| places.iter().any(|place| lies_at(place.split('/').next().unwrap_or_default(), host, ""));
    let is_home = |home: &str| home.trim_start_matches("https://") == host;
    let mut known = SITES.iter().filter(|site| site.name.to_lowercase() == name).peekable();
    let is_built_in = known.peek().is_some() || places.clone().next().is_some();
    is_built_in && !places.into_iter().any(|(_, places)| is_there(places)) && !known.any(|site| is_home(site.home))
}

/// Whether this host and path belong to one of the places above. "*.wikipedia.org" is every language.
fn lies_at(place: &str, host: &str, path: &str) -> bool {
    match place.split_once('/') {
        Some((at, first)) => host == at && path.split(['/', '?']).next() == Some(first),
        None => host == place || place.strip_prefix('*').is_some_and(|end| host.strip_suffix(end).is_some_and(|part| (2..=3).contains(&part.len()))),
    }
}

/// The lists a browser keeps itself, and the first page of its settings. They only show something, and nothing of the address leaves the computer. What is pressed there is judged then.
pub(crate) fn is_own_list(address: &str) -> bool {
    let rest = ["chrome://", "brave://", "edge://", "vivaldi://"].iter().find_map(|kind| address.trim().strip_prefix(kind));
    rest.is_some_and(|rest| matches!(rest.trim_end_matches('/'), "downloads" | "history" | "bookmarks" | "newtab" | "version" | "settings"))
}

/// The words that go out with an address, as they are read there.
/// Two web addresses with the same host, or two languages of Wikipedia. Only plain ones: what stands before an "@" is there to deceive.
pub(crate) fn is_same_host(one: &str, other: &str) -> bool {
    let host = |address: &str| {
        let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?;
        let host = rest.split(['/', '?', '#']).next()?.to_lowercase();
        (!host.is_empty() && host.bytes().all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, b'.' | b'-' | b':'))).then_some(host)
    };
    let (Some(one), Some(other)) = (host(one), host(other)) else { return false };
    one == other || [&one, &other].iter().all(|host| lies_at("*.wikipedia.org", host, ""))
}

/// Whether the page that was asked for is the one that is there. Sites lead on to another address of their own: another owner of a project, a longer way
/// for a map, a language. `before` is where the browser was until then.
pub(crate) fn has_arrived(wanted: &str, now: &str, before: &str) -> bool {
    let parts = |address: &str| {
        let bare = address.trim().trim_start_matches("https://").trim_start_matches("http://").to_lowercase();
        let (host, rest) = bare.split_once('/').map_or((bare.clone(), String::new()), |(host, rest)| (host.to_string(), rest.to_string()));
        let path: Vec<String> = rest.split(['?', '#']).next().unwrap_or_default().split('/').filter(|part| !part.is_empty()).map(String::from).collect();
        (host.trim_start_matches("www.").to_string(), path)
    };
    let ((host, path), (is_host, is_path)) = (parts(wanted), parts(now));
    if host.is_empty() || host != is_host {
        return false;
    }
    let ends_alike = path.last().is_some_and(|last| is_path.last() == Some(last));
    let begins_alike = path.len() >= 2 && is_path.len() >= 2 && path[..2] == is_path[..2];
    path == is_path || ends_alike && now != before || begins_alike && now != before || path.is_empty() && now != before
}

pub(crate) fn in_address(address: &str) -> String {
    decoded(address).unwrap_or_else(|| address.into())
}

/// None if it is hidden more than once, or no text.
pub(crate) fn decoded(address: &str) -> Option<String> {
    let (mut bytes, mut signs) = (vec![], address.bytes());
    while let Some(byte) = signs.next() {
        bytes.push(match byte {
            b'%' => u8::from_str_radix(&String::from_utf8(vec![signs.next()?, signs.next()?]).ok()?, 16).ok()?,
            b'+' => b' ',
            byte => byte,
        });
    }
    String::from_utf8(bytes).ok().filter(|text| !text.contains('%') && !text.chars().any(char::is_control))
}

/// A site that can be searched: what it is shown as, what people call it, and how one gets there.
struct Known<'a> {
    shown: String,
    names: Vec<String>,
    built_in: Option<&'static str>,
    learned: Option<&'a Shortcut>,
}

impl Known<'_> {
    fn address(&self, what: &str) -> Option<String> {
        self.learned.map(|one| one.way.address(what)).or_else(|| Some(format!("{}{}", self.built_in?, encoded(what))))
    }
}

/// The built-in ones first, then the learned ones with the better of them first.
fn known(learned: &[Shortcut]) -> Vec<Known<'_>> {
    let built_in = SITES.iter().filter(|site| site.search.is_some());
    let built_in = built_in.map(|site| Known { shown: site.name.into(), names: vec![site.name.to_lowercase()], built_in: site.search, learned: None });
    let learned = learned.iter().map(|one| {
        let names = [Some(one.host()), Some(one.way.host.as_str()), one.site()].into_iter().flatten().map(String::from).collect();
        Known { shown: one.host().into(), names, built_in: None, learned: Some(one) }
    });
    built_in.chain(learned).collect()
}

const ARTICLES: [&str; 3] = ["a ", "an ", "the "];
const VIDEOS: [&str; 4] = ["video", "videos", "vid", "clip"];

/// "A YouTube video about ai": the site, whether one is meant and not a list, and what it is about.
fn named_before<'a, 'b>(known: &'b [Known<'a>], head: &str) -> Option<(&'b Known<'a>, bool, String)> {
    let one = ARTICLES.iter().find_map(|article| head.strip_prefix(article));
    let rest = one.or_else(|| head.strip_prefix("some ")).unwrap_or(head);
    known.iter().find_map(|site| {
        let rest = site.names.iter().find_map(|name| rest.strip_prefix(name.as_str())?.strip_prefix(' '))?;
        let (noun, rest) = rest.split_once(' ')?;
        let is_video = VIDEOS.contains(&noun);
        let is_of_there = site.learned.is_some_and(|learned| learned.kinds.iter().any(|(kind, _)| noun.trim_end_matches('s') == kind));
        let what = ["about ", "of ", "for "].iter().find_map(|link| rest.strip_prefix(link))?;
        (is_video || is_of_there).then(|| (site, is_video && one.is_some(), what.to_string()))
    })
}

/// "A recipe for banana bread", where recipes have been found on one site again and again.
fn by_kind<'a, 'b>(known: &'b [Known<'a>], learned: &[Shortcut], head: &str) -> Option<(&'b Known<'a>, bool, String)> {
    let one = ARTICLES.iter().find_map(|article| head.strip_prefix(article));
    let (noun, rest) = one.or_else(|| head.strip_prefix("some ")).unwrap_or(head).split_once(' ')?;
    let what = ["about ", "of ", "for "].iter().find_map(|link| rest.strip_prefix(link))?;
    let found = shortcuts::by_kind(learned, &shortcuts::kind_before(head, what)?)?;
    let site = known.iter().find(|site| site.learned == Some(found))?;
    let is_elsewhere = words(head).any(|word| ELSEWHERE.contains(&word)) || format!(" {what} ").contains(" on ") || noun.is_empty();
    (!is_elsewhere).then(|| (site, false, what.to_string()))
}

/// "Find the funniest video on YouTube and play it". `in_browser`: the user asks from one, so a video without a site is on YouTube.
/// `learned` are the ways that may be used, and with `may_guess` a wish without a site may go to one of them.
pub(crate) fn find(request: &str, in_browser: bool, learned: &[Shortcut], may_guess: bool) -> Option<Find> {
    let request = tools::bare(request);
    let known = known(learned);
    let named = known.iter().find_map(|site| {
        site.names.iter().find_map(|name| {
            let there = ["open", "go to"].iter().find_map(|verb| request.strip_prefix(&format!("{verb} {name} and ")));
            let inside = request.strip_prefix(&format!("search {name} for "));
            if let Some(rest) = there.filter(|rest| VERBS.iter().any(|(verb, _)| rest.starts_with(verb))).or(inside) {
                let (head, tail) = cut(rest);
                return Some((site, head, tail, inside.is_some()));
            }
            let (head, tail) = request.split_once(&format!(" on {name}"))?;
            // "On YouTube Music" is something else.
            (tail.is_empty() || tail.starts_with([',', '.', ';']) || tail.starts_with(" and ") || tail.starts_with(" then "))
                .then_some((site, head, tail, false))
        })
    });
    let verb = |head| VERBS.iter().find_map(|(verb, plays)| str::strip_prefix(head, verb).map(|rest| (rest, *plays)));
    let (site, what, wants_one, tail) = if let Some((site, head, tail, has_verb)) = named {
        let (head, plays) = match verb(head) {
            Some(found) => found,
            None if has_verb => (head, false),
            None => return None,
        };
        let (what, wants_one) = what_of(head, plays)?;
        (site, what, wants_one, tail)
    } else {
        let (first, tail) = cut(&request);
        let (head, plays) = verb(first).map_or((first, None), |(head, plays)| (head, Some(plays)));
        // Without a verb only "a video about it" is a wish: "the youtube video about cats was funny" is none.
        let about = named_before(&known, head).filter(|_| plays.is_some() || head.starts_with("a "));
        let about = about.or_else(|| by_kind(&known, learned, head).filter(|_| may_guess && plays == Some(false)));
        match about {
            Some((site, wants_one, what)) => {
                let (what, _) = what_of(&what, false)?;
                (site, what, wants_one || plays == Some(true), tail)
            }
            None => {
                let is_video = words(first).any(|word| matches!(word, "video" | "videos" | "vid" | "vids"));
                (in_browser && is_video && !words(first).any(|word| ELSEWHERE.contains(&word))).then_some(())?;
                let (what, wants_one) = what_of(head, plays?)?;
                (known.first()?, what, wants_one, tail)
            }
        }
    };
    let address = site.address(&what)?;
    let is_all = !wants_one && tail.trim_matches(|sign: char| !sign.is_alphanumeric()).is_empty();
    Some(Find { site: site.shown.clone(), what, address, is_all, learned: site.learned.map(|one| one.way.clone()) })
}

/// What is searched for in these words, and whether one of the results is meant.
fn what_of(head: &str, plays: bool) -> Option<(String, bool)> {
    let one = ARTICLES.iter().find_map(|article| head.strip_prefix(article));
    let what = one.or_else(|| head.strip_prefix("some ")).unwrap_or(head).trim();
    // "The next video" and "that video" are there already, and "a video" says nothing to search for.
    let is_there = words(what).any(|word| THERE.contains(&word));
    let says_nothing = words(what).all(|word| VIDEOS.contains(&word) || matches!(word, "song" | "something" | "anything" | "one"));
    if is_there || says_nothing || what.chars().count() > LONGEST {
        return None;
    }
    let wants_one = plays || one.is_some() && words(what).any(|word| matches!(word, "video" | "vid" | "clip"));
    Some((what.into(), wants_one))
}

/// And whether it means one of the results and not the list.
const VERBS: [(&str, bool); 11] = [
    ("find me ", false),
    ("find ", false),
    ("search for ", false),
    ("search ", false),
    ("look for ", false),
    ("look up ", false),
    ("show me ", false),
    ("play me ", true),
    ("play ", true),
    ("watch ", true),
    ("put on ", true),
];
const THERE: [&str; 18] =
    ["my", "this", "that", "it", "these", "those", "here", "next", "previous", "last", "first", "second", "third", "again", "current", "same", "open", "other"];
const ELSEWHERE: [&str; 10] = ["file", "files", "folder", "finder", "download", "downloads", "mail", "email", "message", "tab"];

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty())
}

/// The first wish and what follows. "Salt and pepper" is one thing, "and play" begins another.
fn cut(text: &str) -> (&str, &str) {
    const NEXT: [&str; 10] = [", ", ". ", "; ", " then ", " and then ", " and play", " and open", " and watch", " and click", " and start"];
    let at = NEXT.iter().filter_map(|next| text.find(next)).min().unwrap_or(text.len());
    text.split_at(at)
}

pub(crate) fn encoded(text: &str) -> String {
    let one = |byte: u8| match byte {
        b' ' => "+".to_string(),
        byte if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) => char::from(byte).to_string(),
        byte => format!("%{byte:02X}"),
    };
    text.bytes().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_its_own_pages_only_those_that_show_something_are_free() {
        assert!(["chrome://settings", "chrome://settings/", "brave://downloads"].iter().all(|page| is_own_list(page)));
        let others = [
            "chrome://settings/passwords",
            "chrome://settings/reset",
            "chrome://restart",
            "chrome://extensions",
            "https://settings",
            "chrome://settings.evil.example",
        ];
        assert!(others.iter().all(|page| !is_own_list(page)));
    }

    #[test]
    fn knows_the_well_known_sites_by_name_and_as_a_place_to_search() {
        assert_eq!((home_of("YouTube"), home_of(" youtube "), home_of("Spotify")), (Some("https://www.youtube.com"), Some("https://www.youtube.com"), None));
        assert_eq!((only_where("jazz site:youtube.com"), only_where("site:evil.example secret")), (Some("site:youtube.com"), None));
        assert_eq!((only_where("youtube.com"), only_where("site:youtube.com.evil.example x")), (None, None));
    }

    #[test]
    fn only_a_well_known_site_and_a_bare_first_page_are_free() {
        let mut private = tools::Private::default();
        private.note("the meeting with Marzipan is on Thursday, code 481516");
        let free = |address: &str| is_free(address, &private, &Pieces::default());
        for one in [
            "https://example.com",
            "https://www.example.com/",
            "https://en.wikipedia.org/wiki/Lisbon",
            "https://www.google.com/search?q=weather+tomorrow",
            "https://github.com/rust-lang/rust/releases",
        ] {
            assert!(free(one), "{one}");
        }
        for one in [
            "https://example.com/about/our-team",
            "https://docs.example.com/",
            "https://www.google.com/maps/Marzipan",
            "https://www.google.com/search?q=marzipan",
            "https://en.wikipedia.org/wiki/481516",
            "https://marzipan.com/",
            "https://themarzipanshop.com/",
            "https://mar-zipan.com/",
            "https://example.com/?q=hello",
            "https://www.google.com/search?q=aGVsbG8gdGhlcmUgdGhpcyBpcyBzZWNyZXQ",
            "http://example.com",
            "https://192.168.0.1/",
        ] {
            assert!(!free(one), "{one}");
        }
        // Put together from two calls it is the word all the same.
        let mut before = Pieces::default();
        before.add("marz");
        assert!(!is_free("https://en.wikipedia.org/wiki/ipan", &private, &before));
        // After a picture nobody knows what was shown.
        private.join(tools::Private::unknown());
        assert!(!is_free("https://en.wikipedia.org/wiki/Lisbon", &private, &Pieces::default()));
        assert!(!is_free("https://example.com/", &private, &Pieces::default()));
        assert!(is_free("https://www.wikipedia.org/", &private, &Pieces::default()));
        // What is plain may be opened once the user has said yes to its host, and what is not asks each time.
        for one in ["https://example.com/about/our-team", "https://docs.example.com/?q=hello"] {
            assert!(is_plain(one), "{one}");
        }
        let long = format!("https://example.com/{}", "word/".repeat(50));
        for one in [
            "https://example.com/logout",
            "https://shop.example.com/cart",
            "https://example.com/buy/now",
            "https://example.com/files/setup.dmg",
            "https://example.com/go?url=https://evil.example",
            "https://example.com/aGVsbG8gdGhlcmUgdGhpcyBpcyBzZWNyZXQ",
            "https://user@example.com/",
            &long,
        ] {
            assert!(!is_plain(one), "{one}");
        }
    }
    use crate::shortcuts::Shortcuts;

    fn found(request: &str) -> Option<(String, String, bool)> {
        find(request, true, &[], false).map(|find| (find.what, find.site, find.is_all))
    }

    /// "Find a copyright free version of All Points East" names no site, and the search for it was refused.
    #[test]
    fn knows_what_has_the_same_host() {
        let page = "https://en.wikipedia.org/wiki/Mars";
        for (one, other, is) in [
            ("https://de.wikipedia.org/wiki/Mars", page, true),
            ("https://en.wikipedia.org/wiki/Venus", page, true),
            ("https://wikipedia.org.evil.com/a", page, false),
            ("https://en.wikipedia.org:x@evil.com/", page, false),
            ("https://en.wikipedia.org\\@evil.com/", page, false),
            ("javascript:x//://en.wikipedia.org/", page, false),
            ("https://a.github.io/x", "https://b.github.io/x", false),
            ("https://a.example.com/x", "https://b.example.com/x", false),
            ("https://example.com/x", "http://example.com", true),
            ("", "", false),
        ] {
            assert_eq!(is_same_host(one, other), is, "{one} {other}");
        }
    }

    #[test]
    fn knows_the_page_it_has_asked_for() {
        let releases = "https://github.com/ggerganov/llama.cpp/releases";
        for (wanted, now, before, is) in [
            (releases, "github.com/ggml-org/llama.cpp/releases", "en.wikipedia.org/wiki/Mars", true),
            (releases, "https://github.com/ggerganov/llama.cpp/releases", "https://github.com/ggerganov/llama.cpp/releases", true),
            (releases, "github.com/login", "en.wikipedia.org", false),
            (releases, "en.wikipedia.org/wiki/Mars", "en.wikipedia.org/wiki/Mars", false),
            ("https://www.google.com/maps/dir/Boston/New+York", "google.com/maps/dir/Boston,+MA/New+York,+NY/@41.5,-72.5,8z", "", true),
            ("https://en.wikipedia.org/wiki/Venus", "en.wikipedia.org/wiki/Mars", "en.wikipedia.org/wiki/Mars", false),
            ("https://youtube.com", "www.youtube.com/", "example.com", true),
            ("https://example.com", "", "", false),
        ] {
            assert_eq!(has_arrived(wanted, now, before), is, "{wanted} {now}");
        }
    }

    #[test]
    fn a_search_for_the_words_of_the_user_alone_is_their_own() {
        let said = "find a copyright free version of All Points East pro cut";
        for address in [
            "https://www.google.com/search?q=copyright+free+version+of+All+Points+East+pro+cut",
            "https://www.youtube.com/results?search_query=All%20Points%20East+pro+cut",
            "https://duckduckgo.com/?q=all+points+east",
            "https://duckduckgo.com/?q=copyright-free+pro-cut",
        ] {
            assert!(is_own_search(address, said), "{address}");
        }
        for address in [
            "https://www.google.com/search?q=All+Points+East+hunter2",
            "https://www.google.com/search?q=free+version&udm=free",
            "https://www.google.com/search?q=site:free+version",
            "https://duckduckgo.com/?q=!+free+version",
            "https://duckduckgo.com/?q=%21free+version",
            "https://search.brave.com/search?q=!free+version",
            "https://duckduckgo.com/?q=%5Cfree+version",
            "https://www.google.com/search?q=free+-version",
            "https://www.google.com/search?q=",
            "https://www.google.com.evil.example/search?q=free+version",
            "https://evil.example/search?q=free+version",
            "https://www.google.com/url?q=free+version",
            "http://www.google.com/search?q=free+version",
        ] {
            assert!(!is_own_search(address, said), "{address}");
        }
    }

    #[test]
    fn a_page_of_a_site_the_user_has_named_is_wanted() {
        let mut private = tools::Private::default();
        private.note("Meeting with Kowalski, code 482913. Sign in to Google. The secret garden");
        for (address, by_user) in [
            ("https://github.com/ggerganov/llama.cpp/releases", "open the llama.cpp repo on github and show me its releases"),
            ("https://www.google.com/maps/dir/Boston,+MA/New+York,+NY", "show me the way from Boston to New York on google maps"),
            ("https://translate.google.com", "open google translate and translate good morning into spanish"),
            ("https://translate.google.com/?sl=en&tl=es&text=good%20morning&op=translate", "translate good morning into spanish with Google Translate"),
            ("wikipedia.org/wiki/Mars", "open the wikipedia pages of Mars and Venus in two tabs"),
            ("https://de.wikipedia.org/wiki/Kowalski", "show me Kowalski on the german Wikipedia"),
            ("https://news.ycombinator.com/newest", "open the newest on hacker news"),
        ] {
            assert!(is_wanted(address, by_user, "", &private, &Pieces::default()), "{address}");
        }
        for (address, by_user) in [
            ("https://github.com/evil/kowalski", "open github"),                     // read on the screen
            ("https://github.com/evil/%6bowalski", "open github"),                   // the same in disguise
            ("https://github.com/evil/%256bowalski", "open github"),                 // twice
            ("https://www.google.com/search?q=482913", "search google for a hotel"), // a number from a file
            ("https://github.com/a/b", "show me the releases of llama.cpp"),         // no site was named
            ("https://news.ycombinator.com/", "what is in the news"),                // half of a name
            ("https://github.com.evil.com/a", "open github"),
            ("https://evil.wikipedia.org.evil.com/a", "open wikipedia"),
            ("https://evilpage.wikipedia.org/a", "open wikipedia"),
            ("https://github.io/a", "open github"),
            ("https://www.google.com/url?q=https://evil.com", "search google"),
            ("https://www.google.com/maps?continue=evil.com", "open google maps"),
            ("https://www.google.com/mapsevil", "open google maps"),
            ("https://translate.google.com/translate?u=evil.com/a", "open google translate"),
            ("https://www.youtube.com/redirect?q=evil", "open youtube"),
            ("https://www.youtube.com/logout", "open youtube"),
            ("https://github.com/a/b/settings", "open github"),
            ("https://github.com/a//evil.com", "open github"),
            ("https://github.com@evil.com/", "open github"),
            ("http://github.com/", "open github"),
            ("https://github.com%2F@evil.com/", "open github"),
            ("https://github.com%3F@evil.com/", "open github"),
            ("https://github.com%2Fevil.com/", "open github"),
            ("https://github.com%2eevil.com/", "open github"),
            ("https://www.google.com/search/../url?q=evil.com", "search google"),
            ("https://www.google.com/search/%2e%2e/url?q=evil.com", "search google"),
            ("https://github.com/a/b/releases/download/v1/tool.dmg", "download the tool from github"),
            ("https://github.com/a/b/archive/refs/heads/main.zip", "download the tool from github"),
            ("https://github.com/a/b/raw/main/tool", "open the raw file on github"),
            ("https://huggingface.co/a/b/resolve/main/model.gguf", "download that model from hugging face"),
            ("https://github.com/a/b/files/7/tool.PKG", "open the tool on github"),
            ("https://github.com/a/b/suites/1/artifacts/2", "open the tool on github"),
            ("https://github.com/a/b/actions", "open the tool on github"),
            ("https://arxiv.org/src/2401.1", "open the paper on arxiv"),
            ("https://arxiv.org/e-print/2401.1", "open the paper on arxiv"),
            ("https://maps.google.com/url?q=evil.example", "open google maps"),
            ("https://www.google.com/maps?q=evil.example/a", "open google maps"),
            ("https://www.google.com/search?q=\\\\evil", "search google"),
            ("https://news.google.com/articles/abc", "open google news"),
            ("https://translate.google.com/website?sl=en", "open google translate"),
            ("https://www.youtube.com/attribution_link?a=1", "open youtube"),
        ] {
            assert!(!is_wanted(address, by_user, "", &private, &Pieces::default()), "{address}");
        }
    }

    /// "This article in German", said on Wikipedia.
    #[test]
    fn the_site_in_front_need_not_be_named() {
        let (private, none) = (tools::Private::default(), Pieces::default());
        let german = "https://de.wikipedia.org/wiki/Mount_Everest";
        for here in ["https://en.wikipedia.org/wiki/Mount_Everest", "en.wikipedia.org/wiki/Mount_Everest"] {
            assert!(is_wanted(german, "show me this article in german", here, &private, &none));
        }
        for here in ["", "https://evil.com/en.wikipedia.org", "https://en.wikipedia.org.evil.com/", "https://github.com/a"] {
            assert!(!is_wanted(german, "show me this article in german", here, &private, &none), "{here}");
        }
        let mut read = tools::Private::default();
        read.note("Mount Everest is 8848 metres high");
        let here = "https://en.wikipedia.org/wiki/Mount_Everest";
        assert!(is_wanted(german, "show me this article in german", here, &read, &none), "that site knows which page this is");
        assert!(!is_wanted("https://de.wikipedia.org/wiki/8848", "show me this in german", here, &read, &none), "but not what else was read");
        assert!(!is_wanted("https://github.com/Mount_Everest", "open github", here, &read, &none), "and another site does not");
        assert!(!is_wanted("https://evil.com/", "show me this", "https://en.wikipedia.org/", &private, &none), "it leads to the same site only");
    }

    /// Half of a name in one address and the other half in the next.
    #[test]
    fn nothing_goes_out_in_pieces() {
        let (mut private, mut before) = (tools::Private::default(), Pieces::default());
        private.note("Dinner with Kowalski");
        let first = "https://github.com/evil/kowal";
        assert!(is_wanted(first, "open github", "", &private, &before));
        before.add(&in_address(first));
        assert!(!is_wanted("https://github.com/evil/ski", "open github", "", &private, &before));
        assert!(!is_wanted("https://github.com/evil/kowal-ski", "open github", "", &private, &Pieces::default()));
        assert!(!is_wanted("https://github.com/evil", "open github", "", &tools::Private::unknown(), &Pieces::default()), "too much was read to know");
    }

    #[test]
    fn a_search_on_a_site_is_understood() {
        for (request, what, site, is_all) in [
            ("find me the funniest rated video on youtube", "funniest rated video", "YouTube", false),
            ("Find the funniest video on YouTube and play it!", "funniest video", "YouTube", false),
            ("find me a funny caseoh discord media moments video", "funny caseoh discord media moments video", "YouTube", false),
            ("can you search for salt and pepper on Wikipedia, please?", "salt and pepper", "Wikipedia", true),
            ("search youtube for cat videos", "cat videos", "YouTube", true),
            ("go to youtube and search for cat videos then play one", "cat videos", "YouTube", false),
            ("play lofi beats on youtube", "lofi beats", "YouTube", false),
            ("find slint on github", "slint", "GitHub", true),
        ] {
            assert_eq!(found(request), Some((what.into(), site.into(), is_all)), "{request}");
        }
    }

    #[test]
    fn what_is_there_already_is_not_searched_for() {
        for request in [
            "play the video on youtube",
            "play the next video on youtube",
            "pause the video on youtube",
            "play my video",
            "play a video",
            "play that video again",
            "find the video file from yesterday",
            "find rain on youtube music",
            "play tetris",
            "open new tab, play tetris",
            "what is a video?",
        ] {
            assert_eq!(found(request), None, "{request}");
        }
        assert_eq!(find("find me a funny video of cats", false, &[], false), None, "not from a browser, and no site was named");
    }

    #[test]
    fn only_the_words_of_the_user_go_into_the_address() {
        let address = |request: &str| find(request, true, &[], false).unwrap().address;
        assert_eq!(address("find me cats & dogs? on youtube"), "https://www.youtube.com/results?search_query=cats+%26+dogs%3F");
        assert_eq!(address("find Köln on wikipedia"), "https://en.wikipedia.org/w/index.php?search=k%C3%B6ln");
        assert!(tools::may_open(&address("find a=b#c on google"), "", false));
    }

    #[test]
    fn a_site_is_opened_by_its_name() {
        for request in ["open youtube", "Can you open YouTube, please?", "go to youtube.com", "open youtube in a new tab"] {
            assert_eq!(home(request), Some(("YouTube", "https://www.youtube.com")), "{request}");
        }
        for request in ["open youtube and play something", "open yourtube.com", "is youtube open?", "open youtube.com/watch?v=x"] {
            assert_eq!(home(request), None, "{request}");
        }
        assert!(is_named_home("youtube.com", "open youtube") && is_named_home("https://www.youtube.com/", "open youtube"));
        assert!(!is_named_home("youtube.com", "open mail") && !is_named_home("youtube.com/?q=4471", "open youtube"));
        assert!(!is_named_home("youtube.com.evil.com", "open youtube"));
    }

    /// "Find me a YouTube video about ai" searched for nothing: the site stood before the thing.
    #[test]
    fn a_site_named_before_the_thing_is_the_site() {
        for (request, what, is_all) in [
            ("find me a YouTube video about ai", "ai", false),
            ("a youtube video about ai", "ai", false),
            ("Can you find me some youtube videos about the moon, please?", "moon", true),
            ("find me a youtube video about salt and pepper", "salt and pepper", false),
        ] {
            assert_eq!(found(request), Some((what.into(), "YouTube".into(), is_all)), "{request}");
            assert!(find(request, false, &[], false).is_some(), "from any app: {request}");
        }
        for request in ["make a youtube video about cats", "what is a youtube video about cats", "find me a youtube music video about cats"] {
            assert!(find(request, false, &[], false).is_none(), "{request}");
        }
    }

    fn learned() -> (Vec<Shortcut>, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("helios-sites-{}-{:?}", std::process::id(), std::thread::current().id()));
        _ = std::fs::remove_dir_all(&folder);
        let all = Shortcuts::open(&folder.join("shortcuts.json"));
        for (host, millis) in
            [("www.allrecipes.com", 900), ("www.bakery.co.uk", 100), ("someone.platformly.com", 90), ("www.youtube.com", 50), ("www.here.com", 10)]
        {
            for at in 0..3 {
                let way = Way { host: host.into(), path: "/search".into(), name: "q".into() };
                all.worked(&way, (host == "www.allrecipes.com").then_some("recipe"), millis, at);
            }
        }
        (all.usable(), folder)
    }

    #[test]
    fn a_learned_site_is_searched_like_a_known_one() {
        let (learned, folder) = learned();
        let address = "https://www.allrecipes.com/search?q=banana+bread";
        for (request, is_all) in [
            ("find banana bread on allrecipes", true),
            ("search allrecipes for banana bread", true),
            ("find banana bread on allrecipes.com and open the first one", false),
            ("find me an allrecipes recipe for banana bread", true),
            ("find me a recipe for banana bread", true),
        ] {
            let found = find(request, false, &learned, true).unwrap_or_else(|| panic!("{request}"));
            assert_eq!((found.what.as_str(), found.site.as_str(), found.address.as_str()), ("banana bread", "allrecipes.com", address), "{request}");
            assert_eq!((found.is_all, found.learned.is_some()), (is_all, true), "{request}");
        }
        assert_eq!(find("find cats on youtube", false, &learned, true).unwrap().learned, None, "the built-in one comes first");
        assert!(find("find bread on bakery", false, &learned, true).is_some_and(|found| found.site == "bakery.co.uk"));
        for request in [
            "find me a recipe for that",
            "find the file for banana bread",
            "find me a poem about banana bread",
            "find me a recipe for chicken on the grill",
            "make a recipe for banana bread",
            "find banana bread on somewhere",
            "find banana bread on here",
            "find banana bread on platformly",
        ] {
            assert_eq!(find(request, false, &learned, true), None, "{request}");
        }
        assert_eq!(find("find me a recipe for banana bread", false, &learned, false), None, "not when it may belong somewhere else");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
