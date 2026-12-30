import AppKit
import HeliosAgent
import HeliosCore
import HeliosExecution
import HeliosSystem
import Observation

/// Whoever works on tasks. The real one comes with the models; until then debug builds have DemoAgent.
protocol TaskRunning: AnyObject {
    /// Returns when the task is over. The last phase reported is how it ended.
    func run(_ task: NewTask, report: @escaping (Activity.Phase) -> Void) async
    /// The user adds something to the running task.
    func add(_ text: String)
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
    @ObservationIgnored private var waiting: [NewTask] = []
    @ObservationIgnored private var running: Task<Void, Never>?
    /// What the task last said about itself.
    @ObservationIgnored private var reported = Activity.Phase.idle
    @ObservationIgnored private var heldBefore: HoldReason?

    init(settings: Settings, runner: (any TaskRunning)?, visible: Bool = true) {
        self.settings = settings
        self.runner = runner
        self.visible = visible
        permissions = PermissionManager()
        emergencyStop.register(.cursor, order: 2) { [overlay] in overlay.freeze() }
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

    // MARK: Tasks

    public func send(_ request: NewTask) {
        requests.removeAll { $0 == request.request }
        requests.insert(request.request, at: 0)
        guard let runner else { show(.failed(HeliosError(.noModel))); return }
        guard running == nil else { waiting.append(request); return }
        let token = stopSignal.token()
        arbiter.release(.stopped)
        reported = .idle
        activity = Activity()
        running = Task {
            await runner.run(request) { phase in self.report(phase) }
            running = nil
            if stopSignal.isTripped(since: token) { return }              // stop() has the last word
            if !waiting.isEmpty { send(waiting.removeFirst()) }
        }
    }

    public func queue(_ request: NewTask) { send(request) }
    public func add(_ text: String) { runner?.add(text) }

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

    public func stop() {
        guard isRunning || arbiter.current != nil else { return }
        emergencyStop.trigger(.button)
        stopped()
    }

    /// Also called when the shortcut or the watchdog has already stopped everything.
    func stopped() {
        waiting = []
        guard activity.phase != .stopping else { return }
        show(.stopping)
        Task {
            while running != nil { try? await Task.sleep(for: .milliseconds(10)) }
            while !(await emergencyStop.confirmed(within: .seconds(1))) {}
            arbiter.release(.stopped)
            if activity.phase == .stopping { show(.stopped) }
        }
    }

    /// Something else than a button may have paused Helios or let it go on.
    func holdsChanged() {
        guard activity.phase.isRunning, activity.phase != .stopping else { return }
        show(isHeld ? .paused : reported)
    }

    /// Takes the last message away.
    func clear() { if activity.phase.isOver { show(.idle) } }

    // MARK: The command bar

    func barOpened() {
        ignoresInput = true
        guard isRunning else { return }
        heldBefore = arbiter.current
        arbiter.hold(.button)
        holdsChanged()
    }

    func barClosed(sent: Bool) {
        ignoresInput = false
        guard isRunning else { return }
        // Sending is a wish to go on. Closing ends only the pause the bar made itself.
        if sent { resume(); return }
        if heldBefore == nil { arbiter.release(.button) }
        holdsChanged()
    }

    // MARK: Showing

    /// A sentence of the user lets the action in progress finish, so it does not show as a pause.
    private var isHeld: Bool { arbiter.current.map { $0 != .voice } ?? false }

    private func report(_ phase: Activity.Phase) {
        reported = phase
        // After a stop only stopped() says how it went on.
        guard activity.phase != .stopping, arbiter.current != .stopped else { return }
        show(isHeld && !phase.isOver ? .paused : phase)
    }

    private func show(_ phase: Activity.Phase) {
        guard phase != activity.phase else { return }
        // The stop key belongs to Helios only while it works. When it is paused, the user is in control and needs the key.
        if phase.isRunning, !phase.isPaused, phase != .stopping {
            do { try stopKey.arm() } catch {
                emergencyStop.trigger(.button)
                waiting = []
                activity.phase = .failed(error as? HeliosError ?? HeliosError(.shortcutTaken))
                onActivity?()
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
