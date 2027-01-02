// Simulates expansion with a long, solid-colored message and checks drawing bounds at intermediate heights
// independently of the display refresh rate.
import SwiftUI
import Testing

@testable import Layerglass

@MainActor
struct DialogueLayoutTests {
    @Test func newlyInsertedTextStaysAboveTheMovingComposer() throws {
        let height = 120
        for visible in 0...height {
            let transcript = VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
                Color.white.frame(width: 1, height: CGFloat(height))
            }
            .modifier(DialogueHistory())
            .frame(width: 1, height: CGFloat(visible), alignment: .top)
            .frame(width: 1, height: CGFloat(height), alignment: .top)
            let image = try #require(ImageRenderer(content: transcript).cgImage)
            var pixels = [UInt8](repeating: 0, count: height)
            try pixels.withUnsafeMutableBytes { bytes in
                let context = try #require(
                    CGContext(
                        data: bytes.baseAddress, width: 1, height: height, bitsPerComponent: 8, bytesPerRow: 1,
                        space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue))
                context.draw(image, in: CGRect(x: 0, y: 0, width: 1, height: height))
            }
            #expect(pixels.prefix(visible).allSatisfy { $0 == 255 })
            #expect(pixels.dropFirst(visible).allSatisfy { $0 == 0 })
        }
    }
}
