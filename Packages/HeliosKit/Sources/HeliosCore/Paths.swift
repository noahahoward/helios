import Foundation

/// Where Helios keeps its things.
public enum Paths {
    public static let support: URL = {
        #if HELIOS_DIAGNOSTICS
        // Lab runs and tests use a folder of their own.
        if let folder = ProcessInfo.processInfo.environment["HELIOS_SUPPORT"] { return URL(fileURLWithPath: folder) }
        #endif
        return URL.applicationSupportDirectory.appending(path: "Helios")
    }()
    public static var models: URL { support.appending(path: "Models") }
    public static var logs: URL { support.appending(path: "logs") }
    public static func artifacts(_ id: TaskID) -> URL { support.appending(path: "Artifacts").appending(path: id.rawValue) }

    /// Keys, sandbox profiles and one folder per engine.
    public static let run = runFolder(support: support, temporary: FileManager.default.temporaryDirectory.resolvingSymlinksInPath())

    /// The socket of an engine. It lies in the only folder that engine may write to.
    public static func socket(_ role: String, in folder: URL = run) -> String { folder.appending(path: role).appending(path: "engine.sock").path }

    /// A Unix socket's path has to be short. With a very long home folder everything moves to the temporary folder.
    static func runFolder(support: URL, temporary: URL) -> URL {
        let usual = support.appending(path: "run")
        return socket("helper", in: usual).utf8.count <= Tunables.socketPathBytes ? usual : temporary.appending(path: "helios-run")
    }
}
