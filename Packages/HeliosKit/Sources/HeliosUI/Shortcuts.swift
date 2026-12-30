import HeliosCore
import HeliosSystem
import Observation

/// The three shortcuts as the user sees them. Tries a key before it is stored, and knows which one does not work.
@Observable final class Shortcuts {
    private(set) var keys: [HotkeyRole: Hotkey] = [:]
    /// Roles without a working key, because another app was faster.
    private(set) var problems: [HotkeyRole: HeliosError] = [:]
    @ObservationIgnored private let center: HotkeyCenter
    @ObservationIgnored private let settings: Settings
    @ObservationIgnored private let pressed: @Sendable (HotkeyRole) -> Void

    /// `pressed` runs on the thread on which macOS reports the key.
    init(center: HotkeyCenter, settings: Settings, pressed: @escaping @Sendable (HotkeyRole) -> Void) {
        self.center = center
        self.settings = settings
        self.pressed = pressed
        for role in HotkeyRole.allCases { keys[role] = settings[Self.setting(role)] }
    }

    static func setting(_ role: HotkeyRole) -> SettingKey<Hotkey> {
        switch role {
        case .summon: .summonShortcut
        case .pause: .pauseShortcut
        case .stop: .stopShortcut
        }
    }

    func start() { for (role, key) in keys { problems[role] = take(key, for: role) } }

    /// Returns what is wrong with the key. Then the one from before stays.
    func change(_ role: HotkeyRole, to key: Hotkey) -> HeliosError? {
        if let problem = take(key, for: role) { return problem }
        problems[role] = nil
        keys[role] = key
        settings[Self.setting(role)] = key
        return nil
    }

    /// The problem to tell first. Without a stop key Helios does not work at all.
    var worst: HeliosError? { problems.max { $0.key.rawValue < $1.key.rawValue }?.value }

    private func take(_ key: Hotkey, for role: HotkeyRole) -> HeliosError? {
        do {
            try center.set(key, for: role, down: { [pressed] in pressed(role) }, up: {})
            return nil
        } catch { return error as? HeliosError ?? HeliosError(.shortcutTaken, subject: key.label) }
    }
}
