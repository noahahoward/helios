import AppKit
import HeliosAgent
import HeliosCore
import Testing
@testable import HeliosUI

@MainActor struct CommandBarTests {
    private let safari = AppRef(pid: 7, bundleID: "com.apple.Safari", name: "Safari")
    private final class Sent { var tasks: [NewTask] = [], added: [NewTask] = [], closed = 0, taskRuns = false }

    private func bar(_ sent: Sent, running: Bool = false, history: [String] = []) -> CommandBarModel {
        sent.taskRuns = running
        let bar = CommandBarModel(taskRuns: { sent.taskRuns }, send: { sent.tasks.append($0) }, add: { sent.added.append($0) }, close: { sent.closed += 1 })
        bar.open(over: safari, history: history, followUp: nil)
        return bar
    }

    @Test func returnSends() {
        let sent = Sent(), bar = bar(sent)
        bar.text = "  Make a folder  "
        bar.submit(option: false)
        #expect(sent.tasks == [NewTask(request: "Make a folder", startingApp: safari)], "with the app that was in front")
        #expect(sent.closed == 1 && bar.text.isEmpty)
    }

    @Test func nothingIsSentWithoutWords() {
        let sent = Sent(), bar = bar(sent)
        bar.text = " \n "
        bar.submit(option: false)
        #expect(sent.tasks.isEmpty && sent.closed == 0)
    }

    @Test func returnAddsAndOptionReturnQueuesWhileATaskRuns() {
        let sent = Sent(), first = bar(sent, running: true)
        #expect(first.hint == "↩ Add to this task · ⌥↩ Do next")
        first.text = "use the blue one"
        first.submit(option: false)
        #expect(sent.added == [NewTask(request: "use the blue one", startingApp: safari)] && sent.tasks.isEmpty)
        let second = bar(sent, running: true)
        second.text = "then open Mail"
        second.submit(option: true)
        #expect(sent.tasks.map(\.request) == ["then open Mail"])
        #expect(bar(sent).hint == "↩ Send · esc")
    }

    /// The task ends while the user is typing. What counts is what is true when they press Return.
    @Test func looksAgainWhenReturnIsPressed() {
        let sent = Sent(), bar = bar(sent, running: true)
        bar.text = "use the blue one"
        sent.taskRuns = false
        #expect(bar.hint == "↩ Send · esc")
        bar.submit(option: false)
        #expect(sent.tasks.map(\.request) == ["use the blue one"] && sent.added.isEmpty)
    }

    /// A long request must stay readable while it is typed, and the line being typed must not jump.
    @Test func growsDownwards() {
        let model = bar(Sent()), bar = CommandBarController(bar: model, visible: false)
        bar.open()
        let before = bar.frame
        model.text = "one\ntwo\nthree\nfour"
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.2))
        #expect(bar.frame.height > before.height + 50 && bar.frame.maxY == before.maxY)
        model.text = ""
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.2))
        #expect(bar.frame == before)
    }

    /// Fetching a file takes a click in Finder, and that takes the keyboard away from the bar. The bar has to be there when the
    /// file arrives. If the button is released anywhere else, it was a click somewhere else, and that closes the bar.
    @Test(arguments: [true, false]) func waitsForAFileThatIsBeingDragged(ontoTheBar: Bool) async throws {
        var mouseIsDown = true
        let sent = Sent(), model = bar(sent), bar = CommandBarController(bar: model, visible: false, mouseIsDown: { mouseIsDown })
        bar.open()
        bar.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
        try await Task.sleep(for: .milliseconds(80))
        #expect(sent.closed == 0)
        model.isTargeted = ontoTheBar
        try await Task.sleep(for: .milliseconds(80))
        mouseIsDown = false
        model.isTargeted = false                                    // macOS says so before it hands over the file
        for _ in 0..<200 where sent.closed == 0 { try await Task.sleep(for: .milliseconds(1)) }
        #expect(sent.closed == (ontoTheBar ? 0 : 1))
    }

    @Test func anotherAppInFrontClosesTheBar() async throws {
        let sent = Sent(), bar = CommandBarController(bar: bar(sent), visible: false, mouseIsDown: { false })
        bar.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
        try await Task.sleep(for: .milliseconds(50))
        #expect(sent.closed == 0, "it was not open")
        bar.open()
        bar.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
        for _ in 0..<1000 where sent.closed == 0 { try await Task.sleep(for: .milliseconds(1)) }
        #expect(sent.closed == 1)
    }

    @Test func helperIsChosenWithTheMenuOrWithASlash() {
        let sent = Sent(), chosen = bar(sent)
        chosen.brain = .helper
        chosen.text = "summarise this"
        chosen.submit(option: false)
        let typed = bar(sent)
        typed.text = "/helper summarise that"
        typed.submit(option: false)
        #expect(sent.tasks.map(\.brain) == [.helper, .helper] && sent.tasks[1].request == "summarise that")
        #expect(bar(sent).brain == .main, "only for one request")
    }

    @Test func escClosesBar() {
        let sent = Sent(), bar = bar(sent)
        bar.text = "half a thought"
        bar.cancel()
        #expect(sent.closed == 1 && sent.tasks.isEmpty)
        bar.open(over: safari, history: [], followUp: nil)
        #expect(bar.text == "half a thought", "what was typed is still there")
    }

    @Test func upArrowBringsBackEarlierRequests() {
        let bar = bar(Sent(), history: ["newest", "older"])
        bar.text = "draft"
        bar.earlier(); #expect(bar.text == "newest")
        bar.earlier(); bar.earlier(); #expect(bar.text == "older")
        bar.later(); #expect(bar.text == "newest")
        bar.later(); #expect(bar.text == "draft")
    }

    @Test func followUpChip() {
        let sent = Sent(), bar = bar(sent), id = TaskID.make()
        bar.open(over: safari, history: [], followUp: .init(id: id, request: "Make a folder called Receipts on my desktop"))
        #expect(bar.followUpTitle == "Follow up on “Make a folder called…”" && !bar.followsUp)
        bar.followsUp = true
        bar.text = "and one for 2027"
        bar.submit(option: false)
        #expect(sent.tasks.last?.previousID == id && sent.tasks.last?.origin == .followUp)
    }

    @Test func filesComeAlong() throws {
        let sent = Sent(), bar = bar(sent), folder = FileManager.default.temporaryDirectory.appending(path: "helios-bar-\(UUID())")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let note = folder.appending(path: "note.txt"), photo = folder.appending(path: "photo.PNG")
        try Data("hello".utf8).write(to: note)
        try Data([1, 2]).write(to: photo)
        bar.attach([note, photo, folder, note])
        #expect(bar.attachments.map(\.kind) == [.file, .picture, .folder] && bar.attachments[0].bytes == 5, "each only once")
        bar.text = "what is this?"
        bar.submit(option: false)
        #expect(sent.tasks[0].attachments.count == 3 && bar.attachments.isEmpty)
    }
}
