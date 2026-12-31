//! Taking Helios off this computer, from the settings. The script that does it is `uninstall.sh`, which comes along inside the app. It
//! lives on after Helios, asks nothing, and gets only the words the user has said yes to.
use super::*;
use helios_screens::Leaving;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Nobody is there any more to say what went wrong. So the script writes it down, and what could not be removed is shown as a text.
const AND_TELL: &str = r#"log=$(mktemp "${TMPDIR:-/tmp}/helios-uninstall.XXXXXX") || log=/dev/null
if HELIOS_UNINSTALL_LOG="$log" /bin/bash "$0" "$@" > "$log" 2>&1; then rm -f "$log"; else open -e "$log"; fi"#;

pub struct Leaver {
    pub script: PathBuf,
    /// This copy of Helios, wherever it lies.
    pub app: PathBuf,
    pub models: PathBuf,
}

/// How much is in a folder. What cannot be read counts as nothing.
fn weighs(folder: &Path) -> u64 {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter_map(|entry| Some((entry.path(), entry.metadata().ok()?))).map(|(path, facts)| if facts.is_dir() { weighs(&path) } else { facts.len() }).sum()
}

impl Leaver {
    fn go(&self, words: &[&str]) -> std::io::Result<()> {
        let folder = self.app.parent().unwrap_or(&self.app);
        let mut program = Command::new("/bin/bash");
        program.arg("-c").arg(AND_TELL).arg(&self.script).args(words).env("HELIOS_OUT", folder);
        program.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // It ends Helios, and must not end with it.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut program, 0);
        program.spawn().map(|_| ())
    }
}

impl App {
    pub(super) fn connect_leaving(&self, window: &SettingsWindow) {
        let me = self.me.clone();
        window.global::<Leaving>().on_look(move || {
            if let Some(app) = me.upgrade() {
                app.weigh_models();
            }
        });
        window.global::<Leaving>().set_possible(self.leaver.is_some());
        let me = self.me.clone();
        window.global::<Leaving>().on_go(move |data, models| {
            if let Some(app) = me.upgrade() {
                app.remove_helios(data, models);
            }
        });
    }

    fn weigh_models(&self) {
        if let (Some(leaver), Some(window)) = (&self.leaver, &self.windows.borrow().settings) {
            window.global::<Leaving>().set_models_size(words::amount(weighs(&leaver.models)).into());
        }
    }

    pub(super) fn remove_helios(&self, data: bool, models: bool) {
        let Some(leaver) = &self.leaver else { return };
        let goes = match (data, models) {
            (false, false) => "Your settings, your history and the downloaded models stay, for the next time you install it.",
            (true, false) => {
                "Your settings, your history and everything Helios has learned are deleted and cannot be brought back. The downloaded models stay."
            }
            (false, true) => "The downloaded models are deleted. Your settings and your history stay, for the next time you install it.",
            (true, true) => "Your settings, your history, everything Helios has learned and the downloaded models are deleted and cannot be brought back.",
        };
        if !self.ask(|desk| desk.confirm("Remove Helios from this computer?", goes, "Remove Helios")) {
            return;
        }
        let words: Vec<_> = ["--yes"].into_iter().chain(data.then_some("--data")).chain(models.then_some("--models")).collect();
        let problem = leaver.go(&words).err().map(|problem| format!("It could not be started: {problem}"));
        if let Some(window) = &self.windows.borrow().settings {
            let leaving = window.global::<Leaving>();
            leaving.set_goes(problem.is_none());
            leaving.set_problem(problem.unwrap_or_default().into());
        }
    }
}
