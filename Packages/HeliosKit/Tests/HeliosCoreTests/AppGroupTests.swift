import Testing
@testable import HeliosCore

struct AppGroupTests {
    @Test func groupsAreComplete() {
        let all = AppGroup.allCases.flatMap(\.bundleIDs)
        #expect(Set(all).count == all.count, "an app is in two groups")
        #expect(AppGroup.allCases.allSatisfy { $0.bundleIDs.count >= 5 })
    }

    @Test(arguments: [("com.apple.mail", AppGroup.mail), ("com.tinyspeck.slackmacgap", .messaging), ("com.apple.ScriptEditor2", .runsCommands), ("com.googlecode.iterm2", .runsCommands),
                      ("com.brave.Browser", .browser), ("com.1password.1password", .passwords), ("com.apple.SecurityAgent", .systemPrompt)])
    func knowsTheGroup(id: String, group: AppGroup) {
        #expect(AppGroup.of(id) == group)
        #expect(AppGroup.of(id.uppercased()) == group, "macOS does not care about upper and lower case here, so neither may we")
    }

    @Test func otherAppsHaveNoGroup() {
        #expect(AppGroup.of("com.apple.finder") == nil)
        #expect(AppGroup.of("com.apple.mail.evil") == nil)
    }
}
