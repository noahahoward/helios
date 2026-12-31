//! How phases and permissions look and read.
use crate::Access;
use helios_agent::Phase;
use helios_core::{ErrorCode, Problem, error::ErrorAction, tunables::SHORT_ANSWER};
use helios_platform::{Allowed, Permission};
use helios_screens::{Glow, Line, PermissionRow, Sign};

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
        Phase::Unconfirmed => Glow::Unsure,
        Phase::Reminder(_) => Glow::Rising,
        Phase::Failed(_) => Glow::Failed,
    };
    Line { words: phase.text().into(), glow }
}

pub fn needs_room(phase: &Phase) -> bool {
    matches!(phase, Phase::Done(answer) | Phase::Answering(answer) if answer.chars().count() > SHORT_ANSWER)
}

/// The button of a problem, but only if this version can do what it says.
/// An answer that had to do without the web search offers to install it.
pub fn button(phase: &Phase, misses_search: bool) -> Option<(String, ErrorAction)> {
    let missing = Problem::new(ErrorCode::SearchNotInstalled);
    let problem = match phase {
        Phase::Failed(problem) => problem,
        Phase::Done(_) if misses_search => &missing,
        _ => return None,
    };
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
    );
    works.then_some((button.title, button.action))
}

fn state(what: Permission, allowed: Allowed, apps: &[&str]) -> String {
    match (what, allowed) {
        (_, Allowed::NotNeeded) => "Not needed on this system".into(),
        (_, Allowed::No) => "Not allowed".into(),
        (_, Allowed::Some) if apps.is_empty() => "Allowed for some apps".into(),
        (_, Allowed::Some) => format!("Allowed for some apps ({}{})", apps[..apps.len().min(3)].join(", "), if apps.len() > 3 { ", …" } else { "" }),
        (Permission::Control, Allowed::All) => "Allowed for all apps".into(),
        (_, Allowed::All) => "Allowed".into(),
    }
}

/// The two permissions this version uses. The others join them together with voice.
pub const PERMISSIONS: [Permission; 2] = [Permission::Control, Permission::Screen];

/// `all_wanted` is what the user said on the first page. Only with that is it clear whether single apps are enough.
pub fn permission(what: Permission, access: &Access, all_wanted: bool) -> PermissionRow {
    let (name, why, sign, allowed) = match what {
        Permission::Screen => (
            "See windows",
            "Lets Helios look at a window when its controls cannot be read. Pictures stay in memory and are never saved.",
            Sign::Window,
            access.screen,
        ),
        _ => ("Use apps", "Lets Helios press buttons and type in your apps.", Sign::Cursor, access.control),
    };
    let names: Vec<_> = access.apps().iter().filter(|app| app.is_allowed).map(|app| app.name.as_str()).collect();
    let good = match allowed {
        Allowed::NotNeeded => true,
        Allowed::All => what != Permission::Control || all_wanted,
        Allowed::Some => !all_wanted,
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

#[cfg(test)]
mod tests {
    use super::*;
    use helios_platform::AppId;
    use helios_test::FakePermissions;
    use std::sync::Arc;

    #[test]
    fn long_answers_get_room() {
        assert!(!needs_room(&Phase::Done("ä".repeat(200))) && needs_room(&Phase::Done("a".repeat(201))));
        assert!(!needs_room(&Phase::Saying("a".repeat(500))));
    }

    /// Paused must not look like working, and a doubt not like success.
    #[test]
    fn the_sun_says_what_is_going_on() {
        let glow = |phase| line(&phase).glow;
        assert_eq!([glow(Phase::Thinking), glow(Phase::Paused), glow(Phase::Stopped)], [Glow::Working, Glow::Paused, Glow::Stopped]);
        assert_eq!([glow(Phase::Done(String::new())), glow(Phase::Unconfirmed)], [Glow::Done, Glow::Unsure]);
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
    }
}
