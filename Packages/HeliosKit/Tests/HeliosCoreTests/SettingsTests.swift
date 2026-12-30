import Foundation
import HeliosTestSupport
import Testing
@testable import HeliosCore

struct SettingsTests {
    @Test func defaultsMatchPlan() {
        let s = TemporarySettings().settings
        #expect(!s[.openAtLogin] && s[.keepInMenuBar] && s[.startModelAtLaunch])
        #expect(s[.pauseOnInput] && s[.returnPointer] && s[.askNewApps])
        #expect(s[.cursorMovement] == .natural && s[.agentPictures] == .automatic && s[.stepsBeforeAsking] == 60)
        #expect(s[.helperAutomatic] && !s[.keepHelperReady] && s[.helperIdle] == .after10 && s[.helperMinutes] == 20)
        #expect(s[.voiceEngine] == .apple && s[.spokenReplies] == .automatic && s[.voiceLanguage] == "" && s[.replyVoice] == "")
        #expect(s[.microphone] == "" && s[.speaker] == "" && s[.history] == .days30 && s[.modelsFolder] == "")
    }

    @Test func storesAndReads() {
        let store = TemporarySettings()
        store.settings[.agentPictures] = .never
        store.settings[.stepsBeforeAsking] = 120
        store.settings[.voiceLanguage] = "de_CH"
        let again = Settings(suite: store.name)
        #expect(again[.agentPictures] == .never && again[.stepsBeforeAsking] == 120 && again[.voiceLanguage] == "de_CH")
        #expect(store.raw.string(forKey: "agent.pictures") == "never", "readable with the defaults command")
        #expect(store.raw.integer(forKey: "agent.steps") == 120)
    }

    @Test func badStoredValueFallsBack() {
        let store = TemporarySettings()
        store.raw.set("sometimes", forKey: "agent.pictures")
        store.raw.set("yes please", forKey: "agent.pauseOnInput")
        store.raw.set(100_000, forKey: "agent.steps")
        #expect(store.settings[.agentPictures] == .automatic)
        #expect(store.settings[.pauseOnInput], "a safety setting must not be switched off by a broken value")
        #expect(store.settings[.stepsBeforeAsking] == 60, "only what the settings page offers")
    }

    @Test func tellsWhoListens() async {
        let store = TemporarySettings(), stream = store.settings.changes(of: .cursorMovement)
        store.settings[.agentPictures] = .always
        store.settings[.cursorMovement] = .fast
        store.settings[.cursorMovement] = .instant
        var iterator = stream.makeAsyncIterator()
        #expect(await iterator.next() == .fast)
        #expect(await iterator.next() == .instant)
    }
}
