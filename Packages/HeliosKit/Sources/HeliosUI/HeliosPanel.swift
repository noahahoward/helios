import AppKit
import HeliosCore

/// The window behind everything that floats: cursor, ring, strips, HUD, bar and cards. It takes no focus from the app the
/// user is in, shows on every Space and next to full-screen apps, and ignores events that Helios made itself. So Helios can
/// never press its own Allow button.
class HeliosPanel: NSPanel {
    /// Lets a test see which events get through.
    var onEventForTests: ((NSEvent) -> Void)?

    init(size: NSSize, level: NSWindow.Level) {
        super.init(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        self.level = level
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        animationBehavior = .none
    }

    override var canBecomeMain: Bool { false }
    override var canBecomeKey: Bool { false }

    override func sendEvent(_ event: NSEvent) {
        guard event.cgEvent?.getIntegerValueField(.eventSourceUserData) != Tunables.eventTag else { return }
        onEventForTests?(event)
        super.sendEvent(event)
    }
}
