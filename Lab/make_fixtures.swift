// Draws the test pictures for Lab/proof.py: five pictures with a 5-digit code, and three windows with four buttons each.
//
//     swift Lab/make_fixtures.swift Lab/out/fixtures
//
// Everything comes from a fixed seed, so every run draws the same pictures. Each picture is written as .jpg, the way
// Helios sends pictures to a model, and as .rgb (raw bytes), so the proof can cut pieces out of it without a library.
import AppKit

struct Seeded: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}
var random = Seeded(state: 20261230)

struct Button: Codable { var label: String; var x, y, width, height: Double }
struct Window: Codable { var file: String; var width, height: Int; var buttons: [Button] }
struct Code: Codable { var file, code: String }
struct Targets: Codable { var codes: [Code]; var windows: [Window] }

let folder = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "Lab/out/fixtures")
try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)

/// Draws with the origin at the top left and saves both files.
func picture(_ name: String, _ width: Int, _ height: Int, _ draw: () -> Void) throws {
    let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    context.translateBy(x: 0, y: CGFloat(height))
    context.scaleBy(x: 1, y: -1)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    draw()
    NSGraphicsContext.current?.flushGraphics()
    let bytes = context.data!.assumingMemoryBound(to: UInt8.self)
    var rgb = Data(capacity: width * height * 3)
    for i in 0..<(width * height) { rgb.append(bytes + i * 4, count: 3) }
    try rgb.write(to: folder.appendingPathComponent(name + ".rgb"))
    let jpeg = NSBitmapImageRep(cgImage: context.makeImage()!).representation(using: .jpeg, properties: [.compressionFactor: 0.85])!
    try jpeg.write(to: folder.appendingPathComponent(name + ".jpg"))
}

func fill(_ rect: NSRect, _ color: NSColor, radius: CGFloat = 0) {
    color.setFill()
    NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius).fill()
}

func write(_ text: String, at point: NSPoint, size: CGFloat, color: NSColor = .black, weight: NSFont.Weight = .regular) {
    (text as NSString).draw(at: point, withAttributes: [.font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color])
}

var targets = Targets(codes: [], windows: [])

for n in 1...5 {
    let code = String(Int.random(in: 10000...99999, using: &random)), name = "code-\(n)"
    try picture(name, 900, 600) {
        fill(NSRect(x: 0, y: 0, width: 900, height: 600), NSColor(white: 0.95, alpha: 1))
        for _ in 0..<6 {
            let hue = CGFloat.random(in: 0...1, using: &random)
            fill(NSRect(x: .random(in: 0...800, using: &random), y: .random(in: 0...500, using: &random),
                        width: .random(in: 40...160, using: &random), height: .random(in: 40...120, using: &random)),
                 NSColor(hue: hue, saturation: 0.3, brightness: 0.95, alpha: 1), radius: 12)
        }
        let spot = NSRect(x: .random(in: 60...560, using: &random), y: .random(in: 60...460, using: &random), width: 260, height: 80)
        fill(spot, .white, radius: 8)
        write(code, at: NSPoint(x: spot.minX + 24, y: spot.minY + 14), size: .random(in: 28...44, using: &random), weight: .medium)
    }
    targets.codes.append(Code(file: name, code: code))
}

let labels = ["Archive", "Export", "Refresh", "Settings", "Delete", "Share", "Print", "Help", "Upload", "Cancel", "Search", "Filter"]
for n in 1...3 {
    let name = "window-\(n)"
    var buttons: [Button] = []
    while buttons.count < 4 {
        let width = Double(Int.random(in: 70...120, using: &random)), height = Double(Int.random(in: 24...40, using: &random))
        let button = Button(label: labels[(n - 1) * 4 + buttons.count], x: Double(Int.random(in: 260...1140, using: &random)),
                            y: Double(Int.random(in: 70...740, using: &random)), width: width, height: height)
        let frame = NSRect(x: button.x, y: button.y, width: width, height: height)
        if !buttons.contains(where: { NSRect(x: $0.x, y: $0.y, width: $0.width, height: $0.height).insetBy(dx: -40, dy: -40).intersects(frame) }) {
            buttons.append(button)
        }
    }
    try picture(name, 1280, 800) {
        fill(NSRect(x: 0, y: 0, width: 1280, height: 800), .white)
        fill(NSRect(x: 0, y: 0, width: 1280, height: 40), NSColor(white: 0.9, alpha: 1))
        for (i, color) in [NSColor.systemRed, .systemYellow, .systemGreen].enumerated() {
            fill(NSRect(x: 14 + 20 * i, y: 14, width: 12, height: 12), color, radius: 6)
        }
        write("Untitled \(n)", at: NSPoint(x: 600, y: 10), size: 14, weight: .semibold)
        fill(NSRect(x: 0, y: 40, width: 220, height: 760), NSColor(white: 0.96, alpha: 1))
        for (i, item) in ["Inbox", "Projects", "Notes", "Shared with me", "Trash"].enumerated() {
            write(item, at: NSPoint(x: 24, y: 64 + 32 * i), size: 13)
        }
        for i in 0..<9 { fill(NSRect(x: 260, y: 90 + 78 * i, width: 400 + 60 * (i % 4), height: 8), NSColor(white: 0.93, alpha: 1), radius: 4) }
        for button in buttons {
            let frame = NSRect(x: button.x, y: button.y, width: button.width, height: button.height)
            fill(frame, NSColor(red: 0.2, green: 0.45, blue: 0.95, alpha: 1), radius: 6)
            let text = button.label as NSString, font = NSFont.systemFont(ofSize: 13, weight: .medium)
            let size = text.size(withAttributes: [.font: font])
            text.draw(at: NSPoint(x: frame.midX - size.width / 2, y: frame.midY - size.height / 2),
                      withAttributes: [.font: font, .foregroundColor: NSColor.white])
        }
    }
    targets.windows.append(Window(file: name, width: 1280, height: 800, buttons: buttons))
}

let encoder = JSONEncoder()
encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
try encoder.encode(targets).write(to: folder.appendingPathComponent("targets.json"))
print("\(targets.codes.count) codes and \(targets.windows.count) windows in \(folder.path)")
