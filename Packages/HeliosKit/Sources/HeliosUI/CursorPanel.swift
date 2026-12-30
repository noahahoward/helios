import AppKit
import HeliosCore
import HeliosExecution
import HeliosSystem
import Synchronization

/// The cursor itself: an arrow whose tip is in the middle of a small clear square, and what the states add to it.
final class CursorView: NSView {
    static let side = 120.0
    private let arrow = CAShapeLayer(), ring = CAShapeLayer(), dot = CAShapeLayer(), caret = CALayer(), sign = CAShapeLayer()
    private(set) var state = CursorState.hidden

    override init(frame: NSRect) {
        super.init(frame: NSRect(x: 0, y: 0, width: Self.side, height: Self.side))
        wantsLayer = true
        layer?.masksToBounds = false
        let middle = CGPoint(x: Self.side / 2, y: Self.side / 2)
        for shape in [ring, arrow, dot, caret, sign] { layer?.addSublayer(shape) }

        // The usual arrow, tip at the middle. y points up here.
        let outline = CGMutablePath()
        outline.addLines(between: [(0, 0), (0, -21), (5.2, -16.4), (8.6, -24), (12.4, -22.3), (9.1, -14.9), (15.8, -14.6)].map { CGPoint(x: middle.x + $0.0, y: middle.y + $0.1) })
        outline.closeSubpath()
        arrow.path = outline
        arrow.strokeColor = .white
        arrow.lineWidth = 1.6
        arrow.lineJoin = .round
        arrow.shadowOpacity = 0.35
        arrow.shadowRadius = 2.5
        arrow.shadowOffset = CGSize(width: 0, height: -1)
        arrow.frame = bounds

        for shape in [ring, dot, sign] { shape.frame = bounds }
        ring.fillColor = nil
        ring.lineWidth = 2.5
        ring.path = CGPath(ellipseIn: CGRect(x: middle.x - 22, y: middle.y - 22, width: 44, height: 44), transform: nil)
        dot.path = CGPath(ellipseIn: CGRect(x: middle.x + 18, y: middle.y - 14, width: 9, height: 9), transform: nil)
        caret.frame = CGRect(x: middle.x + 21, y: middle.y - 20, width: 2.5, height: 17)
        caret.cornerRadius = 1.2
        sign.fillColor = nil
        sign.lineWidth = 4
        sign.lineCap = .round
        sign.lineJoin = .round
        apply(.hidden, reduceMotion: true)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError("Helios makes its views in code.") }

    /// The user's accent colour. Graphite is no colour, and grey means paused, so then it is blue.
    static func accent(_ system: NSColor = .controlAccentColor) -> NSColor {
        (system.usingColorSpace(.sRGB)?.saturationComponent ?? 0) < 0.15 ? .systemBlue : system
    }

    static func color(of state: CursorState) -> NSColor {
        switch state {
        case .hidden, .thinking, .observing, .moving, .clicking, .typing, .waiting: accent()
        case .delegating, .receiving: .systemPurple
        case .approval: .systemOrange
        case .paused: .systemGray
        case .done: .systemGreen
        case .failed: .systemRed
        }
    }

    func apply(_ state: CursorState, reduceMotion: Bool) {
        self.state = state
        let color = Self.color(of: state).cgColor, middle = CGPoint(x: Self.side / 2, y: Self.side / 2)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for part in [arrow, ring, dot, caret, sign] as [CALayer] { part.removeAllAnimations() }
        arrow.fillColor = color
        arrow.opacity = state == .hidden ? 0 : 1
        ring.strokeColor = color
        ring.opacity = 0
        dot.fillColor = color
        dot.opacity = [.waiting, .delegating, .receiving].contains(state) ? 1 : 0
        caret.backgroundColor = color
        caret.opacity = state == .typing ? 1 : 0
        sign.strokeColor = color
        sign.opacity = state == .done || state == .failed ? 1 : 0
        let mark = CGMutablePath(), corner = CGPoint(x: middle.x + 20, y: middle.y - 12)
        if state == .failed {
            mark.addLines(between: [corner, CGPoint(x: corner.x + 11, y: corner.y + 11)])
            mark.addLines(between: [CGPoint(x: corner.x, y: corner.y + 11), CGPoint(x: corner.x + 11, y: corner.y)])
        } else {
            mark.addLines(between: [CGPoint(x: corner.x, y: corner.y + 5), CGPoint(x: corner.x + 5, y: corner.y), CGPoint(x: corner.x + 14, y: corner.y + 12)])
        }
        sign.path = mark
        CATransaction.commit()
        guard !reduceMotion else { return }

        switch state {
        case .thinking: arrow.add(Self.change("opacity", from: 1, to: 0.45, seconds: 0.8, swing: true), forKey: "pulse")
        case .observing:
            ring.add(Self.change("transform.scale", from: 0.5, to: 1.15, seconds: 0.7), forKey: "sweep")
            ring.add(Self.change("opacity", from: 0.9, to: 0, seconds: 0.7), forKey: "fade")
        case .waiting: dot.add(Self.change("opacity", from: 1, to: 0.25, seconds: 0.6, swing: true), forKey: "blink")
        case .typing: caret.add(Self.change("opacity", from: 1, to: 0, seconds: 0.45, swing: true), forKey: "blink")
        case .delegating: dot.add(Self.change("transform.translation.x", from: -14, to: 18, seconds: 0.9, forever: true), forKey: "out")
        case .receiving: dot.add(Self.change("transform.translation.x", from: 18, to: -14, seconds: 0.9, forever: true), forKey: "in")
        default: break
        }
    }

    /// The ring closes on the point, then a wave goes out. It means "sent", not "worked".
    func playClick() {
        let close = Self.change("transform.scale", from: 1, to: 0.25, seconds: 0.08), out = Self.change("transform.scale", from: 0.25, to: 1.2, seconds: 0.3)
        let fade = Self.change("opacity", from: 0.9, to: 0, seconds: 0.38)
        out.beginTime = CACurrentMediaTime() + 0.08
        for (key, animation) in [("close", close), ("wave", out), ("fade", fade)] { ring.add(animation, forKey: key) }
    }

    private static func change(_ path: String, from: Double, to: Double, seconds: Double, swing: Bool = false, forever: Bool = false) -> CABasicAnimation {
        let animation = CABasicAnimation(keyPath: path)
        animation.fromValue = from
        animation.toValue = to
        animation.duration = seconds
        animation.autoreverses = swing
        animation.repeatCount = swing || forever ? .infinity : 1
        animation.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        return animation
    }
}

/// Calls back once per frame of a display. Tests move the time by hand.
protocol FrameTicking: AnyObject {
    func start(on window: NSWindow, _ tick: @escaping (Double) -> Void)
    func stop()
    var now: Double { get }
}

final class DisplayTicker: NSObject, FrameTicking {
    private var link: CADisplayLink?
    private var tick: ((Double) -> Void)?
    var now: Double { CACurrentMediaTime() }

    func start(on window: NSWindow, _ tick: @escaping (Double) -> Void) {
        stop()
        self.tick = tick
        link = window.displayLink(target: self, selector: #selector(frame))
        link?.add(to: .main, forMode: .common)
    }
    func stop() { link?.invalidate(); link = nil; tick = nil }
    @objc private func frame(_ link: CADisplayLink) { tick?(link.targetTimestamp) }
}

/// Everything Helios draws over other apps while it works: the cursor, the ring around the target and the strips.
@MainActor public final class OverlayController: CursorPresenting {
    private let panel = HeliosPanel(size: NSSize(width: CursorView.side, height: CursorView.side), level: .statusBar)
    private let view = CursorView(frame: .zero)
    private let ring = TargetRing()
    let strips = EdgeStrips()
    private let displays: DisplayWatcher
    private let settings: Settings
    private let ticker: any FrameTicking
    private let visible: Bool
    private let reducesMotion: () -> Bool
    private nonisolated let frozen = Mutex(false)
    private var arrival: CheckedContinuation<Void, Never>?
    private var limit: Task<Void, Never>?
    private(set) var position: GlobalPoint?

    /// `visible: false` moves everything as usual and shows nothing. For tests.
    init(displays: DisplayWatcher, settings: Settings, ticker: any FrameTicking, visible: Bool, reducesMotion: @escaping () -> Bool) {
        self.displays = displays
        self.settings = settings
        self.ticker = ticker
        self.visible = visible
        self.reducesMotion = reducesMotion
        panel.contentView = view
        panel.ignoresMouseEvents = true
        displays.onChange { [weak self] map in self?.displaysChanged(map) }
    }

    public convenience init(displays: DisplayWatcher) {
        self.init(displays: displays, settings: .shared, ticker: DisplayTicker(), visible: true, reducesMotion: { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion })
    }

    public var state: CursorState { view.state }

    public func show(_ state: CursorState, caption: String?) async {
        frozen.withLock { $0 = false }
        view.apply(state, reduceMotion: reducesMotion())
        if state == .clicking { view.playClick() }
        if state == .hidden {
            hideAll()
            return
        }
        if position == nil { place(at: displays.map.global(CocoaRect(NSRect(origin: NSEvent.mouseLocation, size: .zero))).center) }
        if visible { panel.orderFrontRegardless() }
        if state != .clicking && state != .moving { ring.hide() }
        if let position, let display = displays.map.display(containing: position) { strips.show(on: display, in: displays.map, color: CursorView.color(of: state), visible: visible) }
        if state == .done || state == .failed {
            Task {
                try? await Task.sleep(for: .seconds(Tunables.resultSeconds))
                if self.view.state == state { await self.show(.hidden, caption: nil) }
            }
        }
    }

    public func travel(to point: GlobalPoint, highlight: GlobalRect?) async {
        guard !frozen.withLock({ $0 }) else { return }
        view.apply(.moving, reduceMotion: reducesMotion())
        if let highlight { ring.show(around: highlight, in: displays.map, color: CursorView.color(of: .moving), visible: visible) }
        let from = position ?? point, distance = hypot(point.x - from.x, point.y - from.y)
        let motion = CursorMotion(from: from, to: point, start: ticker.now, duration: CursorMotion.duration(distance: distance, choice: settings[.cursorMovement], reduceMotion: reducesMotion()))
        if visible { panel.orderFrontRegardless() }
        if let display = displays.map.display(containing: point) { strips.show(on: display, in: displays.map, color: CursorView.color(of: .moving), visible: visible) }
        guard from != point, !motion.isOver(at: motion.start) else { place(at: point); return }      // already there, or no gliding wanted
        arrive()                                                  // a newer way replaces an unfinished one
        await withCheckedContinuation { continuation in
            arrival = continuation
            ticker.start(on: panel) { [weak self] time in self?.step(motion, time) }
            // A display that sleeps shows no frames. Then the cursor is simply there when its time is over.
            limit = Task {
                try? await Task.sleep(for: .seconds(motion.duration + Tunables.glideGrace))
                if !Task.isCancelled { step(motion, .infinity) }
            }
        }
    }

    public nonisolated func freeze() {
        frozen.withLock { $0 = true }
        // The next frame would notice too. This way nobody waits for it.
        DispatchQueue.main.async { [weak self] in MainActor.assumeIsolated { self?.arrive() } }
    }

    private func step(_ motion: CursorMotion, _ time: Double) {
        guard !frozen.withLock({ $0 }) else { arrive(); return }
        place(at: motion.position(at: time))
        if motion.isOver(at: time) { arrive() }
    }

    private func arrive() {
        ticker.stop()
        limit?.cancel()
        arrival?.resume()
        arrival = nil
    }

    private func place(at point: GlobalPoint) {
        position = point
        let half = CursorView.side / 2
        panel.setFrameOrigin(displays.map.cocoa(GlobalRect(x: point.x - half, y: point.y - half, width: CursorView.side, height: CursorView.side)).rect.origin)
    }

    private func hideAll() {
        arrive()
        panel.orderOut(nil)
        ring.hide()
        strips.hide()
        position = nil
    }

    /// A display was unplugged, added or moved. Nothing may be left hanging where a display used to be.
    func displaysChanged(_ map: DisplayMap) {
        ring.hide()
        guard let position, let display = map.display(containing: position) else { hideAll(); return }
        if strips.display != nil { strips.show(on: display, in: map, color: CursorView.color(of: state), visible: visible) }
    }
}
