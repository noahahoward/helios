import AppKit
import HeliosCore
import HeliosSystem
import SwiftUI

/// The bar at the bottom of the screen that says what Helios is doing, with pause and stop.
struct HUDView: View {
    let activity: Activity
    @Binding var isOpen: Bool
    var pause: () -> Void = {}
    var resume: () -> Void = {}
    var stop: () -> Void = {}
    var quit: () -> Void = {}

    private var phase: Activity.Phase { activity.phase }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let earlier = activity.earlier {
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Image(systemName: Theme.symbol(for: earlier)).foregroundStyle(Theme.color(for: earlier)).frame(width: 24).accessibilityHidden(true)
                    Text(earlier.text).lineLimit(isOpen ? 12 : 3).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                    Spacer(minLength: 8)
                    Button("Copy", systemImage: "doc.on.doc") { copy(earlier) }.labelStyle(.iconOnly).help("Copy")
                }
                Divider()
            }
            HStack(spacing: 12) {
                Image(systemName: Theme.symbol(for: phase)).font(.title3).foregroundStyle(Theme.color(for: phase)).frame(width: 24).accessibilityHidden(true)
                if phase.needsRoom {
                    Text("Done").font(.headline)
                    Spacer()
                    Button("Copy", systemImage: "doc.on.doc") { copy(phase) }.labelStyle(.titleAndIcon)
                } else {
                    Text(phase.text).lineLimit(3).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                    Spacer(minLength: 8)
                }
                if phase.isRunning {
                    if activity.step > 0 { Text("\(activity.step)").monospacedDigit().foregroundStyle(.secondary).accessibilityLabel("Step \(activity.step)") }
                    if phase.isPaused {
                        Button("Continue", action: resume).buttonStyle(.borderedProminent)
                    } else {
                        Button("Pause", systemImage: "pause.fill", action: pause).labelStyle(.iconOnly).help("Pause")
                    }
                    Button("Stop", systemImage: "stop.fill", action: stop).labelStyle(.iconOnly).help("Stop").disabled(phase == .stopping)
                }
                if case .failed(let error) = phase, let button = ErrorCopy.button(error), button.action == .quit { Button(button.title, action: quit) }
            }
            if phase.needsRoom { ScrollView { Text(phase.text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading) }.frame(maxHeight: 260) }
            if isOpen, phase.isRunning { details }
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
        .frame(width: Theme.hudWidth)
        .floating()
        .contentShape(.rect)
        .onTapGesture { isOpen.toggle() }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Helios")
    }

    @ViewBuilder private var details: some View {
        if !activity.plan.isEmpty {
            Divider()
            ForEach(Array(activity.plan.enumerated()), id: \.offset) { _, item in
                Label(item.text, systemImage: item.done ? "checkmark.circle.fill" : "circle").foregroundStyle(item.done ? .secondary : .primary)
            }
        }
        if !activity.recent.isEmpty {
            Divider()
            ForEach(Array(activity.recent.suffix(5).enumerated()), id: \.offset) { _, line in Text(line).font(.callout).foregroundStyle(.secondary) }
        }
    }

    private func copy(_ phase: Activity.Phase) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(phase.text, forType: .string)
    }
}

/// Puts the HUD above the Dock of the display Helios works on, and takes it away when there is nothing left to say.
final class HUDController {
    private let model: AppModel
    private let displays: DisplayWatcher
    private let panel = HeliosPanel(size: NSSize(width: Theme.hudWidth, height: 60), level: .statusBar)
    private var hiding: Task<Void, Never>?

    init(model: AppModel, displays: DisplayWatcher) {
        self.model = model
        self.displays = displays
        let host = NSHostingView(rootView: HUDHost(model: model, changed: { [weak self] in self?.place() }))
        host.sizingOptions = [.preferredContentSize, .intrinsicContentSize]
        panel.contentView = host
        displays.onChange { [weak self] _ in self?.place() }
    }

    /// Call it after every change of the activity.
    func update() {
        hiding?.cancel()
        guard model.activity.phase != .idle else { panel.orderOut(nil); return }
        place()
        panel.orderFrontRegardless()
        guard model.activity.phase.isOver else { return }
        hiding = Task { [weak self] in
            repeat { try? await Task.sleep(for: .seconds(Tunables.answerSeconds)) } while !Task.isCancelled && self?.pointerIsOver == true
            if !Task.isCancelled { self?.model.clear() }
        }
    }

    private var pointerIsOver: Bool { panel.isVisible && panel.frame.contains(NSEvent.mouseLocation) }

    private func place() {
        guard let content = panel.contentView else { return }
        let size = content.fittingSize, screen = screen.visibleFrame
        panel.setFrame(NSRect(x: screen.midX - size.width / 2, y: screen.minY + 14, width: size.width, height: size.height), display: true)
    }

    private var screen: NSScreen {
        let id = model.overlay.strips.display?.id
        return NSScreen.screens.first { ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value == id } ?? NSScreen.main ?? NSScreen.screens[0]
    }
}

private struct HUDHost: View {
    let model: AppModel
    let changed: () -> Void
    @State private var isOpen = false

    var body: some View {
        HUDView(activity: model.activity, isOpen: $isOpen, pause: model.pause, resume: model.resume, stop: model.stop, quit: { NSApp.terminate(nil) })
            .onGeometryChange(for: CGSize.self) { $0.size } action: { _ in changed() }
    }
}
