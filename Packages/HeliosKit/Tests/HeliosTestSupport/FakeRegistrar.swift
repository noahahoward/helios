import HeliosCore
@testable import HeliosSystem

/// Stands in for macOS' list of shortcuts. Like macOS it gives a key only once.
@MainActor public final class FakeRegistrar: HotkeyRegistering {
    public var active: [UInt32: Hotkey] = [:]
    /// Keys that belong to other apps.
    public var taken: Set<Hotkey> = []
    public init() {}

    public func register(_ key: Hotkey, id: UInt32) -> Bool {
        guard !taken.contains(key), !active.values.contains(key) else { return false }
        active[id] = key
        return true
    }
    public func unregister(id: UInt32) { active[id] = nil }

    public func press(_ key: Hotkey) { for (id, other) in active where other == key { HotkeyTable.fire(id: id, down: true) } }
    public func release(_ key: Hotkey) { for (id, other) in active where other == key { HotkeyTable.fire(id: id, down: false) } }
}
