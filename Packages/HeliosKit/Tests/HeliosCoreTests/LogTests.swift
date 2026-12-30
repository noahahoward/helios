import Foundation
import Testing
@testable import HeliosCore

struct LogTests {
    @Test func oneLinePerEvent() {
        let line = Log.line("stop", ["reason": .code(StopReason.hotkey), "took": .ms(12.34), "parts": .int(8), "idle": .flag(true)], at: Date(timeIntervalSince1970: 0))
        #expect(line == "1970-01-01T00:00:00.000Z stop reason=hotkey took=12.3ms parts=8 idle=true\n")
    }

    @Test func keepsFiveFilesAndDropsTheOldest() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("helios-log-\(UUID())")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = LogFile(folder: folder, limit: 100, keep: 5)
        for n in 0..<70 { file.write("line \(String(format: "%03d", n))\n") }          // 9 bytes each, 11 per file
        let names = try FileManager.default.contentsOfDirectory(atPath: folder.path).sorted()
        #expect(names == ["helios.1.log", "helios.2.log", "helios.3.log", "helios.4.log", "helios.log"])
        let text = try names.map { try String(contentsOf: folder.appendingPathComponent($0), encoding: .utf8) }
        #expect(text.allSatisfy { $0.utf8.count <= 100 })
        #expect(text.last?.hasSuffix("line 069\n") == true, "the newest line is in the current file")
        #expect(!text.joined().contains("line 000"))
        let mode = try FileManager.default.attributesOfItem(atPath: folder.appendingPathComponent("helios.log").path)[.posixPermissions] as? Int
        #expect(mode == 0o600)
    }
}
