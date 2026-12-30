import Foundation
import Testing
@testable import HeliosCore

struct IdentifierTests {
    @Test func idHasPrefixAndLength() {
        let id = TaskID.make().rawValue
        #expect(id.wholeMatch(of: /task_[a-z2-7]{12}/) != nil, "\(id)")
        #expect(HandoffID.make().rawValue.hasPrefix("hand_"))
        #expect(TaskID.make() != TaskID.make())
    }

    @Test func idIsStoredAsPlainText() throws {
        let data = try JSONEncoder().encode([StepID(rawValue: "step_a")])
        #expect(String(decoding: data, as: UTF8.self) == #"["step_a"]"#)
        #expect(try JSONDecoder().decode([StepID].self, from: data) == [StepID(rawValue: "step_a")])
    }
}
