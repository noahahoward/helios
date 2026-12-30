import HeliosCore
import HeliosTestSupport
import Synchronization
import Testing
@testable import HeliosSystem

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
        #expect(macOS.state.withLock { $0.checked.filter { $0 == "a" } }.count == 3)
        macOS.state.withLock { $0.apps = [] }
        #expect(!manager.canControl("a"))
    }

    @Test func requestWaitsForGrant() async {
        let macOS = FakeMacOS(.init(grantsAfter: 3)), clock = ManualClock(), manager = PermissionManager(probe: macOS, clock: clock), start = clock.now
        let answer = Task { await manager.requestControl(of: "a") }
        await clock.advance(by: .seconds(3))
        #expect(await answer.value)
        #expect(start.duration(to: clock.now) == .seconds(3))
        #expect(macOS.asked == ["prompt a"], "macOS's dialog is shown once, not every second")
    }

    @Test func requestGivesUp() async {
        let macOS = FakeMacOS(), clock = ManualClock(), manager = PermissionManager(probe: macOS, clock: clock)
        let answer = Task { await manager.requestControl(of: "a") }
        await clock.advance(by: .seconds(120))
        #expect(await answer.value == false)
    }

    /// macOS's dialog is about one app, but the user may well choose another one there.
    @Test func anyAppEndsTheFirstRequest() async {
        let macOS = FakeMacOS(), clock = ManualClock(), manager = PermissionManager(probe: macOS, clock: clock), start = clock.now
        let answer = Task { (state: await manager.request(.control), after: start.duration(to: clock.now)) }
        await clock.advance(by: .seconds(2))
        macOS.state.withLock { $0.any = true; $0.apps = ["com.apple.Safari"] }
        await clock.advance(by: .seconds(1))
        await clock.advance(by: .seconds(120), sleepers: 0)       // so that a mistake fails here and does not wait for ever
        let (state, after) = await answer.value
        #expect(state == .someApps && after == .seconds(3))
        #expect(macOS.asked == ["prompt com.apple.finder"])
    }

    /// The page shows what is true now, not what was true when it was opened.
    @Test func knowsWhichAppsAreAllowed() async {
        let macOS = FakeMacOS(.init(any: true, apps: ["com.apple.finder", "com.apple.mail"])), manager = PermissionManager(probe: macOS)
        manager.remember("com.apple.Safari", name: "Safari")
        manager.remember("com.apple.mail", name: "Mail")
        manager.remember("com.apple.Safari", name: "Safari")
        await manager.refresh()
        #expect(manager.apps.map(\.name) == ["Safari", "Mail", "Finder"], "the last one used comes first, each only once, and Finder is always there")
        #expect(manager.apps.map(\.isAllowed) == [false, true, true])
        macOS.state.withLock { $0.apps = ["com.apple.Safari"] }
        await manager.refresh()
        #expect(manager.apps.map(\.isAllowed) == [true, false, false], "given and taken back in System Settings")
        for number in 0..<30 { manager.remember("app\(number)", name: "App \(number)") }
        #expect(manager.apps.count == 10)
    }

    @Test func requestIsShortIfAlreadyAllowed() async {
        let macOS = FakeMacOS(.init(any: true, apps: ["a"])), manager = PermissionManager(probe: macOS)
        #expect(await manager.requestControl(of: "a"))
        #expect(macOS.asked.isEmpty)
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
