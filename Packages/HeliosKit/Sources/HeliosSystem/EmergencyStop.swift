import Foundation
import HeliosCore
import Synchronization

/// Everything that has to end when the user says stop, in the order in which it ends.
public enum StopPart: String, CaseIterable, Sendable { case input, cursor, orchestrator, engines, handoffs, audio, camera, prompts }

/// Stops everything, without asking a model and without needing the main thread. Works from any thread.
public final class EmergencyStop: Sendable {
    private struct Part { var part: StopPart; var order: Int; var action: @Sendable () -> Void }
    private struct State { var parts: [Part] = []; var busy: [StopPart: Int] = [:]; var runs = 0 }
    private let state = Mutex(State())
    private let signal: StopSignal
    private let arbiter: Arbiter
    private let queue = DispatchQueue(label: "helios.stop", qos: .userInteractive)

    public init(signal: StopSignal, arbiter: Arbiter) {
        self.signal = signal
        self.arbiter = arbiter
    }

    /// Lower orders come first. The action returns when its part is really idle.
    public func register(_ part: StopPart, order: Int, action: @escaping @Sendable () -> Void) {
        state.withLock { state in
            state.parts.append(Part(part: part, order: order, action: action))
            state.parts.sort { $0.order < $1.order }
        }
    }

    /// When this returns, no action can start any more and the one in progress is ending. The parts follow at once, on a
    /// queue of their own. Doing it again runs every part again.
    public func trigger(_ reason: StopReason) {
        arbiter.hold(.stopped)
        signal.trip(reason)
        let parts = state.withLock { state in
            state.runs += 1
            for part in state.parts { state.busy[part.part, default: 0] += 1 }
            return state.parts
        }
        queue.async { [self] in
            for part in parts {
                let done = DispatchSemaphore(value: 0)
                // Each on a thread of its own, so one that hangs only costs the others a moment.
                Thread.detachNewThread { [self] in
                    part.action()
                    state.withLock { $0.busy[part.part, default: 1] -= 1 }
                    done.signal()
                }
                _ = done.wait(timeout: .now() + Tunables.stopPartSeconds)
            }
        }
        Log.event("stop", ["reason": .code(reason)])              // last, because writing to a file can take its time
    }

    /// Whether every part has reported that it is idle. Only then may Helios say "Stopped".
    public func confirmed(within limit: Duration) async -> Bool {
        let end = ContinuousClock.now + limit
        while !state.withLock({ $0.runs > 0 && $0.busy.values.allSatisfy { $0 == 0 } }) {
            guard ContinuousClock.now < end else { return false }
            try? await Task.sleep(for: .milliseconds(5))
        }
        return true
    }
}
