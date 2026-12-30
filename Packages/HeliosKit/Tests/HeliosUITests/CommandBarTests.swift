import Foundation
import HeliosAgent
import HeliosCore
import Testing
@testable import HeliosUI

@MainActor struct CommandBarTests {
    private let safari = AppRef(pid: 7, bundleID: "com.apple.Safari", name: "Safari")
    private final class Sent { var tasks: [NewTask] = [], added: [String] = [], queued: [NewTask] = [], closed = 0 }

    private func bar(_ sent: Sent, running: Bool = false, history: [String] = []) -> CommandBarModel {
        let bar = CommandBarModel(send: { sent.tasks.append($0) }, add: { sent.added.append($0) }, queue: { sent.queued.append($0) }, close: { sent.closed += 1 })
        bar.open(over: safari, taskRuns: running, history: history, followUp: nil)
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
        #expect(sent.added == ["use the blue one"] && sent.tasks.isEmpty)
        let second = bar(sent, running: true)
        second.text = "then open Mail"
        second.submit(option: true)
        #expect(sent.queued.map(\.request) == ["then open Mail"])
        #expect(bar(sent).hint == "↩ Send · esc")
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
        bar.open(over: safari, taskRuns: false, history: [], followUp: nil)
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
        bar.open(over: safari, taskRuns: false, history: [], followUp: .init(id: id, request: "Make a folder called Receipts on my desktop"))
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
