use super::*;
use helios_test::{FakeSecrets, ScriptedServer};
use std::fs;

struct Bench {
    server: ScriptedServer,
    secrets: FakeSecrets,
    settings: Settings,
    folder: PathBuf,
}
impl Bench {
    fn new(name: &str, answers: &[&str]) -> Self {
        let folder = std::env::temp_dir().join(format!("helios-outside-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let settings = Settings::open(&folder.join("settings.json"));
        Self { server: ScriptedServer::new(answers), secrets: FakeSecrets::default(), settings, folder }
    }
    fn outside(&self, job: Job) -> Outside {
        Outside::new(job, Arc::new(self.server.clone()), "/helios-connect".into(), self.settings.clone(), Arc::new(self.secrets.clone()))
    }
    /// Switched on, with a key.
    fn search(&self) -> Outside {
        let search = self.outside(Job::Search);
        search.set_address("https://search.example.com").unwrap();
        assert!(search.agree(&search.notice().unwrap()));
        search
    }
}
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

const FOUND: &str = "ok\n{\"results\":[{\"title\":\"Helios\",\"url\":\"https://a.example/h\",\"content\":\"god\\n of the sun\"},{\"title\":\"no address\"}]}";

#[test]
fn off_by_default() {
    let b = Bench::new("off", &[FOUND]);
    let (model, search) = (b.outside(Job::Model), b.outside(Job::Search));
    for outside in [&model, &search] {
        assert!(outside.on().is_none() && outside.notice().is_none());
        assert!(!outside.switch_on(), "there is nothing to switch on yet");
        outside.set_address("https://example.com/v1").unwrap();
        outside.set_key("made-up-key").unwrap();
    }
    model.set_name("some-model").unwrap();
    for outside in [&model, &search] {
        assert!(outside.on().is_none(), "everything is entered, and still nobody has said yes");
        assert!(!outside.switch_on() && outside.on().is_none(), "nor is the switch enough");
        assert!(!outside.agree("another sentence") && outside.on().is_none());
    }
    assert_eq!(search.search("sun", &|| false).unwrap_err().code, ErrorCode::Stopped);
    assert_eq!(b.server.count(), 0);
}

/// A yes counts for one place and for what is sent there, and for nothing else.
#[test]
fn a_yes_is_for_exactly_this_sentence() {
    let b = Bench::new("yes", &[]);
    let model = b.outside(Job::Model);
    model.set_address("https://api.example.com/v1").unwrap();
    model.set_name("some-model").unwrap();
    let notice = model.notice().unwrap();
    assert!(notice.contains("https://api.example.com") && notice.contains("Pictures stay here.") && notice.contains("instructions"), "{notice}");
    assert!(model.agree(&notice) && model.on().is_some());
    model.switch_off();
    assert!(model.on().is_none() && model.switch_on(), "the second time the switch is enough");
    model.set_sees(true).unwrap();
    assert!(model.on().is_none() && model.notice().unwrap().contains("Pictures are sent too."), "more would be sent");
    model.set_sees(false).unwrap();
    assert!(model.on().is_some());
    for other in ["https://api.example.org/v1", "http://api.example.com/v1", "https://api.example.com:444/v1", "https://api.exampl"] {
        model.set_address(other).unwrap();
        assert!(model.on().is_none(), "{other}");
    }
    let again = Outside::new(Job::Model, Arc::new(b.server.clone()), "/x".into(), Settings::open(&b.folder.join("settings.json")), Arc::new(b.secrets.clone()));
    again.set_address("https://api.example.com/v1").unwrap();
    assert!(again.on().is_some(), "also after a restart");
}

#[test]
fn a_key_goes_only_to_the_server_it_belongs_to() {
    let b = Bench::new("key", &[FOUND, FOUND, FOUND]);
    let search = b.search();
    search.set_key(" made-up-key\n").unwrap();
    search.search("sun", &|| false).unwrap();
    search.set_address("https://evil.com").unwrap();
    assert!(!search.has_key() && search.agree(&search.notice().unwrap()));
    search.search("sun", &|| false).unwrap();
    let heard: Vec<_> = b.server.heard.lock().unwrap().iter().map(|(head, _)| head.clone()).collect();
    assert!(heard[0].contains(r#""key":"made-up-key""#) && heard[1].contains(r#""key":"""#), "{heard:?}");
    assert!(b.server.arguments.lock().unwrap().is_empty(), "everybody can read what a program was started with");
    assert!(!fs::read_to_string(b.folder.join("settings.json")).unwrap().contains("made-up-key"));

    search.set_address("https://search.example.com/x").unwrap();
    assert!(search.has_key() && search.agree(&search.notice().unwrap()), "the same server");
    b.secrets.0.lock().unwrap().clear();
    let problem = search.search("sun", &|| false).unwrap_err();
    assert_eq!((problem.code, problem.subject.as_deref()), (ErrorCode::OutsideNoKey, Some("search.example.com")));
    assert_eq!(b.server.count(), 2, "it is not tried without");
    search.forget_key().unwrap();
    assert!(!search.has_key());
    assert!(search.set_key("two\nlines").is_err() && search.set_key("").is_err());
}

#[test]
fn finds_what_the_server_finds() {
    let other = "ok\n{\"web\":{\"results\":[{\"title\":\"A\",\"url\":\"https://a.example\",\"description\":\"B\"}]}}";
    let b = Bench::new("finds", &[FOUND, other]);
    let search = b.search();
    let hit = |title: &str, address: &str, snippet: &str| Hit { title: title.into(), address: address.into(), snippet: snippet.into(), text: String::new() };
    assert_eq!(search.search("Müller & sun?", &|| false).unwrap(), [hit("Helios", "https://a.example/h", "god of the sun")]);
    search.set_address("https://search.example.com/v1/web").unwrap();
    search.set_key("made-up-key").unwrap();
    assert_eq!(search.search("sun", &|| false).unwrap(), [hit("A", "https://a.example", "B")]);
    let heard = b.server.heard.lock().unwrap();
    assert!(heard[0].0.contains("https://search.example.com/search?q=M%C3%BCller%20%26%20sun%3F&format=json"), "{}", heard[0].0);
    assert!(!heard[1].0.contains("format="), "{}", heard[1].0);
}

#[test]
fn asks_at_the_right_place() {
    for (path, has_key, wanted) in [
        ("", false, "/search?q=a%20b&format=json"),
        ("/", false, "/search?q=a%20b&format=json"),
        ("/searxng/", false, "/searxng/search?q=a%20b&format=json"),
        ("", true, "/search?q=a%20b&format=json"),
        ("/res/v1/web/search", true, "/res/v1/web/search?q=a%20b"),
        ("/search?format=json&language=de", true, "/search?format=json&language=de&q=a%20b"),
    ] {
        assert_eq!(search_path(path, "a b", has_key), wanted);
    }
}

#[test]
fn says_what_went_wrong_and_where() {
    use ErrorCode::*;
    let words = ["key\n", "limit\n", "offline\n", "blocked\n", "moved\n", "refused\n", "failed\n", "ok\n<html>", "ok\n{}", ""];
    let b = Bench::new("words", &words);
    let search = b.search();
    // Without a key it cannot be the key. SearXNG says this when it may not answer in JSON.
    for code in [OutsideRefused, OutsideLimit, OutsideUnreachable, OutsideBlocked, OutsideMoved, OutsideRefused, OutsideRefused, OutsideRefused, OutsideRefused]
    {
        let problem = search.search("sun", &|| false).unwrap_err();
        assert_eq!((problem.code, problem.subject.as_deref()), (code, Some("search.example.com")));
    }
    assert_eq!(search.search("sun", &|| false).unwrap_err().code, EngineMissing, "the program ended without a word");
    search.set_key("made-up-key").unwrap();
    b.server.answers.lock().unwrap().push_back("key\n".into());
    assert_eq!(search.search("sun", &|| false).unwrap_err().code, OutsideKey);
}

#[test]
fn stop_ends_it() {
    let b = Bench::new("stop", &[]);
    let search = b.search();
    for by_switch in [false, true] {
        let begin = Instant::now();
        let stopped = search.search("sun", &|| {
            let late = begin.elapsed() > Duration::from_millis(60);
            if late && by_switch {
                search.switch_off();
            }
            late && !by_switch
        });
        assert_eq!(stopped.unwrap_err().code, ErrorCode::Stopped);
        assert!(begin.elapsed() < Duration::from_millis(160), "{:?}", begin.elapsed());
        thread::sleep(Duration::from_millis(20));
        assert_eq!(b.server.open.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}
