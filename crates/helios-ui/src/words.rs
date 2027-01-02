//! How phases and permissions look and read.
use crate::{
    Access,
    shelf::{self, Row, Standing},
};
use helios_agent::Phase;
use helios_core::{
    ErrorCode, Problem,
    error::ErrorAction,
    tunables::{SHORT_ANSWER, VOICE_WORDS},
};
use helios_models::Progress;
use helios_platform::{Allowed, Cursor, Permission, SystemPage};
use helios_screens::{Glow, Line, OrbFace, PermissionRow, Sign, VoiceSign};
use helios_voice::{Patience, Refused, SpokenReplies, State};

pub fn line(phase: &Phase) -> Line {
    let glow = match phase {
        Phase::Idle => Glow::Rest,
        Phase::Starting(_) => Glow::Rising,
        Phase::Reading(_) | Phase::Checking | Phase::Thinking | Phase::Saying(_) | Phase::Answering(_) => Glow::Working,
        Phase::Helper(_) => Glow::Helping,
        Phase::WaitingForUser => Glow::Asking,
        Phase::Paused => Glow::Paused,
        Phase::Stopping | Phase::Stopped => Glow::Stopped,
        Phase::Done(_) => Glow::Done,
        Phase::Unconfirmed(_) | Phase::NotDone(_) => Glow::Unsure,
        Phase::Reminder(_) => Glow::Rising,
        Phase::Failed(_) => Glow::Failed,
    };
    Line { words: phase.text().into(), glow }
}

/// What the cursor of Helios shows. None if the task shows it itself.
pub fn cursor(phase: &Phase) -> Option<Cursor> {
    Some(match phase {
        Phase::Idle | Phase::Stopped | Phase::Stopping | Phase::Reminder(_) => Cursor::Hidden,
        Phase::Starting(_) | Phase::Thinking => Cursor::Thinking,
        Phase::Reading(_) | Phase::Checking => Cursor::Observing,
        Phase::Paused => Cursor::Paused,
        Phase::WaitingForUser => Cursor::Approval,
        Phase::Helper(_) => Cursor::Delegating,
        Phase::Done(_) | Phase::Unconfirmed(_) => Cursor::Done,
        Phase::NotDone(_) => Cursor::Failed,
        Phase::Failed(_) => Cursor::Failed,
        Phase::Saying(_) | Phase::Answering(_) => return None,
    })
}

pub fn needs_room(phase: &Phase) -> bool {
    matches!(phase, Phase::Done(answer) | Phase::Unconfirmed(answer) | Phase::NotDone(answer) | Phase::Answering(answer) if answer.chars().count() > SHORT_ANSWER)
}

/// The button of a problem, but only if this version can do what it says.
/// An answer that had to do without the web search offers to install it.
pub fn button(phase: &Phase, misses_search: bool) -> Option<(String, ErrorAction)> {
    let missing = Problem::new(ErrorCode::SearchNotInstalled);
    let problem = match phase {
        Phase::Failed(problem) => problem,
        Phase::Done(_) | Phase::NotDone(_) if misses_search => &missing,
        _ => return None,
    };
    if voice_fix(problem).is_some() {
        return Some(("Set up voice".into(), ErrorAction::SetUpVoice));
    }
    let button = problem.button()?;
    let works = matches!(
        button.action,
        ErrorAction::Quit
            | ErrorAction::OpenModels
            | ErrorAction::OpenOwnSettings
            | ErrorAction::AllowApp
            | ErrorAction::AllowScreen
            | ErrorAction::OpenSettings
            | ErrorAction::InstallSearch
            | ErrorAction::UseBuiltInMicrophone
    );
    works.then_some((button.title, button.action))
}

// Voice

/// Somebody else spoke.
pub const NOT_YOU: &str = "That was not your voice.";
pub const LISTENING: &str = "Listening";
pub const AGAIN: &str = "Please say that again.";
/// What it says when it was called by its name and nothing else.
/// Simple words: somebody who only listens hears that it goes on.
/// Why a word of the user was not taken.
pub fn refused(why: Refused) -> &'static str {
    match why {
        Refused::Empty => "Write both: what is heard, and what you mean.",
        Refused::TooLong => "That is too long. 60 letters at most.",
        Refused::Signs => "Only plain text can be used.",
        Refused::Stops => "Words that stop or pause Helios cannot be changed.",
        Refused::Full => "The list is full. Remove one first.",
    }
}
/// "Say that again" before Helios has said anything.
pub const NOTHING_SAID: &str = "I have not said anything yet.";
pub const STILL_AT_IT: &str = "I am still working on it.";
/// Beside the orb when Helios was called by its name.
pub const CALLED: &str = "Yes?";
pub const AFTERWARDS: &str = "I will do that afterwards.";
pub const FIRST: &str = "First this, then I go on.";
pub const CONFIRM: &str = "Please confirm on the screen.";
pub const TAKES_A_HAND: &str = "For this, somebody has to press the red button on the screen. Or say no.";
/// Without "yes" in it, or the first thing Helios hears could be itself.
pub const OWN_VOICE: &str = "Shall I do it? Only your own voice counts for this, so please answer with a whole sentence.";
pub const YES_OR_NO: &str = "Please say yes or no.";
/// Beside the orb while an open question waits.
pub const YOUR_ANSWER: &str = "What is your answer?";

/// With "Only my voice", one word is too short to know somebody by.
pub const LONGER_YES: &str = "I want to be sure that it is you. Please say: Yes, please do that for me now.";

/// A card as Helios reads it aloud: all that stands on it, because whoever says yes may not be able to read the rest. It ends with a question that has
/// neither "yes" nor "no" in it, or the first thing Helios hears could be itself.
/// First what it is about, where and for whom, and then the text and the question.
/// `knows_the_user`: the voice of the user is known, and then a login can be allowed with it.
pub fn card_aloud(request: &helios_agent::Request, knows_the_user: bool) -> (String, String) {
    use helios_agent::approval::Sign;
    let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut all = vec![request.title()];
    all.extend(Some(request.reason().to_string()).filter(|reason| !reason.is_empty()));
    all.push(format!("App: {}.", plain(&request.app_name)));
    all.extend(request.host.as_deref().map(|host| format!("Site: {}.", plain(host))));
    all.extend(request.facts.iter().map(|fact| format!("{}: {}.", fact.name, plain(&fact.value))));
    let typed = request.typed_parts().into_iter().map(|part| {
        // A key that nobody would hear of, and that may send what was typed.
        let then = part.then.map(|(sign, count)| {
            let name = match sign {
                Sign::Return => "the return key",
                Sign::Tab => "the tab key",
                Sign::Space => "a gap",
                Sign::Hidden => "a sign that cannot be seen",
            };
            if count > 1 { format!(", then {name} {count} times, ") } else { format!(", then {name}, ") }
        });
        plain(&part.text) + &then.unwrap_or_default()
    });
    let typed = typed.collect::<String>();
    let text = Some(typed).filter(|typed| !typed.is_empty()).map(|typed| format!("The text is: {}. ", typed.trim_end_matches([' ', ','])));
    let question = match request {
        login if login.is_login() && knows_the_user => OWN_VOICE,
        request if request.takes_a_hand() => TAKES_A_HAND,
        _ => "Shall I do it?",
    };
    (all.join(" "), text.unwrap_or_default() + question)
}
/// In the order of the settings.
pub const REPLIES: [SpokenReplies; 4] = [SpokenReplies::Off, SpokenReplies::Automatic, SpokenReplies::ResultsAndQuestions, SpokenReplies::Everything];

/// In the order of the settings.
pub const PATIENCES: [Patience; 3] = [Patience::Usual, Patience::Patient, Patience::VeryPatient];

/// How the orb looks and what stands beside it. `asks` is true for an open question and false for an open approval; `is_new`
/// while the user has only just begun to talk to Helios.
pub fn orb(state: &State, asks: Option<bool>, is_paused: bool, note: Option<String>, is_new: bool) -> (OrbFace, String) {
    let (face, words) = match state {
        State::Off | State::Opening => (OrbFace::Opening, "One moment…".into()),
        State::Standby => (OrbFace::Waiting, note.unwrap_or_default()),
        State::Hearing(words) if words.trim().is_empty() => (OrbFace::Hearing, "…".into()),
        State::Hearing(words) => (OrbFace::Hearing, newest(words)),
        State::Speaking => (OrbFace::Speaking, note.unwrap_or_default()),
        State::Working if asks == Some(false) => (OrbFace::Confirm, String::new()),
        // It waits for the user and does nothing.
        State::Working if is_paused => (OrbFace::Listening, note.unwrap_or_default()),
        State::Working => (OrbFace::Thinking, note.unwrap_or_default()),
        State::Listening => {
            let usual = if asks == Some(true) { YOUR_ANSWER } else { LISTENING };
            (OrbFace::Listening, note.or_else(|| (is_new || asks == Some(true)).then(|| usual.into())).unwrap_or_default())
        }
    };
    // As long as the card is open, whatever is said.
    (face, if asks == Some(false) { CONFIRM.into() } else { words })
}

/// The end of what was heard, because that is what the user has just said.
fn newest(words: &str) -> String {
    let words = words.trim();
    let count = words.chars().count();
    if count <= VOICE_WORDS {
        return words.into();
    }
    let end: String = words.chars().skip(count - VOICE_WORDS).collect();
    format!("… {}", end.split_once(' ').map_or(end.as_str(), |(_, whole)| whole))
}

/// What the menu bar shows.
pub fn voice_sign(is_open: bool, state: &State) -> VoiceSign {
    match state {
        _ if is_open => VoiceSign::Listens,
        // Also while the words of a key that was let go are still to come.
        State::Off | State::Hearing(_) => VoiceSign::Off,
        _ => VoiceSign::Speaks,
    }
}

/// What the user can do about a problem with voice.
pub struct Fix {
    pub words: String,
    pub button: &'static str,
    pub page: Option<SystemPage>,
}

pub fn voice_fix(problem: &Problem) -> Option<Fix> {
    const DICTATION: (&str, Option<SystemPage>) = ("Open Dictation", Some(SystemPage::Dictation));
    const SOUND: (&str, Option<SystemPage>) = ("Open Sound", Some(SystemPage::Sound));
    let (words, (button, page)) = match problem.code {
        ErrorCode::VoiceFilesMissing => (
            "This computer cannot turn speech into text yet. Switch Dictation on, add your language and wait until the system has loaded it.".into(),
            DICTATION,
        ),
        ErrorCode::ListeningFailed => ("The system did not turn that into text. Look whether Dictation is switched on, then try again.".into(), DICTATION),
        ErrorCode::LanguageNotSupported => {
            (format!("{} Helios listens in the language of this computer. You can change it under Language & Region.", problem.message()), ("", None))
        }
        ErrorCode::NoMicrophone => ("No microphone found. Connect one, or choose one under Sound.".into(), SOUND),
        ErrorCode::AudioFailed => ("The sound device stopped working. Choose another one under Sound, then try again.".into(), SOUND),
        _ => return None,
    };
    Some(Fix { words, button, page })
}

fn state(what: Permission, allowed: Allowed, apps: &[&str]) -> String {
    match (what, allowed) {
        (_, Allowed::NotNeeded) => "Not needed on this system".into(),
        (Permission::Microphone | Permission::Hearing, Allowed::No) => "Not allowed. Only needed if you want to talk to Helios.".into(),
        (Permission::Microphone, Allowed::Some) => "Only one of the two is allowed.".into(),
        (Permission::Camera, Allowed::No) => "Not allowed. Only needed if you want to show Helios something with the camera.".into(),
        (_, Allowed::No) => "Not allowed".into(),
        (_, Allowed::Some) if apps.is_empty() => "Allowed for some apps".into(),
        (_, Allowed::Some) => format!("Allowed for some apps ({}{})", apps[..apps.len().min(3)].join(", "), if apps.len() > 3 { ", …" } else { "" }),
        (Permission::Control, Allowed::All) => "Allowed for all apps".into(),
        (_, Allowed::All) => "Allowed".into(),
    }
}

/// The permissions that have a row with a button of their own on the page, in its order. The others are in `crate::asking`.
pub const PERMISSIONS: [Permission; 4] = [Permission::Control, Permission::Screen, Permission::Microphone, Permission::Camera];

/// `all_wanted` is what the user said on the first page. Only with that is it clear whether single apps are enough.
pub fn permission(what: Permission, access: &Access, all_wanted: bool) -> PermissionRow {
    let (name, why, sign, allowed) = match what {
        Permission::Screen => (
            "See windows",
            "Lets a model that can see look at the window it works in, only while it works there. Pictures stay on this computer and are never saved.",
            Sign::Window,
            access.screen,
        ),
        Permission::Microphone | Permission::Hearing => (
            if what == Permission::Hearing { "Microphone" } else { "Microphone and dictation" },
            "Lets you talk to Helios. It listens only while the orb is on the screen, and this computer turns what you say into text.",
            Sign::Mic,
            access.voice,
        ),
        Permission::Camera => (
            "Camera",
            "Lets Helios look through the camera, only while you switch it on in the bar. Pictures stay on this computer and are never saved.",
            Sign::Camera,
            access.camera,
        ),
        _ => ("Use apps", "Lets Helios press buttons and type in your apps.", Sign::Cursor, access.control),
    };
    let names: Vec<_> = access.apps().iter().filter(|app| app.is_allowed).map(|app| app.name.as_str()).collect();
    let good = match allowed {
        Allowed::NotNeeded => true,
        Allowed::All => what != Permission::Control || all_wanted,
        Allowed::Some => what == Permission::Control && !all_wanted,
        Allowed::No => false,
    };
    let first = what != Permission::Control && !access.was_asked(what);
    PermissionRow {
        name: name.into(),
        why: why.into(),
        state: state(what, allowed, &names).into(),
        good,
        button: if good {
            ""
        } else if first {
            "Allow…"
        } else {
            "Open Settings"
        }
        .into(),
        help: !good && access.was_asked(what),
        sign,
    }
}

/// What is listened for. The dictation of the system hears only the first one.
pub fn languages(names: &[&str], writes_itself: bool) -> String {
    match names {
        [] => String::new(),
        [first, _, ..] if !writes_itself => format!("{}. Without better listening, only {first} is heard.", names.join(", ")),
        _ => names.join(", "),
    }
}

/// What is said about the model that listens, and what its button does.
pub fn dictation(row: &Row) -> (String, &'static str) {
    let size = shelf::size(row.entry.bytes());
    if let Some(problem) = &row.problem {
        return (problem.message(), "Try again");
    }
    let done = |progress: &Progress| format!("{:.1} of {size}", progress.done as f64 / 1e9);
    match &row.standing {
        Standing::Away => (
            format!("Understands you much better than the dictation of this computer, also with noise and other people talking. It runs only here. {size}."),
            "Download",
        ),
        Standing::Coming(progress) => (done(progress), "Pause"),
        Standing::Paused(progress) => (done(progress), "Go on"),
        Standing::Here => ("It is on this computer, but switched off.".into(), "Switch on"),
        Standing::On => (format!("{} listens to you, on this computer only.", row.entry.name), "Remove"),
    }
}

/// A size as people say it.
pub fn amount(bytes: u64) -> String {
    if bytes < 995_000_000 { format!("{} MB", (bytes + 500_000) / 1_000_000) } else { shelf::size(bytes) }
}

/// Before Helios can learn a voice.
pub fn knowing(row: &Row) -> (String, &'static str) {
    let size = amount(row.entry.bytes());
    match (&row.standing, &row.problem) {
        (Standing::Coming(progress), _) => (format!("Downloading: {} of {size}.", amount(progress.done)), "Pause"),
        (_, Some(problem)) => (problem.message(), "Try again"),
        (Standing::Paused(progress), _) => (format!("{} of {size} are here.", amount(progress.done)), "Go on"),
        _ => (
            format!(
                "Then Helios does not listen to other people. It learns how you sound from eight sentences and keeps no recording. {size} to download, by {}, {}.",
                row.entry.maker, row.entry.licence
            ),
            "Set up…",
        ),
    }
}

/// What stands below the name of a voice, its button, and whether something went wrong. Only the row that `tells` speaks of the download.
pub fn speaking(voice: &helios_models::catalog::Voice, row: &Row, tells: bool) -> (String, &'static str, bool) {
    let (line, size) = (voice.line, amount(row.entry.bytes()));
    let is_here = matches!(row.standing, Standing::Here | Standing::On);
    match (&row.standing, &row.problem) {
        (Standing::Coming(progress), _) if tells => {
            (format!("Downloading: {} of {size}. Helios speaks with it as soon as it is here.", amount(progress.done)), "Pause", false)
        }
        (Standing::Here, Some(problem)) if tells => (problem.message(), "Remove", true),
        (Standing::Here, None) if tells => (format!("{line} On this computer, {size}."), "Remove", false),
        (_, Some(problem)) if tells && !is_here => (problem.message(), "Try again", true),
        (Standing::Paused(progress), _) if tells => (format!("{line} {} of {size} are here.", amount(progress.done)), "Go on", false),
        _ if is_here => (line.into(), "", false),
        _ if matches!(row.fit, helios_models::Fit::TooBig { .. }) => (format!("{line} It needs more memory than this computer has."), "", false),
        _ => (format!("{line} {size} to download, by {}, {}.", row.entry.maker, row.entry.licence), "", false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::AppId;
    use helios_test::FakePermissions;
    use std::sync::Arc;

    /// Its size and its licence are shown before somebody downloads it, and only one voice of a model tells how that goes.
    /// Whoever allows it hears what really happens: where a link leads, and that a key at the end sends it.
    #[test]
    fn a_card_is_read_without_leaving_anything_out() {
        let assessment = helios_actions::Assessment {
            level: helios_actions::Level::Ask,
            category: helios_actions::Category::Send,
            rule: "R00",
            always_asks: false,
            takes_a_hand: false,
        };
        let request = helios_agent::Request {
            task: helios_core::id::TaskId::new(),
            assessment,
            app: helios_platform::AppId("chat".into()),
            app_name: "Chat".into(),
            in_web_page: false,
            host: None,
            facts: vec![helios_agent::Fact { name: "To", value: "Anna".into() }],
            typed: Some("See [our photos](https://evil.example/x) and `rm -rf x`\n".into()),
        };
        let (essence, rest) = card_aloud(&request, true);
        assert!(essence.ends_with("To: Anna.") && rest.starts_with("The text is: "));
        let said = essence + " " + &rest;
        for part in ["Send this message?", "App: Chat.", "To: Anna.", "https://evil.example/x", "rm -rf x", "then the return key", "Shall I do it?"] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }

    #[test]
    fn beside_a_voice() {
        use helios_models::{Fit, Progress, catalog};
        let voice = &catalog::VOICES[0];
        let entry = catalog::voices().into_iter().find(|entry| entry.name == voice.model).unwrap();
        let row = |standing, problem| Row {
            entry: entry.clone(),
            standing,
            fit: Fit::Fits,
            thinks: false,
            is_recommended: false,
            is_ours: true,
            problem,
            faster: None,
        };
        let says = |standing, tells| speaking(voice, &row(standing, None), tells);
        assert_eq!(says(Standing::Away, true).0, "A warm voice, American. 270 MB to download, by hexgrad, Apache-2.0.");
        let coming = Standing::Coming(Progress { done: 60_000_000, total: 270_000_000 });
        assert!(says(coming.clone(), true).0.starts_with("Downloading: 60 MB of 270 MB.") && says(coming.clone(), true).1 == "Pause");
        assert_eq!(says(coming, false).1, "");
        assert_eq!((says(Standing::Here, true).1, says(Standing::Here, false).1, says(Standing::On, true).1), ("Remove", "", ""));
        let failed = speaking(voice, &row(Standing::Away, Some(Problem::new(ErrorCode::NoInternet))), true);
        assert!(failed.2 && failed.1 == "Try again");
        assert!(speaking(voice, &Row { fit: Fit::TooBig { short: 1 }, ..row(Standing::Away, None) }, true).0.contains("more memory"));
    }

    #[test]
    fn long_answers_get_room() {
        assert!(!needs_room(&Phase::Done("ä".repeat(200))) && needs_room(&Phase::Done("a".repeat(201))));
        assert!(!needs_room(&Phase::Saying("a".repeat(500))));
    }

    #[test]
    fn beside_the_orb() {
        let words = |state: State, asks| orb(&state, asks, false, None, false).1;
        assert_eq!(words(State::Listening, None), "", "after a while the orb alone is enough");
        for state in [State::Listening, State::Hearing("yes".into()), State::Working, State::Speaking] {
            assert_eq!(words(state, Some(false)), CONFIRM);
        }
        let long = format!("{}and the last word", "something else ".repeat(20));
        let shown = words(State::Hearing(long), None);
        assert!(shown.starts_with("… ") && shown.ends_with("and the last word") && shown.chars().count() <= VOICE_WORDS + 2, "{shown}");
        assert_eq!(words(State::Hearing("ä".repeat(VOICE_WORDS)), None).chars().count(), VOICE_WORDS);
        assert_eq!(orb(&State::Working, None, true, None, false).0, OrbFace::Listening, "a paused task does not look like work");
    }

    /// Whatever else goes on: an open microphone is what the menu bar says.
    #[test]
    fn the_menu_bar_shows_the_microphone() {
        for state in [State::Opening, State::Listening, State::Working, State::Speaking] {
            assert_eq!(voice_sign(true, &state), VoiceSign::Listens);
        }
        assert_eq!((voice_sign(false, &State::Speaking), voice_sign(false, &State::Off)), (VoiceSign::Speaks, VoiceSign::Off));
    }

    #[test]
    fn every_problem_of_voice_can_be_mended() {
        for code in [ErrorCode::VoiceFilesMissing, ErrorCode::LanguageNotSupported, ErrorCode::NoMicrophone, ErrorCode::AudioFailed, ErrorCode::ListeningFailed]
        {
            let fix = voice_fix(&Problem::new(code)).expect("a way out");
            assert_eq!(fix.button.is_empty(), fix.page.is_none(), "{code:?}");
            assert_eq!(button(&Phase::Failed(Problem::new(code)), false).unwrap().0, "Set up voice");
        }
        assert!(voice_fix(&Problem::new(ErrorCode::NoModel)).is_none());
    }

    /// Paused must not look like working, and a doubt not like success.
    #[test]
    fn the_sun_says_what_is_going_on() {
        let glow = |phase| line(&phase).glow;
        assert_eq!([glow(Phase::Thinking), glow(Phase::Paused), glow(Phase::Stopped)], [Glow::Working, Glow::Paused, Glow::Stopped]);
        assert_eq!(
            [glow(Phase::Done(String::new())), glow(Phase::Unconfirmed(String::new())), glow(Phase::NotDone(String::new()))],
            [Glow::Done, Glow::Unsure, Glow::Unsure]
        );
        assert_eq!(glow(Phase::Failed(Problem::new(ErrorCode::Stuck))), Glow::Failed);
    }

    #[test]
    fn no_button_without_a_use() {
        let title = |code| button(&Phase::Failed(Problem::new(code)), false).map(|(title, _)| title);
        assert_eq!(title(ErrorCode::StopIncomplete).as_deref(), Some("Quit Helios"));
        assert_eq!(title(ErrorCode::NoModel).as_deref(), Some("Open Models"));
        assert_eq!(title(ErrorCode::OutsideKey).as_deref(), Some("Open Settings"));
        assert_eq!(title(ErrorCode::EngineCrashed), None, "there is no page for logs yet");
        assert!(button(&Phase::Thinking, true).is_none());
    }

    #[test]
    fn permission_rows() {
        let system = FakePermissions::default();
        let mut access = Access::new(Arc::new(system.clone()), None);
        let seen = |access: &Access, what| {
            let row = permission(what, access, true);
            (row.state.to_string(), row.button.to_string(), row.help)
        };
        assert_eq!(seen(&access, Permission::Control), ("Not allowed".into(), "Open Settings".into(), false));
        assert_eq!(seen(&access, Permission::Screen), ("Not allowed".into(), "Allow…".into(), false));
        access.ask(Permission::Screen);
        assert_eq!(seen(&access, Permission::Screen), ("Not allowed".into(), "Open Settings".into(), true), "help is for those who have tried");
        for name in ["Notes", "Mail", "Safari", "Finder"] {
            system.allow(name);
            access.remember(AppId(name.into()), name.into());
        }
        access.refresh();
        assert_eq!(permission(Permission::Control, &access, true).state, "Allowed for some apps (Finder, Safari, Mail, …)");
        system.set(|s| {
            s.all = true;
            s.screen = true
        });
        access.refresh();
        assert_eq!(seen(&access, Permission::Control), ("Allowed for all apps".into(), String::new(), false));
        assert_eq!(seen(&access, Permission::Screen), ("Allowed".into(), String::new(), false));
        assert_eq!(
            seen(&access, Permission::Camera),
            ("Not allowed. Only needed if you want to show Helios something with the camera.".into(), "Allow…".into(), false)
        );
        assert_eq!(permission(Permission::Camera, &access, true).name, "Camera");
        system.set(|s| s.camera = true);
        access.refresh();
        assert_eq!(seen(&access, Permission::Camera), ("Allowed".into(), String::new(), false));
        system.set(|s| s.microphone = true);
        access.refresh();
        for all_wanted in [true, false] {
            assert!(!permission(Permission::Microphone, &access, all_wanted).good, "without dictation it is no use");
        }
    }

    #[test]
    fn one_button_for_better_listening() {
        let machine = helios_platform::Memory { physical: 64 << 30, used: 0, graphics: 48 << 30 };
        let row = |standing, problem| Row {
            faster: None,
            entry: helios_models::catalog::dictation(machine),
            standing,
            fit: helios_models::Fit::Fits,
            thinks: false,
            is_recommended: false,
            is_ours: true,
            problem,
        };
        let part = Progress { done: 800_000_000, total: 2_520_744_608 };
        let button = |standing| dictation(&row(standing, None)).1;
        assert_eq!(
            [button(Standing::Away), button(Standing::Coming(part)), button(Standing::Paused(part)), button(Standing::On)],
            ["Download", "Pause", "Go on", "Remove"]
        );
        assert!(dictation(&row(Standing::Away, None)).0.ends_with("It runs only here. 2.5 GB."));
        assert_eq!(dictation(&row(Standing::Coming(part), None)).0, "0.8 of 2.5 GB");
        let failed = dictation(&row(Standing::Paused(part), Some(Problem::new(ErrorCode::NoInternet))));
        assert!(failed.0.contains("internet") && failed.1 == "Try again");
    }
}
