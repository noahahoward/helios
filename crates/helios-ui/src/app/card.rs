//! The window in which the user says yes or no, or answers a question.
use super::*;
use helios_actions::Category;
use helios_agent::{Answer, Asks, Card, Reply, Sign};
use helios_screens::{Fact, KeySign, TypedPart};
use helios_voice::Heard;

/// Between the card and the status display, in points.
const CARD_GAP: f64 = 10.0;

fn key_sign(sign: Sign) -> KeySign {
    match sign {
        Sign::Return => KeySign::Return,
        Sign::Tab => KeySign::Tab,
        Sign::Space => KeySign::Space,
        Sign::Hidden => KeySign::Hidden,
    }
}

/// What a yes to a card takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Takes {
    Voice,
    /// Only for a login: a voice that is certainly the user's.
    OwnVoice,
    Hand,
}

impl App {
    pub(super) fn connect_card(&self) {
        connect!(self, self.card_window,
            on_allow => |app, for_task| app.allow_card(for_task);
            on_refuse => |app| app.answer_card(Answer::No);
            on_instead => |app, words| app.write_to_card(words.trim());
            on_pick => |app, option| app.reply_to_card(Reply::Option(option as usize));
            on_stop => |app| app.stop_from_card();
            on_resized => |app| app.place_card();
        );
    }

    // Whether an answer counts is decided in `Approvals`. The number says which card the user saw.

    /// The second button. On the door of a program it means every later time, everywhere else until the task ends.
    fn allow_card(&self, is_second: bool) {
        let is_door = self.approvals.card().is_some_and(|card| matches!(card.asks, Asks::Door { .. }));
        self.answer_card(match is_second {
            false => Answer::Once,
            true if is_door => Answer::UntilQuit,
            true => Answer::ForTask,
        });
    }

    fn answer_card(&self, answer: Answer) {
        // Whoever has begun to write something else does not mean yes.
        if answer.is_yes() && !self.card_window.get_words().trim().is_empty() {
            return;
        }
        if let Some(number) = self.card_shown.get() {
            self.approvals.answer(number, answer);
        }
    }

    fn reply_to_card(&self, reply: Reply) {
        if let Some(number) = self.card_shown.get() {
            self.approvals.reply(number, reply);
        }
    }

    fn write_to_card(&self, words: &str) {
        if self.card_window.get_is_question() { self.reply_to_card(Reply::Words(words.into())) } else { self.answer_card(Answer::Instead(words.into())) }
    }

    fn stop_from_card(&self) {
        self.command(Command::Stop);
        self.approvals.close(); // also if there is no task any more
    }

    /// Shows the card that is open now, or none. A new one waits until the bar and dialogs are gone: a window that appears takes
    /// the keyboard, in the middle of a word.
    pub(super) fn refresh_card(&self) {
        self.hold_marks(); // before the card is there
        let before = self.card_shown.get();
        let is_busy = self.bar_is_open.get() || self.asks.get();
        let card = self.model.borrow().card().filter(|card| !is_busy || before == Some(card.number)).cloned();
        let number = card.as_ref().map(|card| card.number);
        if number == before {
            return;
        }
        self.cover_card();
        self.card_shown.set(number);
        match card {
            Some(card) => self.show_card(&card, before.is_none()),
            None => self.hide_card(),
        }
    }

    fn show_card(&self, card: &Card, appears: bool) {
        self.fill_card(card);
        if appears && let Some(app) = self.apps.front().filter(|app| app.pid != std::process::id()) {
            *self.card_front.borrow_mut() = Some(app); // otherwise the bar has said whose turn it was
        }
        let window = &self.card_window;
        window.global::<Theme>().set_still(self.desk.reduces_motion());
        window.invoke_begin();
        self.place_card();
        if window.show().is_ok() {
            self.approvals.appeared(card.number);
        }
        // Whoever began by voice may not be able to read it, and may answer it the same way.
        self.read_card();
        let was_spoken = self.model.borrow().was_spoken();
        self.say_question(card, was_spoken);
        let number = card.number;
        self.when_ready(window, move |app, _| {
            if app.card_shown.get() == Some(number) {
                app.place_card();
                app.raise_card();
            }
        });
    }

    /// Says a card that is a question. Nothing for the others.
    pub(super) fn say_question(&self, card: &Card, was_spoken: bool) {
        let Asks::Question(question) = &card.asks else { return };
        // Aloud it must not pass for a question of Helios.
        let whose = card.from.as_ref().map(|_| "Another program asks.");
        let words = whose.into_iter().chain(std::iter::once(question.text.as_str())).chain(question.options.iter().map(String::as_str));
        let words = words.collect::<Vec<_>>().join("\n");
        self.say(helios_voice::Reply::Question, &words, was_spoken);
    }

    fn fill_card(&self, card: &Card) {
        let window = &self.card_window;
        window.set_is_question(matches!(card.asks, Asks::Question(_)));
        // Every card of another program says who wants it, before anything else.
        let asked_by = card.from.iter().map(|from| Fact { name: "Asked by".into(), value: from.as_str().into() });
        window.set_from_outside(card.from.is_some());
        window.set_yes(if matches!(card.asks, Asks::Door { .. }) { "This time" } else { "Allow once" }.into());
        match &card.asks {
            Asks::Approval(request) => {
                let app = Fact { name: "App".into(), value: request.app_name.as_str().into() };
                let site = request.host.iter().map(|host| Fact { name: "Site".into(), value: host.as_str().into() });
                let facts = request.facts.iter().map(|fact| Fact { name: fact.name.into(), value: fact.value.as_str().into() });
                window.set_headline(request.title().into());
                window.set_reason(request.reason().into());
                window.set_facts(list(asked_by.chain(std::iter::once(app)).chain(site).chain(facts)));
                window.set_typed(list(request.typed_parts().into_iter().map(|part| {
                    let (sign, count) = part.then.map_or((KeySign::Nothing, 0), |(sign, count)| (key_sign(sign), count as i32));
                    TypedPart { text: part.text.into(), sign, count }
                })));
                window.set_takes_a_hand(request.takes_a_hand());
                window.set_is_command(request.category() == Category::Terminal);
                window.set_is_file(request.category() == Category::Files);
                window.set_for_task(request.for_task().unwrap_or_default().into());
            }
            Asks::Question(question) => {
                let from = card.from.as_deref();
                window.set_headline(if from.is_some() { "Another program has a question" } else { "Helios has a question" }.into());
                window.set_reason(from.map(|from| format!("Asked by: {from}")).unwrap_or_default().into());
                window.set_question(question.text.as_str().into());
                window.set_options(list(question.options.iter().map(|option| option.as_str().into())));
            }
            Asks::Door { can_last } => {
                window.set_headline("Let another program use Helios?".into());
                window.set_reason("It then sees your apps and can use them. What it sees usually goes over the internet.".into());
                window.set_facts(list(asked_by));
                window.set_typed(list([]));
                window.set_is_command(false);
                window.set_is_file(false);
                window.set_takes_a_hand(false);
                window.set_for_task(if *can_last { "Until Helios quits" } else { "" }.into());
            }
        }
    }

    /// The card that a spoken yes may answer: the talk began by voice, the card is on the screen, and it is about nothing that takes a hand.
    pub(super) fn card_for_voice(&self) -> Option<u64> {
        self.card_aloud().filter(|(_, takes)| *takes == Takes::Voice).map(|(number, _)| number)
    }

    /// Reads the card aloud if the talk began by voice. Not that of another program, which nobody has asked for. That can fail: somebody speaks, or spoken replies are switched off.
    pub(super) fn read_card(&self) {
        let Some(card) = self.approvals.card().filter(|card| self.card_shown.get() == Some(card.number) && card.from.is_none()) else { return };
        if let Asks::Approval(request) = &card.asks
            && self.model.borrow().began_aloud()
        {
            let (essence, rest) = words::card_aloud(request, self.knows_the_user());
            self.say_with(helios_voice::Reply::Question, true, |control| control.read_card(card.number, (&essence, &rest), Instant::now()));
        }
    }

    /// How much of the card on the screen was heard by whoever began this talk by voice.
    pub(super) fn card_heard(&self) -> Option<Heard> {
        self.voice.as_ref()?.control.borrow().heard(self.card_shown.get()?)
    }

    /// The card on the screen in a talk that began by voice, which a spoken no may answer, and what a yes takes. A hand also as long as
    /// nobody has heard what it is about.
    pub(super) fn card_aloud(&self) -> Option<(u64, Takes)> {
        let card = self.approvals.card().filter(|card| self.card_shown.get() == Some(card.number) && card.from.is_none())?;
        let Asks::Approval(request) = &card.asks else { return None };
        let was_heard = self.card_heard().is_some_and(|heard| heard >= Heard::Essence);
        let takes = match request {
            _ if !was_heard => Takes::Hand,
            login if login.is_login() && self.knows_the_user() => Takes::OwnVoice,
            request if request.takes_a_hand() => Takes::Hand,
            _ => Takes::Voice,
        };
        self.model.borrow().began_aloud().then_some((card.number, takes))
    }

    /// Helios has learned the voice of the user and can tell it from others right now.
    fn knows_the_user(&self) -> bool {
        self.voice.as_ref().is_some_and(|voice| voice.control.borrow().tells_apart())
    }

    /// In front of everything, with the keyboard. Not while the bar or a dialog stands over it.
    pub(super) fn raise_card(&self) {
        if self.card_shown.get().is_none() || self.asks.get() {
            return;
        }
        let window = self.card_window.window().window_handle();
        self.desk.float(&window);
        if !self.bar_is_open.get() {
            self.desk.come_forward(&window);
            self.card_window.invoke_take_focus();
            self.uncover_card();
        }
    }

    // Allow works only on a card that has been in front with the keyboard for a moment, without a break. Otherwise somebody
    // who is typing elsewhere could say yes by accident.

    pub(super) fn cover_card(&self) {
        self.allowing.stop();
        self.card_window.set_ready(false);
        if let Some(number) = self.card_shown.get() {
            self.approvals.covered(number);
        }
    }

    fn uncover_card(&self) {
        self.cover_card();
        let has_keyboard = self.desk.has_keyboard(&self.card_window.window().window_handle()) && !self.bar_is_open.get() && !self.asks.get();
        let Some(number) = self.card_shown.get().filter(|_| has_keyboard) else { return };
        self.approvals.shown(number);
        let me = self.me.clone();
        self.allowing.start(TimerMode::SingleShot, tunables::ALLOW_WAITS, move || {
            if let Some(app) = me.upgrade() {
                app.card_window.set_ready(true);
            }
        });
    }

    /// Whoever has the keyboard now, it begins anew. Who that is can be asked only when the news is over.
    pub(super) fn card_keyboard_moved(&self) {
        if self.card_shown.get().is_some() {
            self.cover_card();
            later_here(self, App::uncover_card);
        }
    }

    /// The action that was allowed needs its app in front again.
    fn hide_card(&self) {
        // The answer to a card is no sign that the user has gone on to something else.
        self.bar_returns.set(self.bar_returns.get().map(|_| self.desk.user_presses()));
        let has_keyboard = self.desk.has_keyboard(&self.card_window.window().window_handle());
        let _ = self.card_window.hide();
        let front = self.card_front.take();
        if has_keyboard
            && !self.bar_is_open.get()
            && let Some(app) = front
        {
            self.back_to(&app);
        }
    }

    /// Right above the status display.
    pub(super) fn place_card(&self) {
        let Some(area) = self.status_area() else { return };
        let card = frame(self.card_window.window());
        let top = (self.status_top(area) - CARD_GAP - card.height).max(area.y);
        self.card_window.window().set_position(LogicalPosition::new((area.x + (area.width - card.width) / 2.0) as f32, top as f32));
    }
}
