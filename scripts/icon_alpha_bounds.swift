import AppKit

for path in CommandLine.arguments.dropFirst() {
    guard let image = NSImage(contentsOfFile: path),
          let tiff = image.tiffRepresentation,
          let bitmap = NSBitmapImageRep(data: tiff) else {
        print("\(path): unreadable")
        continue
    }

    var minX = bitmap.pixelsWide
    var minY = bitmap.pixelsHigh
    var maxX = -1
    var maxY = -1

    for y in 0..<bitmap.pixelsHigh {
        for x in 0..<bitmap.pixelsWide {
            let alpha = bitmap.colorAt(x: x, y: y)?.alphaComponent ?? 0
            if alpha > 0.02 {
                minX = min(minX, x)
                minY = min(minY, y)
                maxX = max(maxX, x)
                maxY = max(maxY, y)
            }
        }
    }

    if maxX < 0 {
        print("\(path): empty")
    } else {
        let width = maxX - minX + 1
        let height = maxY - minY + 1
        print("\(path): \(bitmap.pixelsWide)x\(bitmap.pixelsHigh) bbox=\(width)x\(height) inset=(\(minX),\(minY),\(bitmap.pixelsWide - maxX - 1),\(bitmap.pixelsHigh - maxY - 1))")
    }
}
