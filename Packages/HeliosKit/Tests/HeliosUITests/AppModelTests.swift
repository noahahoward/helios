import AppKit
import HeliosAgent
import HeliosCore
@testable import HeliosSystem
import HeliosTestSupport
import Testing
@testable import HeliosUI

/// Works on a task until the test lets it end, whatever Helios says.
@MainActor private final class FakeRunner: TaskRunning {
    var started: [NewTask] = [], added: [NewTask] = [], wasCancelled = false
    private var report: ((Activity.Phase) -> Void)?
    private var end: CheckedContinuation<Void, Never>?
    func run(_ task: NewTask, report: @escaping (Activity.Phase) -> Void) async {
        started.append(task)
        self.report = report
        await withTaskCancellationHandler { await withCheckedContinuation { end = $0 } } onCancel: { Task { @MainActor in self.wasCancelled = true } }
    }
    func add(_ addition: NewTask) { added.append(addition) }
    func say(_ phase: Activity.Phase) { report?(phase) }
    func finish(_ phase: Activity.Phase?) { if let phase { report?(phase) }; end?.resume(); end = nil }
}

@MainActor struct AppModelTests {
    private let runner = FakeRunner()
    private func model(_ runner: (any TaskRunning)?, stopLimit: Duration = .seconds(3)) -> AppModel {
        AppModel(settings: Settings(suite: "/tmp/helios-no-such-store"), runner: runner, visible: false, stopLimit: stopLimit)
    }
    private func until(_ condition: () -> Bool) async throws {
        for _ in 0..<3000 where !condition() { try await Task.sleep(for: .milliseconds(1)) }
        try #require(condition())
    }
    /// A model with a task that is being worked on.
    private func working(stopLimit: Duration = .seconds(3)) async throws -> AppModel {
        let model = model(runner, stopLimit: stopLimit)
        model.send(NewTask(request: "first"))
        try await until { runner.started.count == 1 }
        return model
    }

    @Test func withoutAModelItSaysSo() {
        let model = model(nil)
        model.send(NewTask(request: "x"))
        #expect(model.activity.phase == .failed(HeliosError(.noModel)))
    }

    /// Something has to happen on the screen when Return is pressed, not only when the model answers.
    @Test func showsAtOnceThatItWorks() {
        let model = model(runner)
        model.send(NewTask(request: "x"))
        #expect(model.activity.phase == .thinking)
    }

    // MARK: Pause

    @Test func pauseAndContinue() async throws {
        let model = try await working()
        model.pause()
        #expect(model.activity.phase == .paused && model.arbiter.current == .button)
        runner.say(.saying("clicking"))
        #expect(model.activity.phase == .paused, "news from the task do not hide the pause")
        model.resume()
        #expect(model.arbiter.current == nil && model.activity.phase == .saying("clicking"))
        runner.finish(.done("ok"))
    }

    /// Grabbing the mouse and locking the screen pause without anybody pressing a button of Helios.
    @Test(arguments: [HoldReason.user, .locked]) func aHoldFromElsewhereShowsAsPaused(reason: HoldReason) async throws {
        let model = try await working()
        model.arbiter.hold(reason)
        try await until { model.activity.phase == .paused }
        model.resume()
        #expect(model.activity.phase == .thinking)
        runner.finish(.done(""))
    }

    /// Nobody asked this task to go on, so it waits. But it has to say so, or it would look as if Helios had forgotten it.
    @Test func aWaitingTaskKeepsThePauseAndShowsIt() async throws {
        let model = try await working()
        model.queue(NewTask(request: "second"))
        model.arbiter.session(isLocked: true)
        runner.finish(.done("1"))
        try await until { runner.started.count == 2 }
        #expect(model.activity.phase == .paused && model.arbiter.current == .locked)
        model.arbiter.session(isLocked: false)
        model.resume()
        #expect(model.activity.phase == .thinking && model.arbiter.current == nil)
        runner.finish(.done("2"))
    }

    /// Whoever sends a request wants it done, whatever was paused before.
    @Test func pauseThenStopThenANewRequest() async throws {
        let model = try await working()
        model.pause()
        model.stop()
        runner.finish(nil)
        try await until { model.activity.phase == .stopped }
        #expect(model.arbiter.current == .button, "the stop is over, the pause is not")
        model.send(NewTask(request: "second"))
        #expect(model.arbiter.current == nil && model.activity.phase == .thinking)
        try await until { runner.started.count == 2 }
        runner.finish(.done(""))
    }

    // MARK: Stop

    @Test func stopSaysStoppedOnlyWhenAllIsIdle() async throws {
        let model = try await working()
        model.stop()
        #expect(model.arbiter.current == .stopped && model.activity.phase == .stopping)
        try await Task.sleep(for: .milliseconds(100))
        #expect(model.activity.phase == .stopping, "the task has not ended yet")
        #expect(runner.wasCancelled, "but it has been told to")
        runner.finish(.done("too late"))
        try await until { model.activity.phase == .stopped }
        #expect(model.arbiter.current == nil)
    }

    /// Stop means everything, also what was only waiting, and also when the shortcut or the watchdog stopped it.
    @Test func stopForgetsWhatWasWaiting() async throws {
        let model = try await working()
        model.queue(NewTask(request: "second"))
        model.emergencyStop.trigger(.hotkey)
        model.stopped()
        runner.finish(.done("too late"))
        try await until { model.activity.phase == .stopped }
        model.send(NewTask(request: "third"))
        try await until { runner.started.count == 2 }
        runner.finish(.done(""))
        try await Task.sleep(for: .milliseconds(50))
        #expect(runner.started.map(\.request) == ["first", "third"])
    }

    /// The user stops a task because they want something else, and does not wait until it has ended.
    @Test func aRequestDuringAStopComesNext() async throws {
        let model = try await working()
        model.pause()
        model.stop()
        model.add(NewTask(request: "second"))
        #expect(runner.added.isEmpty, "not to the task that is ending")
        runner.finish(nil)
        try await until { runner.started.count == 2 }
        #expect(runner.started[1].request == "second" && model.activity.phase == .thinking && model.arbiter.current == nil)
        runner.finish(.done(""))
    }

    /// If something does not let go, the user has to hear it and get the Escape key back.
    @Test func aStopThatHangsSaysSo() async throws {
        let model = model(runner, stopLimit: .milliseconds(50)), hangs = Activity.Phase.failed(HeliosError(.stopIncomplete))
        var armed = false
        model.stopKey = (arm: { armed = true }, disarm: { armed = false })
        model.send(NewTask(request: "first"))
        try await until { runner.started.count == 1 }
        model.stop()
        try await until { model.activity.phase == hangs }
        #expect(!armed && model.arbiter.current == .stopped, "nothing may act meanwhile")
        model.clear()
        model.send(NewTask(request: "second"))
        #expect(model.activity.phase == hangs && runner.started.count == 1, "it says so again")
        runner.finish(nil)
        try await until { runner.started.count == 2 }
        #expect(model.activity.phase == .thinking && armed)
        runner.finish(.done(""))
    }

    // MARK: The stop key

    @Test func startsOnlyWithAStopKey() async throws {
        let model = model(runner), taken = HeliosError(.shortcutTaken, subject: "Escape")
        model.stopKey = (arm: { throw taken }, disarm: {})
        model.send(NewTask(request: "x"))
        #expect(model.activity.phase == .failed(taken))
        try await Task.sleep(for: .milliseconds(30))
        #expect(runner.started.isEmpty && !model.isRunning)
    }

    @Test func goesOnOnlyWithAStopKey() async throws {
        let model = try await working(), taken = HeliosError(.shortcutTaken, subject: "Escape"), token = model.stopSignal.token()
        model.pause()
        model.stopKey = (arm: { throw taken }, disarm: {})
        model.resume()
        #expect(model.stopSignal.isTripped(since: token) && model.arbiter.current == .stopped, "nothing may act")
        runner.finish(nil)
        try await until { model.activity.phase == .failed(taken) }
        try await Task.sleep(for: .milliseconds(30))
        #expect(model.activity.phase == .failed(taken), "and the reason stays on the screen")
    }

    @Test func theStopKeyIsTakenOnlyWhileWorking() async throws {
        let model = model(runner)
        var armed = false
        model.stopKey = (arm: { armed = true }, disarm: { armed = false })
        model.send(NewTask(request: "x"))
        #expect(armed)
        try await until { runner.started.count == 1 }
        model.pause()
        #expect(!armed, "the user is in control and needs the key")
        model.resume()
        #expect(armed)
        runner.finish(.done(""))
        try await until { !model.isRunning }
        #expect(!armed)
    }

    /// The question "Quit anyway?" is answered with Escape too. That must not stop the task behind it.
    @Test func askingWhetherToQuitHoldsTheTask() async throws {
        let model = model(runner)
        var armed = false, seen: (HoldReason?, Bool)?
        model.stopKey = (arm: { armed = true }, disarm: { armed = false })
        #expect(model.mayQuit { Issue.record("there is nothing to ask"); return false })
        model.send(NewTask(request: "x"))
        try await until { runner.started.count == 1 }
        #expect(!model.mayQuit { seen = (model.arbiter.current, armed); return false })
        #expect(seen?.0 == .button && seen?.1 == false)
        #expect(model.arbiter.current == nil && armed && model.activity.phase == .thinking, "it goes on as if nothing had happened")
        #expect(model.mayQuit { true })
        #expect(model.arbiter.current == .button)
        runner.finish(.done(""))
    }

    // MARK: One after the other

    @Test func oneAfterTheOther() async throws {
        let model = try await working(), hurry = NewTask(request: "and hurry", attachments: [Attachment(path: "/tmp/a", kind: .file, bytes: 1)], brain: .helper)
        model.queue(NewTask(request: "second"))
        model.add(hurry)
        #expect(runner.started.count == 1 && runner.added == [hurry], "with its files and with the model it was meant for")
        runner.finish(.done("1"))
        try await until { runner.started.count == 2 }
        #expect(runner.started[1].request == "second" && model.arbiter.current == nil)
        #expect(model.requests == ["second", "first"], "newest first, for the up arrow")
        runner.finish(.done("2"))
    }

    /// The task may end while the user is still typing.
    @Test func anAdditionThatComesTooLateIsATaskOfItsOwn() async throws {
        let model = try await working()
        runner.finish(.done("1"))
        try await until { !model.isRunning }
        model.add(NewTask(request: "use the blue one"))
        try await until { runner.started.count == 2 }
        #expect(runner.added.isEmpty && runner.started[1].request == "use the blue one")
        runner.finish(.done(""))
    }

    /// Otherwise nobody would ever see the answer to the first of two requests.
    @Test func anAnswerStaysWhileTheNextTaskRuns() async throws {
        let model = try await working()
        model.queue(NewTask(request: "second"))
        runner.finish(.done("It is 441."))
        try await until { runner.started.count == 2 }
        #expect(model.activity.earlier == .done("It is 441.") && model.activity.phase == .thinking)
        runner.finish(.done("2"))
        try await until { !model.isRunning }
        model.send(NewTask(request: "third"))
        #expect(model.activity.earlier == nil, "whoever asks for the next thing has seen the answer")
        try await until { runner.started.count == 3 }
        runner.finish(.done(""))
    }

    @Test func aTaskThatEndsWithoutAWordIsNotForgotten() async throws {
        let model = try await working()
        runner.finish(nil)
        try await until { !model.isRunning }
        #expect(model.activity.phase == .unconfirmed)
    }

    // MARK: The bar and the shortcuts

    /// Typing into Helios is not grabbing the Mac, and what was paused before stays paused.
    @Test func barHoldsTask() async throws {
        let model = try await working()
        model.barOpened()
        #expect(model.arbiter.current == .button && model.ignoresInput)
        model.barClosed(sent: false)
        #expect(model.arbiter.current == nil && !model.ignoresInput)
        model.pause()
        model.barOpened()
        model.barClosed(sent: false)
        #expect(model.arbiter.current == .button, "it was paused before")
        model.resume()
        model.barOpened()
        model.arbiter.hold(.user)                                   // meanwhile the user grabbed the mouse
        model.barClosed(sent: false)
        #expect(model.arbiter.current == .user, "the bar ends only its own pause")
        model.barOpened()
        model.barClosed(sent: true)
        #expect(model.arbiter.current == nil, "sending goes on")
        model.barOpened()
        runner.finish(.done(""))
        try await until { !model.isRunning }
        model.barClosed(sent: false)
        #expect(model.arbiter.current == nil, "also if the task has ended meanwhile")
    }

    @Test func theShortcutsDoWhatTheySay() async throws {
        let model = model(runner), macOS = FakeRegistrar()
        var summoned = 0
        let shortcuts = model.connect(HotkeyCenter(registrar: macOS), summon: { summoned += 1 })
        shortcuts.start()
        let summon = model.settings[.summonShortcut], pause = model.settings[.pauseShortcut], stop = model.settings[.stopShortcut]
        #expect(Set(macOS.active.values) == [summon, pause], "Escape belongs to the other apps")
        macOS.press(summon)
        try await until { summoned == 1 }
        model.send(NewTask(request: "x"))
        try await until { runner.started.count == 1 }
        #expect(macOS.active.values.contains(stop))
        macOS.press(pause)
        try await until { model.activity.phase == .paused }
        #expect(!macOS.active.values.contains(stop))
        macOS.press(pause)
        try await until { model.activity.phase == .thinking }
        macOS.press(stop)
        #expect(model.arbiter.current == .stopped, "at once, without waiting for the main thread")
        try await until { model.activity.phase == .stopping }
        runner.finish(nil)
        try await until { model.activity.phase == .stopped }
        #expect(!macOS.active.values.contains(stop))
    }
}

@MainActor struct ShortcutsTests {
    private let macOS = FakeRegistrar(), store = TemporarySettings()
    private let taken = Hotkey(keyCode: 0, carbonModifiers: 2048), free = Hotkey(keyCode: 1, carbonModifiers: 2048)

    /// A key that another app has must not be stored: at the next start Helios would be without one.
    @Test func aKeyIsStoredOnlyIfItWorks() throws {
        let settings = store.settings, shortcuts = Shortcuts(center: HotkeyCenter(registrar: macOS), settings: settings, pressed: { _ in })
        shortcuts.start()
        macOS.taken = [taken]
        for role in HotkeyRole.allCases {
            let before = shortcuts.keys[role]
            #expect(shortcuts.change(role, to: taken) == HeliosError(.shortcutTaken, subject: taken.label))
            #expect(shortcuts.keys[role] == before && settings[Shortcuts.setting(role)] == before)
        }
        #expect(shortcuts.problems.isEmpty, "the keys from before still work")
        #expect(shortcuts.change(.summon, to: free) == nil)
        #expect(shortcuts.keys[.summon] == free && settings[.summonShortcut] == free && macOS.active.values.contains(free))
    }

    @Test func aKeyThatIsTakenAtTheStartIsAProblemUntilThereIsAnother() {
        let settings = store.settings, shortcuts = Shortcuts(center: HotkeyCenter(registrar: macOS), settings: settings, pressed: { _ in })
        macOS.taken = [settings[.summonShortcut], settings[.stopShortcut]]
        shortcuts.start()
        #expect(Set(shortcuts.problems.keys) == [.summon, .stop])
        #expect(shortcuts.worst == HeliosError(.shortcutTaken, subject: "Escape"), "without a stop key Helios does not work at all, so that comes first")
        #expect(shortcuts.change(.stop, to: free) == nil)
        #expect(shortcuts.worst == HeliosError(.shortcutTaken, subject: "⌃⌥Space"))
    }
}
