import Foundation
import Testing
@testable import HeliosCore

struct PathsTests {
    private func support(user: String) -> URL { URL(fileURLWithPath: "/Users/\(user)/Library/Application Support/Helios") }
    private let temporary = URL(fileURLWithPath: "/private/var/folders/mp/kvtj71z54psbpn4p942m3zd40000gn/T")

    /// A Unix socket's path may have 103 bytes. macOS allows user names of 32 characters.
    @Test func socketPathFits() {
        let run = Paths.runFolder(support: support(user: String(repeating: "x", count: 32)), temporary: temporary)
        #expect(run.path.hasPrefix("/Users/"))
        #expect(Paths.socket("helper", in: run).utf8.count <= 103)
    }

    @Test func aVeryLongHomeFolderUsesTheTemporaryFolder() {
        let run = Paths.runFolder(support: support(user: String(repeating: "ü", count: 40)), temporary: temporary)
        #expect(run.path.hasPrefix(temporary.path))
        #expect(Paths.socket("helper", in: run).utf8.count <= 103)
    }

    @Test func everyEngineHasAFolderOfItsOwn() {
        let run = URL(fileURLWithPath: "/r")
        #expect(Paths.socket("main", in: run) == "/r/main/engine.sock")
        #expect(Paths.socket("helper", in: run) == "/r/helper/engine.sock")
    }
}
