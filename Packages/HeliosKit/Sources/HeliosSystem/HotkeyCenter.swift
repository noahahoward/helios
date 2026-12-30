import Carbon.HIToolbox
import HeliosCore
import Synchronization

/// macOS' list of shortcuts. CarbonRegistrar is the real one.
@MainActor protocol HotkeyRegistering {
    /// false if the key is taken, by another app or by Helios itself.
    func register(_ key: Hotkey, id: UInt32) -> Bool
    func unregister(id: UInt32)
}

/// What to run for which registered key. macOS calls a plain C function, so this is a table that works from any thread.
enum HotkeyTable {
    typealias Handlers = (down: @Sendable () -> Void, up: @Sendable () -> Void)
    private static let state = Mutex<(lastID: UInt32, handlers: [UInt32: Handlers])>((0, [:]))
    /// Returns the number by which macOS will know the key.
    static func add(_ entry: Handlers) -> UInt32 { state.withLock { $0.lastID += 1; $0.handlers[$0.lastID] = entry; return $0.lastID } }
    static func set(_ entry: Handlers?, for id: UInt32) { state.withLock { $0.handlers[id] = entry } }
    static func fire(id: UInt32, down: Bool) {
        let entry = state.withLock { $0.handlers[id] }
        down ? entry?.down() : entry?.up()
    }
}

/// The three shortcuts of Helios. They work in every app and need no permission.
@MainActor public final class HotkeyCenter {
    private struct Entry { var key: Hotkey; var handlers: HotkeyTable.Handlers; var id: UInt32? }
    private var entries: [HotkeyRole: Entry] = [:]
    private let registrar: any HotkeyRegistering

    public convenience init() { self.init(registrar: CarbonRegistrar.shared) }
    init(registrar: any HotkeyRegistering) { self.registrar = registrar }

    /// Throws shortcutTaken if another app has the key; then the one from before stays. The stop key is only tried and
    /// remembered here. armStopKey takes it.
    public func set(_ key: Hotkey, for role: HotkeyRole, down: @escaping @Sendable () -> Void, up: @escaping @Sendable () -> Void) throws {
        let old = entries[role]
        var entry = Entry(key: key, handlers: (down, up))
        if let id = old?.id, old?.key == key {                    // it is ours already, and macOS would not give it twice
            HotkeyTable.set(entry.handlers, for: id)
            entry.id = id
        } else {
            do { try take(&entry) } catch {
                // Without an old one this is still the stop key the user wants, and the other app may be gone when it is needed.
                if role == .stop, old == nil { entries[role] = entry }
                throw error
            }
            if role == .stop, old?.id == nil, let id = entry.id { give(id); entry.id = nil }
            if let id = old?.id { give(id) }
        }
        entries[role] = entry
    }

    /// From now on the stop key belongs to Helios, in whatever app it is pressed. If this does not throw, it really does.
    public func armStopKey() throws {
        guard var entry = entries[.stop] else { throw HeliosError(.shortcutTaken) }
        guard entry.id == nil else { return }
        try take(&entry)
        entries[.stop] = entry
    }

    public func disarmStopKey() {
        guard let id = entries[.stop]?.id else { return }
        give(id)
        entries[.stop]?.id = nil
    }

    private func take(_ entry: inout Entry) throws {
        let id = HotkeyTable.add(entry.handlers)
        guard registrar.register(entry.key, id: id) else {
            HotkeyTable.set(nil, for: id)
            throw HeliosError(.shortcutTaken, subject: entry.key.label)
        }
        entry.id = id
    }

    private func give(_ id: UInt32) {
        registrar.unregister(id: id)
        HotkeyTable.set(nil, for: id)
    }
}

@MainActor private final class CarbonRegistrar: HotkeyRegistering {
    static let shared = CarbonRegistrar()
    private var references: [UInt32: EventHotKeyRef] = [:]
    private static let signature: OSType = 0x4845_4C49             // "HELI"

    private init() {
        var kinds = [kEventHotKeyPressed, kEventHotKeyReleased].map { EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32($0)) }
        InstallEventHandler(GetEventDispatcherTarget(), { _, event, _ in
            var id = EventHotKeyID()
            guard GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &id) == noErr else {
                return OSStatus(eventNotHandledErr)
            }
            HotkeyTable.fire(id: id.id, down: GetEventKind(event) == UInt32(kEventHotKeyPressed))
            return noErr
        }, kinds.count, &kinds, nil, nil)
    }

    func register(_ key: Hotkey, id: UInt32) -> Bool {
        var reference: EventHotKeyRef?
        let status = RegisterEventHotKey(key.keyCode, key.carbonModifiers, EventHotKeyID(signature: Self.signature, id: id), GetEventDispatcherTarget(), OptionBits(kEventHotKeyExclusive), &reference)
        guard status == noErr, let reference else { return false }
        references[id] = reference
        return true
    }

    func unregister(id: UInt32) { if let reference = references.removeValue(forKey: id) { UnregisterEventHotKey(reference) } }
}
