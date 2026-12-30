import HeliosCore
import HeliosTestSupport
import Synchronization
import Testing
@testable import HeliosSystem

/// Stands in for macOS. Counts what it is asked and lets a test change the answers.
private final class FakeMacOS: PermissionProbing {
    struct State {
        var any = false, all = false, apps: Set<String> = [], screen = false
        var devices: [PermissionKind: PermissionState] = [:]
        var asked: [String] = []
        /// After this many questions about one app the user has clicked Allow.
        var grantsAfter = Int.max
    }
    let state: Mutex<State>
    init(_ state: State = State()) { self.state = Mutex(state) }
    var asked: [String] { state.withLock { $0.asked } }

    func trustedAtAll() -> Bool { state.withLock { $0.any } }
    func trustedForAll() -> Bool { state.withLock { $0.all } }
    func trusted(for bundleID: String, prompt: Bool) -> Bool {
        state.withLock {
            $0.asked.append(prompt ? "prompt \(bundleID)" : bundleID)
            if $0.asked.filter({ $0 == bundleID }).count >= $0.grantsAfter { $0.apps.insert(bundleID) }
            return $0.all || $0.apps.contains(bundleID)
        }
    }
    func canCapture() -> Bool { state.withLock { $0.screen } }
    func askCapture() -> Bool { state.withLock { $0.asked.append("capture"); return $0.screen } }
    func access(_ kind: PermissionKind) async -> PermissionState { state.withLock { $0.devices[kind] ?? .notGranted } }
    func ask(_ kind: PermissionKind) async -> PermissionState { state.withLock { $0.asked.append("ask \(kind)"); $0.devices[kind] = .granted; return .granted } }
}

@MainActor struct PermissionManagerTests {
    @Test func someAppsIsNotAll() async {
        let macOS = FakeMacOS(.init(any: true, apps: ["com.apple.finder"])), manager = PermissionManager(probe: macOS)
        await manager.refresh()
        #expect(manager.states[.control] == .someApps)
        #expect(manager.canControl("com.apple.finder") && !manager.canControl("com.apple.mail") && !manager.canControlAllApps())
        macOS.state.withLock { $0.all = true }
        await manager.refresh()
        #expect(manager.states[.control] == .granted && manager.canControl("com.apple.mail"))
        macOS.state.withLock { $0.any = false; $0.all = false }
        await manager.refresh()
        #expect(manager.states[.control] == .notGranted)
    }

    /// The user can take an app back at any time, so an answer is only good for the moment.
    @Test func neverCached() {
        let macOS = FakeMacOS(.init(any: true, apps: ["a"])), manager = PermissionManager(probe: macOS)
        for _ in 0..<3 { #expect(manager.canControl("a")) }
        #expect(macOS.asked == ["a", "a", "a"])
        macOS.state.withLock { $0.apps = [] }
        #expect(!manager.canControl("a"))
    }

    @Test func requestWaitsForGrant() async {
        let macOS = FakeMacOS(.init(grantsAfter: 3)), clock = ManualClock(), manager = PermissionManager(probe: macOS, clock: clock), start = clock.now
        let answer = Task { await manager.requestControl(of: "a") }
        await clock.advance(by: .seconds(3))
        #expect(await answer.value)
        #expect(start.duration(to: clock.now) == .seconds(3))
        #expect(macOS.asked.filter { $0.hasPrefix("prompt") } == ["prompt a"], "macOS's dialog is shown once, not every second")
    }

    @Test func requestGivesUp() async {
        let macOS = FakeMacOS(), clock = ManualClock(), manager = PermissionManager(probe: macOS, clock: clock)
        let answer = Task { await manager.requestControl(of: "a") }
        await clock.advance(by: .seconds(120))
        #expect(await answer.value == false)
    }

    @Test func requestIsShortIfAlreadyAllowed() async {
        let macOS = FakeMacOS(.init(any: true, apps: ["a"])), manager = PermissionManager(probe: macOS)
        #expect(await manager.requestControl(of: "a"))
        #expect(!macOS.asked.contains("prompt a"))
    }

    /// Trying to capture before the user agreed makes macOS show dialogs out of nowhere.
    @Test func captureNotProbedBeforeGrant() async {
        let macOS = FakeMacOS(), manager = PermissionManager(probe: macOS)
        await manager.refresh()
        #expect(manager.states[.screen] == .notGranted)
        #expect(macOS.asked.isEmpty, "looking must not ask")
        _ = await manager.request(.screen)
        #expect(macOS.asked == ["capture"])
    }

    @Test func devicesAreAskedOnlyOnRequest() async {
        let macOS = FakeMacOS(.init(devices: [.camera: .granted])), manager = PermissionManager(probe: macOS)
        await manager.refresh()
        #expect(manager.states[.camera] == .granted && manager.states[.microphone] == .notGranted && macOS.asked.isEmpty)
        #expect(await manager.request(.microphone) == .granted)
        #expect(manager.states[.microphone] == .granted)
    }
}
