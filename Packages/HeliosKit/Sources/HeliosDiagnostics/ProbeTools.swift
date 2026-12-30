#if HELIOS_DIAGNOSTICS
import AppKit
import Carbon.HIToolbox

/// What the probes share: the fixture app, events with Helios' mark, and simple accessibility calls.
struct FixtureCopy {
    let app: NSRunningApplication
    let log: URL

    init(bundleID: String, log: String?) throws {
        guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).last, let log else {
            throw ProbeProblem("\(bundleID) is not running, or its log is not named.")
        }
        self.app = app
        self.log = URL(fileURLWithPath: log)
    }

    var lines: [[String: Any]] {
        ((try? String(contentsOf: log, encoding: .utf8)) ?? "").split(separator: "\n").compactMap {
            (try? JSONSerialization.jsonObject(with: Data($0.utf8))) as? [String: Any]
        }
    }

    /// A control's frame in points from the top left of the main display.
    func frame(_ control: String) throws -> CGRect {
        guard let layout = lines.last(where: { $0["layout"] != nil })?["layout"] as? [String: [Double]], let r = layout[control] else {
            throw ProbeProblem("The fixture has not said where \(control) is.")
        }
        return CGRect(x: r[0], y: r[1], width: r[2], height: r[3])
    }

    /// What arrived since a moment, counted by event. Only events with Helios' mark count.
    func received(since: Double) -> [String: Int] {
        var counts: [String: Int] = [:]
        for line in lines where (line["at"] as? Double ?? 0) >= since {
            if let event = line["event"] as? String, (line["tag"] as? Int64 ?? 0) == Mark.value { counts[event, default: 0] += 1 }
            if line["pressed"] != nil { counts["button pressed", default: 0] += 1 }
        }
        return counts
    }

    @MainActor func bringToFront() async throws {
        let options = NSWorkspace.OpenConfiguration()
        options.activates = true
        guard let url = app.bundleURL else { throw ProbeProblem("The fixture has no bundle.") }
        _ = try await NSWorkspace.shared.openApplication(at: url, configuration: options)
        for _ in 0..<40 where NSWorkspace.shared.frontmostApplication?.processIdentifier != app.processIdentifier { try await pause(50) }
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier else {
            throw ProbeProblem("The fixture did not come to the front.")
        }
        try await pause(300)
    }
}

/// The mark on every event Helios makes: "HELIOS" in letters.
enum Mark { static let value: Int64 = 0x4845_4C49_4F53 }

/// Sends events to the fixture and to nothing else: a click only where its window is on top, a key only while it is in front.
/// So a probe never clicks into somebody's work, whatever covers the fixture and whoever starts the probe.
enum Post {
    enum Way: String, CaseIterable { case sessionTap = "session tap", process = "to the process" }

    /// The app whose window is on top at a point. Our own signs do not count, and neither do the clear layers over the
    /// whole display that the Dock and similar apps keep: both let clicks through.
    private static func owner(at point: CGPoint) -> pid_t? {
        let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
        return windows.first { window in
            guard let layer = window[kCGWindowLayer as String] as? Int, let bounds = window[kCGWindowBounds as String] as? [String: Any],
                  let frame = CGRect(dictionaryRepresentation: bounds as CFDictionary), frame.contains(point),
                  window[kCGWindowOwnerPID as String] as? pid_t != getpid() else { return false }
            return layer == 0 || frame.width < CGDisplayBounds(CGMainDisplayID()).width
        }?[kCGWindowOwnerPID as String] as? pid_t
    }

    private static func send(_ event: CGEvent?, _ way: Way, _ pid: pid_t) {
        event?.setIntegerValueField(.eventSourceUserData, value: Mark.value)
        switch way {
        case .sessionTap: event?.post(tap: .cgSessionEventTap)
        case .process: event?.postToPid(pid)
        }
    }

    static func click(_ point: CGPoint, _ way: Way, _ pid: pid_t) async throws {
        let source = CGEventSource(stateID: .privateState)
        source?.localEventsSuppressionInterval = 0
        for type in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
            // Checked right before the button goes down. Once it is down, it is always let go again.
            if type == .leftMouseDown, owner(at: point) != pid { throw ProbeProblem("Another window covers the test app. Move it away and try again.") }
            send(CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point, mouseButton: .left), way, pid)
            if type == .leftMouseDown { usleep(30_000) } else { try await pause(type == .leftMouseUp ? 80 : 30) }
        }
    }

    static func key(_ code: Int, _ way: Way, _ pid: pid_t) async throws {
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid else { throw ProbeProblem("The test app is not in front any more.") }
        let source = CGEventSource(stateID: .privateState)
        source?.localEventsSuppressionInterval = 0
        for down in [true, false] {
            send(CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(code), keyDown: down), way, pid)
            try await pause(20)
        }
    }
}

func pause(_ milliseconds: Int) async throws { try await Task.sleep(for: .milliseconds(milliseconds)) }
var now: Double { ProcessInfo.processInfo.systemUptime }

enum Access {
    /// nil asks about any app at all.
    static func allowed(_ target: Any?, prompt: Bool = false) -> Bool {
        var options: [String: Any] = ["AXTrustedCheckOptionPrompt": prompt]
        if let target { options[kAXTrustedCheckOptionTargetBundleIdentifier as String] = target }
        return AXIsProcessTrustedWithOptions(options as CFDictionary)
    }

    /// The error of a harmless request. 0 is success, -25211 is "not allowed".
    static func tryReading(_ pid: pid_t) -> Int {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 1)
        var value: CFTypeRef?
        return Int(AXUIElementCopyAttributeValue(app, kAXRoleAttribute as CFString, &value).rawValue)
    }
}

/// Tells the person at the Mac what to do. It takes no focus and lets clicks through.
@MainActor final class Sign {
    private let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 760, height: 90), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)

    init(_ text: String) {
        let label = NSTextField(labelWithString: text)
        label.font = .systemFont(ofSize: 28, weight: .semibold)
        label.alignment = .center
        label.textColor = .white
        label.frame = NSRect(x: 20, y: 26, width: 720, height: 38)
        panel.backgroundColor = NSColor(srgbRed: 0.85, green: 0.45, blue: 0.1, alpha: 1)
        panel.contentView?.addSubview(label)
        panel.level = .statusBar
        panel.ignoresMouseEvents = true
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        let screen = NSScreen.screens[0].visibleFrame
        panel.setFrameOrigin(NSPoint(x: screen.midX - 380, y: screen.maxY - 130))
        panel.orderFrontRegardless()
    }

    func close() { panel.orderOut(nil) }
}
#endif
