import AppKit

let args = CommandLine.arguments
guard args.count == 4 else {
    fputs("usage: normalize_app_icon.swift <input> <output> <inset>\n", stderr)
    exit(2)
}

let input = URL(fileURLWithPath: args[1])
let output = URL(fileURLWithPath: args[2])
let inset = CGFloat(Double(args[3]) ?? 64)
let canvasSize = CGFloat(1024)
let iconSize = canvasSize - inset * 2
let cornerRadius = iconSize * 0.222

guard let image = NSImage(contentsOf: input) else {
    fputs("failed to read input image\n", stderr)
    exit(1)
}

let canvas = NSImage(size: NSSize(width: canvasSize, height: canvasSize))
canvas.lockFocus()

NSColor.clear.setFill()
NSRect(x: 0, y: 0, width: canvasSize, height: canvasSize).fill()

let drawRect = NSRect(x: inset, y: inset, width: iconSize, height: iconSize)
let clipPath = NSBezierPath(roundedRect: drawRect, xRadius: cornerRadius, yRadius: cornerRadius)
clipPath.addClip()

image.draw(in: drawRect, from: .zero, operation: .sourceOver, fraction: 1.0)
canvas.unlockFocus()

guard
    let tiff = canvas.tiffRepresentation,
    let bitmap = NSBitmapImageRep(data: tiff),
    let png = bitmap.representation(using: .png, properties: [:])
else {
    fputs("failed to encode png\n", stderr)
    exit(1)
}

do {
    try png.write(to: output)
} catch {
    fputs("failed to write output: \(error)\n", stderr)
    exit(1)
}
