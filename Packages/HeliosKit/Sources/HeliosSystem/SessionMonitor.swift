import AppKit
import HeliosCore

/// Holds Helios while the screen is locked, the Mac sleeps or another user is at it. What accessibility says then is wrong,
/// and nobody is there to watch. It stays held after unlocking until somebody presses Continue.
@MainActor public final class SessionMonitor {
    enum Cause: CaseIterable { case screenLocked, asleep, otherUser }
    private var causes: Set<Cause> = []
    public var isLocked: Bool { !causes.isEmpty }
    private let arbiter: Arbiter
    private var tokens: [(center: NotificationCenter, token: any NSObjectProtocol)] = []

    public init(arbiter: Arbiter) { self.arbiter = arbiter }

    isolated deinit { for (center, token) in tokens { center.removeObserver(token) } }

    public func start() {
        guard tokens.isEmpty else { return }
        let workspace = NSWorkspace.shared.notificationCenter, distributed = DistributedNotificationCenter.default()
        let news: [(NotificationCenter, Notification.Name, Cause, Bool)] = [
            (distributed, .init("com.apple.screenIsLocked"), .screenLocked, true), (distributed, .init("com.apple.screenIsUnlocked"), .screenLocked, false),
            (workspace, NSWorkspace.willSleepNotification, .asleep, true), (workspace, NSWorkspace.didWakeNotification, .asleep, false),
            (workspace, NSWorkspace.sessionDidResignActiveNotification, .otherUser, true), (workspace, NSWorkspace.sessionDidBecomeActiveNotification, .otherUser, false),
        ]
        for (center, name, cause, active) in news {
            tokens.append((center, center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                Task { @MainActor in self?.changed(cause, active) }
            }))
        }
        // The news only tell what changes from now on.
        look(at: CGSessionCopyCurrentDictionary() as? [String: Any])
    }

    /// What macOS says about the session right now. If it says nothing, nobody is at this Mac as far as Helios knows.
    func look(at session: [String: Any]?) {
        changed(.screenLocked, session?["CGSSessionScreenIsLocked"] as? Bool ?? (session == nil))
        changed(.otherUser, !(session?[kCGSessionOnConsoleKey as String] as? Bool ?? false))
    }

    func changed(_ cause: Cause, _ active: Bool) {
        let before = isLocked
        if active { causes.insert(cause) } else { causes.remove(cause) }
        if isLocked || before { arbiter.session(isLocked: isLocked) }
        if isLocked != before { Log.event("session", ["locked": .flag(isLocked)]) }
    }
}
