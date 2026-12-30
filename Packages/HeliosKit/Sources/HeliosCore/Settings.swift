import Foundation
import Synchronization

/// One setting: where it is stored, what it is if nobody chose anything, and what the settings page offers.
public struct SettingKey<Value: Codable & Equatable & Sendable>: Sendable {
    public let name: String
    public let fallback: Value
    /// Empty if every value is fine. Otherwise a stored value that is not in here counts as broken.
    public let options: [Value]

    public init(_ name: String, _ fallback: Value, options: [Value] = []) {
        self.name = name
        self.fallback = fallback
        self.options = options
    }
}

public enum PicturesChoice: String, Codable, CaseIterable, Sendable { case automatic, always, never }
public enum CursorChoice: String, Codable, CaseIterable, Sendable { case natural, fast, instant }
public enum SpeakChoice: String, Codable, CaseIterable, Sendable { case off, automatic, results, everything }
public enum VoiceChoice: String, Codable, CaseIterable, Sendable { case apple, miniCPM }
public enum IdleChoice: String, Codable, CaseIterable, Sendable { case never, after5, after10, after30, after60 }
public enum HistoryChoice: String, Codable, CaseIterable, Sendable { case nothing, days7, days30, days90, forever }

// The settings pages, row by row. The shortcuts are in HotkeyCenter.swift. An empty text means "what the system uses".
extension SettingKey where Value == Bool {
    public static var openAtLogin: Self { .init("general.openAtLogin", false) }
    public static var keepInMenuBar: Self { .init("general.menuBar", true) }
    public static var startModelAtLaunch: Self { .init("general.startModel", true) }
    public static var pauseOnInput: Self { .init("agent.pauseOnInput", true) }
    public static var returnPointer: Self { .init("agent.returnPointer", true) }
    public static var askNewApps: Self { .init("agent.askNewApps", true) }
    public static var helperAutomatic: Self { .init("helper.auto", true) }
    public static var keepHelperReady: Self { .init("helper.keepReady", false) }
}
extension SettingKey where Value == Int {
    public static var stepsBeforeAsking: Self { .init("agent.steps", 60, options: [30, 60, 120]) }
    public static var helperMinutes: Self { .init("helper.limit", 20, options: [20, 60, 120]) }
}
extension SettingKey where Value == String {
    public static var voiceLanguage: Self { .init("voice.language", "") }
    public static var replyVoice: Self { .init("voice.voice", "") }
    public static var microphone: Self { .init("voice.input", "") }
    public static var speaker: Self { .init("voice.output", "") }
    public static var modelsFolder: Self { .init("models.folder", "") }
}
extension SettingKey where Value == PicturesChoice { public static var agentPictures: Self { .init("agent.pictures", .automatic) } }
extension SettingKey where Value == CursorChoice { public static var cursorMovement: Self { .init("agent.cursor", .natural) } }
extension SettingKey where Value == IdleChoice { public static var helperIdle: Self { .init("helper.idle", .after10) } }
extension SettingKey where Value == VoiceChoice { public static var voiceEngine: Self { .init("voice.engine", .apple) } }
extension SettingKey where Value == SpeakChoice { public static var spokenReplies: Self { .init("voice.speak", .automatic) } }
extension SettingKey where Value == HistoryChoice { public static var history: Self { .init("privacy.history", .days30) } }

/// The user's choices, kept in the app's preferences. Works from any thread.
public final class Settings: Sendable {
    public static let shared = Settings(suite: nil)

    private let suite: String?
    private let listeners = Mutex<[UUID: @Sendable (String) -> Void]>([:])

    /// Tests use a suite of their own. nil is the app's own store.
    public init(suite: String?) { self.suite = suite }

    private var store: UserDefaults { suite.flatMap(UserDefaults.init(suiteName:)) ?? .standard }

    public subscript<Value>(_ key: SettingKey<Value>) -> Value {
        get {
            guard let object = store.object(forKey: key.name), PropertyListSerialization.propertyList([object], isValidFor: .binary),
                  let data = try? PropertyListSerialization.data(fromPropertyList: [object], format: .binary, options: 0),
                  let value = try? PropertyListDecoder().decode([Value].self, from: data).first,
                  key.options.isEmpty || key.options.contains(value) else { return key.fallback }
            return value
        }
        set {
            // Through an array, because a property list cannot be a single value. So "defaults read" shows plain values.
            guard let data = try? PropertyListEncoder().encode([newValue]),
                  let object = (try? PropertyListSerialization.propertyList(from: data, format: nil) as? [Any])?.first else { return }
            store.set(object, forKey: key.name)
            for listener in listeners.withLock({ Array($0.values) }) { listener(key.name) }
        }
    }

    /// Every new value from now on. Ends when nobody reads it any more.
    public func changes<Value>(of key: SettingKey<Value>) -> AsyncStream<Value> {
        let id = UUID()
        return AsyncStream { stream in
            listeners.withLock { $0[id] = { [weak self] name in if let self, name == key.name { stream.yield(self[key]) } } }
            stream.onTermination = { [weak self] _ in self?.listeners.withLock { $0[id] = nil } }
        }
    }
}
