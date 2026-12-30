import AppKit
import HeliosCore
import SwiftUI
import UniformTypeIdentifiers

/// The field that opens with the shortcut, over whatever the user is doing.
struct CommandBarView: View {
    @Bindable var model: CommandBarModel
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField("What should Helios do?", text: $model.text, axis: .vertical)
                .textFieldStyle(.plain).font(.title2).lineLimit(1...6).focused($focused)
                .onKeyPress(.return, phases: .down) { press in
                    if press.modifiers.contains(.shift) { return .ignored }
                    model.submit(option: press.modifiers.contains(.option))
                    return .handled
                }
                .onKeyPress(.escape) { model.cancel(); return .handled }
                .onKeyPress(.upArrow) { model.earlier(); return .handled }
                .onKeyPress(.downArrow) { model.later(); return .handled }
                .onKeyPress(.tab) {
                    guard model.followUp != nil else { return .ignored }
                    model.followsUp.toggle()
                    return .handled
                }
            if !model.attachments.isEmpty {
                ScrollView(.horizontal) {
                    HStack {
                        ForEach(model.attachments, id: \.path) { file in
                            Button { model.remove(file) } label: { Label((file.path as NSString).lastPathComponent, systemImage: file.kind == .folder ? "folder" : file.kind == .picture ? "photo" : "doc") }
                                .buttonStyle(.bordered).controlSize(.small).help("Remove")
                        }
                    }
                }.scrollIndicators(.never)
            }
            HStack(spacing: 10) {
                Button("File", systemImage: "plus") { model.isChoosingFile = true }.controlSize(.small)
                if let title = model.followUpTitle { Toggle(title, isOn: $model.followsUp).toggleStyle(.button).controlSize(.small).help("Tab switches this on and off") }
                Spacer()
                Text(model.hint).font(.callout).foregroundStyle(.secondary)
            }
        }
        .padding(18)
        .frame(width: Theme.barWidth)
        .fixedSize(horizontal: false, vertical: true)             // as high as the text needs, whatever the window has now
        .floating()
        .onAppear { focused = true }
        .dropDestination(for: URL.self) { urls, _ in model.attach(urls); return true } isTargeted: { model.isTargeted = $0 }
        .fileImporter(isPresented: $model.isChoosingFile, allowedContentTypes: [.item, .folder], allowsMultipleSelection: true) { result in if case .success(let urls) = result { model.attach(urls) } }
    }
}

/// The bar is the one floating window that takes the keyboard, because the user types into it.
private final class KeyPanel: HeliosPanel { override var canBecomeKey: Bool { true } }

final class CommandBarController: NSObject, NSWindowDelegate {
    let bar: CommandBarModel
    private let panel = KeyPanel(size: NSSize(width: Theme.barWidth, height: 110), level: .statusBar)
    private let visible: Bool
    private let mouseIsDown: () -> Bool
    private(set) var isOpen = false

    /// `visible` is false in tests.
    init(bar: CommandBarModel, visible: Bool = true, mouseIsDown: @escaping () -> Bool = { NSEvent.pressedMouseButtons != 0 }) {
        self.bar = bar
        self.visible = visible
        self.mouseIsDown = mouseIsDown
        super.init()
        panel.delegate = self
    }

    var frame: NSRect { panel.frame }

    func open() {
        // Made anew, so the field has the keyboard every time.
        let host = NSHostingView(rootView: CommandBarView(model: bar).onGeometryChange(for: CGSize.self) { $0.size } action: { [weak self] in self?.fit($0) })
        host.sizingOptions = [.preferredContentSize, .intrinsicContentSize]
        panel.contentView = host
        let screen = (NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.screens[0]).visibleFrame, size = host.fittingSize
        panel.setFrame(NSRect(x: screen.midX - size.width / 2, y: screen.minY + screen.height * 0.62, width: size.width, height: size.height), display: true)
        isOpen = true
        if visible { panel.makeKeyAndOrderFront(nil) }
    }

    func close() {
        isOpen = false
        panel.orderOut(nil)
    }

    /// Another line, or files under the text. The upper edge stays where it is.
    private func fit(_ size: CGSize) {
        guard size.height > 0, size != panel.frame.size else { return }
        panel.setFrame(NSRect(x: panel.frame.minX, y: panel.frame.maxY - size.height, width: size.width, height: size.height), display: true)
    }

    /// A click anywhere else closes the bar, unless it is the beginning of a drag that ends here.
    func windowDidResignKey(_ notification: Notification) {
        guard isOpen, !bar.isChoosingFile else { return }
        Task {
            var isOver = false
            while mouseIsDown() {
                isOver = bar.isTargeted
                try? await Task.sleep(for: .milliseconds(20))
            }
            guard isOpen, !panel.isKeyWindow else { return }
            if isOver { panel.makeKey() } else { bar.cancel() }
        }
    }
}
