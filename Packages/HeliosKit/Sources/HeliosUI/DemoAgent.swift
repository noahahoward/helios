#if DEBUG
import Foundation
import HeliosAgent
import HeliosCore
import HeliosExecution

/// Plays a made-up task, so that bar, HUD, cursor, pause and stop can be tried before there are models. Debug builds only.
/// It moves only Helios' own cursor and touches no app.
final class DemoAgent: TaskRunning {
    weak var model: AppModel?
    private var additions: [String] = []

    func add(_ addition: NewTask) { additions.append(addition.request) }

    func run(_ task: NewTask, report: @escaping (Activity.Phase) -> Void) async {
        guard let model else { return }
        let token = model.stopSignal.token(), overlay = model.overlay, display = model.displays.map.displays[0].bounds
        func at(_ x: Double, _ y: Double) -> GlobalRect { GlobalRect(x: display.x + display.width * x, y: display.y + display.height * y, width: 140, height: 32) }
        let steps: [(Activity.Phase, CursorState, GlobalRect?)] = [
            (.starting("a pretend model"), .waiting, nil), (.reading(task.startingApp?.name ?? "Finder"), .observing, nil), (.thinking, .thinking, nil),
            (.saying("Opening a pretend menu"), .clicking, at(0.3, 0.3)), (.checking, .observing, nil), (.thinking, .thinking, nil),
            (.saying("Typing a pretend name"), .typing, at(0.55, 0.45)), (.checking, .observing, nil), (.saying("Pressing a pretend button"), .clicking, at(0.7, 0.6)), (.checking, .observing, nil),
        ]
        for (phase, cursor, target) in steps {
            guard (try? await model.arbiter.waitUntilClear()) != nil, !model.stopSignal.isTripped(since: token) else { break }
            report(phase)
            if let target { await overlay.travel(to: target.center, highlight: target) }
            await overlay.show(cursor, caption: phase.text)
            try? await Task.sleep(for: .seconds(1))
        }
        guard !model.stopSignal.isTripped(since: token) else { await overlay.show(.hidden, caption: nil); return }
        await overlay.show(.done, caption: nil)
        report(.done("This was only a demonstration. Nothing was changed." + (additions.isEmpty ? "" : " You added: \(additions.joined(separator: "; ")).")))
        additions = []
    }
}
#endif
