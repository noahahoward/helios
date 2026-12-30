import AppKit
import HeliosCore
import HeliosSystem
import SwiftUI

/// What macOS allows Helios to do, with a button for each and help when it does not work.
struct PermissionsPage: View {
    let permissions: PermissionManager
    /// Apps the user has worked with, for allowing them one by one.
    var apps: [AppRef] = []
    @State private var choosesApp = false
    @State private var askedFor: String?

    var body: some View {
        Form {
            Section {
                ForEach(PermissionText.used, id: \.self) { kind in PermissionRow(kind: kind, permissions: permissions, apps: allowed.map(\.name)) }
            } footer: {
                Text("macOS shows a small indicator while Helios uses another app. That is normal.")
            }
            Section("Apps Helios may use") {
                ForEach(apps, id: \.bundleID) { app in
                    LabeledContent {
                        if permissions.canControl(app.bundleID) {
                            Label("Allowed", systemImage: "checkmark").foregroundStyle(.green)
                        } else {
                            Button(askedFor == app.bundleID ? "Waiting for macOS…" : "Allow…") { allow(app.bundleID) }.disabled(askedFor != nil)
                        }
                    } label: { Text(app.name) }
                }
                Button("Add an app…") { choosesApp = true }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("Permissions")
        .task { await permissions.refresh() }
        // The user comes back from System Settings.
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in Task { await permissions.refresh() } }
        .fileImporter(isPresented: $choosesApp, allowedContentTypes: [.application]) { result in
            if case .success(let url) = result, let id = Bundle(url: url)?.bundleIdentifier { allow(id) }
        }
        .fileDialogDefaultDirectory(URL(filePath: "/Applications"))
    }

    private var allowed: [AppRef] { apps.filter { permissions.canControl($0.bundleID) } }

    private func allow(_ bundleID: String) {
        askedFor = bundleID
        Task {
            _ = await permissions.requestControl(of: bundleID)
            askedFor = nil
        }
    }
}

struct PermissionRow: View {
    let kind: PermissionKind
    let permissions: PermissionManager
    var apps: [String] = []
    @State private var showsHelp = false
    /// Help is for those who have tried.
    @State private var tried = false

    private var state: PermissionState { permissions.states[kind] ?? .notGranted }

    var body: some View {
        LabeledContent {
            VStack(alignment: .trailing, spacing: 6) {
                Text(PermissionText.state(kind, state, apps: apps)).foregroundStyle(state == .granted ? .green : .secondary)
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
