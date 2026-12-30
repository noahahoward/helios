import Foundation
import Testing
@testable import HeliosDiagnostics

struct ProbeRequestTests {
    @Test func readsNameFileAndOptions() throws {
        let request = try #require(ProbeRequest(arguments: ["Helios", "--probe", "P3", "--out", "/tmp/a b.json", "--wait", "20"]))
        #expect(request.name == "P3")
        #expect(request.out.path == "/tmp/a b.json")
        #expect(request.options == ["wait": "20"])
    }

    @Test(arguments: [["Helios"], ["Helios", "--probe"], ["Helios", "--probe", "P3"], ["Helios", "--out", "/tmp/a.json"]])
    func anythingElseStartsTheApp(arguments: [String]) {
        #expect(ProbeRequest(arguments: arguments) == nil)
    }
}
