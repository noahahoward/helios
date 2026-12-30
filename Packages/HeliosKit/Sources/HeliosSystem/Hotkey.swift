import Carbon.HIToolbox
import Foundation
import HeliosCore
import Synchronization

public enum HotkeyRole: UInt32, CaseIterable, Sendable { case summon = 1, pause = 2, stop = 3 }

/// A key with its modifiers, as macOS counts them for shortcuts.
public struct Hotkey: Codable, Hashable, Sendable {
    public var keyCode: UInt32
    public var carbonModifiers: UInt32

    public init(keyCode: UInt32, carbonModifiers: UInt32) {
        self.keyCode = keyCode
        self.carbonModifiers = carbonModifiers
    }

    /// As people read it: ⌃⌥Space. Not stored, because the letter on a key depends on the keyboard layout in use. Only on the
    /// main thread, because macOS ends the app if another one asks about the layout.
    @MainActor public var label: String {
        let signs = [(controlKey, "⌃"), (optionKey, "⌥"), (shiftKey, "⇧"), (cmdKey, "⌘")]
        return signs.filter { carbonModifiers & UInt32($0.0) != 0 }.map(\.1).joined() + Self.name(of: Int(keyCode))
    }

    /// A shortcut works in every app, so a plain letter would swallow it everywhere. Escape alone is fine for stop, because
    /// Helios only takes it while it acts.
    public func isAllowed(for role: HotkeyRole) -> Bool {
        carbonModifiers & UInt32(controlKey | optionKey | cmdKey) != 0 || (role == .stop && keyCode == UInt32(kVK_Escape))
    }

    private static let names: [Int: String] = [
        kVK_Space: "Space", kVK_Return: "Return", kVK_Tab: "Tab", kVK_Escape: "Escape", kVK_Delete: "Delete", kVK_ForwardDelete: "Forward Delete",
        kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_UpArrow: "↑", kVK_DownArrow: "↓", kVK_Home: "Home", kVK_End: "End", kVK_PageUp: "Page Up", kVK_PageDown: "Page Down",
        kVK_F1: "F1", kVK_F2: "F2", kVK_F3: "F3", kVK_F4: "F4", kVK_F5: "F5", kVK_F6: "F6", kVK_F7: "F7", kVK_F8: "F8", kVK_F9: "F9", kVK_F10: "F10", kVK_F11: "F11", kVK_F12: "F12",
    ]

    /// What is printed on the key: a fixed name, or the letter the user's keyboard layout has there.
    @MainActor private static func name(of code: Int) -> String {
        if let name = names[code] { return name }
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
              let property = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return "Key \(code)" }
        let layout = unsafeBitCast(property, to: CFData.self) as Data
        var dead: UInt32 = 0, count = 0, characters = [UniChar](repeating: 0, count: 4)
        let status = layout.withUnsafeBytes { bytes in
            UCKeyTranslate(bytes.bindMemory(to: UCKeyboardLayout.self).baseAddress!, UInt16(code), UInt16(kUCKeyActionDisplay), 0, UInt32(LMGetKbdType()),
                           OptionBits(kUCKeyTranslateNoDeadKeysMask), &dead, characters.count, &count, &characters)
        }
        let text = String(utf16CodeUnits: characters, count: count).uppercased().trimmingCharacters(in: .whitespacesAndNewlines.union(.controlCharacters))
        return status == noErr && !text.isEmpty ? text : "Key \(code)"
    }
}

extension SettingKey where Value == Hotkey {
    public static var summonShortcut: Self { .init("shortcut.summon", Hotkey(keyCode: UInt32(kVK_Space), carbonModifiers: UInt32(controlKey | optionKey))) }
    public static var pauseShortcut: Self { .init("shortcut.pause", Hotkey(keyCode: UInt32(kVK_ANSI_P), carbonModifiers: UInt32(controlKey | optionKey))) }
    public static var stopShortcut: Self { .init("shortcut.stop", Hotkey(keyCode: UInt32(kVK_Escape), carbonModifiers: 0)) }
}

/// Tells a short press from a hold. The same shortcut opens the command bar when pressed and listens while held.
public final class PressOrHold: Sendable {
    private let state = Mutex<(task: Task<Void, Never>?, held: Bool)>((nil, false))
    private let clock: any Clock<Duration>
    private let onPress, onHold, onRelease: @Sendable () -> Void

    public init(clock: any Clock<Duration> = ContinuousClock(), onPress: @escaping @Sendable () -> Void, onHold: @escaping @Sendable () -> Void, onRelease: @escaping @Sendable () -> Void) {
        self.clock = clock
        self.onPress = onPress
        self.onHold = onHold
        self.onRelease = onRelease
    }

    public func down() {
        let wait = Task {
            guard (try? await clock.sleep(for: Tunables.holdDelay)) != nil else { return }
            // Whoever gets here first, the end of the wait or the release of the key, decides what it was.
            let isHold = state.withLock { state in
                guard state.task != nil else { return false }
                state.held = true
                return true
            }
            if isHold { onHold() }
        }
        state.withLock { state in
            state.task?.cancel()
            state = (wait, false)
        }
    }

    public func up() {
        let (task, held) = state.withLock { state in
            defer { state = (nil, false) }
            return (state.task, state.held)
        }
        guard let task else { return }
        task.cancel()
        held ? onRelease() : onPress()
    }
}
