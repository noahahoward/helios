//! The fastest way to search a site, learned from what has worked: after words of the user were typed into a search field, the address of the results
//! tells how to get there at once the next time.
//!
//! It is only ever a page with results. Kept are the place, the name of the parameter and what kind of thing was wanted there, never what was searched for.
//! An address is text by others, so everything that is not plainly a search is left alone.
use crate::{habits, net, scene::Scene, sites};
use helios_actions::{Group, Role};
use helios_core::Json;
use helios_platform::{Element, Tree};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

const VERSION: i64 = 1;
/// The ones that were not used for the longest time go first.
const MOST: usize = 200;
/// The kinds of thing that are kept for one way.
const MOST_KINDS: usize = 12;
/// So often the same kind of thing has to have led to a site before a wish without a site goes there.
const OFTEN: u32 = 3;
/// In a host, a path or the name of a parameter, these speak of more than showing what was found. Added to what is never opened anyway.
const MORE: &str = "accounts admin auth sso register session sessions pay payments payment billing bank banking wallet basket orders send compose mail inbox \
                    messages message post posts add vote follow like signout profile health medical private secure";
/// A path with one of these inside a longer word is none to learn either: "myaccount", "userlogin".
const INSIDE: [&str; 11] = ["login", "signin", "signup", "logout", "account", "passw", "checkout", "payment", "redirect", "oauth", "unsubscribe"];
/// A parameter with one of these may hold a key, do something or change something.
const NOT_A_SEARCH: &str = "token key auth sid session sess csrf xsrf nonce sig signature code secret pass pwd apikey otp id jwt hash ticket state action \
                            do cmd command exec run delete remove set update save email phone msg";
/// Names that only a network at home knows.
const AT_HOME: [&str; 7] = [".local", ".lan", ".internal", ".home.arpa", ".home", ".corp", ".localhost"];

/// A way to search a site: `https://host/path?name=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Way {
    pub host: String,
    pub path: String,
    pub name: String,
}

impl Way {
    pub(crate) fn address(&self, what: &str) -> String {
        format!("https://{}{}?{}={}", self.host, self.path, self.name, sites::encoded(what))
    }

    /// Whether this address shows what was searched for this way.
    pub(crate) fn shows(&self, address: &str, what: &str) -> bool {
        let bare = |host: &str| host.strip_prefix("www.").unwrap_or(host).to_string();
        parts(address).is_some_and(|(host, path, query)| {
            bare(&host) == bare(&self.host)
                && path == self.path
                && query.iter().any(|(name, value)| *name == self.name && sites::decoded(value).is_some_and(|value| plain(&value) == plain(what)))
        })
    }
}

/// One way, with how it has done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub(crate) way: Way,
    /// What kind of thing was wanted there, with how often it worked since it last failed.
    pub kinds: Vec<(String, u32)>,
    pub good: u32,
    pub bad: u32,
    /// How long it took on average until the results were there.
    pub millis: u64,
    pub last: i64,
    /// It failed, and is not used again before it has worked by hand once more.
    pub is_out: bool,
}

impl Shortcut {
    /// The site, as it is shown.
    pub fn host(&self) -> &str {
        self.way.host.strip_prefix("www.").unwrap_or(&self.way.host)
    }

    /// What people call it: "allrecipes" for www.allrecipes.com. None if that word says nothing by itself, as in "here.com", and for everything
    /// beside the site itself: on a host that many share, "someone.platform.com" is not the platform. Which endings are two parts long cannot all
    /// be known, so an unknown one leaves only the full address.
    pub(crate) fn site(&self) -> Option<&str> {
        let parts: Vec<&str> = self.host().split('.').collect();
        let is_site = parts.len() == 2 && !SECOND.contains(&parts[0]) || parts.len() == 3 && parts[2].len() == 2 && SECOND.contains(&parts[1]);
        is_site.then_some(parts[0]).filter(|name| thing(name).is_some())
    }
}

/// What stands before the country in an ending of two parts, as in "co.uk".
const SECOND: [&str; 7] = ["co", "com", "org", "net", "ac", "gov", "edu"];

fn site_of(host: &str) -> &str {
    let parts: Vec<&str> = host.split('.').collect();
    let is_second = parts.len() > 2 && SECOND.contains(&parts[parts.len() - 2]);
    parts.get(parts.len().saturating_sub(if is_second { 3 } else { 2 })).copied().unwrap_or(host)
}

/// The parts of a name, also those that are only told apart by a capital letter: "returnUrl".
fn tokens(text: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut was_small = false;
    for sign in text.chars() {
        if !sign.is_alphanumeric() || sign.is_uppercase() && was_small {
            all.push(String::new());
        }
        was_small = sign.is_lowercase();
        if sign.is_alphanumeric() {
            all.last_mut().into_iter().for_each(|one| one.extend(sign.to_lowercase()));
        }
    }
    all.retain(|one| !one.is_empty());
    all
}

fn listed(word: &str, lists: &[&str]) -> bool {
    lists.iter().any(|list| list.split_whitespace().any(|one| one == word))
}

/// A number of a person or an order, or a key.
fn is_random(text: &str) -> bool {
    let long_number = text.split(|sign: char| !sign.is_ascii_digit()).any(|number| number.len() > 4);
    let mixed = |part: &str| part.len() >= 24 || part.len() >= 12 && part.chars().any(|c| c.is_ascii_digit()) && part.chars().any(char::is_alphabetic);
    long_number || text.split(['-', '_', '.', '~']).any(mixed)
}

/// Whether a part of a host or path speaks of nothing but showing pages.
fn is_harmless(part: &str) -> bool {
    let all = tokens(part);
    let joined = all.concat();
    !is_random(part)
        && !INSIDE.iter().any(|word| joined.contains(word))
        && !all.iter().chain([&joined]).any(|word| listed(word, &[sites::DOES, sites::FETCHES, sites::LEADS_ON, MORE]) || word == "addtocart")
}

/// What holds for every way, also for one read from the file: that is data like any other.
fn is_sound(way: &Way) -> bool {
    let Way { host, path, name } = way;
    let labels: Vec<&str> = host.split('.').collect();
    let (end, before) = labels.split_last().map_or(("", &[][..]), |(end, before)| (*end, before));
    let is_host = host.len() <= 100
        && host.bytes().all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit() || matches!(sign, b'.' | b'-'))
        && !before.is_empty()
        && before.iter().all(|label| !label.is_empty() && !label.starts_with("xn--") && is_harmless(label))
        && end.len() >= 2
        && end.bytes().all(|sign| sign.is_ascii_lowercase())
        && !AT_HOME.iter().any(|home| host.ends_with(home))
        && !sites::is_anothers_name(site_of(host), host);
    let is_path = path.len() <= 100
        && path.starts_with('/')
        && path.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"/-_.~".contains(&sign))
        && !path.contains("//")
        && path.split('/').all(|part| part.is_empty() || part != "." && part != ".." && is_harmless(part))
        && !path.trim_end_matches('/').rsplit_once('.').is_some_and(|(_, end)| listed(&end.to_lowercase(), &[sites::SAVED]));
    let is_name = (1..=30).contains(&name.len())
        && name.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"-_[]".contains(&sign))
        && is_harmless(name)
        && !tokens(name).iter().any(|word| listed(word, &[NOT_A_SEARCH]) || word.contains("token") || word.contains("session"));
    is_host && is_path && is_name
}

/// The host, the path and the parameters of an address.
pub(crate) type Parts<'a> = (String, String, Vec<(&'a str, &'a str)>);

/// Only of a plain https address. Nothing with a user or a port in it.
pub(crate) fn parts(address: &str) -> Option<Parts<'_>> {
    let rest = address.strip_prefix("https://")?;
    let (host, rest) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    if !host.bytes().all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, b'.' | b'-')) {
        return None;
    }
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let query = query.split('&').filter(|part| !part.is_empty()).map(|part| part.split_once('=').unwrap_or((part, ""))).collect();
    Some((host.to_lowercase(), if path.is_empty() { "/".into() } else { path.into() }, query))
}

fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub(crate) fn said(text: &str) -> Vec<String> {
    let bare = |word: &str| word.trim_matches(|sign: char| !sign.is_alphanumeric()).to_lowercase();
    text.split_whitespace().map(bare).filter(|word| !word.is_empty()).collect()
}

/// Where the typed words stand in the request, one after the other.
pub(crate) fn run(request: &[String], typed: &str) -> Option<usize> {
    let typed = said(typed);
    request.windows(typed.len().max(1)).position(|part| part == typed)
}

/// The way that led to this address, if it is a plain search for words of the user.
pub(crate) fn way(address: &str, typed: &str, request: &str) -> Option<Way> {
    let about = net::things(request, &[]);
    if about.is_empty() || about.len() > net::MOST_WORDS || typed.chars().count() > sites::LONGEST {
        return None;
    }
    run(&said(request), typed)?;
    let (host, path, query) = parts(address)?;
    let is_typed = |value: &str| sites::decoded(value).is_some_and(|value| plain(&value) == plain(typed));
    let mut found = query.iter().filter(|(_, value)| is_typed(value));
    let (name, more) = (found.next()?.0, found.next());
    let acts = query.iter().any(|(other, _)| tokens(other).iter().any(|word| listed(word, &["action do cmd command exec run delete remove"])));
    // "/search/banana-bread" would keep what was searched for.
    let there: Vec<String> = tokens(&path).into_iter().chain(tokens(&host)).collect();
    let repeats = said(typed).iter().any(|word| word.chars().count() >= 3 && there.contains(word));
    let way = Way { host, path, name: name.into() };
    (more.is_none() && !acts && !repeats && is_sound(&way)).then_some(way)
}

/// The word for a kind of thing, if it means something. The first word of a wish says what to do, so one goes before it.
fn thing(word: &str) -> Option<String> {
    net::things(&format!("a {word}"), &[]).pop()
}

/// "A recipe for banana bread": the noun right before what was searched for says what kind of thing was wanted.
pub(crate) fn kind_before(request: &str, typed: &str) -> Option<String> {
    let request = said(request);
    let at = run(&request, typed)?.checked_sub(2)?;
    ["for", "about", "of"].contains(&request[at + 1].as_str()).then(|| thing(&request[at])).flatten()
}

/// The site where this kind of thing was found, if it leaves little doubt. `usable` is in the order of the better way.
pub(crate) fn by_kind<'a>(usable: &'a [Shortcut], kind: &str) -> Option<&'a Shortcut> {
    let of = |one: &Shortcut| one.kinds.iter().find(|(word, _)| word == kind).map_or(0, |(_, many)| *many);
    let on = |host: &str| usable.iter().filter(|one| one.host() == host).map(of).sum::<u32>();
    let all: u32 = usable.iter().map(of).sum();
    let first = usable.iter().filter(|one| of(one) > 0).max_by_key(|one| on(one.host()))?.host();
    let (here, next) = (on(first), usable.iter().filter(|one| one.host() != first).map(|one| on(one.host())).max().unwrap_or(0));
    let share = |many: u32| f64::from(many) / f64::from(all);
    let is_sure = here >= OFTEN && share(here) >= net::SURE && share(here) - share(next) >= net::AHEAD;
    usable.iter().find(|one| one.host() == first && of(one) > 0).filter(|_| is_sure)
}

fn write(one: &Shortcut) -> Json {
    let object = |members: Vec<(&str, Json)>| Json::Object(members.into_iter().map(|(name, value)| (name.to_string(), value)).collect());
    object(vec![
        ("host", Json::text(&one.way.host)),
        ("path", Json::text(&one.way.path)),
        ("parameter", Json::text(&one.way.name)),
        ("kinds", Json::Object(one.kinds.iter().map(|(word, many)| (word.clone(), Json::Int((*many).into()))).collect())),
        ("good", Json::Int(one.good.into())),
        ("bad", Json::Int(one.bad.into())),
        ("millis", Json::Int(i64::try_from(one.millis).unwrap_or(0))),
        ("last", Json::Int(one.last)),
        ("out", Json::Bool(one.is_out)),
    ])
}

/// What stands in the file is data like any other.
fn read(json: &Json) -> Option<Shortcut> {
    let text = |name: &str| json.get(name).and_then(Json::as_str).map(String::from);
    let number = |name: &str| json.get(name).and_then(Json::as_int).filter(|number| *number >= 0);
    let count = |name: &str| number(name).and_then(|number| u32::try_from(number).ok());
    let Json::Object(kinds) = json.get("kinds")? else { return None };
    let kind = |(word, many): &(String, Json)| {
        let many = u32::try_from(many.as_int()?).ok()?;
        (thing(word).as_ref() == Some(word) && word.len() <= 40).then(|| (word.clone(), many))
    };
    let way = Way { host: text("host")?, path: text("path")?, name: text("parameter")? };
    is_sound(&way).then_some(())?;
    Some(Shortcut {
        way,
        kinds: kinds.iter().take(MOST_KINDS).map(kind).collect::<Option<_>>()?,
        good: count("good")?,
        bad: count("bad")?,
        millis: u64::try_from(number("millis")?).ok()?,
        last: json.get("last").and_then(Json::as_int)?,
        is_out: json.get("out")?.as_bool()?,
    })
}

/// The marks of a window that keeps nothing. Where a browser shows none of them, it cannot be told.
pub(crate) fn is_secretive(tree: &Tree) -> bool {
    let says = |text: &str| {
        let text = text.to_lowercase();
        ["incognito", "inprivate", "private browsing", "(private)"].iter().any(|mark| text.contains(mark))
    };
    tree.has_vault
        || tree.window.as_ref().is_some_and(|window| says(&window.title))
        || tree.elements.iter().any(|element| element.role == Role::SecureField || !element.in_page && element.role == Role::Button && says(&element.label))
}

/// Words that were typed into the search field of a page, and the page that came up then.
pub(crate) struct Searched {
    typed: String,
    from: String,
    since: Instant,
    came: Option<(String, Duration)>,
}

impl Searched {
    /// Only a search field: what is typed into a form for a comment or an order is none of this.
    pub(crate) fn begin(scene: &Scene, field: &Element, typed: &str) -> Option<Self> {
        let is_search = field.in_page && (field.is_search || field.label.to_lowercase().contains("search"));
        let is_there = is_search && Group::of(&scene.tree.app.id.0) == Some(Group::Browser) && !is_secretive(&scene.tree);
        let typed = typed.trim().to_string();
        (is_there && !typed.is_empty()).then(|| Self { typed, from: scene.page_in_front().into(), since: Instant::now(), came: None })
    }

    pub(crate) fn is_on_its_way(&self) -> bool {
        self.came.is_none()
    }

    /// A new look at the window. False: nothing is to be learned from this.
    pub(crate) fn see(&mut self, scene: &Scene) -> bool {
        if self.came.is_some() {
            return true;
        }
        if is_secretive(&scene.tree) {
            return false;
        }
        let page = scene.page_in_front();
        if page.is_empty() || page == self.from || scene.is_loading() || scene.is_cut_off() {
            return true;
        }
        // A frame of somebody else, or an error.
        let host = parts(page).map(|(host, ..)| host);
        let bar = scene.whereabouts().1.to_lowercase();
        let is_in_bar = |host: &String| bar.is_empty() || bar.contains(host.strip_prefix("www.").unwrap_or(host));
        if !sites::is_same_host(page, &self.from) || !host.as_ref().is_some_and(is_in_bar) || scene.is_no_page() {
            return false;
        }
        self.came = Some((page.into(), self.since.elapsed()));
        true
    }

    /// The way that was found, how long the results took, and what was typed.
    pub(crate) fn way(self, request: &str) -> Option<(Way, u64, String)> {
        let (address, took) = self.came?;
        let way = way(&address, &self.typed, request)?;
        Some((way, u64::try_from(took.as_millis()).unwrap_or(u64::MAX), self.typed))
    }
}

/// All copies are the same list, so that what is deleted in the window stays deleted.
#[derive(Clone)]
pub struct Shortcuts {
    file: Arc<PathBuf>,
    all: Arc<Mutex<Vec<Shortcut>>>,
    /// Not used again for as long as the program runs, where nothing may be written about why.
    left: Arc<Mutex<Vec<Way>>>,
}

impl Shortcuts {
    /// A file that is damaged, or that somebody else could have written, counts as empty.
    pub fn open(file: &Path) -> Self {
        let json = habits::read_private(file).filter(|json| json.get("version").and_then(Json::as_int) == Some(VERSION));
        let all = json.as_ref().and_then(|json| json.get("shortcuts")?.as_list()).unwrap_or_default().iter().filter_map(read).take(MOST).collect();
        Self { file: Arc::new(file.into()), all: Arc::new(Mutex::new(all)), left: Arc::default() }
    }

    fn all(&self) -> MutexGuard<'_, Vec<Shortcut>> {
        self.all.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn left(&self) -> MutexGuard<'_, Vec<Way>> {
        self.left.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn save(&self, all: &[Shortcut]) -> std::io::Result<()> {
        habits::write_private(&self.file, &format!("\"version\":{VERSION},\"shortcuts\""), all.iter().map(write))
    }

    /// The last used first.
    pub fn list(&self) -> Vec<Shortcut> {
        let mut all = self.all().clone();
        all.sort_by_key(|one| -one.last);
        all
    }

    /// Those that may be used: the one with the better record first, then the faster one.
    pub(crate) fn usable(&self) -> Vec<Shortcut> {
        let mut all: Vec<_> = self.all().iter().filter(|one| !one.is_out && !self.left().contains(&one.way)).cloned().collect();
        let times = |one: &Shortcut| u64::from(one.good) + u64::from(one.bad);
        all.sort_by(|one, two| (u64::from(two.good) * times(one)).cmp(&(u64::from(one.good) * times(two))).then(one.millis.cmp(&two.millis)));
        all
    }

    pub fn forget(&self, one: &Shortcut) -> std::io::Result<()> {
        let mut all = self.all();
        all.retain(|other| other.way != one.way);
        self.save(&all)
    }

    pub fn clear(&self) -> std::io::Result<()> {
        let mut all = self.all();
        all.clear();
        self.save(&all)
    }

    /// The results were there, after `millis`.
    pub(crate) fn worked(&self, way: &Way, kind: Option<&str>, millis: u64, now: i64) {
        let mut all = self.all();
        let at = all.iter().position(|one| one.way == *way).unwrap_or_else(|| {
            all.push(Shortcut { way: way.clone(), kinds: vec![], good: 0, bad: 0, millis: 0, last: now, is_out: false });
            all.len() - 1
        });
        let one = &mut all[at];
        let times = u64::from(one.good);
        one.millis = one.millis.saturating_mul(times).saturating_add(millis) / (times + 1);
        (one.good, one.last, one.is_out) = (one.good.saturating_add(1), now, false);
        self.left().retain(|other| other != way);
        let has_room = one.kinds.len() < MOST_KINDS;
        if let Some(kind) = kind {
            match one.kinds.iter_mut().find(|(word, _)| word == kind) {
                Some((_, many)) => *many = many.saturating_add(1),
                None if has_room => one.kinds.push((kind.into(), 1)),
                None => {}
            }
        }
        all.sort_by_key(|one| -one.last);
        all.truncate(MOST);
        let _ = self.save(&all); // a file that cannot be written stops nothing
    }

    /// The page did not come, showed an error, or the user said that it was wrong.
    pub(crate) fn failed(&self, way: &Way, now: i64) {
        let mut all = self.all();
        let Some(one) = all.iter_mut().find(|one| one.way == *way) else { return };
        (one.bad, one.last, one.is_out) = (one.bad.saturating_add(1), now, true);
        one.kinds.clear();
        let _ = self.save(&all);
    }

    /// The same where nothing may be counted: it is only not used again.
    pub(crate) fn leave(&self, way: &Way) {
        self.left().push(way.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WISH: &str = "find me a recipe for banana bread on allrecipes";

    #[test]
    fn a_search_on_a_page_is_a_way_to_search_the_site() {
        for (address, path, name) in [
            ("https://www.allrecipes.com/search?q=banana+bread", "/search", "q"),
            ("https://www.allrecipes.com/search?offset=24&q=Banana%20Bread&utm=x#top", "/search", "q"),
            ("https://www.allrecipes.com/?s=banana+bread", "/", "s"),
        ] {
            let found = way(address, "banana bread", WISH).unwrap_or_else(|| panic!("{address}"));
            assert_eq!((found.host.as_str(), found.path.as_str(), found.name.as_str()), ("www.allrecipes.com", path, name));
        }
        let found = way("https://www.allrecipes.com/search?q=banana+bread", "banana bread", WISH).unwrap();
        assert_eq!(found.address("apple pie & co"), "https://www.allrecipes.com/search?q=apple+pie+%26+co");
    }

    #[test]
    fn nothing_but_a_plain_search_is_learned() {
        for address in [
            "http://www.allrecipes.com/search?q=banana+bread",
            "https://me@www.example.com/search?q=banana+bread",
            "https://www.allrecipes.com:8443/search?q=banana+bread",
            "https://www.allrecipes.com/login?q=banana+bread",
            "https://www.allrecipes.com/my-account/search?q=banana+bread",
            "https://www.allrecipes.com/Checkout?q=banana+bread",
            "https://www.allrecipes.com/cart/search?q=banana+bread",
            "https://www.allrecipes.com/addToCart?q=banana+bread",
            "https://www.allrecipes.com/send?q=banana+bread",
            "https://www.allrecipes.com/delete?q=banana+bread",
            "https://accounts.allrecipes.com/search?q=banana+bread",
            "https://www.allrecipes.com/u/48213977/search?q=banana+bread",
            "https://www.allrecipes.com/s/9f8a7b6c5d4e3f2a/search?q=banana+bread",
            "https://www.allrecipes.com/search?token=banana+bread",
            "https://www.allrecipes.com/search?sessionid=banana+bread",
            "https://www.allrecipes.com/search?returnUrl=banana+bread",
            "https://www.allrecipes.com/search?next=banana+bread",
            "https://www.allrecipes.com/search?action=banana+bread",
            "https://www.allrecipes.com/search?q=banana+bread&action=buy",
            "https://www.allrecipes.com/search?q=banana+bread&also=banana+bread",
            "https://www.allrecipes.com/search?q=banana+bread+extra",
            "https://www.allrecipes.com/search?q=banana",
            "https://www.allrecipes.com/search#q=banana+bread",
            "https://www.allrecipes.com/search/banana-bread?q=banana+bread",
            "https://192.168.1.5/search?q=banana+bread",
            "https://printer.local/search?q=banana+bread",
            "https://wiki.internal/search?q=banana+bread",
            "https://localhost/search?q=banana+bread",
            "https://xn--allrecips-x1a.com/search?q=banana+bread",
            "https://youtube.co/search?q=banana+bread",
            "https://www.allrecipes.com/search?q=%2562anana+bread",
            "https://www.allrecipes.com\\@evil.com/search?q=banana+bread",
        ] {
            assert_eq!(way(address, "banana bread", WISH), None, "{address}");
        }
        let good = "https://www.allrecipes.com/search?q=";
        for (typed, wish) in [
            ("bread banana", WISH),
            ("apple pie", WISH),
            ("ada@example.com", "find ada@example.com on allrecipes"),
            ("banana bread", "find a recipe for banana bread on allrecipes and mail it to ada@example.com"),
            ("banana bread", "find a recipe for banana bread and the summer garden party with Ada and Ben on Sunday"),
        ] {
            assert_eq!(way(&format!("{good}{}", typed.replace(' ', "+")), typed, wish), None, "{wish}");
        }
    }

    #[test]
    fn the_kind_of_thing_stands_before_what_is_searched_for() {
        assert_eq!(kind_before(WISH, "banana bread"), Some("recipe".into()));
        assert_eq!(kind_before("search for videos about rockets", "rockets"), Some("video".into()));
        assert_eq!(kind_before("find a gift for Anna on allrecipes", "gift"), None);
        assert_eq!(kind_before("find banana bread on allrecipes", "banana bread"), None);
        assert_eq!(kind_before("show me more of that", "that"), None);
    }

    fn store(name: &str) -> (Shortcuts, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("helios-shortcuts-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&folder);
        (Shortcuts::open(&folder.join("shortcuts.json")), folder)
    }
    fn to(host: &str) -> Way {
        Way { host: host.into(), path: "/search".into(), name: "q".into() }
    }

    #[test]
    fn the_searched_words_are_not_kept_and_the_rest_is() {
        let (all, folder) = store("kept");
        let found = way("https://www.allrecipes.com/search?q=banana+bread", "banana bread", WISH).unwrap();
        all.worked(&found, kind_before(WISH, "banana bread").as_deref(), 4000, 1);
        all.worked(&found, Some("recipe"), 2000, 2);
        let text = std::fs::read_to_string(folder.join("shortcuts.json")).unwrap();
        assert!(!text.contains("banana") && !text.contains("bread"), "{text}");
        let again = Shortcuts::open(&folder.join("shortcuts.json")).list();
        assert_eq!(again.len(), 1);
        assert_eq!((again[0].host(), again[0].good, again[0].bad, again[0].millis, again[0].last), ("allrecipes.com", 2, 0, 3000, 2));
        assert_eq!(again[0].kinds, [("recipe".to_string(), 2)]);
        all.forget(&all.list()[0]).unwrap();
        assert_eq!(all.list(), []);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_kind_leads_to_a_site_after_three_times_without_a_bad_end() {
        let (all, folder) = store("kinds");
        let kind = |all: &Shortcuts| by_kind(&all.usable(), "recipe").map(|one| one.host().to_string());
        all.worked(&to("one.com"), Some("recipe"), 100, 1);
        all.worked(&to("one.com"), Some("recipe"), 100, 2);
        assert_eq!(kind(&all), None);
        all.worked(&to("one.com"), Some("recipe"), 100, 3);
        assert_eq!(kind(&all), Some("one.com".into()));
        for at in 4..7 {
            all.worked(&to("two.com"), Some("recipe"), 100, at);
        }
        assert_eq!(kind(&all), None, "neither is clearly ahead");
        all.failed(&to("two.com"), 7);
        assert_eq!(kind(&all), Some("one.com".into()));
        all.failed(&to("one.com"), 8);
        assert_eq!(kind(&all), None);
        all.worked(&to("one.com"), Some("recipe"), 100, 9);
        assert_eq!(kind(&all), None, "the count began anew");
        assert_eq!(all.usable().len(), 1, "the other one is left alone until it has worked by hand");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_better_one_comes_first_and_then_the_faster_one() {
        let (all, folder) = store("fastest");
        all.worked(&to("slow.com"), None, 900, 1);
        all.worked(&to("fast.com"), None, 100, 2);
        all.worked(&to("flaky.com"), None, 10, 3);
        all.failed(&to("flaky.com"), 4);
        all.worked(&to("flaky.com"), None, 10, 5);
        let order: Vec<_> = all.usable().iter().map(|one| one.host().to_string()).collect();
        assert_eq!(order, ["fast.com", "slow.com", "flaky.com"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_or_foreign_file_counts_as_empty_and_the_oldest_go() {
        let (all, folder) = store("foreign");
        for number in 0..=MOST {
            all.worked(&to(&format!("site{number}.com")), None, 1, i64::try_from(number).unwrap());
        }
        assert_eq!(all.list().len(), MOST);
        assert!(all.list().iter().all(|one| one.host() != "site0.com"));
        let file = folder.join("shortcuts.json");
        all.clear().unwrap();
        all.worked(&to("one.com"), None, 1, 1);
        let good = std::fs::read_to_string(&file).unwrap();
        for bad in [good.replace("/search", "/logout"), good.replace("one.com", "localhost"), good.replace("\"q\"", "\"token\""), "{".into()] {
            std::fs::write(&file, &bad).unwrap();
            assert_eq!(Shortcuts::open(&file).list(), [], "{bad}");
        }
        std::fs::write(&file, &good).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(Shortcuts::open(&file).list(), [], "others could write it");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A tenant on a shared host was called like the host itself.
    #[test]
    fn only_the_site_itself_has_the_short_name() {
        let (all, folder) = store("names");
        for (host, name) in [
            ("platformly.com", Some("platformly")),
            ("www.platformly.com", Some("platformly")),
            ("www.bakery.co.uk", Some("bakery")),
            ("someone.platformly.com", None),
            ("www.someone.platformly.com", None),
            ("someone.bakery.co.uk", None),
            ("someone.hostily.app", None),
            ("someone.nice.pages", None),
            ("someone.nice.uk", None),
        ] {
            all.clear().unwrap();
            all.worked(&to(host), None, 1, 1);
            assert_eq!(all.list()[0].site(), name, "{host}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
