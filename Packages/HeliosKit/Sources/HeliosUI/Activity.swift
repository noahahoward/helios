import HeliosAgent
import HeliosCore

/// What Helios is doing right now, as the HUD, the menu bar and the cursor show it.
nonisolated public struct Activity: Equatable, Sendable {
    public enum Phase: Equatable, Sendable {
        case idle, starting(String), reading(String), thinking, saying(String), checking, waitingForUser, paused, helper(String)
        case stopping, stopped, done(String), unconfirmed, failed(HeliosError)

        public var text: String {
            switch self {
            case .idle: ""
            case .starting(let model): "Starting \(model)…"
            case .reading(let app): "Reading \(app)"
            case .thinking: "Thinking…"
            case .saying(let words): words
            case .checking: "Checking the result"
            case .waitingForUser: "Waiting for you"
            case .paused: "Paused. You are in control."
            case .helper(let line): "Helper is working: \(line)"
            case .stopping: "Stopping…"
            case .stopped: "Stopped"
            case .done(let answer): answer.isEmpty ? "Done" : answer
            case .unconfirmed: "Finished, but I could not confirm it"
            case .failed(let error): ErrorCopy.message(error)
            }
        }

        /// A long answer opens the HUD to a scrolling text.
        public var needsRoom: Bool { if case .done(let answer) = self { answer.count > Tunables.shortAnswer } else { false } }

        /// Something is going on that can be stopped.
        public var isRunning: Bool {
            switch self {
            case .starting, .reading, .thinking, .saying, .checking, .waitingForUser, .paused, .helper, .stopping: true
            case .idle, .stopped, .done, .unconfirmed, .failed: false
            }
        }
        public var isPaused: Bool { self == .paused }
        public var isOver: Bool { !isRunning && self != .idle }
    }

    public var phase = Phase.idle
    /// How the task before this one ended, if this one was waiting for it. Nobody has seen that answer yet.
    public var earlier: Phase?
    public var step = 0
    public var plan: [PlanItem] = []
    /// The last few steps, newest last, in the words Helios used for them.
    public var recent: [String] = []
    public init() {}
}
