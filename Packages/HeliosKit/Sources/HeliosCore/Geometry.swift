import CoreGraphics

/// Points, origin at the top left of the main display, y down. The space that accessibility, CoreGraphics and window frames share.
public struct GlobalPoint: Codable, Hashable, Sendable {
    public var x, y: Double
    public init(x: Double, y: Double) { self.x = x; self.y = y }
}

public struct GlobalRect: Codable, Hashable, Sendable {
    public var x, y, width, height: Double
    public init(x: Double, y: Double, width: Double, height: Double) { self.x = x; self.y = y; self.width = width; self.height = height }

    public var center: GlobalPoint { GlobalPoint(x: x + width / 2, y: y + height / 2) }

    /// The right and bottom edges belong to what comes next to it.
    public func contains(_ p: GlobalPoint) -> Bool { p.x >= x && p.x < x + width && p.y >= y && p.y < y + height }

    /// nil if they do not overlap. Touching is not overlapping.
    public func overlap(with other: GlobalRect) -> GlobalRect? {
        let left = max(x, other.x), top = max(y, other.y)
        let right = min(x + width, other.x + other.width), bottom = min(y + height, other.y + other.height)
        return right > left && bottom > top ? GlobalRect(x: left, y: top, width: right - left, height: bottom - top) : nil
    }
}

/// AppKit's space: origin at the bottom left of the main display, y up. A type of its own, so it cannot be mixed up with GlobalRect.
public struct CocoaRect: Hashable, Sendable {
    public var rect: CGRect
    public init(_ rect: CGRect) { self.rect = rect }
}

/// 0…1000 across and down the picture a model was shown.
public struct NormalizedPoint: Codable, Hashable, Sendable {
    public var x, y: Int
    public init(x: Int, y: Int) { self.x = x; self.y = y }
}
