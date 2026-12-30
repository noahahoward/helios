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
        var observers: [@Sendable (HoldReason?) -> Void] = []
        var current: HoldReason? { holds.max { $0.rawValue < $1.rawValue } }
    }
    private let state = Mutex(State())

    public init() {}

    /// The strongest reason to wait, nil if Helios may act.
    public var current: HoldReason? { state.withLock { $0.current } }

    /// Rises on every hold except voice. An action carries the epoch of the moment its screen was read, and ends when it moves.
    public var epoch: ActionEpoch { ActionEpoch(value: state.withLock { $0.epoch }) }

    /// Runs whenever `current` has become another one, on the thread that changed it. For showing it.
    public func onChange(_ handler: @escaping @Sendable (HoldReason?) -> Void) { state.withLock { $0.observers.append(handler) } }

    public func hold(_ reason: HoldReason) {
        change { state in
            state.holds.insert(reason)
            if reason != .voice { state.epoch += 1 }
        }
    }

    /// Whether the screen is locked, the Mac asleep or somebody else logged in. Locking holds. Unlocking only makes it possible
    /// to go on; the hold ends with release(.locked).
    public func session(isLocked: Bool) {
        state.withLock { $0.sessionIsLocked = isLocked }
        if isLocked { hold(.locked) }
    }

    /// Ends this pause and every weaker one, never a stronger one. release(.locked) is therefore what Continue does, and it does
    /// nothing as long as the session is locked. release(.stopped) ends the stop and nothing else: whoever took the mouse and
    /// then stopped a task has not said that the next one may act.
    public func release(_ reason: HoldReason) {
        change { state in
            if reason == .locked, state.sessionIsLocked { return }
            state.holds = state.holds.filter { reason == .stopped ? $0 != .stopped : $0.rawValue > reason.rawValue }
        }
    }

    /// Changes the holds, then tells everybody whom it concerns, outside the lock.
    private func change(_ body: (inout State) -> Void) {
        let (now, waiting, observers) = state.withLock { state -> (HoldReason?, [CheckedContinuation<Void, any Error>], [@Sendable (HoldReason?) -> Void]) in
            let before = state.current
            body(&state)
            let now = state.current, isOver = now == nil || now == .stopped
            defer { if isOver { state.waiting = [:] } }
            return (now, isOver ? Array(state.waiting.values) : [], now == before ? [] : state.observers)
        }
        for waiting in waiting { waiting.resume(with: now == nil ? .success(()) : .failure(HeliosError(.stopped))) }
        for tell in observers { tell(now) }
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
