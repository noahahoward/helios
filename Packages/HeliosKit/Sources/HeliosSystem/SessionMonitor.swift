import AppKit
import HeliosCore

/// Holds Helios while the screen is locked, the Mac sleeps or another user is at it. What accessibility says then is wrong,
/// and nobody is there to watch. It stays held after unlocking until somebody presses Continue.
@MainActor public final class SessionMonitor {
    public private(set) var isLocked = false
    private let arbiter: Arbiter
    private var tokens: [(center: NotificationCenter, token: any NSObjectProtocol)] = []

    public init(arbiter: Arbiter) { self.arbiter = arbiter }

    isolated deinit { for (center, token) in tokens { center.removeObserver(token) } }

    public func start() {
        guard tokens.isEmpty else { return }
        let workspace = NSWorkspace.shared.notificationCenter, distributed = DistributedNotificationCenter.default()
        let locks: [(NotificationCenter, Notification.Name, Bool)] = [
            (distributed, .init("com.apple.screenIsLocked"), true), (distributed, .init("com.apple.screenIsUnlocked"), false),
            (workspace, NSWorkspace.willSleepNotification, true), (workspace, NSWorkspace.didWakeNotification, false),
            (workspace, NSWorkspace.sessionDidResignActiveNotification, true), (workspace, NSWorkspace.sessionDidBecomeActiveNotification, false),
        ]
        for (center, name, locked) in locks {
            tokens.append((center, center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                Task { @MainActor in self?.changed(locked: locked) }
            }))
        }
    }

    func changed(locked: Bool) {
        isLocked = locked
        if locked { arbiter.hold(.locked) }
        Log.event("session", ["locked": .flag(locked)])
    }
}
