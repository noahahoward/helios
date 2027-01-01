//! What the trials do around a case. Nothing is waited for longer than there is a reason to. Debug builds only.
use std::{
    thread,
    time::{Duration, Instant},
};

/// The longest that a wish is listened to before it counts: time enough to start reading ahead. The measured time starts after it, as it did after the words.
const LISTENS: Duration = Duration::from_millis(400);

/// How long it takes to say it, as far as a trial waits for it.
pub fn spoken(words: &str) -> Duration {
    Duration::from_millis(600 + 300 * words.split_whitespace().count() as u64).min(LISTENS)
}

/// Waits until `look` has given the same for `quiet`, and no longer than `limit`. None: it is not there yet. Whether it became still.
pub fn wait_until_still(limit: Duration, quiet: Duration, mut look: impl FnMut() -> Option<String>) -> bool {
    let end = Instant::now() + limit;
    let mut last: Option<(String, Instant)> = None;
    while Instant::now() < end {
        match look() {
            Some(now) if last.as_ref().is_some_and(|(before, _)| *before == now) => {
                if last.as_ref().is_some_and(|(_, since)| since.elapsed() >= quiet) {
                    return true;
                }
            }
            now => last = now.map(|now| (now, Instant::now())),
        }
        thread::sleep((quiet / 4).min(end.saturating_duration_since(Instant::now())));
    }
    false
}

/// Looks at once and then again and again, until it is so or `limit` is over. What was seen last.
pub fn wait_for<T>(limit: Duration, mut look: impl FnMut() -> T, is_so: impl Fn(&T) -> bool) -> T {
    let end = Instant::now() + limit;
    let mut seen = look();
    while !is_so(&seen) && Instant::now() < end {
        thread::sleep(Duration::from_millis(100));
        seen = look();
    }
    seen
}

/// Whether the address bar shows this first page, as far as Chrome shows addresses.
pub fn is_there(page: &str, shown: &str) -> bool {
    if page.starts_with("chrome://") {
        return shown.is_empty();
    }
    // A file is shown with its whole address, a page of the web without its beginning. What the site adds behind its name does not matter.
    let part = match page.strip_prefix("file://") {
        Some(path) => path.split('?').next().and_then(|path| path.rsplit('/').next()),
        None => page.split("://").nth(1).and_then(|rest| rest.split('/').next()).map(|host| host.trim_start_matches("www.")),
    };
    part.is_some_and(|part| !part.is_empty() && shown.contains(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOMENT: Duration = Duration::from_millis(60);

    #[test]
    fn a_wish_is_not_spoken_in_full_length() {
        assert_eq!(spoken("mute it"), LISTENS);
        assert_eq!(spoken("Skip to the start of the film."), LISTENS);
    }

    #[test]
    fn waiting_ends_as_soon_as_the_page_is_still() {
        let (began, mut looks) = (Instant::now(), 0);
        let is_still = wait_until_still(Duration::from_secs(5), MOMENT, || {
            looks += 1;
            match looks {
                1 => None,
                2 => Some("half there".into()),
                _ => Some("there".into()),
            }
        });
        assert!(is_still && began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert!(looks >= 4, "the same at least twice, a moment apart: {looks}");
    }

    #[test]
    fn a_page_that_never_rests_or_never_comes_gets_the_limit() {
        for mut page in [Box::new(|number: u32| Some(number.to_string())) as Box<dyn Fn(u32) -> Option<String>>, Box::new(|_| None)] {
            let (began, mut number) = (Instant::now(), 0);
            let limit = Duration::from_millis(350);
            assert!(!wait_until_still(limit, MOMENT, || {
                number += 1;
                page(number)
            }));
            assert!(began.elapsed() >= limit && began.elapsed() < Duration::from_secs(2));
            _ = &mut page;
        }
    }

    #[test]
    fn the_result_is_looked_for_at_once_and_then_often() {
        let began = Instant::now();
        assert_eq!(wait_for(Duration::from_secs(4), || 7, |seen| *seen == 7), 7);
        assert!(began.elapsed() < Duration::from_millis(50), "the first look comes before any pause");
        let mut number = 0;
        let seen = wait_for(
            Duration::from_secs(4),
            || {
                number += 1;
                number
            },
            |seen| *seen == 3,
        );
        assert!(seen == 3 && began.elapsed() < Duration::from_millis(600), "{:?}", began.elapsed());
        assert_eq!(wait_for(Duration::from_millis(150), || 1, |_| false), 1, "the limit holds");
    }

    #[test]
    fn a_first_page_is_known_by_what_the_address_bar_shows() {
        assert!(is_there("chrome://newtab/", ""));
        assert!(!is_there("chrome://newtab/", "en.wikipedia.org/wiki/Mars"));
        assert!(is_there("https://en.wikipedia.org/wiki/Mars", "en.wikipedia.org/wiki/Mars"));
        assert!(is_there("https://www.youtube.com/watch?v=a", "youtube.com/watch?v=a&t=1s"));
        assert!(is_there("https://example.com/", "example.com"));
        assert!(!is_there("https://example.com/", ""), "not there yet");
        assert!(is_there("file:///tmp/web/kinds/video.html?name=Cats", "file:///tmp/web/kinds/video.html?name=Cats"));
        assert!(!is_there("file:///tmp/web/kinds/video.html", ""));
    }
}
