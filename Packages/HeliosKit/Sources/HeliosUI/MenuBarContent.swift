import AppKit
import HeliosCore

/// What the menu in the menu bar depends on.
struct MenuStatus {
    var modelName: String?
    var modelState: String
    var modelRuns: Bool
    var phase: Activity.Phase
    var summon, pause, stop: String

    static func symbol(for phase: Activity.Phase) -> String { phase.isPaused ? "pause.circle" : phase.isRunning ? "sun.max.fill" : "sun.max" }
}

/// The menu in the menu bar, line by line.
enum MenuEntry: Equatable {
    case ask(String), model(String), startModel, stopModel, pause(String), resume(String), stopTask(String), open, settings, quit, line

    static func entries(for status: MenuStatus) -> [MenuEntry] {
        var entries: [MenuEntry] = [.ask(status.summon), .line]
        if let name = status.modelName {
            entries += [.model("\(name) · \(status.modelState)"), status.modelRuns ? .stopModel : .startModel, .line]
        } else {
            entries += [.model("Choose a model…"), .line]
        }
        if status.phase.isRunning { entries += [status.phase.isPaused ? .resume(status.pause) : .pause(status.pause), .stopTask(status.stop), .line] }
        return entries + [.open, .settings, .quit]
    }

    var title: String {
        switch self {
        case .ask: "Ask Helios…"
        case .model(let text): text
        case .startModel: "Start model"
        case .stopModel: "Stop model"
        case .pause: "Pause"
        case .resume: "Continue"
        case .stopTask: "Stop task"
        case .open: "Open Helios"
        case .settings: "Settings…"
        case .quit: "Quit Helios"
        case .line: ""
        }
    }

    /// Shown at the right. The global shortcuts work without the menu, so they are only text here.
    var shortcut: String? {
        switch self {
        case .ask(let key), .pause(let key), .resume(let key), .stopTask(let key): key
        case .settings: "⌘,"
        case .quit: "⌘Q"
        default: nil
        }
    }
}

/// The sun in the menu bar. The menu is made anew every time it opens, so it is never out of date.
final class MenuBarItem: NSObject, NSMenuDelegate {
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    private let status: () -> MenuStatus
    private let perform: (MenuEntry) -> Void

    init(status: @escaping () -> MenuStatus, perform: @escaping (MenuEntry) -> Void) {
        self.status = status
        self.perform = perform
        super.init()
        let menu = NSMenu()
        menu.delegate = self
        item.menu = menu
        update()
    }

    func update() {
        let phase = status().phase, words = phase.isRunning ? "Helios: \(phase.text)" : "Helios"
        item.button?.image = NSImage(systemSymbolName: MenuStatus.symbol(for: phase), accessibilityDescription: words)
        item.button?.toolTip = words
    }

    func remove() { NSStatusBar.system.removeStatusItem(item) }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        for entry in MenuEntry.entries(for: status()) {
            guard entry != .line else { menu.addItem(.separator()); continue }
            let line = NSMenuItem(title: entry.title, action: #selector(chosen), keyEquivalent: "")
            line.target = self
            line.representedObject = entry
            if let shortcut = entry.shortcut { line.badge = NSMenuItemBadge(string: shortcut) }
            menu.addItem(line)
        }
    }

    @objc private func chosen(_ sender: NSMenuItem) { if let entry = sender.representedObject as? MenuEntry { perform(entry) } }
}
