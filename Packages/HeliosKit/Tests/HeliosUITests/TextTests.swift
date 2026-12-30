import HeliosAgent
import HeliosCore
import HeliosSystem
import Testing
@testable import HeliosUI

struct HUDTextTests {
    @Test(arguments: [
        (Activity.Phase.starting("MiniCPM-o 5.5"), "Starting MiniCPM-o 5.5…"), (.reading("Safari"), "Reading Safari"), (.thinking, "Thinking…"),
        (.saying("Opening the Save dialog"), "Opening the Save dialog"), (.checking, "Checking the result"), (.waitingForUser, "Waiting for you"),
        (.paused, "Paused. You are in control."), (.helper("reading 3 of 14 files"), "Helper is working: reading 3 of 14 files"), (.stopping, "Stopping…"),
        (.stopped, "Stopped"), (.done("It is 441."), "It is 441."), (.done(""), "Done"), (.unconfirmed, "Finished, but I could not confirm it"),
        (.failed(HeliosError(.stuck)), "Helios is stuck."),
    ])
    func hudTexts(phase: Activity.Phase, text: String) { #expect(phase.text == text) }

    @Test func answerSize() {
        #expect(!Activity.Phase.done(String(repeating: "a", count: 200)).needsRoom)
        #expect(Activity.Phase.done(String(repeating: "a", count: 201)).needsRoom)
        #expect(!Activity.Phase.saying(String(repeating: "a", count: 500)).needsRoom)
    }

    /// Stop and pause must be there exactly as long as something can be stopped.
    @Test func whatCanBeDone() {
        for phase in [Activity.Phase.starting("x"), .reading("x"), .thinking, .saying("x"), .checking, .waitingForUser, .helper("x")] { #expect(phase.isRunning && !phase.isOver && !phase.isPaused) }
        #expect(Activity.Phase.paused.isRunning && Activity.Phase.paused.isPaused)
        for phase in [Activity.Phase.stopped, .done("x"), .unconfirmed, .failed(HeliosError(.stuck))] { #expect(!phase.isRunning && phase.isOver) }
        #expect(!Activity.Phase.idle.isRunning && !Activity.Phase.idle.isOver)
    }
}

@MainActor struct MenuTests {
    private func titles(_ status: MenuStatus) -> [String] { MenuEntry.entries(for: status).map { $0 == .line ? "-" : $0.title } }
    private let base = MenuStatus(modelName: "MiniCPM-o 5.5", modelState: "Ready", modelRuns: true, phase: .idle, summon: "⌃⌥Space", pause: "⌃⌥P", stop: "Escape")

    @Test func menuItems() {
        #expect(titles(base) == ["Ask Helios…", "-", "MiniCPM-o 5.5 · Ready", "Stop model", "-", "Open Helios", "Settings…", "Quit Helios"])
        var running = base
        running.phase = .thinking
        #expect(titles(running) == ["Ask Helios…", "-", "MiniCPM-o 5.5 · Ready", "Stop model", "-", "Pause", "Stop task", "-", "Open Helios", "Settings…", "Quit Helios"])
        running.phase = .paused
        #expect(titles(running).contains("Continue") && !titles(running).contains("Pause"))
        var empty = base
        empty.modelName = nil
        #expect(titles(empty) == ["Ask Helios…", "-", "Open Helios", "Settings…", "Quit Helios"], "nothing that does nothing")
        var stopped = base
        stopped.modelRuns = false
        stopped.modelState = "Stopped"
        #expect(titles(stopped).contains("Start model"))
    }

    @Test func symbolSaysWhatIsGoingOn() {
        #expect(MenuStatus.symbol(for: .idle) == "sun.max")
        #expect(MenuStatus.symbol(for: .thinking) == "sun.max.fill")
        #expect(MenuStatus.symbol(for: .paused) == "pause.circle")
        #expect(MenuStatus.symbol(for: .done("x")) == "sun.max")
    }
}

struct PermissionTextTests {
    @Test func permissionRowTexts() {
        #expect(PermissionText.state(.control, .notGranted) == "Not allowed")
        #expect(PermissionText.state(.control, .granted) == "Allowed for all apps")
        #expect(PermissionText.state(.control, .someApps, apps: []) == "Allowed for some apps")
        #expect(PermissionText.state(.control, .someApps, apps: ["Finder", "Safari"]) == "Allowed for some apps (Finder, Safari)")
        #expect(PermissionText.state(.control, .someApps, apps: ["Finder", "Safari", "Mail", "Notes"]) == "Allowed for some apps (Finder, Safari, Mail, …)")
        #expect(PermissionText.state(.speechFiles, .granted) == "Installed" && PermissionText.state(.speechFiles, .notGranted) == "Not installed")
        #expect(PermissionText.state(.camera, .unavailable) == "Not available on this Mac")
    }

    @Test func everyRowExplainsItself() {
        for kind in PermissionKind.allCases { #expect(!PermissionText.title(kind).isEmpty && PermissionText.why(kind).hasSuffix(".")) }
    }
}
