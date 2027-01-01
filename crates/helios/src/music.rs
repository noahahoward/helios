//! `helios --music REPORT PROJECT`: finds out how the piano on the computer's keys behaves in GarageBand: whether its window can be seen, how exactly the
//! beat can be read, and whether a bar that is played stands there afterwards. Only in the project with this name, which has to be a new one for
//! this. Debug builds only; start it with `open`, and keep the hands off.
//!
//! `helios --music REPORT do STEP…` only does these steps in GarageBand, one after the other: `press:Save`, `menu:File > Save`, `key:cmd+s`, `read`. It never
//! presses what throws work away.
use helios_core::{Arbiter, Point};
use helios_fast::{
    Fingers,
    music::{Note, Seen, Stroke, first_beat, on_keys},
};
use helios_mac::{MacApps, MacReader};
use helios_platform::{Action, App, Apps, Element, Input, Limits, ScreenReader, State};
use std::{
    error::Error,
    fmt::Write,
    fs,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const LIMITS: Limits = Limits { visited: 2500, listed: 400, depth: 30, children: 120, total: Duration::from_millis(1500) };
const PIANO: &str = "Musical Typing";
const BPM: u32 = 120;

struct Trial {
    reader: MacReader,
    app: App,
    project: String,
    input: Arc<dyn Input>,
    fingers: Fingers,
    arbiter: Arbiter,
    file: String,
    said: String,
}
type Went = Result<(), String>;

impl Trial {
    fn say(&mut self, line: &str) {
        _ = writeln!(self.said, "{line}");
        _ = fs::write(&self.file, &self.said);
    }

    /// The project that was made for this is in front. Anything else belongs to the user.
    fn is_here(&self) -> bool {
        let title = || self.reader.read(&self.app, LIMITS).ok().and_then(|tree| tree.window).map(|window| window.title).unwrap_or_default();
        MacApps.front().is_some_and(|front| front.pid == self.app.pid) && title().contains(&self.project)
    }

    fn all(&self) -> Vec<Element> {
        self.reader.read(&self.app, LIMITS).map(|tree| tree.elements).unwrap_or_default()
    }

    fn named(&self, name: &str) -> Result<Element, String> {
        self.all().into_iter().find(|element| element.label.eq_ignore_ascii_case(name)).ok_or_else(|| format!("no \"{name}\""))
    }

    /// By name, and if that does nothing, by a click. Which of them it was.
    fn press(&mut self, name: &str) -> Went {
        if !self.is_here() {
            return Err("something else came to the front".into());
        }
        let before = self.named(name)?;
        let changes = |trial: &Self| {
            let end = Instant::now() + Duration::from_millis(300);
            while Instant::now() < end {
                if trial.reader.look_again(&before).is_none_or(|now| now.states.contains(&State::On) != before.states.contains(&State::On)) {
                    return true;
                }
                thread::sleep(Duration::from_millis(10));
            }
            false
        };
        let said = self.reader.perform(&before, Action::Press);
        if changes(self) {
            self.say(&format!("\"{name}\": pressed by name"));
            return Ok(());
        }
        let part = before.visible.ok_or("it is not visible")?;
        let middle = Point { x: part.x + part.width / 2.0, y: part.y + part.height / 2.0 };
        self.fingers.click(middle, false, 1, true, self.arbiter.epoch()).map_err(|problem| problem.detail)?;
        let worked = changes(self);
        self.say(&format!("\"{name}\": by name {:?} and nothing, then a click: {worked}", said.is_ok()));
        Ok(())
    }

    /// Looks at the beat as often as it can for so long. When each beat was seen, and how long a look takes.
    fn beats(&self, begin: Instant, time: Duration) -> Result<Vec<Seen>, String> {
        let (bar, beat) = (self.named("bar")?, self.named("beat")?);
        let read = || -> Option<u32> {
            let number = |element: &Element| self.reader.look_again(element)?.value?.trim().parse::<u32>().ok();
            Some((number(&bar)?.checked_sub(1)?) * 4 + number(&beat)?.checked_sub(1)?)
        };
        let (mut seen, mut last, mut before, end) = (vec![], read(), begin.elapsed(), Instant::now() + time);
        while Instant::now() < end {
            let asked = begin.elapsed();
            let now = read();
            if now != last
                && let Some(beat) = now
            {
                // Bar and beat change one after the other, so for a moment "4.1" is "3.1". The next look puts it right.
                if seen.last().is_some_and(|last: &Seen| begin.elapsed().saturating_sub(last.there) < Duration::from_millis(40)) {
                    let wrong = seen.pop().map_or(before, |wrong: Seen| wrong.before);
                    seen.push(Seen { before: wrong, there: begin.elapsed(), beat });
                } else {
                    seen.push(Seen { before, there: begin.elapsed(), beat });
                }
            }
            (last, before) = (now.or(last), asked);
        }
        Ok(seen)
    }

    fn tells(&mut self, title: &str, seen: &[Seen]) -> Option<f64> {
        let times: Vec<String> = seen.iter().map(|one| format!("{}: {:.3}-{:.3}", one.beat, one.before.as_secs_f64(), one.there.as_secs_f64())).collect();
        self.say(&format!("{title}: {}", times.join(", ")));
        let first = first_beat(seen, BPM);
        self.say(&format!("  beat 0 at {first:?}"));
        first.map(|(at, _)| at)
    }

    /// Steps that somebody has written down, in the app and nowhere else.
    fn follow(&mut self, steps: &[String]) -> Went {
        for step in steps {
            if MacApps.front().is_none_or(|front| front.pid != self.app.pid) {
                return Err("GarageBand is not in front".into());
            }
            let (kind, what) = step.split_once(':').unwrap_or((step, ""));
            if what.to_lowercase().replace('’', "'").contains("don't") || what.to_lowercase().contains("delete") {
                return Err(format!("\"{what}\" is never pressed here"));
            }
            match kind {
                "press" => {
                    let end = Instant::now() + Duration::from_secs(6);
                    let found = loop {
                        match self.named(what) {
                            Err(why) if Instant::now() > end => return Err(why),
                            Err(_) => thread::sleep(Duration::from_millis(100)),
                            Ok(found) => break found,
                        }
                    };
                    let before = self.all().len();
                    _ = self.reader.perform(&found, Action::Press);
                    thread::sleep(Duration::from_millis(900));
                    // Some of its buttons say yes to a press by name and do nothing.
                    if self.all().len() == before && self.reader.look_again(&found).is_some() {
                        let part = found.visible.ok_or("it is not visible")?;
                        let middle = Point { x: part.x + part.width / 2.0, y: part.y + part.height / 2.0 };
                        self.fingers.click(middle, false, 1, true, self.arbiter.epoch()).map_err(|problem| problem.detail)?;
                    }
                }
                "menu" => {
                    let path: Vec<String> = what.split(" > ").map(String::from).collect();
                    let item = self.reader.menu_item(&self.app, &path).ok().flatten().ok_or_else(|| format!("no menu \"{what}\""))?;
                    self.reader.perform(&item, Action::Press).map_err(|problem| problem.detail)?;
                }
                "key" => {
                    let keys = helios_actions::Combo::parse(what).ok_or("no such key")?;
                    self.fingers.press(&keys, 1, self.arbiter.epoch()).map_err(|problem| problem.detail)?;
                }
                _ => {}
            }
            thread::sleep(Duration::from_millis(1500));
            let tree = self.reader.read(&self.app, LIMITS).ok();
            let title = tree.as_ref().and_then(|tree| tree.window.as_ref()).map(|window| window.title.clone()).unwrap_or_default();
            let names: Vec<String> = tree
                .map(|tree| tree.elements.iter().filter(|one| !one.label.is_empty()).take(40).map(|one| format!("{:?} {}", one.role, one.label)).collect())
                .unwrap_or_default();
            self.say(&format!("{step}: now \"{title}\": {}", names.join("; ")));
        }
        Ok(())
    }

    fn run(&mut self) -> Went {
        if !self.is_here() {
            return Err(format!("\"{}\" is not in front", self.project));
        }
        // 1. The piano.
        let path = vec!["Window".to_string(), PIANO.to_string()];
        let ticks = |trial: &Self| trial.reader.menu_list(&trial.app).unwrap_or_default().into_iter().find(|one| one.path == path).map(|one| one.is_on);
        let list = |all: &[Element]| {
            all.iter().map(|one| format!("  {:?} \"{}\" {:?} {:?}", one.role, one.label, one.value, one.states)).collect::<Vec<_>>().join("\n")
        };
        let before = (ticks(self), self.reader.window_named(&self.app, PIANO).is_some());
        if !before.1 {
            let item = self.reader.menu_item(&self.app, &path).ok().flatten().ok_or("no such menu")?;
            self.reader.perform(&item, Action::Press).map_err(|problem| problem.detail)?;
            thread::sleep(Duration::from_millis(900));
        }
        let piano = self.reader.window_named(&self.app, PIANO);
        self.say(&format!("piano before (tick, window): {before:?}, now: {:?}, {}", ticks(self), piano.is_some()));
        let piano = piano.ok_or("its window cannot be seen, so nothing is played")?;
        self.say(&list(&piano));
        // 2. The beat, while it only plays.
        let begin = Instant::now();
        self.press("Play")?;
        let seen = self.beats(begin, Duration::from_secs(4))?;
        self.tells("plays", &seen);
        self.press("Play")?;
        // 3. One bar of drums, from the third bar on.
        for name in ["Go to Beginning", "Return to Beginning"] {
            if self.named(name).is_ok() {
                self.press(name)?;
            }
        }
        let begin = Instant::now();
        self.press("Record")?;
        let seen = self.beats(begin, Duration::from_millis(4500))?;
        let zero = self.tells("records", &seen).ok_or("the beat is not clear, so nothing is played")?;
        let hit = |at: u32, pitch: u8| Note { at, long: 1, pitch };
        let bar: Vec<Note> =
            [0, 4, 8, 12].map(|at| hit(at, 36)).into_iter().chain([4, 12].map(|at| hit(at, 38))).chain([2, 6, 10, 14].map(|at| hit(at, 42))).collect();
        let (low, strokes) = on_keys(&bar, BPM);
        let of_song = |bars: u32| zero + f64::from(bars) * 2.0;
        let bars = (0..40).find(|bars| of_song(*bars) > begin.elapsed().as_secs_f64() + 0.3).ok_or("too late")?;
        let start = begin + Duration::from_secs_f64(of_song(bars));
        // Whatever the user does ends it, and so does another window in front.
        let (user, input, pid) = (self.input.user_events(), self.input.clone(), self.app.pid);
        let goes_on = || input.user_events() == user && MacApps.front().is_some_and(|front| front.pid == pid);
        let late = self.fingers.play(&strokes, start, self.arbiter.epoch(), &goes_on);
        self.say(&format!("played bar {} with its \"a\" as {low}: {:?} late at most", bars + 1, late.as_ref().ok()));
        _ = strokes.first().map(|stroke: &Stroke| stroke.at);
        thread::sleep(Duration::from_millis(1200));
        self.press("Play")?;
        late.map_err(|_| "it was stopped")?;
        // 4. What stands there now.
        thread::sleep(Duration::from_millis(800));
        let all = self.all();
        self.say("the window afterwards:");
        self.say(&list(&all));
        Ok(())
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(2);
    let (Some(file), Some(project)) = (arguments.next(), arguments.next()) else { return Err("helios --music REPORT PROJECT".into()) };
    let app = MacApps.running().into_iter().find(|app| app.id.0.starts_with("com.apple.garageband")).ok_or("GarageBand does not run")?;
    let (input, arbiter) = (crate::parts::input()?, Arbiter::default());
    let steps: Option<Vec<String>> = (project == "do").then(|| arguments.collect());
    let work = thread::spawn(move || {
        _ = MacApps.activate(&app);
        thread::sleep(Duration::from_millis(900));
        let fingers = Fingers::new(input.clone(), arbiter.clone());
        let mut trial = Trial { reader: MacReader::default(), app, project, input, fingers, arbiter, file, said: String::new() };
        let went = if let Some(steps) = steps {
            trial.follow(&steps)
        } else {
            let went = trial.run();
            // However it ended, nothing goes on playing or recording.
            if trial.named("Play").is_ok_and(|play| play.states.contains(&State::On)) {
                _ = trial.press("Play");
            }
            went
        };
        trial.fingers.let_go();
        trial.say(&format!("end: {went:?}"));
    });
    while !work.is_finished() {
        helios_mac::run_main_loop(Duration::from_millis(20));
    }
    Ok(())
}
