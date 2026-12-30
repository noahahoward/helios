import Foundation
import HeliosCore
import Synchronization

/// Why Helios may not act right now. The number is the strength.
public enum HoldReason: Int, CaseIterable, Sendable { case voice = 30, button = 40, user = 50, locked = 90, stopped = 100 }

/// Decides whether Helios may act. The model has no say in it. Works from any thread at any time.
public final class Arbiter: Sendable {
    private struct State {
        var holds: Set<HoldReason> = []
        var sessionIsLocked = false
        var epoch: UInt64 = 0
        var waiting: [UUID: CheckedContinuation<Void, any Error>] = [:]
        var current: HoldReason? { holds.max { $0.rawValue < $1.rawValue } }
    }
    private let state = Mutex(State())

    public init() {}

    /// The strongest reason to wait, nil if Helios may act.
    public var current: HoldReason? { state.withLock { $0.current } }

    /// Rises on every hold except voice. An action carries the epoch of the moment its screen was read, and ends when it moves.
    public var epoch: ActionEpoch { ActionEpoch(value: state.withLock { $0.epoch }) }

    public func hold(_ reason: HoldReason) {
        let ended = state.withLock { state -> [CheckedContinuation<Void, any Error>] in
            state.holds.insert(reason)
            if reason != .voice { state.epoch += 1 }
            guard reason == .stopped else { return [] }
            defer { state.waiting = [:] }
            return Array(state.waiting.values)
        }
        for waiting in ended { waiting.resume(throwing: HeliosError(.stopped)) }
    }

    /// Whether the screen is locked, the Mac asleep or somebody else logged in. Locking holds. Unlocking only makes it possible
    /// to go on; the hold ends with release(.locked).
    public func session(isLocked: Bool) {
        state.withLock { $0.sessionIsLocked = isLocked }
        if isLocked { hold(.locked) }
    }

    /// Ends this hold and every weaker one. A stronger one stays, and so does the lock: only release(.locked) ends it, and only
    /// once the session is unlocked.
    public func release(_ reason: HoldReason) {
        let free = state.withLock { state -> [CheckedContinuation<Void, any Error>] in
            state.holds = state.holds.filter { hold in
                hold == .locked ? reason != .locked || state.sessionIsLocked : hold.rawValue > reason.rawValue
            }
            guard state.holds.isEmpty else { return [] }
            defer { state.waiting = [:] }
            return Array(state.waiting.values)
        }
        for waiting in free { waiting.resume() }
    }

    /// Returns when Helios may act. Throws at once when it was stopped.
    public func waitUntilClear() async throws {
        let id = UUID()
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (waiting: CheckedContinuation<Void, any Error>) in
                let answer: Result<Void, any Error>? = state.withLock { state in
                    if Task.isCancelled { return .failure(CancellationError()) }
                    switch state.current {
                    case nil: return .success(())
                    case .stopped: return .failure(HeliosError(.stopped))
                    default: state.waiting[id] = waiting; return nil
                    }
                }
                if let answer { waiting.resume(with: answer) }
            }
        } onCancel: {
            state.withLock { $0.waiting.removeValue(forKey: id) }?.resume(throwing: CancellationError())
        }
    }

    /// How many tasks are waiting. For tests.
    var waiting: Int { state.withLock { $0.waiting.count } }
}
