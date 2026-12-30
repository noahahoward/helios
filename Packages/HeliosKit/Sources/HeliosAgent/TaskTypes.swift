import Foundation
import HeliosCore

/// Which model works on a task.
public enum Brain: String, Codable, CaseIterable, Sendable { case main, helper }
public enum TaskOrigin: String, Codable, Sendable { case typed, spoken, followUp, handoff }
public enum AttachmentKind: String, Codable, Sendable { case file, folder, picture }

public struct Attachment: Codable, Hashable, Sendable {
    public var path: String
    public var kind: AttachmentKind
    public var bytes: Int64
    public init(path: String, kind: AttachmentKind, bytes: Int64) { self.path = path; self.kind = kind; self.bytes = bytes }
}

public struct PlanItem: Codable, Equatable, Sendable {
    public var text: String
    public var done: Bool
    public init(text: String, done: Bool) { self.text = text; self.done = done }
}

/// What the user asks for.
public struct NewTask: Equatable, Sendable {
    public var request: String
    public var origin: TaskOrigin
    public var attachments: [Attachment]
    public var brain: Brain
    /// The task this one follows up on.
    public var previousID: TaskID?
    /// The app that was in front when the user asked. The task starts there.
    public var startingApp: AppRef?
    public init(request: String, origin: TaskOrigin = .typed, attachments: [Attachment] = [], brain: Brain = .main, previousID: TaskID? = nil, startingApp: AppRef? = nil) {
        self.request = request; self.origin = origin; self.attachments = attachments; self.brain = brain; self.previousID = previousID; self.startingApp = startingApp
    }
}
