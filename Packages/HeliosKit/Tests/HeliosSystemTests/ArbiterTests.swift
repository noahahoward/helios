import HeliosCore
import HeliosTestSupport
import Synchronization
import Testing
@testable import HeliosSystem

struct ArbiterTests {
    @Test func strongerHoldWins() {
        let arbiter = Arbiter()
        #expect(arbiter.current == nil)
        arbiter.hold(.user)
        arbiter.hold(.voice)
        #expect(arbiter.current == .user)
        arbiter.hold(.stopped)
        #expect(arbiter.current == .stopped)
    }

    /// The end of a sentence must not end the pause the user made by grabbing the mouse.
    @Test func weakReleaseDoesNothing() {
        let arbiter = Arbiter()
        arbiter.hold(.voice)
        arbiter.hold(.user)
        arbiter.release(.voice)
        #expect(arbiter.current == .user)
        arbiter.release(.button)
        #expect(arbiter.current == .user)
        arbiter.release(.user)
        #expect(arbiter.current == nil)
    }

    @Test func aStrongReleaseClearsTheWeakerOnesToo() {
        let arbiter = Arbiter()
        for reason in [HoldReason.voice, .button, .user] { arbiter.hold(reason) }
        arbiter.release(.user)
        #expect(arbiter.current == nil)
    }

    /// A new task clears an old stop. It must not clear the lock: nobody is there to watch.
    @Test func onlyUnlockingEndsTheLock() {
        let arbiter = Arbiter()
        arbiter.session(isLocked: true)
        arbiter.hold(.stopped)
        arbiter.release(.stopped)
        #expect(arbiter.current == .locked)
        arbiter.release(.locked)
        #expect(arbiter.current == .locked, "still locked, so Continue does nothing")
        arbiter.session(isLocked: false)
        #expect(arbiter.current == .locked, "unlocking alone does not go on either")
        arbiter.hold(.user)
        arbiter.release(.locked)
        #expect(arbiter.current == nil)
    }

    @Test func epochRisesOnHold() {
        let arbiter = Arbiter()
        for reason in [HoldReason.button, .user, .locked, .stopped] {
            let before = arbiter.epoch
            arbiter.hold(reason)
            #expect(arbiter.epoch.value > before.value, "\(reason) ends the action in progress")
        }
        arbiter.release(.stopped)
        arbiter.release(.locked)
        let before = arbiter.epoch
        arbiter.hold(.voice)
        arbiter.release(.voice)
        #expect(arbiter.epoch == before, "speaking lets the action in progress finish")
    }

    @Test func waitUntilClearReturnsAfterRelease() async throws {
        let arbiter = Arbiter(), passed = Mutex(false)
        try await arbiter.waitUntilClear()                          // nothing holds
        arbiter.hold(.user)
        let waiting = Task { try await arbiter.waitUntilClear(); passed.withLock { $0 = true } }
        #expect(await eventually { arbiter.waiting == 1 })
        arbiter.release(.voice)
        #expect(!passed.withLock { $0 })
        arbiter.release(.user)
        try await waiting.value
        #expect(passed.withLock { $0 })
    }

    @Test func waitingEndsWhenStopped() async {
        let arbiter = Arbiter()
        arbiter.hold(.user)
        let waiting = Task { try await arbiter.waitUntilClear() }
        #expect(await eventually { arbiter.waiting == 1 })
        arbiter.hold(.stopped)
        await #expect(throws: HeliosError(.stopped)) { try await waiting.value }
        await #expect(throws: HeliosError(.stopped)) { try await arbiter.waitUntilClear() }
    }

    @Test func waitingEndsWhenCancelled() async {
        let arbiter = Arbiter()
        arbiter.hold(.user)
        let waiting = Task { try await arbiter.waitUntilClear() }
        #expect(await eventually { arbiter.waiting == 1 })
        waiting.cancel()
        await #expect(throws: CancellationError.self) { try await waiting.value }
        #expect(arbiter.waiting == 0)
    }
}
