//! Helios' own browser window: an installed browser of the Chromium kind with an empty profile, driven through a pipe that only
//! these two programs have. Nobody is signed in there, and the user's own browser is never touched. The user's other windows
//! are used like a person uses them (`fingers`), never like this.
use crate::{
    Reading,
    steer::Body,
    window::{End, Here, Leave, No, Spot, Which, Window, WindowTarget, say, site},
};
use helios_actions::{Combo, Role, Target};
use helios_core::{ErrorCode, Json, Problem};
use helios_platform::{AppId, Apps, Browsers, Cage, Cages, Child};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, sync_channel},
    thread,
    time::{Duration, Instant},
};

/// Browsers of this kind, the best known first. Tried with Helios: Brave and Chrome.
const CHROMIUM: [&str; 11] = [
    "com.google.Chrome",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "org.chromium.Chromium",
    "com.vivaldi.Vivaldi",
    "com.google.Chrome.beta",
    "com.brave.Browser.beta",
    "com.microsoft.edgemac.Beta",
    "com.google.Chrome.dev",
    "com.brave.Browser.nightly",
    "com.google.Chrome.canary",
];
/// How often a waiting call looks whether it may go on.
const SLICE: Duration = Duration::from_millis(2);
/// A page that has said nothing for this long hangs.
const SILENT: Duration = Duration::from_secs(3);
const STARTS: Duration = Duration::from_secs(20);
/// The longest message taken from the browser.
const LONGEST: u64 = 16 << 20;
const READER: &str = concat!(include_str!("walk.js"), include_str!("page.js"));
const WALK: &str = include_str!("walk.js");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browser {
    pub id: AppId,
    pub program: PathBuf,
}

/// The browser the user normally uses if it is of this kind, else any other that is installed.
pub fn find_browser(apps: &dyn Apps, browsers: &dyn Browsers) -> Result<Browser, Problem> {
    let (usual, installed) = (browsers.usual(), apps.installed());
    let usual = usual.as_ref().map(|id| id.0.as_str()).filter(|id| CHROMIUM.contains(id));
    let wanted = usual.into_iter().chain(CHROMIUM);
    let found = wanted.filter_map(|id| installed.iter().find(|(app, ..)| app.0.eq_ignore_ascii_case(id)));
    found
        .filter_map(|(id, _, app)| Some(Browser { id: id.clone(), program: browsers.program(app)? }))
        .next()
        .ok_or_else(|| Problem::about(ErrorCode::AppNotFound, "Chrome, Brave or another browser of that kind"))
}

/// Where the profile lies while the window is open.
pub fn folder(run: &Path) -> PathBuf {
    run.join("browser")
}

/// Removes what is left if Helios and its guard were both ended by force. Call it when Helios starts.
pub fn remove_leftovers(run: &Path) {
    let _ = std::fs::remove_dir_all(folder(run));
}

fn object(members: Vec<(&str, Json)>) -> Json {
    Json::Object(members.into_iter().map(|(name, value)| (name.into(), value)).collect())
}
fn number(value: f64) -> Json {
    Json::Double(value)
}

/// The pipe: numbered questions, answers in any order, and news in between.
struct Pipe {
    to: Box<dyn Write + Send>,
    from: Receiver<Json>,
    last: i64,
    session: Option<String>,
    questions: Vec<String>,
    /// How long an answer may take.
    silent: Duration,
}

impl Pipe {
    fn new(to: Box<dyn Write + Send>, from: Box<dyn Read + Send>) -> Self {
        let (send, receive) = sync_channel(1000);
        // On a thread of its own, so that a browser that hangs never keeps Helios from noticing a stop.
        thread::spawn(move || {
            let mut from = BufReader::new(from);
            loop {
                let mut message = vec![];
                let read = from.by_ref().take(LONGEST).read_until(0, &mut message);
                if read.is_err() || message.pop() != Some(0) {
                    return; // the browser has gone, or says something endless
                }
                if let Ok(message) = Json::parse(&message)
                    && send.send(message).is_err()
                {
                    return;
                }
            }
        });
        Self { to, from: receive, last: 0, session: None, questions: vec![], silent: STARTS }
    }

    fn send(&mut self, method: &str, with: Json) -> Result<i64, No> {
        self.last += 1;
        let mut members = vec![("id", Json::Int(self.last)), ("method", Json::text(method)), ("params", with)];
        members.extend(self.session.as_ref().map(|session| ("sessionId", Json::text(session))));
        let mut line = object(members).to_string().into_bytes();
        line.push(0);
        self.to.write_all(&line).and_then(|()| self.to.flush()).map_err(|_| End::Gone)?;
        Ok(self.last)
    }

    /// The answer to this question. `check` is asked all the time.
    fn wait(&mut self, id: i64, check: &dyn Fn() -> Result<(), End>) -> Result<Json, No> {
        let end = Instant::now() + self.silent;
        loop {
            match self.from.recv_timeout(SLICE) {
                Ok(message) if message.get("id").and_then(Json::as_int) == Some(id) => {
                    return match message.get("error").and_then(|error| error.get("message")).and_then(Json::as_str) {
                        Some(problem) => say(problem),
                        None => Ok(message.get("result").cloned().unwrap_or(Json::Null)),
                    };
                }
                Ok(message) => self.news(&message)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(End::Gone.into()),
            }
            check()?;
            if Instant::now() > end {
                return Err(End::Broken("the page does not answer".into()).into());
            }
        }
    }

    fn ask(&mut self, method: &str, with: Json, check: &dyn Fn() -> Result<(), End>) -> Result<Json, No> {
        let id = self.send(method, with)?;
        self.wait(id, check)
    }

    fn news(&mut self, message: &Json) -> Result<(), No> {
        let text = |name: &str| message.get("params").and_then(|with| with.get(name)).and_then(Json::as_str);
        match message.get("method").and_then(Json::as_str) {
            // The page waits until somebody answers. The answer is always Cancel: nobody has judged what a yes would do.
            Some("Page.javascriptDialogOpening") => {
                self.questions.push(text("message").unwrap_or_default().chars().take(300).collect());
                self.send("Page.handleJavaScriptDialog", object(vec![("accept", Json::Bool(false))]))?;
            }
            Some("Inspector.targetCrashed" | "Inspector.detached") => return Err(End::Gone.into()),
            Some("Target.detachedFromTarget") if text("sessionId") == self.session.as_deref() => return Err(End::Gone.into()),
            _ => {}
        }
        Ok(())
    }
}

pub struct OwnWindow {
    child: Box<dyn Child>,
    /// So that nobody takes it for the user's browser.
    _own: helios_platform::window::Own,
    pipe: Pipe,
    app: AppId,
    frame: String,
    /// The world of Helios' reader in the present document. None if it has to be made.
    world: Option<i64>,
    documents: u32,
    /// Where its own pointer is. The user's is somewhere else and stays there.
    pointer: (f64, f64),
}

/// How the window looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// In front of the windows of the user, who has asked for it.
    Window { width: u16, height: u16 },
    /// The same, as large as the screen allows, with the menu bar and the Dock still there.
    Large,
    /// Nowhere. For tests.
    Hidden,
}

impl OwnWindow {
    /// Starts the browser with an empty page. Takes about half a second.
    pub fn open(cages: &dyn Cages, browser: &Browser, run: &Path, shown: Shown) -> Result<Self, Problem> {
        let failed = |no: No| Problem::about(ErrorCode::AppDidNotOpen, "Helios' own browser window").because(format!("{no:?}"));
        let words = if shown == Shown::Hidden { vec!["--headless=new".to_string()] } else { vec![] };
        let mut child = cages.start(Cage::Browser, &browser.program, &words, &[], &folder(run))?;
        let (Some(to), Some(from)) = (child.input(), child.output()) else { return Err(failed(End::Gone.into())) };
        let mut window = Self {
            _own: helios_platform::window::Own::new(child.id()),
            child,
            pipe: Pipe::new(to, from),
            app: browser.id.clone(),
            frame: String::new(),
            world: None,
            documents: 0,
            pointer: (0.0, 0.0),
        };
        window.begin(shown).map_err(failed)?;
        Ok(window)
    }

    fn begin(&mut self, shown: Shown) -> Result<(), No> {
        let end = Instant::now() + STARTS;
        let check = || if Instant::now() > end { Err(End::TimeUp) } else { Ok(()) };
        let yes = |name| object(vec![(name, Json::Bool(true))]);
        // Nothing a page sends is ever kept as a file.
        self.pipe.ask("Browser.setDownloadBehavior", object(vec![("behavior", Json::text("deny"))]), &check)?;
        let mut target = vec![("url", Json::text("about:blank"))];
        if shown != Shown::Hidden {
            target.push(("newWindow", Json::Bool(true)));
        }
        if let Shown::Window { width, height } = shown {
            target.extend([("width", Json::Int(width.into())), ("height", Json::Int(height.into()))]);
        }
        let text = |json: Json, name: &str| json.get(name).and_then(Json::as_str).map(String::from).ok_or(No::End(End::Gone));
        self.frame = text(self.pipe.ask("Target.createTarget", object(target), &check)?, "targetId")?;
        if shown == Shown::Large {
            let place = self.pipe.ask("Browser.getWindowForTarget", object(vec![("targetId", Json::text(&self.frame))]), &check)?;
            let window = place.get("windowId").and_then(Json::as_int).ok_or(No::End(End::Gone))?;
            let large = object(vec![("windowState", Json::text("maximized"))]);
            // A smaller window plays just as well.
            match self.pipe.ask("Browser.setWindowBounds", object(vec![("windowId", Json::Int(window)), ("bounds", large)]), &check) {
                Ok(_) | Err(No::Say(_)) => {}
                Err(no) => return Err(no),
            }
        }
        let attach = object(vec![("targetId", Json::text(&self.frame)), ("flatten", Json::Bool(true))]);
        self.pipe.session = Some(text(self.pipe.ask("Target.attachToTarget", attach, &check)?, "sessionId")?);
        self.pipe.ask("Page.enable", object(vec![]), &check)?;
        // The page believes that it has the keyboard, so the user keeps it.
        self.pipe.ask("Emulation.setFocusEmulationEnabled", yes("enabled"), &check)?;
        self.pipe.silent = SILENT;
        Ok(())
    }

    /// Opens a page of the web. Returns as soon as the page has begun, long before it is complete.
    pub fn go(&mut self, address: &str, leave: &Leave) -> Result<(), Problem> {
        if !(address.starts_with("https://") || address.starts_with("http://")) {
            return Err(Problem::new(ErrorCode::BlockedByRule).because("no address of the web"));
        }
        self.navigate(address, leave)
    }

    /// Opens a page that lies on this computer. Only for pages of Helios itself.
    pub fn go_to_file(&mut self, page: &Path, leave: &Leave) -> Result<(), Problem> {
        self.navigate(&Self::site_of_file(page), leave)
    }

    /// Its address, the way the browser writes it.
    pub fn site_of_file(page: &Path) -> String {
        let path: String = page
            .to_string_lossy()
            .bytes()
            .map(|byte| if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") })
            .collect();
        format!("file://{path}")
    }

    fn navigate(&mut self, address: &str, leave: &Leave) -> Result<(), Problem> {
        self.world = None;
        let went = self.pipe.ask("Page.navigate", object(vec![("url", Json::text(address))]), &|| leave.check());
        match went {
            Ok(went) => match went.get("errorText").and_then(Json::as_str) {
                None => Ok(()),
                Some(problem) => Err(Problem::about(ErrorCode::AppDidNotOpen, "The page").because(problem)),
            },
            Err(No::End(End::Stopped | End::Held(_))) => Err(Problem::new(ErrorCode::Stopped)),
            Err(no) => Err(Problem::about(ErrorCode::AppDidNotOpen, "The page").because(format!("{no:?}"))),
        }
    }

    /// Where the first element that this selector finds lies in the page: left, top, width, height. None if there is none.
    pub fn place_of(&mut self, css: &str, leave: &Leave) -> Option<(f64, f64, f64, f64)> {
        let text = format!(
            "(() => {{ const it = document.querySelector({}); if (!it) return null; const at = it.getBoundingClientRect(); return [at.x, at.y, at.width, at.height] }})()",
            Json::text(css)
        );
        if self.world.is_none() {
            self.make_world(leave).ok()?;
        }
        let found = self.evaluate(text, self.world, leave);
        if found.is_err() {
            self.world = None; // the page has become another one
        }
        let found = found.ok()?;
        let number = |at: usize| match found.as_list()?.get(at)? {
            Json::Int(number) => Some(*number as f64),
            Json::Double(number) => Some(*number),
            _ => None,
        };
        Some((number(0)?, number(1)?, number(2)?, number(3)?)).filter(|(_, _, width, height)| *width > 0.0 && *height > 0.0)
    }

    /// This frame has the keyboard from now on, whatever comes up on the page around it. A question about cookies takes it for itself,
    /// and then every key for a game would go there.
    pub fn keep_keyboard_in(&mut self, css: &str, leave: &Leave) -> Result<(), No> {
        if self.world.is_none() {
            self.make_world(leave)?;
        }
        let text = format!(
            "(() => {{ const it = document.querySelector({}); if (!it || window.heliosKeeps) return; \
             const keep = () => {{ if (document.activeElement !== it) it.focus() }}; keep(); window.heliosKeeps = setInterval(keep, 100) }})()",
            Json::text(css)
        );
        self.evaluate(text, self.world, leave).map(|_| ())
    }

    /// The user may want to write into something on that page.
    pub fn let_keyboard_go(&mut self, leave: &Leave) {
        // If the page has gone, so has what kept it.
        let _ = self.evaluate("clearInterval(window.heliosKeeps); window.heliosKeeps = 0".into(), self.world, &leave.for_letting_go());
    }

    /// A click at a place in the page. Only for pages of Helios' own list: nothing asks what lies there.
    pub(crate) fn tap(&mut self, x: f64, y: f64, leave: &Leave) -> Result<(), No> {
        self.pointer = (x, y);
        let spot = Spot { here: Here::default(), id: String::new(), x, y, is_free: true, is_disabled: false };
        self.click(&spot, leave)
    }

    /// From the next page on, a game that wants the pointer for itself believes that it has it. The user's own stays free.
    pub(crate) fn lend_pointer(&mut self, leave: &Leave) -> Result<(), No> {
        self.pipe.ask("Page.addScriptToEvaluateOnNewDocument", object(vec![("source", Json::text(LENDS))]), &|| leave.check()).map(|_| ())
    }

    /// A game that has the pointer gives it back.
    pub(crate) fn let_pointer_go(&mut self, leave: &Leave) -> Result<(), No> {
        let leave = leave.for_letting_go();
        self.evaluate("document.exitPointerLock()".into(), None, &leave).map(|_| ())
    }

    /// What really happened in a game, for tests: nothing Helios does depends on it.
    #[cfg(debug_assertions)]
    pub(crate) fn truth(&mut self, script: &str, leave: &Leave) -> Json {
        self.evaluate(script.into(), None, &leave.for_letting_go()).unwrap_or(Json::Null)
    }

    pub fn process(&self) -> u32 {
        self.child.id()
    }

    fn evaluate(&mut self, expression: String, world: Option<i64>, leave: &Leave) -> Result<Json, No> {
        let mut with = vec![("expression", Json::Text(expression)), ("returnByValue", Json::Bool(true)), ("timeout", Json::Int(2000))];
        with.extend(world.map(|world| ("contextId", Json::Int(world))));
        let answer = self.pipe.ask("Runtime.evaluate", object(with), &|| leave.check())?;
        if let Some(problem) = answer.get("exceptionDetails") {
            let text = problem.get("exception").and_then(|thrown| thrown.get("description")).and_then(Json::as_str).unwrap_or("the page refused");
            return say(text.lines().next().unwrap_or_default().chars().take(300).collect::<String>());
        }
        Ok(answer.get("result").and_then(|result| result.get("value")).cloned().unwrap_or(Json::Null))
    }

    /// One call of Helios' reader. `with` is data and gets there as data.
    fn reader(&mut self, call: &str, with: &Json, leave: &Leave) -> Result<Json, No> {
        for is_last in [false, false, true] {
            let world = match self.world {
                Some(world) => world,
                None => match self.make_world(leave) {
                    // The page changed in that very moment.
                    Err(No::Say(_)) if !is_last => continue,
                    made => made?,
                },
            };
            match self.evaluate(format!("helios.{call}({with})"), Some(world), leave) {
                // The page has become another one, and what was known about the old one with it.
                Err(No::Say(problem)) if !is_last && (problem.contains("context") || problem.contains("navigated")) => self.world = None,
                answer => return answer,
            }
        }
        say("the page keeps changing")
    }

    /// Whether something inside of this control shows what the words of the page do not tell: another document, or an element that
    /// draws itself. The page can keep such an element closed to every script, but not to the browser, so the browser is asked.
    /// What cannot be found out counts as hidden.
    fn hides(&mut self, id: &str, leave: &Leave) -> Result<bool, No> {
        let Some(world) = self.world else { return Ok(true) };
        let with =
            vec![("expression", Json::Text(format!("helios.it({})", Json::text(id)))), ("contextId", Json::Int(world)), ("objectGroup", Json::text("helios"))];
        let found = self.pipe.ask("Runtime.evaluate", object(with), &|| leave.check());
        let thing = match found {
            Ok(found) => found.get("result").and_then(|result| result.get("objectId")).cloned(),
            Err(No::Say(_)) => None,
            Err(end) => return Err(end),
        };
        let Some(thing) = thing else { return Ok(true) };
        let with = vec![("objectId", thing), ("depth", Json::Int(DEEPEST)), ("pierce", Json::Bool(true))];
        let told = match self.pipe.ask("DOM.describeNode", object(with), &|| leave.check()) {
            Ok(told) => told.get("node").is_none_or(is_blind),
            Err(No::Say(_)) => true,
            Err(end) => return Err(end),
        };
        self.pipe.send("Runtime.releaseObjectGroup", object(vec![("objectGroup", Json::text("helios"))]))?;
        Ok(told)
    }

    /// The same for everything a key would press there.
    fn hides_any(&mut self, target: Option<&Json>, leave: &Leave) -> Result<bool, No> {
        let ids = target.and_then(|target| target.get("pressed")).and_then(Json::as_list).unwrap_or_default();
        for id in ids.iter().filter_map(Json::as_str) {
            if self.hides(id, leave)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn make_world(&mut self, leave: &Leave) -> Result<i64, No> {
        let with = object(vec![("frameId", Json::text(&self.frame)), ("worldName", Json::text("helios"))]);
        let made = self.pipe.ask("Page.createIsolatedWorld", with, &|| leave.check())?;
        let Some(world) = made.get("executionContextId").and_then(Json::as_int) else { return Err(End::Gone.into()) };
        self.documents += 1;
        // The number makes the names of controls different in every document, so an old name never means something new.
        self.evaluate(format!("{READER}({})", self.documents), Some(world), leave).map(|_| self.world = Some(world))?;
        Ok(world)
    }

    fn mouse(&mut self, kind: &str, spot: &Spot) -> Result<i64, No> {
        let with = vec![("type", Json::text(kind)), ("x", number(spot.x)), ("y", number(spot.y)), ("button", Json::text("left")), ("clickCount", Json::Int(1))];
        self.pipe.send("Input.dispatchMouseEvent", object(with))
    }
}

/// See `lend_pointer`.
const LENDS: &str = "(() => { let held = null;
    const change = to => { held = to; document.dispatchEvent(new Event('pointerlockchange')); };
    Object.defineProperty(Document.prototype, 'pointerLockElement', { get: () => held, configurable: true });
    Element.prototype.requestPointerLock = function () { setTimeout(change, 0, this); return Promise.resolve(); };
    Document.prototype.exitPointerLock = () => { setTimeout(change, 0, null); }; })()";

impl Body for OwnWindow {
    fn key(&mut self, name: &str, is_down: bool, leave: &Leave) -> Result<(), No> {
        let known = Combo::parse(name).and_then(|keys| key(&keys));
        let Some((name, code, number, text)) = known else { return say(format!("{name} is no key for this window")) };
        let kind = if is_down { "rawKeyDown" } else { "keyUp" };
        let with = vec![
            ("type", Json::text(kind)),
            ("key", Json::text(&name)),
            ("code", Json::text(&code)),
            ("windowsVirtualKeyCode", Json::Int(number)),
            ("text", Json::text(if is_down { &text } else { "" })),
        ];
        let id = self.pipe.send("Input.dispatchKeyEvent", object(with))?;
        self.pipe.wait(id, &|| leave.check()).map(|_| ())
    }

    /// Only how far it went. So there is no edge where the view would stop, and the pointer stays in the middle of the game.
    fn look(&mut self, right: f64, down: f64, leave: &Leave) -> Result<(), No> {
        let moved = format!("{{movementX: {right:.2}, movementY: {down:.2}, clientX: {:.0}, clientY: {:.0}, bubbles: true}}", self.pointer.0, self.pointer.1);
        self.evaluate(format!("void document.pointerLockElement?.dispatchEvent(new MouseEvent('mousemove', {moved}))"), None, leave).map(|_| ())
    }

    fn button(&mut self, is_right: bool, is_down: bool, leave: &Leave) -> Result<(), No> {
        let with = vec![
            ("type", Json::text(if is_down { "mousePressed" } else { "mouseReleased" })),
            ("x", number(self.pointer.0)),
            ("y", number(self.pointer.1)),
            ("button", Json::text(if is_right { "right" } else { "left" })),
            ("clickCount", Json::Int(1)),
        ];
        let id = self.pipe.send("Input.dispatchMouseEvent", object(with))?;
        self.pipe.wait(id, &|| leave.check()).map(|_| ())
    }
}

impl Drop for OwnWindow {
    fn drop(&mut self) {
        self.pipe.to = Box::new(std::io::sink()); // without its pipe the browser ends by itself
        self.child.end(Duration::from_secs(1));
    }
}

fn text(json: &Json, name: &str) -> String {
    json.get(name).and_then(Json::as_str).unwrap_or_default().into()
}
fn is(json: &Json, name: &str) -> bool {
    json.get(name) == Some(&Json::Bool(true))
}

/// So many levels of a control are looked through. One with more is not understood.
const DEEPEST: i64 = 12;

/// In the words of the browser. Its own parts of a field or a video ("user-agent") are no secret of the page.
fn is_blind(node: &Json) -> bool {
    // Without the part before the colon that some pages put there.
    let name = text(node, "nodeName").rsplit(':').next().unwrap_or_default().to_string();
    let list = |name: &str| node.get(name).and_then(Json::as_list).unwrap_or_default();
    let is_deeper = list("children").is_empty() && matches!(node.get("childNodeCount"), Some(Json::Int(1..)));
    ["IFRAME", "FRAME", "OBJECT", "EMBED", "CANVAS"].iter().any(|frame| name.eq_ignore_ascii_case(frame))
        || node.get("frameId").is_some()
        || node.get("contentDocument").is_some()
        || list("shadowRoots").iter().any(|root| text(root, "shadowRootType") != "user-agent")
        || is_deeper
        || list("children").iter().any(is_blind)
}

/// What the reader says about the page and one control. What is missing counts as not known.
fn here(seen: &Json, target: Option<&Json>) -> Here {
    let role = |kind: &str| match kind {
        "secure" => Role::SecureField,
        "button" => Role::Button,
        "checkbox" => Role::Checkbox,
        "radio" => Role::Radio,
        "slider" => Role::Slider,
        "area" => Role::TextArea,
        "field" => Role::Field,
        "popup" => Role::Popup,
        "tab" => Role::Tab,
        "menuitem" => Role::MenuItem,
        "link" => Role::Link,
        _ => Role::Other,
    };
    let target = target.filter(|target| **target != Json::Null);
    let texts =
        |json: Option<&Json>| -> Vec<String> { json.and_then(Json::as_list).unwrap_or_default().iter().filter_map(Json::as_str).map(String::from).collect() };
    let button = target.and_then(|target| target.get("button")).filter(|button| **button != Json::Null);
    let mut called = texts(button).into_iter();
    let near = target.map(|target| text(target, "near")).filter(|near| !near.is_empty());
    Here {
        address: text(seen, "address"),
        // A page need not say that something is a dialog.
        dialog: near.iter().cloned().chain(texts(target.and_then(|target| target.get("says")))).filter(|says| !says.is_empty()).collect(),
        is_half_read: target.is_some_and(|target| is(target, "cut")),
        nearby: near.into_iter().collect(),
        in_dialog: target.is_some_and(|target| is(target, "dialog")),
        // Without any name it is a button nobody could read, and the rules ask.
        default_button: button.map(|_| called.next().unwrap_or_default()),
        default_names: called.collect(),
        is_english: is(seen, "english"),
        is_unsure: seen.get("unsure") != Some(&Json::Bool(false)),
        target: target.map(|target| Target {
            role: role(&text(target, "kind")),
            label: text(target, "label"),
            names: texts(target.get("names")),
            value: text(target, "value"),
            identifier: text(target, "identifier"),
            around: text(target, "around"),
            is_search: is(target, "search"),
            leads_to: text(target, "link"),
        }),
    }
}

/// How a browser calls a key: its name, its place, its number, and the letter it writes. None for what this window does not get:
/// shortcuts with cmd, ctrl or opt are for the browser itself.
fn key(keys: &Combo) -> Option<(String, String, i64, String)> {
    if keys.cmd || keys.ctrl || keys.opt {
        return None;
    }
    let named = |name: &str, number, text: &str| Some((name.into(), name.into(), number, text.into()));
    match keys.key.as_str() {
        "return" => named("Enter", 13, "\r"),
        "tab" => named("Tab", 9, ""),
        "esc" => named("Escape", 27, ""),
        "delete" => named("Backspace", 8, ""),
        "forwarddelete" => named("Delete", 46, ""),
        "left" => named("ArrowLeft", 37, ""),
        "up" => named("ArrowUp", 38, ""),
        "right" => named("ArrowRight", 39, ""),
        "down" => named("ArrowDown", 40, ""),
        "pageup" => named("PageUp", 33, ""),
        "pagedown" => named("PageDown", 34, ""),
        "end" => named("End", 35, ""),
        "home" => named("Home", 36, ""),
        "space" => Some((" ".into(), "Space".into(), 32, " ".into())),
        letter => {
            let sign = letter.chars().next().filter(|sign| letter.len() == 1 && sign.is_ascii_alphanumeric())?;
            let upper = sign.to_ascii_uppercase();
            if sign.is_ascii_digit() {
                let text = sign.to_string();
                return (!keys.shift).then(|| (text.clone(), format!("Digit{sign}"), i64::from(upper as u32), text));
            }
            let text = if keys.shift { upper } else { sign }.to_string();
            Some((text.clone(), format!("Key{upper}"), i64::from(upper as u32), text))
        }
    }
}

impl Window for OwnWindow {
    fn app(&self) -> &str {
        &self.app.0
    }

    fn is(&self, granted: &WindowTarget, here: &Here) -> bool {
        matches!(granted, WindowTarget::Own { site: granted } if *granted == site(&here.address))
    }

    fn look(&mut self, what: &Reading, leave: &Leave) -> Result<(Here, Json), No> {
        // The page's own variables are in its own world. The name is only a name (see `Reading`), the rest is data. This comes
        // first, so that what has the keyboard is never older than the value.
        let variable = match what {
            Reading::Variable { name, path } => {
                Some(self.evaluate(format!("({WALK})(typeof {name}==='undefined'?undefined:{name},{})", Json::text(path)), None, leave)?)
            }
            _ => None,
        };
        let seen = self.reader("look", &what.to_json(), leave)?;
        let there = seen.get("here").cloned().unwrap_or(Json::Null);
        let value = variable.or_else(|| seen.get("value").cloned()).unwrap_or(Json::Null);
        let mut here = here(&there, there.get("focus"));
        here.is_unsure |= self.hides_any(there.get("focus"), leave)?;
        Ok((here, value))
    }

    fn find(&mut self, which: &Which, leave: &Leave) -> Result<Option<Spot>, No> {
        let with = match which {
            Which::Id(id) => object(vec![("id", Json::text(id))]),
            Which::Named(name, nth) => object(vec![("name", Json::text(name)), ("nth", Json::Int((*nth).into()))]),
        };
        let found = self.reader("find", &with, leave)?;
        let place = |name: &str| match found.get(name) {
            Some(Json::Int(value)) => Some(*value as f64),
            Some(Json::Double(value)) => Some(*value),
            _ => None,
        };
        let (Some(x), Some(y), Some(target)) = (place("x"), place("y"), found.get("target")) else { return Ok(None) };
        let seen = found.get("here").cloned().unwrap_or(Json::Null);
        // What has the keyboard elsewhere on the page does not matter for this control.
        let here = Here { is_unsure: false, ..here(&seen, Some(target)) };
        let id = text(&found, "id");
        let is_free = is(&found, "free") && !self.hides(&id, leave)?;
        Ok(Some(Spot { here, id, x, y, is_free, is_disabled: is(target, "disabled") }))
    }

    fn press(&mut self, keys: &Combo, leave: &Leave) -> Result<(), No> {
        let Some((name, code, number, text)) = key(keys) else { return say(format!("{keys} is no key for this window")) };
        let event = |kind: &str| {
            let mut with =
                vec![("type", Json::text(kind)), ("key", Json::text(&name)), ("code", Json::text(&code)), ("windowsVirtualKeyCode", Json::Int(number))];
            with.push(("modifiers", Json::Int(if keys.shift { 8 } else { 0 })));
            if kind == "keyDown" {
                with.push(("text", Json::text(&text)));
            }
            object(with)
        };
        // Both at once: whatever happens in between, no key stays down.
        self.pipe.send("Input.dispatchKeyEvent", event(if text.is_empty() { "rawKeyDown" } else { "keyDown" }))?;
        let up = self.pipe.send("Input.dispatchKeyEvent", event("keyUp"))?;
        self.pipe.wait(up, &|| leave.check()).map(|_| ())
    }

    fn click(&mut self, spot: &Spot, leave: &Leave) -> Result<(), No> {
        self.mouse("mousePressed", spot)?;
        let up = self.mouse("mouseReleased", spot)?;
        self.pipe.wait(up, &|| leave.check()).map(|_| ())
    }

    fn write(&mut self, spot: &Spot, text: &str, leave: &Leave) -> Result<String, No> {
        let id = Json::text(&spot.id);
        if self.reader("take", &id, leave)? != Json::Bool(true) {
            return say("the field does not take the keyboard");
        }
        leave.check()?;
        self.pipe.ask("Input.insertText", object(vec![("text", Json::text(text))]), &|| leave.check())?;
        Ok(self.reader("value", &id, leave)?.as_str().unwrap_or_default().into())
    }

    fn questions(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pipe.questions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_core::{Arbiter, Hold, StopSignal};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Sent(Arc<Mutex<Vec<u8>>>);
    impl Write for Sent {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    fn pipe(says: &str) -> (Pipe, Sent, std::io::PipeWriter) {
        let ((from, mut to), sent) = (std::io::pipe().unwrap(), Sent::default());
        to.write_all(says.replace('|', "\0").as_bytes()).unwrap();
        (Pipe::new(Box::new(sent.clone()), Box::new(from)), sent, to)
    }

    #[test]
    fn finds_its_answer_among_the_news() {
        let (mut pipe, sent, _open) =
            pipe(r#"{"method":"x"}|{"method":"Page.javascriptDialogOpening","params":{"message":"Really?"}}|{"id":7,"result":{}}|{"id":1,"result":{"a":1}}|"#);
        assert_eq!(pipe.ask("Test.it", object(vec![]), &|| Ok(())), Ok(object(vec![("a", Json::Int(1))])));
        assert_eq!(pipe.questions, ["Really?"]);
        let sent = String::from_utf8(sent.0.lock().unwrap().clone()).unwrap();
        assert!(sent.contains(r#""accept":false"#) && !sent.contains("true"), "{sent}");
    }

    #[test]
    fn a_problem_is_no_answer() {
        let (mut pipe, _, _open) = pipe(r#"{"id":1,"error":{"message":"no such thing"}}|"#);
        assert_eq!(pipe.ask("Test.it", object(vec![]), &|| Ok(())), say("no such thing"));
    }

    #[test]
    fn notices_that_the_browser_has_gone() {
        let (mut one, _, open) = pipe("");
        drop(open);
        assert_eq!(one.ask("Test.it", object(vec![]), &|| Ok(())), Err(End::Gone.into()));
        let (mut one, _, _open) = pipe(r#"{"method":"Inspector.targetCrashed"}|"#);
        assert_eq!(one.ask("Test.it", object(vec![]), &|| Ok(())), Err(End::Gone.into()));
        // Half a message, and then nothing.
        let (mut one, _, open) = pipe(r#"{"id":1,"res"#);
        drop(open);
        assert_eq!(one.ask("Test.it", object(vec![]), &|| Ok(())), Err(End::Gone.into()));
    }

    #[test]
    fn a_silent_browser_does_not_hold_up_a_stop() {
        let (mut pipe, _, _open) = pipe("");
        let (stop, arbiter) = (StopSignal::default(), Arbiter::default());
        let leave = Leave::new(&stop, stop.token(), &arbiter, arbiter.epoch());
        let other = arbiter.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            other.hold(Hold::Stopped);
        });
        let start = Instant::now();
        assert_eq!(pipe.ask("Test.it", object(vec![]), &|| leave.check()), Err(End::Stopped.into()));
        assert!(start.elapsed() < Duration::from_millis(80), "{:?}", start.elapsed());
    }

    struct Installed(Option<&'static str>, Vec<&'static str>);
    impl Browsers for Installed {
        fn usual(&self) -> Option<AppId> {
            self.0.map(|id| AppId(id.into()))
        }
        fn program(&self, app: &Path) -> Option<PathBuf> {
            Some(app.join("program"))
        }
    }
    impl Apps for Installed {
        fn installed(&self) -> Vec<(AppId, String, PathBuf)> {
            self.1.iter().map(|id| (AppId((*id).into()), String::new(), format!("/{id}").into())).collect()
        }
        fn front(&self) -> Option<helios_platform::App> {
            None
        }
        fn running(&self) -> Vec<helios_platform::App> {
            vec![]
        }
        fn activate(&self, _: &helios_platform::App) -> Result<(), Problem> {
            Ok(())
        }
        fn open(&self, _: &AppId) -> Result<helios_platform::App, Problem> {
            Err(Problem::new(ErrorCode::AppNotFound))
        }
        fn open_file(&self, _: &Path) -> Result<(), Problem> {
            Ok(())
        }
        fn open_page(&self, _: &str) -> Result<(), Problem> {
            Ok(())
        }
        fn is_elevated(&self, _: &helios_platform::App) -> bool {
            false
        }
    }

    #[test]
    fn takes_the_usual_browser_if_it_is_of_this_kind() {
        let found = |usual, installed: &[&'static str]| {
            let here = Installed(usual, installed.to_vec());
            find_browser(&here, &here).ok().map(|browser| browser.id.0)
        };
        let both = ["com.google.Chrome", "com.brave.Browser", "com.apple.Safari"];
        assert_eq!(found(Some("com.brave.Browser"), &both).as_deref(), Some("com.brave.Browser"));
        assert_eq!(found(Some("com.apple.Safari"), &both).as_deref(), Some("com.google.Chrome"));
        assert_eq!(found(Some("com.google.Chrome"), &["com.brave.Browser"]).as_deref(), Some("com.brave.Browser"), "it was removed");
        assert_eq!(found(None, &["com.apple.Safari", "org.mozilla.firefox"]), None);
    }

    #[test]
    fn shortcuts_of_the_browser_are_no_keys_of_the_page() {
        let sent = |name: &str| key(&Combo::parse(name).unwrap()).map(|(name, code, number, text)| format!("{name} {code} {number} {text}"));
        assert_eq!(sent("left").as_deref(), Some("ArrowLeft ArrowLeft 37 "));
        assert_eq!(sent("shift+a").as_deref(), Some("A KeyA 65 A"));
        assert_eq!(sent("7").as_deref(), Some("7 Digit7 55 7"));
        for other in ["cmd+w", "ctrl+a", "opt+left", "f5", "shift+7"] {
            assert_eq!(sent(other), None, "{other}");
        }
    }
}
