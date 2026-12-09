import CoreGraphics
import CoreText
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers

@testable import PostioKit

private let words = ["Invoice 4821", "Total due 99 EUR"]

private func draw(in context: CGContext, height: CGFloat) {
    let font = CTFontCreateWithName("Helvetica" as CFString, 36, nil)
    for (index, line) in words.enumerated() {
        let attributed = NSAttributedString(
            string: line, attributes: [kCTFontAttributeName as NSAttributedString.Key: font])
        context.textPosition = CGPoint(x: 40, y: height - 80 - CGFloat(index) * 60)
        CTLineDraw(CTLineCreateWithAttributedString(attributed), context)
    }
}

func invoicePNG() throws -> Data {
    let (width, height) = (800, 300)
    let context = try #require(
        CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
    context.setFillColor(CGColor(gray: 1, alpha: 1))
    context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    context.setFillColor(CGColor(gray: 0, alpha: 1))
    draw(in: context, height: CGFloat(height))
    let image = try #require(context.makeImage())
    let data = NSMutableData()
    let destination = try #require(
        CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil))
    CGImageDestinationAddImage(destination, image, nil)
    #expect(CGImageDestinationFinalize(destination))
    return data as Data
}

private func scannedPDF() throws -> Data {
    let data = NSMutableData()
    var box = CGRect(x: 0, y: 0, width: 612, height: 792)
    let consumer = try #require(CGDataConsumer(data: data))
    let context = try #require(CGContext(consumer: consumer, mediaBox: &box, nil))
    context.beginPDFPage(nil)
    draw(in: context, height: box.height)
    context.endPDFPage()
    context.closePDF()
    return data as Data
}

@Suite struct SystemReadingTests {
    @Test func theWordsInAnImageAreRead() throws {
        let units = SystemReading.recognise(try invoicePNG(), mimeType: "image/png")
        #expect(units.count == 1)
        #expect(units.first?.page == nil)
        let text = units.first?.text ?? ""
        #expect(text.contains("4821"), "\(text)")
        #expect(text.contains("Total due"), "\(text)")
    }

    @Test func aScannedPDFIsReadPageByPage() throws {
        let units = SystemReading.recognise(try scannedPDF(), mimeType: "application/pdf")
        #expect(units.map(\.page) == [1])
        #expect(units.first?.text.contains("Invoice 4821") == true, "\(units)")
    }

    @Test func theEngineGetsEachPageAsAUnit() throws {
        let units = AppleSystemReader().recognise(data: try scannedPDF(), mimeType: "application/pdf")
        #expect(units.map(\.page) == [1])
        #expect(units.first?.text.contains("4821") == true)
    }

    @Test func whatIsNotAnImageOrAPDFIsNotRead() {
        #expect(SystemReading.recognise(Data("plain text".utf8), mimeType: "text/plain").isEmpty)
        #expect(SystemReading.recognise(Data("not a png".utf8), mimeType: "image/png").isEmpty)
    }
}
