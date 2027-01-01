//! Waits while the user signs in, enters a code or passes a robot check, and then goes on. Mouse and keyboard are theirs: nothing is
//! pressed, and of what the window holds only the names of its controls are looked at, to see whether it has changed and is still.
use super::*;
use crate::{needs_user, scene::Scene, screen, sign_ins};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::atomic::Ordering::SeqCst,
    thread,
};

pub(super) const MOST_WAITS: usize = 3;
const DONE_THEIR_PART: &str = "The user has done their part. Look at the screen as it is now, and go on with the task.";
const ASKED_THE_MANAGER: &str =
    "I have asked your password manager. If it wants something from you, please do that, or sign in yourself. I will go on when you are done.";
const SAID_SOMETHING: &str = "The wait is over, because the user has said something. Look at the screen as it is now.";
const LOOK_EVERY: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1000 });
const STILL: Duration = Duration::from_millis(if cfg!(test) { 150 } else { 2000 });
const GIVES_UP: Duration = Duration::from_millis(if cfg!(test) { 1500 } else { 600_000 });

/// What the user has said meanwhile.
enum Said {
    GoOn,
    NeverMind,
    /// Something else, which the task has to hear.
    More,
    Nothing,
}

/// Where the sign-in was: the window, its page, and in a browser the tab. In another tab the user may just be looking something up.
struct Place {
    window: Option<helios_platform::WindowMark>,
    tab: Option<screen::TabPlace>,
    page: String,
}

impl Place {
    /// Back at the sign-in, its tab may stand elsewhere than before, after others were opened or closed.
    fn follow(&mut self, scene: &Scene) {
        let is_there = scene.window == self.window && scene.page_in_front() == self.page && needs_user::needed(&scene.tree.elements).is_some();
        if let Some(tab) = self.tab.as_mut().filter(|_| is_there) {
            *tab = screen::tab_place(scene);
        }
    }
    fn of(scene: &Scene) -> Self {
        let is_browser = Group::of(&scene.tree.app.id.0) == Some(Group::Browser);
        Self { window: scene.window, tab: is_browser.then(|| screen::tab_place(scene)), page: scene.page_in_front().to_string() }
    }
    /// An app without tabs may put another window in place of the one to sign in.
    fn is(&self, scene: &Scene) -> bool {
        self.tab.as_ref().is_none_or(|tab| scene.window == self.window && screen::tab_place(scene) == *tab)
    }
}

/// What the window looks like, without anything that was typed into it: no value goes into this.
fn print(scene: &Scene) -> u64 {
    let mut print = DefaultHasher::new();
    let title = scene.tree.window.as_ref().map(|window| &window.title);
    (title, scene.page_in_front()).hash(&mut print);
    for element in scene.tree.elements.iter().filter(|element| element.role != helios_actions::Role::Text) {
        (format!("{:?}", element.role), &element.label, element.in_page).hash(&mut print);
    }
    print.finish()
}

/// Whether the user is done, as far as this look can tell. None: they are not, or nobody can tell. As long as the window is closed
/// the sign-in may still be there, also where its field is only scrolled out of sight.
fn is_past(scene: &Scene, place: &Place) -> Option<u64> {
    let asks = scene.is_closed || needs_user::needed(&scene.tree.elements).is_some();
    (!sign_ins::is_unread(scene) && place.is(scene) && !asks).then(|| print(scene))
}

impl Answers {
    fn said_while_waiting(&self) -> Said {
        let mut added = lock(&self.added);
        let Some(added) = added.as_mut() else { return Said::Nothing };
        let mut at = 0;
        while let Some(one) = added.get(at) {
            if !one.attachments.is_empty() || one.camera.is_some() {
                at += 1; // it waits until the task is over, as ever
                continue;
            }
            let words = one.request.to_lowercase();
            let words = words.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
            let heard = match words.as_str() {
                "go on" | "done" | "i m done" | "im done" | "i am done" | "ok done" | "okay done" | "ready" | "continue" | "i did it" => Said::GoOn,
                // "Wait" is a no to a card, and here it only says what is being done.
                "wait" | "one moment" | "just a moment" | "hold on" => {
                    added.remove(at);
                    continue;
                }
                _ if one.is_between => return Said::More,
                "never mind" | "nevermind" => Said::NeverMind,
                _ if approval::is_a_no(&one.request) => Said::NeverMind,
                _ => return Said::More,
            };
            added.remove(at);
            return heard;
        }
        Said::Nothing
    }

    /// Returns when the wait is over: with what the model is told, if the task goes on, and else with the words it ends with.
    pub(super) fn wait_for_user(
        &self,
        seat: &mut Seat,
        record: &mut Record,
        stop: StopToken,
        report: &dyn Fn(Phase),
    ) -> Result<Result<&'static str, String>, Problem> {
        let (Some(need), Some(mut place)) = (seat.needs_user(), seat.scene().map(Place::of)) else { return Ok(Ok(SAID_SOMETHING)) };
        let (hand, app) = (seat.hand().clone(), seat.work.app.clone());
        self.goes_on.store(false, SeqCst);
        // Noted before anything: however the wait ends, what they have typed stays there.
        if let Some(scene) = seat.scene() {
            hand.signed_in.waited(&app, scene);
        }
        // Before anything is asked: whoever answers a card uses the mouse, and takes nothing over by that.
        let hands_off = seat.hands_off();
        let login = seat.scene().and_then(|scene| hand.logins.here(&*hand.apps, scene).map(|login| (login.request(&seat.work.task, scene), login)));
        let has_filled = match login {
            Some((request, login)) => match hand.approvals.ask(request, stop) {
                answer if answer.is_yes() => {
                    self.signal.check(stop)?;
                    login.fill(&hand, &app, |scene| scene.page_in_front() == place.page && place.is(scene))
                }
                // They want something else, which the task has to hear.
                approval::Answer::Instead(words) => {
                    if let Some(added) = lock(&self.added).as_mut() {
                        added.push_back(NewTask::new(words));
                    }
                    false
                }
                _ => false,
            },
            None => false,
        };
        self.signal.check(stop)?;
        self.journal.note("helios", || format!("waits for the user in {}", app.name));
        report(Phase::Helper(if has_filled { ASKED_THE_MANAGER } else { need.words() }.into()));
        let since = Instant::now();
        // What the window has looked like, and since when.
        let mut still: Option<(u64, Instant)> = None;
        let mut next = since;
        let end = loop {
            self.signal.check(stop)?;
            match self.said_while_waiting() {
                Said::NeverMind => break Err("All right, I stopped waiting.".to_string()),
                Said::GoOn => break Ok(DONE_THEIR_PART),
                Said::More => break Ok(SAID_SOMETHING),
                Said::Nothing if self.goes_on.swap(false, SeqCst) => break Ok(DONE_THEIR_PART),
                Said::Nothing => {}
            }
            if since.elapsed() >= GIVES_UP {
                break Err("I waited ten minutes and you were not done, so I stopped here.".to_string());
            }
            if Instant::now() >= next {
                next = Instant::now() + LOOK_EVERY;
                // Not while the user uses another app, and not while Helios is paused. A look that fails says nothing.
                let is_there = hand.apps.front().is_some_and(|front| front.pid == app.pid)
                    && hand.arbiter.current().is_none_or(|hold| hold == helios_core::Hold::Voice)
                    && hand.vault(&app) == helios_platform::Vault::No;
                let now = is_there.then(|| hand.read(&app).ok()).flatten().and_then(|scene| {
                    place.follow(&scene);
                    is_past(&scene, &place)
                });
                still = now.map(|now| still.filter(|(before, _)| *before == now).unwrap_or((now, Instant::now())));
                if still.is_some_and(|(_, when)| when.elapsed() >= STILL) {
                    break Ok(DONE_THEIR_PART);
                }
            }
            thread::sleep(Duration::from_millis(5));
        };
        drop(hands_off);
        record.did(trace::Kind::Ask, None, if end.is_ok() { trace::End::Worked } else { trace::End::Failed });
        record.note(match &end {
            Ok(_) => "You waited for the user to do their part.",
            Err(words) => words,
        });
        if end.is_ok() {
            seat.waited();
        }
        Ok(end)
    }
}
