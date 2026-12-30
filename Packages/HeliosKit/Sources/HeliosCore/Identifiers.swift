/// An identifier that says what it belongs to: `task_k3v9…`. Stored as plain text.
public protocol PrefixedID: RawRepresentable, Hashable, Codable, Sendable where RawValue == String {
    static var prefix: String { get }
    init(rawValue: String)
}

extension PrefixedID {
    /// 12 characters out of 32, so two are never the same in practice.
    public static func make() -> Self {
        let letters = Array("abcdefghijklmnopqrstuvwxyz234567")
        return Self(rawValue: prefix + "_" + String((0..<12).map { _ in letters.randomElement()! }))
    }
}

public struct TaskID: PrefixedID { public static let prefix = "task"; public let rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
public struct StepID: PrefixedID { public static let prefix = "step"; public let rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
public struct ActionID: PrefixedID { public static let prefix = "act"; public let rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
public struct ObservationID: PrefixedID { public static let prefix = "obs"; public let rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
public struct HandoffID: PrefixedID { public static let prefix = "hand"; public let rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
public struct ApprovalID: PrefixedID { public static let prefix = "appr"; public let rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
public struct ArtifactID: PrefixedID { public static let prefix = "art"; public let rawValue: String; public init(rawValue: String) { self.rawValue = rawValue } }
