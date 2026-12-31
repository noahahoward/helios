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
    /// The window shows another computer, so nobody here can tell what a press does.
    Remote,
    Installer,
    /// Whatever is typed or clicked there may start something.
    Launcher,
    /// Dock, control center and the like: they belong to no app and change the whole computer.
    System,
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
            "com.tencent.xinWeChat",
            "jp.naver.line.mac",
            "com.facebook.archon",
            "com.microsoft.teams",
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
            "com.apple.osascript",
            "com.stairways.keyboardmaestro.engine",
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
            "com.apple.SafariTechnologyPreview",
            "com.google.Chrome.beta",
            "com.google.Chrome.dev",
            "com.google.Chrome.canary",
            "org.chromium.Chromium",
            "com.brave.Browser.beta",
            "com.brave.Browser.nightly",
            "com.microsoft.edgemac.Beta",
            "org.mozilla.firefoxdeveloperedition",
            "org.mozilla.nightly",
            "com.duckduckgo.macos.browser",
            "com.kagi.kagimacOS",
            "com.openai.atlas",
            "ai.perplexity.comet",
        ],
    ),
    (
        Group::Passwords,
        &[
            "com.apple.Passwords",
            "com.apple.Passwords.MenuBarExtra",
            "com.1password.1password.helper",
            "com.1password.1password.helper.GPU",
            "com.1password.1password.helper.Renderer",
            "com.1password.1password.helper.Plugin",
            "com.1password.1password.autofill-extension",
            "com.1password.1password-launcher",
            "2BUA8C4S2C.com.1password.browser-helper",
            "com.bitwarden.desktop.helper",
            "com.bitwarden.desktop.autofill-extension",
            "com.nordsec.nordpass",
            "com.nordsec.nordpass.safari.extension",
            "me.proton.pass.electron",
            "me.proton.pass.electron.xpcservice",
            "com.keepersecurity.passwordmanager",
            "in.sinew.Enpass-Desktop",
            "com.hicknhacksoftware.MacPass",
            "com.maxgoedjen.Secretive.Host",
            "com.maxgoedjen.Secretive.SecretAgent",
            "com.yubico.yubioath",
            "io.ente.auth.mac",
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
    (
        Group::Remote,
        &[
            "com.apple.ScreenSharing",
            "com.apple.RemoteDesktop",
            "com.microsoft.rdc.macos",
            "com.teamviewer.TeamViewer",
            "com.philandro.anydesk",
            "com.parallels.desktop.console",
            "com.vmware.fusion",
            "com.utmapp.UTM",
        ],
    ),
    (Group::Launcher, &["com.apple.Spotlight", "com.raycast.macos", "com.runningwithcrayons.Alfred"]),
    (Group::Installer, &["com.apple.installer", "com.apple.appstore.SoftwareUpdate"]),
    (Group::System, &["com.apple.dock", "com.apple.MenuBarAgent", "com.apple.controlcenter", "com.apple.systemuiserver", "com.apple.notificationcenterui"]),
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
        assert_eq!(all.len(), count);
        assert_eq!(
            (Group::of("com.apple.mail"), Group::of("COM.APPLE.TERMINAL"), Group::of("com.apple.finder")),
            (Some(Group::Mail), Some(Group::RunsCommands), None)
        );
    }
}
