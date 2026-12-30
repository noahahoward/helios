import AppKit
import HeliosCore
import HeliosSystem
import SwiftUI

/// What macOS allows Helios to do, with a button for each and help when it does not work.
struct PermissionsPage: View {
    let permissions: PermissionManager
    @State private var choosesApp = false
    @State private var askedFor: String?

    var body: some View {
        Form {
            Section {
                ForEach(PermissionText.used, id: \.self) { kind in PermissionRow(kind: kind, permissions: permissions) }
            } footer: {
                Text("macOS shows a small indicator while Helios uses another app. That is normal.")
            }
            Section("Apps Helios may use") {
                ForEach(permissions.apps) { app in
                    LabeledContent {
                        if app.isAllowed {
                            Label("Allowed", systemImage: "checkmark").foregroundStyle(.green)
                        } else {
                            Button(askedFor == app.id ? "Waiting for macOS…" : "Allow…") { allow(app.id) }.disabled(askedFor != nil)
                        }
                    } label: { Text(app.name) }
                }
                Button("Add an app…") { choosesApp = true }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("Permissions")
        .keepsFresh(permissions)
        .fileImporter(isPresented: $choosesApp, allowedContentTypes: [.application]) { result in
            guard case .success(let url) = result, let id = Bundle(url: url)?.bundleIdentifier else { return }
            permissions.remember(id, name: url.deletingPathExtension().lastPathComponent)
            allow(id)
        }
        .fileDialogDefaultDirectory(URL(filePath: "/Applications"))
    }

    private func allow(_ bundleID: String) {
        askedFor = bundleID
        Task {
            _ = await permissions.requestControl(of: bundleID)
            askedFor = nil
        }
    }
}

extension View {
    /// Looks when it appears, and again when the user comes back from System Settings.
    func keepsFresh(_ permissions: PermissionManager) -> some View {
        task { await permissions.refresh() }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in Task { await permissions.refresh() } }
    }
}

struct PermissionRow: View {
    let kind: PermissionKind
    let permissions: PermissionManager
    @State private var showsHelp = false
    /// Help is for those who have tried.
    @State private var tried = false

    private var state: PermissionState { permissions.states[kind] ?? .notGranted }

    var body: some View {
        LabeledContent {
            VStack(alignment: .trailing, spacing: 6) {
                Text(PermissionText.state(kind, state, apps: permissions.apps.filter(\.isAllowed).map(\.name))).foregroundStyle(state == .granted ? .green : .secondary)
                HStack {
                    if state != .granted, state != .unavailable {
                        if tried { Button("Not working?") { showsHelp = true }.buttonStyle(.link).popover(isPresented: $showsHelp) { help } }
                        Button(kind == .speechFiles ? "Set up" : state == .someApps ? "Open Settings" : "Allow…") { act() }
                    }
                }
            }
        } label: {
            Label { VStack(alignment: .leading, spacing: 2) { Text(PermissionText.title(kind)); Text(PermissionText.why(kind)).font(.callout).foregroundStyle(.secondary) } }
                icon: { Image(systemName: PermissionText.symbol(kind)).foregroundStyle(Theme.amber).frame(width: 22) }
        }
    }

    private func act() {
        tried = true
        if state == .someApps { permissions.openSettings(kind) } else { Task { _ = await permissions.request(kind) } }
    }

    private var help: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("If the switch is on but Helios still says no").font(.headline)
            Text("1. Open System Settings with the button below.\n2. Select Helios in the list and remove it with the minus button.\n3. Add Helios again with the plus button and switch it on.")
            HStack {
                Button("Open Settings") { permissions.openSettings(kind) }
                Button("Check again") { showsHelp = false; Task { await permissions.refresh() } }.buttonStyle(.borderedProminent)
            }
        }.padding().frame(width: 360)
    }
}
