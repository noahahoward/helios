import AppKit
import Carbon.HIToolbox
import HeliosCore
import HeliosSystem
import SwiftUI

/// Shows a shortcut and takes a new one: click, then press the keys.
struct ShortcutRecorder: View {
    let role: HotkeyRole
    @Binding var key: Hotkey
    @State private var monitor: Any?
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .trailing) {
            Button(monitor == nil ? key.label : "Press the keys…") { monitor == nil ? listen() : end() }.monospaced().frame(minWidth: 130, alignment: .trailing)
            if let problem { Text(problem).font(.caption).foregroundStyle(.red) }
        }
        .onDisappear(perform: end)
    }

    private func listen() {
        problem = nil
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let pressed = Hotkey(event)
            if Int(event.keyCode) == kVK_Escape, role != .stop {
                end()
            } else if pressed.isAllowed(for: role) {
                key = pressed
                end()
            } else {
                problem = "Use ⌘, ⌃ or ⌥ with it."
            }
            return nil                                            // the key does nothing else
        }
    }

    private func end() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}

extension Hotkey {
    init(_ event: NSEvent) {
        let pairs: [(NSEvent.ModifierFlags, Int)] = [(.control, controlKey), (.option, optionKey), (.shift, shiftKey), (.command, cmdKey)]
        self.init(keyCode: UInt32(event.keyCode), carbonModifiers: pairs.reduce(0) { event.modifierFlags.contains($1.0) ? $0 | UInt32($1.1) : $0 })
    }
}
