import AppKit
import HeliosCore
import HeliosSystem

/// Four thin lines along the edges of the display Helios is using. Small windows on purpose: a clear window over the whole
/// display makes macOS mix it into every frame, which slows the model down.
final class EdgeStrips {
    private var panels: [HeliosPanel] = []
    private(set) var display: DisplayInfo?

    nonisolated static func frames(for display: DisplayInfo) -> [GlobalRect] {
        let b = display.bounds, w = Tunables.edgeStripWidth
        return [GlobalRect(x: b.x, y: b.y, width: b.width, height: w), GlobalRect(x: b.x, y: b.y + b.height - w, width: b.width, height: w),
                GlobalRect(x: b.x, y: b.y, width: w, height: b.height), GlobalRect(x: b.x + b.width - w, y: b.y, width: w, height: b.height)]
    }

    func show(on display: DisplayInfo, in map: DisplayMap, color: NSColor, visible: Bool = true) {
        if panels.isEmpty {
            panels = (0..<4).map { _ in
                let panel = HeliosPanel(size: .zero, level: .statusBar)
                panel.ignoresMouseEvents = true
                panel.alphaValue = 0.85
                return panel
            }
        }
        for (panel, frame) in zip(panels, Self.frames(for: display)) {
            panel.setFrame(map.cocoa(frame).rect, display: false)
            panel.backgroundColor = color
            if visible { panel.orderFrontRegardless() }
        }
        self.display = display
    }

    func hide() {
        for panel in panels { panel.orderOut(nil) }
        display = nil
    }
}
