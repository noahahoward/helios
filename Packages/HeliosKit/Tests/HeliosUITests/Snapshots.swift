import AppKit
import SwiftUI
import Testing
@testable import HeliosUI

/// Draws views into .build/snapshots, for a person to look at. The tests only make sure that something is drawn.
@MainActor enum Snapshot {
    static let folder = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().appending(path: ".build/snapshots")

    /// Draws with a white or a dark background, at twice the size in points.
    static func draw(_ name: String, size: NSSize, dark: Bool = false, _ content: (CGContext) -> Void) throws {
        let scale = 2.0
        let context = try #require(CGContext(data: nil, width: Int(size.width * scale), height: Int(size.height * scale), bitsPerComponent: 8, bytesPerRow: 0,
                                             space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.scaleBy(x: scale, y: scale)
        context.setFillColor(dark ? CGColor(gray: 0.13, alpha: 1) : CGColor(gray: 0.97, alpha: 1))
        context.fill(CGRect(origin: .zero, size: size))
        content(context)
        let image = try #require(context.makeImage()), data = try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try data.write(to: folder.appending(path: name + ".png"))
        #expect(Self.colors(in: image) > 1, "\(name) is empty")
    }

    /// Draws a SwiftUI view the way a window would, without showing a window.
    static func view(_ name: String, width: Double, height: Double? = nil, dark: Bool, _ view: some View) throws {
        let host = NSHostingView(rootView: view.environment(\.colorScheme, dark ? .dark : .light).environment(\.drawsGlass, false))
        host.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        let size = NSSize(width: width, height: height ?? host.fittingSize.height)
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless], backing: .buffered, defer: true)
        window.isReleasedWhenClosed = false
        window.appearance = host.appearance
        window.contentView = host
        host.frame = NSRect(origin: .zero, size: size)
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        let image = try #require(rep.cgImage)
        try draw("\(name)-\(dark ? "dark" : "light")", size: size, dark: dark) { $0.draw(image, in: CGRect(origin: .zero, size: size)) }
    }

    /// How many different colours a rough look finds.
    private static func colors(in image: CGImage) -> Int {
        guard let data = image.dataProvider?.data as Data? else { return 0 }
        return Set(stride(from: 0, to: data.count - 4, by: 4 * 7).lazy.map { data[$0..<($0 + 3)] }).prefix(3).count
    }
}
