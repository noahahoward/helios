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

enum Post {
    enum Way: String, CaseIterable { case sessionTap = "session tap", process = "to the process" }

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
            send(CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point, mouseButton: .left), way, pid)
            try await pause(type == .leftMouseUp ? 80 : 30)
        }
    }

    static func key(_ code: Int, _ way: Way, _ pid: pid_t) async throws {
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
#endif
