#if HELIOS_DIAGNOSTICS
import AppKit
import HeliosCore
import HeliosExecution
import HeliosSystem

/// Shows every state of the cursor on every display: `Helios --demo cursor`.
public enum CursorDemo {
    public static func run() async {
        let displays = DisplayWatcher(), overlay = OverlayController(displays: displays)
        for display in displays.map.displays {
            let b = display.bounds
            await overlay.travel(to: GlobalPoint(x: b.x + b.width * 0.3, y: b.y + b.height * 0.3), highlight: nil)
            for (i, state) in CursorState.allCases.enumerated() where state != .hidden {
                let target = GlobalRect(x: b.x + b.width * (0.25 + 0.12 * Double(i % 5)), y: b.y + b.height * (0.3 + 0.12 * Double(i % 4)), width: 120, height: 32)
                if state == .moving || state == .clicking { await overlay.travel(to: target.center, highlight: target) }
                await overlay.show(state, caption: nil)
                try? await Task.sleep(for: .seconds(1.1))
            }
        }
        await overlay.show(.hidden, caption: nil)
    }
}
#endif
