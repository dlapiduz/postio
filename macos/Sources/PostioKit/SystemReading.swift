import CoreGraphics
import Foundation
import ImageIO
import PostioFFI
import Vision

/// Text the operating system reads where Postio's own readers find none: an image, a scanned PDF,
/// or speech in a language whose model is installed. On this Mac, and nothing leaves it.
public enum SystemReading {
    public struct Unit: Equatable, Sendable {
        /// The PDF page, counted from 1; `nil` for an image or audio.
        public let page: Int?
        public let text: String
    }

    /// Empty when nothing is found, or the bytes are not an image, a PDF or audio. A PDF is read
    /// up to `pageLimit` pages.
    public static func recognise(_ data: Data, mimeType: String, pageLimit: Int = 20) -> [Unit] {
        let type = mimeType.lowercased()
        if type == "application/pdf" {
            return pages(of: data, limit: pageLimit)
        }
        if let text = transcribed(data, mimeType: type) {
            return [Unit(page: nil, text: text)]
        }
        guard type.hasPrefix("image/"),
            let source = CGImageSourceCreateWithData(data as CFData, nil),
            let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else {
            return []
        }
        let text = recognise(image)
        return text.isEmpty ? [] : [Unit(page: nil, text: text)]
    }

    private static func transcribed(_ data: Data, mimeType: String) -> String? {
        let heard = Heard()
        let done = DispatchSemaphore(value: 0)
        Task.detached {
            heard.text = await SystemTranscription.transcribe(data, mimeType: mimeType)
            done.signal()
        }
        guard done.wait(timeout: .now() + .seconds(150)) == .success else { return nil }
        return heard.text
    }

    private static func pages(of data: Data, limit: Int) -> [Unit] {
        guard let provider = CGDataProvider(data: data as CFData),
            let document = CGPDFDocument(provider), document.numberOfPages > 0
        else {
            return []
        }
        return (1...min(document.numberOfPages, limit)).compactMap { number in
            guard let page = document.page(at: number), let image = render(page) else {
                return nil
            }
            let text = recognise(image)
            return text.isEmpty ? nil : Unit(page: number, text: text)
        }
    }

    private static func render(_ page: CGPDFPage) -> CGImage? {
        let box = page.getBoxRect(.mediaBox)
        let scale = smallPrintNeedsTwice72Dpi
        let width = Int(box.width * scale)
        let height = Int(box.height * scale)
        guard width > 0, height > 0,
            let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
        else {
            return nil
        }
        context.setFillColor(CGColor(gray: 1, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        context.scaleBy(x: scale, y: scale)
        context.translateBy(x: -box.minX, y: -box.minY)
        context.drawPDFPage(page)
        return context.makeImage()
    }

    private static let smallPrintNeedsTwice72Dpi: CGFloat = 2

    private static func recognise(_ image: CGImage) -> String {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = true
        do {
            try VNImageRequestHandler(cgImage: image).perform([request])
        } catch {
            return ""
        }
        let lines = (request.results ?? []).sorted {
            abs($0.boundingBox.midY - $1.boundingBox.midY) > 0.01
                ? $0.boundingBox.midY > $1.boundingBox.midY
                : $0.boundingBox.minX < $1.boundingBox.minX
        }
        return lines.compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    }
}

private final class Heard: @unchecked Sendable {
    var text: String?
}

public final class AppleSystemReader: SystemReaderFfi {
    public init() {}

    public func recognise(data: Data, mimeType: String) -> [RecognisedUnit] {
        SystemReading.recognise(data, mimeType: mimeType).map {
            RecognisedUnit(page: $0.page.map { UInt32($0) }, text: $0.text)
        }
    }
}
