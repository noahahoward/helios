import AppKit
import HeliosCore
import HeliosExecution
import HeliosSystem
import Testing
@testable import HeliosUI

struct CursorMotionTests {
    /// 0.12 s plus the distance at 3200 points per second, never under 0.15 or over 0.45.
    @Test(arguments: [(0.0, 0.15), (960, 0.42), (5000, 0.45)])
    func travelTime(distance: Double, seconds: Double) {
        #expect(abs(CursorMotion.duration(distance: distance, choice: .natural, reduceMotion: false) - seconds) < 0.001)
        #expect(abs(CursorMotion.duration(distance: distance, choice: .fast, reduceMotion: false) - seconds / 2) < 0.001)
        #expect(CursorMotion.duration(distance: distance, choice: .instant, reduceMotion: false) == 0)
        #expect(CursorMotion.duration(distance: distance, choice: .natural, reduceMotion: true) == 0)
    }

    @Test func glidesFromStartToEnd() {
        let motion = CursorMotion(from: GlobalPoint(x: 0, y: 0), to: GlobalPoint(x: 960, y: 0), start: 10, duration: 0.42)
        #expect(motion.position(at: 9) == GlobalPoint(x: 0, y: 0))
        #expect(motion.position(at: 10.42) == GlobalPoint(x: 960, y: 0) && motion.position(at: 99) == GlobalPoint(x: 960, y: 0))
        let xs = stride(from: 10.0, through: 10.42, by: 0.02).map { motion.position(at: $0).x }
        #expect(zip(xs, xs.dropFirst()).allSatisfy { $0 <= $1 }, "never backwards")
        let half = motion.position(at: 10.21)
        #expect(abs(half.x - 480) < 1 && half.y != 0 && abs(half.y) < 80, "a slight arc")
        #expect(!motion.isOver(at: 10.41) && motion.isOver(at: 10.43))
    }

    @Test func noMotionIsOverAtOnce() {
        let motion = CursorMotion(from: GlobalPoint(x: 0, y: 0), to: GlobalPoint(x: 5, y: 5), start: 1, duration: 0)
        #expect(motion.isOver(at: 1) && motion.position(at: 1) == GlobalPoint(x: 5, y: 5))
    }
}

struct EdgeStripTests {
    @Test func stripsPerDisplay() {
        let displays = [DisplayInfo(id: 1, bounds: GlobalRect(x: 0, y: 0, width: 1728, height: 1117), scale: 2, name: "", isMain: true),
                        DisplayInfo(id: 2, bounds: GlobalRect(x: -1920, y: 37, width: 1920, height: 1080), scale: 1, name: "", isMain: false)]
        for display in displays {
            let strips = EdgeStrips.frames(for: display), b = display.bounds
            #expect(strips.count == 4)
            for strip in strips {
                #expect(min(strip.width, strip.height) == 3)
                #expect(strip.overlap(with: b) == strip, "nothing sticks out onto the neighbour")
            }
            // Together they touch all four edges.
            #expect(strips.contains { $0.y == b.y && $0.width == b.width } && strips.contains { $0.y + $0.height == b.y + b.height && $0.width == b.width })
            #expect(strips.contains { $0.x == b.x && $0.width == 3 } && strips.contains { $0.x + $0.width == b.x + b.width && $0.width == 3 })
        }
    }
}

@MainActor struct HeliosPanelTests {
    private func click(_ type: NSEvent.EventType, at point: NSPoint, in window: NSWindow, tag: Int64) -> NSEvent {
        let event = NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil,
                                       eventNumber: 0, clickCount: 1, pressure: 1)!
        let marked = event.cgEvent!
        marked.setIntegerValueField(.eventSourceUserData, value: tag)
        return NSEvent(cgEvent: marked)!
    }

    /// Helios must never be able to press its own Allow button.
    @Test func ownEventsAreIgnored() {
        let panel = HeliosPanel(size: NSSize(width: 100, height: 100), level: .statusBar)
        var received: [Int64] = []
        panel.onEventForTests = { received.append($0.cgEvent?.getIntegerValueField(.eventSourceUserData) ?? 0) }
        panel.sendEvent(click(.leftMouseDown, at: NSPoint(x: 5, y: 5), in: panel, tag: Tunables.eventTag))
        panel.sendEvent(click(.leftMouseDown, at: NSPoint(x: 5, y: 5), in: panel, tag: 0))
        #expect(received == [0])
    }

    @Test func neverTakesFocusAndShowsEverywhere() {
        let panel = HeliosPanel(size: NSSize(width: 10, height: 10), level: .statusBar)
        #expect(!panel.canBecomeMain && !panel.canBecomeKey && !panel.hidesOnDeactivate && !panel.isOpaque)
        #expect(panel.styleMask.contains(.nonactivatingPanel))
        #expect(panel.collectionBehavior.isSuperset(of: [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]))
    }
}

/// Frames come when the test says so.
@MainActor private final class ManualTicker: FrameTicking {
    var now = 100.0
    private var tick: ((Double) -> Void)?
    var isRunning: Bool { tick != nil }
    func start(on window: NSWindow, _ tick: @escaping (Double) -> Void) { self.tick = tick }
    func stop() { tick = nil }
    func advance(_ seconds: Double) { now += seconds; tick?(now) }
}

@MainActor struct OverlayControllerTests {
    private let ticker = ManualTicker(), displays = DisplayWatcher()
    private func overlay(reducesMotion: Bool = false) -> OverlayController {
        OverlayController(displays: displays, settings: Settings(suite: "/tmp/helios-no-such-store"), ticker: ticker, visible: false, reducesMotion: { reducesMotion })
    }
    private func untilMoving() async throws {
        for _ in 0..<2000 where !ticker.isRunning { try await Task.sleep(for: .milliseconds(1)) }
        try #require(ticker.isRunning)
    }

    @Test func jumpsWhenMotionIsReduced() async {
        let overlay = overlay(reducesMotion: true)
        await overlay.travel(to: GlobalPoint(x: 100, y: 300), highlight: nil)
        await overlay.travel(to: GlobalPoint(x: 700, y: 300), highlight: nil)
        #expect(overlay.position == GlobalPoint(x: 700, y: 300) && !ticker.isRunning)
    }

    @Test func arrivesWhereItShouldGo() async throws {
        let overlay = overlay(), target = GlobalPoint(x: 700, y: 300)
        await overlay.travel(to: GlobalPoint(x: 100, y: 300), highlight: nil)             // the first way starts where it ends
        let way = Task { await overlay.travel(to: target, highlight: nil) }
        try await untilMoving()
        ticker.advance(0.1)
        #expect(overlay.position != target && overlay.position!.x > 100)
        ticker.advance(1)
        await way.value
        #expect(overlay.position == target && !ticker.isRunning)
    }

    /// A display that sleeps shows no frames. The task must not wait for one until somebody comes back.
    @Test func aSleepingDisplayHoldsNobodyUp() async throws {
        let overlay = overlay(), target = GlobalPoint(x: 700, y: 300)
        await overlay.travel(to: GlobalPoint(x: 100, y: 300), highlight: nil)
        let way = Task { await overlay.travel(to: target, highlight: nil) }
        try await untilMoving()
        for _ in 0..<1500 where ticker.isRunning { try await Task.sleep(for: .milliseconds(1)) }
        #expect(overlay.position == target && !ticker.isRunning)
        overlay.freeze()                                          // so that a mistake fails here and does not wait for ever
        await way.value
    }

    @Test func freezeIsImmediate() async throws {
        let overlay = overlay()
        await overlay.travel(to: GlobalPoint(x: 100, y: 300), highlight: nil)
        let way = Task { await overlay.travel(to: GlobalPoint(x: 700, y: 300), highlight: nil) }
        try await untilMoving()
        ticker.advance(0.1)
        let place = overlay.position
        await Task.detached { overlay.freeze() }.value                                     // from any thread
        ticker.advance(0.1)
        await way.value
        #expect(overlay.position == place, "not one more step")
        await overlay.travel(to: GlobalPoint(x: 5, y: 5), highlight: nil)
        #expect(overlay.position == place, "and no new way until something is shown again")
        await overlay.show(.thinking, caption: nil)
        await overlay.travel(to: place!, highlight: nil)
        #expect(overlay.state == .moving)
    }

    @Test func rebuildOnDisplayChange() async {
        let overlay = overlay(), point = GlobalPoint(x: 100, y: 100)
        await overlay.travel(to: point, highlight: nil)
        #expect(overlay.strips.display != nil)
        let moved = DisplayInfo(id: 9, bounds: GlobalRect(x: 0, y: 0, width: 800, height: 600), scale: 1, name: "", isMain: true)
        overlay.displaysChanged(DisplayMap(displays: [moved], mainHeight: 600))
        #expect(overlay.strips.display == moved)
        overlay.displaysChanged(DisplayMap(displays: [DisplayInfo(id: 9, bounds: GlobalRect(x: 5000, y: 0, width: 800, height: 600), scale: 1, name: "", isMain: true)], mainHeight: 600))
        #expect(overlay.strips.display == nil && overlay.position == nil, "its display is gone, so nothing stays behind")
    }
}

@MainActor struct CursorSnapshotTests {
    /// With the graphite accent colour, "working" would look like "paused".
    @Test func workingNeverLooksLikePaused() {
        #expect(CursorView.accent(NSColor(white: 0.55, alpha: 1)) == .systemBlue)
        #expect(CursorView.accent(NSColor(srgbRed: 0.55, green: 0.55, blue: 0.58, alpha: 1)) == .systemBlue)
        #expect(CursorView.accent(.systemGreen) == .systemGreen)
    }

    /// All states side by side, each with its name, on a light and a dark ground.
    @Test(arguments: [false, true]) func snapshots(dark: Bool) throws {
        let side = CursorView.side, states = CursorState.allCases
        try Snapshot.draw("cursor-\(dark ? "dark" : "light")", size: NSSize(width: side * 5, height: (side + 20) * 3), dark: dark) { context in
            for (i, state) in states.enumerated() {
                let view = CursorView(frame: .zero)
                view.apply(state, reduceMotion: true)
                view.layoutSubtreeIfNeeded()
                context.saveGState()
                context.translateBy(x: side * Double(i % 5), y: (side + 20) * Double(2 - i / 5) + 20)
                view.layer?.render(in: context)
                NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
                (state.rawValue as NSString).draw(at: NSPoint(x: 30, y: -14), withAttributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: dark ? NSColor.white : .black])
                context.restoreGState()
            }
        }
    }
}
