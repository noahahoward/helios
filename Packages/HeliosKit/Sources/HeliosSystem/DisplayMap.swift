import AppKit
import HeliosCore

public struct DisplayInfo: Equatable, Sendable {
    public var id: UInt32
    public var bounds: GlobalRect
    /// Pixels per point.
    public var scale: Double
    public var name: String
    public var isMain: Bool
    public init(id: UInt32, bounds: GlobalRect, scale: Double, name: String, isMain: Bool) { self.id = id; self.bounds = bounds; self.scale = scale; self.name = name; self.isMain = isMain }
}

/// Where the displays are, and the only place where coordinates change from one space to another.
///
/// Accessibility, CoreGraphics and ScreenCaptureKit count from the top left of the main display, AppKit from its bottom left.
public struct DisplayMap: Equatable, Sendable {
    public let displays: [DisplayInfo]
    private let mainHeight: Double

    public init(displays: [DisplayInfo], mainHeight: Double) {
        self.displays = displays
        self.mainHeight = mainHeight
    }

    @MainActor public static func current() -> DisplayMap {
        let displays = NSScreen.screens.compactMap { screen -> DisplayInfo? in
            guard let id = (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value else { return nil }
            let r = CGDisplayBounds(id)
            return DisplayInfo(id: id, bounds: GlobalRect(x: r.minX, y: r.minY, width: r.width, height: r.height), scale: screen.backingScaleFactor,
                               name: screen.localizedName, isMain: id == CGMainDisplayID())
        }
        return DisplayMap(displays: displays, mainHeight: CGDisplayBounds(CGMainDisplayID()).height)
    }

    public func global(_ r: CocoaRect) -> GlobalRect {
        GlobalRect(x: r.rect.minX, y: mainHeight - (r.rect.minY + r.rect.height), width: r.rect.width, height: r.rect.height)
    }

    public func cocoa(_ r: GlobalRect) -> CocoaRect {
        CocoaRect(CGRect(x: r.x, y: mainHeight - (r.y + r.height), width: r.width, height: r.height))
    }

    public func display(containing p: GlobalPoint) -> DisplayInfo? { displays.first { $0.bounds.contains(p) } }

    public func display(mostlyContaining r: GlobalRect) -> DisplayInfo? {
        let shares = displays.compactMap { display in display.bounds.overlap(with: r).map { (display, $0.width * $0.height) } }
        return shares.max { $0.1 < $1.1 }?.0
    }

    /// A place on one display, counted from that display's own corner, as ScreenCaptureKit wants it.
    public func local(_ r: GlobalRect, on d: DisplayInfo) -> CGRect { CGRect(x: r.x - d.bounds.x, y: r.y - d.bounds.y, width: r.width, height: r.height) }

    /// Where a point of 0…1000 in a picture lies on the screen. 1000 is the last point inside, not the first one outside.
    /// Numbers beyond that end at the edge, so the point never leaves the picture.
    public static func point(_ n: NormalizedPoint, in captured: GlobalRect) -> GlobalPoint {
        func place(_ value: Int, _ start: Double, _ length: Double) -> Double { start + min(length * Double(min(max(value, 0), 1000)) / 1000, max(length - 1, 0)) }
        return GlobalPoint(x: place(n.x, captured.x, captured.width), y: place(n.y, captured.y, captured.height))
    }

    /// nil if the point is not in the picture.
    public static func normalized(_ p: GlobalPoint, in captured: GlobalRect) -> NormalizedPoint? {
        guard captured.contains(p) else { return nil }
        return NormalizedPoint(x: Int(((p.x - captured.x) / captured.width * 1000).rounded()), y: Int(((p.y - captured.y) / captured.height * 1000).rounded()))
    }
}
