import AppKit
import HeliosAgent
import HeliosCore
@testable import HeliosSystem
import HeliosTestSupport
import SwiftUI
import Testing
@testable import HeliosUI

/// macOS as it might be on somebody's Mac.
private struct SomeMac: PermissionProbing {
    var apps: Set<String> = ["com.apple.finder", "com.apple.Safari"]
    func trustedAtAll() -> Bool { !apps.isEmpty }
    func trustedForAll() -> Bool { false }
    func trusted(for bundleID: String, prompt: Bool) -> Bool { apps.contains(bundleID) }
    func canCapture() -> Bool { false }
    func askCapture() -> Bool { false }
    func access(_ kind: PermissionKind) async -> PermissionState { kind == .microphone ? .granted : .notGranted }
    func ask(_ kind: PermissionKind) async -> PermissionState { .granted }
}

@MainActor @Suite(.serialized) struct PageSnapshotTests {
    private let settings = Settings(suite: "/tmp/helios-no-such-store")
    private func activity(_ phase: Activity.Phase, step: Int = 0, open: Bool = false) -> Activity {
        var activity = Activity()
        activity.phase = phase
        activity.step = step
        if open {
            activity.plan = [PlanItem(text: "Open Numbers", done: true), PlanItem(text: "Fill in the total", done: false), PlanItem(text: "Export as PDF", done: false)]
            activity.recent = ["Opening Numbers", "Selecting the empty cell"]
        }
        return activity
    }

    @Test(arguments: [false, true]) func hud(dark: Bool) throws {
        let long = "The folder holds 14 invoices from January to December. " + String(repeating: "Each of them names a customer, an amount and a date. ", count: 9)
        var next = activity(.reading("Mail"), step: 1)
        next.earlier = .done("18% of 2,450 is 441.")
        let states = [activity(.thinking, step: 2), next, activity(.failed(HeliosError(.stopIncomplete))), activity(.saying("Opening the Save dialog"), step: 3), activity(.paused, step: 3), activity(.saying("Typing the total"), step: 4, open: true),
                      activity(.done("18% of 2,450 is 441.")), activity(.failed(HeliosError(.controlNotAllowed, subject: "Mail"))), activity(.done(long))]
        try Snapshot.view("hud", width: 500, dark: dark, VStack(spacing: 14) {
            ForEach(Array(states.enumerated()), id: \.offset) { _, state in HUDView(activity: state, isOpen: .constant(!state.plan.isEmpty)) }
        }.padding(20))
    }

    @Test(arguments: [false, true]) func commandBar(dark: Bool) throws {
        func bar(running: Bool, text: String, followUp: CommandBarModel.FollowUp?) -> some View {
            let model = CommandBarModel(taskRuns: { running }, send: { _ in }, add: { _ in }, close: {})
            model.open(over: nil, history: [], followUp: followUp)
            model.text = text
            return CommandBarView(model: model)
        }
        try Snapshot.view("bar", width: 680, dark: dark, VStack(spacing: 14) {
            bar(running: false, text: "", followUp: .init(id: .make(), request: "Make a folder called Receipts"))
            bar(running: true, text: "Use the blue one, not the red one", followUp: nil)
        }.padding(20))
    }

    @Test(arguments: [false, true]) func permissions(dark: Bool) async throws {
        let manager = PermissionManager(probe: SomeMac())
        manager.remember("com.apple.mail", name: "Mail")
        manager.remember("com.apple.Safari", name: "Safari")
        await manager.refresh()
        try Snapshot.view("permissions", width: 780, height: 680, dark: dark, PermissionsPage(permissions: manager))
    }

    @Test(arguments: [false, true]) func settingsPages(dark: Bool) throws {
        try Snapshot.view("settings-general", width: 520, height: 170, dark: dark, GeneralSettings(settings: settings))
        try Snapshot.view("settings-agent", width: 520, height: 110, dark: dark, AgentSettings(settings: settings))
        let macOS = FakeRegistrar(), shortcuts = Shortcuts(center: HotkeyCenter(registrar: macOS), settings: settings, pressed: { _ in })
        macOS.taken = [settings[.pauseShortcut]]
        shortcuts.start()
        try Snapshot.view("settings-shortcuts", width: 520, height: 280, dark: dark, ShortcutSettings(shortcuts: shortcuts))
    }

    @Test(arguments: [false, true]) func firstRun(dark: Bool) async throws {
        let manager = PermissionManager(probe: SomeMac(apps: []))
        await manager.refresh()
        try Snapshot.view("first-run-1", width: 560, height: 400, dark: dark, Onboarding(permissions: manager))
        try Snapshot.view("first-run-2", width: 560, height: 400, dark: dark, Onboarding(permissions: manager, page: .apps))
    }

    /// The user switches Helios on in System Settings and comes back. The page has to know without being asked.
    @Test func thePagesKeepUpWithSystemSettings() async throws {
        for page in [0, 1] {
            let macOS = FakeMacOS(), manager = PermissionManager(probe: macOS)
            let host = NSHostingView(rootView: Group { if page == 0 { Onboarding(permissions: manager, page: .apps) } else { PermissionsPage(permissions: manager) } })
            let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 500), styleMask: [.borderless], backing: .buffered, defer: true)
            window.isReleasedWhenClosed = false
            window.contentView = host
            host.layoutSubtreeIfNeeded()
            for _ in 0..<200 where manager.states.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
            #expect(manager.states[.control] == .notGranted, "it looks when it appears")
            macOS.state.withLock { $0.any = true; $0.apps = ["com.apple.finder"] }
            NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
            for _ in 0..<200 where manager.states[.control] != .someApps { try await Task.sleep(for: .milliseconds(10)) }
            #expect(manager.states[.control] == .someApps && manager.apps[0].isAllowed)
        }
    }

    @Test(arguments: [false, true]) func tasksPage(dark: Bool) throws {
        try Snapshot.view("tasks-empty", width: 780, height: 500, dark: dark, TasksPage(requests: [], shortcut: "⌃⌥Space"))
    }
}
