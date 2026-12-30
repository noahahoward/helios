import AppKit

/// Keeps the map of the displays up to date and tells who needs to know.
@MainActor public final class DisplayWatcher {
    public private(set) var map = DisplayMap.current()
    private var handlers: [@MainActor (DisplayMap) -> Void] = []
    private var token: (any NSObjectProtocol)?

    public init() {
        token = NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.update() }
        }
    }

    isolated deinit { if let token { NotificationCenter.default.removeObserver(token) } }

    /// Called with the new map after every change, for as long as this object lives.
    public func onChange(_ handler: @escaping @MainActor (DisplayMap) -> Void) { handlers.append(handler) }

    private func update() {
        let now = DisplayMap.current()
        guard now != map else { return }                       // macOS also says so when only the Dock moved
        map = now
        for handler in handlers { handler(now) }
    }
}
