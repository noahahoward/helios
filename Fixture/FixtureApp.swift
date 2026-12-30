// A small app that Helios is tested on. It writes down every event it receives, so a test never has to guess whether a
// click or a key press arrived.
//
//     HeliosFixture --log <file> [--fullscreen]
//
// The log has one JSON object per line. The first says where the controls are, in points from the top left of the main
// display. `tag` is the mark Helios puts on its own events, and 0 for everything else.
import AppKit

@main
enum FixtureMain {
    @MainActor static func main() {
        let app = NSApplication.shared
        let delegate = FixtureApp(arguments: CommandLine.arguments)
        app.delegate = delegate
        app.setActivationPolicy(.regular)
        withExtendedLifetime(delegate) { app.run() }
    }
}

@MainActor final class FixtureApp: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let log: FileHandle?
    private let startsFullScreen: Bool
    private var window: NSWindow!
    private let button = NSButton(title: "Save", target: nil, action: nil)
    private let field = NSTextField(string: "")
    private let password = NSSecureTextField(string: "")

    init(arguments: [String]) {
        let path = arguments.firstIndex(of: "--log").flatMap { $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }
        if let path { FileManager.default.createFile(atPath: path, contents: nil) }
        log = path.flatMap(FileHandle.init(forWritingAtPath:))
        startsFullScreen = arguments.contains("--fullscreen")
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let main = NSMenu(), app = NSMenu(), file = NSMenu(title: "File")
        app.addItem(withTitle: "Quit", action: #selector(NSApplication.terminate), keyEquivalent: "q")
        file.addItem(withTitle: "Export…", action: #selector(exported), keyEquivalent: "e")
        for menu in [app, file] {
            let item = NSMenuItem()
            item.submenu = menu
            main.addItem(item)
        }
        NSApp.mainMenu = main

        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 480, height: 320),
                          styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.title = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String ?? "Fixture"
        window.collectionBehavior = [.fullScreenPrimary]
        window.delegate = self
        button.frame = NSRect(x: 40, y: 220, width: 120, height: 32)
        button.target = self
        button.action = #selector(pressed)
        field.frame = NSRect(x: 40, y: 150, width: 300, height: 24)
        field.setAccessibilityLabel("Name")
        password.frame = NSRect(x: 40, y: 90, width: 300, height: 24)
        password.setAccessibilityLabel("Password")
        for view in [button, field, password] { window.contentView?.addSubview(view) }
        window.center()
        window.makeKeyAndOrderFront(nil)

        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .leftMouseUp, .rightMouseDown, .keyDown, .keyUp, .scrollWheel]) { [self] event in
            write(["event": name(of: event.type), "key": event.type == .keyDown || event.type == .keyUp ? Int(event.keyCode) : -1,
                   "tag": event.cgEvent?.getIntegerValueField(.eventSourceUserData) ?? 0])
            return event
        }
        for (name, front) in [(NSApplication.didBecomeActiveNotification, true), (NSApplication.didResignActiveNotification, false)] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.write(["front": front]) }
            }
        }
        writeLayout()
        if startsFullScreen { window.toggleFullScreen(nil) }
    }

    func windowDidEnterFullScreen(_ notification: Notification) { writeLayout() }
    func windowDidMove(_ notification: Notification) { writeLayout() }
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    @objc private func pressed() { write(["pressed": "Save"]) }
    @objc private func exported() { write(["pressed": "Export"]) }

    private func name(of type: NSEvent.EventType) -> String {
        switch type {
        case .leftMouseDown: "mouseDown"
        case .leftMouseUp: "mouseUp"
        case .rightMouseDown: "rightMouseDown"
        case .keyDown: "keyDown"
        case .keyUp: "keyUp"
        case .scrollWheel: "scroll"
        default: "other"
        }
    }

    private func writeLayout() {
        let height = NSScreen.screens[0].frame.height
        func frame(_ view: NSView) -> [Double] {
            let r = window.convertToScreen(view.convert(view.bounds, to: nil))
            return [r.minX, height - r.maxY, r.width, r.height]
        }
        let w = window.frame
        write(["layout": ["button": frame(button), "field": frame(field), "password": frame(password),
                          "window": [w.minX, height - w.maxY, w.width, w.height]],
               "fullscreen": window.styleMask.contains(.fullScreen), "field": field.stringValue])
    }

    private func write(_ entry: [String: Any]) {
        var entry = entry
        entry["at"] = ProcessInfo.processInfo.systemUptime
        entry["text"] = field.stringValue
        guard let log, var line = try? JSONSerialization.data(withJSONObject: entry, options: [.sortedKeys]) else { return }
        line.append(0x0A)
        try? log.write(contentsOf: line)
    }
}
