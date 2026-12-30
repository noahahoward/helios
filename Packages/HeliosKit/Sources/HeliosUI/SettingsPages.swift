import HeliosCore
import HeliosSystem
import ServiceManagement
import SwiftUI

/// A setting as a view needs it: reads and writes the store, and draws again when it changes.
@propertyWrapper struct Stored<Value: Codable & Equatable & Sendable>: DynamicProperty {
    @State private var value: Value
    private let key: SettingKey<Value>
    private let settings: Settings

    init(_ key: SettingKey<Value>, in settings: Settings) {
        self.key = key
        self.settings = settings
        _value = State(initialValue: settings[key])
    }

    var wrappedValue: Value { get { value } nonmutating set { value = newValue; settings[key] = newValue } }
    var projectedValue: Binding<Value> { Binding { value } set: { wrappedValue = $0 } }
}

/// The settings window. Voice, models and the helper get their pages when they exist.
struct SettingsView: View {
    let settings: Settings
    /// Tells the app that a shortcut changed. Returns what is wrong with it, if anything.
    var shortcutChanged: (HotkeyRole) -> String? = { _ in nil }

    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") { GeneralSettings(settings: settings) }
            Tab("Agent", systemImage: "cursorarrow.motionlines") { AgentSettings(settings: settings) }
            Tab("Shortcuts", systemImage: "keyboard") { ShortcutSettings(settings: settings, changed: shortcutChanged) }
        }
        .frame(width: 520)
    }
}

struct GeneralSettings: View {
    @Stored private var menuBar: Bool
    @State private var opensAtLogin = SMAppService.mainApp.status == .enabled
    @State private var problem: String?

    init(settings: Settings) { _menuBar = Stored(.keepInMenuBar, in: settings) }

    var body: some View {
        Form {
            Toggle("Open at login", isOn: $opensAtLogin).onChange(of: opensAtLogin) { _, wanted in
                do {
                    if wanted { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
                    problem = nil
                } catch {
                    problem = "macOS did not accept this. You can change it in System Settings, General, Login Items."
                    opensAtLogin = SMAppService.mainApp.status == .enabled
                }
            }
            if let problem { Text(problem).font(.callout).foregroundStyle(.red) }
            Toggle("Keep Helios in the menu bar", isOn: $menuBar)
        }.formStyle(.grouped)
    }
}

struct AgentSettings: View {
    @Stored private var pauses: Bool
    @Stored private var returnsPointer: Bool
    @Stored private var asksNewApps: Bool
    @Stored private var cursor: CursorChoice

    init(settings: Settings) {
        _pauses = Stored(.pauseOnInput, in: settings)
        _returnsPointer = Stored(.returnPointer, in: settings)
        _asksNewApps = Stored(.askNewApps, in: settings)
        _cursor = Stored(.cursorMovement, in: settings)
    }

    var body: some View {
        Form {
            Toggle("Pause when I use the mouse or keyboard", isOn: $pauses)
            Toggle("Put the pointer back after a click", isOn: $returnsPointer)
            Toggle("Ask before using apps I did not mention", isOn: $asksNewApps)
            Picker("Cursor movement", selection: $cursor) {
                Text("Natural").tag(CursorChoice.natural)
                Text("Fast").tag(CursorChoice.fast)
                Text("Instant").tag(CursorChoice.instant)
            }
        }.formStyle(.grouped)
    }
}

struct ShortcutSettings: View {
    @Stored private var summon: Hotkey
    @Stored private var pause: Hotkey
    @Stored private var stop: Hotkey
    @State private var problem: String?
    let changed: (HotkeyRole) -> String?

    init(settings: Settings, changed: @escaping (HotkeyRole) -> String?) {
        _summon = Stored(.summonShortcut, in: settings)
        _pause = Stored(.pauseShortcut, in: settings)
        _stop = Stored(.stopShortcut, in: settings)
        self.changed = changed
    }

    var body: some View {
        Form {
            Section {
                LabeledContent("Open Helios") { ShortcutRecorder(role: .summon, key: $summon) }
                LabeledContent("Pause or continue") { ShortcutRecorder(role: .pause, key: $pause) }
                LabeledContent("Stop") { ShortcutRecorder(role: .stop, key: $stop) }
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text("They work in every app. Escape stops Helios only while it is working; the rest of the time it belongs to the app you are in.")
                    if let problem { Text(problem).foregroundStyle(.red) }
                }
            }
        }
        .formStyle(.grouped)
        .onChange(of: summon) { problem = changed(.summon) }
        .onChange(of: pause) { problem = changed(.pause) }
        .onChange(of: stop) { problem = changed(.stop) }
    }
}
