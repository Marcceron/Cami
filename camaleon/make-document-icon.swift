// Original document artwork for Camaleón. Reuses this edition's own appearance mark.
// Run: swift camaleon/make-document-icon.swift /path/to/camaleon
import AppKit

guard CommandLine.arguments.count == 2 else { fatalError("Pass the camaleon directory") }
let root = URL(fileURLWithPath: CommandLine.arguments[1])
let resources = root.appendingPathComponent("macos/Resources")
guard let logo = NSImage(contentsOf: resources.appendingPathComponent("Appearance/Chameleon.png")),
      let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1024, pixelsHigh: 1024,
          bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
          colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
      let context = NSGraphicsContext(bitmapImageRep: bitmap) else { fatalError("Cannot create icon") }
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = context
let sheet = NSBezierPath()
sheet.move(to: NSPoint(x: 236, y: 90))
sheet.line(to: NSPoint(x: 788, y: 90))
sheet.curve(to: NSPoint(x: 810, y: 112), controlPoint1: NSPoint(x: 804, y: 90), controlPoint2: NSPoint(x: 810, y: 96))
sheet.line(to: NSPoint(x: 810, y: 790))
sheet.line(to: NSPoint(x: 666, y: 934))
sheet.line(to: NSPoint(x: 236, y: 934))
sheet.curve(to: NSPoint(x: 214, y: 912), controlPoint1: NSPoint(x: 220, y: 934), controlPoint2: NSPoint(x: 214, y: 928))
sheet.line(to: NSPoint(x: 214, y: 112))
sheet.curve(to: NSPoint(x: 236, y: 90), controlPoint1: NSPoint(x: 214, y: 96), controlPoint2: NSPoint(x: 220, y: 90))
sheet.close()
NSGraphicsContext.saveGraphicsState()
let shadow = NSShadow()
shadow.shadowColor = NSColor.black.withAlphaComponent(0.25)
shadow.shadowBlurRadius = 22
shadow.shadowOffset = NSSize(width: 0, height: -8)
shadow.set()
NSColor.white.setFill()
sheet.fill()
NSGraphicsContext.restoreGraphicsState()
NSGradient(starting: NSColor(white: 0.99, alpha: 1), ending: NSColor(white: 0.91, alpha: 1))!.draw(in: sheet, angle: -90)
NSColor(white: 0.75, alpha: 0.7).setStroke()
sheet.lineWidth = 1
sheet.stroke()
let fold = NSBezierPath()
fold.move(to: NSPoint(x: 666, y: 934))
fold.line(to: NSPoint(x: 666, y: 812))
fold.curve(to: NSPoint(x: 688, y: 790), controlPoint1: NSPoint(x: 666, y: 796), controlPoint2: NSPoint(x: 672, y: 790))
fold.line(to: NSPoint(x: 810, y: 790))
fold.close()
NSGraphicsContext.saveGraphicsState()
let foldShadow = NSShadow()
foldShadow.shadowColor = NSColor.black.withAlphaComponent(0.17)
foldShadow.shadowBlurRadius = 8
foldShadow.shadowOffset = NSSize(width: -3, height: -4)
foldShadow.set()
NSColor.white.setFill()
fold.fill()
NSGraphicsContext.restoreGraphicsState()
logo.draw(in: NSRect(x: 342, y: 372, width: 340, height: 340))
let text = "FIGCRAFT" as NSString
let attributes: [NSAttributedString.Key: Any] = [
    .font: NSFont.systemFont(ofSize: 45, weight: .medium),
    .foregroundColor: NSColor(white: 0.55, alpha: 1),
    .kern: 2.5
]
let size = text.size(withAttributes: attributes)
text.draw(at: NSPoint(x: (1024 - size.width) / 2, y: 172), withAttributes: attributes)
NSGraphicsContext.restoreGraphicsState()
guard let png = bitmap.representation(using: .png, properties: [:]) else { fatalError("Cannot encode icon") }
try png.write(to: resources.appendingPathComponent("CamaleonDocument.png"))
