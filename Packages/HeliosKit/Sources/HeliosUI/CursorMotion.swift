import Foundation
import HeliosCore

/// One glide of the cursor: where it is at any moment. Knows no windows, so it can be tested.
nonisolated struct CursorMotion: Equatable, Sendable {
    var from, to: GlobalPoint
    var start, duration: Double

    static func duration(distance: Double, choice: CursorChoice, reduceMotion: Bool) -> Double {
        guard !reduceMotion, choice != .instant else { return 0 }
        let natural = min(max(Tunables.glideStart + distance / Tunables.glideSpeed, Tunables.glideShortest), Tunables.glideLongest)
        return choice == .fast ? natural / 2 : natural
    }

    func isOver(at time: Double) -> Bool { time >= start + duration }

    func position(at time: Double) -> GlobalPoint {
        guard duration > 0, time < start + duration else { return to }
        guard time > start else { return from }
        let t = (time - start) / duration
        let eased = t < 0.5 ? 4 * t * t * t : 1 - pow(-2 * t + 2, 3) / 2
        let dx = to.x - from.x, dy = to.y - from.y
        // A hand does not move in a straight line. The arc is 6% of the way at its highest, across the direction of travel.
        let arc = sin(eased * .pi) * 0.06
        return GlobalPoint(x: from.x + dx * eased + dy * arc, y: from.y + dy * eased - dx * arc)
    }
}
