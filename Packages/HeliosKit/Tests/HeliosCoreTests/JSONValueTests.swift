import Foundation
import Testing
@testable import HeliosCore

struct JSONValueTests {
    private func parse(_ text: String) throws -> JSONValue { try JSONValue(parsing: Data(text.utf8)) }

    @Test(arguments: [#"{"b":1,"a":2}"#, "[]", "{}", #"[true,false,null,-3,2.5,"x",{"y":[]}]"#, "9223372036854775807"])
    func jsonKeepsOrder(text: String) throws {
        #expect(String(decoding: try parse(text).encoded(), as: UTF8.self) == text)
    }

    @Test func readsKindsOfValues() throws {
        #expect(try parse(" [ 1 , 1.0 , 1e3 , -0 ] ") == .array([.int(1), .double(1), .double(1000), .int(0)]))
        #expect(try parse(#"{"a":{"b":"c"}}"#)["a"]?["b"] == .string("c"))
        #expect(try parse(#"{"a":1}"#)["b"] == nil)
        #expect(try parse("99999999999999999999") == .double(1e20))
    }

    @Test(arguments: ["\"", "\\", "\n\r\t\u{8}\u{c}", "\u{0}", "\u{1f}", "né😀", "</screen>", "\u{202e}"])
    func jsonEscapes(text: String) throws {
        let data = JSONValue.object([.init(key: text, value: .string(text))]).encoded()
        #expect(try JSONValue(parsing: data)[text] == .string(text))
        // Apple's parser must read the same, so nobody downstream sees something else.
        #expect(try JSONSerialization.jsonObject(with: data) as? [String: String] == [text: text])
    }

    @Test func readsEscapedCharacters() throws {
        #expect(try parse(#""\u0041\ud83d\ude00\/\b""#) == .string("A😀/\u{8}"))
    }

    @Test func jsonRejectsDepth65() throws {
        #expect(throws: Never.self) { try parse(String(repeating: "[", count: 64) + String(repeating: "]", count: 64)) }
        #expect(throws: JSONValue.ParseProblem.self) { try parse(String(repeating: "[", count: 65) + String(repeating: "]", count: 65)) }
    }

    @Test(arguments: ["", "{", "[1,]", "{\"a\":1,}", "{a:1}", "01", "1.", ".5", "+1", "1 2", "{} x", "nul", "'a'", "\"a\nb\"", #""\x""#, #""\ud83d""#, #""\u12""#, "[1 2]", "NaN", #"{"a":1,"a":2}"#])
    func jsonRejectsWhatIsNotJSON(text: String) {
        #expect(throws: JSONValue.ParseProblem.self) { try parse(text) }
    }

    @Test func rejectsBrokenText() {
        #expect(throws: JSONValue.ParseProblem.self) { try JSONValue(parsing: Data([0x22, 0xff, 0x22])) }
    }

    /// Inside other stored values it is kept as text, because JSONEncoder does not promise to keep the order of keys.
    @Test func orderSurvivesBeingStored() throws {
        let value = try parse(#"{"z":1,"a":{"y":2,"b":3}}"#)
        #expect(try JSONDecoder().decode([JSONValue].self, from: JSONEncoder().encode([value])) == [value])
    }
}
