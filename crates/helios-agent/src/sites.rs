//! Well-known sites. "Open YouTube" and "find … on YouTube" lead straight there, and no model has to find its way. Only the user's
//! own words go into the address.
use crate::tools;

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
const LONGEST: usize = 120;

/// What is searched for, and where.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Find {
    pub site: &'static str,
    pub what: String,
    pub address: String,
    /// The list of results is all the user wants. If not, somebody has to choose one or do something else after it.
    pub is_all: bool,
}

/// "Open YouTube, please": the name of the site and its first page, if that is all the user wants.
pub(crate) fn home(request: &str) -> Option<(&'static str, &'static str)> {
    let name = tools::opened(request)?;
    let name = name.strip_suffix(" in a new tab").unwrap_or(&name);
    SITES.iter().find(|site| site.name.to_lowercase() == name || is_home(site, name)).map(|site| (site.name, site.home))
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

/// "Find the funniest video on YouTube and play it". `in_browser`: the user asks from one, so a video without a site is on YouTube.
pub(crate) fn find(request: &str, in_browser: bool) -> Option<Find> {
    let request = tools::bare(request);
    let named = SITES.iter().filter(|site| site.search.is_some()).find_map(|site| {
        let name = site.name.to_lowercase();
        let there = ["open", "go to"].iter().find_map(|verb| request.strip_prefix(&format!("{verb} {name} and ")));
        let inside = request.strip_prefix(&format!("search {name} for "));
        if let Some(rest) = there.filter(|rest| VERBS.iter().any(|(verb, _)| rest.starts_with(verb))).or(inside) {
            let (head, tail) = cut(rest);
            return Some((site, head, tail, inside.is_some()));
        }
        let (head, tail) = request.split_once(&format!(" on {name}"))?;
        // "On YouTube Music" is something else.
        (tail.is_empty() || tail.starts_with([',', '.', ';']) || tail.starts_with(" and ") || tail.starts_with(" then ")).then_some((site, head, tail, false))
    });
    let is_video = |head: &str| words(head).any(|word| matches!(word, "video" | "videos" | "vid" | "vids"));
    let (site, head, tail, has_verb) = named.or_else(|| {
        let (head, tail) = cut(&request);
        (in_browser && is_video(head) && !words(head).any(|word| ELSEWHERE.contains(&word))).then_some((&SITES[0], head, tail, false))
    })?;
    let (head, plays) = match VERBS.iter().find_map(|(verb, plays)| head.strip_prefix(verb).map(|rest| (rest, *plays))) {
        Some(found) => found,
        None if has_verb => (head, false),
        None => return None,
    };
    let one = ["a ", "an ", "the "].iter().find_map(|article| head.strip_prefix(article));
    let what = one.or_else(|| head.strip_prefix("some ")).unwrap_or(head).trim();
    // "The next video" and "that video" are there already, and "a video" says nothing to search for.
    let is_there = words(what).any(|word| THERE.contains(&word));
    let says_nothing = words(what).all(|word| matches!(word, "video" | "videos" | "vid" | "clip" | "song" | "something" | "anything" | "one"));
    if is_there || says_nothing || what.chars().count() > LONGEST {
        return None;
    }
    let wants_one = plays || one.is_some() && words(what).any(|word| matches!(word, "video" | "vid" | "clip"));
    let address = format!("{}{}", site.search?, encoded(what));
    Some(Find { site: site.name, what: what.into(), address, is_all: !wants_one && tail.trim_matches(|sign: char| !sign.is_alphanumeric()).is_empty() })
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

fn encoded(text: &str) -> String {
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

    fn found(request: &str) -> Option<(String, &'static str, bool)> {
        find(request, true).map(|find| (find.what, find.site, find.is_all))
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
            assert_eq!(found(request), Some((what.into(), site, is_all)), "{request}");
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
        assert_eq!(find("find me a funny video of cats", false), None, "not from a browser, and no site was named");
    }

    #[test]
    fn only_the_words_of_the_user_go_into_the_address() {
        let address = |request: &str| find(request, true).unwrap().address;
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
}
