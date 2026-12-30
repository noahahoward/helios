import Foundation
import Testing
@testable import HeliosCore

struct SettingsTests {
    /// A store of its own for each test. The name of a suite may be a path, so it lies in the temporary folder and not among
    /// the preferences of this Mac.
    private final class Store {
        let folder = FileManager.default.temporaryDirectory.appending(path: "helios-settings-\(UUID())")
        var name: String { folder.appending(path: "test").path }
        lazy var settings = Settings(suite: name)
        var raw: UserDefaults { UserDefaults(suiteName: name)! }
        init() { try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        deinit { try? FileManager.default.removeItem(at: folder) }
    }

    @Test func defaultsMatchPlan() {
        let s = Store().settings
        #expect(!s[.openAtLogin] && s[.keepInMenuBar] && s[.startModelAtLaunch])
        #expect(s[.pauseOnInput] && s[.returnPointer] && s[.askNewApps])
        #expect(s[.cursorMovement] == .natural && s[.agentPictures] == .automatic && s[.stepsBeforeAsking] == 60)
        #expect(s[.helperAutomatic] && !s[.keepHelperReady] && s[.helperIdle] == .after10 && s[.helperMinutes] == 20)
        #expect(s[.voiceEngine] == .apple && s[.spokenReplies] == .automatic && s[.voiceLanguage] == "" && s[.replyVoice] == "")
        #expect(s[.microphone] == "" && s[.speaker] == "" && s[.history] == .days30 && s[.modelsFolder] == "")
    }

    @Test func storesAndReads() {
        let store = Store()
        store.settings[.agentPictures] = .never
        store.settings[.stepsBeforeAsking] = 120
        store.settings[.voiceLanguage] = "de_CH"
        let again = Settings(suite: store.name)
        #expect(again[.agentPictures] == .never && again[.stepsBeforeAsking] == 120 && again[.voiceLanguage] == "de_CH")
        #expect(store.raw.string(forKey: "agent.pictures") == "never", "readable with the defaults command")
        #expect(store.raw.integer(forKey: "agent.steps") == 120)
    }

    @Test func badStoredValueFallsBack() {
        let store = Store()
        store.raw.set("sometimes", forKey: "agent.pictures")
        store.raw.set("yes please", forKey: "agent.pauseOnInput")
        store.raw.set(100_000, forKey: "agent.steps")
        #expect(store.settings[.agentPictures] == .automatic)
        #expect(store.settings[.pauseOnInput], "a safety setting must not be switched off by a broken value")
        #expect(store.settings[.stepsBeforeAsking] == 60, "only what the settings page offers")
    }

    @Test func tellsWhoListens() async {
        let store = Store(), stream = store.settings.changes(of: .cursorMovement)
        store.settings[.agentPictures] = .always
        store.settings[.cursorMovement] = .fast
        store.settings[.cursorMovement] = .instant
        var iterator = stream.makeAsyncIterator()
        #expect(await iterator.next() == .fast)
        #expect(await iterator.next() == .instant)
    }
}
