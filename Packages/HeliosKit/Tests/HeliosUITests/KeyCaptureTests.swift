import AppKit
import Testing
@testable import HeliosUI

@MainActor struct KeyCaptureTests {
    private func window() -> NSWindow {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        return window
    }
    private func key(in window: NSWindow) throws -> NSEvent {
        try #require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .control, timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: "a", charactersIgnoringModifiers: "a", isARepeat: false, keyCode: 0))
    }

    /// While a shortcut is being recorded in the settings, typing into the command bar has to go on as usual.
    @Test func takesOnlyKeysOfItsOwnWindow() throws {
        let settings = window(), bar = window()
        var taken = 0
        let capture = KeyCapture(in: settings, onKey: { _ in taken += 1 }, onEnd: {})
        defer { capture.end() }
        let own = try key(in: settings), other = try key(in: bar)
        #expect(capture.handle(other) === other && taken == 0)
        #expect(capture.handle(own) == nil && taken == 1, "and the key does nothing else there")
    }

    @Test func endsWhenItsWindowLosesTheKeyboard() async throws {
        let settings = window(), bar = window()
        var ended = 0
        let capture = KeyCapture(in: settings, onKey: { _ in }, onEnd: { ended += 1 })
        NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: bar)
        try await Task.sleep(for: .milliseconds(50))
        #expect(ended == 0)
        NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: settings)
        for _ in 0..<1000 where ended == 0 { try await Task.sleep(for: .milliseconds(1)) }
        #expect(ended == 1)
        capture.end()
        #expect(ended == 1, "only once")
        let own = try key(in: settings)
        #expect(capture.handle(own) === own)
    }
}
