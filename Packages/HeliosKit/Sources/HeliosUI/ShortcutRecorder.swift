import AppKit
import Carbon.HIToolbox
import HeliosCore
import HeliosSystem
import SwiftUI

/// Shows a shortcut and takes a new one: click, then press the keys.
struct ShortcutRecorder: View {
    let role: HotkeyRole
    let shortcuts: Shortcuts
    @State private var capture: KeyCapture?
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .trailing) {
            Button(capture == nil ? shortcuts.keys[role]?.label ?? "" : "Press the keys…") { capture == nil ? listen() : capture?.end() }
                .monospaced().frame(minWidth: 130, alignment: .trailing)
            if let problem = problem ?? shortcuts.problems[role].map(words) {
                Text(problem).font(.caption).foregroundStyle(.red).multilineTextAlignment(.trailing).fixedSize(horizontal: false, vertical: true)
            }
        }
        .onDisappear { capture?.end() }
    }

    /// Without the hint where to choose another one, because it is right here.
    private func words(_ problem: HeliosError) -> String { "Another app already uses \(problem.subject ?? "this shortcut")." }

    private func listen() {
        problem = nil
        capture = KeyCapture(in: NSApp.keyWindow, onKey: { event in
            let pressed = Hotkey(event)
            if Int(event.keyCode) == kVK_Escape, role != .stop {
                capture?.end()
            } else if pressed.isAllowed(for: role) {
                problem = shortcuts.change(role, to: pressed).map(words)
                capture?.end()
            } else {
                problem = "Use ⌘, ⌃ or ⌥ with it."
            }
        }, onEnd: { capture = nil })
    }
}

/// Takes the key presses of one window as long as it has the keyboard. Everywhere else typing goes on as usual.
final class KeyCapture {
    private weak var window: NSWindow?
    private let onKey: (NSEvent) -> Void
    private var onEnd: (() -> Void)?
    private var monitor: Any?
    private var watching: (any NSObjectProtocol)?

    init(in window: NSWindow?, onKey: @escaping (NSEvent) -> Void, onEnd: @escaping () -> Void) {
        self.window = window
        self.onKey = onKey
        self.onEnd = onEnd
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in self.map { $0.handle(event) } ?? event }
        watching = NotificationCenter.default.addObserver(forName: NSWindow.didResignKeyNotification, object: window, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.end() }
        }
    }

    /// nil if the key was taken. Then it does nothing else.
    func handle(_ event: NSEvent) -> NSEvent? {
        guard onEnd != nil, let window, event.window === window else { return event }
        onKey(event)
        return nil
    }

    func end() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        if let watching { NotificationCenter.default.removeObserver(watching) }
        monitor = nil
        watching = nil
        let told = onEnd
        onEnd = nil
        told?()
    }
}

extension Hotkey {
    init(_ event: NSEvent) {
        let pairs: [(NSEvent.ModifierFlags, Int)] = [(.control, controlKey), (.option, optionKey), (.shift, shiftKey), (.command, cmdKey)]
        self.init(keyCode: UInt32(event.keyCode), carbonModifiers: pairs.reduce(0) { event.modifierFlags.contains($1.0) ? $0 | UInt32($1.1) : $0 })
    }
}
