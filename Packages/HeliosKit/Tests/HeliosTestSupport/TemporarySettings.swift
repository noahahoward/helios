import Foundation
import HeliosCore

/// Settings of its own for one test. The name of a suite may be a path, so they lie in the temporary folder and not among the
/// preferences of this Mac.
public final class TemporarySettings {
    private let folder = FileManager.default.temporaryDirectory.appending(path: "helios-settings-\(UUID())")
    public var name: String { folder.appending(path: "test").path }
    public private(set) lazy var settings = Settings(suite: name)
    public var raw: UserDefaults { UserDefaults(suiteName: name)! }
    public init() { try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
    deinit { try? FileManager.default.removeItem(at: folder) }
}
