import Foundation
import Synchronization
import Testing
@testable import HeliosCore

struct StopSignalTests {
    @Test func stopTripsOnce() {
        let signal = StopSignal(), reasons = Mutex<[StopReason]>([])
        let subscription = signal.onTrip { reason in reasons.withLock { $0.append(reason) } }
        signal.trip(.hotkey)
        signal.trip(.button)
        #expect(reasons.withLock { $0 } == [.hotkey])
        _ = signal.token()
        signal.trip(.voice)
        #expect(reasons.withLock { $0 } == [.hotkey, .voice])
        subscription.cancel()
        _ = signal.token()
        signal.trip(.quit)
        #expect(reasons.withLock { $0 }.count == 2)
    }

    @Test func stopIsPerToken() throws {
        let signal = StopSignal(), before = signal.token()
        #expect(!signal.isTripped(since: before))
        let another = signal.token()
        #expect(!signal.isTripped(since: before), "giving out a token stops nobody")
        signal.trip(.button)
        #expect(signal.isTripped(since: before) && signal.isTripped(since: another))
        #expect(throws: HeliosError.self) { try signal.check(since: before) }
        let after = signal.token()
        #expect(!signal.isTripped(since: after))
        #expect(signal.isTripped(since: before), "what was stopped stays stopped")
        #expect(throws: Never.self) { try signal.check(since: after) }
    }

    @Test func stopFromManyThreads() {
        let signal = StopSignal(), runs = Mutex(0)
        let subscription = signal.onTrip { _ in runs.withLock { $0 += 1 } }
        DispatchQueue.concurrentPerform(iterations: 100) { _ in signal.trip(.hotkey) }
        #expect(runs.withLock { $0 } == 1)
        subscription.cancel()
    }

    /// A handler may hold something that holds a subscription. Letting go of it inside the lock would lock twice and crash.
    @Test func aSubscriptionInsideAHandlerEndsWithIt() {
        final class Holder: Sendable {
            let inner: StopSubscription
            init(_ inner: StopSubscription) { self.inner = inner }
        }
        let signal = StopSignal(), runs = Mutex(0)
        var holder: Holder? = Holder(signal.onTrip { _ in runs.withLock { $0 += 1 } })
        let outer = signal.onTrip { [holder] _ in _ = holder }
        holder = nil
        outer.cancel()
        signal.trip(.button)
        #expect(runs.withLock { $0 } == 0)
    }

    @Test func aForgottenSubscriptionEnds() {
        let signal = StopSignal(), runs = Mutex(0)
        _ = signal.onTrip { _ in runs.withLock { $0 += 1 } }
        signal.trip(.button)
        #expect(runs.withLock { $0 } == 0)
    }
}
