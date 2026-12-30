import AppKit
import HeliosAgent
import HeliosCore
import HeliosSystem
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
        let states = [activity(.thinking, step: 2), activity(.saying("Opening the Save dialog"), step: 3), activity(.paused, step: 3), activity(.saying("Typing the total"), step: 4, open: true),
                      activity(.done("18% of 2,450 is 441.")), activity(.failed(HeliosError(.controlNotAllowed, subject: "Mail"))), activity(.done(long))]
        try Snapshot.view("hud", width: 500, dark: dark, VStack(spacing: 14) {
            ForEach(Array(states.enumerated()), id: \.offset) { _, state in HUDView(activity: state, isOpen: .constant(!state.plan.isEmpty)) }
        }.padding(20))
    }

    @Test(arguments: [false, true]) func commandBar(dark: Bool) throws {
        func bar(running: Bool, text: String, followUp: CommandBarModel.FollowUp?) -> some View {
            let model = CommandBarModel(send: { _ in }, add: { _ in }, queue: { _ in }, close: {})
            model.open(over: nil, taskRuns: running, history: [], followUp: followUp)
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
        await manager.refresh()
        let apps = [("com.apple.finder", "Finder"), ("com.apple.Safari", "Safari"), ("com.apple.mail", "Mail")].map { AppRef(pid: 1, bundleID: $0.0, name: $0.1) }
        try Snapshot.view("permissions", width: 780, height: 680, dark: dark, PermissionsPage(permissions: manager, apps: apps))
    }

    @Test(arguments: [false, true]) func settingsPages(dark: Bool) throws {
        try Snapshot.view("settings-general", width: 520, height: 170, dark: dark, GeneralSettings(settings: settings))
        try Snapshot.view("settings-agent", width: 520, height: 230, dark: dark, AgentSettings(settings: settings))
        try Snapshot.view("settings-shortcuts", width: 520, height: 260, dark: dark, ShortcutSettings(settings: settings, changed: { _ in nil }))
    }

    @Test(arguments: [false, true]) func firstRun(dark: Bool) async throws {
        let manager = PermissionManager(probe: SomeMac(apps: []))
        await manager.refresh()
        try Snapshot.view("first-run-1", width: 560, height: 400, dark: dark, Onboarding(permissions: manager))
        try Snapshot.view("first-run-2", width: 560, height: 400, dark: dark, Onboarding(permissions: manager, page: .apps))
    }

    @Test(arguments: [false, true]) func tasksPage(dark: Bool) throws {
        try Snapshot.view("tasks-empty", width: 780, height: 500, dark: dark, TasksPage(requests: [], shortcut: "⌃⌥Space"))
    }
}
