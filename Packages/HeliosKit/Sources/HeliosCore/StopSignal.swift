import Synchronization

public enum StopReason: String, Codable, Sendable { case hotkey, button, voice, uiHang, quit, sessionLocked }

// Two counters with two types, so the compiler refuses a mix-up.

/// Held by work that runs for a while: a task, a hand-off, a request to an engine.
public struct StopToken: Codable, Hashable, Sendable {
    public let value: UInt64
    public init(value: UInt64) { self.value = value }
}

/// Held by one action on the screen. It comes from the Arbiter.
public struct ActionEpoch: Codable, Hashable, Sendable {
    public let value: UInt64
    public init(value: UInt64) { self.value = value }
}

/// Tells everything that runs for a while that the user said stop. Works from any thread at any time.
public final class StopSignal: Sendable {
    private struct State {
        var stops: UInt64 = 0
        /// Whether a new stop has anybody to tell. Pressing stop twice must not run the handlers twice.
        var armed = true
        var handlers: [(id: UInt64, run: @Sendable (StopReason) -> Void)] = []
        var lastID: UInt64 = 0
    }
    private let state = Mutex(State())

    public init() {}

    /// For new work. Changes nothing for older tokens.
    public func token() -> StopToken {
        state.withLock { $0.armed = true; return StopToken(value: $0.stops) }
    }

    /// Runs the handlers before it returns, once until the next token is given out.
    public func trip(_ reason: StopReason) {
        let handlers = state.withLock { state -> [(id: UInt64, run: @Sendable (StopReason) -> Void)] in
            guard state.armed else { return [] }
            state.armed = false
            state.stops += 1
            return state.handlers
        }
        for handler in handlers { handler.run(reason) }
    }

    /// True only if a stop came after this token was given out.
    public func isTripped(since token: StopToken) -> Bool { state.withLock { $0.stops > token.value } }

    public func check(since token: StopToken) throws {
        if isTripped(since: token) { throw HeliosError(.stopped) }
    }

    /// The handler runs on whatever thread says stop, so it must be quick. It ends with the subscription.
    public func onTrip(_ handler: @escaping @Sendable (StopReason) -> Void) -> StopSubscription {
        let id = state.withLock { state -> UInt64 in
            state.lastID += 1
            state.handlers.append((state.lastID, handler))
            return state.lastID
        }
        return StopSubscription { [weak self] in
            // Taken out inside the lock and let go outside: what a handler holds may itself hold a subscription.
            let gone = self?.state.withLock { state in state.handlers.firstIndex { $0.id == id }.map { state.handlers.remove(at: $0) } }
            withExtendedLifetime(gone) {}
        }
    }
}

/// Keep it as long as the handler should run.
public final class StopSubscription: Sendable {
    private let end: @Sendable () -> Void
    init(end: @escaping @Sendable () -> Void) { self.end = end }
    deinit { end() }
    public func cancel() { end() }
}
