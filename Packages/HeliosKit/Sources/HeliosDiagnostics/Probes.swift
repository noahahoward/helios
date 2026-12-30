#if HELIOS_DIAGNOSTICS
import AppKit
import Carbon.HIToolbox
import IOKit
import ScreenCaptureKit
import Synchronization

/// The questions about macOS 27.3 that the build plan rests on (P1 to P10). Every probe answers with numbers and yes or no.
@MainActor enum Probes {
    typealias Facts = [String: Any]
    static let all: [String: @MainActor (ProbeRequest) async throws -> Facts] = [
        "ask": ask, "P1": trust, "P2": input, "P3": counters, "P4": escape, "P5": levels, "P6": filter, "P7": activation,
        "P8": snapshots, "P9": session,
    ]
    static let allowedID = "io.github.noahahoward.helios.fixture"
    static let otherID = "io.github.noahahoward.helios.fixture.other"

    private static func allowedFixture(_ request: ProbeRequest) throws -> FixtureCopy { try FixtureCopy(bundleID: allowedID, log: request.options["log"]) }

    /// Not a question but the owner's step: shows macOS's dialogs and waits until they are answered.
    static func ask(_ request: ProbeRequest) async throws -> Facts {
        let apps = (request.options["apps"] ?? allowedID).split(separator: ",").map(String.init)
        _ = Access.allowed(apps, prompt: true)
        var seconds = 0
        while !Access.allowed(apps), seconds < 600 { try await pause(1000); seconds += 1 }
        let screen = CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess()
        return ["allowed": Dictionary(uniqueKeysWithValues: apps.map { ($0, Access.allowed($0)) }), "screen": screen, "seconds": seconds]
    }

    /// P1: what the trust calls say, next to what really happens.
    static func trust(_ request: ProbeRequest) async throws -> Facts {
        var perApp: Facts = [:]
        for id in [allowedID, otherID, "com.apple.finder", "com.apple.Safari", "com.apple.systempreferences"] {
            guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: id).last else { continue }
            perApp[id] = ["says allowed": Access.allowed(id), "error of a real request": Access.tryReading(app.processIdentifier)]
        }
        return ["any app": AXIsProcessTrusted(), "all apps": Access.allowed(kAXTrustedCheckTargetAllApplications), "per app": perApp,
                "may post events": CGPreflightPostEventAccess(), "may listen to events": CGPreflightListenEventAccess(),
                "may capture the screen": CGPreflightScreenCaptureAccess()]
    }

    /// P2: which events reach an allowed app and one that is not allowed, by both ways of sending them.
    static func input(_ request: ProbeRequest) async throws -> Facts {
        var facts: Facts = [:]
        let before = CGEvent(source: nil)?.location ?? .zero
        for (name, id, log) in [("allowed app", allowedID, "log"), ("other app", otherID, "log-other")] {
            let fixture = try FixtureCopy(bundleID: id, log: request.options[log]), pid = fixture.app.processIdentifier
            try await fixture.bringToFront()
            let button = try fixture.frame("button"), field = try fixture.frame("field")
            for way in Post.Way.allCases {
                let began = now
                try await Post.click(CGPoint(x: field.midX, y: field.midY), way, pid)
                for code in [kVK_ANSI_H, kVK_ANSI_E, kVK_ANSI_L, kVK_ANSI_L, kVK_ANSI_O] { try await Post.key(code, way, pid) }
                for _ in 0..<5 { try await Post.click(CGPoint(x: button.midX, y: button.midY), way, pid) }
                try await pause(300)
                facts["\(name), \(way.rawValue)"] = fixture.received(since: began)
            }
        }
        CGWarpMouseCursorPosition(before)
        return facts
    }

    /// P3: do our own events move the counters that should only know the user's hand?
    static func counters(_ request: ProbeRequest) async throws -> Facts {
        let types: [(String, CGEventType)] = [("keyDown", .keyDown), ("mouseDown", .leftMouseDown), ("mouseMoved", .mouseMoved), ("scroll", .scrollWheel), ("flags", .flagsChanged)]
        func read(_ state: CGEventSourceStateID) -> [String: Int] {
            Dictionary(uniqueKeysWithValues: types.map { ($0.0, Int(CGEventSource.counterForEventType(state, eventType: $0.1))) })
        }
        func moved(_ a: [String: Int], _ b: [String: Int]) -> [String: Int] { b.merging(a) { $0 - $1 }.filter { $0.value != 0 } }
        let fixture = try allowedFixture(request), pid = fixture.app.processIdentifier
        try await fixture.bringToFront()
        let field = try fixture.frame("field"), before = CGEvent(source: nil)?.location ?? .zero
        let hardware = read(.hidSystemState), session = read(.combinedSessionState)
        for _ in 0..<10 { try await Post.click(CGPoint(x: field.midX, y: field.midY), .sessionTap, pid) }
        for _ in 0..<10 { try await Post.key(kVK_ANSI_A, .sessionTap, pid) }
        try await pause(200)
        let ours: Facts = ["hardware counters moved by": moved(hardware, read(.hidSystemState)), "session counters moved by": moved(session, read(.combinedSessionState))]
        CGWarpMouseCursorPosition(before)
        let sign = Sign("Press the letter A on the keyboard once")
        defer { sign.close() }
        let quiet = read(.hidSystemState), limit = now + (Double(request.options["wait"] ?? "") ?? 0)
        var hand: [String: Int] = [:]
        while now < limit, hand["keyDown"] == nil { try await pause(33); hand = moved(quiet, read(.hidSystemState)) }
        return ["after 30 of our own mouse events and 20 key events": ours, "after a real key press": hand]
    }

    /// P4: Escape as a shortcut that works over other apps, and an Escape of our own that must not trigger it.
    static func escape(_ request: ProbeRequest) async throws -> Facts {
        let fixture = try allowedFixture(request), pid = fixture.app.processIdentifier
        try await fixture.bringToFront()
        var kind = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)), handler: EventHandlerRef?, key: EventHotKeyRef?
        InstallEventHandler(GetEventDispatcherTarget(), { _, _, _ in Presses.count.withLock { $0 += 1 }; return noErr }, 1, &kind, nil, &handler)
        let registered = RegisterEventHotKey(UInt32(kVK_Escape), 0, EventHotKeyID(signature: 0x4845_4C49, id: 1), GetEventDispatcherTarget(), OptionBits(kEventHotKeyExclusive), &key)
        defer { if let key { UnregisterEventHotKey(key) }; if let handler { RemoveEventHandler(handler) } }
        var facts: Facts = ["registered": Int(registered)]
        for way in Post.Way.allCases {
            let began = now, presses = Presses.count.withLock { $0 }
            try await Post.key(kVK_Escape, way, pid)
            try await pause(300)
            facts["our own Escape, \(way.rawValue)"] = ["shortcut fired": Presses.count.withLock { $0 } - presses, "app received": fixture.received(since: began)["keyDown"] ?? 0]
        }
        let sign = Sign("Press Escape once")
        defer { sign.close() }
        let presses = Presses.count.withLock { $0 }, limit = now + (Double(request.options["wait"] ?? "") ?? 0)
        while now < limit, Presses.count.withLock({ $0 }) == presses { try await pause(33) }
        facts["a real Escape fired it"] = Presses.count.withLock { $0 } > presses
        return facts
    }

    /// P5: which window level keeps the cursor visible where it should be.
    static func levels(_ request: ProbeRequest) async throws -> Facts {
        let fixture = try allowedFixture(request), pid = fixture.app.processIdentifier, element = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(element, 0.5)
        try await fixture.bringToFront()
        let panel = Spot()
        defer { panel.close() }
        let candidates: [(String, NSWindow.Level)] = [("floating", .floating), ("statusBar", .statusBar), ("popUpMenu", .popUpMenu), ("popUpMenu + 1", .init(NSWindow.Level.popUpMenu.rawValue + 1))]
        func visible(at point: CGPoint) async throws -> Facts {
            var seen: Facts = [:]
            for (name, level) in candidates {
                panel.show(at: point, level: level)
                try await pause(200)
                seen[name] = try await Screen.showsSpot(at: point) ? "visible" : "no, colour \(Screen.lastColor)"
            }
            return seen
        }
        let window = try fixture.frame("window"), middle = CGPoint(x: window.midX, y: window.midY)
        var facts: Facts = ["over a window": try await visible(at: middle)]

        // Over an open menu. Opening it does not return until the menu closes, so the call runs into its time limit.
        if let bar: AXUIElement = element.child(kAXMenuBarAttribute), let items: [AXUIElement] = bar.child(kAXChildrenAttribute), let file = items.last, let at = file.frame {
            AXUIElementPerformAction(file, kAXPressAction as CFString)
            facts["over an open menu"] = try await visible(at: CGPoint(x: at.minX + 40, y: at.maxY + 14))
            AXUIElementPerformAction(file, kAXCancelAction as CFString)
            // Only if the menu is still open. Then the test app is in front; if it is not, no key is sent.
            try? await Post.key(kVK_Escape, .process, pid)
            try await pause(300)
        }

        try NSWorkspace.shared.openMissionControl()
        try await pause(1200)
        facts["in Mission Control"] = try await visible(at: middle)
        try NSWorkspace.shared.openMissionControl()
        try await pause(1200)

        if let window: AXUIElement = element.child(kAXFocusedWindowAttribute) {
            AXUIElementSetAttributeValue(window, "AXFullScreen" as CFString, kCFBooleanTrue)
            try await pause(2000)
            facts["over a full-screen window"] = try await visible(at: middle)
            AXUIElementSetAttributeValue(window, "AXFullScreen" as CFString, kCFBooleanFalse)
            try await pause(1500)
        }
        return facts
    }

    /// P6: a picture made only of the target app must not show our own windows on top of it.
    static func filter(_ request: ProbeRequest) async throws -> Facts {
        let fixture = try allowedFixture(request)
        try await fixture.bringToFront()
        let window = try fixture.frame("window"), middle = CGPoint(x: window.midX, y: window.midY), panel = Spot()
        defer { panel.close() }
        panel.show(at: middle, level: .statusBar)
        try await pause(300)
        let began = now, clean = try await Screen.showsSpot(at: middle, onlyApp: fixture.app.processIdentifier) == false
        let first = now - began, again = now
        _ = try await Screen.showsSpot(at: middle, onlyApp: fixture.app.processIdentifier)
        let shown = try await Screen.showsSpot(at: middle)
        return ["whole display shows our window": shown, "colour seen there": Screen.lastColor, "picture of the app is clean": clean, "first picture ms": Int(first * 1000), "next picture ms": Int((now - again) * 1000)]
    }

    /// P7: which step brings an app forward while Helios is in the background.
    static func activation(_ request: ProbeRequest) async throws -> Facts {
        let fixture = try allowedFixture(request), app = fixture.app, element = AXUIElementCreateApplication(app.processIdentifier)
        let steps: [(String, () async throws -> Void)] = [
            ("1 activate(from:)", { app.activate(from: .current, options: []) }),
            ("2 AXFrontmost", { AXUIElementSetAttributeValue(element, kAXFrontmostAttribute as CFString, kCFBooleanTrue) }),
            ("3 openApplication", { try await fixture.bringToFront() }),
        ]
        var facts: Facts = [:]
        for (name, step) in steps {
            let finder = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.finder")[0], options = NSWorkspace.OpenConfiguration()
            options.activates = true
            _ = try await NSWorkspace.shared.openApplication(at: finder.bundleURL!, configuration: options)
            try await pause(600)
            let began = now
            try? await step()
            while now - began < 2, NSWorkspace.shared.frontmostApplication?.processIdentifier != app.processIdentifier { try await pause(10) }
            facts[name] = now - began < 2 ? "in front after \(Int((now - began) * 1000)) ms" : "no"
        }
        return facts
    }

    /// P8: how long one look at an app's controls takes. Counts only, no text.
    static func snapshots(_ request: ProbeRequest) async throws -> Facts {
        var facts: Facts = [:]
        for id in (request.options["apps"] ?? allowedID).split(separator: ",").map(String.init) {
            guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: id).last else { facts[id] = "not running"; continue }
            guard Access.allowed(id) else { facts[id] = "not allowed"; continue }
            var times: [Int] = [], count = 0
            for _ in 0..<5 {
                let began = now
                count = Walk.count(app.processIdentifier)
                times.append(Int((now - began) * 1000))
            }
            facts[id] = ["elements": count, "ms": times.sorted()[2], "slowest ms": times.max()!]
        }
        return facts
    }

    /// P9: how fast Helios notices that the screen is locked, that the Mac sleeps, and that a password field is active.
    static func session(_ request: ProbeRequest) async throws -> Facts {
        let sign = Sign("Lock the screen (Control Command Q), then unlock it"), began = now
        defer { sign.close() }
        @Sendable func note(_ what: String) { Notes.lines.withLock { $0.append("\(what) at \(String(format: "%.2f", now - began)) s") } }
        let distributed = DistributedNotificationCenter.default(), workspace = NSWorkspace.shared.notificationCenter
        var tokens: [(NotificationCenter, any NSObjectProtocol)] = []
        for name in ["com.apple.screenIsLocked", "com.apple.screenIsUnlocked"] {
            tokens.append((distributed, distributed.addObserver(forName: .init(name), object: nil, queue: .main) { _ in note(name) }))
        }
        for name in [NSWorkspace.willSleepNotification, NSWorkspace.didWakeNotification, NSWorkspace.sessionDidResignActiveNotification, NSWorkspace.screensDidSleepNotification] {
            tokens.append((workspace, workspace.addObserver(forName: name, object: nil, queue: .main) { _ in note(name.rawValue) }))
        }
        defer { for (center, token) in tokens { center.removeObserver(token) } }
        var locked = false, wasLocked = false, secure = false, unlockedAt: Double?
        let limit = now + (Double(request.options["wait"] ?? "") ?? 30)
        while now < limit {
            let isLocked = (IORegistryEntryCreateCFProperty(IORegistryGetRootEntry(kIOMainPortDefault), "IOConsoleLocked" as CFString, nil, 0)?.takeRetainedValue() as? Bool) ?? false
            if isLocked != locked { locked = isLocked; note("IOConsoleLocked is \(isLocked)") }
            if isLocked { wasLocked = true } else if wasLocked { sign.close(); if unlockedAt == nil { unlockedAt = now } }
            if let unlockedAt, now - unlockedAt > 1.5 { break }     // late news still count, then the owner has the Mac back
            if IsSecureEventInputEnabled() != secure { secure.toggle(); note("secure input is \(secure)") }
            try await pause(50)
        }
        return ["seen": Notes.lines.withLock { $0 }]
    }
}

private enum Presses { static let count = Mutex(0) }
private enum Notes { static let lines = Mutex<[String]>([]) }

/// A small magenta square, in place of the cursor.
@MainActor private final class Spot {
    private let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 40, height: 40), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)

    init() {
        panel.backgroundColor = NSColor(srgbRed: 1, green: 0, blue: 1, alpha: 1)
        panel.ignoresMouseEvents = true
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    }

    func show(at point: CGPoint, level: NSWindow.Level) {
        panel.level = level
        panel.setFrameOrigin(NSPoint(x: point.x - 20, y: NSScreen.screens[0].frame.height - point.y - 20))
        panel.orderFrontRegardless()
    }

    func close() { panel.orderOut(nil) }
}

@MainActor private enum Screen {
    /// Red, green and blue of the last look, so that a "no" can be explained.
    static var lastColor: [Double] = []

    /// Is the magenta square at this point in a fresh picture of the display, or of one app only?
    static func showsSpot(at point: CGPoint, onlyApp pid: pid_t? = nil) async throws -> Bool {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let display = content.displays.first(where: { $0.displayID == CGMainDisplayID() }) else { throw ProbeProblem("There is no main display.") }
        let filter: SCContentFilter
        if let pid {
            guard let app = content.applications.first(where: { $0.processID == pid }) else { throw ProbeProblem("The app has no window on screen.") }
            filter = SCContentFilter(display: display, including: [app], exceptingWindows: [])
        } else {
            filter = SCContentFilter(display: display, excludingWindows: [])
        }
        let settings = SCStreamConfiguration()
        settings.sourceRect = CGRect(x: point.x - 4, y: point.y - 4, width: 8, height: 8)
        settings.width = 8
        settings.height = 8
        settings.showsCursor = false
        settings.colorSpaceName = CGColorSpace.sRGB
        let picture = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: settings)
        guard let color = NSBitmapImageRep(cgImage: picture).colorAt(x: 4, y: 4)?.usingColorSpace(.sRGB) else { return false }
        lastColor = [color.redComponent, color.greenComponent, color.blueComponent].map { (component: CGFloat) -> Double in (Double(component) * 100).rounded() / 100 }
        return color.redComponent > 0.8 && color.greenComponent < 0.3 && color.blueComponent > 0.8
    }
}

/// Walks an app's controls the way Helios will: one request per element for all attributes at once.
private enum Walk {
    static let attributes = [kAXRoleAttribute, kAXSubroleAttribute, kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute, kAXIdentifierAttribute,
                             kAXEnabledAttribute, kAXFocusedAttribute, kAXSelectedAttribute, kAXPositionAttribute, kAXSizeAttribute, kAXChildrenAttribute]

    static func count(_ pid: pid_t, limit: Int = 1500) -> Int {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.25)
        guard let window: AXUIElement = app.child(kAXFocusedWindowAttribute) ?? app.child(kAXMainWindowAttribute) else { return 0 }
        var open = [window], visited = 0
        while let element = open.popLast(), visited < limit {
            visited += 1
            var values: CFArray?
            guard AXUIElementCopyMultipleAttributeValues(element, attributes as CFArray, [], &values) == .success, let last = (values as? [AnyObject])?.last else { continue }
            if let children = last as? [AXUIElement] { open.append(contentsOf: children.prefix(80).reversed()) }
        }
        return visited
    }
}

private extension AXUIElement {
    func child<T>(_ attribute: String) -> T? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(self, attribute as CFString, &value) == .success else { return nil }
        return value as? T
    }

    var frame: CGRect? {
        guard let position: AXValue = child(kAXPositionAttribute), let size: AXValue = child(kAXSizeAttribute) else { return nil }
        var frame = CGRect.zero
        guard AXValueGetValue(position, .cgPoint, &frame.origin), AXValueGetValue(size, .cgSize, &frame.size) else { return nil }
        return frame
    }
}

private extension NSWorkspace {
    func openMissionControl() throws {
        guard open(URL(fileURLWithPath: "/System/Applications/Mission Control.app")) else { throw ProbeProblem("Mission Control did not open.") }
    }
}
#endif
