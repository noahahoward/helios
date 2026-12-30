import Foundation
import Synchronization

/// Only numbers, durations, yes or no, and cases of an enum can be logged. So text from the screen or the user cannot get into a log.
public enum LogValue: Sendable { case int(Int), ms(Double), flag(Bool), code(any RawRepresentable<String> & Sendable) }

public enum Log {
    private static let file = Mutex<LogFile?>(nil)

    /// Until this is called, nothing is written. So tests leave no trace.
    public static func start(in folder: URL) {
        file.withLock { $0 = LogFile(folder: folder, limit: Tunables.logFileBytes, keep: Tunables.logFiles) }
    }

    public static func event(_ name: StaticString, _ fields: KeyValuePairs<StaticString, LogValue> = [:]) {
        file.withLock { $0?.write(line(name, fields, at: Date())) }
    }

    static func line(_ name: StaticString, _ fields: KeyValuePairs<StaticString, LogValue>, at time: Date) -> String {
        var line = time.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true)) + " \(name)"
        for (key, value) in fields {
            switch value {
            case .int(let n): line += " \(key)=\(n)"
            case .ms(let ms): line += " \(key)=\(String(format: "%.1f", ms))ms"
            case .flag(let flag): line += " \(key)=\(flag)"
            case .code(let code): line += " \(key)=\(code.rawValue)"
            }
        }
        return line + "\n"
    }
}

/// A log that never grows beyond a few files: `helios.log` is the current one, `helios.1.log` the one before it, and so on.
final class LogFile: Sendable {
    private struct State { var handle: FileHandle?; var size = 0 }
    private let state = Mutex(State())
    private let folder: URL
    private let limit, keep: Int

    init(folder: URL, limit: Int, keep: Int) {
        self.folder = folder
        self.limit = limit
        self.keep = keep
    }

    func write(_ line: String) {
        let data = Data(line.utf8)
        state.withLock { state in
            if state.handle == nil { open(&state) }
            if state.size > 0, state.size + data.count > limit { turn(&state) }
            // A log that cannot be written must not stop the app.
            if (try? state.handle?.write(contentsOf: data)) != nil { state.size += data.count }
        }
    }

    private func url(_ number: Int) -> URL { folder.appending(path: number == 0 ? "helios.log" : "helios.\(number).log") }

    private func open(_ state: inout State) {
        let files = FileManager.default, path = url(0).path
        try? files.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        if !files.fileExists(atPath: path) { files.createFile(atPath: path, contents: nil, attributes: [.posixPermissions: 0o600]) }
        state.handle = FileHandle(forWritingAtPath: path)
        state.size = Int((try? state.handle?.seekToEnd()) ?? 0)
    }

    private func turn(_ state: inout State) {
        try? state.handle?.close()
        try? FileManager.default.removeItem(at: url(keep - 1))
        for number in stride(from: keep - 2, through: 0, by: -1) { try? FileManager.default.moveItem(at: url(number), to: url(number + 1)) }
        open(&state)
    }
}
