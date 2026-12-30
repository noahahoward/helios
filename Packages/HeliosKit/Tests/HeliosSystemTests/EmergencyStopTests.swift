import Foundation
import HeliosCore
import HeliosTestSupport
import Synchronization
import Testing
@testable import HeliosSystem

struct EmergencyStopTests {
    private let signal = StopSignal(), arbiter = Arbiter()

    @Test func partsRunInOrder() async {
        let stop = EmergencyStop(signal: signal, arbiter: arbiter), seen = Mutex<[StopPart]>([])
        for (i, part) in StopPart.allCases.enumerated().reversed() { stop.register(part, order: i) { seen.withLock { $0.append(part) } } }
        stop.trigger(.hotkey)
        #expect(await stop.confirmed(within: .seconds(2)))
        #expect(seen.withLock { $0 } == [.input, .cursor, .orchestrator, .engines, .handoffs, .audio, .camera, .prompts])
    }

    /// Nothing new may start between the key press and the first part.
    @Test func holdComesFirst() async {
        let stop = EmergencyStop(signal: signal, arbiter: arbiter), token = signal.token(), first = Mutex<(HoldReason?, Bool)>((nil, false))
        stop.register(.input, order: 1) { [arbiter, signal] in first.withLock { $0 = (arbiter.current, signal.isTripped(since: token)) } }
        stop.trigger(.button)
        #expect(arbiter.current == .stopped && signal.isTripped(since: token), "already when trigger returns")
        #expect(await stop.confirmed(within: .seconds(2)))
        #expect(first.withLock { $0 } == (.stopped, true))
    }

    @Test func aHangingPartDoesNotBlock() async {
        let stop = EmergencyStop(signal: signal, arbiter: arbiter), ran = Mutex<ContinuousClock.Instant?>(nil), free = DispatchSemaphore(value: 0)
        stop.register(.engines, order: 4) { free.wait() }
        stop.register(.handoffs, order: 5) { ran.withLock { $0 = .now } }
        let start = ContinuousClock.now
        stop.trigger(.hotkey)
        #expect(await eventually { ran.withLock { $0 } != nil })
        #expect(ran.withLock { $0 }! - start < .milliseconds(400), "it waits 100 ms for the hanging part, not for ever")
        // Not everything is idle, so Helios may not claim to have stopped.
        #expect(await stop.confirmed(within: .milliseconds(100)) == false)
        free.signal()
        #expect(await stop.confirmed(within: .seconds(2)))
    }

    /// If something did not let go the first time, pressing again has to help.
    @Test func secondPressRunsAgain() async {
        let stop = EmergencyStop(signal: signal, arbiter: arbiter), runs = Mutex(0)
        stop.register(.input, order: 1) { runs.withLock { $0 += 1 } }
        stop.trigger(.hotkey)
        #expect(await stop.confirmed(within: .seconds(2)))
        stop.trigger(.hotkey)
        #expect(await stop.confirmed(within: .seconds(2)))
        #expect(runs.withLock { $0 } == 2)
    }
}

struct MainThreadWatchdogTests {
    @Test func watchdogTripsAfterTheLimit() async {
        let hung = Mutex<ContinuousClock.Instant?>(nil), answers = Mutex(true), asked = Mutex<ContinuousClock.Instant?>(nil)
        let dog = MainThreadWatchdog(limit: .milliseconds(300), ping: { answer in
            if answers.withLock({ $0 }) { answer() } else { asked.withLock { $0 = $0 ?? .now } }
        }, onHang: { hung.withLock { $0 = $0 ?? .now } })
        dog.start()
        try? await Task.sleep(for: .milliseconds(700))
        #expect(hung.withLock { $0 } == nil, "everything answers")
        answers.withLock { $0 = false }
        #expect(await eventually { hung.withLock { $0 } != nil })
        #expect(hung.withLock { $0 }! - asked.withLock { $0 }! >= .milliseconds(290))
        dog.stop()
    }

    /// The task ended while the main thread was still busy. A late answer must not stop the next one.
    @Test func aStoppedWatchdogIsQuiet() async {
        let hangs = Mutex(0), asked = Mutex(false), dog = MainThreadWatchdog(limit: .milliseconds(200), ping: { _ in asked.withLock { $0 = true } }, onHang: { hangs.withLock { $0 += 1 } })
        dog.start()
        #expect(await eventually { asked.withLock { $0 } })
        dog.stop()
        try? await Task.sleep(for: .milliseconds(400))
        #expect(hangs.withLock { $0 } == 0)
    }
}

@MainActor struct SessionMonitorTests {
    private let arbiter = Arbiter()

    /// After unlocking, somebody else may sit at the Mac. Helios goes on only when it is told to.
    @Test func lockHolds() {
        let monitor = SessionMonitor(arbiter: arbiter)
        monitor.changed(.screenLocked, true)
        #expect(arbiter.current == .locked && monitor.isLocked)
        monitor.changed(.screenLocked, false)
        #expect(arbiter.current == .locked && !monitor.isLocked)
        arbiter.release(.locked)
        #expect(arbiter.current == nil)
    }

    /// The Mac wakes up with its screen still locked.
    @Test func wakingIsNotUnlocking() {
        let monitor = SessionMonitor(arbiter: arbiter)
        monitor.changed(.screenLocked, true)
        monitor.changed(.asleep, true)
        monitor.changed(.asleep, false)
        #expect(monitor.isLocked)
        arbiter.release(.locked)
        #expect(arbiter.current == .locked)
        monitor.changed(.screenLocked, false)
        #expect(!monitor.isLocked)
    }

    @Test(arguments: [([:], true), (["kCGSSessionOnConsoleKey": true], false), (["kCGSSessionOnConsoleKey": true, "CGSSessionScreenIsLocked": true], true), (["kCGSSessionOnConsoleKey": false], true)]
          as [([String: Bool], Bool)])
    func looksWhenItStarts(session: [String: Bool], held: Bool) {
        let monitor = SessionMonitor(arbiter: arbiter)
        monitor.look(at: session.isEmpty ? nil : session)
        #expect(monitor.isLocked == held, "if macOS does not say, assume nobody is there")
    }
}
