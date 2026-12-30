import Carbon.HIToolbox
import HeliosCore
import HeliosTestSupport
import Synchronization
import Testing
@testable import HeliosSystem

/// Stands in for macOS' list of shortcuts.
@MainActor private final class FakeRegistrar: HotkeyRegistering {
    var active: [UInt32: Hotkey] = [:]
    var taken: Set<Hotkey> = []
    func register(_ key: Hotkey, id: UInt32) -> Bool {
        guard !taken.contains(key), !active.values.contains(key) else { return false }
        active[id] = key
        return true
    }
    func unregister(id: UInt32) { active[id] = nil }
    func press(_ key: Hotkey) { for (id, other) in active where other == key { HotkeyTable.fire(id: id, down: true) } }
    func release(_ key: Hotkey) { for (id, other) in active where other == key { HotkeyTable.fire(id: id, down: false) } }
}

@MainActor struct HotkeyLabelTests {
    @Test func labels() {
        #expect(Hotkey(keyCode: 49, carbonModifiers: UInt32(controlKey | optionKey)).label == "⌃⌥Space")
        #expect(Hotkey(keyCode: 53, carbonModifiers: 0).label == "Escape")
        #expect(Hotkey(keyCode: 96, carbonModifiers: UInt32(cmdKey | shiftKey | controlKey | optionKey)).label == "⌃⌥⇧⌘F5", "in the order macOS uses in menus")
        #expect(Hotkey(keyCode: 35, carbonModifiers: UInt32(controlKey)).label.count == 2)
    }

    @Test func refusesBareLetters() {
        let bare = Hotkey(keyCode: 0, carbonModifiers: 0), shifted = Hotkey(keyCode: 0, carbonModifiers: UInt32(shiftKey)), escape = Hotkey(keyCode: 53, carbonModifiers: 0)
        for role in [HotkeyRole.summon, .pause, .stop] {
            #expect(!bare.isAllowed(for: role) && !shifted.isAllowed(for: role))
            #expect(Hotkey(keyCode: 0, carbonModifiers: UInt32(optionKey)).isAllowed(for: role))
        }
        #expect(escape.isAllowed(for: .stop) && !escape.isAllowed(for: .summon))
    }

    @Test func defaultsMatchPlan() {
        let settings = Settings(suite: "/tmp/helios-no-such-store")
        #expect(settings[.summonShortcut].label == "⌃⌥Space")
        #expect(settings[.pauseShortcut] == Hotkey(keyCode: 35, carbonModifiers: UInt32(controlKey | optionKey)))
        #expect(settings[.stopShortcut].label == "Escape")
    }
}

@MainActor struct HotkeyCenterTests {
    private let summon = Hotkey(keyCode: 49, carbonModifiers: UInt32(controlKey | optionKey)), other = Hotkey(keyCode: 49, carbonModifiers: UInt32(cmdKey | optionKey))
    private let escape = Hotkey(keyCode: 53, carbonModifiers: 0)

    @Test func callsWhatBelongsToTheKey() throws {
        let registrar = FakeRegistrar(), center = HotkeyCenter(registrar: registrar), seen = Mutex<[String]>([])
        try center.set(summon, for: .summon, down: { seen.withLock { $0.append("down") } }, up: { seen.withLock { $0.append("up") } })
        registrar.press(summon)
        registrar.release(summon)
        registrar.press(escape)
        #expect(seen.withLock { $0 } == ["down", "up"])
    }

    /// Escape belongs to the app in front, except while Helios acts.
    @Test func armAndDisarm() throws {
        let registrar = FakeRegistrar(), center = HotkeyCenter(registrar: registrar), stops = Mutex(0)
        try center.set(escape, for: .stop, down: { stops.withLock { $0 += 1 } }, up: {})
        #expect(registrar.active.isEmpty, "choosing the key does not take it yet")
        try center.armStopKey()
        try center.armStopKey()
        #expect(registrar.active.count == 1)
        registrar.press(escape)
        #expect(stops.withLock { $0 } == 1)
        center.disarmStopKey()
        #expect(registrar.active.isEmpty)
        registrar.press(escape)
        #expect(stops.withLock { $0 } == 1)
    }

    /// Better to hear it in the settings than when Helios is about to start.
    @Test func aTakenStopKeyIsFoundWhenItIsChosen() {
        let registrar = FakeRegistrar(), center = HotkeyCenter(registrar: registrar)
        registrar.taken = [escape]
        #expect(throws: HeliosError(.shortcutTaken, subject: "Escape")) { try center.set(escape, for: .stop, down: {}, up: {}) }
        #expect(registrar.active.isEmpty)
    }

    /// Without a stop key Helios must not work. So arming may only succeed if there really is one.
    @Test func aStopKeyThatWasRefusedIsTriedAgain() throws {
        let registrar = FakeRegistrar(), center = HotkeyCenter(registrar: registrar), stops = Mutex(0)
        #expect(throws: HeliosError.self, "nobody has chosen one yet") { try center.armStopKey() }
        registrar.taken = [escape]
        try? center.set(escape, for: .stop, down: { stops.withLock { $0 += 1 } }, up: {})
        #expect(throws: HeliosError(.shortcutTaken, subject: "Escape")) { try center.armStopKey() }
        registrar.taken = []                                        // the other app has quit
        try center.armStopKey()
        registrar.press(escape)
        #expect(stops.withLock { $0 } == 1)
    }

    /// If the new stop key is refused, the one from before has to go on working, whether it is in use right now or not.
    @Test(arguments: [false, true]) func aRefusedStopKeyLeavesTheOldOne(armed: Bool) throws {
        let registrar = FakeRegistrar(), center = HotkeyCenter(registrar: registrar)
        try center.set(escape, for: .stop, down: {}, up: {})
        if armed { try center.armStopKey() }
        registrar.taken = [other]
        #expect(throws: HeliosError.self) { try center.set(other, for: .stop, down: {}, up: {}) }
        try center.armStopKey()
        #expect(Array(registrar.active.values) == [escape])
    }

    /// macOS gives a key only once, also to the app that already has it.
    @Test func choosingTheSameKeyAgainWorks() throws {
        let registrar = FakeRegistrar(), center = HotkeyCenter(registrar: registrar), seen = Mutex<[String]>([])
        try center.set(summon, for: .summon, down: { seen.withLock { $0.append("old") } }, up: {})
        try center.set(summon, for: .summon, down: { seen.withLock { $0.append("new") } }, up: {})
        registrar.press(summon)
        #expect(seen.withLock { $0 } == ["new"])
    }

    @Test func conflictIsReported() throws {
        let registrar = FakeRegistrar(), center = HotkeyCenter(registrar: registrar)
        try center.set(summon, for: .summon, down: {}, up: {})
        registrar.taken = [other]
        #expect(throws: HeliosError(.shortcutTaken, subject: "⌥⌘Space")) { try center.set(other, for: .summon, down: {}, up: {}) }
        #expect(Array(registrar.active.values) == [summon], "the old one still works")
        registrar.taken = []
        try center.set(other, for: .summon, down: {}, up: {})
        #expect(Array(registrar.active.values) == [other], "and is gone once there is a new one")
    }
}

struct PressOrHoldTests {
    @Test(arguments: [(200, ["press"]), (400, ["hold", "release"])])
    func holdVersusPress(milliseconds: Int, expected: [String]) async {
        let clock = ManualClock(), seen = Mutex<[String]>([])
        let key = PressOrHold(clock: clock, onPress: { seen.withLock { $0.append("press") } }, onHold: { seen.withLock { $0.append("hold") } }, onRelease: { seen.withLock { $0.append("release") } })
        key.down()
        _ = await eventually { clock.sleeping == 1 }
        await clock.advance(by: .milliseconds(milliseconds), sleepers: 1)
        if milliseconds > 250 { #expect(await eventually { seen.withLock { $0 } == ["hold"] }) }
        key.up()
        #expect(await eventually { seen.withLock { $0 } == expected })
        await clock.advance(by: .seconds(1), sleepers: 0)
        #expect(seen.withLock { $0 } == expected, "nothing comes later")
    }
}
