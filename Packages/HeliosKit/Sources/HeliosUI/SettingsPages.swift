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
    let shortcuts: Shortcuts

    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") { GeneralSettings(settings: settings) }
            Tab("Agent", systemImage: "cursorarrow.motionlines") { AgentSettings(settings: settings) }
            Tab("Shortcuts", systemImage: "keyboard") { ShortcutSettings(shortcuts: shortcuts) }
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

/// The switches for pausing, for the pointer and for apps nobody mentioned come together with what they switch.
struct AgentSettings: View {
    @Stored private var cursor: CursorChoice

    init(settings: Settings) { _cursor = Stored(.cursorMovement, in: settings) }

    var body: some View {
        Form {
            Picker("Cursor movement", selection: $cursor) {
                Text("Natural").tag(CursorChoice.natural)
                Text("Fast").tag(CursorChoice.fast)
                Text("Instant").tag(CursorChoice.instant)
            }
        }.formStyle(.grouped)
    }
}

struct ShortcutSettings: View {
    let shortcuts: Shortcuts

    var body: some View {
        Form {
            Section {
                LabeledContent("Open Helios") { ShortcutRecorder(role: .summon, shortcuts: shortcuts) }
                LabeledContent("Pause or continue") { ShortcutRecorder(role: .pause, shortcuts: shortcuts) }
                LabeledContent("Stop") { ShortcutRecorder(role: .stop, shortcuts: shortcuts) }
            } footer: {
                Text("They work in every app. Escape stops Helios only while it is working; the rest of the time it belongs to the app you are in.")
            }
        }
        .formStyle(.grouped)
    }
}
