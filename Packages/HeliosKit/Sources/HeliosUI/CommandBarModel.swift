import Foundation
import HeliosAgent
import HeliosCore
import Observation
import UniformTypeIdentifiers

/// What the command bar knows and does. The window around it is in CommandBar.swift.
@Observable final class CommandBarModel {
    struct FollowUp: Equatable { var id: TaskID; var request: String }

    var text = ""
    var brain = Brain.main
    var followsUp = false
    /// While the file panel is open, the bar loses the keyboard and must not close.
    var isChoosingFile = false
    /// Something is being dragged over the bar.
    var isTargeted = false
    private(set) var attachments: [Attachment] = []
    private(set) var followUp: FollowUp?

    @ObservationIgnored private var app: AppRef?
    @ObservationIgnored private var history: [String] = []
    /// Where the user is in the history, and what they had typed before going there.
    @ObservationIgnored private var place: (index: Int, draft: String)?
    @ObservationIgnored private let taskRuns: () -> Bool
    @ObservationIgnored private let send: (NewTask) -> Void
    @ObservationIgnored private let add: (NewTask) -> Void
    @ObservationIgnored private let close: () -> Void

    /// `taskRuns` is asked anew every time, because a task may end while the user is typing. `send` starts a task or lets it
    /// wait for its turn, `add` gives the request to the running one.
    init(taskRuns: @escaping () -> Bool, send: @escaping (NewTask) -> Void, add: @escaping (NewTask) -> Void, close: @escaping () -> Void) {
        self.taskRuns = taskRuns
        self.send = send
        self.add = add
        self.close = close
    }

    /// `app` is the one in front right now, before the bar takes the keyboard.
    func open(over app: AppRef?, history: [String], followUp: FollowUp?) {
        self.app = app
        self.history = history
        self.followUp = followUp
        followsUp = false
        brain = .main
        place = nil
    }

    var hint: String { taskRuns() ? "↩ Add to this task · ⌥↩ Do next" : "↩ Send · esc" }

    var followUpTitle: String? {
        guard let request = followUp?.request else { return nil }
        let words = request.split(separator: " "), start = words.prefix(4).joined(separator: " ")
        return "Follow up on “\(start)\(words.count > 4 ? "…" : "")”"
    }

    func submit(option: Bool) {
        var request = text.trimmingCharacters(in: .whitespacesAndNewlines), brain = brain
        if request.lowercased().hasPrefix("/helper ") {
            brain = .helper
            request = String(request.dropFirst("/helper ".count)).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        guard !request.isEmpty else { return }
        let follows = followsUp ? followUp : nil
        let task = NewTask(request: request, origin: follows == nil ? .typed : .followUp, attachments: attachments, brain: brain, previousID: follows?.id, startingApp: app)
        text = ""
        attachments = []
        if taskRuns(), !option { add(task) } else { send(task) }
        close()
    }

    /// What was typed stays for the next time.
    func cancel() { close() }

    func earlier() {
        let next = (place?.index ?? -1) + 1
        guard history.indices.contains(next) else { return }
        place = (next, place?.draft ?? text)
        text = history[next]
    }

    func later() {
        guard let (index, draft) = place else { return }
        place = index == 0 ? nil : (index - 1, draft)
        text = index == 0 ? draft : history[index - 1]
    }

    func attach(_ urls: [URL]) {
        for url in urls where !attachments.contains(where: { $0.path == url.path }) {
            guard let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .fileSizeKey, .contentTypeKey]) else { continue }
            let kind: AttachmentKind = values.isDirectory == true ? .folder : values.contentType?.conforms(to: .image) == true ? .picture : .file
            attachments.append(Attachment(path: url.path, kind: kind, bytes: Int64(values.fileSize ?? 0)))
        }
    }

    func remove(_ attachment: Attachment) { attachments.removeAll { $0 == attachment } }
}
