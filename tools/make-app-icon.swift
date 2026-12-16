// Draws macos/resources/Arkies.icns: the Arkies bat on a red disc.
// Run on a Mac from the project folder:  swift tools/make-app-icon.swift
import AppKit

func color(_ hex: Int, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: alpha)
}

/// The same original outline as the menu bar icon and the window.
func bat(center: NSPoint, width: CGFloat) -> NSBezierPath {
    let scale = width / 198
    func at(_ x: CGFloat, _ y: CGFloat) -> NSPoint {
        NSPoint(x: center.x + (x - 128) * scale, y: center.y - (y - 128) * 1.18 * scale)
    }
    let p = NSBezierPath()
    func curve(_ a: (CGFloat, CGFloat), _ b: (CGFloat, CGFloat), _ end: (CGFloat, CGFloat)) {
        p.curve(to: at(end.0, end.1), controlPoint1: at(a.0, a.1), controlPoint2: at(b.0, b.1))
    }
    p.move(to: at(128, 101))
    p.line(to: at(120, 100)); p.line(to: at(112, 83)); p.line(to: at(108, 111))
    curve((87, 120), (74, 82), (29, 78)); curve((43, 87), (47, 104), (50, 136))
    curve((61, 127), (76, 133), (84, 151)); curve((99, 138), (113, 153), (128, 179))
    curve((143, 153), (157, 138), (172, 151)); curve((180, 133), (195, 127), (206, 136))
    curve((209, 104), (213, 87), (227, 78)); curve((182, 82), (169, 120), (148, 111))
    p.line(to: at(144, 83)); p.line(to: at(136, 100)); p.close()
    return p
}

func png(_ pixels: Int) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let scale = NSAffineTransform()
    scale.scale(by: CGFloat(pixels) / 1024)
    scale.concat()
    let tile = NSBezierPath(roundedRect: NSRect(x: 100, y: 100, width: 824, height: 824),
                            xRadius: 185, yRadius: 185)
    NSGradient(starting: color(0x2b3646), ending: color(0x07090c))!.draw(in: tile, angle: 90)
    color(0xe02a36).setFill()
    NSBezierPath(ovalIn: NSRect(x: 202, y: 202, width: 620, height: 620)).fill()
    color(0x0b0d11).setFill()
    bat(center: NSPoint(x: 512, y: 516), width: 510).fill()
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

let set = URL(fileURLWithPath: NSTemporaryDirectory())
    .appendingPathComponent("Arkies-\(UUID().uuidString).iconset")
try FileManager.default.createDirectory(at: set, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    try png(size).write(to: set.appendingPathComponent("icon_\(size)x\(size).png"))
    try png(size * 2).write(to: set.appendingPathComponent("icon_\(size)x\(size)@2x.png"))
}
let tool = Process()
tool.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
tool.arguments = ["-c", "icns", set.path, "-o", "macos/resources/Arkies.icns"]
try tool.run()
tool.waitUntilExit()
try FileManager.default.removeItem(at: set)
exit(tool.terminationStatus)
