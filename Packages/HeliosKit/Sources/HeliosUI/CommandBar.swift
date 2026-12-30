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
        .floating()
        .onAppear { focused = true }
        .dropDestination(for: URL.self) { urls, _ in model.attach(urls); return true }
        .fileImporter(isPresented: $model.isChoosingFile, allowedContentTypes: [.item, .folder], allowsMultipleSelection: true) { result in if case .success(let urls) = result { model.attach(urls) } }
    }
}

/// The bar is the one floating window that takes the keyboard, because the user types into it.
private final class KeyPanel: HeliosPanel { override var canBecomeKey: Bool { true } }

final class CommandBarController: NSObject, NSWindowDelegate {
    let bar: CommandBarModel
    private let panel = KeyPanel(size: NSSize(width: Theme.barWidth, height: 110), level: .statusBar)

    init(bar: CommandBarModel) {
        self.bar = bar
        super.init()
        panel.delegate = self
    }

    var isOpen: Bool { panel.isVisible }

    func open() {
        // Made anew, so the field has the keyboard every time.
        let host = NSHostingView(rootView: CommandBarView(model: bar))
        host.sizingOptions = [.preferredContentSize, .intrinsicContentSize]
        panel.contentView = host
        let screen = (NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.screens[0]).visibleFrame, size = host.fittingSize
        panel.setFrame(NSRect(x: screen.midX - size.width / 2, y: screen.minY + screen.height * 0.62, width: size.width, height: size.height), display: true)
        panel.makeKeyAndOrderFront(nil)
    }

    func close() { panel.orderOut(nil) }

    /// A click anywhere else closes the bar.
    func windowDidResignKey(_ notification: Notification) { if isOpen, !bar.isChoosingFile { bar.cancel() } }
}
