import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

// The same artwork is used in the Dock and in the library sidebar.
let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
func ink(_ rgb: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        colorSpace: colorSpace,
        components: [CGFloat(rgb >> 16) / 255, CGFloat((rgb >> 8) & 255) / 255, CGFloat(rgb & 255) / 255, alpha]
    )!
}

let canvas = CGContext(
    data: nil, width: 1024, height: 1024, bitsPerComponent: 8, bytesPerRow: 0,
    space: colorSpace, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
)!

func fill(_ path: CGPath, _ color: CGColor) {
    canvas.addPath(path)
    canvas.setFillColor(color)
    canvas.fillPath()
}

func shade(_ path: CGPath, from top: UInt32, to bottom: UInt32, topY: CGFloat, bottomY: CGFloat) {
    canvas.saveGState()
    canvas.addPath(path)
    canvas.clip()
    let gradient = CGGradient(colorsSpace: colorSpace, colors: [ink(top), ink(bottom)] as CFArray, locations: [0, 1])!
    canvas.drawLinearGradient(gradient, start: CGPoint(x: 512, y: topY), end: CGPoint(x: 512, y: bottomY), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    canvas.restoreGState()
}

func rounded(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat, _ radius: CGFloat) -> CGPath {
    CGPath(roundedRect: CGRect(x: x, y: y, width: width, height: height), cornerWidth: radius, cornerHeight: radius, transform: nil)
}

let tile = rounded(100, 100, 824, 824, 188)
canvas.saveGState()
canvas.setShadow(offset: CGSize(width: 0, height: -15), blur: 24, color: ink(0x242557, 0.21))
fill(tile, ink(0xf3f2ff))
canvas.restoreGState()
shade(tile, from: 0xfdfcff, to: 0xe4e6fc, topY: 924, bottomY: 100)
canvas.addPath(rounded(103, 103, 818, 818, 185))
canvas.setStrokeColor(ink(0xa5abd7, 0.64))
canvas.setLineWidth(4)
canvas.strokePath()

// Two leaves share a vertical spine. The wider gutter at the tip keeps the
// silhouette recognizable when the icon is reduced to 16 px.
let leftPage = CGMutablePath()
leftPage.move(to: CGPoint(x: 281, y: 692))
leftPage.addQuadCurve(to: CGPoint(x: 255, y: 668), control: CGPoint(x: 255, y: 692))
leftPage.addLine(to: CGPoint(x: 255, y: 426))
leftPage.addQuadCurve(to: CGPoint(x: 281, y: 402), control: CGPoint(x: 255, y: 402))
leftPage.addQuadCurve(to: CGPoint(x: 489, y: 328), control: CGPoint(x: 405, y: 397))
leftPage.addLine(to: CGPoint(x: 489, y: 601))
leftPage.addQuadCurve(to: CGPoint(x: 281, y: 692), control: CGPoint(x: 406, y: 686))
leftPage.closeSubpath()
fill(leftPage, ink(0x262d9e))

let rightPage = CGMutablePath()
rightPage.move(to: CGPoint(x: 535, y: 329))
rightPage.addQuadCurve(to: CGPoint(x: 745, y: 434), control: CGPoint(x: 614, y: 409))
rightPage.addQuadCurve(to: CGPoint(x: 769, y: 463), control: CGPoint(x: 769, y: 438))
rightPage.addLine(to: CGPoint(x: 769, y: 730))
rightPage.addQuadCurve(to: CGPoint(x: 742, y: 750), control: CGPoint(x: 769, y: 756))
rightPage.addQuadCurve(to: CGPoint(x: 535, y: 604), control: CGPoint(x: 613, y: 699))
rightPage.closeSubpath()
fill(rightPage, ink(0x6258e8))

guard CommandLine.arguments.count == 2 else {
    fatalError("Usage: swift scripts/make-macos-icon.swift output.png")
}
let output = URL(fileURLWithPath: CommandLine.arguments[1])
let destination = CGImageDestinationCreateWithURL(output as CFURL, UTType.png.identifier as CFString, 1, nil)!
CGImageDestinationAddImage(destination, canvas.makeImage()!, nil)
guard CGImageDestinationFinalize(destination) else { fatalError("Could not save icon to \(output.path)") }
