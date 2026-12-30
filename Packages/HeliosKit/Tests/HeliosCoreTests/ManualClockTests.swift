import HeliosTestSupport
import Synchronization
import Testing

/// Many tests stand on this clock, so it gets tests of its own.
struct ManualClockTests {
    @Test func sleepersWakeOnlyWhenDue() async {
        let clock = ManualClock(), woken = Mutex<Set<Int>>([])
        await withTaskGroup { group in
            for n in [3, 1, 2] {
                group.addTask { try? await clock.sleep(for: .seconds(n)); woken.withLock { _ = $0.insert(n) } }
            }
            await clock.advance(by: .milliseconds(1500), sleepers: 3)
            #expect(await eventually { woken.withLock { $0 } == [1] })
            #expect(clock.sleeping == 2)
            await clock.advance(by: .seconds(5), sleepers: 1)
            #expect(await eventually { woken.withLock { $0 } == [1, 2, 3] })
        }
    }

    /// The code that waits sees the moment it asked for, not the end of the jump.
    @Test func wakesAtTheRightMoment() async {
        let clock = ManualClock(), start = clock.now
        async let moment: Duration = { try? await clock.sleep(for: .seconds(2)); return start.duration(to: clock.now) }()
        await clock.advance(by: .seconds(2))
        #expect(await moment == .seconds(2))
    }

    @Test func aLoopOfSleepsRunsAsOftenAsTheTimeAllows() async {
        let clock = ManualClock(), rounds = Mutex(0)
        let task = Task { while !Task.isCancelled { try await clock.sleep(for: .milliseconds(33)); rounds.withLock { $0 += 1 } } }
        await clock.advance(by: .milliseconds(100))
        #expect(rounds.withLock { $0 } == 3)
        task.cancel()
        await #expect(throws: CancellationError.self) { try await task.value }
        #expect(clock.sleeping == 0)
    }
}
