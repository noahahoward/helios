#if HELIOS_DIAGNOSTICS
import AppKit

/// One experiment, asked for on the command line: `--probe P2 --out result.json [--name value …]`.
public struct ProbeRequest: Equatable, Sendable {
    public var name: String
    public var out: URL
    public var options: [String: String] = [:]

    /// nil if the arguments ask for no probe. Then the app starts as usual.
    public init?(arguments: [String]) {
        guard let at = arguments.firstIndex(of: "--probe"), at + 1 < arguments.count else { return nil }
        name = arguments[at + 1]
        var rest = arguments[(at + 2)...]
        while let key = rest.popFirst(), let value = rest.popFirst(), key.hasPrefix("--") {
            options[String(key.dropFirst(2))] = value
        }
        guard let path = options.removeValue(forKey: "out") else { return nil }
        out = URL(fileURLWithPath: path)
    }
}

/// Runs experiments inside the real app, so that macOS judges Helios and not the terminal. scripts/probe.sh starts them.
/// The results hold numbers and yes or no, never text from the screen.
@MainActor public enum ProbeRunner {
    public static func run(_ request: ProbeRequest) async -> Int32 {
        var result: [String: Any] = ["probe": request.name, "macOS": ProcessInfo.processInfo.operatingSystemVersionString]
        do {
            guard let probe = Probes.all[request.name] else { throw ProbeProblem("There is no probe called \(request.name).") }
            result["facts"] = try await probe(request)
        } catch {
            result["problem"] = "\(error)"
        }
        guard let data = try? JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys]),
              (try? data.write(to: request.out)) != nil else { return 2 }
        return result["problem"] == nil ? 0 : 1
    }
}

struct ProbeProblem: Error, CustomStringConvertible {
    var description: String
    init(_ description: String) { self.description = description }
}
#endif
