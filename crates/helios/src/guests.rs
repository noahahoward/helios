//! Joins the server for other agents (`helios-mcp`) to what works on the screen for them (`helios_agent::guests`). Neither knows
//! the other.
use helios_actions::Combo;
use helios_agent::{
    NewTask, Phase, Runner,
    guests::{Admitted, Guests, Out, Remembers},
};
use helios_core::{ErrorCode, Json, Problem, Settings, StopSignal, StopToken, paths, settings::Keys};
use helios_mcp::{Allow, Content, Limits, Server, Serves, Stop, Tool, Who};
use helios_platform::Secrets;
use helios_ui::{OtherAgents, keys};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// So long a task of Helios waits for a call of another program to end. A call ends soon after it is told to.
const GIVES_WAY_IN: Duration = Duration::from_secs(10);

/// The name of the entry in the keychain, under Helios' own service. `uninstall.sh` removes it.
const ALWAYS: &str = "agents.always";

/// The programs that may always use Helios, one on each line: what macOS knows of it, a tab, what is shown. Kept in the
/// keychain and not in the settings, which every program of the user can write: one could let itself in. What cannot be read
/// without a question of macOS counts as nothing. All clones are the same list, read once.
#[derive(Clone)]
pub struct Remembered(Arc<List>);

struct List {
    secrets: Arc<dyn Secrets>,
    read: Mutex<Option<Vec<(String, String)>>>,
}

impl Remembered {
    pub fn new(secrets: Arc<dyn Secrets>) -> Self {
        Self(Arc::new(List { secrets, read: Mutex::default() }))
    }

    fn list(&self) -> MutexGuard<'_, Option<Vec<(String, String)>>> {
        self.0.read.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn all(&self) -> Vec<(String, String)> {
        let mut list = self.list();
        if list.is_none() {
            // A keychain that is locked now may be open later, so a failure is not remembered.
            let Ok(saved) = self.0.secrets.load_quietly(ALWAYS) else { return vec![] };
            let lines = saved.unwrap_or_default();
            let lines = lines.lines().filter_map(|line| line.split_once('\t')).filter(|(program, _)| program.starts_with("signed "));
            *list = Some(lines.map(|(program, shown)| (program.into(), shown.into())).collect());
        }
        list.clone().unwrap_or_default()
    }

    fn save(&self, all: Vec<(String, String)>) {
        let lines: Vec<_> = all.iter().map(|(program, shown)| format!("{program}\t{shown}")).collect();
        let lines = lines.join("\n");
        // An entry that somebody else has put there cannot be changed quietly. It goes, and Helios' own takes its place.
        let saved = self.0.secrets.save_quietly(ALWAYS, &lines).or_else(|_| {
            self.0.secrets.delete(ALWAYS)?;
            self.0.secrets.save_quietly(ALWAYS, &lines)
        });
        if saved.is_err() {
            helios_core::log::event("agents_list_not_saved", &[]);
        }
        *self.list() = Some(all);
    }

    pub fn shown(&self) -> Vec<String> {
        self.all().into_iter().map(|(_, shown)| shown).collect()
    }

    /// Takes back the one at this place of `shown`, and says which it was.
    pub fn forget(&self, place: usize) -> Option<String> {
        let mut all = self.all();
        if place >= all.len() {
            return None;
        }
        let (program, _) = all.remove(place);
        self.save(all);
        Some(program)
    }
}

impl Remembers for Remembered {
    fn holds(&self, program: &str) -> bool {
        self.all().iter().any(|(one, _)| one == program)
    }

    fn keep(&self, program: &str, shown: &str) {
        let one_line = |text: &str| text.replace(['\t', '\n', '\r'], " ");
        let mut all = self.all();
        all.retain(|(one, _)| one != program);
        all.push((one_line(program), one_line(shown)));
        self.save(all);
    }
}

/// What the server asks for. The seats are made a little after the server, with the screen.
#[derive(Default)]
pub struct Bridge(OnceLock<Arc<Guests>>);

impl Bridge {
    pub fn open(&self, guests: Arc<Guests>) {
        let _ = self.0.set(guests);
    }
}

impl Serves for Bridge {
    fn tools(&self) -> Vec<Tool> {
        helios_mcp::tools()
    }

    fn ask(&self, who: &Who, stop: &Stop) -> Allow {
        let name = who.claims.as_deref().unwrap_or(&who.program.name);
        let Some(guests) = self.0.get() else { return Allow::No };
        let lasting = who.program.lasting();
        match guests.admit(who.connection, &who.program.shown(), name, lasting.as_deref(), stop.parts()) {
            Admitted::No => Allow::No,
            Admitted::Asked => Allow::Yes,
            Admitted::Known => Allow::Known,
        }
    }

    fn call(&self, name: &str, arguments: &Json, who: &Who, stop: &Stop) -> Result<Vec<Content>, String> {
        let guests = self.0.get().ok_or("Helios is not ready yet.")?;
        let told = guests.call(who.connection, name, arguments, stop.parts())?;
        Ok(told
            .into_iter()
            .map(|one| match one {
                Out::Text(text) => Content::Text(text),
                Out::Jpeg(picture) => Content::Jpeg(picture),
            })
            .collect())
    }

    fn gone(&self, connection: u64) {
        if let Some(guests) = self.0.get() {
            guests.gone(connection);
        }
    }
}

/// A server on the socket in this folder, not yet switched on.
pub fn server(serves: Arc<Bridge>, folder: &std::path::Path) -> Arc<Server> {
    Arc::new(Server::new(serves, Box::new(helios_mac::other_end), helios_mcp::socket(folder), Limits::default()))
}

/// Whether these keys are one of the shortcuts of Helios, which another program must not press: with one of them it would stop
/// or pause Helios, or open the bar and write there as the user. Where only the place of a key is known and not its letter,
/// every letter with the same modifiers counts.
pub fn is_ours(settings: &Settings, combo: &Combo) -> bool {
    [&keys::SUMMON, &keys::PAUSE, &keys::STOP].into_iter().any(|key| is_same(settings.get(key), combo))
}

fn is_same(ours: Keys, combo: &Combo) -> bool {
    /// Keys that stand at the same place on every keyboard.
    const FIXED: [(&str, u16); 9] =
        [("space", 49), ("esc", 53), ("return", 36), ("tab", 48), ("delete", 51), ("left", 123), ("right", 124), ("down", 125), ("up", 126)];
    let modifiers = u8::from(combo.cmd) | u8::from(combo.shift) << 1 | u8::from(combo.opt) << 2 | u8::from(combo.ctrl) << 3;
    let place = FIXED.iter().find(|(name, _)| *name == combo.key).map(|(_, code)| *code);
    let is_fixed = FIXED.iter().any(|(_, code)| *code == ours.code);
    modifiers == ours.modifiers && place.map_or(!is_fixed, |place| place == ours.code)
}

/// The user's own request wins over whatever another program does: before a task runs, its call is ended, and none gets in
/// until the task is over.
pub struct GivesWay {
    pub tasks: Arc<dyn Runner>,
    pub server: Arc<Server>,
    pub signal: StopSignal,
}

/// Gives the screen back however the task ends.
struct Taken<'a>(&'a Server);
impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.0.give_screen();
    }
}

impl Runner for GivesWay {
    fn run(&self, task: NewTask, stop: StopToken, report: &dyn Fn(Phase)) {
        let began = Instant::now();
        let _taken = Taken(&self.server);
        while !self.server.take_screen() {
            if self.signal.is_tripped(stop) {
                return report(Phase::Stopped);
            }
            if began.elapsed() > GIVES_WAY_IN {
                return report(Phase::Failed(Problem::new(ErrorCode::Stuck)));
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.tasks.run(task, stop, report);
    }
    fn add(&self, addition: NewTask) -> Option<NewTask> {
        self.tasks.add(addition)
    }
    fn shortcut(&self) {
        self.tasks.shortcut();
    }
    fn forget(&self) {
        self.tasks.forget();
    }
    fn go_on(&self) {
        self.tasks.go_on();
    }
}

/// The switch and the list of the settings.
pub struct Switch(pub Arc<Server>, pub Remembered);

/// This very program, which `--mcp` is said to.
fn own() -> PathBuf {
    std::env::current_exe().and_then(|path| path.canonicalize()).unwrap_or_else(|_| paths::support().join("Helios"))
}

impl OtherAgents for Switch {
    fn switch(&self, on: bool) -> Result<(), String> {
        self.0.switch(on).map_err(|_| {
            helios_core::log::event("agents_socket_failed", &[]);
            "Helios could not open the way in for other agents. Quit it and open it again.".into()
        })
    }
    fn is_blocked(&self) -> bool {
        self.0.is_blocked()
    }
    fn allow_again(&self) {
        self.0.allow_again();
    }
    fn connected(&self) -> Vec<(u64, String)> {
        self.0.connected().into_iter().map(|who| (who.connection, who.program.shown())).collect()
    }
    fn end(&self, connection: u64) {
        self.0.end(connection);
    }
    fn always(&self) -> Vec<String> {
        self.1.shown()
    }
    fn forget(&self, place: usize) {
        let Some(program) = self.1.forget(place) else { return };
        // Taking it back is a no to what it has open, too.
        let open = self.0.connected().into_iter().filter(|who| who.program.lasting().as_deref() == Some(program.as_str()));
        open.for_each(|who| self.0.end(who.connection));
    }
    fn lines(&self) -> (String, String) {
        (helios_mcp::claude_code(&own()), helios_mcp::codex(&own()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_trial::{Client, Report};
    use helios_agent::{Answer, Approvals, act::Hand, guests::Parts};
    use helios_core::{Arbiter, Point, StopReason};
    use helios_fast::Fingers;
    use helios_platform::Role;
    use helios_test::{FakeInput, FakePermissions, FakeScreen, FakeSecrets, control};
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

    /// Helios as it is put together, with a screen that is not real, and a user who lets every program in.
    struct Bench {
        server: Arc<Server>,
        signal: StopSignal,
        folder: PathBuf,
        _stops: helios_core::Subscription,
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = self.server.switch(false);
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    struct Quiet;
    impl helios_agent::guests::Shows for Quiet {
        fn acting(&self, _: u64, _: Option<String>) {}
        fn visited(&self, _: helios_agent::guests::Visit) {}
    }

    impl Bench {
        fn new() -> Self {
            static NUMBER: AtomicU32 = AtomicU32::new(0);
            let folder = std::env::temp_dir().join(format!("hg-{}-{}", std::process::id(), NUMBER.fetch_add(1, SeqCst)));
            std::fs::create_dir_all(&folder).unwrap();
            let screen = FakeScreen::new("com.apple.TextEdit", "TextEdit", vec![control(Role::Button, "Next", 0)]);
            let permissions = FakePermissions::default();
            permissions.set(|granted| granted.all = true);
            let (signal, arbiter) = (StopSignal::default(), Arbiter::default());
            let approvals = Approvals::new(signal.clone());
            let (cards, last) = (approvals.clone(), Mutex::new(0));
            approvals.on_change(move || {
                let Some(card) = cards.card() else { return };
                if std::mem::replace(&mut *last.lock().unwrap(), card.number) == card.number {
                    return;
                }
                let cards = cards.clone();
                thread::spawn(move || {
                    cards.shown(card.number);
                    thread::sleep(helios_core::tunables::ALLOW_WAITS + Duration::from_millis(20));
                    cards.answer(card.number, Answer::Once);
                });
            });
            let hand = Hand {
                cursor: None,
                reader: screen.clone(),
                apps: screen.clone(),
                around: screen,
                fingers: Arc::new(Fingers::new(Arc::new(FakeInput::at(Point { x: 5.0, y: 5.0 })), arbiter.clone())),
                approvals,
                arbiter,
                signal: signal.clone(),
                goes_along: Arc::new(|| true),
                own_pid: 1,
                typed_over: Default::default(),
                signed_in: Default::default(),
                logins: Default::default(),
                allowance: helios_agent::Allowance::new(Arc::new(permissions)),
            };
            let bridge = Arc::new(Bridge::default());
            bridge.open(Guests::new(Parts {
                screen: helios_agent::Screen { hand, takeover: None, eyes: None, finder: None },
                files: None,
                moments: None,
                shows: Arc::new(Quiet),
                remembers: Arc::new(Remembered::new(Arc::new(FakeSecrets::default()))),
                is_ours: Arc::new(|_| false),
            }));
            let callers = Box::new(|_: &std::os::unix::net::UnixStream| Some(helios_mcp::Program::unknown()));
            let server = Arc::new(Server::new(bridge, callers, helios_mcp::socket(&folder), Limits::default()));
            let ends = server.clone();
            let stops = signal.on_trip(move |_| ends.stop());
            Self { server, signal, folder, _stops: stops }
        }

        fn socket(&self) -> PathBuf {
            helios_mcp::socket(&self.folder)
        }

        fn client(&self) -> Client {
            Client::new(self.socket(), Report::default()).unwrap()
        }

        /// A call that goes on for half a minute unless something ends it. Comes back with the client and what it was told.
        fn waits(&self, mut client: Client) -> thread::JoinHandle<(Client, String)> {
            client.call("find_files", r#"{"kind":"pdf"}"#); // past the door
            let waits = thread::spawn(move || {
                let told = client.call("wait_for", r#"{"text":"never there","seconds":30}"#);
                (client, told)
            });
            thread::sleep(Duration::from_millis(300));
            assert!(!waits.is_finished());
            waits
        }
    }

    #[test]
    fn off_means_no_socket_and_switching_off_ends_the_connection() {
        let bench = Bench::new();
        assert!(!bench.socket().exists());
        bench.server.switch(true).unwrap();
        let waits = bench.waits(bench.client());
        bench.server.switch(false).unwrap();
        assert!(!bench.socket().exists());
        let (mut client, told) = waits.join().unwrap();
        assert_eq!(told, helios_mcp::AWAY);
        assert_eq!(client.call("look", "{}"), helios_mcp::AWAY);
    }

    #[test]
    fn a_stop_of_helios_ends_a_running_call_and_holds_until_the_user_allows_again() {
        let bench = Bench::new();
        bench.server.switch(true).unwrap();
        let waits = bench.waits(bench.client());
        let _ = bench.signal.token();
        bench.signal.trip(StopReason::Hotkey);
        let (mut client, told) = waits.join().unwrap();
        assert_eq!(told, helios_mcp::Refusal::Stopped.sentence());
        assert_eq!(client.call("look", "{}"), helios_mcp::Refusal::Stopped.sentence());
        bench.server.allow_again();
        assert!(client.call("look", "{}").contains("\"Next\""));
    }

    /// Records what the screen was like while the user's task ran.
    struct Task(Mutex<Option<Client>>, Mutex<String>);
    impl Runner for Task {
        fn run(&self, _: NewTask, _: StopToken, _: &dyn Fn(Phase)) {
            if let Some(client) = self.0.lock().unwrap().as_mut() {
                *self.1.lock().unwrap() = client.call("look", "{}");
            }
        }
        fn add(&self, addition: NewTask) -> Option<NewTask> {
            Some(addition)
        }
    }

    #[test]
    fn the_users_own_task_ends_the_outside_call_and_has_the_screen_to_itself() {
        let bench = Bench::new();
        bench.server.switch(true).unwrap();
        // Let in first: the question for a second program waits until the first one's call is over.
        let mut other = bench.client();
        other.call("find_files", r#"{"kind":"pdf"}"#);
        let waits = bench.waits(bench.client());
        let task = Arc::new(Task(Mutex::new(Some(other)), Mutex::default()));
        let gives_way = GivesWay { tasks: task.clone(), server: bench.server.clone(), signal: bench.signal.clone() };
        gives_way.run(NewTask::new("make it bold"), bench.signal.token(), &|phase| panic!("{phase:?}"));
        let (mut client, told) = waits.join().unwrap();
        assert_eq!(told, "The user ended this call.");
        assert_eq!(*task.1.lock().unwrap(), helios_mcp::Refusal::Busy.sentence());
        assert!(client.call("look", "{}").contains("\"Next\""), "afterwards it may go on");
    }

    #[test]
    fn a_program_of_always_is_kept_over_a_restart_and_can_be_taken_back() {
        let keychain = FakeSecrets::default();
        let first = Remembered::new(Arc::new(keychain.clone()));
        first.keep("signed T:one", "signed T:one; says it is \"one\"");
        first.keep("signed T:two", "a line\twith a tab\nand a break");
        let later = Remembered::new(Arc::new(keychain.clone()));
        assert!(later.holds("signed T:one") && later.holds("signed T:two") && !later.holds("signed T:o") && !later.holds("one"));
        assert_eq!(later.shown(), ["signed T:one; says it is \"one\"", "a line with a tab and a break"]);
        assert_eq!(later.forget(0).as_deref(), Some("signed T:one"));
        assert!(!later.holds("signed T:one") && later.holds("signed T:two") && later.forget(5).is_none());
        assert!(!Remembered::new(Arc::new(keychain)).holds("signed T:one"), "also after the next start");
    }

    /// A keychain that would have to ask the user first.
    struct Asks;
    impl Secrets for Asks {
        fn save(&self, _: &str, _: &str) -> helios_core::Result<()> {
            Err(Problem::new(ErrorCode::Unsupported))
        }
        fn load(&self, _: &str) -> helios_core::Result<Option<String>> {
            panic!("this one may ask the user")
        }
        fn delete(&self, _: &str) -> helios_core::Result<()> {
            Ok(())
        }
        fn load_quietly(&self, _: &str) -> helios_core::Result<Option<String>> {
            Err(Problem::new(ErrorCode::Unsupported))
        }
        fn save_quietly(&self, name: &str, secret: &str) -> helios_core::Result<()> {
            self.save(name, secret)
        }
    }

    /// Any program of the user can write the settings file, so nothing in it lets anybody in.
    #[test]
    fn what_is_written_into_the_settings_or_cannot_be_read_counts_as_nothing() {
        let folder = std::env::temp_dir().join(format!("hg-forged-{}", std::process::id()));
        let file = folder.join("settings.json");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&file, r#"{"agents.always":"signed T:evil\tevil","agents.outside":true}"#).unwrap();
        assert!(Settings::open(&file).get(&helios_core::settings::OTHER_AGENTS), "the file is read");
        assert!(!Remembered::new(Arc::new(FakeSecrets::default())).holds("signed T:evil"));
        let unreadable = Remembered::new(Arc::new(Asks));
        assert!(!unreadable.holds("signed T:evil") && unreadable.shown().is_empty());
        // Nor does what is no signature that Apple vouches for.
        let keychain = FakeSecrets::default();
        keychain.save(ALWAYS, "code 1234\told\nnonsense\nsigned T:one\tone").unwrap();
        assert_eq!(Remembered::new(Arc::new(keychain)).shown(), ["one"]);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_shortcuts_of_helios_are_known_among_the_keys_a_program_presses() {
        let combo = |words: &str| Combo::parse(words).unwrap();
        let [summon, pause, stop] = [&keys::SUMMON, &keys::PAUSE, &keys::STOP].map(|key| (key.fallback)());
        assert!(is_same(stop, &combo("esc")) && is_same(summon, &combo("ctrl+space")) && is_same(pause, &combo("ctrl+alt+p")));
        for free in ["return", "cmd+f", "ctrl+tab", "cmd+space", "p"] {
            assert!([summon, pause, stop].into_iter().all(|ours| !is_same(ours, &combo(free))), "{free}");
        }
    }
}
