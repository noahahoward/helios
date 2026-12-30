import Foundation
import Synchronization

/// A clock that only moves when a test says so. Whoever sleeps on it wakes up when its time has come, earliest first.
public final class ManualClock: Clock, Sendable {
    public struct Instant: InstantProtocol {
        public var offset: Duration
        public func advanced(by duration: Duration) -> Instant { Instant(offset: offset + duration) }
        public func duration(to other: Instant) -> Duration { other.offset - offset }
        public static func < (a: Instant, b: Instant) -> Bool { a.offset < b.offset }
    }

    private struct Sleeper { var until: Instant; var id: UUID; var wake: CheckedContinuation<Void, any Error> }
    private struct State { var now = Instant(offset: .zero); var sleepers: [Sleeper] = []; var cancelled: Set<UUID> = [] }
    private let state = Mutex(State())

    public init() {}
    public var now: Instant { state.withLock { $0.now } }
    public var minimumResolution: Duration { .zero }
    /// How many tasks are asleep right now.
    public var sleeping: Int { state.withLock { $0.sleepers.count } }

    public func sleep(until deadline: Instant, tolerance: Duration?) async throws {
        let id = UUID()
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (wake: CheckedContinuation<Void, any Error>) in
                let result: Result<Void, any Error>? = state.withLock {
                    if $0.cancelled.remove(id) != nil { return .failure(CancellationError()) }
                    if deadline <= $0.now { return .success(()) }
                    $0.sleepers.append(Sleeper(until: deadline, id: id, wake: wake))
                    return nil
                }
                if let result { wake.resume(with: result) }
            }
        } onCancel: {
            let sleeper = state.withLock { state -> Sleeper? in
                guard let i = state.sleepers.firstIndex(where: { $0.id == id }) else { state.cancelled.insert(id); return nil }
                return state.sleepers.remove(at: i)
            }
            sleeper?.wake.resume(throwing: CancellationError())
        }
    }

    /// Moves the time on, from one sleeper to the next. Before every step it waits until `sleepers` tasks are asleep, so a
    /// loop that sleeps again and again gets all its rounds. If fewer are left because they have ended, it goes on after
    /// half a second.
    public func advance(by duration: Duration, sleepers: Int = 1) async {
        let end = state.withLock { $0.now.advanced(by: duration) }
        while true {
            _ = await eventually(within: .milliseconds(500)) { self.sleeping >= sleepers }
            let next = state.withLock { state -> Sleeper? in
                guard let i = state.sleepers.indices.min(by: { state.sleepers[$0].until < state.sleepers[$1].until }), state.sleepers[i].until <= end else {
                    state.now = end
                    return nil
                }
                state.now = max(state.now, state.sleepers[i].until)
                return state.sleepers.remove(at: i)
            }
            guard let next else { return }
            next.wake.resume()
        }
    }
}

/// Waits in real time until something is true. For the moments when a test has to wait for another task.
public func eventually(within limit: Duration = .seconds(5), _ condition: @Sendable () -> Bool) async -> Bool {
    let end = ContinuousClock.now + limit
    while !condition() {
        guard ContinuousClock.now < end else { return false }
        try? await Task.sleep(for: .microseconds(200))
    }
    return true
}
