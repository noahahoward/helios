//! Kinds of apps in which the same press means more than elsewhere.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Mail,
    Messaging,
    RunsCommands,
    Browser,
    Passwords,
    /// Windows in which the system itself asks something.
    SystemPrompt,
    Settings,
}

const APPS: &[(Group, &[&str])] = &[
    (
        Group::Mail,
        &[
            "com.apple.mail",
            "com.microsoft.Outlook",
            "com.readdle.SparkDesktop",
            "com.readdle.smartemail-Mac",
            "com.superhuman.electron",
            "com.mimestream.Mimestream",
            "org.mozilla.thunderbird",
            "ch.protonmail.desktop",
        ],
    ),
    (
        Group::Messaging,
        &[
            "com.apple.MobileSMS",
            "com.tinyspeck.slackmacgap",
            "com.microsoft.teams2",
            "com.hnc.Discord",
            "net.whatsapp.WhatsApp",
            "ru.keepcoder.Telegram",
            "org.telegram.desktop",
            "org.whispersystems.signal-desktop",
            "us.zoom.xos",
        ],
    ),
    (
        Group::RunsCommands,
        &[
            "com.apple.Terminal",
            "com.apple.ScriptEditor2",
            "com.apple.Automator",
            "com.apple.shortcuts",
            "com.googlecode.iterm2",
            "dev.warp.Warp-Stable",
            "com.mitchellh.ghostty",
            "net.kovidgoyal.kitty",
            "org.alacritty",
            "com.github.wez.wezterm",
            "co.zeit.hyper",
        ],
    ),
    (
        Group::Browser,
        &[
            "com.apple.Safari",
            "com.google.Chrome",
            "org.mozilla.firefox",
            "com.microsoft.edgemac",
            "com.brave.Browser",
            "company.thebrowser.Browser",
            "company.thebrowser.dia",
            "com.operasoftware.Opera",
            "com.vivaldi.Vivaldi",
        ],
    ),
    (
        Group::Passwords,
        &[
            "com.apple.Passwords",
            "com.apple.keychainaccess",
            "com.1password.1password",
            "com.agilebits.onepassword7",
            "com.bitwarden.desktop",
            "org.keepassxc.keepassxc",
        ],
    ),
    (
        Group::SystemPrompt,
        &[
            "com.apple.SecurityAgent",
            "com.apple.LocalAuthentication.UIAgent",
            "com.apple.UserNotificationCenter",
            "com.apple.coreservices.uiagent",
            "com.apple.accessibility.universalAccessAuthWarn",
        ],
    ),
    (Group::Settings, &["com.apple.systempreferences"]),
];

impl Group {
    /// Upper and lower case do not matter, because macOS does not tell them apart either.
    pub fn of(app: &str) -> Option<Self> {
        APPS.iter().find(|(_, apps)| apps.iter().any(|known| known.eq_ignore_ascii_case(app))).map(|(group, _)| *group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_app_is_in_one_group() {
        let mut all: Vec<_> = APPS.iter().flat_map(|(_, apps)| apps.iter().map(|app| app.to_lowercase())).collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!((all.len(), count), (49, 49));
        assert_eq!(
            (Group::of("com.apple.mail"), Group::of("COM.APPLE.TERMINAL"), Group::of("com.apple.finder")),
            (Some(Group::Mail), Some(Group::RunsCommands), None)
        );
    }
}
