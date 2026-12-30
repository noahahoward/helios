import Darwin
import Foundation

/// The rules macOS enforces for an engine. A model file comes from the internet and is read by a large C++ program, so Helios
/// assumes that a bad file can take that program over, and gives it nothing to take: no network, none of the user's files, no
/// other programs, no device but the graphics chip (the lines Apple's own profiles use for that), one folder of its own.
public enum SandboxProfile {
    /// - own: the only folder the engine may write to, besides its shader cache. What rules the engine (its key, this
    ///   profile) must lie outside of it, or the engine could replace it.
    /// - engineID: the identifier linked into the engine (Engines/Info.plist). Metal names the shader cache after it.
    public static func make(engine: URL, engineID: String, readable: [URL], own: URL) -> String {
        // Of these two folders only the parents are resolved, and the engine may not replace the folders themselves. Otherwise
        // it could leave a link in their place, and the next start would open whatever the link points to.
        let own = quoted(realPath(own.deletingLastPathComponent()) + "/" + own.lastPathComponent)
        let cache = quoted(cacheFolder(for: engineID).path), home = quoted(realPath(FileManager.default.homeDirectoryForCurrentUser))
        let files = [engine] + readable
        return """
        (version 1)
        (allow default)
        (deny network*)
        (allow network-bind network-inbound (local unix-socket (subpath \(own))))
        (deny file-write*)
        (allow file-write* (subpath \(own)) (subpath \(cache)))
        (deny file-write-unlink (literal \(own)) (literal \(cache)))
        (deny file-write-create (literal \(own)))
        (allow file-write-data (literal "/dev/null"))
        (deny file-read-data (subpath \(home)))
        (allow file-read-data (subpath \(own)))
        \(files.map { "(allow file-read-data (literal \(quoted(realPath($0)))))" }.joined(separator: "\n"))
        (deny process-fork)
        (deny process-exec*)
        (allow process-exec* (literal \(quoted(realPath(engine)))))
        (deny lsopen)
        (deny appleevent-send)
        (deny signal (target others))
        (deny mach-lookup)
        (allow mach-lookup (global-name "com.apple.MTLCompilerService") (global-name "com.apple.bsd.dirhelper"))
        (deny iokit-open*)
        (deny iokit-set-properties)
        (allow iokit-open-service (iokit-registry-entry-class "IOAccelerator" "IOSurfaceRoot"))
        (allow iokit-open-user-client (iokit-connection "IOAccelerator") (iokit-user-client-class "IOSurfaceRootUserClient"))

        """
    }

    /// Where Metal keeps the compiled shaders of a program with this identifier.
    public static func cacheFolder(for engineID: String) -> URL {
        let path = withUnsafeTemporaryAllocation(of: CChar.self, capacity: Int(PATH_MAX)) { buffer in
            confstr(_CS_DARWIN_USER_CACHE_DIR, buffer.baseAddress, buffer.count)
            return String(cString: buffer.baseAddress!)
        }
        return URL(filePath: realPath(URL(filePath: path))).appending(path: engineID)
    }

    /// An empty folder for this user only. Whatever was there before is removed, a link without following it.
    public static func makeFreshFolder(_ folder: URL) throws {
        let files = FileManager.default
        if (try? files.attributesOfItem(atPath: folder.path)) != nil { try files.removeItem(at: folder) }
        try files.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    }

    /// The path without links, because macOS compares real paths. URL has a method for this that drops "/private".
    /// What does not exist yet is resolved as far as it does.
    private static func realPath(_ url: URL) -> String {
        if let path = realpath(url.path, nil) {
            defer { free(path) }
            return String(cString: path)
        }
        guard url.path != "/" else { return "/" }
        return (realPath(url.deletingLastPathComponent()) as NSString).appendingPathComponent(url.lastPathComponent)
    }

    private static func quoted(_ path: String) -> String {
        "\"" + path.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"") + "\""
    }
}
