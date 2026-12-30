import HeliosAgent
import HeliosCore
import HeliosSystem
import HeliosTestSupport
import Testing
@testable import HeliosUI

/// Works on a task until the test lets it end.
@MainActor private final class FakeRunner: TaskRunning {
    var started: [NewTask] = [], added: [String] = []
    private var report: ((Activity.Phase) -> Void)?
    private var end: CheckedContinuation<Void, Never>?
    func run(_ task: NewTask, report: @escaping (Activity.Phase) -> Void) async {
        started.append(task)
        self.report = report
        report(.thinking)
        await withCheckedContinuation { end = $0 }
    }
    func add(_ text: String) { added.append(text) }
    func say(_ phase: Activity.Phase) { report?(phase) }
    func finish(_ phase: Activity.Phase) { report?(phase); end?.resume(); end = nil }
}

@MainActor struct AppModelTests {
    private let runner = FakeRunner()
    private func model(_ runner: (any TaskRunning)?) -> AppModel { AppModel(settings: Settings(suite: "/tmp/helios-no-such-store"), runner: runner, visible: false) }
    private func until(_ condition: () -> Bool) async throws {
        for _ in 0..<3000 where !condition() { try await Task.sleep(for: .milliseconds(1)) }
        try #require(condition())
    }

    @Test func withoutAModelItSaysSo() {
        let model = model(nil)
        model.send(NewTask(request: "x"))
        #expect(model.activity.phase == .failed(HeliosError(.noModel)))
    }

    @Test func pauseAndContinue() async throws {
        let model = model(runner)
        model.send(NewTask(request: "x"))
        try await until { model.activity.phase == .thinking }
        model.pause()
        #expect(model.activity.phase == .paused && model.arbiter.current == .button)
        runner.say(.saying("clicking"))
        #expect(model.activity.phase == .paused, "news from the task do not hide the pause")
        model.resume()
        #expect(model.arbiter.current == nil && model.activity.phase == .saying("clicking"))
        runner.finish(.done("ok"))
    }

    /// Grabbing the mouse pauses without anybody pressing a button.
    @Test func aHoldFromElsewhereShowsAsPaused() async throws {
        let model = model(runner)
        model.send(NewTask(request: "x"))
        try await until { model.activity.phase == .thinking }
        model.arbiter.hold(.user)
        model.holdsChanged()
        #expect(model.activity.phase == .paused)
        model.resume()
        #expect(model.activity.phase == .thinking)
        runner.finish(.done(""))
    }

    @Test func stopSaysStoppedOnlyWhenAllIsIdle() async throws {
        let model = model(runner)
        model.send(NewTask(request: "x"))
        try await until { model.activity.phase == .thinking }
        model.stop()
        #expect(model.arbiter.current == .stopped)
        #expect(model.activity.phase == .stopping)
        runner.finish(.done("too late"))
        try await until { model.activity.phase == .stopped }
    }

    @Test func oneAfterTheOther() async throws {
        let model = model(runner)
        model.send(NewTask(request: "first"))
        try await until { runner.started.count == 1 }
        model.queue(NewTask(request: "second"))
        model.add("and hurry")
        #expect(runner.started.count == 1 && runner.added == ["and hurry"])
        runner.finish(.done("1"))
        try await until { runner.started.count == 2 }
        #expect(runner.started[1].request == "second" && model.arbiter.current == nil)
        #expect(model.requests == ["second", "first"], "newest first, for the up arrow")
        runner.finish(.done("2"))
    }

    /// Typing into Helios is not grabbing the Mac, and what was paused before stays paused.
    @Test func barHoldsTask() async throws {
        let model = model(runner)
        model.send(NewTask(request: "x"))
        try await until { model.activity.phase == .thinking }
        model.barOpened()
        #expect(model.arbiter.current == .button && model.ignoresInput)
        model.barClosed(sent: false)
        #expect(model.arbiter.current == nil && !model.ignoresInput)
        model.pause()
        model.barOpened()
        model.barClosed(sent: false)
        #expect(model.arbiter.current == .button, "it was paused before")
        model.barOpened()
        model.barClosed(sent: true)
        #expect(model.arbiter.current == nil, "sending goes on")
        runner.finish(.done(""))
    }
}
