//! Says each step of a task to whoever shows it, with its real result: the verdict of the hand, or what the tool has told.
use super::{Call, Record};
use crate::{
    act::Verdict,
    files::Use,
    tools::Change,
    trace::{Doing, End, Kind, Step},
};
use helios_actions::{Action, Role};
use std::time::Instant;

/// None for what only looks or waits.
fn kind_of(action: &Action, clicked: Option<Role>) -> Option<Kind> {
    Some(match action {
        Action::Click(_) | Action::DoubleClick(_) | Action::RightClick(_) | Action::ClickAt { .. } | Action::ClickSeen(_) | Action::KeepClicking { .. } => {
            Kind::click_on(clicked)
        }
        Action::Type { .. } => Kind::Write,
        Action::Press { .. } | Action::Keypad(_) => Kind::Press,
        Action::Scroll { .. } => Kind::Scroll,
        Action::Drag { .. } | Action::DragAt { .. } | Action::DragSeen { .. } => Kind::Drag,
        Action::Hover(_) => Kind::Point,
        Action::Menu(_) => Kind::Choose,
        Action::OpenApp(_) | Action::OpenPath(_) => Kind::Open,
        Action::Look(_) | Action::Wait { .. } => return None,
    })
}
fn kind_of_call(call: &Call) -> Option<Kind> {
    Some(match call {
        Call::Answer(_) => return None,
        Call::Calculate(_) => Kind::Calculate,
        Call::OpenApp(_) => Kind::Open,
        Call::UseApp(_) => Kind::Use,
        Call::OpenPage(_) => Kind::Page,
        Call::Timer { .. } => Kind::Reminder,
        Call::Remember(_) => Kind::Note,
        Call::Search(_) => Kind::Search,
        Call::Ask(_) | Call::WaitForUser => Kind::Ask,
        Call::Volume(_) => Kind::Volume,
        Call::Pointer(_) => Kind::Point,
        Call::Arrange { .. } => Kind::Window,
        Call::Play(_) => Kind::Play,
        Call::FindFiles { .. } => Kind::Find,
        Call::UseFile { to: Use::Open, .. } => Kind::OpenFile,
        Call::UseFile { to: Use::Show, .. } => Kind::ShowFile,
        Call::UseFile { to: Use::Trash, .. } => Kind::Trash,
        Call::Change(Change::Rename { .. }) => Kind::Rename,
        Call::Change(Change::Move { .. }) => Kind::Move,
        Call::Change(Change::Write { .. } | Change::Music { .. }) => Kind::NewFile,
        Call::Change(Change::Undo) => Kind::Undo,
        Call::ReadPage(_) => Kind::Read,
        Call::Think(_) => Kind::Plan,
        Call::Draw(_) => Kind::Show,
    })
}

impl Record {
    /// `app`: its real name, and only if it is installed.
    pub(super) fn did(&mut self, kind: Kind, app: Option<&str>, end: End) {
        let took = self.since.replace(Instant::now()).map_or_else(Default::default, |since| since.elapsed());
        let app = app.filter(|_| end == End::Worked).map(String::from);
        self.progress.did(Step { kind, app, end, took });
    }

    /// An action in an app. Without a verdict it was broken off.
    /// `clicked`: what sort of thing the click was on, if anybody knows.
    pub(super) fn acted(&mut self, action: &Action, clicked: Option<Role>, verdict: Option<&Verdict>) {
        self.deeds.acted(action, verdict);
        let end = match verdict {
            Some(Verdict::Confirmed | Verdict::Unexpected) => End::Worked,
            Some(Verdict::Declined) => End::Declined,
            _ => End::Failed,
        };
        if let Some(kind) = kind_of(action, clicked) {
            self.did(kind, None, end);
        }
    }

    pub(super) fn used(&mut self, call: &Call, app: Option<&str>, end: End) {
        if let Some(kind) = kind_of_call(call) {
            self.did(kind, app, end);
        }
    }

    pub(super) fn goes(&self, doing: Doing) {
        self.progress.goes(doing);
    }
}
