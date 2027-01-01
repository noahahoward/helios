//! Joins the server for other agents (`helios-mcp`) to what works on the screen for them (`helios_agent::guests`). Neither knows
//! the other.
use helios_actions::Combo;
use helios_agent::{
    NewTask, Phase, Runner,
    guests::{Guests, Out},
};
use helios_core::{ErrorCode, Json, Problem, Settings, StopSignal, StopToken, paths, settings::Keys};
use helios_mcp::{Allow, Content, Limits, Server, Serves, Stop, Tool, Who};
use helios_ui::{OtherAgents, keys};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};

/// So long a task of Helios waits for a call of another program to end. A call ends soon after it is told to.
const GIVES_WAY_IN: Duration = Duration::from_secs(10);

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
        let is_in = self.0.get().is_some_and(|guests| guests.admit(who.connection, &who.program.shown(), name, stop.parts()));
        if is_in { Allow::Yes } else { Allow::No }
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
pub struct Switch(pub Arc<Server>);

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
    use helios_test::{FakeInput, FakePermissions, FakeScreen, control};
    use std::sync::{
        Mutex,
        atomic::{AtomicU32, Ordering::SeqCst},
    };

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
    fn the_shortcuts_of_helios_are_known_among_the_keys_a_program_presses() {
        let combo = |words: &str| Combo::parse(words).unwrap();
        let [summon, pause, stop] = [&keys::SUMMON, &keys::PAUSE, &keys::STOP].map(|key| (key.fallback)());
        assert!(is_same(stop, &combo("esc")) && is_same(summon, &combo("ctrl+space")) && is_same(pause, &combo("ctrl+alt+p")));
        for free in ["return", "cmd+f", "ctrl+tab", "cmd+space", "p"] {
            assert!([summon, pause, stop].into_iter().all(|ours| !is_same(ours, &combo(free))), "{free}");
        }
    }
}
