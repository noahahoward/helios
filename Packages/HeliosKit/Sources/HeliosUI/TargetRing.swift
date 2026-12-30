import AppKit
import HeliosCore
import HeliosSystem

/// The frame around the control Helios is about to use.
final class TargetRing {
    private let panel = HeliosPanel(size: .zero, level: .statusBar)
    private let line = CAShapeLayer()
    private static let gap = 4.0

    init() {
        panel.ignoresMouseEvents = true
        let view = NSView()
        view.wantsLayer = true
        line.fillColor = nil
        line.lineWidth = 2.5
        view.layer?.addSublayer(line)
        panel.contentView = view
    }

    func show(around target: GlobalRect, in map: DisplayMap, color: NSColor, visible: Bool = true) {
        let frame = map.cocoa(target).rect.insetBy(dx: -Self.gap, dy: -Self.gap)
        panel.setFrame(frame, display: false)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        line.frame = CGRect(origin: .zero, size: frame.size)
        line.path = CGPath(roundedRect: line.bounds.insetBy(dx: 1.5, dy: 1.5), cornerWidth: min(8, frame.height / 3), cornerHeight: min(8, frame.height / 3), transform: nil)
        line.strokeColor = color.cgColor
        CATransaction.commit()
        if visible { panel.orderFrontRegardless() }
    }

    func hide() { panel.orderOut(nil) }
}
