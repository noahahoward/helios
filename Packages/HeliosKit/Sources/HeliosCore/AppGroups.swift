import Foundation

/// Apps that the risk rules treat in a special way. A missing one only loses the extra rules of its group; the rules about
/// the words on a button apply in every app.
public enum AppGroup: String, CaseIterable, Sendable {
    case mail, messaging, runsCommands, browser, passwords, systemPrompt

    public var bundleIDs: [String] {
        switch self {
        case .mail:
            ["com.apple.mail", "com.microsoft.Outlook", "com.readdle.SparkDesktop", "com.readdle.smartemail-Mac", "com.superhuman.electron",
             "com.mimestream.Mimestream", "org.mozilla.thunderbird", "ch.protonmail.desktop"]
        case .messaging:
            ["com.apple.MobileSMS", "com.tinyspeck.slackmacgap", "com.microsoft.teams2", "com.hnc.Discord", "net.whatsapp.WhatsApp",
             "ru.keepcoder.Telegram", "org.telegram.desktop", "org.whispersystems.signal-desktop", "us.zoom.xos"]
        case .runsCommands:
            ["com.apple.Terminal", "com.apple.ScriptEditor2", "com.apple.Automator", "com.apple.shortcuts", "com.googlecode.iterm2",
             "dev.warp.Warp-Stable", "com.mitchellh.ghostty", "net.kovidgoyal.kitty", "org.alacritty", "com.github.wez.wezterm", "co.zeit.hyper"]
        case .browser:
            ["com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "com.microsoft.edgemac", "com.brave.Browser",
             "company.thebrowser.Browser", "company.thebrowser.dia", "com.operasoftware.Opera", "com.vivaldi.Vivaldi"]
        case .passwords:
            ["com.apple.Passwords", "com.apple.keychainaccess", "com.1password.1password", "com.agilebits.onepassword7", "com.bitwarden.desktop",
             "org.keepassxc.keepassxc"]
        case .systemPrompt:
            ["com.apple.SecurityAgent", "com.apple.LocalAuthentication.UIAgent", "com.apple.UserNotificationCenter", "com.apple.coreservices.uiagent",
             "com.apple.accessibility.universalAccessAuthWarn"]
        }
    }

    private static let byID = Dictionary(uniqueKeysWithValues: allCases.flatMap { group in group.bundleIDs.map { ($0.lowercased(), group) } })

    /// macOS does not tell upper and lower case apart in these identifiers, so neither does this.
    public static func of(_ bundleID: String) -> AppGroup? { byID[bundleID.lowercased()] }
}
