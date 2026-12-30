import AppKit
import HeliosAgent
import HeliosCore
import HeliosExecution
import HeliosSystem
import SwiftUI

/// Starts Helios and connects its parts: shortcuts, windows, menu bar, stop.
public final class AppController: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let model = AppModel()
    private lazy var shortcuts = model.connect(HotkeyCenter(), summon: { [weak self] in self?.toggleBar() })
    private lazy var session = SessionMonitor(arbiter: model.arbiter)
    private lazy var hud = HUDController(model: model, displays: model.displays)
    private lazy var watchdog = MainThreadWatchdog(limit: Tunables.watchdogLimit, ping: { answer in DispatchQueue.main.async(execute: answer) },
                                                   onHang: { [stop = model.emergencyStop, weak self] in
        stop.trigger(.uiHang)
        DispatchQueue.main.async { self?.model.stopped() }                 // as soon as it is back
    })
    private lazy var bar: CommandBarController = {
        let model = model
        return CommandBarController(bar: CommandBarModel(taskRuns: { model.takesAdditions }, send: { [weak self] in self?.sent = true; model.send($0) },
                                                         add: { [weak self] in self?.sent = true; model.add($0) }, close: { [weak self] in self?.closeBar() }))
    }()
    private var menuBar: MenuBarItem?
    private var windows: [String: NSWindow] = [:]
    /// Whether the bar closes because of a request.
    private var sent = false

    // MARK: Start and end

    public func applicationDidFinishLaunching(_ notification: Notification) {
        Log.start(in: Paths.logs)
        NSApp.mainMenu = MainMenu.make(target: self)
        _ = hud
        model.onActivity = { [weak self] in self?.activityChanged() }
        session.start()
        shortcuts.start()
        updateMenuBar()
        watchSettings()
        if UserDefaults.standard.bool(forKey: Self.knowsHelios) { showMain() } else { showOnboarding() }
        if let problem = shortcuts.worst { model.tell(problem) }
    }

    public func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if windows.isEmpty { showMain() }                         // the bar and the HUD count as visible windows for macOS
        return true
    }

    public func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { !model.settings[.keepInMenuBar] }

    public func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        bar.bar.cancel()
        let quits = model.mayQuit {
            NSApp.activate()                                      // the menu in the menu bar works while another app has the keyboard
            let alert = NSAlert()
            alert.messageText = "Helios is still working. Quit anyway?"
            alert.informativeText = "The task is stopped where it is."
            alert.addButton(withTitle: "Quit")
            alert.addButton(withTitle: "Cancel")
            return alert.runModal() == .alertFirstButtonReturn
        }
        guard quits else { return .terminateCancel }
        guard model.isRunning else { return .terminateNow }
        model.emergencyStop.trigger(.quit)
        Task {
            _ = await model.emergencyStop.confirmed(within: .seconds(2))
            NSApp.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    // MARK: What Helios is doing

    private func activityChanged() {
        let phase = model.activity.phase
        hud.update()
        menuBar?.update()
        if phase.isRunning { watchdog.start() } else { watchdog.stop() }
    }

    // MARK: The command bar

    @objc func newTask() { if !bar.isOpen { toggleBar() } }

    private func toggleBar() {
        if bar.isOpen { bar.bar.cancel(); return }
        // Before the bar takes the keyboard. Afterwards macOS would name Helios.
        let front = NSWorkspace.shared.frontmostApplication.flatMap { app -> AppRef? in
            guard let id = app.bundleIdentifier, app.processIdentifier != getpid() else { return nil }
            return AppRef(pid: app.processIdentifier, bundleID: id, name: app.localizedName ?? id)
        }
        if let front { model.permissions.remember(front.bundleID, name: front.name) }
        sent = false
        model.barOpened()
        bar.bar.open(over: front, history: model.requests, followUp: nil)
        bar.open()
    }

    private func closeBar() {
        guard bar.isOpen else { return }
        bar.close()
        model.barClosed(sent: sent)
    }

    // MARK: Windows

    private static let knowsHelios = "general.knowsHelios"

    @objc func showMain() { show("main", title: "Helios", size: NSSize(width: 980, height: 680)) { MainView(model: model, newTask: { [weak self] in self?.newTask() }, openSettings: { [weak self] in self?.showSettings() }) } }

    @objc func showSettings() { show("settings", title: "Settings") { SettingsView(settings: model.settings, shortcuts: shortcuts) } }

    private func showOnboarding() {
        show("welcome", title: "Welcome") {
            Onboarding(permissions: model.permissions, finish: { [weak self] in
                UserDefaults.standard.set(true, forKey: Self.knowsHelios)
                self?.windows["welcome"]?.close()
                self?.showMain()
            })
        }
    }

    private func show(_ name: String, title: String, size: NSSize? = nil, _ content: () -> some View) {
        let window: NSWindow
        if let open = windows[name] { window = open } else {
            window = NSWindow(contentViewController: NSHostingController(rootView: content()))
            window.styleMask = size == nil ? [.titled, .closable] : [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
            window.title = title
            window.isReleasedWhenClosed = false
            window.delegate = self
            if let size { window.setContentSize(size) }
            window.center()
            windows[name] = window
        }
        NSApp.setActivationPolicy(.regular)                       // in the Dock as long as a window is open
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }

    public func windowWillClose(_ notification: Notification) {
        windows = windows.filter { $0.value !== notification.object as? NSWindow }
        if windows.isEmpty, model.settings[.keepInMenuBar] { NSApp.setActivationPolicy(.accessory) }
    }

    // MARK: Menus

    private func updateMenuBar() {
        guard model.settings[.keepInMenuBar] else { menuBar?.remove(); menuBar = nil; return }
        guard menuBar == nil else { return }
        menuBar = MenuBarItem(status: { [model] in
            MenuStatus(modelName: nil, modelState: "", modelRuns: false, phase: model.activity.phase, summon: model.settings[.summonShortcut].label,
                       pause: model.settings[.pauseShortcut].label, stop: model.settings[.stopShortcut].label)
        }, perform: { [weak self] in self?.perform($0) })
    }

    private func watchSettings() { Task { for await _ in model.settings.changes(of: .keepInMenuBar) { updateMenuBar() } } }

    private func perform(_ entry: MenuEntry) {
        switch entry {
        case .ask: newTask()
        case .pause, .resume: model.togglePause()
        case .stopTask: model.stop()
        case .open, .model: showMain()
        case .settings: showSettings()
        case .quit: NSApp.terminate(nil)
        case .startModel, .stopModel, .line: break
        }
    }

    @objc func showAbout() {
        let commit = Bundle.main.object(forInfoDictionaryKey: "HeliosSourceCommit") as? String ?? ""
        NSApp.orderFrontStandardAboutPanel(options: [.version: "\(Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") ?? "") · \(commit)"])
        NSApp.activate()
    }

    @objc func showLicences() { if let folder = Bundle.main.url(forResource: "ThirdParty", withExtension: nil) { NSWorkspace.shared.open(folder) } }
    /// Opens a page in the browser. The app itself never looks for updates.
    @objc func showReleases() { NSWorkspace.shared.open(URL(string: "https://github.com/noahahoward/helios/releases")!) }
    @objc func showProject() { NSWorkspace.shared.open(URL(string: "https://github.com/noahahoward/helios")!) }
}

/// The menus at the top of the screen.
enum MainMenu {
    static func make(target: AppController) -> NSMenu {
        func item(_ title: String, _ action: Selector?, _ key: String = "", to receiver: AnyObject? = nil, _ modifiers: NSEvent.ModifierFlags = .command) -> NSMenuItem {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
            item.target = receiver
            item.keyEquivalentModifierMask = modifiers
            return item
        }
        let app = [item("About Helios", #selector(AppController.showAbout), to: target), item("Licences", #selector(AppController.showLicences), to: target),
                   item("Check for Updates…", #selector(AppController.showReleases), to: target), .separator(),
                   item("Settings…", #selector(AppController.showSettings), ",", to: target), .separator(), item("Hide Helios", #selector(NSApplication.hide), "h"),
                   item("Hide Others", #selector(NSApplication.hideOtherApplications), "h", [.command, .option]), item("Show All", #selector(NSApplication.unhideAllApplications)), .separator(),
                   item("Quit Helios", #selector(NSApplication.terminate), "q")]
        let edit = [item("Undo", Selector(("undo:")), "z"), item("Redo", Selector(("redo:")), "z", [.command, .shift]), .separator(), item("Cut", #selector(NSText.cut), "x"),
                    item("Copy", #selector(NSText.copy(_:)), "c"), item("Paste", #selector(NSText.paste), "v"), item("Select All", #selector(NSText.selectAll), "a")]
        let window = [item("New Task", #selector(AppController.newTask), "n", to: target), item("Close", #selector(NSWindow.performClose), "w"), item("Minimize", #selector(NSWindow.performMiniaturize), "m"),
                      item("Zoom", #selector(NSWindow.performZoom)), .separator(), item("Helios", #selector(AppController.showMain), "0", to: target)]
        let help = [item("Helios on GitHub", #selector(AppController.showProject), to: target)]
        let bar = NSMenu()
        for (title, items) in [("Helios", app), ("Edit", edit), ("Window", window), ("Help", help)] {
            let menu = NSMenu(title: title), top = NSMenuItem()
            menu.items = items
            top.submenu = menu
            bar.addItem(top)
            if title == "Window" { NSApp.windowsMenu = menu }
            if title == "Help" { NSApp.helpMenu = menu }
        }
        return bar
    }
}
