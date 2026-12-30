import ApplicationServices

public struct AppRef: Codable, Hashable, Sendable {
    public var pid: Int32
    public var bundleID, name: String
    public init(pid: Int32, bundleID: String, name: String) { self.pid = pid; self.bundleID = bundleID; self.name = name }
}

public struct WindowRef: Codable, Hashable, Sendable {
    public var number: UInt32?
    public var title: String
    public var frame: GlobalRect
    public var isDialog: Bool
    public init(number: UInt32?, title: String, frame: GlobalRect, isDialog: Bool) { self.number = number; self.title = title; self.frame = frame; self.isDialog = isDialog }

    /// Says whether two of these are the same window: by number if it is known, else by title.
    public var key: String { number.map { "#\($0)" } ?? "title:\(title)" }
}

/// What a control is, in the words the model reads.
public enum ElementRole: String, Codable, CaseIterable, Sendable {
    case button, link, field, textArea = "text area", secureField = "password field", checkbox, radio, popup, menuItem = "menu item", tab, row, cell
    case slider, stepper, disclosure, image, text, heading, list, table, area, group, seenText = "seen text", other
}

public enum ElementState: String, Codable, CaseIterable, Sendable { case disabled, focused, selected, on, off, mixed, expanded, collapsed }

/// What must still be true of a control right before Helios acts on it. `path` lists the accessibility roles from the window
/// down, so it also answers "is this in a web page" and "is this in a sheet".
public struct ElementFingerprint: Codable, Hashable, Sendable {
    public var role: ElementRole
    public var label: String
    public var identifier: String?
    public var path: String
    public init(role: ElementRole, label: String, identifier: String?, path: String) { self.role = role; self.label = label; self.identifier = identifier; self.path = path }
}

/// A live accessibility element. Only AXClient and ActionExecutor look inside, each on its own queue.
public struct AXRef: @unchecked Sendable {
    public let raw: AXUIElement
    public init(raw: AXUIElement) { self.raw = raw }
}

/// How well a model finds things in a picture, as measured when it was first started.
public enum Pointing: String, Codable, Sendable { case untested, off, refined, direct }
/// In which way a model writes a point.
public enum PointOrder: String, Codable, CaseIterable, Sendable { case xy1000, yx1000, xyUnit, xyPixels }
