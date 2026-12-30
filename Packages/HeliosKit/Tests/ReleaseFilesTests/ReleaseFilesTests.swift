import Foundation
import Testing

/// The files a release is made of must agree, so a push cannot go out with version, changelog and note telling different
/// stories. And whoever downloads Helios must find out how to open it right where they are told to install it.
struct ReleaseFilesTests {
    private func read(_ name: String) throws -> String {
        var folder = URL(filePath: #filePath)
        for _ in 0..<5 { folder.deleteLastPathComponent() }
        return try String(contentsOf: folder.appending(path: name), encoding: .utf8)
    }

    private func version() throws -> String {
        let line = try #require(try read("Config/Version.xcconfig").split(separator: "\n").first { $0.hasPrefix("MARKETING_VERSION") })
        return try #require(line.split(separator: "=").last).trimmingCharacters(in: .whitespaces)
    }

    @Test func versionIsWellFormed() throws {
        #expect(try version().wholeMatch(of: /\d+\.\d+\.\d+/) != nil)
    }

    @Test func newestChangelogEntryIsThisVersion() throws {
        let version = try version(), entry = try #require(try read("CHANGELOG.md").split(separator: "\n").first { $0.hasPrefix("## ") })
        #expect(String(entry).wholeMatch(of: /## (\S+) — \d{4}-\d{2}-\d{2}/)?.1 ?? "" == version, "\(entry). Bump both, and rewrite UPDATE-NOTE.md.")
    }

    @Test func noteIsTwoShortSentences() throws {
        let note = try read("UPDATE-NOTE.md").replacing(/<!--.*?-->/.dotMatchesNewlines(), with: "").trimmingCharacters(in: .whitespacesAndNewlines)
        #expect(note.matches(of: /[.!?](\s|$)/).count == 2, "\(note)")
        #expect(note.count > 20 && note.count < 280)
    }

    @Test func firstOpenStepsFollowInstall() throws {
        let readme = try read("README.md").split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        let headings = readme.enumerated().filter { $0.element.hasPrefix("#") }
        let install = try #require(headings.firstIndex { $0.element == "## Install" })
        try #require(headings.count > install + 2)
        #expect(headings[install + 1].element == "### The first time you open it")
        let steps = readme[headings[install + 1].offset..<headings[install + 2].offset].joined(separator: "\n")
        for words in ["Privacy & Security", "Open Anyway", "1.", "4."] { #expect(steps.contains(words)) }
    }
}
