import AppKit
import HeliosAgent
import HeliosCore
import HeliosExecution
import HeliosSystem
import Observation

/// Whoever works on tasks. The real one comes with the models; until then debug builds have DemoAgent.
protocol TaskRunning: AnyObject {
    /// Returns when the task is over, and soon after it was cancelled. The last phase reported is how it ended.
    func run(_ task: NewTask, report: @escaping (Activity.Phase) -> Void) async
    /// The user adds something to the running task.
    func add(_ addition: NewTask)
}

/// What the windows show and what their buttons do. Owns the parts that keep the user in control.
@Observable public final class AppModel {
    /// What is shown. While something holds Helios, that is "paused", whatever the task itself reports.
    public private(set) var activity = Activity()
    /// Earlier requests, newest first.
    public private(set) var requests: [String] = []
    public let permissions: PermissionManager
    /// The user is typing to Helios, so key presses are not a sign that they took over.
    private(set) var ignoresInput = false

    @ObservationIgnored public let settings: Settings
    @ObservationIgnored public let arbiter = Arbiter()
    @ObservationIgnored public let stopSignal = StopSignal()
    @ObservationIgnored public let displays = DisplayWatcher()
    @ObservationIgnored public private(set) lazy var emergencyStop = EmergencyStop(signal: stopSignal, arbiter: arbiter)
    @ObservationIgnored private(set) lazy var overlay = OverlayController(displays: displays, settings: settings, ticker: DisplayTicker(), visible: visible,
                                                                         reducesMotion: { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion })
    /// Takes and gives back the stop shortcut. Helios does not work without one.
    @ObservationIgnored var stopKey: (arm: () throws -> Void, disarm: () -> Void) = ({}, {})
    /// Called after every change of the activity.
    @ObservationIgnored var onActivity: (() -> Void)?

    @ObservationIgnored private let runner: (any TaskRunning)?
    @ObservationIgnored private let visible: Bool
    @ObservationIgnored private let stopLimit: Duration
    @ObservationIgnored private var waiting: [NewTask] = []
    @ObservationIgnored private var running: Task<Void, Never>?
    /// From a stop until everything has really ended.
    @ObservationIgnored private var isStopping = false
    /// What the task last said about itself.
    @ObservationIgnored private var reported = Activity.Phase.idle
    private struct Talk { var heldBefore: HoldReason? }
    /// Set while the bar or a question holds the task.
    @ObservationIgnored private var talk: Talk?

    init(settings: Settings, runner: (any TaskRunning)?, visible: Bool = true, stopLimit: Duration = Tunables.stopLimit) {
        self.settings = settings
        self.runner = runner
        self.visible = visible
        self.stopLimit = stopLimit
        permissions = PermissionManager()
        emergencyStop.register(.cursor, order: 2) { [overlay] in overlay.freeze() }
        // The mouse, the screen lock and the end of a sentence hold Helios and let it go without passing through here.
        arbiter.onChange { [weak self] _ in Task { @MainActor in self?.holdsChanged() } }
    }

    public convenience init() {
        #if DEBUG
        let demo = DemoAgent()
        self.init(settings: .shared, runner: demo)
        demo.model = self
        #else
        self.init(settings: .shared, runner: nil)
        #endif
    }

    public var isRunning: Bool { running != nil }
    /// Whether there is a task that can still take something in. Views that use it follow it.
    var takesAdditions: Bool { activity.phase.isRunning && activity.phase != .stopping }

    // MARK: Tasks

    /// A task of its own. It waits if there is one already.
    public func send(_ request: NewTask) {
        requests.removeAll { $0 == request.request }
        requests.insert(request.request, at: 0)
        guard runner != nil else { show(.failed(HeliosError(.noModel))); return }
        guard running == nil, !isStopping else {
            waiting.append(request)
            if isStopping, activity.phase != .stopping { show(.failed(HeliosError(.stopIncomplete))) }
            return
        }
        arbiter.release(.locked)                                  // whoever asks for something wants Helios to go on
        start(request)
    }

    public func queue(_ request: NewTask) { send(request) }

    /// Goes to the running task. If that has ended meanwhile or is being stopped, it is a task of its own.
    public func add(_ addition: NewTask) {
        if let runner, isRunning, takesAdditions { runner.add(addition) } else { send(addition) }
    }

    private func start(_ request: NewTask, after earlier: Activity.Phase? = nil) {
        guard let runner else { return }
        let token = stopSignal.token()
        arbiter.release(.stopped)
        activity = Activity()
        activity.earlier = earlier
        reported = .thinking
        show(isHeld ? .paused : reported)
        guard activity.phase.isRunning else { return }            // there is no stop key
        running = Task {
            await runner.run(request) { phase in self.report(phase) }
            running = nil
            if isStopping || stopSignal.isTripped(since: token) { return }        // stopped() has the last word
            if !reported.isOver { report(.unconfirmed) }
            if !waiting.isEmpty { start(waiting.removeFirst(), after: activity.phase) }
        }
    }

    public func pause() {
        guard isRunning else { return }
        arbiter.hold(.button)
        holdsChanged()
    }

    /// Also ends the pause after the user took the mouse, and after unlocking the screen.
    public func resume() {
        arbiter.release(.locked)
        holdsChanged()
    }

    func togglePause() { activity.phase.isPaused ? resume() : pause() }

    public func stop() {
        guard isRunning else { return }
        emergencyStop.trigger(.button)
        stopped()
    }

    /// Everything has been told to stop, by a button, the shortcut or the watchdog. Waits until it really has, then shows `last`.
    func stopped(saying last: Activity.Phase = .stopped) {
        waiting = []
        running?.cancel()
        guard !isStopping else { return }
        isStopping = true
        show(.stopping)
        Task {
            while !(await isIdle(within: stopLimit)) {
                if activity.phase == .stopping { show(.failed(HeliosError(.stopIncomplete))) }
            }
            isStopping = false
            arbiter.release(.stopped)
            if !waiting.isEmpty {                                 // asked for after the stop
                arbiter.release(.locked)
                start(waiting.removeFirst())
            } else if activity.phase != .idle { show(last) }
        }
    }

    private func isIdle(within limit: Duration) async -> Bool {
        let end = ContinuousClock.now + limit
        while running != nil {
            guard .now < end else { return false }
            try? await Task.sleep(for: .milliseconds(10))
        }
        return await emergencyStop.confirmed(within: end - .now)
    }

    /// Takes the last message away.
    func clear() { if activity.phase.isOver { show(.idle) } }

    /// Something the user should know although there is no task.
    func tell(_ problem: HeliosError) { if !isRunning { show(.failed(problem)) } }

    // MARK: While the user is busy with Helios

    func barOpened() {
        ignoresInput = true
        guard isRunning else { return }
        talk = Talk(heldBefore: arbiter.current)
        arbiter.hold(.button)
        holdsChanged()
    }

    func barClosed(sent: Bool) {
        ignoresInput = false
        guard let talk else { return }
        self.talk = nil
        // Sending is a wish to go on. Closing ends only the pause the bar made itself.
        if sent { resume(); return }
        if talk.heldBefore == nil { arbiter.release(.button) }
        holdsChanged()
    }

    /// Quitting in the middle of a task asks first. Meanwhile the task waits, so that Escape answers the question and stops nothing.
    func mayQuit(_ ask: () -> Bool) -> Bool {
        guard isRunning else { return true }
        barOpened()
        let quits = ask()
        if !quits { barClosed(sent: false) }
        return quits
    }

    // MARK: Shortcuts

    /// Connects the three shortcuts with what they do.
    func connect(_ center: HotkeyCenter, summon: @escaping @MainActor () -> Void) -> Shortcuts {
        stopKey = (arm: { try center.armStopKey() }, disarm: { center.disarmStopKey() })
        return Shortcuts(center: center, settings: settings, pressed: { [emergencyStop, weak self] role in
            // Right here, whatever the main thread is doing. The windows follow when they can.
            if role == .stop { emergencyStop.trigger(.hotkey) }
            Task { @MainActor in
                switch role {
                case .summon: summon()
                case .pause: self?.togglePause()
                case .stop: self?.stopped()
                }
            }
        })
    }

    // MARK: Showing

    /// A sentence of the user lets the action in progress finish, so it does not show as a pause.
    private var isHeld: Bool { arbiter.current.map { $0 != .voice } ?? false }

    private func holdsChanged() {
        guard activity.phase.isRunning, !isStopping, arbiter.current != .stopped else { return }
        show(isHeld ? .paused : reported)
    }

    private func report(_ phase: Activity.Phase) {
        // After a stop only stopped() says how it went on.
        guard !isStopping, arbiter.current != .stopped else { return }
        reported = phase
        show(isHeld && !phase.isOver ? .paused : phase)
    }

    private func show(_ phase: Activity.Phase) {
        guard phase != activity.phase else { return }
        // The stop key belongs to Helios only while it works. When it is paused, the user is in control and needs the key.
        if phase.isRunning, !phase.isPaused, phase != .stopping {
            do { try stopKey.arm() } catch {
                let reason = Activity.Phase.failed(error as? HeliosError ?? HeliosError(.shortcutTaken))
                if isRunning {
                    emergencyStop.trigger(.button)
                    stopped(saying: reason)
                } else {
                    waiting = []
                    show(reason)
                }
                return
            }
        } else if phase != .stopping {
            stopKey.disarm()
        }
        if case .saying(let words) = phase { activity.recent.append(words) }
        activity.phase = phase
        onActivity?()
    }
}
