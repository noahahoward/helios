import Foundation

/// JSON that keeps the order of its members, because the order of a schema's properties is the order a model writes them in.
///
/// The parser is strict: it takes what the JSON standard allows and nothing else, and refuses an object that names a member
/// twice. It never repairs anything, because its input is what a model or an engine wrote.
public indirect enum JSONValue: Codable, Equatable, Sendable {
    case null, bool(Bool), int(Int), double(Double), string(String), array([JSONValue]), object([Member])

    public struct Member: Equatable, Sendable {
        public var key: String
        public var value: JSONValue
        public init(key: String, value: JSONValue) { self.key = key; self.value = value }
    }

    public struct ParseProblem: Error, Equatable { public let offset: Int }

    public init(parsing data: Data) throws {
        var parser = Parser(bytes: Array(data))
        self = try parser.document()
    }

    /// The first member with that name. nil for anything that is not an object.
    public subscript(key: String) -> JSONValue? {
        guard case .object(let members) = self else { return nil }
        return members.first { $0.key == key }?.value
    }

    // Stored inside other values as its JSON text, so that the order survives an encoder that does not keep it.
    public init(from decoder: any Decoder) throws {
        self = try JSONValue(parsing: Data(try decoder.singleValueContainer().decode(String.self).utf8))
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(String(decoding: encoded(), as: UTF8.self))
    }

    /// Compact JSON.
    public func encoded() -> Data {
        var text = ""
        write(to: &text)
        return Data(text.utf8)
    }

    private func write(to text: inout String) {
        switch self {
        case .null: text += "null"
        case .bool(let value): text += value ? "true" : "false"
        case .int(let value): text += String(value)
        case .double(let value): text += value.isFinite ? value.description : "null"
        case .string(let value): Self.write(value, to: &text)
        case .array(let items):
            text += "["
            for (i, item) in items.enumerated() { if i > 0 { text += "," }; item.write(to: &text) }
            text += "]"
        case .object(let members):
            text += "{"
            for (i, member) in members.enumerated() {
                if i > 0 { text += "," }
                Self.write(member.key, to: &text)
                text += ":"
                member.value.write(to: &text)
            }
            text += "}"
        }
    }

    private static func write(_ value: String, to text: inout String) {
        text += "\""
        for scalar in value.unicodeScalars {
            switch scalar {
            case "\"": text += "\\\""
            case "\\": text += "\\\\"
            case "\n": text += "\\n"
            case "\r": text += "\\r"
            case "\t": text += "\\t"
            case _ where scalar.value < 0x20: text += "\\u00" + (scalar.value < 0x10 ? "0" : "") + String(scalar.value, radix: 16)
            default: text.unicodeScalars.append(scalar)
            }
        }
        text += "\""
    }

    private struct Parser {
        static let depthLimit = 64
        let bytes: [UInt8]
        var at = 0

        init(bytes: [UInt8]) { self.bytes = bytes }

        var problem: ParseProblem { ParseProblem(offset: at) }
        var next: UInt8? { at < bytes.count ? bytes[at] : nil }

        mutating func document() throws -> JSONValue {
            let value = try value(depth: 0)
            skipSpace()
            guard next == nil else { throw problem }
            return value
        }

        mutating func skipSpace() { while let byte = next, [0x20, 0x09, 0x0A, 0x0D].contains(byte) { at += 1 } }

        mutating func take(_ character: Character) -> Bool {
            guard next == character.asciiValue else { return false }
            at += 1
            return true
        }

        mutating func word(_ word: StaticString, _ value: JSONValue) throws -> JSONValue {
            let letters = word.withUTF8Buffer(Array.init)
            guard bytes[at...].starts(with: letters) else { throw problem }
            at += letters.count
            return value
        }

        mutating func value(depth: Int) throws -> JSONValue {
            skipSpace()
            switch next {
            case UInt8(ascii: "{"): return try object(depth: depth + 1)
            case UInt8(ascii: "["): return try array(depth: depth + 1)
            case UInt8(ascii: "\""): return .string(try string())
            case UInt8(ascii: "t"): return try word("true", .bool(true))
            case UInt8(ascii: "f"): return try word("false", .bool(false))
            case UInt8(ascii: "n"): return try word("null", .null)
            default: return try number()
            }
        }

        mutating func object(depth: Int) throws -> JSONValue {
            guard depth <= Self.depthLimit else { throw problem }
            at += 1
            var members: [Member] = [], names: Set<String> = []
            skipSpace()
            if take("}") { return .object([]) }
            repeat {
                skipSpace()
                guard next == UInt8(ascii: "\"") else { throw problem }
                let key = try string()
                guard names.insert(key).inserted else { throw problem }
                skipSpace()
                guard take(":") else { throw problem }
                members.append(Member(key: key, value: try value(depth: depth)))
                skipSpace()
            } while take(",")
            guard take("}") else { throw problem }
            return .object(members)
        }

        mutating func array(depth: Int) throws -> JSONValue {
            guard depth <= Self.depthLimit else { throw problem }
            at += 1
            var items: [JSONValue] = []
            skipSpace()
            if take("]") { return .array([]) }
            repeat {
                items.append(try value(depth: depth))
                skipSpace()
            } while take(",")
            guard take("]") else { throw problem }
            return .array(items)
        }

        mutating func string() throws -> String {
            at += 1
            var text: [UInt8] = []
            while let byte = next {
                at += 1
                switch byte {
                case UInt8(ascii: "\""):
                    guard let string = String(validating: text, as: UTF8.self) else { throw problem }
                    return string
                case UInt8(ascii: "\\"): try escape(into: &text)
                case 0..<0x20: throw problem
                default: text.append(byte)
                }
            }
            throw problem
        }

        mutating func escape(into text: inout [UInt8]) throws {
            guard let letter = next else { throw problem }
            at += 1
            switch letter {
            case UInt8(ascii: "\""), UInt8(ascii: "\\"), UInt8(ascii: "/"): text.append(letter)
            case UInt8(ascii: "b"): text.append(0x08)
            case UInt8(ascii: "f"): text.append(0x0C)
            case UInt8(ascii: "n"): text.append(0x0A)
            case UInt8(ascii: "r"): text.append(0x0D)
            case UInt8(ascii: "t"): text.append(0x09)
            case UInt8(ascii: "u"):
                var code = UInt32(try hex())
                if (0xD800..<0xDC00).contains(code) {            // the first half of a pair
                    guard take("\\"), take("u") else { throw problem }
                    let low = UInt32(try hex())
                    guard (0xDC00..<0xE000).contains(low) else { throw problem }
                    code = 0x10000 + (code - 0xD800) << 10 + (low - 0xDC00)
                }
                guard let scalar = Unicode.Scalar(code) else { throw problem }
                text.append(contentsOf: Array(String(Character(scalar)).utf8))
            default: throw problem
            }
        }

        mutating func hex() throws -> UInt16 {
            guard at + 4 <= bytes.count, bytes[at..<(at + 4)].allSatisfy({ Character(Unicode.Scalar($0)).isHexDigit }),
                  let value = UInt16(String(decoding: bytes[at..<(at + 4)], as: UTF8.self), radix: 16) else { throw problem }
            at += 4
            return value
        }

        mutating func digits() throws {
            let start = at
            while let byte = next, (0x30...0x39).contains(byte) { at += 1 }
            guard at > start else { throw problem }
        }

        mutating func number() throws -> JSONValue {
            let start = at
            var whole = true
            _ = take("-")
            if !take("0") { try digits() }
            if take(".") { whole = false; try digits() }
            if take("e") || take("E") {
                whole = false
                if !take("+") { _ = take("-") }
                try digits()
            }
            let text = String(decoding: bytes[start..<at], as: UTF8.self)
            if whole, let value = Int(text) { return .int(value) }
            guard let value = Double(text), value.isFinite else { throw problem }
            return .double(value)
        }
    }
}
