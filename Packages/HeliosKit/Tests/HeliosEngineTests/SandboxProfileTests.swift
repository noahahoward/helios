import Foundation
import Testing
@testable import HeliosEngine

/// Runs small programs of macOS as if they were the engine and lets them try what a broken-into engine would try.
struct SandboxProfileTests {
    /// A run folder like the real one: the engine's own folder, and next to it the files that rule it.
    private final class Run {
        let root = URL(filePath: "/private/tmp/helios-sandbox-\(UUID().uuidString.prefix(8))")
        var own: URL { root.appending(path: "main") }
        var rules: URL { root.appending(path: "main.sb") }
        let id = "io.github.noahahoward.helios.test-\(UUID().uuidString.prefix(8))"
        var cache: URL { SandboxProfile.cacheFolder(for: id) }

        init() throws { try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true) }
        deinit {
            try? FileManager.default.removeItem(at: root)
            try? FileManager.default.removeItem(at: cache)
        }

        /// What a program says and how it ends, 0 for success.
        func run(_ program: String, _ arguments: [String], readable: [URL] = [], fresh: Bool = true) throws -> (code: Int32, text: String) {
            if fresh { try SandboxProfile.makeFreshFolder(own) }
            try SandboxProfile.make(engine: URL(filePath: program), engineID: id, readable: readable, own: own).write(to: rules, atomically: true, encoding: .utf8)
            let process = Process(), pipe = Pipe()
            process.executableURL = URL(filePath: "/usr/bin/sandbox-exec")
            process.arguments = ["-f", rules.path, program] + arguments
            process.standardOutput = pipe
            process.standardError = pipe
            try process.run()
            let text = String(decoding: try pipe.fileHandleForReading.readToEnd() ?? Data(), as: UTF8.self)
            process.waitUntilExit()
            return (process.terminationStatus, text)
        }
    }

    @Test func profileQuotesPaths() throws {
        let profile = SandboxProfile.make(engine: URL(filePath: "/tmp/a \"b\" (c)\\d/engine"), engineID: "x", readable: [URL(filePath: "/tmp/ü 模型.gguf")], own: URL(filePath: "/tmp/own"))
        #expect(profile.contains(#""/private/tmp/a \"b\" (c)\\d/engine""#), "a quote in a path must not end the rule")
        #expect(profile.contains("/tmp/ü 模型.gguf"))
        let run = try Run(), odd = run.root.appending(path: "a \"b\" (c) ü 模型.txt")
        try Data("fine".utf8).write(to: odd)
        #expect(try run.run("/bin/cat", [odd.path], readable: [odd]).text == "fine", "and macOS reads it the same way")
    }

    @Test func profileResolvesLinks() throws {
        let run = try Run(), blob = run.root.appending(path: "blob"), link = run.root.appending(path: "model.gguf")
        try Data("weights".utf8).write(to: blob)
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: blob)
        #expect(SandboxProfile.make(engine: URL(filePath: "/bin/cat"), engineID: "x", readable: [link], own: run.own).contains(blob.path), "the shared model cache is made of links")
    }

    @Test func homeFolderIsClosed() throws {
        let run = try Run(), home = FileManager.default.homeDirectoryForCurrentUser
        #expect(try run.run("/bin/ls", [home.path]).code != 0)
        #expect(try run.run("/bin/cat", [home.appending(path: ".zshrc").path]).code != 0)
    }

    /// nc -z only looks whether somebody answers. The listener is ours.
    @Test func networkIsDenied() throws {
        let listener = try LocalListener(), run = try Run(), port = "\(listener.port)"
        let free = Process()
        free.executableURL = URL(filePath: "/usr/bin/nc")
        free.arguments = ["-z", "-w", "2", "127.0.0.1", port]
        free.standardError = FileHandle.nullDevice
        try free.run()
        free.waitUntilExit()
        #expect(free.terminationStatus == 0, "without the sandbox it gets through")
        #expect(try run.run("/usr/bin/nc", ["-z", "-w", "2", "127.0.0.1", port]).code != 0)
        #expect(try run.run("/usr/bin/nc", ["-l", "127.0.0.1", "0"]).code != 0, "and it cannot listen either")
    }

    @Test func unixSocketIsAllowed() throws {
        let code = "use Socket; socket(S, AF_UNIX, SOCK_STREAM, 0); unlink $ARGV[0]; bind(S, sockaddr_un($ARGV[0])) && listen(S, 1) ? print 'listens' : print \"no: $!\";"
        let run = try Run()
        #expect(try run.run("/usr/bin/perl", ["-e", code, run.own.appending(path: "engine.sock").path]).text == "listens")
        #expect(try run.run("/usr/bin/perl", ["-e", code, run.root.appending(path: "other.sock").path]).text.hasPrefix("no:"), "only inside its own folder")
    }

    @Test func writeOutsideIsDenied() throws {
        let run = try Run(), key = run.root.appending(path: "main.key")
        try Data("secret".utf8).write(to: key)
        #expect(try run.run("/usr/bin/touch", [run.own.appending(path: "a").path]).code == 0)
        for path in [run.root.appending(path: "b").path, key.path, "/private/tmp/helios-outside", run.cache.deletingLastPathComponent().appending(path: "helios-outside").path] {
            #expect(try run.run("/usr/bin/touch", [path]).code != 0, "\(path)")
        }
        #expect(try run.run("/bin/cat", [key.path], readable: [key]).text == "secret")
    }

    @Test func opensNothing() throws {
        let run = try Run()
        #expect(try run.run("/usr/bin/open", ["-g", "/System/Applications/Calculator.app"]).code != 0)
        #expect(try run.run("/usr/bin/perl", ["-e", "exec '/bin/echo', 'hi'; exit 9"]).code != 0, "no other program")
        #expect(try run.run("/usr/bin/perl", ["-e", "print defined(fork()) ? 'forked' : 'no';"]).text == "no")
        #expect(try run.run("/usr/bin/perl", ["-e", "print kill(0, getppid()) ? 'reached' : 'no';"]).text == "no", "no signals to others")
    }

    /// Keyboard and mouse, sleep, disks: macOS reaches all of them through "user clients" of the kernel. The engine needs the
    /// one of the graphics chip and no other. These two let every program in, so without the rule the engine would get in too.
    @Test func opensNoDeviceButTheGraphicsChip() throws {
        let run = try Run(), program = run.root.appending(path: "device"), source = run.root.appending(path: "device.c")
        try Data("""
        #include <IOKit/IOKitLib.h>
        #include <stdio.h>
        #include <stdlib.h>
        int main(int count, char **words) {
            io_service_t service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching(words[1]));
            io_connect_t connection;
            if (!service) { printf("missing"); return 1; }
            printf(IOServiceOpen(service, mach_task_self(), atoi(words[2]), &connection) == KERN_SUCCESS ? "opened" : "refused");
        }
        """.utf8).write(to: source)
        let compiler = Process()
        compiler.executableURL = URL(filePath: "/usr/bin/xcrun")
        compiler.arguments = ["clang", "-framework", "IOKit", "-framework", "CoreFoundation", source.path, "-o", program.path]
        try compiler.run()
        compiler.waitUntilExit()
        try #require(compiler.terminationStatus == 0)
        for device in [["IOHIDSystem", "1"], ["IOPMrootDomain", "0"]] {
            let free = Process(), pipe = Pipe()
            free.executableURL = program
            free.arguments = device
            free.standardOutput = pipe
            try free.run()
            #expect(String(decoding: try pipe.fileHandleForReading.readToEnd() ?? Data(), as: UTF8.self) == "opened", "without the sandbox it gets in")
            #expect(try run.run(program.path, device).text == "refused", "\(device[0])")
        }
    }

    /// If the engine could leave a link in place of its folder, the next start would open whatever the link points to.
    @Test func cannotReplaceItsFolder() throws {
        let run = try Run(), victim = run.root.appending(path: "victim")
        try FileManager.default.createDirectory(at: victim, withIntermediateDirectories: true)
        let attack = "rmdir $ARGV[1]; symlink($ARGV[0], $ARGV[1]) ? print 'replaced' : print 'no';"
        #expect(try run.run("/usr/bin/perl", ["-e", attack, victim.path, run.own.path]).text == "no")

        // Even a link that somebody else planted is not followed.
        let write = "open(F, '>', $ARGV[0]) ? print 'wrote' : print 'no';"
        try FileManager.default.removeItem(at: run.own)
        try FileManager.default.createSymbolicLink(at: run.own, withDestinationURL: victim)
        _ = try run.run("/usr/bin/perl", ["-e", write, run.own.appending(path: "x").path])
        try FileManager.default.createSymbolicLink(at: run.cache, withDestinationURL: victim)
        #expect(try run.run("/usr/bin/perl", ["-e", write, run.cache.appending(path: "x").path]).text == "no")
        #expect(try run.run("/usr/bin/perl", ["-e", write, victim.appending(path: "x").path]).text == "no")
        #expect(try FileManager.default.contentsOfDirectory(atPath: victim.path).isEmpty)
    }
}

/// Something on this Mac that answers on the network, for as long as the test runs.
private final class LocalListener {
    let port: UInt16
    private let descriptor: Int32

    init() throws {
        let listener = socket(AF_INET, SOCK_STREAM, 0)
        descriptor = listener
        var address = sockaddr_in(sin_len: UInt8(MemoryLayout<sockaddr_in>.size), sin_family: sa_family_t(AF_INET), sin_port: 0, sin_addr: in_addr(s_addr: inet_addr("127.0.0.1")), sin_zero: (0, 0, 0, 0, 0, 0, 0, 0))
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        let bound = withUnsafeMutablePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(listener, $0, length) == 0 && listen(listener, 5) == 0 && getsockname(listener, $0, &length) == 0 }
        }
        try #require(bound)
        port = UInt16(bigEndian: address.sin_port)
    }
    deinit { close(descriptor) }
}
